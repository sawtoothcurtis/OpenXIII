//! Network co-op in lockstep, improved build: the host's screen as its guest sees it in the lobby
//! (lockstep_lobby.rs).
//!
//! The menus are drawn as a list of tiles, triangles and lines ([`HudDraw`]): that list is what
//! crosses the network, not an image, so every page is covered and stays sharp at the guest's own
//! size. Both machines have the same game files (the lobby checks them), so pictures go by
//! name. The improved build also makes pictures while it runs (the menu boxes): those go with a
//! checksum, and a guest that has not made the same one asks for it.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{Arc, Weak};

use openxiii_assets::mod_textures::{self, Mips};

use crate::canvas::HudDraw;
use crate::lockstep::{put_bytes, Reader};

/// Largest list and texture accepted once expanded (bytes).
const SCREEN_MAX: u64 = 8 * 1024 * 1024;
const TEXTURE_MAX: u64 = 80 * 1024 * 1024;
/// Largest side of a texture.
const SIDE_MAX: u32 = 8192;
/// Positions cross in sixteenths of a pixel.
const STEP: f32 = 16.0;

/// The texture of a canvas material: "#canvas:…|texture" is that texture with its blending.
fn texture_of(material: &str) -> &str {
    material.rsplit_once('|').map_or(material, |(_, t)| t)
}

const TILE: u8 = 0;
const TRIANGLE: u8 = 1;
const LINE: u8 = 2;

/// Checksums of the textures made while the game runs, each worked out once.
#[derive(Default)]
pub struct TextureSums(HashMap<String, (Weak<Mips>, u64)>);

impl TextureSums {
    /// The checksum of the texture of material `name`, 0 for one of the game's own.
    fn of(&mut self, name: &str) -> u64 {
        let name = texture_of(name);
        if !mod_textures::is_runtime(name) {
            return 0;
        }
        let Some(mips) = mod_textures::get(name) else { return 0 };
        if let Some((w, sum)) = self.0.get(name) {
            if w.upgrade().is_some_and(|m| Arc::ptr_eq(&m, &mips)) {
                return *sum;
            }
        }
        let sum = texture_sum(&mips);
        self.0.insert(name.to_string(), (Arc::downgrade(&mips), sum));
        sum
    }

    /// The name of the texture with this checksum.
    fn named(&self, sum: u64) -> Option<&str> {
        self.0.iter().find(|(_, (_, s))| *s == sum).map(|(n, _)| n.as_str())
    }
}

fn texture_sum(mips: &Mips) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut mix = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
        h ^= h >> 32;
    };
    if let Some((w, height, rgba)) = mips.first() {
        mix(u64::from(*w) << 32 | u64::from(*height));
        for c in rgba.chunks(8) {
            let mut b = [0u8; 8];
            b[..c.len()].copy_from_slice(c);
            mix(u64::from_le_bytes(b));
        }
    }
    h.max(1)
}

fn deflate(b: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    let _ = e.write_all(b);
    e.finish().unwrap_or_default()
}

fn inflate(b: &[u8], max: u64) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(b).take(max + 1).read_to_end(&mut out).ok()?;
    (out.len() as u64 <= max).then_some(out)
}

