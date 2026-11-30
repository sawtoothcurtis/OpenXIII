//! BVH (BioVision hierarchy): the skeleton and its motion, one file per animation. Only the
//! root moves; the other joints rotate (BVH keeps their offsets fixed).

use super::anim::{Rig, Tr};
use super::file_name;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn joint(rig: &Rig, i: usize, depth: usize, s: &mut String, order: &mut Vec<usize>) {
    let pad = "  ".repeat(depth);
    let root = rig.parents[i].is_none();
    let t = if root { [0.0; 3] } else { rig.bind_local[i].t };
    let _ = writeln!(s, "{pad}{} {}", if root && depth == 0 { "ROOT" } else { "JOINT" }, file_name(&rig.names[i]));
    let _ = writeln!(s, "{pad}{{");
    let _ = writeln!(s, "{pad}  OFFSET {:.6} {:.6} {:.6}", t[0], t[1], t[2]);
    if root {
        let _ = writeln!(s, "{pad}  CHANNELS 6 Xposition Yposition Zposition Zrotation Yrotation Xrotation");
    } else {
        let _ = writeln!(s, "{pad}  CHANNELS 3 Zrotation Yrotation Xrotation");
    }
    order.push(i);
    let children: Vec<usize> = (0..rig.names.len()).filter(|&k| rig.parents[k] == Some(i)).collect();
    if children.is_empty() {
        let _ = writeln!(s, "{pad}  End Site");
        let _ = writeln!(s, "{pad}  {{");
        let _ = writeln!(s, "{pad}    OFFSET 0 0 0");
        let _ = writeln!(s, "{pad}  }}");
    }
    for c in children {
        joint(rig, c, depth + 1, s, order);
    }
    let _ = writeln!(s, "{pad}}}");
}

fn motion_line(rig: &Rig, order: &[usize], frame: &[Tr], eulers: &[Vec<[f64; 3]>], f: usize, s: &mut String) {
    let mut values = Vec::new();
    for &i in order {
        let l = &frame[i];
        if rig.parents[i].is_none() {
            values.extend(l.t.iter().map(|&v| v as f64));
        }
        let [x, y, z] = eulers[i][f];
        values.extend([z, y, x]);
    }
    let line: Vec<String> = values.iter().map(|v| format!("{v:.5}")).collect();
    let _ = writeln!(s, "{}", line.join(" "));
}

pub fn file(rig: &Rig, frames: &[Vec<Tr>], rate: f32) -> String {
    let mut s = String::from("HIERARCHY\n");
    let mut order = Vec::new();
    // BVH has one root: the first root joint (others, rare, are left out).
    if let Some(root) = rig.parents.iter().position(Option::is_none) {
        joint(rig, root, 0, &mut s, &mut order);
    }
    let _ = writeln!(s, "MOTION\nFrames: {}\nFrame Time: {:.6}", frames.len(), 1.0 / rate.max(1.0));
    let eulers: Vec<Vec<[f64; 3]>> = (0..rig.names.len()).map(|j| super::anim::euler_track(frames, j)).collect();
    for (f, frame) in frames.iter().enumerate() {
        motion_line(rig, &order, frame, &eulers, f, &mut s);
    }
    s
}

/// `<base>_<animation>.bvh` for each animation, or `<base>.bvh` (reference pose) without any.
pub fn write(dir: &Path, base: &str, rig: &Rig, written: &mut Vec<PathBuf>) -> std::io::Result<()> {
    if rig.clips.is_empty() {
        let path = dir.join(format!("{base}.bvh"));
        std::fs::write(&path, file(rig, std::slice::from_ref(&rig.bind_local), 30.0))?;
        written.push(path);
    }
    for clip in &rig.clips {
        let path = dir.join(format!("{base}_{}.bvh", file_name(&clip.name)));
        std::fs::write(&path, file(rig, &clip.frames, clip.rate))?;
        written.push(path);
    }
    Ok(())
}
