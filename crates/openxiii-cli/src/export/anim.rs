//! Skeleton and animations of a SkeletalMesh, in the export space of `skeletal_model`
//! (right-handed, Y up, real size), for the glTF, FBX and BVH writers.

use openxiii_assets::animation::{MeshAnimation, Move};
use openxiii_assets::skeletal::{Bone, SkeletalMesh};
use openxiii_package::library::Library;
use openxiii_package::{ObjectRef, Package};

/// A rigid transform: rotation quaternion (x, y, z, w) then translation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tr {
    pub q: [f32; 4],
    pub t: [f32; 3],
}

pub fn q_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

pub fn q_conj(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

pub fn q_rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let p = q_mul(q_mul(q, [v[0], v[1], v[2], 0.0]), q_conj(q));
    [p[0], p[1], p[2]]
}

fn q_norm(q: [f32; 4]) -> [f32; 4] {
    let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if l > 0.0 {
        q.map(|c| c / l)
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

/// Quaternion of a rotation matrix given by its columns.
fn q_from_columns(c: [[f32; 3]; 3]) -> [f32; 4] {
    let (m00, m11, m22) = (c[0][0], c[1][1], c[2][2]);
    let (m01, m02, m10, m12, m20, m21) = (c[1][0], c[2][0], c[0][1], c[2][1], c[0][2], c[1][2]);
    let trace = m00 + m11 + m22;
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [(m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s, 0.25 * s]
    } else if m00 > m11 && m00 > m22 {
        let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
        [0.25 * s, (m01 + m10) / s, (m02 + m20) / s, (m21 - m12) / s]
    } else if m11 > m22 {
        let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
        [(m01 + m10) / s, 0.25 * s, (m12 + m21) / s, (m02 - m20) / s]
    } else {
        let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
        [(m02 + m20) / s, (m12 + m21) / s, 0.25 * s, (m10 - m01) / s]
    };
    q_norm(q)
}

impl Tr {
    pub const IDENTITY: Tr = Tr { q: [0.0, 0.0, 0.0, 1.0], t: [0.0; 3] };

    pub fn apply(&self, v: [f32; 3]) -> [f32; 3] {
        let r = q_rotate(self.q, v);
        [r[0] + self.t[0], r[1] + self.t[1], r[2] + self.t[2]]
    }

    pub fn then(&self, local: &Tr) -> Tr {
        Tr { q: q_norm(q_mul(self.q, local.q)), t: self.apply(local.t) }
    }

    pub fn inverse(&self) -> Tr {
        let q = q_conj(self.q);
        let t = q_rotate(q, self.t);
        Tr { q, t: [-t[0], -t[1], -t[2]] }
    }

    /// Column-major 4x4 matrix.
    pub fn matrix(&self) -> [f32; 16] {
        let [x, y, z, w] = self.q;
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y + z * w),
            2.0 * (x * z - y * w),
            0.0,
            2.0 * (x * y - z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z + x * w),
            0.0,
            2.0 * (x * z + y * w),
            2.0 * (y * z - x * w),
            1.0 - 2.0 * (x * x + y * y),
            0.0,
            self.t[0],
            self.t[1],
            self.t[2],
            1.0,
        ]
    }

    /// Euler angles in degrees, X then Y then Z (the "XYZ" order of FBX and BVH:
    /// R = Rz · Ry · Rx).
    pub fn euler_xyz_degrees(&self) -> [f64; 3] {
        let m = self.matrix();
        let (m20, m21, m22, m10, m00) = (m[2] as f64, m[6] as f64, m[10] as f64, m[1] as f64, m[0] as f64);
        let sy = (-m20).clamp(-1.0, 1.0);
        let y = sy.asin();
        let (x, z) = if sy.abs() < 0.999_999 {
            (m21.atan2(m22), m10.atan2(m00))
        } else {
            // Gimbal lock: Z set to 0, X from the first row.
            ((m[4] as f64 * sy).atan2(m[5] as f64), 0.0)
        };
        [x.to_degrees(), y.to_degrees(), z.to_degrees()]
    }
}

