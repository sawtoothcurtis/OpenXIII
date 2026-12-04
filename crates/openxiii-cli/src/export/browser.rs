//! `oxiii browse`: a model browser in the web browser. Lists the game's models, shows the chosen
//! one in 3D (turn, zoom, textures on or off) and exports it. A small server on 127.0.0.1 only,
//! for this computer; every request needs the random key of the address it opens.

use super::{anim, gltf, is_model, model_of, run, Content, ImageFormat, Materials, Mode, ModelFormat, Options, Units};
use openxiii_package::library::Library;
use openxiii_package::{child_any_case, ObjectRef, Package};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};

const PAGE: &str = include_str!("browser.html");

struct Entry {
    category: &'static str,
    path: PathBuf,
}

struct State {
    game: PathBuf,
    library: Library,
    files: Vec<Entry>,
    out: PathBuf,
    /// Opens the web browser and shows the exports in Explorer (off with --no-open).
    open: bool,
}

fn packages(dir: &Path, extension: &str, classes: &[&str]) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir).map(|r| r.filter_map(|e| e.ok().map(|e| e.path())).collect()).unwrap_or_default();
    files.retain(|f| f.is_file() && f.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(extension)));
    if !classes.is_empty() {
        files.retain(|f| {
            let Ok(data) = std::fs::read(f) else { return false };
            let Ok(p) = Package::parse(&data) else { return false };
            (0..p.exports.len()).any(|i| is_model(&p, i).is_some_and(|c| classes.contains(&c)))
        });
    }
    files.sort_by_key(|f| f.file_name().map(|n| n.to_ascii_lowercase()));
    files
}

fn files_of(game: &Path) -> Vec<Entry> {
    let system = openxiii_package::system_dir(game);
    // The console prototypes keep their models in System/XBOX or System/PSX2, and the PS2
    // builds name their folders StaticMeshesPSX2 and MapsPSX2.
    let platform = ["PC", "XBOX", "PSX2"].iter().map(|d| child_any_case(&system, d)).find(|d| d.is_dir()).unwrap_or(system);
    let mut files = Vec::new();
    let mut add = |category, list: Vec<PathBuf>| files.extend(list.into_iter().map(|path| Entry { category, path }));
    for dir in ["StaticMeshes", "StaticMeshesPSX2"] {
        add("Objects", packages(&child_any_case(game, dir), "usx", &[]));
    }
    add("Characters and weapons", packages(&platform, "u", &["SkeletalMesh", "StaticMesh"]));
    for dir in ["Maps", "MapsPSX2"] {
        add("Maps", packages(&child_any_case(game, dir), "unr", &["StaticMesh", "SkeletalMesh"]));
    }
    files
}

fn json(s: &str) -> String {
    gltf::json_string(s)
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16) {
                    out.push(v);
                    i += 2;
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn query<'a>(q: &'a [(String, String)], key: &str) -> &'a str {
    q.iter().find(|(k, _)| k == key).map_or("", |(_, v)| v.as_str())
}

fn respond(stream: &mut TcpStream, status: &str, kind: &str, body: &[u8]) {
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len());
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
}

fn model_list(state: &mut State, index: usize) -> Result<String, String> {
    let entry = state.files.get(index).ok_or("no such file")?;
    let data = std::fs::read(&entry.path).map_err(|e| e.to_string())?;
    let p = Package::parse(&data).map_err(|e| e.to_string())?;
    let items: Vec<String> = (0..p.exports.len())
        .filter_map(|i| {
            is_model(&p, i).map(|class| format!("{{\"export\":{i},\"name\":{},\"class\":\"{class}\"}}", json(&p.object_path(ObjectRef::Export(i)))))
        })
        .collect();
    Ok(format!("[{}]", items.join(",")))
}

