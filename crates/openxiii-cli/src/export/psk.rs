//! ActorX PSK (mesh and skeleton) and PSA (animations), the formats of the Unreal Engine 2
//! editors and of Blender's "io_scene_psk_psa" add-on. Unreal units, the quaternions as the game
//! stores them (the root as is, the other bones conjugated), raw influences.
//!
//! An ActorX file is the mirror image, across the XZ plane, of what the engine holds: the
//! editors mirror a PSK or PSA back when they import it, and the other exporters of Unreal
//! meshes write them that way. So do these: a PSA written here fits the armature of a PSK made
//! by another tool, and the other way round.

use super::anim::{animation_sets, engine_locals, link, q_conj, q_mul, sequence_frames};
use super::file_name;
use openxiii_assets::skeletal::SkeletalMesh;
use openxiii_assets::static_mesh::StaticMesh;
use openxiii_package::library::Library;
use openxiii_package::Package;
use std::path::Path;

const TYPE_FLAG: i32 = 1_999_801;

fn chunk(out: &mut Vec<u8>, id: &str, size: usize, count: usize) {
    let mut name = [0u8; 20];
    name[..id.len()].copy_from_slice(id.as_bytes());
    out.extend_from_slice(&name);
    out.extend_from_slice(&TYPE_FLAG.to_le_bytes());
    out.extend_from_slice(&(size as i32).to_le_bytes());
    out.extend_from_slice(&(count as i32).to_le_bytes());
}

fn fixed_name(out: &mut Vec<u8>, name: &str) {
    let mut b = [0u8; 64];
    let n = name.as_bytes();
    b[..n.len().min(63)].copy_from_slice(&n[..n.len().min(63)]);
    out.extend_from_slice(&b);
}

fn f32s(out: &mut Vec<u8>, v: &[f32]) {
    v.iter().for_each(|x| out.extend_from_slice(&x.to_le_bytes()));
}

fn i32s(out: &mut Vec<u8>, v: &[i32]) {
    v.iter().for_each(|x| out.extend_from_slice(&x.to_le_bytes()));
}

pub struct Bone {
    pub name: String,
    pub parent: usize,
    pub children: i32,
    pub q: [f32; 4],
    pub t: [f32; 3],
}

/// The 120-byte VBone / FNamedBoneBinary records.
fn bones(out: &mut Vec<u8>, id: &str, bones: &[Bone]) {
    chunk(out, id, 120, bones.len());
    for b in bones {
        fixed_name(out, &b.name);
        i32s(out, &[0, b.children, b.parent as i32]);
        f32s(out, &b.q);
        f32s(out, &b.t);
        f32s(out, &[0.0, 0.0, 0.0, 0.0]);
    }
}

/// A point or an offset of the engine, in the file.
fn file_vector(v: [f32; 3]) -> [f32; 3] {
    [v[0], -v[1], v[2]]
}

/// A rotation of the engine, in the file: the same turn seen in the mirror.
fn file_rotation(q: [f32; 4]) -> [f32; 4] {
    [-q[0], q[1], -q[2], q[3]]
}

fn skeleton(mesh: &SkeletalMesh, package: &Package) -> Vec<Bone> {
    let n = mesh.bones.len();
    let parent = |i: usize| if i == 0 || mesh.bones[i].parent as usize >= i { 0 } else { mesh.bones[i].parent as usize };
    (0..n)
        .map(|i| Bone {
            name: package.name(mesh.bones[i].name).to_string(),
            parent: parent(i),
            children: (1..n).filter(|&k| k != i && parent(k) == i).count() as i32,
            q: file_rotation(mesh.bones[i].orientation),
            t: file_vector(mesh.bones[i].position),
        })
        .collect()
}

/// The engine's geometry; `write_psk` mirrors it into the file.
struct Geometry {
    points: Vec<[f32; 3]>,
    /// (point, u, v, material)
    wedges: Vec<(u32, [f32; 2], u8)>,
    /// (wedges, material)
    faces: Vec<([u32; 3], u8)>,
    materials: Vec<String>,
    /// (weight, point, bone)
    weights: Vec<(f32, i32, i32)>,
}

