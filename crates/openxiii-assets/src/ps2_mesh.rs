//! PlayStation 2 packages (licensee 52): the VIF display lists of static meshes and the
//! per-vertex colours of their instances.
//!
//! A PS2 StaticMesh keeps no vertex or index stream: each section is followed by a byte array
//! that is a DMA chain for VIF1. It starts with a 16-byte header (u32 packet count), then one
//! DMA tag per packet (u16 qword count, two VIF codes in its upper 8 bytes) and the packet's
//! data. In each packet, with STCYCL cl=4 wl=1 (4 quadwords per vertex):
//! - UNPACK V3-32: positions; V3-8: normals (signed, 127 = 1); V2-32: UVs;
//! - UNPACK V4-16: one u16 per vertex, bit 15 set = no triangle ends on this vertex (a strip
//!   restarts on two such vertices in a row; a single one skips one triangle).
//!
//! A PS2 StaticMeshInstance keeps no colour stream either; its byte array (after the light
//! list) holds the same packets with one UNPACK V4-5 each: the vertex colours in RGBA 5551,
//! in the order of the mesh's packets.

/// One VIF UNPACK: format (vn, vl) and the raw data of `count` elements.
struct Unpack<'a> {
    vn: u8,
    vl: u8,
    count: usize,
    /// Destination address in VU memory (quadwords).
    addr: u16,
    data: &'a [u8],
}

/// The packets of a DMA chain, each as its VIF stream (the tag's two codes then its data).
fn packets(blob: &[u8]) -> Vec<Vec<u8>> {
    packets_from(blob, 16)
}

/// Whether a byte array is exactly a display list: a 16-byte header, then DMA tags whose
/// quadword counts reach its end exactly.
pub fn is_dma_chain(blob: &[u8]) -> bool {
    let mut pos = 16;
    let mut packets = 0;
    while pos + 16 <= blob.len() {
        let qwc = u16::from_le_bytes([blob[pos], blob[pos + 1]]) as usize;
        pos += 16 + qwc * 16;
        packets += 1;
    }
    packets > 0 && pos == blob.len()
}

/// The packets of a DMA chain that starts at `pos`.
fn packets_from(blob: &[u8], mut pos: usize) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    while pos + 16 <= blob.len() {
        let qwc = u16::from_le_bytes([blob[pos], blob[pos + 1]]) as usize;
        let end = (pos + 16 + qwc * 16).min(blob.len());
        let mut stream = blob[pos + 8..pos + 16].to_vec();
        stream.extend_from_slice(&blob[pos + 16..end]);
        out.push(stream);
        pos = end;
    }
    out
}

/// The UNPACK commands of a VIF stream, in order.
fn unpacks(stream: &[u8]) -> Vec<Unpack<'_>> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos + 4 <= stream.len() {
        let code = u32::from_le_bytes([stream[pos], stream[pos + 1], stream[pos + 2], stream[pos + 3]]);
        pos += 4;
        let imm = code & 0xFFFF;
        let num = ((code >> 16) & 0xFF) as usize;
        let cmd = ((code >> 24) & 0x7F) as u8;
        if cmd & 0x60 == 0x60 {
            let (vn, vl) = ((cmd >> 2) & 3, cmd & 3);
            let count = if num == 0 { 256 } else { num };
            let size = if vl == 3 { count * 2 } else { count * (vn as usize + 1) * [4, 2, 1][vl as usize] };
            let end = (pos + size).min(stream.len());
            out.push(Unpack { vn, vl, count, addr: (imm & 0x3FF) as u16, data: &stream[pos..end] });
            pos += (size + 3) & !3;
        } else {
            match cmd {
                0x20 => pos += 4,         // STMASK
                0x30 | 0x31 => pos += 16, // STROW, STCOL
                0x50 | 0x51 => pos += (if imm == 0 { 65536 } else { imm as usize }) * 16, // DIRECT
                0x4A => pos += (if num == 0 { 256 } else { num }) * 8, // MPG
                _ => {}
            }
        }
    }
    out
}

