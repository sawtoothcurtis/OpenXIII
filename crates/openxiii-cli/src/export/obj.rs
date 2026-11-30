//! Wavefront OBJ + MTL.

use super::{file_name, Material, Model};
use std::fmt::Write as _;
use std::path::Path;

pub fn write(path: &Path, model: &Model, materials: &[Material], links: &[Option<String>]) -> std::io::Result<()> {
    let base = path.file_stem().and_then(|s| s.to_str()).unwrap_or("model").to_string();
    let mut s = String::new();
    let used: Vec<usize> = {
        let mut u: Vec<usize> = model.parts.iter().filter_map(|p| p.material).collect();
        u.sort_unstable();
        u.dedup();
        u
    };
    let _ = writeln!(s, "# Exported by OpenXIII from {}", model.name);
    if !used.is_empty() {
        let _ = writeln!(s, "mtllib {base}.mtl");
    }
    let _ = writeln!(s, "o {}", file_name(&model.name));
    for p in &model.positions {
        let _ = writeln!(s, "v {} {} {}", p[0], p[1], p[2]);
    }
    for t in &model.uvs {
        let _ = writeln!(s, "vt {} {}", t[0], 1.0 - t[1]);
    }
    for n in &model.normals {
        let _ = writeln!(s, "vn {} {} {}", n[0], n[1], n[2]);
    }
    for (i, part) in model.parts.iter().enumerate() {
        let _ = writeln!(s, "g part{i}");
        let _ = writeln!(s, "usemtl {}", part.material.map_or("none".to_string(), |m| file_name(&materials[m].name)));
        for t in &part.triangles {
            let [a, b, c] = t.map(|i| i + 1);
            let _ = writeln!(s, "f {a}/{a}/{a} {b}/{b}/{b} {c}/{c}/{c}");
        }
    }
    std::fs::write(path, s)?;
    if used.is_empty() {
        return Ok(());
    }
    let mut m = String::from("# Exported by OpenXIII\n");
    for i in used {
        let _ = writeln!(m, "newmtl {}\nKd 1 1 1\nKa 0 0 0\nKs 0 0 0\nd 1\nillum 1", file_name(&materials[i].name));
        if let Some(image) = &links[i] {
            let _ = writeln!(m, "map_Kd {image}");
            if materials[i].has_alpha() {
                let _ = writeln!(m, "map_d {image}");
            }
        }
        m.push('\n');
    }
    std::fs::write(path.with_extension("mtl"), m)
}
