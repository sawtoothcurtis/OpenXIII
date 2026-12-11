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

// ---- Sets of animations with bones of their own ----
//
// A set of animations lists its own bones, in its own order, which need not be the mesh's: a
// set can add bones the mesh does not have (a held object, face bones) or list them in another
// order. An editor appends a PSA to a set by the set's bone list: a PSA made on the mesh's own
// bones does not fit such a set.

/// The bones of a set of animations, in the set's order, as a PSK or PSA lists them. A bone the
/// mesh has keeps the mesh's reference pose; a bone only the set has takes its first key.
pub fn set_skeleton(anims: &super::anim::Animations, mesh: &SkeletalMesh, package: &Package) -> Vec<Bone> {
    let mesh_names: Vec<String> = mesh.bones.iter().map(|b| package.name(b.name).to_string()).collect();
    let n = anims.animation.bones.len();
    let parent = |i: usize| {
        let p = anims.animation.bones[i].2;
        if i == 0 || p < 0 || p as usize >= i {
            0
        } else {
            p as usize
        }
    };
    (0..n)
        .map(|i| {
            let name = anims.package.name(anims.animation.bones[i].0).to_string();
            let (q, t) = match mesh_names.iter().position(|m| m.eq_ignore_ascii_case(&name)) {
                Some(b) => (mesh.bones[b].orientation, mesh.bones[b].position),
                None => first_key(anims, i),
            };
            Bone { name, parent: parent(i), children: (1..n).filter(|&k| k != i && parent(k) == i).count() as i32, q: file_rotation(q), t: file_vector(t) }
        })
        .collect()
}

/// The first key of a bone in a set (its pose at the start of the first sequence that moves it).
fn first_key(anims: &super::anim::Animations, bone: usize) -> ([f32; 4], [f32; 3]) {
    anims
        .animation
        .moves
        .iter()
        .find_map(|m| openxiii_vm::skel::sample(m, bone, 0.0))
        .map_or(([0.0, 0.0, 0.0, 1.0], [0.0; 3]), |p| (p.rotation, p.position))
}

/// Whether a set's bones are not the mesh's, name for name and in the same order.
pub fn set_differs(anims: &super::anim::Animations, skeleton: &[Bone]) -> bool {
    anims.animation.bones.len() != skeleton.len()
        || anims.animation.bones.iter().zip(skeleton).any(|(a, b)| !anims.package.name(a.0).eq_ignore_ascii_case(&b.name))
}

/// The game's keys of one sequence of a set, every bone of the set in the set's order, as the
/// engine reads them: a bone the mesh has as `engine_locals` gives it, a bone only the set has
/// straight from its track.
fn set_keys(anims: &super::anim::Animations, mesh: &SkeletalMesh, package: &Package, s: usize, frame: f32) -> Vec<([f32; 3], [f32; 4])> {
    let mesh_names: Vec<String> = mesh.bones.iter().map(|b| package.name(b.name).to_string()).collect();
    let link = link(&mesh_names, anims);
    let locals = engine_locals(mesh, &link, anims, s, frame);
    let first = anims.sequences.iter().position(|n| n.eq_ignore_ascii_case(&anims.sequences[s])).unwrap_or(s);
    let movement = anims.animation.moves.get(first);
    let frames = anims.animation.sequences[first].num_frames;
    let fraction = if frames > 0 { (frame / frames as f32).clamp(0.0, 1.0) } else { 0.0 };
    (0..anims.animation.bones.len())
        .map(|i| {
            let name = anims.package.name(anims.animation.bones[i].0);
            match mesh_names.iter().position(|m| m.eq_ignore_ascii_case(name)) {
                Some(b) => (locals[b].1, locals[b].0),
                None => {
                    let pose = movement.filter(|m| !m.tracks.is_empty()).and_then(|m| openxiii_vm::skel::sample(m, i, fraction * m.track_time));
                    let (q, t) = pose.map_or_else(|| first_key(anims, i), |p| (p.rotation, p.position));
                    (t, q)
                }
            }
        })
        .collect()
}

