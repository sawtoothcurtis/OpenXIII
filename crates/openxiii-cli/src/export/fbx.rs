//! Binary FBX 7.4 (the version Blender, Maya, 3ds Max and Unity read): one mesh, its
//! materials and, when linked, their textures as files beside the model.

use super::anim::{Rig, Tr};
use super::{file_name, Material, Model};
use std::path::Path;

enum Prop {
    I32(i32),
    I64(i64),
    F64(f64),
    Str(Vec<u8>),
    I32s(Vec<i32>),
    F64s(Vec<f64>),
    F32s(Vec<f32>),
    I64s(Vec<i64>),
}

fn s(v: &str) -> Prop {
    Prop::Str(v.as_bytes().to_vec())
}

/// FBX object name: "Name\0\x01Class".
fn object_name(name: &str, class: &str) -> Prop {
    let mut b = name.as_bytes().to_vec();
    b.extend_from_slice(b"\0\x01");
    b.extend_from_slice(class.as_bytes());
    Prop::Str(b)
}

struct Node {
    name: &'static str,
    props: Vec<Prop>,
    children: Vec<Node>,
}

fn node(name: &'static str, props: Vec<Prop>) -> Node {
    Node { name, props, children: Vec::new() }
}

fn parent(name: &'static str, props: Vec<Prop>, children: Vec<Node>) -> Node {
    Node { name, props, children }
}

fn write_props(props: &[Prop], out: &mut Vec<u8>) {
    for p in props {
        match p {
            Prop::I32(v) => {
                out.push(b'I');
                out.extend_from_slice(&v.to_le_bytes());
            }
            Prop::I64(v) => {
                out.push(b'L');
                out.extend_from_slice(&v.to_le_bytes());
            }
            Prop::F64(v) => {
                out.push(b'D');
                out.extend_from_slice(&v.to_le_bytes());
            }
            Prop::Str(v) => {
                out.push(b'S');
                out.extend_from_slice(&(v.len() as u32).to_le_bytes());
                out.extend_from_slice(v);
            }
            Prop::I32s(v) => {
                out.push(b'i');
                out.extend_from_slice(&(v.len() as u32).to_le_bytes());
                out.extend_from_slice(&0u32.to_le_bytes());
                out.extend_from_slice(&((v.len() * 4) as u32).to_le_bytes());
                v.iter().for_each(|x| out.extend_from_slice(&x.to_le_bytes()));
            }
            Prop::F32s(v) => {
                out.push(b'f');
                out.extend_from_slice(&(v.len() as u32).to_le_bytes());
                out.extend_from_slice(&0u32.to_le_bytes());
                out.extend_from_slice(&((v.len() * 4) as u32).to_le_bytes());
                v.iter().for_each(|x| out.extend_from_slice(&x.to_le_bytes()));
            }
            Prop::I64s(v) => {
                out.push(b'l');
                out.extend_from_slice(&(v.len() as u32).to_le_bytes());
                out.extend_from_slice(&0u32.to_le_bytes());
                out.extend_from_slice(&((v.len() * 8) as u32).to_le_bytes());
                v.iter().for_each(|x| out.extend_from_slice(&x.to_le_bytes()));
            }
            Prop::F64s(v) => {
                out.push(b'd');
                out.extend_from_slice(&(v.len() as u32).to_le_bytes());
                out.extend_from_slice(&0u32.to_le_bytes());
                out.extend_from_slice(&((v.len() * 8) as u32).to_le_bytes());
                v.iter().for_each(|x| out.extend_from_slice(&x.to_le_bytes()));
            }
        }
    }
}

const NULL_RECORD: [u8; 13] = [0; 13];

fn write_node(n: &Node, out: &mut Vec<u8>) {
    let start = out.len();
    out.extend_from_slice(&[0; 12]);
    out.push(n.name.len() as u8);
    out.extend_from_slice(n.name.as_bytes());
    let props_start = out.len();
    write_props(&n.props, out);
    let props_len = out.len() - props_start;
    if !n.children.is_empty() || n.props.is_empty() {
        for c in &n.children {
            write_node(c, out);
        }
        out.extend_from_slice(&NULL_RECORD);
    }
    let end = out.len() as u32;
    out[start..start + 4].copy_from_slice(&end.to_le_bytes());
    out[start + 4..start + 8].copy_from_slice(&(n.props.len() as u32).to_le_bytes());
    out[start + 8..start + 12].copy_from_slice(&(props_len as u32).to_le_bytes());
}

/// A Properties70 "P" entry.
fn p(name: &str, kind: &str, label: &str, values: Vec<Prop>) -> Node {
    let mut props = vec![s(name), s(kind), s(label), s("")];
    props.extend(values);
    node("P", props)
}