fn model_glb(state: &mut State, index: usize, export: usize) -> Result<Vec<u8>, String> {
    let entry = state.files.get(index).ok_or("no such file")?;
    let data = std::fs::read(&entry.path).map_err(|e| e.to_string())?;
    let p = Package::parse(&data).map_err(|e| e.to_string())?;
    let stem = entry.path.file_stem().and_then(|s| s.to_str()).unwrap_or("package").to_string();
    state.library.insert(&stem, entry.path.clone(), data.clone(), p.clone());
    let mut materials = Materials::default();
    let model = model_of(&mut state.library, &mut materials, &stem, &p, &data, export, &Options::default()).ok_or("not a model")??;
    gltf::glb(&model, &materials.list).map_err(|e| e.to_string())
}

/// The package of a listed file, loaded in the library: (stem, package, data).
fn load(state: &mut State, index: usize) -> Result<(String, Package, Vec<u8>), String> {
    let entry = state.files.get(index).ok_or("no such file")?;
    let data = std::fs::read(&entry.path).map_err(|e| e.to_string())?;
    let p = Package::parse(&data).map_err(|e| e.to_string())?;
    let stem = entry.path.file_stem().and_then(|s| s.to_str()).unwrap_or("package").to_string();
    state.library.insert(&stem, entry.path.clone(), data.clone(), p.clone());
    Ok((stem, p, data))
}

fn animation_list(state: &mut State, index: usize, export: usize) -> Result<String, String> {
    let (stem, p, data) = load(state, index)?;
    if is_model(&p, export) != Some("SkeletalMesh") {
        return Ok("[]".into());
    }
    let list = anim::sequence_names(&mut state.library, &stem, &p, &data, export)?;
    let items: Vec<String> = list.iter().map(|(n, frames, rate)| format!("{{\"name\":{},\"frames\":{frames},\"rate\":{rate}}}", json(n))).collect();
    Ok(format!("[{}]", items.join(",")))
}

fn animation_frames(state: &mut State, index: usize, export: usize, sequence: &str) -> Result<Vec<u8>, String> {
    let (stem, p, data) = load(state, index)?;
    let (points, _, _) = anim::baked_frames(&mut state.library, &stem, &p, &data, export, sequence)?;
    Ok(points.iter().flat_map(|v| v.to_le_bytes()).collect())
}

fn export(state: &mut State, q: &[(String, String)]) -> Result<String, String> {
    let index: usize = query(q, "file").parse().map_err(|_| "no file")?;
    let entry = state.files.get(index).ok_or("no such file")?;
    let mut options = Options::default();
    options.mode = if query(q, "mode") == "separate" { Mode::Separate } else { Mode::Textured };
    options.model = match query(q, "format") {
        "glb" => ModelFormat::Glb,
        "gltf" => ModelFormat::Gltf,
        "fbx" => ModelFormat::Fbx,
        "bvh" => ModelFormat::Bvh,
        "psk" => ModelFormat::Psk,
        "ase" => ModelFormat::Ase,
        _ => ModelFormat::Obj,
    };
    options.units = if query(q, "units") == "unreal" { Units::Unreal } else { Units::Metres };
    options.content = match query(q, "content") {
        "mesh" => Content::MeshOnly,
        "skeleton" => Content::SkeletonOnly,
        _ => Content::Full,
    };
    if q.iter().any(|(k, _)| k == "anims") {
        options.animations = Some(query(q, "anims").split(',').filter(|s| !s.is_empty()).map(str::to_string).collect());
    }
    options.image = match query(q, "images") {
        "tga" => ImageFormat::Tga,
        "dds" => ImageFormat::Dds,
        _ => ImageFormat::Png,
    };
    if let Ok(e) = query(q, "export").parse::<usize>() {
        options.exports = Some(vec![e]);
        // One model: its ticked animations may come from every set that fits it.
        options.all_animation_sets = true;
    }
    let report = run(&state.game, &entry.path, &state.out, &options)?;
    #[cfg(windows)]
    if let Some(first) = report.written.first().filter(|f| state.open && f.exists()) {
        let _ = std::process::Command::new("explorer").arg(format!("/select,{}", first.display())).spawn();
    }
    Ok(format!(
        "{{\"models\":{},\"animations\":{},\"textures\":{},\"folder\":{},\"failed\":{}}}",
        report.models,
        report.animations,
        report.textures,
        json(&state.out.join(super::file_name(entry.path.file_stem().and_then(|s| s.to_str()).unwrap_or(""))).display().to_string()),
        report.failed.len()
    ))
}