pub struct Clip {
    pub name: String,
    /// Frames per second.
    pub rate: f32,
    /// For each frame, the local transform of each joint (relative to its parent).
    pub frames: Vec<Vec<Tr>>,
}

pub struct Rig {
    pub names: Vec<String>,
    pub parents: Vec<Option<usize>>,
    /// Reference pose: local transforms, and global ones (export space).
    pub bind_local: Vec<Tr>,
    pub bind_global: Vec<Tr>,
    /// Up to four joints per vertex (the model's vertices), weights adding up to 1.
    pub vertex_joints: Vec<[u16; 4]>,
    pub vertex_weights: Vec<[f32; 4]>,
    pub clips: Vec<Clip>,
}

/// The skeleton's MeshAnimation (its default animation), with its package and its sequence names.
pub struct Animations {
    pub animation: MeshAnimation,
    pub package: Package,
    pub sequences: Vec<String>,
    /// Object name (JonesSpeA…) and package name of the MeshAnimation.
    pub label: String,
    pub package_name: String,
    /// The mesh's own (default) animation.
    pub default: bool,
}

impl Animations {
    /// Name of a sequence in the exports: plain for the default animation, "Set.Sequence"
    /// for the others.
    pub fn clip_name(&self, s: usize) -> String {
        if self.default {
            self.sequences[s].clone()
        } else {
            format!("{}.{}", self.label, self.sequences[s])
        }
    }
}

pub fn read_animations(library: &mut Library, path: &str, default: bool) -> Option<Animations> {
    let (loaded, index) = library.resolve(path)?;
    let animation = MeshAnimation::read(&loaded.package, &loaded.data, index).ok()?;
    let sequences = animation.sequences.iter().map(|s| loaded.package.name(s.name).to_string()).collect();
    let label = loaded.package.object_path(ObjectRef::Export(index)).rsplit('.').next().unwrap_or_default().to_string();
    Some(Animations { animation, package: loaded.package.clone(), sequences, label, package_name: loaded.name.clone(), default })
}

/// The mesh's default animation, then (with `all`) every other MeshAnimation of its package, of
/// the default animation's package and of the twin package that moves this skeleton's bones (the "Spe" sets of the
/// scripted scenes, JonesSpeA, KKKspeA…).
pub fn animation_sets(library: &mut Library, stem: &str, package: &Package, mesh: &SkeletalMesh, all: bool) -> Vec<Animations> {
    let mut sets = Vec::new();
    let mut packages = vec![stem.to_string()];
    if let Some(d) = animations_of(library, stem, package, mesh) {
        if !packages.iter().any(|p| p.eq_ignore_ascii_case(&d.package_name)) {
            packages.push(d.package_name.clone());
        }
        sets.push(d);
    }
    if !all {
        return sets;
    }
    // The characters are split over two packages, "Name" and "NameG", and the sets of the scripted
    // scenes sit in one of them only: both are searched.
    let twin = match stem.strip_suffix(['G', 'g']) {
        Some(short) => short.to_string(),
        None => format!("{stem}G"),
    };
    if !packages.iter().any(|p| p.eq_ignore_ascii_case(&twin)) {
        packages.push(twin);
    }
    let bones: std::collections::HashSet<String> = mesh.bones.iter().map(|b| package.name(b.name).to_ascii_lowercase()).collect();
    for name in packages {
        let paths: Vec<String> = match library.get(&name) {
            Some(l) => (0..l.package.exports.len())
                .filter(|&i| l.package.export_class(i) == "MeshAnimation" && l.package.exports[i].serial_size != 0)
                .map(|i| format!("{}.{}", l.name, l.package.object_path(ObjectRef::Export(i))))
                .collect(),
            None => continue,
        };
        for path in paths {
            let Some(a) = read_animations(library, &path, false) else { continue };
            if sets.iter().any(|s: &Animations| s.label.eq_ignore_ascii_case(&a.label) && s.package_name.eq_ignore_ascii_case(&a.package_name)) {
                continue;
            }
            let names: Vec<String> = a.animation.bones.iter().map(|b| a.package.name(b.0).to_ascii_lowercase()).collect();
            let found = names.iter().filter(|n| bones.contains(*n)).count();
            if names.len() >= 3 && found * 10 >= names.len() * 8 && !a.animation.moves.is_empty() {
                sets.push(a);
            }
        }
    }
    sets
}