pub fn write(path: &Path, model: &Model, materials: &[Material], links: &[Option<String>], rig: Option<&Rig>, mesh: bool, unit_scale: f64) -> std::io::Result<()> {
    // Materials used by this model, in the order they appear.
    let mut used: Vec<usize> = Vec::new();
    for part in model.parts.iter().filter(|_| mesh) {
        if let Some(m) = part.material {
            if !used.contains(&m) {
                used.push(m);
            }
        }
    }

    let mut vertices = Vec::with_capacity(model.positions.len() * 3);
    for v in &model.positions {
        vertices.extend(v.iter().map(|&x| x as f64));
    }
    let (mut polygon_vertices, mut normals, mut uv_index, mut material_index) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for part in &model.parts {
        let slot = part.material.and_then(|m| used.iter().position(|&u| u == m)).map_or(0, |i| i as i32);
        for t in &part.triangles {
            for (k, &i) in t.iter().enumerate() {
                // The last index of a polygon is stored as -(index + 1).
                polygon_vertices.push(if k == 2 { -(i as i32) - 1 } else { i as i32 });
                normals.extend(model.normals[i as usize].iter().map(|&x| x as f64));
                uv_index.push(i as i32);
            }
            material_index.push(slot);
        }
    }
    let uvs: Vec<f64> = model.uvs.iter().flat_map(|t| [t[0] as f64, 1.0 - t[1] as f64]).collect();

    const GEOMETRY: i64 = 1_000_001;
    const MODEL: i64 = 1_000_002;
    let material_id = |i: usize| 2_000_000 + i as i64;
    let texture_id = |i: usize| 3_000_000 + i as i64;
    let video_id = |i: usize| 4_000_000 + i as i64;
    let name = file_name(&model.name);

    let layer_element = |kind: &str| parent("LayerElement", vec![], vec![node("Type", vec![s(kind)]), node("TypedIndex", vec![Prop::I32(0)])]);
    let geometry = parent(
        "Geometry",
        vec![Prop::I64(GEOMETRY), object_name(&name, "Geometry"), s("Mesh")],
        vec![
            node("GeometryVersion", vec![Prop::I32(124)]),
            node("Vertices", vec![Prop::F64s(vertices)]),
            node("PolygonVertexIndex", vec![Prop::I32s(polygon_vertices)]),
            parent(
                "LayerElementNormal",
                vec![Prop::I32(0)],
                vec![
                    node("Version", vec![Prop::I32(101)]),
                    node("Name", vec![s("")]),
                    node("MappingInformationType", vec![s("ByPolygonVertex")]),
                    node("ReferenceInformationType", vec![s("Direct")]),
                    node("Normals", vec![Prop::F64s(normals)]),
                ],
            ),
            parent(
                "LayerElementUV",
                vec![Prop::I32(0)],
                vec![
                    node("Version", vec![Prop::I32(101)]),
                    node("Name", vec![s("UVMap")]),
                    node("MappingInformationType", vec![s("ByPolygonVertex")]),
                    node("ReferenceInformationType", vec![s("IndexToDirect")]),
                    node("UV", vec![Prop::F64s(uvs)]),
                    node("UVIndex", vec![Prop::I32s(uv_index)]),
                ],
            ),
            parent(
                "LayerElementMaterial",
                vec![Prop::I32(0)],
                vec![
                    node("Version", vec![Prop::I32(101)]),
                    node("Name", vec![s("")]),
                    node("MappingInformationType", vec![s(if used.len() > 1 { "ByPolygon" } else { "AllSame" })]),
                    node("ReferenceInformationType", vec![s("IndexToDirect")]),
                    node("Materials", vec![Prop::I32s(if used.len() > 1 { material_index } else { vec![0] })]),
                ],
            ),
            parent(
                "Layer",
                vec![Prop::I32(0)],
                vec![
                    node("Version", vec![Prop::I32(100)]),
                    layer_element("LayerElementNormal"),
                    layer_element("LayerElementUV"),
                    layer_element("LayerElementMaterial"),
                ],
            ),
        ],
    );
    let model_node = parent(
        "Model",
        vec![Prop::I64(MODEL), object_name(&name, "Model"), s("Mesh")],
        vec![
            node("Version", vec![Prop::I32(232)]),
            parent("Properties70", vec![], vec![]),
            node("Shading", vec![Prop::I32(1)]),
            node("Culling", vec![s("CullingOff")]),
        ],
    );

    let (mut objects, mut connections) = if mesh {
        (
            vec![geometry, model_node],
            vec![node("C", vec![s("OO"), Prop::I64(MODEL), Prop::I64(0)]), node("C", vec![s("OO"), Prop::I64(GEOMETRY), Prop::I64(MODEL)])],
        )
    } else {
        (Vec::new(), Vec::new())
    };
    if let Some(rig) = rig {
        skeleton(rig, &name, mesh, &mut objects, &mut connections);
    }
    for (slot, &m) in used.iter().enumerate() {
        let material = &materials[m];
        let material_name = file_name(&material.name);
        objects.push(parent(
            "Material",
            vec![Prop::I64(material_id(slot)), object_name(&material_name, "Material"), s("")],
            vec![
                node("Version", vec![Prop::I32(102)]),
                node("ShadingModel", vec![s("lambert")]),
                node("MultiLayer", vec![Prop::I32(0)]),
                parent(
                    "Properties70",
                    vec![],
                    vec![
                        p("DiffuseColor", "Color", "", vec![Prop::F64(1.0), Prop::F64(1.0), Prop::F64(1.0)]),
                        p("DiffuseFactor", "Number", "", vec![Prop::F64(1.0)]),
                    ],
                ),
            ],
        ));
        connections.push(node("C", vec![s("OO"), Prop::I64(material_id(slot)), Prop::I64(MODEL)]));
        if let Some(file) = &links[m] {
            objects.push(parent(
                "Video",
                vec![Prop::I64(video_id(slot)), object_name(&material_name, "Video"), s("Clip")],
                vec![node("Type", vec![s("Clip")]), node("FileName", vec![s(file)]), node("RelativeFilename", vec![s(file)])],
            ));
            objects.push(parent(
                "Texture",
                vec![Prop::I64(texture_id(slot)), object_name(&material_name, "Texture"), s("")],
                vec![
                    node("Type", vec![s("TextureVideoClip")]),
                    node("Version", vec![Prop::I32(202)]),
                    node("TextureName", vec![object_name(&material_name, "Texture")]),
                    node("Media", vec![object_name(&material_name, "Video")]),
                    node("FileName", vec![s(file)]),
                    node("RelativeFilename", vec![s(file)]),
                ],
            ));
            connections.push(node("C", vec![s("OP"), Prop::I64(texture_id(slot)), Prop::I64(material_id(slot)), s("DiffuseColor")]));
            // The alpha channel is a cut-out mask in the game: it is not linked as transparency,
            // which FBX importers turn into a see-through material.
            connections.push(node("C", vec![s("OO"), Prop::I64(video_id(slot)), Prop::I64(texture_id(slot))]));
        }
    }

    let root = vec![
        parent(
            "FBXHeaderExtension",
            vec![],
            vec![node("FBXHeaderVersion", vec![Prop::I32(1003)]), node("FBXVersion", vec![Prop::I32(7400)]), node("Creator", vec![s("OpenXIII")])],
        ),
        parent(
            "GlobalSettings",
            vec![],
            vec![
                node("Version", vec![Prop::I32(1000)]),
                parent(
                    "Properties70",
                    vec![],
                    vec![
                        p("UpAxis", "int", "Integer", vec![Prop::I32(1)]),
                        p("UpAxisSign", "int", "Integer", vec![Prop::I32(1)]),
                        p("FrontAxis", "int", "Integer", vec![Prop::I32(2)]),
                        p("FrontAxisSign", "int", "Integer", vec![Prop::I32(1)]),
                        p("CoordAxis", "int", "Integer", vec![Prop::I32(0)]),
                        p("CoordAxisSign", "int", "Integer", vec![Prop::I32(1)]),
                        p("UnitScaleFactor", "double", "Number", vec![Prop::F64(unit_scale)]),
                        p("OriginalUnitScaleFactor", "double", "Number", vec![Prop::F64(unit_scale)]),
                    ],
                ),
            ],
        ),
        parent("Objects", vec![], objects),
        parent("Connections", vec![], connections),
    ];

    let mut out = Vec::new();
    out.extend_from_slice(b"Kaydara FBX Binary  \0\x1a\0");
    out.extend_from_slice(&7400u32.to_le_bytes());
    for n in &root {
        write_node(n, &mut out);
    }
    out.extend_from_slice(&NULL_RECORD);
    // Footer: an id, padding to 16 bytes, the version, then 120 zeros and the magic.
    out.extend_from_slice(&[0xfa, 0xbc, 0xab, 0x09, 0xd0, 0xc8, 0xd4, 0x66, 0xb1, 0x76, 0xfb, 0x83, 0x1c, 0xf7, 0x26, 0x7e]);
    out.extend_from_slice(&[0; 4]);
    while out.len() % 16 != 0 {
        out.push(0);
    }
    out.extend_from_slice(&7400u32.to_le_bytes());
    out.extend_from_slice(&[0; 120]);
    out.extend_from_slice(&[0xf8, 0x5a, 0x8c, 0x6a, 0xde, 0xf5, 0xd9, 0x7e, 0xec, 0xe9, 0x0c, 0xe3, 0x75, 0x8f, 0x29, 0x0b]);
    std::fs::write(path, out)
}

