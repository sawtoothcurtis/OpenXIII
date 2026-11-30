//! glTF 2.0: `.gltf` with a `.bin` and image files beside it, or a single `.glb` with
//! everything embedded.

use super::anim::Rig;
use super::images::png_bytes;
use super::{Material, Model};
use std::fmt::Write as _;
use std::path::Path;

pub fn json_string(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o += "\\\"",
            '\\' => o += "\\\\",
            c if (c as u32) < 0x20 => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

struct Builder {
    bin: Vec<u8>,
    views: Vec<String>,
    accessors: Vec<String>,
}

impl Builder {
    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        while self.bin.len() % 4 != 0 {
            self.bin.push(0);
        }
        let offset = self.bin.len();
        self.bin.extend_from_slice(bytes);
        let target = target.map_or(String::new(), |t| format!(",\"target\":{t}"));
        self.views.push(format!("{{\"buffer\":0,\"byteOffset\":{offset},\"byteLength\":{}{target}}}", bytes.len()));
        self.views.len() - 1
    }

    fn accessor(&mut self, view: usize, component: u32, count: usize, kind: &str, bounds: Option<([f32; 3], [f32; 3])>) -> usize {
        let bounds = bounds.map_or(String::new(), |(lo, hi)| format!(",\"min\":[{},{},{}],\"max\":[{},{},{}]", lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]));
        self.accessors.push(format!("{{\"bufferView\":{view},\"componentType\":{component},\"count\":{count},\"type\":\"{kind}\"{bounds}}}"));
        self.accessors.len() - 1
    }
}

fn floats(values: impl IntoIterator<Item = f32>) -> Vec<u8> {
    values.into_iter().flat_map(f32::to_le_bytes).collect()
}

pub fn write(path: &Path, model: &Model, materials: &[Material], links: &[Option<String>], binary: bool, rig: Option<&Rig>, mesh: bool) -> std::io::Result<()> {
    let base = path.file_stem().and_then(|s| s.to_str()).unwrap_or("model").to_string();
    let (main, bin) = encode(&base, model, materials, links, binary, rig, mesh)?;
    if let Some(bin) = bin {
        std::fs::write(path.with_extension("bin"), bin)?;
    }
    std::fs::write(path, main)
}

/// A GLB with the textures embedded, in memory (the browser's preview).
pub fn glb(model: &Model, materials: &[Material]) -> std::io::Result<Vec<u8>> {
    let links: Vec<Option<String>> = materials.iter().map(|m| m.images.as_ref().map(|_| String::new())).collect();
    Ok(encode("model", model, materials, &links, true, None, true)?.0)
}