fn f32_at(d: &[u8], o: usize) -> f32 {
    d.get(o..o + 4).map_or(0.0, |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Vertices and triangles of one section's display list.
#[derive(Debug, Default, Clone)]
pub struct Ps2Section {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub triangles: Vec<[u16; 3]>,
    /// Vertex count of each packet.
    pub packets: Vec<usize>,
}

/// Decodes a section's display list. Triangle winding follows the strip order (even
/// triangles a, b, c; odd ones b, a, c), counted from the strip's start.
/// The UNPACK formats of each packet of a section's display list: (vn, vl, count) (research).
pub fn section_unpacks(blob: &[u8]) -> Vec<Vec<(u8, u8, usize)>> {
    packets(blob).iter().map(|s| unpacks(s).iter().map(|u| (u.vn, u.vl, u.count)).collect()).collect()
}

pub fn decode_section(blob: &[u8], base: usize) -> Ps2Section {
    let mut s = Ps2Section::default();
    for stream in packets(blob) {
        let u = unpacks(&stream);
        let Some(pos) = u.iter().find(|u| u.vn == 2 && u.vl == 0) else { continue };
        let first = s.positions.len();
        s.packets.push(pos.count);
        for i in 0..pos.count {
            s.positions.push([f32_at(pos.data, i * 12), f32_at(pos.data, i * 12 + 4), f32_at(pos.data, i * 12 + 8)]);
        }
        let normals = u.iter().find(|u| u.vn == 2 && u.vl == 2);
        let uvs = u.iter().find(|u| u.vn == 1 && u.vl == 0);
        let flags = u.iter().find(|u| u.vn == 3 && u.vl == 1);
        for i in 0..pos.count {
            let n = normals.and_then(|n| n.data.get(i * 3..i * 3 + 3)).map_or([0.0, 0.0, 1.0], |b| [b[0] as i8 as f32 / 127.0, b[1] as i8 as f32 / 127.0, b[2] as i8 as f32 / 127.0]);
            s.normals.push(n);
            s.uvs.push(uvs.map_or([0.0; 2], |t| [f32_at(t.data, i * 8), f32_at(t.data, i * 8 + 4)]));
        }
        // The strip: header word 18 (low 15 bits) entries of the V4-16 list, each the vertex's
        // output address 0xF9 + 3 × vertex, bit 15 = no triangle ends on this entry. Checked
        // against the PC mesh of the same name (barbillard: the 268 triangles, none more).
        let header = u.iter().find(|u| u.vn == 3 && u.vl == 0 && u.count >= 5);
        let entries = header.map_or(pos.count, |h| (u32::from_le_bytes([h.data[72], h.data[73], h.data[74], h.data[75]]) & 0x7FFF) as usize);
        let entry = |j: usize| -> Option<(usize, bool)> {
            let b = flags?.data.get(j * 2..j * 2 + 2)?;
            let w = u16::from_le_bytes([b[0], b[1]]);
            let v = ((w & 0x7FFF) as usize).checked_sub(0xF9)? / 3;
            (v < pos.count).then_some((v, w & 0x8000 != 0))
        };
        let list: Vec<(usize, bool)> = (0..entries).map_while(entry).collect();
        for j in 2..list.len() {
            if list[j].1 {
                continue;
            }
            let k = [list[j - 2].0, list[j - 1].0, list[j].0];
            if k[0] == k[1] || k[1] == k[2] || k[0] == k[2] {
                continue;
            }
            // Winding: the face follows the vertex normals (the PS2 strips do not keep one order).
            let p = |i: usize| s.positions[first + k[i]];
            let (p0, p1, p2) = (p(0), p(1), p(2));
            let (e1, e2) = ([p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]], [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]]);
            let face = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
            let n = k.iter().fold([0.0f32; 3], |a, &i| {
                let v = s.normals[first + i];
                [a[0] + v[0], a[1] + v[1], a[2] + v[2]]
            });
            let v = |i: usize| (base + first + k[i]) as u16;
            // The PC meshes' index order has the face normal opposite to the vertex normals
            // (left-handed); same here (barbillard: the 268 triangles in the PC order).
            let along = face[0] * n[0] + face[1] * n[1] + face[2] * n[2] >= 0.0;
            s.triangles.push(if along { [v(1), v(0), v(2)] } else { [v(0), v(1), v(2)] });
        }
    }
    s
}

