//! Improved build: the install of a Cut content item (Extras page), on a thread of its own.
//!
//! The disc's files are read and checked by `openxiii_mods::cut_content`; the meshes the PC game
//! lacks are decoded here from the disc's packages (read in memory, never written as such) and
//! written as glTF models; then the mod is written into the Mods folder with its list of files.

use openxiii_assets::static_mesh::StaticMesh;
use openxiii_assets::world::{material_image, Image};
use openxiii_mods::cut_content::{self, DiscMesh, InstallError, Item, ReadFile};
use openxiii_package::library::Library;
use openxiii_package::{ObjectRef, Package};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

/// Share of the progress bar taken by the reading of the disc (the rest: models and writing).
const READ_SHARE: f32 = 0.9;

/// News of a running install.
pub enum Event {
    /// Share done, 0 to 1 (0: the disc chosen, its reading starts).
    Progress(f32),
    /// No disc chosen (the folder picker closed): nothing done.
    Cancelled,
    /// The end: the mod's folder, or why nothing was written.
    Done(Result<PathBuf, InstallError>),
}

/// The game folder: it lends the packages a mesh's materials may also use.
fn game_folder() -> Option<PathBuf> {
    openxiii_mods::installed::at_start().map(|s| s.game.clone())
}

/// Asks for the build of `item` with the system's folder picker (the build's folder, the folder
/// above it, or a folder holding its disc image), then installs it into the Mods folder `mods`,
/// all on another thread (`title`: the picker's title, where the system shows one). None when
/// the picker cannot be asked for.
pub fn start_with_picker(item: &'static Item, mods: PathBuf, title: &str) -> Option<Receiver<Event>> {
    #[cfg(not(target_os = "android"))]
    {
        let (tx, rx) = channel();
        let title = title.to_string();
        std::thread::Builder::new()
            .name("cut-content-disc".into())
            .spawn(move || {
                // The build's folder (Windows: IFileOpenDialog with FOS_PICKFOLDERS); the folder
                // above it, or one holding its disc image, is taken too (cut_content.rs).
                let disc = rfd::FileDialog::new().set_title(title).pick_folder();
                match disc {
                    None => {
                        let _ = tx.send(Event::Cancelled);
                    }
                    Some(disc) => run(item, &disc, &mods, game_folder().as_deref(), &tx),
                }
            })
            .ok()?;
        Some(rx)
    }
    #[cfg(target_os = "android")]
    {
        // Android's folder picker shows no title of the app's.
        let _ = title;
        let wanted = cut_content::wanted_paths(item);
        let picked = android_picker::ask(wanted.join("
"))?;
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name("cut-content-disc".into())
            .spawn(move || {
                use std::os::fd::FromRawFd;
                // The descriptors of the chosen folder's files (GameActivityXiii.java), owned from
                // here. They are read as they are: Android's storage gives a picked folder's files
                // through its own provider, with no path the game may open.
                let owned = |fd: i32| (fd >= 0).then(|| unsafe { std::fs::File::from_raw_fd(fd) });
                let Ok(answer) = picked.recv() else {
                    let _ = tx.send(Event::Cancelled);
                    return;
                };
                let Some((fds, image)) = answer else {
                    let _ = tx.send(Event::Cancelled);
                    return;
                };
                let files: Vec<(String, std::fs::File)> = wanted.iter().zip(fds).filter_map(|(w, fd)| owned(fd).map(|f| (w.to_string(), f))).collect();
                let image = owned(image);
                let _ = tx.send(Event::Progress(0.0));
                let mut progress = |p| {
                    let _ = tx.send(Event::Progress(p));
                };
                // The build's own files when its first one (the archive) is there, else the one
                // disc image the folder holds.
                let read = |progress: &mut dyn FnMut(f32)| match image {
                    _ if files.first().is_some_and(|(w, _)| w == wanted[0]) => cut_content::read_disc_files(item, files, progress),
                    Some(file) => cut_content::read_disc_file(item, file, progress),
                    None => Err(cut_content::InstallError::NotADisc),
                };
                let result = free(item, &mods)
                    .and_then(|()| read(&mut |p| progress(p * READ_SHARE)))
                    .and_then(|read| install_read(item, read, &mods, game_folder().as_deref(), &mut progress));
                let _ = tx.send(Event::Done(result));
            })
            .ok()?;
        Some(rx)
    }
}

/// Android: the system's folder picker, opened by the Java activity (GameActivityXiii.java polls
/// `wantedFolderPicker`, reads `folderFiles`) and answered through `pickedFolderFile` (one
/// descriptor per wanted file, in order, -1 for one not found) then `pickedFolderEnd`.
#[cfg(target_os = "android")]
mod android_picker {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::sync::Mutex;

    /// The descriptors of the wanted files (-1: not found) and of the folder's one disc image
    /// (-1: none); None: no folder chosen.
    pub type Answer = Option<(Vec<i32>, i32)>;

    struct Waiting {
        wanted: String,
        fds: Vec<i32>,
        tx: Sender<Answer>,
    }

    static WANTED: AtomicBool = AtomicBool::new(false);
    static WAITING: Mutex<Option<Waiting>> = Mutex::new(None);

    /// Asks the activity for a folder and, in it, the build's files `wanted` (one path per line,
    /// the build's folder found as cut_content.rs does: the folder chosen or the one folder in it
    /// holding the first file).
    pub fn ask(wanted: String) -> Option<Receiver<Answer>> {
        let (tx, rx) = channel();
        // A picker still waiting is given up: its thread gets no answer and ends as cancelled.
        let given_up = WAITING.lock().ok()?.replace(Waiting { wanted, fds: Vec::new(), tx });
        if let Some(w) = given_up {
            w.fds.into_iter().for_each(close);
        }
        WANTED.store(true, Ordering::Release);
        Some(rx)
    }

    #[no_mangle]
    pub extern "system" fn Java_org_openxiii_NativeInput_wantedFolderPicker(_env: *mut c_void, _cls: *mut c_void) -> u8 {
        u8::from(WANTED.swap(false, Ordering::AcqRel))
    }

    /// The build's files to find in the chosen folder, one path per line ("SOUNDS/PS2/FIX.HX2").
    #[no_mangle]
    pub extern "system" fn Java_org_openxiii_NativeInput_folderFiles(env: *mut c_void, _cls: *mut c_void) -> *mut c_void {
        let wanted = WAITING.lock().ok().and_then(|w| w.as_ref().map(|w| w.wanted.clone())).unwrap_or_default();
        crate::touch_controls::java_string(env, &wanted)
    }

    #[no_mangle]
    pub extern "system" fn Java_org_openxiii_NativeInput_pickedFolderFile(_env: *mut c_void, _cls: *mut c_void, fd: i32) {
        match WAITING.lock().ok().as_mut().and_then(|w| w.as_mut()) {
            Some(w) => w.fds.push(fd),
            None => close(fd),
        }
    }

    /// The end of the answer: `chosen` false when no folder was chosen; `image` the descriptor of
    /// the folder's one disc image, or -1.
    #[no_mangle]
    pub extern "system" fn Java_org_openxiii_NativeInput_pickedFolderEnd(_env: *mut c_void, _cls: *mut c_void, chosen: u8, image: i32) {
        let waiting = WAITING.lock().ok().and_then(|mut w| w.take());
        let Some(Waiting { fds, tx, .. }) = waiting else {
            close(image);
            return;
        };
        let answer = (chosen != 0).then_some((fds, image));
        if let Err(e) = tx.send(answer) {
            if let Some((fds, image)) = e.0 {
                fds.into_iter().chain([image]).for_each(close);
            }
        }
    }

    /// A descriptor nobody waits for any more.
    fn close(fd: i32) {
        if fd >= 0 {
            use std::os::fd::FromRawFd;
            drop(unsafe { std::fs::File::from_raw_fd(fd) });
        }
    }
}

/// Starts the install of `item` from the disc at `disc` into the Mods folder `mods` on another
/// thread; `game` (the game folder) lends the packages a mesh's materials may also use.
pub fn start(item: &'static Item, disc: Option<PathBuf>, mods: PathBuf, game: Option<PathBuf>) -> Receiver<Event> {
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("cut-content-install".into())
        .spawn(move || match disc {
            Some(disc) => run(item, &disc, &mods, game.as_deref(), &tx),
            None => {
                let _ = tx.send(Event::Cancelled);
            }
        })
        .expect("cut content install thread");
    rx
}

/// The install, its news sent on `tx`.
fn run(item: &'static Item, disc: &Path, mods: &Path, game: Option<&Path>, tx: &std::sync::mpsc::Sender<Event>) {
    let _ = tx.send(Event::Progress(0.0));
    let result = install(item, disc, mods, game, &mut |p| {
        let _ = tx.send(Event::Progress(p));
    });
    let _ = tx.send(Event::Done(result));
}

/// The whole install, on the calling thread.
pub fn install(item: &'static Item, disc: &Path, mods: &Path, game: Option<&Path>, progress: &mut dyn FnMut(f32)) -> Result<PathBuf, InstallError> {
    free(item, mods)?;
    let read = cut_content::read_disc(item, disc, &mut |p| progress(p * READ_SHARE))?;
    install_read(item, read, mods, game, progress)
}

/// The item's folder is free in `mods` (checked before the disc is read).
fn free(item: &Item, mods: &Path) -> Result<(), InstallError> {
    if cut_content::installed(item, mods) != cut_content::Installed::No {
        return Err(InstallError::FolderTaken(cut_content::folder_of(item, mods)));
    }
    Ok(())
}

/// The rest of the install, from the disc's files read: the models, then the mod written.
fn install_read(item: &'static Item, read: Vec<ReadFile>, mods: &Path, game: Option<&Path>, progress: &mut dyn FnMut(f32)) -> Result<PathBuf, InstallError> {
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for mesh in item.meshes {
        files.extend(model_files(mesh, &read, game)?);
    }
    progress(0.95);
    files.extend(read.into_iter().filter_map(|f| f.file.out.map(|out| (out.to_string(), f.bytes))));
    let dir = cut_content::write_install(item, mods, &files)?;
    progress(1.0);
    Ok(dir)
}

fn bytes_of<'a>(read: &'a [ReadFile], path: &str) -> Result<&'a [u8], InstallError> {
    read.iter().find(|f| f.file.path == path).map(|f| f.bytes.as_slice()).ok_or_else(|| InstallError::Io(format!("{path} was not read")))
}