/// For each set whose bones are not the mesh's: `<base>.<set>.psk`, the mesh on the set's
/// skeleton (the bones only the set has weigh nothing), and `<base>.<set>.psa`, the set's
/// sequences with the game's keys on that skeleton. A PSA exported from that PSK's armature has
/// the set's bones in the set's order, the way an editor appends it to the set.
#[allow(clippy::too_many_arguments)]
pub fn write_set_rigs(
    dir: &Path,
    base: &str,
    library: &mut Library,
    stem: &str,
    package: &Package,
    data: &[u8],
    index: usize,
    material_name: &dyn Fn(i32) -> Option<String>,
    all_sets: bool,
    written: &mut Vec<std::path::PathBuf>,
) -> Result<usize, String> {
    let mesh = SkeletalMesh::read(package, data, index).map_err(|e| e.to_string())?;
    let skeleton = skeleton(&mesh, package);
    let mut count = 0;
    for anims in animation_sets(library, stem, package, &mesh, all_sets) {
        if !set_differs(&anims, &skeleton) {
            continue;
        }
        let set = set_skeleton(&anims, &mesh, package);
        // Mesh bones the set does not list come after the set's own, so the mesh keeps its weights.
        let mut rig = set;
        let extra: Vec<usize> = (0..skeleton.len()).filter(|&b| !rig.iter().any(|s| s.name.eq_ignore_ascii_case(&skeleton[b].name))).collect();
        for &b in &extra {
            let parent_name = &skeleton[skeleton[b].parent].name;
            let parent = rig.iter().position(|s| s.name.eq_ignore_ascii_case(parent_name)).unwrap_or(0);
            rig.push(Bone { name: skeleton[b].name.clone(), parent, children: 0, q: skeleton[b].q, t: skeleton[b].t });
        }
        let total = rig.len();
        for i in 0..total {
            rig[i].children = (1..total).filter(|&k| k != i && rig[k].parent == i).count() as i32;
        }
        let to_rig: Vec<usize> = skeleton.iter().map(|b| rig.iter().position(|r| r.name.eq_ignore_ascii_case(&b.name)).unwrap_or(0)).collect();
        let label = file_name(&anims.label);

        let mut g = mesh_geometry(&mesh, material_name);
        for w in &mut g.weights {
            w.2 = to_rig.get(w.2 as usize).copied().unwrap_or(0) as i32;
        }
        let path = dir.join(format!("{base}.{label}.psk"));
        write_psk(&path, &g, &rig).map_err(|e| e.to_string())?;
        written.push(path);

        let mut infos = Vec::new();
        let mut keys = Vec::new();
        for s in 0..anims.sequences.len() {
            if anims.animation.moves.get(s).is_none() {
                continue;
            }
            let (frames, rate) = sequence_frames(&anims.animation, s);
            let first = keys.len() / total.max(1);
            for f in 0..frames {
                let mut frame = set_keys(&anims, &mesh, package, s, f as f32);
                for &b in &extra {
                    frame.push((mesh.bones[b].position, mesh.bones[b].orientation));
                }
                keys.extend(frame);
            }
            // The set's own sequence names: the PSA goes back into this set.
            infos.push((anims.sequences[s].clone(), frames, rate, first));
        }
        if !infos.is_empty() {
            let path = dir.join(format!("{base}.{label}.psa"));
            std::fs::write(&path, psa(&rig, &infos, &keys, &|_| &[])).map_err(|e| e.to_string())?;
            written.push(path);
            count += 1;
        }
    }
    Ok(count)
}