/// An RGBA 5551 colour as B, G, R, A (the PC colour streams' order). VIF expands each channel
/// to 8 bits (v << 3) and the GS takes 128 as 1.0, so a channel value v lights v / 16 of the
/// texture: 16 is neutral, clamped to 255 here (the PC streams have no overbright).
fn color5551(c: u16) -> [u8; 4] {
    let x = |v: u16| ((v & 31) * 16).min(255) as u8;
    [x(c >> 10), x(c >> 5), x(c), 255]
}

/// The UNPACK V4-5 colours of a run of packets, in order.
fn colors_of(streams: &[Vec<u8>]) -> Vec<[u8; 4]> {
    let mut out = Vec::new();
    for stream in streams {
        for u in unpacks(stream).iter().filter(|u| u.vn == 3 && u.vl == 3) {
            for i in 0..u.count {
                let Some(b) = u.data.get(i * 2..i * 2 + 2) else { break };
                out.push(color5551(u16::from_le_bytes([b[0], b[1]])));
            }
        }
    }
    out
}

/// The vertex colours of a PS2 StaticMeshInstance's byte array as stored (RGBA 5551, R low).
pub fn instance_colors_raw(blob: &[u8]) -> Vec<u16> {
    let mut out = Vec::new();
    for stream in &packets(blob) {
        for u in unpacks(stream).iter().filter(|u| u.vn == 3 && u.vl == 3) {
            for i in 0..u.count {
                let Some(b) = u.data.get(i * 2..i * 2 + 2) else { break };
                out.push(u16::from_le_bytes([b[0], b[1]]));
            }
        }
    }
    out
}

/// The vertex colours (B, G, R, A) of a PS2 StaticMeshInstance's byte array, packet by packet:
/// one UNPACK V4-5 per packet, in the order of the mesh's packets. Packets without colours
/// (the one closing each section's list) are left out.
/// The byte array starts with a table of list offsets (first word = offset of the first list,
/// so the table's size: 16 bytes for 2 to 4 lists, 32 for more).
pub fn instance_color_packets(blob: &[u8]) -> Vec<Vec<[u8; 4]>> {
    let start = blob.get(..4).map_or(16, |w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]) as usize);
    packets_from(blob, start).iter().map(|p| colors_of(std::slice::from_ref(p))).filter(|c| !c.is_empty()).collect()
}

/// One vertex of a BSP surface's display list as the file holds it.
#[derive(Debug, Clone, Copy)]
pub struct SurfaceVertex {
    pub position: [f32; 3],
    /// RGBA 5551 as stored (R in the low 5 bits).
    pub color: u16,
    pub uv: [f32; 2],
    pub uv2: [f32; 2],
}

/// The vertices of a BSP surface's display list, packet by packet, with their raw colour and
/// both UV pairs (texture, then lightmap).
pub fn surface_vertices(blob: &[u8]) -> Vec<Vec<SurfaceVertex>> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos + 16 <= blob.len() {
        let qwc = u16::from_le_bytes([blob[pos], blob[pos + 1]]) as usize;
        let end = (pos + 16 + qwc * 16).min(blob.len());
        let mut stream = blob[pos + 8..pos + 16].to_vec();
        stream.extend_from_slice(&blob[pos + 16..end]);
        pos = end;
        let u = unpacks(&stream);
        let (Some(p), Some(c)) = (u.iter().find(|u| u.vn == 2 && u.vl == 0), u.iter().find(|u| u.vn == 3 && u.vl == 3)) else { continue };
        let uv = u.iter().find(|u| u.vn == 1 && u.vl == 0 && u.count >= 2 * p.count);
        let mut packet = Vec::new();
        for i in 0..p.count.min(c.count) {
            let Some(b) = c.data.get(i * 2..i * 2 + 2) else { break };
            let t = |o: usize| uv.map_or(0.0, |t| f32_at(t.data, i * 16 + o));
            packet.push(SurfaceVertex {
                position: [f32_at(p.data, i * 12), f32_at(p.data, i * 12 + 4), f32_at(p.data, i * 12 + 8)],
                color: u16::from_le_bytes([b[0], b[1]]),
                uv: [t(0), t(4)],
                uv2: [t(8), t(12)],
            });
        }
        out.push(packet);
    }
    out
}