/// The list `draws` of a `w` x `h` screen, ready to send. Scenes drawn inside a page (portals)
/// are left out.
pub fn pack_screen(w: u32, h: u32, draws: &[HudDraw], sums: &mut TextureSums) -> Vec<u8> {
    let mut names: Vec<&str> = Vec::new();
    let mut index: HashMap<&str, u16> = HashMap::new();
    let mut body = Vec::new();
    let mut count = 0u32;
    for d in draws {
        let (kind, material, color, flags) = match d {
            HudDraw::Tile { material, color, point, enlarged, glyph, .. } => (TILE, material, color, u8::from(*point) | u8::from(*enlarged) << 1 | u8::from(*glyph) << 2),
            HudDraw::Triangle { material, color, .. } => (TRIANGLE, material, color, 0),
            HudDraw::Line { material, color, .. } => (LINE, material, color, 0),
            HudDraw::Portal { .. } => continue,
        };
        let at = match index.get(&**material) {
            Some(&i) => i,
            None if names.len() < usize::from(u16::MAX) => {
                names.push(material);
                let i = (names.len() - 1) as u16;
                index.insert(material, i);
                i
            }
            None => continue,
        };
        count += 1;
        body.push(kind | flags << 4);
        body.extend_from_slice(&at.to_le_bytes());
        body.extend_from_slice(color);
        let mut places = |v: &[f32]| v.iter().for_each(|v| body.extend_from_slice(&((v * STEP).round() as i32).to_le_bytes()));
        let uv = match d {
            HudDraw::Tile { x1, y1, x2, y2, uv, .. } => {
                places(&[*x1, *y1, *x2, *y2]);
                Some(uv)
            }
            HudDraw::Triangle { p, uv, .. } => {
                places(p.as_flattened());
                Some(uv)
            }
            HudDraw::Line { from, to, .. } => {
                places(&[from[0], from[1], to[0], to[1]]);
                None
            }
            HudDraw::Portal { .. } => None,
        };
        for v in uv.into_iter().flatten() {
            body.extend_from_slice(&v.to_le_bytes());
        }
    }
    let mut out = Vec::new();
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.extend_from_slice(&(names.len() as u16).to_le_bytes());
    for n in names {
        put_bytes(&mut out, n.as_bytes());
        out.extend_from_slice(&sums.of(n).to_le_bytes());
    }
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&body);
    deflate(&out)
}

/// The host's screen received.
#[derive(Default, Clone)]
pub struct Screen {
    pub size: (u32, u32),
    /// Names and checksums (0: a file of the game) of the pictures, then what is drawn with them.
    materials: Vec<(String, u64)>,
    draws: Vec<(u16, HudDraw)>,
}

/// See [`pack_screen`]. None for a damaged list.
pub fn unpack_screen(b: &[u8]) -> Option<Screen> {
    let b = inflate(b, SCREEN_MAX)?;
    let mut r = Reader::new(&b);
    let size = (r.u32()?, r.u32()?);
    if size.0 == 0 || size.1 == 0 {
        return None;
    }
    let mut materials = Vec::new();
    for _ in 0..r.u16()? {
        materials.push((String::from_utf8_lossy(r.bytes()?).into_owned(), r.u64()?));
    }
    let mut draws = Vec::new();
    for _ in 0..r.u32()? {
        let head = r.u8()?;
        let at = r.u16()?;
        if usize::from(at) >= materials.len() {
            return None;
        }
        let color: [u8; 4] = r.take(4)?.try_into().ok()?;
        let mut place = || Some(r.u32()? as i32 as f32 / STEP);
        // Named when it is drawn: the picture may still be on its way.
        let material: Arc<str> = Arc::from("");
        let d = match head & 15 {
            TILE => {
                let [x1, y1, x2, y2] = [place()?, place()?, place()?, place()?];
                let uv = read_uv(&mut r)?;
                let flag = |k: u8| head >> 4 & k != 0;
                HudDraw::Tile { x1, y1, x2, y2, uv, material, color, point: flag(1), enlarged: flag(2), glyph: flag(4) }
            }
            TRIANGLE => {
                let p = [[place()?, place()?], [place()?, place()?], [place()?, place()?]];
                HudDraw::Triangle { p, uv: read_uv(&mut r)?, material, color }
            }
            LINE => HudDraw::Line { from: [place()?, place()?], to: [place()?, place()?], material, color },
            _ => return None,
        };
        draws.push((at, d));
    }
    Some(Screen { size, materials, draws })
}

fn read_uv(r: &mut Reader) -> Option<[f32; 4]> {
    Some([f32::from_bits(r.u32()?), f32::from_bits(r.u32()?), f32::from_bits(r.u32()?), f32::from_bits(r.u32()?)])
}

/// Name of a texture received from the host.
fn received_name(sum: u64) -> String {
    format!("Mod.Lobby.{sum:016x}")
}