/// The mesh's points, wedges, faces, materials and influences, as `write_skeletal` writes them.
fn mesh_geometry(mesh: &SkeletalMesh, material_name: &dyn Fn(i32) -> Option<String>) -> Geometry {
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
    let bones = mesh.bones.len();
    for (p, inf) in mesh.influences.iter().enumerate() {
        let known = || inf.iter().filter(|&&(b, _)| (b as usize) < bones);
        if known().next().is_none() {
            g.weights.push((1.0, p as i32, 0));
        }
        for &(b, w) in known() {
            g.weights.push((w, p as i32, b as i32));
        }
    }
    g
}

// ---- Fitting a PSA to a set ----

struct PsaFile {
    bones: Vec<Bone>,
    infos: Vec<(String, usize, f32, usize)>,
    /// File keys (position, rotation), bone after bone, frame after frame.
    keys: Vec<([f32; 3], [f32; 4])>,
}

fn read_name(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).trim().to_string()
}

fn read_psa(bytes: &[u8]) -> Result<PsaFile, String> {
    let f32at = |o: usize| f32::from_le_bytes(bytes[o..o + 4].try_into().unwrap());
    let i32at = |o: usize| i32::from_le_bytes(bytes[o..o + 4].try_into().unwrap());
    let mut file = PsaFile { bones: Vec::new(), infos: Vec::new(), keys: Vec::new() };
    let mut pos = 0;
    while pos + 32 <= bytes.len() {
        let id = read_name(&bytes[pos..pos + 20]);
        let (size, count) = (i32at(pos + 24).max(0) as usize, i32at(pos + 28).max(0) as usize);
        let body = pos + 32;
        if body + size * count > bytes.len() {
            return Err(format!("{id}: the file ends too early"));
        }
        match id.as_str() {
            "BONENAMES" if size >= 120 => {
                for i in 0..count {
                    let o = body + i * size;
                    file.bones.push(Bone {
                        name: read_name(&bytes[o..o + 64]),
                        children: i32at(o + 68),
                        parent: i32at(o + 72).max(0) as usize,
                        q: [f32at(o + 76), f32at(o + 80), f32at(o + 84), f32at(o + 88)],
                        t: [f32at(o + 92), f32at(o + 96), f32at(o + 100)],
                    });
                }
            }
            "ANIMINFO" if size >= 168 => {
                for i in 0..count {
                    let o = body + i * size;
                    file.infos.push((read_name(&bytes[o..o + 64]), i32at(o + 164).max(0) as usize, f32at(o + 152), i32at(o + 160).max(0) as usize));
                }
            }
            "ANIMKEYS" if size >= 32 => {
                for i in 0..count {
                    let o = body + i * size;
                    file.keys.push(([f32at(o), f32at(o + 4), f32at(o + 8)], [f32at(o + 12), f32at(o + 16), f32at(o + 20), f32at(o + 24)]));
                }
            }
            _ => {}
        }
        pos = body + size * count;
    }
    if file.bones.is_empty() || file.infos.is_empty() {
        return Err("not a PSA file (no bones or no sequences)".into());
    }
    Ok(file)
}