/// A BSP surface's display list (no header: DMA tags from the start): each vertex's position
/// (UNPACK V3-32) with its baked colour (UNPACK V4-5) and lightmap UV (the second of the two
/// UV pairs per vertex of the UNPACK V2-32).
pub fn surface_colors(blob: &[u8]) -> Vec<([f32; 3], [u8; 4], [f32; 2])> {
    let mut streams = Vec::new();
    let mut pos = 0;
    while pos + 16 <= blob.len() {
        let qwc = u16::from_le_bytes([blob[pos], blob[pos + 1]]) as usize;
        let end = (pos + 16 + qwc * 16).min(blob.len());
        let mut stream = blob[pos + 8..pos + 16].to_vec();
        stream.extend_from_slice(&blob[pos + 16..end]);
        streams.push(stream);
        pos = end;
    }
    let mut out = Vec::new();
    for stream in &streams {
        let u = unpacks(stream);
        let (Some(p), Some(c)) = (u.iter().find(|u| u.vn == 2 && u.vl == 0), u.iter().find(|u| u.vn == 3 && u.vl == 3)) else { continue };
        let uv = u.iter().find(|u| u.vn == 1 && u.vl == 0 && u.count >= 2 * p.count);
        for i in 0..p.count.min(c.count) {
            let Some(b) = c.data.get(i * 2..i * 2 + 2) else { break };
            let uv2 = uv.map_or([0.0; 2], |t| [f32_at(t.data, i * 16 + 8), f32_at(t.data, i * 16 + 12)]);
            out.push(([f32_at(p.data, i * 12), f32_at(p.data, i * 12 + 4), f32_at(p.data, i * 12 + 8)], color5551(u16::from_le_bytes([b[0], b[1]])), uv2));
        }
    }
    out
}

/// One vertex of a PS2 skinned mesh's display list.
#[derive(Debug, Clone)]
pub struct SkinVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    /// (skeleton bone, weight).
    pub influences: Vec<(u16, f32)>,
}

/// One section (material) of a PS2 skinned mesh: its vertices, packet after packet, and its
/// triangles (indices into `vertices`), in the PC faces' winding.
#[derive(Debug, Clone, Default)]
pub struct SkinSection {
    pub material: u16,
    pub vertices: Vec<SkinVertex>,
    pub triangles: Vec<[usize; 3]>,
}

/// The sections of a PS2 SkeletalMesh, from the bytes after its (empty) common arrays and
/// bone influences. The PC and Xbox meshes have there the attachments (three arrays), then the sections
/// (compact count, 18 bytes each: u16 material, stream and wedge ranges, first face, face
/// count). A PS2 section adds its display list (a byte array: DMA chain closed by a RET tag)
/// and its bone palette (a byte array: skeleton bone of each palette slot).
///
/// Each packet of the list: a 9-quadword header (UNPACK V4-32 at 0: word 3 = address of the
/// index list, top byte of word 7 = its entry count), then with 5 quadwords per vertex:
/// V3-32 positions (address 9), V4-8 pairs at 10 (normal as signed bytes, 127 = 1; then four
/// palette offsets, slot × 3 + 1), V2-32 UVs (12), V4-16 weights (13, 32767 = 1), and the
/// V4-16 index list: output address 0xF9 + 3 × vertex, bit 15 = no triangle ends there, a
/// strip whose even triangles are (a, b, c) and odd ones (b, a, c). Checked against the Xbox
/// mesh of the same build (JonesM: same 521 points, bones and weights, the 1034 faces).
pub fn read_skin_sections(rest: &[u8]) -> Option<Vec<SkinSection>> {
    let mut r = openxiii_package::Reader::new(rest, 0);
    // The attachments: alias names, bone names (compact name indices) and coordinates (12 f32).
    for size in [0, 0, 48] {
        let n = usize::try_from(r.compact().ok()?).ok()?;
        for _ in 0..n {
            if size == 0 {
                r.compact().ok()?;
            } else {
                r.take(size).ok()?;
            }
        }
    }
    let count = r.compact().ok()?;
    if !(1..=64).contains(&count) {
        return None;
    }
    let mut out = Vec::new();
    for _ in 0..count {
        let fields = r.take(18).ok()?;
        let material = u16::from_le_bytes([fields[0], fields[1]]);
        let len = usize::try_from(r.compact().ok()?).ok()?;
        let chain = r.take(len).ok()?;
        let slots = usize::try_from(r.compact().ok()?).ok()?;
        let palette = r.take(slots).ok()?;
        if !is_closed_chain(chain) {
            return None;
        }
        out.push(decode_skin(chain, palette, material));
    }
    Some(out)
}

