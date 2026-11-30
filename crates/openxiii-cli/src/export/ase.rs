//! ASE (ASCII Scene Export), the static mesh format UnrealEd 2 and XIIIEd import
//! (Static Mesh browser, File > Import). Written as 3ds Max writes it: right-handed with Z up, in
//! game units, one sub-material per game material.

use super::{file_name, Material, Model};
use std::fmt::Write as _;
use std::path::Path;

pub fn write(path: &Path, model: &Model, materials: &[Material], links: &[Option<String>]) -> std::io::Result<()> {
    // XIIIEd's ASE reader keeps each face's vertex order and negates X (Editor.dll, poly
    // import after "Reading 3D Studio ASE file"), so a game point (x, y, z) is written as
    // (-x, y, z) to come back unchanged. Model space is (x, z, y): (-x, y, z) is (-m0, m2, m1).
    let max = |p: [f32; 3]| [0.0 - p[0], p[2], p[1]];
    let mut used: Vec<usize> = Vec::new();
    for part in &model.parts {
        if let Some(m) = part.material {
            if !used.contains(&m) {
                used.push(m);
            }
        }
    }
    let name = file_name(&model.name);
    let mut s = String::from("*3DSMAX_ASCIIEXPORT\t200\n*COMMENT \"Exported by OpenXIII\"\n");
    let _ = writeln!(s, "*SCENE {{\n\t*SCENE_FILENAME \"{name}\"\n\t*SCENE_FIRSTFRAME 0\n\t*SCENE_LASTFRAME 100\n\t*SCENE_FRAMESPEED 30\n\t*SCENE_TICKSPERFRAME 160\n}}");
    let count = used.len().max(1);
    let _ = writeln!(s, "*MATERIAL_LIST {{\n\t*MATERIAL_COUNT 1\n\t*MATERIAL 0 {{\n\t\t*MATERIAL_NAME \"{name}\"\n\t\t*MATERIAL_CLASS \"Multi/Sub-Object\"\n\t\t*NUMSUBMTLS {count}");
    for k in 0..count {
        let (material_name, bitmap) = match used.get(k) {
            Some(&m) => (file_name(&materials[m].name), links[m].clone()),
            None => ("none".to_string(), None),
        };
        let _ = writeln!(s, "\t\t*SUBMATERIAL {k} {{\n\t\t\t*MATERIAL_NAME \"{material_name}\"\n\t\t\t*MATERIAL_CLASS \"Standard\"\n\t\t\t*MATERIAL_DIFFUSE 1.0000\t1.0000\t1.0000");
        if let Some(b) = bitmap {
            let _ = writeln!(s, "\t\t\t*MAP_DIFFUSE {{\n\t\t\t\t*MAP_NAME \"{material_name}\"\n\t\t\t\t*MAP_CLASS \"Bitmap\"\n\t\t\t\t*BITMAP \"{b}\"\n\t\t\t\t*UVW_U_TILING 1.0000\n\t\t\t\t*UVW_V_TILING 1.0000\n\t\t\t}}");
        }
        let _ = writeln!(s, "\t\t}}");
    }
    let _ = writeln!(s, "\t}}\n}}");

    let triangles: Vec<([u32; 3], usize)> = model
        .parts
        .iter()
        .flat_map(|p| {
            let slot = p.material.and_then(|m| used.iter().position(|&u| u == m)).unwrap_or(0);
            // The game's own corner order (model triangles are the game's (a, c, b)): checked in
            // XIIIEd, whose brush export of the imported mesh then has every face normal
            // pointing outward like the game's; the model order gives them all inward.
            p.triangles.iter().map(move |t| ([t[0], t[2], t[1]], slot))
        })
        .collect();
    let _ = writeln!(s, "*GEOMOBJECT {{\n\t*NODE_NAME \"{name}\"\n\t*NODE_TM {{\n\t\t*NODE_NAME \"{name}\"\n\t\t*TM_ROW0 1.0000\t0.0000\t0.0000\n\t\t*TM_ROW1 0.0000\t1.0000\t0.0000\n\t\t*TM_ROW2 0.0000\t0.0000\t1.0000\n\t\t*TM_ROW3 0.0000\t0.0000\t0.0000\n\t}}");
    let _ = writeln!(s, "\t*MESH {{\n\t\t*TIMEVALUE 0\n\t\t*MESH_NUMVERTEX {}\n\t\t*MESH_NUMFACES {}\n\t\t*MESH_VERTEX_LIST {{", model.positions.len(), triangles.len());
    for (i, p) in model.positions.iter().enumerate() {
        let [x, y, z] = max(*p);
        let _ = writeln!(s, "\t\t\t*MESH_VERTEX {i}\t{x:.4}\t{y:.4}\t{z:.4}");
    }
    let _ = writeln!(s, "\t\t}}\n\t\t*MESH_FACE_LIST {{");
    for (i, (t, slot)) in triangles.iter().enumerate() {
        let _ = writeln!(s, "\t\t\t*MESH_FACE {i}:\tA: {}\tB: {}\tC: {}\tAB: 1\tBC: 1\tCA: 1\t*MESH_SMOOTHING 1\t*MESH_MTLID {slot}", t[0], t[1], t[2]);
    }
    let _ = writeln!(s, "\t\t}}\n\t\t*MESH_NUMTVERTEX {}\n\t\t*MESH_TVERTLIST {{", model.uvs.len());
    for (i, t) in model.uvs.iter().enumerate() {
        let _ = writeln!(s, "\t\t\t*MESH_TVERT {i}\t{:.6}\t{:.6}\t0.0000", t[0], 1.0 - t[1]);
    }
    let _ = writeln!(s, "\t\t}}\n\t\t*MESH_NUMTVFACES {}\n\t\t*MESH_TFACELIST {{", triangles.len());
    for (i, (t, _)) in triangles.iter().enumerate() {
        let _ = writeln!(s, "\t\t\t*MESH_TFACE {i}\t{}\t{}\t{}", t[0], t[1], t[2]);
    }
    let _ = writeln!(s, "\t\t}}\n\t}}\n\t*MATERIAL_REF 0\n}}");
    std::fs::write(path, s)
}