impl Screen {
    /// The list to draw on a `w` x `h` window: the host's screen as large as it fits, centred on
    /// white. The second value: checksums of the pictures this machine has to ask for (what uses
    /// them is left out until they are here).
    pub fn draws(&self, w: f32, h: f32, sums: &mut TextureSums) -> (Vec<HudDraw>, Vec<u64>) {
        let mut missing = Vec::new();
        let names: Vec<Option<Arc<str>>> = self
            .materials
            .iter()
            .map(|(name, sum)| {
                if *sum == 0 || sums.of(name) == *sum {
                    return Some(Arc::from(name.as_str()));
                }
                let received = received_name(*sum);
                if mod_textures::is_runtime(&received) {
                    let texture = texture_of(name);
                    return Some(Arc::from(format!("{}{received}", &name[..name.len() - texture.len()])));
                }
                missing.push(*sum);
                None
            })
            .collect();
        let (sw, sh) = (self.size.0 as f32, self.size.1 as f32);
        let k = (w / sw).min(h / sh);
        let origin = [((w - sw * k) / 2.0).round(), ((h - sh * k) / 2.0).round()];
        let fill = |x1: f32, y1: f32, x2: f32, y2: f32| solid([x1, y1, x2, y2], [255, 255, 255, 255]);
        let mut out = vec![fill(0.0, 0.0, w, h)];
        for (at, d) in &self.draws {
            let Some(name) = &names[usize::from(*at)] else { continue };
            let mut d = d.clone();
            if let HudDraw::Tile { material, .. } | HudDraw::Triangle { material, .. } | HudDraw::Line { material, .. } = &mut d {
                *material = name.clone();
            }
            if k != 1.0 || origin != [0.0, 0.0] {
                crate::gui::place_scaled(&mut d, k, origin);
            }
            out.push(d);
        }
        // What the host draws past its own edges stays off the bands around it, white as the menus' page.
        if origin[0] > 0.0 {
            out.push(fill(0.0, 0.0, origin[0], h));
            out.push(fill(w - origin[0], 0.0, w, h));
        }
        if origin[1] > 0.0 {
            out.push(fill(0.0, 0.0, w, origin[1]));
            out.push(fill(0.0, h - origin[1], w, h));
        }
        (out, missing)
    }
}

/// A plain rectangle (x1, y1, x2, y2), colour B, G, R, A.
pub fn solid([x1, y1, x2, y2]: [f32; 4], color: [u8; 4]) -> HudDraw {
    HudDraw::Tile { x1, y1, x2, y2, uv: [0.0, 0.0, 1.0, 1.0], material: Arc::from("#canvas:2:0:127|#white"), color, point: false, enlarged: false, glyph: false }
}

/// Host: the texture with this checksum among those of the screens sent, to pack elsewhere
/// ([`pack_texture`]; a large one takes a while).
pub fn texture_to_send(sum: u64, sums: &TextureSums) -> Option<(Arc<Mips>, bool)> {
    let name = sums.named(sum)?;
    Some((mod_textures::get(name)?, mod_textures::is_fine(name)))
}

pub fn pack_texture(sum: u64, mips: &Mips, fine: bool) -> Vec<u8> {
    let Some((w, h, rgba)) = mips.first() else { return Vec::new() };
    let mut out = sum.to_le_bytes().to_vec();
    out.push(u8::from(fine));
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.extend_from_slice(rgba);
    deflate(&out)
}