fn write_psk(path: &Path, g: &Geometry, skeleton: &[Bone]) -> std::io::Result<()> {
    let mut out = Vec::new();
    chunk(&mut out, "ACTRHEAD", 0, 0);
    chunk(&mut out, "PNTS0000", 12, g.points.len());
    for p in &g.points {
        f32s(&mut out, &file_vector(*p));
    }
    let wide = g.wedges.len() > 65_536;
    chunk(&mut out, if wide { "VTXW3200" } else { "VTXW0000" }, 16, g.wedges.len());
    for (point, uv, material) in &g.wedges {
        if wide {
            out.extend_from_slice(&point.to_le_bytes());
        } else {
            out.extend_from_slice(&(*point as u16).to_le_bytes());
            out.extend_from_slice(&[0, 0]);
        }
        f32s(&mut out, uv);
        out.extend_from_slice(&[*material, 0, 0, 0]);
    }
    if wide {
        chunk(&mut out, "FACE3200", 18, g.faces.len());
    } else {
        chunk(&mut out, "FACE0000", 12, g.faces.len());
    }
    for (w, material) in &g.faces {
        // Mirrored points turn a face over: the corners go round the other way.
        for &i in &[w[0], w[2], w[1]] {
            if wide {
                out.extend_from_slice(&i.to_le_bytes());
            } else {
                out.extend_from_slice(&(i as u16).to_le_bytes());
            }
        }
        out.extend_from_slice(&[*material, 0]);
        out.extend_from_slice(&1u32.to_le_bytes());
    }
    chunk(&mut out, "MATT0000", 88, g.materials.len());
    for (i, m) in g.materials.iter().enumerate() {
        fixed_name(&mut out, m);
        i32s(&mut out, &[i as i32, 0, 0, 0, 0, 0]);
    }
    bones(&mut out, "REFSKELT", skeleton);
    chunk(&mut out, "RAWWEIGHTS", 12, g.weights.len());
    for (w, p, b) in &g.weights {
        f32s(&mut out, &[*w]);
        i32s(&mut out, &[*p, *b]);
    }
    std::fs::write(path, out)
}

fn material_index(materials: &mut Vec<String>, name: String) -> u8 {
    match materials.iter().position(|m| *m == name) {
        Some(i) => i as u8,
        None => {
            materials.push(name);
            (materials.len() - 1).min(255) as u8
        }
    }
}