/// FBX time units per second.
const KTIME: f64 = 46_186_158_000.0;

fn matrix(t: &Tr) -> Prop {
    Prop::F64s(t.matrix().iter().map(|&v| v as f64).collect())
}

fn lcl(name: &str, v: [f64; 3]) -> Node {
    p(name, if name == "Lcl Scaling" { "Lcl Scaling" } else { name }, "", vec![Prop::F64(v[0]), Prop::F64(v[1]), Prop::F64(v[2])])
}

/// Joints (LimbNode models), the skin and its clusters, the bind pose and one animation take
/// (AnimationStack) per clip.
fn skeleton(rig: &Rig, mesh_name: &str, mesh: bool, objects: &mut Vec<Node>, connections: &mut Vec<Node>) {
    let mut next = 10_000_000i64;
    let mut id = || {
        next += 1;
        next
    };
    let joint_ids: Vec<i64> = (0..rig.names.len()).map(|_| id()).collect();
    let mut seen = std::collections::HashSet::new();
    let names: Vec<String> = rig
        .names
        .iter()
        .map(|n| {
            let mut n = file_name(n);
            while !seen.insert(n.to_ascii_lowercase()) {
                n.push('_');
            }
            n
        })
        .collect();
    for (i, l) in rig.bind_local.iter().enumerate() {
        let attribute = id();
        objects.push(parent(
            "NodeAttribute",
            vec![Prop::I64(attribute), object_name(&names[i], "NodeAttribute"), s("LimbNode")],
            vec![node("TypeFlags", vec![s("Skeleton")])],
        ));
        objects.push(parent(
            "Model",
            vec![Prop::I64(joint_ids[i]), object_name(&names[i], "Model"), s("LimbNode")],
            vec![
                node("Version", vec![Prop::I32(232)]),
                parent(
                    "Properties70",
                    vec![],
                    vec![
                        p("Lcl Translation", "Lcl Translation", "", vec![Prop::F64(l.t[0] as f64), Prop::F64(l.t[1] as f64), Prop::F64(l.t[2] as f64)]),
                        lcl("Lcl Rotation", l.euler_xyz_degrees()),
                    ],
                ),
                node("Shading", vec![Prop::I32(1)]),
                node("Culling", vec![s("CullingOff")]),
            ],
        ));
        connections.push(node("C", vec![s("OO"), Prop::I64(attribute), Prop::I64(joint_ids[i])]));
        let parent_id = rig.parents[i].map_or(0, |p| joint_ids[p]);
        connections.push(node("C", vec![s("OO"), Prop::I64(joint_ids[i]), Prop::I64(parent_id)]));
    }

    if mesh {
        let skin = id();
        objects.push(parent(
            "Deformer",
            vec![Prop::I64(skin), object_name("Skin", "Deformer"), s("Skin")],
            vec![node("Version", vec![Prop::I32(101)]), node("Link_DeformAcuracy", vec![Prop::F64(50.0)])],
        ));
        connections.push(node("C", vec![s("OO"), Prop::I64(skin), Prop::I64(1_000_001)]));
        let mut pose_nodes = vec![parent("PoseNode", vec![], vec![node("Node", vec![Prop::I64(1_000_002)]), node("Matrix", vec![matrix(&Tr::IDENTITY)])])];
        for (j, g) in rig.bind_global.iter().enumerate() {
            let (mut indexes, mut weights) = (Vec::new(), Vec::new());
            for (v, (js, ws)) in rig.vertex_joints.iter().zip(&rig.vertex_weights).enumerate() {
                for k in 0..4 {
                    if js[k] as usize == j && ws[k] > 0.0 {
                        indexes.push(v as i32);
                        weights.push(ws[k] as f64);
                    }
                }
            }
            let cluster = id();
            objects.push(parent(
                "Deformer",
                vec![Prop::I64(cluster), object_name(&names[j], "SubDeformer"), s("Cluster")],
                vec![
                    node("Version", vec![Prop::I32(100)]),
                    node("UserData", vec![s(""), s("")]),
                    node("Indexes", vec![Prop::I32s(indexes)]),
                    node("Weights", vec![Prop::F64s(weights)]),
                    node("Transform", vec![matrix(&g.inverse())]),
                    node("TransformLink", vec![matrix(g)]),
                ],
            ));
            connections.push(node("C", vec![s("OO"), Prop::I64(cluster), Prop::I64(skin)]));
            connections.push(node("C", vec![s("OO"), Prop::I64(joint_ids[j]), Prop::I64(cluster)]));
            pose_nodes.push(parent("PoseNode", vec![], vec![node("Node", vec![Prop::I64(joint_ids[j])]), node("Matrix", vec![matrix(g)])]));
        }
        let mut pose =
            vec![node("Type", vec![s("BindPose")]), node("Version", vec![Prop::I32(100)]), node("NbPoseNodes", vec![Prop::I32(pose_nodes.len() as i32)])];
        pose.extend(pose_nodes);
        objects.push(parent("Pose", vec![Prop::I64(id()), object_name(&format!("{mesh_name}_BindPose"), "Pose"), s("BindPose")], pose));
    }

    for clip in &rig.clips {
        let stack = id();
        let layer = id();
        let times: Vec<i64> = (0..clip.frames.len()).map(|f| (f as f64 / clip.rate as f64 * KTIME).round() as i64).collect();
        let stop = *times.last().unwrap_or(&0);
        objects.push(parent(
            "AnimationStack",
            vec![Prop::I64(stack), object_name(&clip.name, "AnimStack"), s("")],
            vec![parent(
                "Properties70",
                vec![],
                vec![
                    p("LocalStart", "KTime", "Time", vec![Prop::I64(0)]),
                    p("LocalStop", "KTime", "Time", vec![Prop::I64(stop)]),
                    p("ReferenceStart", "KTime", "Time", vec![Prop::I64(0)]),
                    p("ReferenceStop", "KTime", "Time", vec![Prop::I64(stop)]),
                ],
            )],
        ));
        objects.push(node("AnimationLayer", vec![Prop::I64(layer), object_name("BaseLayer", "AnimLayer"), s("")]));
        connections.push(node("C", vec![s("OO"), Prop::I64(layer), Prop::I64(stack)]));
        for j in 0..rig.names.len() {
            let euler = super::anim::euler_track(&clip.frames, j);
            let translation: Vec<[f64; 3]> = clip.frames.iter().map(|f| f[j].t.map(|v| v as f64)).collect();
            for (label, property, values) in [("T", "Lcl Translation", &translation), ("R", "Lcl Rotation", &euler)] {
                let curve_node = id();
                let first = values.first().copied().unwrap_or([0.0; 3]);
                objects.push(parent(
                    "AnimationCurveNode",
                    vec![Prop::I64(curve_node), object_name(label, "AnimCurveNode"), s("")],
                    vec![parent(
                        "Properties70",
                        vec![],
                        vec![
                            p("d|X", "Number", "", vec![Prop::F64(first[0])]),
                            p("d|Y", "Number", "", vec![Prop::F64(first[1])]),
                            p("d|Z", "Number", "", vec![Prop::F64(first[2])]),
                        ],
                    )],
                ));
                connections.push(node("C", vec![s("OO"), Prop::I64(curve_node), Prop::I64(layer)]));
                connections.push(node("C", vec![s("OP"), Prop::I64(curve_node), Prop::I64(joint_ids[j]), s(property)]));
                for (axis, channel) in ["d|X", "d|Y", "d|Z"].iter().enumerate() {
                    let curve = id();
                    let keys: Vec<f32> = values.iter().map(|v| v[axis] as f32).collect();
                    objects.push(parent(
                        "AnimationCurve",
                        vec![Prop::I64(curve), object_name("", "AnimCurve"), s("")],
                        vec![
                            node("Default", vec![Prop::F64(keys[0] as f64)]),
                            node("KeyVer", vec![Prop::I32(4009)]),
                            node("KeyTime", vec![Prop::I64s(times.clone())]),
                            node("KeyValueFloat", vec![Prop::F32s(keys)]),
                            // Linear interpolation for every key.
                            node("KeyAttrFlags", vec![Prop::I32s(vec![0x0000_0004])]),
                            node("KeyAttrDataFloat", vec![Prop::F32s(vec![0.0, 0.0, 0.0, 0.0])]),
                            node("KeyAttrRefCount", vec![Prop::I32s(vec![times.len() as i32])]),
                        ],
                    ));
                    connections.push(node("C", vec![s("OP"), Prop::I64(curve), Prop::I64(curve_node), s(channel)]));
                }
            }
        }
    }
}
