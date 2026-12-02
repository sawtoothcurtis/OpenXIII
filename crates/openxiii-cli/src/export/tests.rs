use super::*;
use openxiii_assets::world::Image;

fn quad() -> (Model, Vec<Material>) {
    let model = Model {
        name: "Group.Quad".into(),
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]; 4],
        uvs: vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        parts: vec![Part { material: Some(0), triangles: vec![[0, 1, 2], [0, 2, 3]] }],
        export: 0,
        skeletal: false,
    };
    let image = Image { width: 2, height: 2, rgba: vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 0] };
    let half = Image { width: 1, height: 1, rgba: vec![128, 128, 128, 255] };
    (model, vec![Material { name: "Pack.Skin".into(), images: Some(vec![image, half]) }])
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("oxiii-export-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn obj_links_the_texture_only_when_asked() {
    let (model, materials) = quad();
    let dir = temp("obj");
    let path = dir.join("Quad.obj");
    obj::write(&path, &model, &materials, &[Some("Pack.Skin.png".into())]).unwrap();
    let obj = std::fs::read_to_string(&path).unwrap();
    assert_eq!(obj.lines().filter(|l| l.starts_with("v ")).count(), 4);
    assert_eq!(obj.lines().filter(|l| l.starts_with("f ")).count(), 2);
    assert!(obj.contains("vt 0 0\n"), "V is flipped for OBJ");
    let mtl = std::fs::read_to_string(dir.join("Quad.mtl")).unwrap();
    assert!(mtl.contains("map_Kd Pack.Skin.png") && mtl.contains("map_d Pack.Skin.png"));
    obj::write(&path, &model, &materials, &[None]).unwrap();
    assert!(!std::fs::read_to_string(dir.join("Quad.mtl")).unwrap().contains("map_Kd"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn glb_chunks_are_aligned_and_sized() {
    let (model, materials) = quad();
    let dir = temp("glb");
    let path = dir.join("Quad.glb");
    gltf::write(&path, &model, &materials, &[Some("Pack.Skin.png".into())], true, None, true).unwrap();
    let b = std::fs::read(&path).unwrap();
    assert_eq!(&b[0..4], b"glTF");
    assert_eq!(u32::from_le_bytes(b[8..12].try_into().unwrap()) as usize, b.len());
    let json_len = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    assert_eq!(json_len % 4, 0);
    let json = std::str::from_utf8(&b[20..20 + json_len]).unwrap();
    assert!(json.contains("\"mimeType\":\"image/png\"") && json.contains("\"alphaMode\":\"MASK\""));
    let bin_len = u32::from_le_bytes(b[20 + json_len..24 + json_len].try_into().unwrap()) as usize;
    assert_eq!(&b[24 + json_len..28 + json_len], b"BIN\0");
    assert_eq!(28 + json_len + bin_len, b.len());
    gltf::write(&dir.join("Quad.gltf"), &model, &materials, &[None], false, None, true).unwrap();
    let json = std::fs::read_to_string(dir.join("Quad.gltf")).unwrap();
    assert!(json.contains("\"uri\":\"Quad.bin\"") && !json.contains("images"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn fbx_records_end_where_they_say() {
    let (model, materials) = quad();
    let dir = temp("fbx");
    let path = dir.join("Quad.fbx");
    fbx::write(&path, &model, &materials, &[Some("Pack.Skin.png".into())], None, true, 1.0).unwrap();
    let b = std::fs::read(&path).unwrap();
    assert_eq!(&b[0..23], b"Kaydara FBX Binary  \0\x1a\0");
    // Walk the top-level records: each end offset leads to the next one, then the null record.
    let mut pos = 27;
    let mut names = Vec::new();
    loop {
        let end = u32::from_le_bytes(b[pos..pos + 4].try_into().unwrap()) as usize;
        if end == 0 {
            break;
        }
        let len = b[pos + 12] as usize;
        names.push(String::from_utf8_lossy(&b[pos + 13..pos + 13 + len]).to_string());
        assert!(end > pos && end <= b.len());
        pos = end;
    }
    assert_eq!(names, ["FBXHeaderExtension", "GlobalSettings", "Objects", "Connections"]);
    let text = String::from_utf8_lossy(&b);
    assert!(text.contains("RelativeFilename") && text.contains("Pack.Skin.png"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn image_headers() {
    let (_, materials) = quad();
    let images = materials[0].images.as_ref().unwrap();
    let tga = images::tga_bytes(&images[0]);
    assert_eq!(tga.len(), 18 + 16);
    assert_eq!((tga[2], tga[12], tga[14], tga[16], tga[17]), (2, 2, 2, 32, 0x28));
    assert_eq!(&tga[18..22], &[0, 0, 255, 255], "BGRA");
    let dds = images::dds_bytes(images);
    assert_eq!(&dds[0..4], b"DDS ");
    assert_eq!(dds.len(), 128 + 16 + 4);
    assert_eq!(u32::from_le_bytes(dds[28..32].try_into().unwrap()), 2, "mip count");
    let png = images::png_bytes(&images[0]).unwrap();
    assert_eq!(&png[1..4], b"PNG");
}

#[test]
fn smooth_normals_share_by_key() {
    let positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 0.0, 0.0]];
    let parts = vec![Part { material: None, triangles: vec![[0, 1, 2]] }];
    let n = smooth_normals(&positions, &parts, &[0, 1, 2, 0]);
    assert_eq!(n[0], [0.0, 1.0, 0.0]);
    assert_eq!(n[3], n[0], "same key, same normal");
}

#[test]
fn options() {
    let args: Vec<String> = ["--separate", "--format", "FBX", "--images", "tga", "--only", "crate", "--scale", "0.02"].iter().map(|s| s.to_string()).collect();
    let (o, game) = parse_options(&args).unwrap();
    assert_eq!((o.mode, o.model, o.image, o.only.as_str(), o.scale), (Mode::Separate, ModelFormat::Fbx, ImageFormat::Tga, "crate", 0.02));
    assert!(game.is_none());
    assert!(parse_options(&["--format".to_string(), "max".to_string()]).is_err());
    assert_eq!(file_name("Pkg.Group.A B/c"), "Pkg.Group.A_B_c");
}

fn two_joint_rig() -> anim::Rig {
    use anim::{Clip, Rig, Tr};
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let bend = Tr { q: [0.0, 0.0, half, half], t: [0.0, 1.0, 0.0] };
    let bind_local = vec![Tr::IDENTITY, Tr { q: [0.0, 0.0, 0.0, 1.0], t: [0.0, 1.0, 0.0] }];
    let parents = vec![None, Some(0)];
    let bind_global = anim::globals(&parents, &bind_local);
    Rig {
        names: vec!["Root".into(), "Arm".into()],
        parents,
        bind_local: bind_local.clone(),
        bind_global,
        vertex_joints: vec![[0, 0, 0, 0], [0, 0, 0, 0], [1, 0, 0, 0], [1, 0, 0, 0]],
        vertex_weights: vec![[1.0, 0.0, 0.0, 0.0]; 4],
        clips: vec![Clip { name: "Wave".into(), rate: 10.0, frames: vec![bind_local, vec![Tr::IDENTITY, bend]] }],
    }
}

#[test]
fn rigid_transforms_compose_and_invert() {
    use anim::Tr;
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let a = Tr { q: [0.0, half, 0.0, half], t: [1.0, 2.0, 3.0] };
    let b = Tr { q: [half, 0.0, 0.0, half], t: [-1.0, 0.5, 0.0] };
    let p = [0.3, -0.7, 2.0];
    let composed = a.then(&b).apply(p);
    let stepwise = a.apply(b.apply(p));
    let back = a.inverse().apply(a.apply(p));
    for k in 0..3 {
        assert!((composed[k] - stepwise[k]).abs() < 1e-5);
        assert!((back[k] - p[k]).abs() < 1e-5);
    }
    // 90 degrees about Z: Euler (0, 0, 90).
    let e = Tr { q: [0.0, 0.0, half, half], t: [0.0; 3] }.euler_xyz_degrees();
    assert!(e[0].abs() < 1e-4 && e[1].abs() < 1e-4 && (e[2] - 90.0).abs() < 1e-3, "{e:?}");
}

#[test]
fn euler_tracks_do_not_jump() {
    use anim::Tr;
    let frames: Vec<Vec<Tr>> = [170.0f32, 179.0, -179.0, -170.0]
        .iter()
        .map(|deg| {
            let h = deg.to_radians() / 2.0;
            vec![Tr { q: [0.0, 0.0, h.sin(), h.cos()], t: [0.0; 3] }]
        })
        .collect();
    let z: Vec<f64> = anim::euler_track(&frames, 0).iter().map(|e| e[2]).collect();
    assert!(z.windows(2).all(|w| (w[1] - w[0]).abs() < 20.0), "{z:?}");
}

#[test]
fn bvh_has_one_line_per_frame() {
    let rig = two_joint_rig();
    let text = bvh::file(&rig, &rig.clips[0].frames, 10.0);
    assert!(text.contains("ROOT Root") && text.contains("JOINT Arm") && text.contains("Frames: 2") && text.contains("Frame Time: 0.100000"));
    let motion = text.split("Frame Time: 0.100000\n").nth(1).unwrap();
    let lines: Vec<&str> = motion.lines().collect();
    assert_eq!(lines.len(), 2);
    // Root: 3 positions + 3 rotations, arm: 3 rotations; the second frame turns the arm 90° about Z.
    let last: Vec<f64> = lines[1].split(' ').map(|v| v.parse().unwrap()).collect();
    assert_eq!(last.len(), 9);
    assert!((last[6] - 90.0).abs() < 1e-3, "{last:?}");
}

#[test]
fn rigged_glb_and_fbx_carry_skin_and_animation() {
    let (mut model, materials) = quad();
    model.skeletal = true;
    let rig = two_joint_rig();
    let dir = temp("rig");
    let path = dir.join("Quad.glb");
    gltf::write(&path, &model, &materials, &[None], true, Some(&rig), true).unwrap();
    let b = std::fs::read(&path).unwrap();
    let json_len = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    let json = std::str::from_utf8(&b[20..20 + json_len]).unwrap();
    assert!(json.contains("\"skins\"") && json.contains("\"JOINTS_0\"") && json.contains("\"name\":\"Wave\"") && json.contains("\"MAT4\""));
    gltf::write(&path, &model, &materials, &[None], true, Some(&rig), false).unwrap();
    let b = std::fs::read(&path).unwrap();
    let json_len = u32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
    let json = std::str::from_utf8(&b[20..20 + json_len]).unwrap();
    assert!(!json.contains("\"meshes\"") && json.contains("\"skins\"") && json.contains("\"animations\""), "skeleton only");
    let fbx_path = dir.join("Quad.fbx");
    fbx::write(&fbx_path, &model, &materials, &[None], Some(&rig), true, 100.0).unwrap();
    let text = String::from_utf8_lossy(&std::fs::read(&fbx_path).unwrap()).to_string();
    for needle in ["LimbNode", "Cluster", "BindPose", "AnimStack", "AnimCurve", "Lcl Rotation"] {
        assert!(text.contains(needle), "{needle}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ase_points_come_back_unchanged_through_xiiied() {
    // Model (x, z, y) of game point (1, 2, 3); XIIIEd negates X on import.
    let (mut model, materials) = quad();
    model.positions = vec![[1.0, 3.0, 2.0], [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let dir = temp("ase");
    let path = dir.join("Quad.ase");
    ase::write(&path, &model, &materials, &[Some("Pack.Skin.png".into())]).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let v0 = text.lines().find(|l| l.trim_start().starts_with("*MESH_VERTEX 0")).unwrap();
    let xyz: Vec<f32> = v0.split_whitespace().skip(2).map(|v| v.parse().unwrap()).collect();
    let back = [-xyz[0], xyz[1], xyz[2]];
    assert_eq!(back, [1.0, 2.0, 3.0], "{v0}");
    assert!(text.contains("*BITMAP \"Pack.Skin.png\"") && text.contains("*MESH_NUMFACES 2"));
    assert!(!text.contains("-0.0000\t"), "no negative zero");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ase_faces_have_the_game_corner_order() {
    // Model triangles are the game's (a, c, b); the ASE carries the game's (a, b, c), the order
    // XIIIEd turns into outward faces (checked with its brush export).
    let (model, materials) = quad();
    let dir = temp("ase-order");
    let path = dir.join("Quad.ase");
    ase::write(&path, &model, &materials, &[None]).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let number = |l: &str| -> Vec<f32> { l.split_whitespace().filter_map(|w| w.parse().ok()).collect() };
    let vertex = |i: usize| -> [f32; 3] {
        let l = text.lines().find(|l| l.trim_start().starts_with(&format!("*MESH_VERTEX {i}\t"))).unwrap();
        let v = number(l);
        [v[1], v[2], v[3]]
    };
    let f0 = text.lines().find(|l| l.trim_start().starts_with("*MESH_FACE 0:")).unwrap();
    let ids: Vec<usize> = f0.split_whitespace().filter_map(|w| w.parse().ok()).collect();
    let [a, b, c] = [vertex(ids[0]), vertex(ids[1]), vertex(ids[2])];
    let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
    let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    // The quad faces model +Z, which is ASE +Y: in the game's order its corners turn the other way.
    assert!(n[1] < 0.0 && n[0].abs() < 1e-6 && n[2].abs() < 1e-6, "{f0} {n:?}");
    assert!(f0.contains("A: 0	B: 2	C: 1"), "{f0}");
    let _ = std::fs::remove_dir_all(dir);
}

/// One bone on track 0: keys at times 0 and 2 of a movement lasting 4, played over 8 frames.
fn turning_movement() -> (Vec<openxiii_assets::skeletal::Bone>, openxiii_assets::animation::Move) {
    use openxiii_assets::animation::{Move, Track};
    use openxiii_assets::skeletal::Bone;
    let bone = |flags| Bone { name: 0, flags, orientation: [0.0, 0.0, 0.0, 1.0], position: [1.0, 2.0, 3.0], parent: 0 };
    let half = (0.5f32.sqrt() * 32767.0) as i16;
    let raw_quats = vec![[0, 0, 0, 32767], [0, 0, half, half]];
    let movement = Move {
        root_speed: [0.0; 3],
        track_time: 4.0,
        start_bone: 0,
        flags: 0,
        bone_indices: vec![0],
        tracks: vec![Track { pos_start: 0, quat_start: 0, quat_count: 2, pos_count: 2 }],
        quats: raw_quats.iter().map(|q| q.map(|v| v as f32 / 32767.0)).collect(),
        raw_quats,
        positions: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
        times: vec![0.0, 2.0],
    };
    (vec![bone(0), bone(1), bone(0)], movement)
}

#[test]
fn animation_frames_are_read_as_the_engine_reads_them() {
    let (bones, movement) = turning_movement();
    // Bones 0 and 1 follow track 0, bone 2 has no track.
    let link = [Some(0), Some(0), None];
    let at = |frame: f32| anim::movement_locals(&bones, &link, Some(&movement), 8, frame);
    // Frame 2 of 8 is time 1 of 4: half-way between the two keys (22.5 degrees about Z).
    let pose = at(2.0);
    let (sin, cos) = (22.5f32.to_radians().sin(), 22.5f32.to_radians().cos());
    assert!((pose[0].0[2] - sin).abs() < 1e-3 && (pose[0].0[3] - cos).abs() < 1e-3, "{:?}", pose[0].0);
    assert!((pose[0].1[0] - 5.0).abs() < 1e-3, "{:?}", pose[0].1);
    // A bone flagged so keeps its reference position, and still turns.
    assert_eq!(pose[1].1, [1.0, 2.0, 3.0]);
    assert_eq!(pose[1].0, pose[0].0);
    // A bone without a track keeps its reference pose.
    assert_eq!(pose[2], ([0.0, 0.0, 0.0, 1.0], [1.0, 2.0, 3.0]));
    // Frame 4 of 8 is time 2: the second key, not a frame number taken for a time.
    let pose = at(4.0);
    assert!((pose[0].0[2] - 0.5f32.sqrt()).abs() < 1e-3 && (pose[0].1[0] - 10.0).abs() < 1e-3, "{:?}", pose[0]);
    // No movement: the reference pose everywhere.
    assert_eq!(anim::movement_locals(&bones, &link, None, 8, 2.0)[0], ([0.0, 0.0, 0.0, 1.0], [1.0, 2.0, 3.0]));
}
