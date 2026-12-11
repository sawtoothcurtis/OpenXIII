//! `oxiii export` without arguments: asks in the console what to export, for people who do not
//! use the command line. Also started by "Export models.cmd".

use super::{run, Content, ImageFormat, Mode, ModelFormat, Options, Units};
use openxiii_package::{child_any_case, Package};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

/// Asks a question and returns the answer (the console closed: exits).
pub fn ask_line(question: &str) -> String {
    ask(question)
}

fn ask(question: &str) -> String {
    print!("{question} ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    if std::io::stdin().lock().read_line(&mut line).unwrap_or(0) == 0 {
        std::process::exit(0);
    }
    line.trim().trim_matches('"').to_string()
}

/// Asks for one of `choices` (numbered from 1); Enter gives the first.
fn choose(title: &str, choices: &[&str]) -> usize {
    println!();
    println!("{title}");
    for (i, c) in choices.iter().enumerate() {
        println!("  {}. {c}", i + 1);
    }
    loop {
        let a = ask(&format!("Your choice (1-{}, Enter = 1):", choices.len()));
        if a.is_empty() {
            return 0;
        }
        if let Ok(n) = a.parse::<usize>() {
            if (1..=choices.len()).contains(&n) {
                return n - 1;
            }
        }
        println!("Please type a number between 1 and {}.", choices.len());
    }
}

fn valid_game(dir: &Path) -> bool {
    child_any_case(&openxiii_package::system_dir(dir), "Engine.u").is_file()
}

/// The game folder OpenXIII remembers (chosen at its first launch), or one next to this program.
pub fn known_game() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("OXIII_GAME").map(PathBuf::from).filter(|d| valid_game(d)) {
        return Some(dir);
    }
    let settings = std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("OpenXIII").join("OpenXIII.ini"));
    if let Some(text) = settings.and_then(|f| std::fs::read_to_string(f).ok()) {
        if let Some(dir) = text.lines().find_map(|l| l.trim().strip_prefix("GameDir=")).map(|d| PathBuf::from(d.trim())) {
            if valid_game(&dir) {
                return Some(dir);
            }
        }
    }
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().skip(1).take(3).find(|d| valid_game(d) || valid_game(&d.join("game"))).map(|d| if valid_game(d) { d.to_path_buf() } else { d.join("game") })
}

pub fn game_folder() -> PathBuf {
    if let Some(dir) = known_game() {
        println!("Original game: {}", dir.display());
        return dir;
    }
    loop {
        let a = ask("Folder of the original XIII game (you can drag it here, then press Enter):");
        let mut dir = PathBuf::from(&a);
        if dir.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("System")) {
            dir.pop();
        }
        if valid_game(&dir) {
            return dir;
        }
        println!("This folder does not contain XIII (no System\\Engine.u). Try again.");
    }
}

/// Packages of `dir` (not recursive) with an extension of `extensions` and, if `classes`
/// is not empty, at least one object of those classes.
fn packages(dir: &Path, extensions: &[&str], classes: &[&str]) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir).map(|r| r.filter_map(|e| e.ok().map(|e| e.path())).collect()).unwrap_or_default();
    files.retain(|f| f.is_file() && f.extension().and_then(|e| e.to_str()).is_some_and(|e| extensions.iter().any(|x| e.eq_ignore_ascii_case(x))));
    if !classes.is_empty() {
        files.retain(|f| {
            let Ok(data) = std::fs::read(f) else { return false };
            let Ok(p) = Package::parse(&data) else { return false };
            (0..p.exports.len()).any(|i| classes.contains(&p.export_class(i)) && p.exports[i].serial_size != 0)
        });
    }
    files.sort_by_key(|f| f.file_name().map(|n| n.to_ascii_lowercase()));
    files
}

fn pick_files(files: &[PathBuf], what: &str) -> Vec<PathBuf> {
    println!();
    println!("{what}:");
    for (i, f) in files.iter().enumerate() {
        println!("  {:3}. {}", i + 1, f.file_stem().unwrap_or_default().to_string_lossy());
    }
    loop {
        let a = ask("Type a number, several separated by spaces, or \"all\":");
        if a.eq_ignore_ascii_case("all") {
            return files.to_vec();
        }
        let picked: Option<Vec<PathBuf>> =
            a.split([' ', ',']).filter(|s| !s.is_empty()).map(|s| s.parse::<usize>().ok().and_then(|n| files.get(n.wrapping_sub(1)).cloned())).collect();
        match picked {
            Some(p) if !p.is_empty() => return p,
            _ => println!("Please type numbers from the list."),
        }
    }
}