pub fn animations_of(library: &mut Library, stem: &str, package: &Package, mesh: &SkeletalMesh) -> Option<Animations> {
    let path = match ObjectRef::from(mesh.animation) {
        ObjectRef::None => return None,
        ObjectRef::Export(_) => format!("{stem}.{}", package.object_path(mesh.animation.into())),
        _ => package.object_path(mesh.animation.into()),
    };
    read_animations(library, &path, true)
}

/// Mesh space to export space: what `skeletal_model` does to the points, at `scale`.
struct Space {
    mesh_rotation: [[f32; 3]; 3],
    origin: [f32; 3],
    mesh_scale: [f32; 3],
    scale: f32,
}

impl Space {
    fn point(&self, v: [f32; 3]) -> [f32; 3] {
        let m = &self.mesh_rotation;
        let s = [0, 1, 2].map(|k| (v[k] - self.origin[k]) * self.mesh_scale[k]);
        let r = [0, 1, 2].map(|k| s[0] * m[0][k] + s[1] * m[1][k] + s[2] * m[2][k]);
        [r[0] * self.scale, r[2] * self.scale, r[1] * self.scale]
    }

    /// The rotation part and the uniform scale of `point` (taken as uniform: the mean).
    fn linear(&self) -> ([f32; 4], f32) {
        let o = self.point([0.0; 3]);
        let column = |e: [f32; 3]| {
            let p = self.point(e);
            [p[0] - o[0], p[1] - o[1], p[2] - o[2]]
        };
        let mut c = [column([1.0, 0.0, 0.0]), column([0.0, 1.0, 0.0]), column([0.0, 0.0, 1.0])];
        let lengths = c.map(|v| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt());
        let mean = (lengths[0] + lengths[1] + lengths[2]) / 3.0;
        for (v, l) in c.iter_mut().zip(lengths) {
            if l > 0.0 {
                *v = v.map(|x| x / l);
            }
        }
        // Mesh space is left-handed: mirror the first column to get a rotation, and mirror
        // the bones the same way (see `bone`).
        let mirrored = [c[0], c[2], c[1]];
        (q_from_columns(mirrored), mean)
    }

    /// A mesh-space bone frame (rigid, left-handed) in export space (rigid, right-handed),
    /// without the scale.
    fn bone(&self, rotation: [f32; 4], g: &Tr) -> Tr {
        // Mirror Y and Z (handedness), as `point` does after the mesh rotation.
        let q = [-g.q[0], -g.q[2], -g.q[1], g.q[3]];
        let p = self.point(g.t);
        Tr { q: q_norm(q_mul(rotation, q)), t: p }
    }
}

/// For each bone of the mesh, the track that moves it in this animation: the first animation bone
/// with the same name (the engine's own matching), or none.
pub fn link(bone_names: &[String], anims: &Animations) -> Vec<Option<usize>> {
    let animated: Vec<String> = anims.animation.bones.iter().map(|b| anims.package.name(b.0).to_string()).collect();
    bone_names.iter().map(|b| animated.iter().position(|a| a.eq_ignore_ascii_case(b))).collect()
}

/// Pose of every bone of the mesh at frame `frame` of sequence `s`, as the engine computes it
/// (USkeletalMeshInstance::GetFrame): the movement of the first sequence with this name, each
/// track read at frame / NumFrames × TrackTime, the reference pose for a bone without a track and
/// the reference position for a bone whose flag asks for it. Rotations as the game stores them.
pub fn engine_locals(mesh: &SkeletalMesh, link: &[Option<usize>], anims: &Animations, s: usize, frame: f32) -> Vec<([f32; 4], [f32; 3])> {
    let s = anims.sequences.iter().position(|n| n.eq_ignore_ascii_case(&anims.sequences[s])).unwrap_or(s);
    movement_locals(&mesh.bones, link, anims.animation.moves.get(s), anims.animation.sequences[s].num_frames, frame)
}