/// A SkeletalMesh as PSK (mesh + skeleton, unless `mesh` is false) and its animations as PSA.
#[allow(clippy::too_many_arguments)]
pub fn write_skeletal(
    dir: &Path,
    base: &str,
    library: &mut Library,
    stem: &str,
    package: &Package,
    data: &[u8],
    index: usize,
    material_name: &dyn Fn(i32) -> Option<String>,
    mesh_file: bool,
    animations: bool,
    wanted: Option<&[String]>,
    all_sets: bool,
    written: &mut Vec<std::path::PathBuf>,
) -> Result<usize, String> {
    let mesh = SkeletalMesh::read(package, data, index).map_err(|e| e.to_string())?;
    let skeleton = skeleton(&mesh, package);
    if mesh_file {
        let mut g = Geometry { points: mesh.points.clone(), wedges: Vec::new(), faces: Vec::new(), materials: Vec::new(), weights: Vec::new() };
        let mut face_material = Vec::new();
        for f in &mesh.faces {
            let name = material_name(mesh.face_texture(f.material)).unwrap_or_else(|| "none".into());
            face_material.push(material_index(&mut g.materials, file_name(&name)));
        }
        let mut wedge_material = vec![0u8; mesh.wedges.len()];
        for (f, &m) in mesh.faces.iter().zip(&face_material) {
            for &w in &f.wedges {
                if let Some(x) = wedge_material.get_mut(w as usize) {
                    *x = m;
                }
            }
        }
        g.wedges = mesh.wedges.iter().zip(&wedge_material).map(|(w, &m)| (w.point as u32, w.uv, m)).collect();
        g.faces = mesh.faces.iter().zip(&face_material).map(|(f, &m)| (f.wedges.map(|w| w as u32), m)).collect();
        for (p, inf) in mesh.influences.iter().enumerate() {
            // An influence of a bone the skeleton does not have moves nothing in the game.
            let known = || inf.iter().filter(|&&(b, _)| (b as usize) < skeleton.len());
            if known().next().is_none() {
                g.weights.push((1.0, p as i32, 0));
            }
            for &(b, w) in known() {
                g.weights.push((w, p as i32, b as i32));
            }
        }
        let path = dir.join(format!("{base}.psk"));
        write_psk(&path, &g, &skeleton).map_err(|e| e.to_string())?;
        written.push(path);
    }
    if !animations {
        return Ok(0);
    }

    // PSA: every sequence of every set, the keys of every bone of this skeleton.
    let mut infos = Vec::new();
    let mut keys = Vec::new();
    // Per set: whether it is the mesh's own, and the first frame of each of its sequences.
    let mut sets: Vec<(bool, Vec<usize>)> = Vec::new();
    let mut set_of = Vec::new();
    for anims in animation_sets(library, stem, package, &mesh, all_sets) {
        let names: Vec<String> = skeleton.iter().map(|b| b.name.clone()).collect();
        let link = link(&names, &anims);
        sets.push((anims.default, Vec::new()));
        for s in 0..anims.sequences.len() {
            let name = anims.clip_name(s);
            if anims.animation.moves.get(s).is_none() || wanted.is_some_and(|w| !w.iter().any(|x| x.eq_ignore_ascii_case(&name))) {
                continue;
            }
            let (count, rate) = sequence_frames(&anims.animation, s);
            let first = keys.len() / skeleton.len().max(1);
            for f in 0..count {
                // The keys as the engine reads them; `psa` mirrors them like the skeleton.
                for (q, t) in engine_locals(&mesh, &link, &anims, s, f as f32) {
                    keys.push((t, q));
                }
            }
            sets.last_mut().unwrap().1.push(first);
            set_of.push(sets.len() - 1);
            infos.push((name, count, rate, first));
        }
    }
    if infos.is_empty() {
        return Ok(0);
    }
    let fixed: Vec<usize> = (0..mesh.bones.len()).filter(|&b| mesh.bones[b].flags & 1 != 0).collect();
    let config = remove_tracks(infos.iter().map(|i| i.0.as_str()), &fixed);

    // Where each set of animations keeps the face bones is not always where the reference pose of
    // this mesh has them (a jaw a few degrees off, other eyebrows): the game shows the animated
    // face, an editor shows the two side by side. The PSA holds the face as the reference pose
    // does when nothing moves it, and keeps what the animations add (a blink, an open jaw); the
    // keys exactly as the game plays them go in a second file, "-game". Each set is measured on
    // its own: the sets of the scripted scenes were made on other faces than the common ones.
    let n = skeleton.len();
    let turns: Vec<Vec<(usize, [f32; 4])>> = sets
        .iter()
        .map(|set| {
            fixed
                .iter()
                .filter_map(|&b| {
                    let rest = mesh.bones[b].orientation;
                    let held = usual_rotation(set.1.iter().map(|&first| keys[first * n + b].1), rest)?;
                    (angle_between(held, rest) > REST_FACE_ANGLE).then(|| (b, q_mul(rest, q_conj(held))))
                })
                .collect()
        })
        .collect();
    let mut files = vec![(format!("{base}.psa"), format!("{base}.config"), psa(&skeleton, &infos, &keys, &|i| &turns[set_of[i]]))];
    if turns.iter().any(|t| !t.is_empty()) {
        files.push((format!("{base}-game.psa"), format!("{base}-game.config"), psa(&skeleton, &infos, &keys, &|_| &[])));
    }
    for (name, config_name, bytes) in files {
        let path = dir.join(name);
        std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
        written.push(path);
        if let Some(config) = &config {
            let path = dir.join(config_name);
            std::fs::write(&path, config).map_err(|e| e.to_string())?;
            written.push(path);
        }
    }
    Ok(infos.len())
}

/// Below this angle (radians, half a degree) the animations hold a face bone as the reference
/// pose does.
const REST_FACE_ANGLE: f32 = 0.008_726_646;

fn angle_between(a: [f32; 4], b: [f32; 4]) -> f32 {
    let dot: f32 = a.iter().zip(&b).map(|(x, y)| x * y).sum();
    2.0 * dot.abs().min(1.0).acos()
}