/// Whether a byte array is a DMA chain of CNT tags closed by a RET tag at its exact end.
fn is_closed_chain(chain: &[u8]) -> bool {
    let mut pos = 0;
    while pos + 16 <= chain.len() {
        let tag = u32::from_le_bytes([chain[pos], chain[pos + 1], chain[pos + 2], chain[pos + 3]]);
        pos += 16 + (tag & 0xFFFF) as usize * 16;
        if (tag >> 28) & 7 == 6 {
            return pos == chain.len();
        }
    }
    false
}

fn decode_skin(chain: &[u8], palette: &[u8], material: u16) -> SkinSection {
    let mut s = SkinSection { material, ..Default::default() };
    let u16_at = |d: &[u8], o: usize| d.get(o..o + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
    for stream in packets_from(chain, 0) {
        let u = unpacks(&stream);
        let (Some(header), Some(pos)) = (u.iter().find(|u| u.vn == 3 && u.vl == 0 && u.count == 9 && u.addr == 0), u.iter().find(|u| u.vn == 2 && u.vl == 0)) else { continue };
        let word = |i: usize| header.data.get(i * 4..i * 4 + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let (list_addr, entries) = (word(3) as u16 & 0x3FF, (word(7) >> 24) as usize);
        let pairs = u.iter().find(|u| u.vn == 3 && u.vl == 2);
        let weights = u.iter().find(|u| u.vn == 3 && u.vl == 1 && u.addr == 13);
        let uvs = u.iter().find(|u| u.vn == 1 && u.vl == 0);
        let Some(list) = u.iter().find(|u| u.vn == 3 && u.vl == 1 && u.addr == list_addr && u.addr != 13) else { continue };
        let first = s.vertices.len();
        let n = pos.count;
        for i in 0..n {
            let pair = pairs.and_then(|p| p.data.get(i * 8..i * 8 + 8));
            let normal = pair.map_or([0.0, 0.0, 1.0], |b| [b[0] as i8 as f32 / 127.0, b[1] as i8 as f32 / 127.0, b[2] as i8 as f32 / 127.0]);
            let mut influences = Vec::new();
            for k in 0..4 {
                let w = weights.map_or(if k == 0 { 32767 } else { 0 }, |w| u16_at(w.data, i * 8 + k * 2));
                let slot = pair.map_or(1, |b| b[4 + k]) as usize;
                if w == 0 || slot == 0 {
                    continue;
                }
                if let Some(&bone) = palette.get((slot - 1) / 3) {
                    influences.push((bone as u16, w as f32 / 32767.0));
                }
            }
            s.vertices.push(SkinVertex {
                position: [f32_at(pos.data, i * 12), f32_at(pos.data, i * 12 + 4), f32_at(pos.data, i * 12 + 8)],
                normal,
                uv: uvs.map_or([0.0; 2], |t| [f32_at(t.data, i * 8), f32_at(t.data, i * 8 + 4)]),
                influences,
            });
        }
        // The list ends at the first entry outside the packet (padding).
        let list: Vec<(usize, bool)> = (0..entries)
            .map_while(|j| {
                let w = u16_at(list.data, j * 2);
                let v = ((w & 0x7FFF) as usize).checked_sub(0xF9)? / 3;
                (v < n).then_some((v, w & 0x8000 != 0))
            })
            .collect();
        for j in 2..list.len() {
            if list[j].1 {
                continue;
            }
            let (a, b, c) = (list[j - 2].0, list[j - 1].0, list[j].0);
            if a == b || b == c || a == c {
                continue;
            }
            s.triangles.push(if j % 2 == 0 { [first + a, first + b, first + c] } else { [first + b, first + a, first + c] });
        }
    }
    s
}