/// The glTF model of `mesh` (its .gltf, .bin and textures' PNG files), from the disc's packages.
fn model_files(mesh: &DiscMesh, read: &[ReadFile], game: Option<&Path>) -> Result<Vec<(String, Vec<u8>)>, InstallError> {
    let bad = |e: String| InstallError::Io(format!("{}: {e}", mesh.mesh));
    let data = bytes_of(read, mesh.package.0)?;
    let package = Package::parse(data).map_err(|e| bad(e.to_string()))?;
    let index = (0..package.exports.len())
        .find(|&i| package.export_class(i) == "StaticMesh" && package.object_name(ObjectRef::Export(i)).eq_ignore_ascii_case(mesh.mesh))
        .ok_or_else(|| bad("mesh not found".into()))?;
    let decoded = StaticMesh::read(&package, data, index).map_err(|e| bad(e.to_string()))?;
    // The materials: from the disc's own texture packages first, then the game's.
    // Without the game folder, an empty folder: the disc's packages only.
    let empty = std::env::temp_dir().join("oxiii-cut-content-empty");
    let root = match game {
        Some(g) => g.to_path_buf(),
        None => {
            std::fs::create_dir_all(&empty).map_err(|e| bad(e.to_string()))?;
            empty
        }
    };
    let mut library = Library::new(&root).map_err(|e| bad(e.to_string()))?;
    for (path, name) in mesh.textures.iter().chain(std::iter::once(&mesh.package)) {
        let bytes = bytes_of(read, path)?.to_vec();
        let p = Package::parse(&bytes).map_err(|e| bad(e.to_string()))?;
        library.insert(name, PathBuf::from(path), bytes, p);
    }
    let mut materials = Vec::new();
    for (i, _) in decoded.sections.iter().enumerate() {
        let r = decoded.materials.get(i).copied().unwrap_or(0);
        let name = match ObjectRef::from(r) {
            ObjectRef::None => None,
            ObjectRef::Export(_) => Some(format!("{}.{}", mesh.package.1, package.object_path(r.into()))),
            ObjectRef::Import(_) => Some(package.object_path(r.into())),
        };
        let image = name.as_deref().and_then(|n| material_image(&mut library, n)).and_then(|mut v| (!v.is_empty()).then(|| v.swap_remove(0)));
        materials.push((name, image));
    }
    Ok(gltf_files(mesh, &decoded, &materials))
}