fn handle(state: &mut State, stream: &mut TcpStream, key: &str, host: &str) -> bool {
    let mut reader = BufReader::new(stream.try_clone().expect("socket"));
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return true;
    }
    let mut host_ok = false;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
            break;
        }
        if let Some(v) = h.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case("host")).map(|(_, v)| v.trim().to_string()) {
            host_ok = v == host;
        }
    }
    let target = line.split_whitespace().nth(1).unwrap_or("/");
    let (path, q) = target.split_once('?').unwrap_or((target, ""));
    let q: Vec<(String, String)> = q.split('&').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (decode(k), decode(v))).collect();
    // Only pages of this server, at its own address, with its key.
    if !host_ok || path.strip_prefix('/').and_then(|p| p.split('/').next()) != Some(key) {
        respond(stream, "403 Forbidden", "text/plain", b"forbidden");
        return true;
    }
    let api = &path[key.len() + 1..];
    let number = |k: &str| query(&q, k).parse::<usize>().ok();
    match api {
        "" | "/" => respond(stream, "200 OK", "text/html; charset=utf-8", PAGE.as_bytes()),
        "/open" => {
            // A package or a folder of packages anywhere on this computer (a modded map, another
            // copy of the game), listed under "Opened files".
            let mut path = PathBuf::from(query(&q, "path").trim().trim_matches('"'));
            // A console build's archive or disc image: unpacked next to the exports first.
            if super::unpack::is_unpackable(&path) {
                let folder = state.out.join("Unpacked").join(path.file_stem().unwrap_or_default());
                if let Err(e) = super::unpack::unpack(&path, &folder) {
                    respond(stream, "400 Bad Request", "text/plain", e.as_bytes());
                    return true;
                }
                path = folder;
            }
            match super::packages_of(&path) {
                Ok(list) if !list.is_empty() => {
                    super::register_neighbours(&mut state.library, &path);
                    let first = state.files.len();
                    state.files.extend(list.into_iter().map(|path| Entry { category: "Opened files", path }));
                    respond(stream, "200 OK", "application/json", format!("{{\"first\":{first}}}").as_bytes());
                }
                Ok(_) => respond(stream, "400 Bad Request", "text/plain", b"no package (.usx, .unr, .u, .utx, .ukx) there"),
                Err(e) => respond(stream, "400 Bad Request", "text/plain", e.as_bytes()),
            }
        }
        "/files" => {
            let items: Vec<String> = state
                .files
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    format!("{{\"file\":{i},\"category\":{},\"name\":{}}}", json(e.category), json(&e.path.file_stem().unwrap_or_default().to_string_lossy()))
                })
                .collect();
            let body = format!("{{\"files\":[{}],\"out\":{}}}", items.join(","), json(&state.out.display().to_string()));
            respond(stream, "200 OK", "application/json", body.as_bytes());
        }
        "/models" => match number("file").ok_or_else(|| "no file".to_string()).and_then(|f| model_list(state, f)) {
            Ok(b) => respond(stream, "200 OK", "application/json", b.as_bytes()),
            Err(e) => respond(stream, "400 Bad Request", "text/plain", e.as_bytes()),
        },
        "/model.glb" => match (number("file"), number("export")) {
            (Some(f), Some(e)) => match model_glb(state, f, e) {
                Ok(b) => respond(stream, "200 OK", "model/gltf-binary", &b),
                Err(e) => respond(stream, "400 Bad Request", "text/plain", e.as_bytes()),
            },
            _ => respond(stream, "400 Bad Request", "text/plain", b"missing file or export"),
        },
        "/animations" => match (number("file"), number("export")) {
            (Some(f), Some(e)) => match animation_list(state, f, e) {
                Ok(b) => respond(stream, "200 OK", "application/json", b.as_bytes()),
                Err(e) => respond(stream, "400 Bad Request", "text/plain", e.as_bytes()),
            },
            _ => respond(stream, "400 Bad Request", "text/plain", b"missing file or export"),
        },
        "/frames.bin" => match (number("file"), number("export")) {
            (Some(f), Some(e)) => match animation_frames(state, f, e, query(&q, "name")) {
                Ok(b) => respond(stream, "200 OK", "application/octet-stream", &b),
                Err(e) => respond(stream, "400 Bad Request", "text/plain", e.as_bytes()),
            },
            _ => respond(stream, "400 Bad Request", "text/plain", b"missing file or export"),
        },
        "/export" => match export(state, &q) {
            Ok(b) => respond(stream, "200 OK", "application/json", b.as_bytes()),
            Err(e) => respond(stream, "400 Bad Request", "text/plain", e.as_bytes()),
        },
        "/quit" => {
            respond(stream, "200 OK", "text/plain", b"bye");
            return false;
        }
        _ => respond(stream, "404 Not Found", "text/plain", b"not found"),
    }
    true
}