fn bounds(values: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for p in values {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

/// The .gltf JSON and its .bin, or the whole .glb. With a rig: the joints as nodes, the skin
/// (unless `mesh` is false: skeleton and animations only) and one animation per clip.
fn encode(
    base: &str,
    model: &Model,
    materials: &[Material],
    links: &[Option<String>],
    binary: bool,
    rig: Option<&Rig>,
    mesh: bool,
) -> std::io::Result<(Vec<u8>, Option<Vec<u8>>)> {
    const FLOAT: u32 = 5126;
    const UINT: u32 = 5125;
    const USHORT: u32 = 5123;
    const ARRAY_BUFFER: u32 = 34962;
    const ELEMENT_ARRAY_BUFFER: u32 = 34963;
    let mut b = Builder { bin: Vec::new(), views: Vec::new(), accessors: Vec::new() };
    let mut nodes: Vec<String> = Vec::new();
    let mut scene_nodes: Vec<usize> = Vec::new();
    let mut extra = String::new();
    // Node 0 is the mesh (or an empty node), node i + 1 is joint i.
    let joint_node = |i: usize| i + 1;
    let mut meshes_json = String::new();
    let mut materials_json = Vec::new();
    let mut images = Vec::new();
    let mut textures = Vec::new();

    if mesh {
        let n = model.positions.len();
        let v = b.view(&floats(model.positions.iter().flatten().copied()), Some(ARRAY_BUFFER));
        let position = b.accessor(v, FLOAT, n, "VEC3", Some(bounds(&model.positions)));
        let v = b.view(&floats(model.normals.iter().flatten().copied()), Some(ARRAY_BUFFER));
        let normal = b.accessor(v, FLOAT, n, "VEC3", None);
        let v = b.view(&floats(model.uvs.iter().flatten().copied()), Some(ARRAY_BUFFER));
        let uv = b.accessor(v, FLOAT, n, "VEC2", None);
        let mut skin_attributes = String::new();
        if let Some(rig) = rig.filter(|r| r.vertex_joints.len() == n) {
            let bytes: Vec<u8> = rig.vertex_joints.iter().flatten().flat_map(|j| j.to_le_bytes()).collect();
            let v = b.view(&bytes, Some(ARRAY_BUFFER));
            let joints = b.accessor(v, USHORT, n, "VEC4", None);
            let v = b.view(&floats(rig.vertex_weights.iter().flatten().copied()), Some(ARRAY_BUFFER));
            let weights = b.accessor(v, FLOAT, n, "VEC4", None);
            skin_attributes = format!(",\"JOINTS_0\":{joints},\"WEIGHTS_0\":{weights}");
        }

        // Materials used by this model, in the order they appear.
        let mut used: Vec<usize> = Vec::new();
        for p in &model.parts {
            if let Some(m) = p.material {
                if !used.contains(&m) {
                    used.push(m);
                }
            }
        }
        let mut primitives = Vec::new();
        for part in model.parts.iter().filter(|p| !p.triangles.is_empty()) {
            let bytes: Vec<u8> = part.triangles.iter().flatten().flat_map(|i| i.to_le_bytes()).collect();
            let v = b.view(&bytes, Some(ELEMENT_ARRAY_BUFFER));
            let indices = b.accessor(v, UINT, part.triangles.len() * 3, "SCALAR", None);
            let material = part.material.and_then(|m| used.iter().position(|&u| u == m)).map_or(String::new(), |m| format!(",\"material\":{m}"));
            primitives.push(format!(
                "{{\"attributes\":{{\"POSITION\":{position},\"NORMAL\":{normal},\"TEXCOORD_0\":{uv}{skin_attributes}}},\"indices\":{indices}{material}}}"
            ));
        }
        for &m in &used {
            let material = &materials[m];
            let mut texture = String::new();
            if let (Some(file), Some(levels)) = (&links[m], &material.images) {
                let image = if binary {
                    let v = b.view(&png_bytes(&levels[0])?, None);
                    format!("{{\"bufferView\":{v},\"mimeType\":\"image/png\"}}")
                } else {
                    format!("{{\"uri\":{}}}", json_string(file))
                };
                images.push(image);
                textures.push(format!("{{\"sampler\":0,\"source\":{}}}", images.len() - 1));
                texture = format!(",\"baseColorTexture\":{{\"index\":{}}}", textures.len() - 1);
            }
            let alpha = if !texture.is_empty() && material.has_alpha() { ",\"alphaMode\":\"MASK\",\"alphaCutoff\":0.5" } else { "" };
            materials_json.push(format!(
                "{{\"name\":{},\"pbrMetallicRoughness\":{{\"baseColorFactor\":[1,1,1,1],\"metallicFactor\":0,\"roughnessFactor\":1{texture}}}{alpha}}}",
                json_string(&material.name)
            ));
        }
        let skin = if rig.is_some() { ",\"skin\":0" } else { "" };
        nodes.push(format!("{{\"name\":{},\"mesh\":0{skin}}}", json_string(&model.name)));
        scene_nodes.push(0);
        meshes_json = format!(",\"meshes\":[{{\"name\":{},\"primitives\":[{}]}}]", json_string(&model.name), primitives.join(","));
    } else {
        nodes.push(format!("{{\"name\":{}}}", json_string(&model.name)));
    }

    if let Some(rig) = rig {
        let children = |i: usize| -> String {
            let c: Vec<String> = (0..rig.names.len()).filter(|&k| rig.parents[k] == Some(i)).map(|k| joint_node(k).to_string()).collect();
            if c.is_empty() {
                String::new()
            } else {
                format!(",\"children\":[{}]", c.join(","))
            }
        };
        let mut names_seen = std::collections::HashSet::new();
        for (i, l) in rig.bind_local.iter().enumerate() {
            let mut name = rig.names[i].clone();
            while !names_seen.insert(name.to_ascii_lowercase()) {
                name.push('_');
            }
            nodes.push(format!(
                "{{\"name\":{},\"translation\":[{},{},{}],\"rotation\":[{},{},{},{}]{}}}",
                json_string(&name),
                l.t[0],
                l.t[1],
                l.t[2],
                l.q[0],
                l.q[1],
                l.q[2],
                l.q[3],
                children(i)
            ));
            if rig.parents[i].is_none() {
                scene_nodes.push(joint_node(i));
            }
        }
        // The skin also without a mesh: importers build their armature from it.
        {
            let ibm: Vec<f32> = rig.bind_global.iter().flat_map(|g| g.inverse().matrix()).collect();
            let v = b.view(&floats(ibm), None);
            let ibm = b.accessor(v, FLOAT, rig.names.len(), "MAT4", None);
            let joints: Vec<String> = (0..rig.names.len()).map(|i| joint_node(i).to_string()).collect();
            let root = rig.parents.iter().position(Option::is_none).map_or(1, joint_node);
            let _ = write!(extra, ",\"skins\":[{{\"inverseBindMatrices\":{ibm},\"skeleton\":{root},\"joints\":[{}]}}]", joints.join(","));
        }
        let mut animations = Vec::new();
        for clip in &rig.clips {
            let times: Vec<f32> = (0..clip.frames.len()).map(|f| f as f32 / clip.rate).collect();
            let v = b.view(&floats(times.iter().copied()), None);
            let last = *times.last().unwrap_or(&0.0);
            b.accessors
                .push(format!("{{\"bufferView\":{v},\"componentType\":{FLOAT},\"count\":{},\"type\":\"SCALAR\",\"min\":[0],\"max\":[{last}]}}", times.len()));
            let input = b.accessors.len() - 1;
            let (mut samplers, mut channels) = (Vec::new(), Vec::new());
            for j in 0..rig.names.len() {
                let t: Vec<f32> = clip.frames.iter().flat_map(|f| f[j].t).collect();
                let r: Vec<f32> = clip.frames.iter().flat_map(|f| f[j].q).collect();
                let v = b.view(&floats(t), None);
                let ta = b.accessor(v, FLOAT, clip.frames.len(), "VEC3", None);
                let v = b.view(&floats(r), None);
                let ra = b.accessor(v, FLOAT, clip.frames.len(), "VEC4", None);
                for (accessor, path) in [(ta, "translation"), (ra, "rotation")] {
                    samplers.push(format!("{{\"input\":{input},\"output\":{accessor},\"interpolation\":\"LINEAR\"}}"));
                    channels.push(format!("{{\"sampler\":{},\"target\":{{\"node\":{},\"path\":\"{path}\"}}}}", samplers.len() - 1, joint_node(j)));
                }
            }
            animations.push(format!("{{\"name\":{},\"samplers\":[{}],\"channels\":[{}]}}", json_string(&clip.name), samplers.join(","), channels.join(",")));
        }
        if !animations.is_empty() {
            let _ = write!(extra, ",\"animations\":[{}]", animations.join(","));
        }
    }
    while b.bin.len() % 4 != 0 {
        b.bin.push(0);
    }

    let buffer = if binary {
        format!("{{\"byteLength\":{}}}", b.bin.len())
    } else {
        format!("{{\"byteLength\":{},\"uri\":{}}}", b.bin.len(), json_string(&format!("{base}.bin")))
    };
    let scene: Vec<String> = scene_nodes.iter().map(usize::to_string).collect();
    let mut json = format!(
        "{{\"asset\":{{\"version\":\"2.0\",\"generator\":\"OpenXIII\"}},\"scene\":0,\"scenes\":[{{\"nodes\":[{}]}}],\"nodes\":[{}]{meshes_json},\
         \"accessors\":[{}],\"bufferViews\":[{}],\"buffers\":[{buffer}]{extra}",
        scene.join(","),
        nodes.join(","),
        b.accessors.join(","),
        b.views.join(","),
    );
    if !materials_json.is_empty() {
        let _ = write!(json, ",\"materials\":[{}]", materials_json.join(","));
    }
    if !images.is_empty() {
        let _ = write!(json, ",\"images\":[{}],\"textures\":[{}],\"samplers\":[{{\"wrapS\":10497,\"wrapT\":10497}}]", images.join(","), textures.join(","));
    }
    json.push('}');

    if !binary {
        return Ok((json.into_bytes(), Some(b.bin)));
    }
    let mut json = json.into_bytes();
    while json.len() % 4 != 0 {
        json.push(b' ');
    }
    let total = 12 + 8 + json.len() + 8 + b.bin.len();
    let mut glb = Vec::with_capacity(total);
    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total as u32).to_le_bytes());
    glb.extend_from_slice(&(json.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"JSON");
    glb.extend_from_slice(&json);
    glb.extend_from_slice(&(b.bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"BIN\0");
    glb.extend_from_slice(&b.bin);
    Ok((glb, None))
}