pub fn wizard() -> Result<(), String> {
    println!("OpenXIII model export");
    println!("Exports the 3D models and textures of XIII from your own copy of the game.");
    println!("They belong to Ubisoft: use them for personal projects and mods only.");
    println!();
    let game = game_folder();
    let system = openxiii_package::system_dir(&game);
    let source = choose(
        "What do you want to export?",
        &[
            "Objects and scenery (StaticMeshes folder)",
            "Characters, weapons and vehicles (System folder)",
            "Objects stored inside a map (Maps folder)",
            "Textures only (TexturesPC folder)",
        ],
    );
    let (dir, extensions, classes): (PathBuf, &[&str], &[&str]) = match source {
        0 => (child_any_case(&game, "StaticMeshes"), &["usx"], &[]),
        1 => {
            // The models are in System\PC in the PC release.
            let pc = child_any_case(&system, "PC");
            (if pc.is_dir() { pc } else { system.clone() }, &["u", "ukx"], &["SkeletalMesh", "StaticMesh"])
        }
        2 => (child_any_case(&game, "Maps"), &["unr"], &["StaticMesh"]),
        _ => (child_any_case(&game, "TexturesPC"), &["utx"], &[]),
    };
    if source == 1 || source == 2 {
        println!("Looking for the files that contain models...");
    }
    let files = packages(&dir, extensions, classes);
    if files.is_empty() {
        return Err(format!("no package found in {}", dir.display()));
    }
    let picked = pick_files(&files, "Files");
    let only = ask("\nOnly the names containing (Enter = everything):");

    let mut options = Options { only, ..Options::default() };
    if source == 3 {
        options.mode = Mode::TexturesOnly;
    } else {
        options.mode = [Mode::Textured, Mode::Separate][choose(
            "How?",
            &[
                "Textured models (the textures are already applied when you open them)",
                "Models and textures as separate files (you apply the textures yourself)",
            ],
        )];
        options.model = [ModelFormat::Obj, ModelFormat::Glb, ModelFormat::Gltf, ModelFormat::Fbx, ModelFormat::Bvh, ModelFormat::Psk, ModelFormat::Ase][choose(
            "Model format:",
            &[
                "OBJ (+ MTL): opens everywhere",
                "GLB: one file with the textures inside (Blender, Godot, web)",
                "glTF: .gltf + .bin + images",
                "FBX: Blender, Unity, Unreal, 3ds Max, Maya",
                "BVH: skeleton and motion only (characters), one file per animation",
                "PSK + PSA: Unreal ActorX (model, skeleton, animations), in game units",
                "ASE: static meshes for XIIIEd (File > Import in the Static Mesh browser), in game units",
            ],
        )];
        if source == 1 && matches!(options.model, ModelFormat::Glb | ModelFormat::Gltf | ModelFormat::Fbx | ModelFormat::Psk) {
            options.content = [Content::Full, Content::SkeletonOnly, Content::MeshOnly][choose(
                "Characters:",
                &["Textured model, skeleton and all its animations", "Skeleton and animations only (no model)", "Model only (no skeleton)"],
            )];
        }
    }
    let glb_textured = options.mode == Mode::Textured && options.model == ModelFormat::Glb;
    let gltf_textured = options.mode == Mode::Textured && options.model == ModelFormat::Gltf;
    if glb_textured {
        println!("\nThe textures go inside the GLB file (PNG).");
    } else if gltf_textured {
        println!("\nglTF textures are PNG images.");
    } else {
        options.image = [ImageFormat::Png, ImageFormat::Tga, ImageFormat::Dds][choose("Texture format:", &["PNG", "TGA", "DDS (with every mip level)"])];
    }

    if options.mode != Mode::TexturesOnly {
        options.units = [Units::Metres, Units::Unreal][choose(
            "Size:",
            &["Real size (metres; centimetres in FBX)", "Game units: 1 unit of the game = 1 unit (to bring the model back into XIIIEd)"],
        )];
    }
    let default_out = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("Exports"))).unwrap_or_else(|| PathBuf::from("Exports"));
    let a = ask(&format!("\nOutput folder (Enter = {}):", default_out.display()));
    let out = if a.is_empty() { default_out } else { PathBuf::from(a) };

    println!("\nExporting...");
    let mut total = super::Report::default();
    for file in &picked {
        let report = run(&game, file, &out, &options)?;
        println!(
            "  {}: {} models, {} animations, {} textures",
            file.file_stem().unwrap_or_default().to_string_lossy(),
            report.models,
            report.animations,
            report.textures
        );
        total.models += report.models;
        total.animations += report.animations;
        total.textures += report.textures;
        total.missing_textures += report.missing_textures;
        total.failed.extend(report.failed);
    }
    println!();
    super::print_report(&total, &out);
    #[cfg(windows)]
    if total.models + total.textures > 0 && out.is_dir() {
        let _ = std::process::Command::new("explorer").arg(&out).spawn();
    }
    Ok(())
}