/// Writes the model as glTF 2.0, one primitive per section, its textures as PNG files beside it.
/// A game point (X, Y, Z) becomes the glTF point (Y, Z, -X): the inverse of what the mods'
/// models loader does (own_models.rs), so the model comes back to the game unchanged.
fn gltf_files(mesh: &DiscMesh, m: &StaticMesh, materials: &[(Option<String>, Option<Image>)]) -> Vec<(String, Vec<u8>)> {
    let stem = mesh.out.rsplit('/').next().unwrap_or(mesh.out);
    let dir = mesh.out.strip_suffix(stem).unwrap_or("");
    let to_gltf = |v: &[f32; 3]| [v[1], v[2], -v[0]];
    let positions: Vec<[f32; 3]> = m.positions.iter().map(to_gltf).collect();
    let n = positions.len();
    let normals: Vec<[f32; 3]> = if m.normals.len() == n { m.normals.iter().map(to_gltf).collect() } else { vec![[0.0, 1.0, 0.0]; n] };
    let uvs: Vec<[f32; 2]> = match m.uvs.first() {
        Some(uv) if uv.len() == n => uv.clone(),
        _ => vec![[0.0; 2]; n],
    };
    let mut bin: Vec<u8> = Vec::new();
    let mut views = Vec::new();
    let mut view = |bin: &mut Vec<u8>, bytes: Vec<u8>, target: u32| {
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        views.push(format!(r#"{{"buffer":0,"byteOffset":{},"byteLength":{},"target":{target}}}"#, bin.len(), bytes.len()));
        bin.extend(bytes);
        views.len() - 1
    };
    let floats = |v: &[f32]| v.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>();
    let pv = view(&mut bin, floats(&positions.concat()), 34962);
    let nv = view(&mut bin, floats(&normals.concat()), 34962);
    let uv = view(&mut bin, floats(&uvs.concat()), 34962);
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in &positions {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let list = |v: [f32; 3]| format!("[{},{},{}]", v[0], v[1], v[2]);
    let mut accessors = vec![
        format!(r#"{{"bufferView":{pv},"componentType":5126,"count":{n},"type":"VEC3","min":{},"max":{}}}"#, list(lo), list(hi)),
        format!(r#"{{"bufferView":{nv},"componentType":5126,"count":{n},"type":"VEC3"}}"#),
        format!(r#"{{"bufferView":{uv},"componentType":5126,"count":{n},"type":"VEC2"}}"#),
    ];
    let mut primitives = Vec::new();
    for (i, section) in m.sections.iter().enumerate() {
        let triangles: Vec<u16> = m.section_triangles(section).into_iter().filter(|t| t.iter().all(|&v| (v as usize) < n)).flat_map(|t| [t[0], t[2], t[1]]).collect();
        if triangles.is_empty() {
            continue;
        }
        let iv = view(&mut bin, triangles.iter().flat_map(|v| v.to_le_bytes()).collect(), 34963);
        accessors.push(format!(r#"{{"bufferView":{iv},"componentType":5123,"count":{},"type":"SCALAR"}}"#, triangles.len()));
        let material = if i < materials.len() { format!(r#","material":{i}"#) } else { String::new() };
        primitives.push(format!(r#"{{"attributes":{{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2}},"indices":{}{material}}}"#, accessors.len() - 1));
    }
    let mut out = Vec::new();
    let (mut images, mut gl_materials) = (Vec::new(), Vec::new());
    for (name, image) in materials {
        let label = name.clone().unwrap_or_default();
        let texture = image.as_ref().and_then(|img| {
            let file = format!("{}.png", label.rsplit('.').next().filter(|s| !s.is_empty()).unwrap_or(stem));
            let png = encode_png(img)?;
            out.push((format!("{dir}{file}"), png));
            images.push(format!(r#"{{"uri":"{file}"}}"#));
            Some(images.len() - 1)
        });
        // Cut-out textures (an alpha channel) are drawn as masks, both faces, as the game does.
        let masked = image.as_ref().is_some_and(|i| i.rgba.chunks_exact(4).any(|p| p[3] < 255));
        let base = texture.map_or(String::new(), |t| format!(r#""baseColorTexture":{{"index":{t}}},"#));
        let alpha = if masked { r#","alphaMode":"MASK""# } else { "" };
        gl_materials.push(format!(r#"{{"name":"{}","pbrMetallicRoughness":{{{base}"metallicFactor":0.0}}{alpha},"doubleSided":true}}"#, label.replace('"', "")));
    }
    let textures: Vec<String> = (0..images.len()).map(|i| format!(r#"{{"source":{i},"sampler":0}}"#)).collect();
    let json = format!(
        r#"{{"asset":{{"version":"2.0","generator":"OpenXIII Cut content"}},"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"mesh":0,"name":"{name}"}}],"meshes":[{{"name":"{name}","primitives":[{}]}}],"buffers":[{{"uri":"{stem}.bin","byteLength":{}}}],"bufferViews":[{}],"accessors":[{}],"images":[{}],"textures":[{}],"materials":[{}],"samplers":[{{}}]}}"#,
        primitives.join(","),
        bin.len(),
        views.join(","),
        accessors.join(","),
        images.join(","),
        textures.join(","),
        gl_materials.join(","),
        name = mesh.mesh,
    );
    out.push((format!("{}.gltf", mesh.out), json.into_bytes()));
    out.push((format!("{}.bin", mesh.out), bin));
    out
}

fn encode_png(img: &Image) -> Option<Vec<u8>> {
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, img.width, img.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().ok()?.write_image_data(&img.rgba).ok()?;
    Some(png)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Skipped without the disc.
    #[test]
    fn real_ps2_beta_install() {
        let Some(disc) = None::<std::ffi::OsString>.map(PathBuf::from) else { return };
        let mods = std::env::temp_dir().join(format!("oxiii-cut-viewer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&mods);
        std::fs::create_dir_all(&mods).unwrap();
        let game = std::env::var_os("OXIII_GAME").map(PathBuf::from);
        let mut last = 0.0;
        let dir = install(&cut_content::BAR01, &disc, &mods, game.as_deref(), &mut |p| {
            assert!(p >= last, "progress only goes up");
            last = p;
        })
        .unwrap();
        assert_eq!(last, 1.0);
        let list = std::fs::read_to_string(dir.join(cut_content::MANIFEST)).unwrap();
        for f in ["maps/Bar01.unr", "maps/StatiBarFight.usx", "models/megots.gltf", "models/megots.bin", "models/barmegotsM.png", "mod.toml"] {
            assert!(list.lines().any(|l| l == f), "{f} listed");
            assert!(dir.join(f).is_file(), "{f} written");
        }
        let parts = openxiii_mods::own_models::load_gltf(&dir.join("models/megots.gltf"), 1.0).unwrap();
        assert_eq!(parts.len(), 1);
        // The quad back in game coordinates is the PS2 mesh's own (StaticMesh::read).
        let data = std::fs::read(dir.join("maps/StatiBarFight.usx")).unwrap();
        let package = Package::parse(&data).unwrap();
        let index = (0..package.exports.len()).find(|&i| package.export_class(i) == "StaticMesh" && package.object_name(ObjectRef::Export(i)) == "megots").unwrap();
        let mesh = StaticMesh::read(&package, &data, index).unwrap();
        let bin = std::fs::read(dir.join("models/megots.bin")).unwrap();
        let f = |i: usize| f32::from_le_bytes(bin[i * 4..i * 4 + 4].try_into().unwrap());
        for (k, p) in mesh.positions.iter().enumerate() {
            let back = [-f(k * 3 + 2), f(k * 3), f(k * 3 + 1)];
            assert!((0..3).all(|c| (back[c] - p[c]).abs() < 1e-5), "vertex {k}: {back:?} against {p:?}");
        }
        assert_eq!(cut_content::uninstall(&cut_content::BAR01, &mods).unwrap(), list.lines().count());
        assert!(!dir.exists());
        let _ = std::fs::remove_dir_all(&mods);
    }
}