/// A PSA (from Blender or another tool) rewritten on the bones of a set, in the set's order: the
/// keys of each bone the PSA has are kept (matched by name), a bone it lacks holds the set's pose
/// (`held`: its keys in the set's sequence of the same name, else its first key), a bone the set
/// does not have is left out. Returns the bones added and left out.
pub fn fit_psa(bytes: &[u8], set: &[Bone], held: &dyn Fn(usize, &str, usize, usize) -> Option<([f32; 3], [f32; 4])>) -> Result<(Vec<u8>, Vec<String>, Vec<String>), String> {
    let file = read_psa(bytes)?;
    let n_in = file.bones.len();
    let from: Vec<Option<usize>> = set.iter().map(|b| file.bones.iter().position(|x| x.name.eq_ignore_ascii_case(&b.name))).collect();
    let added: Vec<String> = set.iter().zip(&from).filter(|(_, f)| f.is_none()).map(|(b, _)| b.name.clone()).collect();
    let dropped: Vec<String> = file.bones.iter().filter(|b| !set.iter().any(|s| s.name.eq_ignore_ascii_case(&b.name))).map(|b| b.name.clone()).collect();
    let bones: Vec<Bone> = set
        .iter()
        .zip(&from)
        .map(|(b, f)| {
            let (q, t) = f.map_or((b.q, b.t), |i| (file.bones[i].q, file.bones[i].t));
            Bone { name: b.name.clone(), parent: b.parent, children: b.children, q, t }
        })
        .collect();
    let mut infos = Vec::new();
    let mut keys: Vec<([f32; 3], [f32; 4])> = Vec::new();
    for (name, frames, rate, first) in &file.infos {
        if (first + frames) * n_in > file.keys.len() {
            return Err(format!("{name}: fewer keys than its frames"));
        }
        let start = keys.len() / set.len().max(1);
        for f in 0..*frames {
            for (k, (b, src)) in set.iter().zip(&from).enumerate() {
                keys.push(match src {
                    Some(i) => file.keys[(first + f) * n_in + i],
                    None => held(k, name, f, *frames).unwrap_or((b.t, b.q)),
                });
            }
        }
        infos.push((name.clone(), *frames, *rate, start));
    }
    // `psa` mirrors the engine's keys into the file: give it back the engine's.
    // (Its bone list is written as given, already in the file's terms.)
    let engine: Vec<([f32; 3], [f32; 4])> = keys.iter().map(|(t, q)| (file_vector(*t), file_rotation(*q))).collect();
    Ok((psa(&bones, &infos, &engine, &|_| &[]), added, dropped))
}

/// `oxiii psa-fit <in.psa> <Package.Set> <out.psa> [--game <XIII folder>]`.
pub fn fit_command(input: &Path, args: &[String]) -> Result<(), String> {
    let (Some(set_path), Some(out)) = (args.first(), args.get(1)) else {
        return Err("usage: oxiii psa-fit <in.psa> <Package.Set> <out.psa> [--game <XIII folder>]".into());
    };
    let game = match args.iter().position(|a| a == "--game") {
        Some(i) => std::path::PathBuf::from(args.get(i + 1).ok_or("--game needs a folder")?),
        None => super::game_above(input).or_else(super::wizard::known_game).ok_or("XIII folder not found: give it with --game <XIII folder>")?,
    };
    let mut library = Library::new(&game).map_err(|e| format!("{}: {e}", game.display()))?;
    let anims = super::anim::read_animations(&mut library, set_path, false).ok_or_else(|| format!("{set_path}: no MeshAnimation of that name"))?;
    // Bone poses of the set's own bones only (no mesh at hand): their first key.
    let n = anims.animation.bones.len();
    let parent = |i: usize| {
        let p = anims.animation.bones[i].2;
        if i == 0 || p < 0 || p as usize >= i {
            0
        } else {
            p as usize
        }
    };
    let set: Vec<Bone> = (0..n)
        .map(|i| {
            let (q, t) = first_key(&anims, i);
            Bone { name: anims.package.name(anims.animation.bones[i].0).to_string(), parent: parent(i), children: (1..n).filter(|&k| k != i && parent(k) == i).count() as i32, q: file_rotation(q), t: file_vector(t) }
        })
        .collect();
    let bytes = std::fs::read(input).map_err(|e| format!("{}: {e}", input.display()))?;
    // A bone the PSA lacks follows the set's sequence of the same name ("Anim" or "Set.Anim"),
    // frame for frame, so a reworked sequence keeps the set's own bones moving.
    let held = |bone: usize, name: &str, frame: usize, frames: usize| -> Option<([f32; 3], [f32; 4])> {
        let short = name.rsplit('.').next().unwrap_or(name);
        let s = anims.sequences.iter().position(|n| n.eq_ignore_ascii_case(short))?;
        let m = anims.animation.moves.get(s).filter(|m| !m.tracks.is_empty())?;
        let fraction = if frames > 1 { frame as f32 / frames as f32 } else { 0.0 };
        let p = openxiii_vm::skel::sample(m, bone, fraction * m.track_time)?;
        Some((file_vector(p.position), file_rotation(p.rotation)))
    };
    let (fitted, added, dropped) = fit_psa(&bytes, &set, &held)?;
    std::fs::write(out, fitted).map_err(|e| format!("{out}: {e}"))?;
    println!("{out}: {} bones in the order of {set_path}", set.len());
    if !added.is_empty() {
        println!("added, holding the set's pose: {}", added.join(", "));
    }
    if !dropped.is_empty() {
        println!("left out (not in the set): {}", dropped.join(", "));
    }
    Ok(())
}