/// Where a set of animations keeps a face bone when nothing moves it, from the first key of
/// each of its sequences (rotations compared to a thousandth): the rotation three quarters of
/// them hold; failing that (a set made of a few expressions), the one nearest to `rest` among
/// those at least two sequences hold.
fn usual_rotation(rotations: impl Iterator<Item = [f32; 4]>, rest: [f32; 4]) -> Option<[f32; 4]> {
    let mut seen: std::collections::HashMap<[i32; 4], (usize, [f32; 4])> = std::collections::HashMap::new();
    let mut total = 0;
    for q in rotations {
        let sign = if q[3] < 0.0 { -1.0 } else { 1.0 };
        let key = q.map(|x| (x * sign * 1000.0).round() as i32);
        seen.entry(key).or_insert((0, q)).0 += 1;
        total += 1;
    }
    let mut held: Vec<(usize, [f32; 4])> = seen.into_values().collect();
    held.sort_by(|a, b| b.0.cmp(&a.0).then(angle_between(a.1, rest).total_cmp(&angle_between(b.1, rest))));
    let (count, most) = *held.first()?;
    if count * 4 >= total * 3 {
        return Some(most);
    }
    held.into_iter().filter(|(count, _)| *count >= 2).map(|(_, q)| q).min_by(|a, b| angle_between(*a, rest).total_cmp(&angle_between(*b, rest)))
}

/// A PSA file: the skeleton, the sequences (name, frames, rate, first frame) and the engine's
/// keys, one per bone and frame, mirrored into the file. `turns` gives, for a sequence, the
/// bones whose keys take a rotation first.
fn psa<'a>(skeleton: &[Bone], infos: &[(String, usize, f32, usize)], keys: &[([f32; 3], [f32; 4])], turns: &dyn Fn(usize) -> &'a [(usize, [f32; 4])]) -> Vec<u8> {
    let n = skeleton.len();
    let mut out = Vec::new();
    chunk(&mut out, "ANIMHEAD", 0, 0);
    bones(&mut out, "BONENAMES", skeleton);
    chunk(&mut out, "ANIMINFO", 168, infos.len());
    for (name, count, rate, first) in infos {
        fixed_name(&mut out, name);
        fixed_name(&mut out, "None");
        i32s(&mut out, &[n as i32, 0, 0, (*count * n) as i32]);
        f32s(&mut out, &[1.0, *count as f32, *rate]);
        i32s(&mut out, &[0, *first as i32, *count as i32]);
    }
    chunk(&mut out, "ANIMKEYS", 32, keys.len());
    // The sequences follow one another in the keys.
    for (i, (_, count, _, first)) in infos.iter().enumerate() {
        let turns = turns(i);
        for (k, (t, q)) in keys[first * n..(first + count) * n].iter().enumerate() {
            let q = match turns.iter().find(|(b, _)| *b == k % n.max(1)) {
                Some((_, turn)) => q_mul(*turn, *q),
                None => *q,
            };
            f32s(&mut out, &file_vector(*t));
            f32s(&mut out, &file_rotation(q));
            f32s(&mut out, &[1.0]);
        }
    }
    out
}

/// The ".config" file read next to a PSA (the UE Viewer layout, which io_scene_psk_psa follows):
/// its [RemoveTracks] section drops the position track of the bones the engine keeps at their
/// reference position, in every sequence. A PSA key always carries a position, the one of the
/// mesh it was exported with; without this file the face of another character would be pulled
/// to those positions, where the engine leaves each face its own.
fn remove_tracks<'a>(sequences: impl Iterator<Item = &'a str>, fixed: &[usize]) -> Option<String> {
    if fixed.is_empty() {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    let mut out = String::from("[RemoveTracks]\r\n");
    for name in sequences {
        // One key per name, whatever its case, and only names an INI key can hold.
        let plain = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || " ._-".contains(c)) && !name.starts_with(' ');
        if plain && seen.insert(name.to_ascii_lowercase()) {
            for b in fixed {
                out.push_str(&format!("{name}.{b}=trans\r\n"));
            }
        }
    }
    Some(out)
}