/// A key nobody else can guess (time and process id through the standard hasher).
fn random_key() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    h.write_u32(std::process::id());
    let a = h.finish();
    let mut h2 = std::collections::hash_map::RandomState::new().build_hasher();
    h2.write_u64(a);
    format!("{a:016x}{:016x}", h2.finish())
}

pub fn browse(game: &Path, out: &Path, open: bool) -> Result<(), String> {
    let library = Library::new(game).map_err(|e| format!("{}: {e}", game.display()))?;
    println!("Looking for the game's models...");
    let mut state = State { game: game.to_path_buf(), library, files: files_of(game), out: out.to_path_buf(), open };
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let host = format!("127.0.0.1:{port}");
    let key = random_key();
    let url = format!("http://{host}/{key}/");
    println!("Model browser: {url}");
    println!("Exports go to {}", out.display());
    println!("Close this window to stop the browser.");
    if open {
        #[cfg(windows)]
        let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", &url]).spawn();
        #[cfg(target_os = "linux")]
        let _ = std::process::Command::new("xdg-open").arg(&url).spawn();
        #[cfg(target_os = "macos")]
        let _ = std::process::Command::new("open").arg(&url).spawn();
    }
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        if !handle(&mut state, &mut stream, &key, &host) {
            break;
        }
    }
    Ok(())
}

/// `oxiii browse [game] [--out <folder>] [--no-open]`.
pub fn command(args: &[String]) -> Result<(), String> {
    let mut game = None;
    let mut out = None;
    let mut open = true;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                out = args.get(i + 1).map(PathBuf::from);
                i += 1;
            }
            "--no-open" => open = false,
            a => game = Some(PathBuf::from(a)),
        }
        i += 1;
    }
    let game = match game {
        Some(g) => g,
        None => super::wizard::game_folder(),
    };
    let out =
        out.unwrap_or_else(|| std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("Exports"))).unwrap_or_else(|| PathBuf::from("Exports")));
    // A console archive or disc image (dropped on the tool): its packages are browsed unpacked.
    let game = if super::unpack::is_unpackable(&game) {
        let folder = out.join("Unpacked").join(game.file_stem().unwrap_or_default());
        super::unpack::unpack(&game, &folder)?;
        folder
    } else {
        game
    };
    browse(&game, &out, open)
}

#[cfg(test)]
mod tests {
    #[test]
    fn decodes_queries() {
        assert_eq!(super::decode("a%20b+c%2Fd"), "a b c/d");
        assert_eq!(super::random_key().len(), 32);
    }
}
