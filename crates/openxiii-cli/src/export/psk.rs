//! ActorX PSK (mesh and skeleton) and PSA (animations), the formats of the Unreal Engine 2
//! editors and of Blender's "io_scene_psk_psa" add-on. Everything stays as the game stores it:
//! Unreal axes and units, the PSK quaternion convention (the root as is, the other bones
//! conjugated), raw influences.

use super::anim::{animation_sets, sequence_frames};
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

fn skeleton(mesh: &SkeletalMesh, package: &Package) -> Vec<Bone> {
    let n = mesh.bones.len();
    let parent = |i: usize| if i == 0 || mesh.bones[i].parent as usize >= i { 0 } else { mesh.bones[i].parent as usize };
    (0..n)
        .map(|i| Bone {
            name: package.name(mesh.bones[i].name).to_string(),
            parent: parent(i),
            children: (1..n).filter(|&k| k != i && parent(k) == i).count() as i32,
            q: mesh.bones[i].orientation,
            t: mesh.bones[i].position,
        })
        .collect()
}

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
        f32s(&mut out, p);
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
        for &i in w {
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
            if inf.is_empty() {
                g.weights.push((1.0, p as i32, 0));
            }
            for &(b, w) in inf {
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
    for anims in animation_sets(library, stem, package, &mesh, all_sets) {
        let anim_name = |n: i32| anims.package.name(n).to_string();
        let bone_name = |n: i32| package.name(n).to_string();
        for s in 0..anims.sequences.len() {
            let name = anims.clip_name(s);
            if anims.animation.moves.get(s).is_none() || wanted.is_some_and(|w| !w.iter().any(|x| x.eq_ignore_ascii_case(&name))) {
                continue;
            }
            let (count, rate) = sequence_frames(&anims.animation, s);
            let first = keys.len() / skeleton.len().max(1);
            for f in 0..count {
                let locals = mesh.local_transforms(Some((&anims.animation, &anim_name, &bone_name, s, f as f32)));
                for (i, (q, t)) in locals.into_iter().enumerate() {
                    // Back to the stored convention: non-root bones conjugated.
                    let q = if i == 0 { q } else { [-q[0], -q[1], -q[2], q[3]] };
                    keys.push((t, q));
                }
            }
            infos.push((name, count, rate, first));
        }
    }
    if infos.is_empty() {
        return Ok(0);
    }
    let mut out = Vec::new();
    chunk(&mut out, "ANIMHEAD", 0, 0);
    bones(&mut out, "BONENAMES", &skeleton);
    chunk(&mut out, "ANIMINFO", 168, infos.len());
    for (name, count, rate, first) in &infos {
        fixed_name(&mut out, name);
        fixed_name(&mut out, "None");
        i32s(&mut out, &[skeleton.len() as i32, 0, 0, (*count * skeleton.len()) as i32]);
        f32s(&mut out, &[1.0, *count as f32, *rate]);
        i32s(&mut out, &[0, *first as i32, *count as i32]);
    }
    chunk(&mut out, "ANIMKEYS", 32, keys.len());
    for (t, q) in &keys {
        f32s(&mut out, t);
        f32s(&mut out, q);
        f32s(&mut out, &[1.0]);
    }
    let path = dir.join(format!("{base}.psa"));
    std::fs::write(&path, out).map_err(|e| e.to_string())?;
    written.push(path);
    Ok(infos.len())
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