/// A StaticMesh as PSK: one "Root" bone, every point weighted to it.
pub fn write_static(dir: &Path, base: &str, package: &Package, data: &[u8], index: usize, material_name: &dyn Fn(i32) -> Option<String>, written: &mut Vec<std::path::PathBuf>) -> Result<(), String> {
    let mesh = StaticMesh::read(package, data, index).map_err(|e| e.to_string())?;
    let uvs = mesh.uvs.first().filter(|u| u.len() == mesh.positions.len()).cloned().unwrap_or_else(|| vec![[0.0; 2]; mesh.positions.len()]);
    let mut g = Geometry { points: mesh.positions.clone(), wedges: Vec::new(), faces: Vec::new(), materials: Vec::new(), weights: Vec::new() };
    let mut vertex_material = vec![0u8; mesh.positions.len()];
    for (i, section) in mesh.sections.iter().enumerate() {
        let name = mesh.materials.get(i).and_then(|&r| (r != 0).then(|| material_name(r)).flatten()).unwrap_or_else(|| "none".into());
        let m = material_index(&mut g.materials, file_name(&name));
        for t in mesh.section_triangles(section) {
            if t.iter().all(|&v| (v as usize) < mesh.positions.len()) {
                t.iter().for_each(|&v| vertex_material[v as usize] = m);
                g.faces.push((t.map(|v| v as u32), m));
            }
        }
    }
    g.wedges = (0..mesh.positions.len()).map(|v| (v as u32, uvs[v], vertex_material[v])).collect();
    g.weights = (0..mesh.positions.len()).map(|p| (1.0, p as i32, 0)).collect();
    let root = [Bone { name: "Root".into(), parent: 0, children: 0, q: [0.0, 0.0, 0.0, 1.0], t: [0.0; 3] }];
    let path = dir.join(format!("{base}.psk"));
    write_psk(&path, &g, &root).map_err(|e| e.to_string())?;
    written.push(path);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::anim::{q_mul, q_rotate};
    use super::{angle_between, file_rotation, file_vector, remove_tracks, usual_rotation};

    /// Three quarters of the sequences decide; otherwise the rotation nearest to the reference
    /// pose among those two sequences share; a rotation met once never counts.
    #[test]
    fn the_usual_rotation_of_a_set() {
        let a = [0.0, 0.0, 0.0, 1.0];
        let b = [0.0, 0.0, 0.5f32.sqrt(), 0.5f32.sqrt()];
        let c = [0.0, 0.0, 0.1f32.sin(), 0.1f32.cos()];
        let held = usual_rotation([a, [0.0, 0.0, 0.0, -1.0], a, b].into_iter(), b).unwrap();
        assert!(angle_between(held, a) < 1e-4);
        let held = usual_rotation([b, b, b, c, c, a].into_iter(), a).unwrap();
        assert!(angle_between(held, c) < 1e-4);
        assert!(usual_rotation([a, b].into_iter(), a).is_none());
        assert!((angle_between(a, b) - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
    }

    /// One "sequence.bone=trans" line per fixed bone and sequence; a name met twice (in any
    /// case) or one an INI key cannot hold is left out; no fixed bone, no file.
    #[test]
    fn the_config_drops_the_position_of_the_fixed_bones() {
        let names = ["Run", "JonesSpeA.Wait", "run", "bad=name"];
        let config = remove_tracks(names.iter().copied(), &[15, 16]).unwrap();
        assert_eq!(config, "[RemoveTracks]\r\nRun.15=trans\r\nRun.16=trans\r\nJonesSpeA.Wait.15=trans\r\nJonesSpeA.Wait.16=trans\r\n");
        assert!(remove_tracks(names.iter().copied(), &[]).is_none());
    }

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-5)
    }

    /// Turning in the file is the mirror image of turning in the engine, for one rotation and
    /// for a chain of two; a rotation left as the engine stores it is not.
    #[test]
    fn the_file_is_the_mirror_image_of_the_engine() {
        let s = 0.5f32.sqrt();
        let rotations = [[0.0, 0.0, -s, -s], [0.5, -0.5, 0.5, -0.5], [0.182_574_2, 0.365_148_4, 0.547_722_6, 0.730_296_7]];
        let v = [1.0, 2.0, 3.0];
        for q in rotations {
            assert!(close(q_rotate(file_rotation(q), file_vector(v)), file_vector(q_rotate(q, v))));
            for p in rotations {
                let chained = q_mul(q, p);
                assert!(close(q_rotate(q_mul(file_rotation(q), file_rotation(p)), file_vector(v)), file_vector(q_rotate(chained, v))));
            }
        }
        let q = rotations[2];
        assert!(!close(q_rotate(q, file_vector(v)), file_vector(q_rotate(q, v))));
    }
}