/// `engine_locals` for one movement of `frames` frames.
pub fn movement_locals(bones: &[Bone], link: &[Option<usize>], movement: Option<&Move>, frames: i32, frame: f32) -> Vec<([f32; 4], [f32; 3])> {
    let fraction = if frames > 0 { (frame / frames as f32).clamp(0.0, 1.0) } else { 0.0 };
    bones
        .iter()
        .enumerate()
        .map(|(b, bone)| {
            let sampled = match (movement, link.get(b).copied().flatten()) {
                (Some(m), Some(track)) if !m.tracks.is_empty() => openxiii_vm::skel::sample(m, track, fraction * m.track_time),
                _ => None,
            };
            match sampled {
                Some(p) => (p.rotation, if bone.flags & 1 == 0 { p.position } else { bone.position }),
                None => (bone.orientation, bone.position),
            }
        })
        .collect()
}

/// Frames of one sequence: 0, 1, … num_frames − 1 (at least one).
pub fn sequence_frames(animation: &MeshAnimation, sequence: usize) -> (usize, f32) {
    let s = &animation.sequences[sequence];
    let rate = if s.rate > 0.0 { s.rate } else { 30.0 };
    (s.num_frames.max(1) as usize, rate)
}

/// The rig of a SkeletalMesh with the chosen sequences (`None`: all of them).
pub fn rig(library: &mut Library, stem: &str, package: &Package, data: &[u8], index: usize, scale: f32, wanted: Option<&[String]>, all_sets: bool) -> Result<Rig, String> {
    let mesh = SkeletalMesh::read(package, data, index).map_err(|e| e.to_string())?;
    let space = Space { mesh_rotation: openxiii_assets::level::rotation_matrix(mesh.rot_origin), origin: mesh.origin, mesh_scale: mesh.scale, scale };
    let (rotation, _) = space.linear();
    let names: Vec<String> = mesh.bones.iter().map(|b| package.name(b.name).to_string()).collect();
    let parents: Vec<Option<usize>> = mesh.bones.iter().enumerate().map(|(i, b)| (i > 0 && (b.parent as usize) < i).then_some(b.parent as usize)).collect();
    let to_export = |locals: &[([f32; 4], [f32; 3])]| -> Vec<Tr> {
        let globals = mesh.global_transforms(locals);
        let globals: Vec<Tr> = globals.iter().map(|&(q, t)| space.bone(rotation, &Tr { q, t })).collect();
        // Back to locals, in export space.
        globals.iter().enumerate().map(|(i, g)| parents[i].map_or(*g, |p| globals[p].inverse().then(g))).collect()
    };
    let bind_local = to_export(&mesh.local_transforms(None));
    let bind_global = globals(&parents, &bind_local);

    let mut vertex_joints = Vec::with_capacity(mesh.wedges.len());
    let mut vertex_weights = Vec::with_capacity(mesh.wedges.len());
    for w in &mesh.wedges {
        let mut inf: Vec<(u16, f32)> = mesh.influences.get(w.point as usize).cloned().unwrap_or_default();
        inf.retain(|&(b, _)| (b as usize) < names.len());
        inf.sort_by(|a, b| b.1.total_cmp(&a.1));
        inf.truncate(4);
        let total: f32 = inf.iter().map(|i| i.1).sum();
        let (mut j, mut wt) = ([0u16; 4], [0.0f32; 4]);
        if inf.is_empty() || total <= 0.0 {
            wt[0] = 1.0;
        } else {
            for (k, &(b, x)) in inf.iter().enumerate() {
                j[k] = b;
                wt[k] = x / total;
            }
        }
        vertex_joints.push(j);
        vertex_weights.push(wt);
    }

    let mut clips = Vec::new();
    for anims in animation_sets(library, stem, package, &mesh, all_sets) {
        let link = link(&names, &anims);
        for s in 0..anims.sequences.len() {
            let name = anims.clip_name(s);
            if wanted.is_some_and(|w| !w.iter().any(|x| x.eq_ignore_ascii_case(&name))) || anims.animation.moves.get(s).is_none() {
                continue;
            }
            let (count, rate) = sequence_frames(&anims.animation, s);
            let frames = (0..count).map(|f| to_export(&mesh.composing_locals(&engine_locals(&mesh, &link, &anims, s, f as f32)))).collect();
            clips.push(Clip { name, rate, frames });
        }
    }
    Ok(Rig { names, parents, bind_local, bind_global, vertex_joints, vertex_weights, clips })
}