/// Guest: a texture received, kept for the screens that use it. False: damaged.
pub fn take_texture(b: &[u8]) -> bool {
    (|| {
        let b = inflate(b, TEXTURE_MAX)?;
        let mut r = Reader::new(&b);
        let (sum, fine, w, h) = (r.u64()?, r.u8()? != 0, r.u32()?, r.u32()?);
        if w == 0 || h == 0 || w > SIDE_MAX || h > SIDE_MAX {
            return None;
        }
        let rgba = r.take(w as usize * h as usize * 4)?.to_vec();
        let mips = mod_textures::mips(w, h, rgba);
        if texture_sum(&mips) != sum {
            return None;
        }
        let name = received_name(sum);
        if fine {
            mod_textures::set_runtime_fine(&name, mips);
        } else {
            mod_textures::set_runtime(&name, mips);
        }
        Some(name)
    })()
    .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(x: f32, material: &str) -> HudDraw {
        HudDraw::Tile { x1: x, y1: 2.5, x2: x + 10.0, y2: 12.0, uv: [0.0, 0.25, 1.0, 0.75], material: Arc::from(material), color: [1, 2, 3, 4], point: true, enlarged: false, glyph: true }
    }

    fn text(d: &[HudDraw]) -> Vec<String> {
        d.iter().map(|d| format!("{d:?}")).collect()
    }

    /// At the guest's own size equal to the host's, the same list is drawn after the white
    /// background; damaged data is refused, never a panic.
    #[test]
    fn a_screen_comes_back_the_same() {
        let sent = vec![
            tile(-3.25, "XIIIMenuStart.A"),
            HudDraw::Triangle { p: [[1.0, 2.0], [3.5, 4.0], [5.0, 6.0]], uv: [0.0, 0.0, 1.0, 1.0], material: Arc::from("#white"), color: [9, 9, 9, 255] },
            HudDraw::Line { from: [0.0, 1.0], to: [7.0, 8.0], material: Arc::from("#canvasline:1:0"), color: [5, 6, 7, 8] },
            tile(40.0, "XIIIMenuStart.A"),
        ];
        let packed = pack_screen(640, 480, &sent, &mut TextureSums::default());
        let (drawn, missing) = unpack_screen(&packed).unwrap().draws(640.0, 480.0, &mut TextureSums::default());
        assert_eq!(text(&drawn[1..]), text(&sent));
        assert!(missing.is_empty());
        for cut in 0..packed.len() {
            assert!(unpack_screen(&packed[..cut]).is_none_or(|s| s.draws.len() <= sent.len()));
        }
        let raw = inflate(&packed, SCREEN_MAX).unwrap();
        for cut in 0..raw.len() {
            assert!(unpack_screen(&deflate(&raw[..cut])).is_none(), "cut at {cut}");
        }
    }

    /// Another window shape: the host's screen whole, centred, with white bands.
    #[test]
    fn a_screen_fits_another_window() {
        let packed = pack_screen(640, 480, &[tile(0.0, "A.B")], &mut TextureSums::default());
        let (drawn, _) = unpack_screen(&packed).unwrap().draws(1920.0, 960.0, &mut TextureSums::default());
        let HudDraw::Tile { x1, y1, x2, .. } = &drawn[1] else { panic!() };
        assert_eq!((*x1, *y1, *x2), (320.0, 5.0, 340.0));
        assert_eq!(drawn.len(), 4, "the background, the tile and both bands");
    }

    /// A picture made while the game runs: drawn at once by a machine that made the same one,
    /// asked for otherwise, drawn once received; a damaged one is refused.
    #[test]
    fn pictures_made_by_the_game_are_asked_for() {
        let rgba: Vec<u8> = (0..16 * 8 * 4).map(|i| i as u8).collect();
        mod_textures::set_runtime("Mod.TestLobbyBox", mod_textures::mips(16, 8, rgba.clone()));
        let mut host = TextureSums::default();
        let packed = pack_screen(640, 480, &[tile(0.0, "#canvas:2:0:127|Mod.TestLobbyBox"), tile(1.0, "A.B")], &mut host);
        let screen = unpack_screen(&packed).unwrap();
        let mut guest = TextureSums::default();
        assert!(screen.draws(640.0, 480.0, &mut guest).1.is_empty(), "the same picture here");
        // This machine's own one is different.
        let sum = screen.materials[0].1;
        let (mips, fine) = texture_to_send(sum, &host).unwrap();
        mod_textures::set_runtime("Mod.TestLobbyBox", mod_textures::mips(16, 8, vec![7; 16 * 8 * 4]));
        let (drawn, missing) = screen.draws(640.0, 480.0, &mut guest);
        assert_eq!((drawn.len(), missing), (2, vec![sum]));
        let sent = pack_texture(sum, &mips, fine);
        assert!(!take_texture(&pack_texture(sum ^ 1, &mips, fine)), "another checksum");
        assert!(!take_texture(&sent[..sent.len() / 2]));
        assert!(take_texture(&sent));
        let (drawn, missing) = screen.draws(640.0, 480.0, &mut guest);
        assert_eq!((drawn.len(), missing.len()), (3, 0));
        assert!(matches!(&drawn[1], HudDraw::Tile { material, .. } if **material == *format!("#canvas:2:0:127|{}", received_name(sum))));
        mod_textures::remove_runtime("Mod.TestLobbyBox");
        mod_textures::remove_runtime(&received_name(sum));
    }
}