#[cfg(test)]
mod set_tests {
    use super::*;

    fn bone(name: &str, parent: usize, x: f32) -> Bone {
        Bone { name: name.into(), parent, children: 0, q: [0.0, 0.0, 0.0, 1.0], t: [x, 0.0, 0.0] }
    }

    /// A PSA of the bones "Root" and "Hand", one sequence of two frames.
    fn blender_psa() -> Vec<u8> {
        let skeleton = [bone("Root", 0, 0.0), bone("Hand", 0, 1.0)];
        // Engine keys: frame 0 then frame 1, Root then Hand.
        let keys = [([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]), ([1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]), ([0.0, 0.0, 5.0], [0.0, 0.0, 0.0, 1.0]), ([1.0, 2.0, 0.0], [0.0, 0.0, 0.0, 1.0])];
        psa(&skeleton, &[("Swim".into(), 2, 30.0, 0)], &keys, &|_| &[])
    }

    #[test]
    fn a_psa_takes_the_bones_and_order_of_the_set() {
        // The set has a weapon between the two bones and no "Extra".
        let set = [bone("Root", 0, 0.0), bone("Gun", 0, 7.0), bone("Hand", 0, 1.0)];
        let (bytes, added, dropped) = fit_psa(&blender_psa(), &set, &|_, _, _, _| None).unwrap();
        assert_eq!(added, ["Gun"]);
        assert!(dropped.is_empty());
        let file = read_psa(&bytes).unwrap();
        let names: Vec<&str> = file.bones.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["Root", "Gun", "Hand"]);
        assert_eq!(file.infos, [("Swim".to_string(), 2, 30.0, 0)]);
        assert_eq!(file.keys.len(), 6, "2 frames of 3 bones");
        // Frame 1, Hand: the input's key (mirrored into the file: y negated) kept as it was.
        assert_eq!(file.keys[5].0, [1.0, -2.0, 0.0]);
        // The weapon holds the set's pose when nothing gives its keys…
        assert_eq!(file.keys[1].0, [7.0, 0.0, 0.0]);
        // …and the set's own keys when the set has that sequence.
        let (bytes, _, _) = fit_psa(&blender_psa(), &set, &|b, name, f, _| (b == 1 && name == "Swim").then_some(([f as f32, 9.0, 0.0], [0.0, 0.0, 0.0, 1.0]))).unwrap();
        let file = read_psa(&bytes).unwrap();
        assert_eq!(file.keys[4].0, [1.0, 9.0, 0.0]);
    }

    #[test]
    fn bones_the_set_lacks_are_left_out() {
        let set = [bone("Root", 0, 0.0)];
        let (bytes, added, dropped) = fit_psa(&blender_psa(), &set, &|_, _, _, _| None).unwrap();
        assert!(added.is_empty());
        assert_eq!(dropped, ["Hand"]);
        assert_eq!(read_psa(&bytes).unwrap().keys.len(), 2);
        assert!(fit_psa(b"not a psa", &set, &|_, _, _, _| None).is_err());
    }
}