pub fn globals(parents: &[Option<usize>], locals: &[Tr]) -> Vec<Tr> {
    let mut g: Vec<Tr> = Vec::with_capacity(locals.len());
    for (i, l) in locals.iter().enumerate() {
        g.push(parents[i].map_or(*l, |p| g[p].then(l)));
    }
    g
}

/// The sequences of a SkeletalMesh and the points of each of their frames, for the browser's
/// preview: positions of the model's vertices (as `skeletal_model` at scale 1).
pub fn sequence_names(library: &mut Library, stem: &str, package: &Package, data: &[u8], index: usize) -> Result<Vec<(String, usize, f32)>, String> {
    let mesh = SkeletalMesh::read(package, data, index).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for anims in animation_sets(library, stem, package, &mesh, true) {
        for s in 0..anims.sequences.len() {
            if anims.animation.moves.get(s).is_some() {
                let (count, rate) = sequence_frames(&anims.animation, s);
                out.push((anims.clip_name(s), count, rate));
            }
        }
    }
    Ok(out)
}

pub fn baked_frames(library: &mut Library, stem: &str, package: &Package, data: &[u8], index: usize, sequence: &str) -> Result<(Vec<f32>, usize, f32), String> {
    let mesh = SkeletalMesh::read(package, data, index).map_err(|e| e.to_string())?;
    let sets = animation_sets(library, stem, package, &mesh, true);
    let (anims, s) = sets.iter().find_map(|a| (0..a.sequences.len()).find(|&s| a.clip_name(s) == sequence).map(|s| (a, s))).ok_or("no such animation")?;
    let (count, rate) = sequence_frames(&anims.animation, s);
    let names: Vec<String> = mesh.bones.iter().map(|b| package.name(b.name).to_string()).collect();
    let link = link(&names, anims);
    let m = openxiii_assets::level::rotation_matrix(mesh.rot_origin);
    let mut out = Vec::with_capacity(count * mesh.wedges.len() * 3);
    for f in 0..count {
        let points = mesh.pose_stored(&engine_locals(&mesh, &link, anims, s, f as f32));
        for w in &mesh.wedges {
            let v = mesh.transform_point_with(&m, points.get(w.point as usize).copied().unwrap_or_default());
            out.extend_from_slice(&[v[0], v[2], v[1]]);
        }
    }
    Ok((out, count, rate))
}

/// Euler angles (degrees, XYZ) of joint `j` over the frames, unwrapped so that each value stays
/// within 180° of the previous one (no jump of 360° between two keys).
pub fn euler_track(frames: &[Vec<Tr>], j: usize) -> Vec<[f64; 3]> {
    let mut out: Vec<[f64; 3]> = Vec::with_capacity(frames.len());
    for f in frames {
        let mut e = f[j].euler_xyz_degrees();
        if let Some(prev) = out.last() {
            for k in 0..3 {
                while e[k] - prev[k] > 180.0 {
                    e[k] -= 360.0;
                }
                while e[k] - prev[k] < -180.0 {
                    e[k] += 360.0;
                }
            }
        }
        out.push(e);
    }
    out
}
