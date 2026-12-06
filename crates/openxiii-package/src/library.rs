//! Set of packages loaded on demand from the game folders, with resolution of
//! "Package.Group.Object" object paths to an export.

use crate::{ObjectRef, Package};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

fn next_revision() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

const EXTENSIONS: &[&str] = &["u", "usx", "utx", "uax", "ukx", "unr"];

/// Package files from outside the game's folders (the mods' maps and their packages, and the
/// MapsUser folder, registered by the mods build at startup): name -> file. Empty otherwise,
/// so that the game's own files are the only ones found.
static EXTRA: std::sync::OnceLock<Vec<(String, PathBuf)>> = std::sync::OnceLock::new();

/// Registers package files found outside the game's folders (once, at startup). A name the
/// game already has is not taken (the caller warns).
pub fn set_extra_files(files: Vec<(String, PathBuf)>) {
    let _ = EXTRA.set(files);
}

/// Whether a package file is from the PlayStation 2 version (version 100, licensee 52).
fn ps2_package(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 8];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && head[..4] == [0xC1, 0x83, 0x2A, 0x9E] && u16::from_le_bytes([head[6], head[7]]) == 52
}

/// The script packages (`.u`) among the registered files: a mod's own classes.
pub fn extra_script_packages() -> Vec<PathBuf> {
    EXTRA.get().into_iter().flatten().map(|(_, p)| p).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("u"))).cloned().collect()
}

fn extra_file(name: &str) -> Option<&'static PathBuf> {
    EXTRA.get()?.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, p)| p)
}

/// THE file of map `file` ("Plage01.unr", or "Plage01"): the game's Maps folder; when files
/// were registered with `set_extra_files` (the mods build), then the MapsUser folder (as the
/// game's Paths list it) and the registered files (the mods' maps); else the Maps folder's
/// path (which the caller then reports as missing).
pub fn map_path(game: &Path, file: &str) -> PathBuf {
    map_path_in(game, file, crate::overlay::get())
}

/// [`map_path`] with the classic mods' maps of `overlay` first (in Maps, then MapsUser), and
/// without the game's maps it hides.
fn map_path_in(game: &Path, file: &str, overlay: Option<&crate::overlay::Overlay>) -> PathBuf {
    let file = if file.contains('.') { file.to_string() } else { format!("{file}.unr") };
    let own = game.join("Maps").join(&file);
    let usable = |p: &Path| p.is_file() && !overlay.is_some_and(|o| o.is_hidden(p));
    // A map turned off on the Mods page is not found (the caller reports it missing).
    let own = if overlay.is_some_and(|o| o.is_hidden(&own)) { game.join("Maps").join(format!("{file} (turned off on the Mods page)")) } else { own };
    if let Some(o) = overlay {
        if let Some(p) = ["Maps", "MapsUser"].iter().find_map(|d| o.replacement(&game.join(d).join(&file))) {
            return p.clone();
        }
    }
    if usable(&own) {
        return own;
    }
    // A layout that moves the maps (XIII+ puts them in Maps\BaseSP and Maps\BaseMP): the folders
    // the original searches for maps, in its order.
    let ext = file.rsplit_once('.').map_or("unr", |(_, e)| e).to_ascii_lowercase();
    if let Some(found) = search_paths(game).into_iter().filter(|(_, e)| *e == ext).map(|(d, _)| crate::child_any_case(&d, &file)).find(|p| usable(p)) {
        return found;
    }
    if EXTRA.get().is_none() {
        return own;
    }
    let user = game.join("MapsUser").join(&file);
    if usable(&user) {
        return user;
    }
    let stem = file.rsplit_once('.').map_or(file.as_str(), |(s, _)| s);
    extra_file(stem).cloned().unwrap_or(own)
}

/// The `Paths=` entries of the `[Core.System]` section of an ini text, in order (comments and
/// other sections left out).
fn ini_paths(text: &str) -> Vec<String> {
    let mut in_section = false;
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_section = t.eq_ignore_ascii_case("[Core.System]");
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some((key, value)) = t.split_once('=') {
            if key.trim().eq_ignore_ascii_case("Paths") && !value.trim().is_empty() {
                out.push(value.trim().to_string());
            }
        }
    }
    out
}

/// The original's package search list from the `Paths` of its XIII.ini text: XIII.exe's
/// startup (PC platform) inserts "../System/PC/*.u" at
/// index 1, then appends "../TexturesPC/*.utx" and "../staticmeshes/*.usx".
fn original_patterns(ini: &str) -> Vec<String> {
    let mut patterns = ini_paths(ini);
    patterns.insert(patterns.len().min(1), "../System/PC/*.u".to_string());
    patterns.push("../TexturesPC/*.utx".to_string());
    patterns.push("../staticmeshes/*.usx".to_string());
    patterns
}

/// Folder and extension of a search pattern ("..\Maps\*.unr"), relative to the System folder;
/// each folder name in any case. None for a pattern that is not "<folder>/*.<ext>" or whose
/// extension is not a package this library reads.
fn pattern_dir(system: &Path, pattern: &str) -> Option<(PathBuf, String)> {
    let p = pattern.replace('\\', "/");
    let (dir, file) = p.rsplit_once('/').unwrap_or(("", p.as_str()));
    let ext = file.strip_prefix("*.")?.to_ascii_lowercase();
    if !EXTENSIONS.contains(&ext.as_str()) {
        return None;
    }
    let mut d = system.to_path_buf();
    for part in dir.split('/').filter(|s| !s.is_empty() && *s != ".") {
        d = if part == ".." { d.parent()?.to_path_buf() } else { crate::child_any_case(&d, part) };
    }
    Some((d, ext))
}

/// Folders and extensions the original searches for packages, in its order: the `Paths` of
/// the game's System\XIII.ini (the ini XIII.exe reads; Default.ini before the first start) with
/// the folders XIII.exe adds.
pub fn search_paths(game: &Path) -> Vec<(PathBuf, String)> {
    let system = crate::system_dir(game);
    let ini = std::fs::read(crate::system_ini(&system)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    original_patterns(&ini).iter().filter_map(|p| pattern_dir(&system, p)).collect()
}

pub struct LoadedPackage {
    pub name: String,
    pub path: PathBuf,
    pub data: Vec<u8>,
    pub package: Package,
}

struct CachedPackage {
    loaded: LoadedPackage,
    index: OnceLock<ExportIndex>,
}

impl CachedPackage {
    fn new(loaded: LoadedPackage) -> Arc<Self> {
        Arc::new(Self { loaded, index: OnceLock::new() })
    }
}

pub struct Library {
    revision: u64,
    /// Lowercase package name -> file.
    files: HashMap<String, PathBuf>,
    loaded: HashMap<String, Option<Arc<CachedPackage>>>,
    /// Files prepared for this map by the other library. Only a real lookup promotes
    /// one to `loaded`, so a persistent VM can release the rest on travel.
    prepared: HashMap<String, Arc<CachedPackage>>,
    /// `resolve` results already found: lowercase path -> (lowercase package, export). Otherwise the
    /// lookup walks every export and builds its path on each call.
    resolved: HashMap<String, (String, usize)>,
    /// Lowercase package name -> its other files, in search order after the one in `files`:
    /// tried in turn when that file cannot be read or parsed.
    others: HashMap<String, Vec<PathBuf>>,
    /// PlayStation 2 packages a mod brings for its PS2 map, named like one of the game's:
    /// (lowercase name, PS2 file, game file). They stand in for the game's file only while a
    /// PS2 map is loaded (`set_ps2_map`), so the menus and the other maps read the game's own.
    ps2_swaps: Vec<(String, PathBuf, PathBuf)>,
    /// A PS2 map is loaded: `ps2_swaps` are in `files`.
    ps2_on: bool,
}

/// Prints `line` the first time `file` is reported (the libraries of other threads read the same
/// files).
fn warn_once(file: &Path, line: impl FnOnce() -> String) {
    static SEEN: std::sync::Mutex<BTreeSet<PathBuf>> = std::sync::Mutex::new(BTreeSet::new());
    if SEEN.lock().map_or(true, |mut s| s.insert(file.to_path_buf())) {
        eprintln!("{}", line());
    }
}

/// First file found for package `stem` goes to `files`; the later ones (other folders) are kept
/// in `others`, in order.
fn add_file(files: &mut HashMap<String, PathBuf>, others: &mut HashMap<String, Vec<PathBuf>>, stem: &str, path: PathBuf) {
    let key = stem.to_ascii_lowercase();
    match files.get(&key) {
        None => {
            files.insert(key, path);
        }
        Some(first) if *first != path => {
            let list = others.entry(key).or_default();
            if !list.contains(&path) {
                list.push(path);
            }
        }
        Some(_) => {}
    }
}

/// Export index of one package, each list in increasing order.
#[derive(Default)]
struct ExportIndex {
    /// Path inside the package (`object_path`), lowercase -> exports.
    paths: HashMap<String, Vec<usize>>,
    /// Lowercase export name -> exports.
    names: HashMap<String, Vec<usize>>,
}

impl ExportIndex {
    fn build(p: &Package) -> Self {
        let mut index = ExportIndex::default();
        for i in 0..p.exports.len() {
            index.paths.entry(p.object_path(ObjectRef::Export(i)).to_ascii_lowercase()).or_default().push(i);
            index.names.entry(p.name(p.exports[i].object_name).to_ascii_lowercase()).or_default().push(i);
        }
        index
    }

    /// Exports whose path equals `rest` or `path` (case-insensitive), in increasing order.
    fn exact(&self, rest: &str, path: &str) -> Vec<usize> {
        let (a, b) = (rest.to_ascii_lowercase(), path.to_ascii_lowercase());
        let mut v: Vec<usize> = self.paths.get(&a).into_iter().flatten().copied().collect();
        if b != a {
            v.extend(self.paths.get(&b).into_iter().flatten().copied());
            v.sort_unstable();
            v.dedup();
        }
        v
    }

    fn named(&self, name: &str) -> &[usize] {
        self.names.get(&name.to_ascii_lowercase()).map_or(&[], Vec::as_slice)
    }
}

/// Adds the registered files `extra` to `files` after the game's own names, which keep their
/// file. PlayStation 2 packages (`is_ps2`) a mod brings for a PS2 map, named like one of the
/// game's packages, are returned instead: (lowercase name, PS2 file, game file). They replace the
/// game's package only while that map is loaded (`Library::set_ps2_map`: their meshes match the
/// map's PS2 lighting, its sounds its PS2 banks); the menus and the other maps read the game's.
fn add_extra_files(files: &mut HashMap<String, PathBuf>, extra: &[(String, PathBuf)], is_ps2: impl Fn(&Path) -> bool) -> Vec<(String, PathBuf, PathBuf)> {
    let mut swaps = Vec::new();
    for (name, path) in extra {
        let key = name.to_ascii_lowercase();
        match files.get(&key) {
            Some(game_file) if is_ps2(path) => swaps.push((key, path.clone(), game_file.clone())),
            Some(_) => {}
            None => {
                files.insert(key, path.clone());
            }
        }
    }
    swaps
}

impl Library {
    /// The same package files, nothing loaded yet: a library another thread can read on its own.
    pub fn fresh_copy(&self) -> Library {
        Library { revision: 0, files: self.files.clone(), loaded: HashMap::new(), resolved: HashMap::new(), prepared: HashMap::new(), others: self.others.clone(), ps2_swaps: self.ps2_swaps.clone(), ps2_on: self.ps2_on }
    }

    /// Indexes the packages of the game: first the folders the original searches, in its order
    /// (`search_paths`), then, for names found nowhere there, the game's other folders and their
    /// subfolders (System, StaticMeshes, …), as before.
    pub fn new(game: &Path) -> std::io::Result<Self> {
        Self::new_in(game, crate::overlay::get())
    }

    /// [`Library::new`] with the files of `overlay`: a replaced file is read from the mod, a
    /// hidden one is left out, and a file the mod adds is found after the game's own names (as
    /// if it were in its game folder) unless it replaces one of them.
    fn new_in(game: &Path, overlay: Option<&crate::overlay::Overlay>) -> std::io::Result<Self> {
        // The file read for the game's file `path` (None: left out).
        let read = |path: PathBuf| match overlay {
            Some(o) => o.read_path(path),
            None => Some(path),
        };
        let mut files = HashMap::new();
        let mut others = HashMap::new();
        // UObject::FindPackageFile walks GSys->Paths in order and takes the first match: a copy
        // of a package left in another folder (a backup, a texture pack's folder) never hides the
        // file the original reads, and a folder put first by the player's XIII.ini wins.
        for (dir, ext) in search_paths(game) {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            let mut found: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
            found.sort();
            for path in found {
                if path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(&ext)) {
                    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()).map(str::to_string) {
                        if let Some(path) = read(path) {
                            add_file(&mut files, &mut others, &stem, path);
                        }
                    }
                }
            }
        }
        // Game folders and their subfolders (e.g. System/PC, where the PC packages live).
        let mut dirs = Vec::new();
        for dir in std::fs::read_dir(game)? {
            let dir = dir?.path();
            if dir.is_dir() {
                for sub in std::fs::read_dir(&dir)? {
                    let sub = sub?.path();
                    if sub.is_dir() {
                        dirs.push(sub);
                    }
                }
                dirs.insert(0, dir);
            }
        }
        for dir in dirs {
            for entry in std::fs::read_dir(&dir)? {
                let path = entry?.path();
                let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
                if ext.as_deref().is_some_and(|e| EXTENSIONS.contains(&e)) {
                    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()).map(str::to_string) {
                        if let Some(path) = read(path) {
                            add_file(&mut files, &mut others, &stem, path);
                        }
                    }
                }
            }
        }
        // Classic mods: the packages they add (no game file of that path), after the game's
        // own names; a name the game already has keeps the game's file.
        for (game_path, path) in overlay.map(|o| o.files_under(game)).unwrap_or_default() {
            let ext = game_path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
            if ext.as_deref().is_some_and(|e| EXTENSIONS.contains(&e)) && !files.values().any(|p| *p == path) {
                if let Some(stem) = game_path.file_stem().and_then(|s| s.to_str()) {
                    files.entry(stem.to_ascii_lowercase()).or_insert(path);
                }
            }
        }
        // Registered files (mods build): after the game's own, which keep their names.
        let ps2_swaps = add_extra_files(&mut files, EXTRA.get().map(Vec::as_slice).unwrap_or_default(), ps2_package);
        Ok(Library { revision: next_revision(), files, loaded: HashMap::new(), resolved: HashMap::new(), prepared: HashMap::new(), others, ps2_swaps, ps2_on: false })
    }

    /// A PlayStation 2 map is loaded (`on`) or not: the PS2 packages a mod brings under a game
    /// package's name are read instead of the game's only in the first case. The packages
    /// already read under those names are forgotten when this changes.
    pub fn set_ps2_map(&mut self, on: bool) {
        if self.ps2_on == on || self.ps2_swaps.is_empty() {
            self.ps2_on = on;
            return;
        }
        self.ps2_on = on;
        for (key, ps2, game) in self.ps2_swaps.clone() {
            self.set_file(&key, if on { ps2 } else { game });
        }
    }

    /// Identifies the indexed content, even after the whole library has been replaced.
    pub fn revision(&self) -> u64 { self.revision }

    /// Adds a package already in memory (e.g. the map itself, which may contain its own objects).
    pub fn insert(&mut self, name: &str, path: PathBuf, data: Vec<u8>, package: Package) {
        let p = LoadedPackage { name: name.to_string(), path, data, package };
        let key = name.to_ascii_lowercase();
        self.prepared.remove(&key);
        self.loaded.insert(key, Some(CachedPackage::new(p)));
        self.resolved.clear();
        self.revision = next_revision();
    }

    /// The file of package `name` becomes `path` (package received into the cache, Cache\GUID.uxx); the package
    /// already read under that name is forgotten.
    pub fn set_file(&mut self, name: &str, path: PathBuf) {
        let key = name.to_ascii_lowercase();
        self.files.insert(key.clone(), path);
        self.loaded.remove(&key);
        self.prepared.remove(&key);
        self.resolved.clear();
        self.revision = next_revision();
    }

    /// Forgets package `name` (tests: package missing on the client).
    pub fn forget(&mut self, name: &str) {
        let key = name.to_ascii_lowercase();
        self.files.remove(&key);
        self.loaded.remove(&key);
        self.prepared.remove(&key);
        self.resolved.clear();
        self.revision = next_revision();
    }

    /// Why object `path` ("Package.Group.Object") cannot be read, for the log: the package's
    /// file is missing, cannot be read or parsed, or has no such object. Reads the file again:
    /// meant for the failure path only.
    pub fn explain_missing(&mut self, path: &str) -> String {
        let Some((package_name, rest)) = path.split_once('.') else { return format!("'{path}' is not a Package.Object path") };
        let Some(file) = self.file_of(package_name).cloned() else {
            return format!("package {package_name} is in none of the game folders");
        };
        let data = match std::fs::read(&file) {
            Ok(d) => d,
            Err(e) => return format!("package file {} cannot be read: {e}", file.display()),
        };
        if let Err(e) = Package::parse(&data) {
            return format!("package file {} ({} bytes) cannot be parsed: {e}", file.display(), data.len());
        }
        if self.resolve(path).is_none() {
            return format!("package file {} has no object {rest}", file.display());
        }
        format!("package file {}", file.display())
    }

    /// File of package `name` (case-insensitive), if it exists in the game folders.
    pub fn file_of(&self, name: &str) -> Option<&PathBuf> {
        self.files.get(&name.to_ascii_lowercase())
    }

    /// Whether package `name` is already read (without reading it).
    pub fn is_loaded(&self, name: &str) -> bool {
        self.loaded.get(&name.to_ascii_lowercase()).is_some_and(Option::is_some)
    }

    pub fn get(&mut self, name: &str) -> Option<&LoadedPackage> {
        Some(&self.cached(name)?.loaded)
    }

    fn cached(&mut self, name: &str) -> Option<&Arc<CachedPackage>> {
        let key = name.to_ascii_lowercase();
        if !self.loaded.contains_key(&key) {
            let made = self.prepared.remove(&key).or_else(|| self.read_package(name, &key));
            self.loaded.insert(key.clone(), made);
        }
        self.loaded.get(&key)?.as_ref()
    }

    /// Reads and parses package `name`'s file; when it cannot be read or parsed, its other files
    /// (copies in later folders) in turn, the first good one becoming the package's file. Each
    /// failure is logged with its reason.
    fn read_package(&mut self, name: &str, key: &str) -> Option<Arc<CachedPackage>> {
        let first = self.files.get(key)?.clone();
        let candidates: Vec<PathBuf> = std::iter::once(first.clone()).chain(self.others.get(key).into_iter().flatten().cloned()).collect();
        for path in candidates {
            let mut ch = crate::loadings::start_value(crate::loadings::PACKAGE);
            ch.name_value(|| name.to_string());
            let data = match std::fs::read(&path) {
                Ok(d) => d,
                Err(e) => {
                    warn_once(&path, || format!("warning: package {name}: {} cannot be read ({e})", path.display()));
                    continue;
                }
            };
            crate::events::file_read(&path, data.len());
            if let Ok(mut reads) = crate::loadings::READ_PACKAGES.lock() {
                reads.push(name.to_string());
            }
            match Package::parse(&data) {
                Ok(package) => {
                    if path != first {
                        warn_once(&path, || format!("warning: package {name}: using {} instead", path.display()));
                        self.files.insert(key.to_string(), path.clone());
                    }
                    return Some(CachedPackage::new(LoadedPackage { name: name.to_string(), path, data, package }));
                }
                Err(e) => warn_once(&path, || format!("warning: package {name}: {} ({} bytes) cannot be parsed ({e})", path.display(), data.len())),
            }
        }
        None
    }

    /// Finds the export designated by a full path; returns (package, export index).
    /// Like `resolve`, the export of class `class` first (StaticFindObject with a class:
    /// a group and an object may share a name, "XIIIFonts.XIIIConsoleFont").
    pub fn resolve_class(&mut self, path: &str, class: &str) -> Option<(&LoadedPackage, usize)> {
        let (package_name, rest) = path.split_once('.')?;
        let index = {
            let (p, x) = self.indexed(package_name)?;
            let is_class = |i: &usize| p.export_class(*i).eq_ignore_ascii_case(class);
            // ULinkerLoad::Create → FindExportIndex with
            // ExportOuterIndex = −1: name and class, the group is ignored ("XIIIMenuStart.continue01"
            // is "interface_home.continue01", images of the main menu tiles).
            let name = rest.rsplit('.').next().unwrap_or(rest);
            let exact = x.exact(rest, path);
            exact.iter().copied().find(is_class).or_else(|| x.named(name).iter().copied().find(is_class)).or_else(|| exact.first().copied())?
        };
        Some((self.get(package_name)?, index))
    }

    /// Reads package `name` and builds its export index right away (loading screen)
    /// instead of on the first lookup mid-game. Does not change what is found.
    pub fn warm_up(&mut self, name: &str) {
        let _ = self.indexed(name);
    }

    /// Prepare the level and the script packages loaded with it, including their
    /// transitive imports. Both consumers can use the same immutable bytes and export
    /// index. A download or mod override in the receiving library keeps its own file.
    pub fn preload_map<'a>(&mut self, level_packages: impl IntoIterator<Item = &'a str>, mut other: Option<&mut Library>) {
        if let Some(other) = other.as_deref_mut() {
            other.prepared.clear();
        }
        self.preload_imports(level_packages.into_iter().map(str::to_owned), other);
    }

    /// Read and index the transitive imports of every package already loaded.
    /// Returns how many additional package files were requested.
    pub fn read_imported_packages(&mut self) -> usize {
        let roots: Vec<_> = self.loaded.values().flatten().map(|p| p.loaded.name.clone()).collect();
        self.preload_imports(roots, None)
    }

    fn preload_imports(&mut self, roots: impl IntoIterator<Item = String>, mut other: Option<&mut Library>) -> usize {
        let mut pending: BTreeSet<_> = roots.into_iter().map(|name| (name.to_ascii_lowercase(), name)).collect();
        let mut visited = HashSet::new();
        let mut reads = 0;
        while let Some((key, name)) = pending.pop_first() {
            if !visited.insert(key.clone()) {
                continue;
            }
            if !self.loaded.contains_key(&key) {
                if !self.files.contains_key(&key) {
                    continue;
                }
                reads += 1;
            }
            let Some(cached) = self.cached(&name) else { continue };
            let package = &cached.loaded.package;
            cached.index.get_or_init(|| ExportIndex::build(package));
            if let Some(other) = other.as_deref_mut() {
                if !other.loaded.contains_key(&key) && other.files.get(&key) == Some(&cached.loaded.path) {
                    other.prepared.insert(key, Arc::clone(cached));
                }
            }
            for import in &package.imports {
                if import.package == 0 && package.name(import.class_name).eq_ignore_ascii_case("Package") {
                    let name = package.name(import.object_name);
                    let key = name.to_ascii_lowercase();
                    if !visited.contains(&key) {
                        pending.insert((key, name.to_owned()));
                    }
                }
            }
        }
        reads
    }

    /// Full paths of the objects the read script packages (.u) import whose class is one of
    /// `classes` (UObject::VerifyImport loads them with the package in the original).
    pub fn imported_objects(&self, classes: &[&str]) -> Vec<String> {
        let mut out = std::collections::BTreeSet::new();
        for lp in self.loaded.values().flatten() {
            let lp = &lp.loaded;
            if !lp.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("u")) {
                continue;
            }
            let p = &lp.package;
            for (i, imp) in p.imports.iter().enumerate() {
                if classes.iter().any(|c| p.name(imp.class_name).eq_ignore_ascii_case(c)) {
                    out.insert(p.object_path((-(i as i32) - 1).into()));
                }
            }
        }
        out.into_iter().collect()
    }

    /// Package `name` and its export index, built on its first lookup.
    fn indexed(&mut self, name: &str) -> Option<(&Package, &ExportIndex)> {
        let cached = self.cached(name)?;
        let package = &cached.loaded.package;
        Some((package, cached.index.get_or_init(|| ExportIndex::build(package))))
    }

    pub fn resolve(&mut self, path: &str) -> Option<(&LoadedPackage, usize)> {
        let key = path.to_ascii_lowercase();
        if let Some((package, index)) = self.resolved.get(&key) {
            let index = *index;
            let package = package.clone();
            return self.get(&package).map(|l| (l, index));
        }
        let (package_name, _) = path.split_once('.')?;
        let index = self.resolve_uncached(path)?;
        self.resolved.insert(key, (package_name.to_ascii_lowercase(), index));
        self.get(package_name).map(|l| (l, index))
    }

    fn resolve_uncached(&mut self, path: &str) -> Option<usize> {
        let mut ch = crate::loadings::start_value(crate::loadings::OBJECT);
        ch.name_value(|| path.to_string());
        let (package_name, rest) = path.split_once('.')?;
        let (p, x) = self.indexed(package_name)?;
        let group = |i: &usize| p.export_class(*i).eq_ignore_ascii_case("Package");
        let exact = x.exact(rest, path);
        // A group (Package) only matches when there is neither an object with that path nor one with that name:
        // "XIIIMenu.Loading", loaded as a Texture by XIIIBaseHud.DrawLevelAction, is the texture
        // Loading.Loading (ULinkerLoad::Create looks up name and class), not the Loading group.
        let index = exact
            .iter()
            .copied()
            .find(|i| !group(i))
            .or_else(|| {
                // UObject::StaticLoadObject goes through ULinkerLoad::Create, which looks the export up by
                // name across the whole package, ignoring the group ("XIIIMenuStart.sortie"
                // finds "interface_home.sortie").
                let name = rest.rsplit('.').next().unwrap_or(rest);
                x.named(name).iter().copied().find(|i| !group(i))
            })
            .or_else(|| exact.first().copied())?;
        Some(index)
    }
}

#[cfg(test)]
mod search_order_tests {
    use super::*;

    fn game_with(files: &[&str], ini: &str) -> PathBuf {
        static N: AtomicU64 = AtomicU64::new(0);
        let game = std::env::temp_dir().join(format!("oxiii-search-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&game);
        for f in files {
            let p = game.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, f.as_bytes()).unwrap();
        }
        std::fs::create_dir_all(game.join("System")).unwrap();
        std::fs::write(game.join("System").join("XIII.ini"), ini).unwrap();
        game
    }

    const STOCK: &str = r"[Core.System]
Paths=..\System\*.u
Paths=..\MapsUser\*.unr
Paths=..\Maps\*.unr
;;;Paths=..\StaticMeshes\*.usx
Paths=..\Sounds\*.uax
[Engine.Engine]
Paths=..\Other\*.utx
";

    fn file(game: &Path, name: &str) -> String {
        let lib = Library::new(game).unwrap();
        lib.file_of(name).unwrap().strip_prefix(game).unwrap().to_string_lossy().replace('\\', "/")
    }

    /// The ini's Paths of [Core.System] only, in order, comments left out; XIII.exe's folders
    /// are added where it adds them.
    #[test]
    fn original_search_list() {
        assert_eq!(ini_paths(STOCK), [r"..\System\*.u", r"..\MapsUser\*.unr", r"..\Maps\*.unr", r"..\Sounds\*.uax"]);
        let p = original_patterns(STOCK);
        assert_eq!(p[0], r"..\System\*.u");
        assert_eq!(p[1], "../System/PC/*.u");
        assert_eq!(&p[p.len() - 2..], ["../TexturesPC/*.utx", "../staticmeshes/*.usx"]);
        assert_eq!(original_patterns("")[0], "../System/PC/*.u");
    }

    /// A copy of a package in a folder the original does not search (a backup) never hides
    /// the file the original reads, although it comes first in the scan of every folder.
    #[test]
    fn a_copy_elsewhere_does_not_hide_the_original() {
        let game = game_with(&["TexturesPC/XIIIMenuStart.utx", "TexturesPC_backup/XIIIMenuStart.utx", "StaticMeshes/Rocks.usx", "Old/Rocks.usx"], STOCK);
        assert_eq!(file(&game, "xiiimenustart"), "TexturesPC/XIIIMenuStart.utx");
        // XIII.exe's "../staticmeshes" pattern names the folder in lower case.
        assert_eq!(file(&game, "rocks").to_ascii_lowercase(), "staticmeshes/rocks.usx");
        let _ = std::fs::remove_dir_all(&game);
    }

    /// A folder the player's XIII.ini puts first (a texture pack's) wins over TexturesPC, as in
    /// the original; a renamed folder (Textures instead of TexturesPC) is found through the ini.
    #[test]
    fn the_ini_order_decides() {
        let ini = STOCK.replace("[Core.System]\n", "[Core.System]\nPaths=..\\TexturesAI\\*.utx\n");
        let game = game_with(&["TexturesPC/XIIIMenuStart.utx", "TexturesAI/XIIIMenuStart.utx"], &ini);
        assert_eq!(file(&game, "XIIIMenuStart"), "TexturesAI/XIIIMenuStart.utx");
        let _ = std::fs::remove_dir_all(&game);
        let ini = STOCK.replace("[Core.System]\n", "[Core.System]\nPaths=..\\Textures\\*.utx\n");
        let game = game_with(&["Textures/XIIIMenuStart.utx", "TexturesPC_old/XIIIMenuStart.utx"], &ini);
        assert_eq!(file(&game, "XIIIMenuStart"), "Textures/XIIIMenuStart.utx");
        let _ = std::fs::remove_dir_all(&game);
    }

    /// XIII+ moves the maps to Maps\BaseSP and Maps\BaseMP and lists those folders in its ini:
    /// a map is found there; Maps itself still comes first.
    #[test]
    fn maps_moved_by_the_ini() {
        let ini = STOCK.replace("[Core.System]\n", "[Core.System]\nPaths=..\\Maps\\BaseSP\\*.unr\nPaths=..\\Maps\\BaseMP\\*.unr\n");
        let game = game_with(&["Maps/BaseSP/MapMenu.unr", "Maps/BaseMP/DM_Amos.unr", "Maps/Plage01.unr", "Maps/BaseSP/Plage01.unr"], &ini);
        assert!(map_path(&game, "MapMenu").ends_with("Maps/BaseSP/MapMenu.unr"));
        assert!(map_path(&game, "DM_Amos.unr").ends_with("Maps/BaseMP/DM_Amos.unr"));
        assert_eq!(map_path(&game, "Plage01"), game.join("Maps").join("Plage01.unr"));
        assert!(!map_path(&game, "Absent").is_file());
        let _ = std::fs::remove_dir_all(&game);
    }

    /// Classic mods (crate::overlay): a mod's file is read instead of the game's file of the same
    /// path (package and map), a file the mod adds is found, and a game file turned off is not.
    /// Negative control: without the overlay the game's own files are found, as before.
    #[test]
    fn classic_mod_files_come_first() {
        let game = game_with(&["System/XIII.u", "TexturesPC/XIIIMenu.utx", "Maps/Plage01.unr", "MapsUser/Extra.unr", "Maps/Added.unr"], STOCK);
        let mods = game.with_extension("mods");
        let _ = std::fs::remove_dir_all(&mods);
        for f in ["XIIIMenu.utx", "Plage01.unr", "MyPackage.u", "MyMap.unr"] {
            std::fs::create_dir_all(&mods).unwrap();
            std::fs::write(mods.join(f), b"mod").unwrap();
        }
        let o = crate::overlay::Overlay::new(
            &game,
            vec![
                ("TexturesPC/XIIIMenu.utx".into(), mods.join("XIIIMenu.utx")),
                ("Maps/Plage01.unr".into(), mods.join("Plage01.unr")),
                ("System/MyPackage.u".into(), mods.join("MyPackage.u")),
                ("Maps/MyMap.unr".into(), mods.join("MyMap.unr")),
            ],
            vec!["MapsUser/Extra.unr".into(), "Maps/Added.unr".into()],
        );
        let lib = Library::new_in(&game, Some(&o)).unwrap();
        assert_eq!(lib.file_of("XIIIMenu"), Some(&mods.join("XIIIMenu.utx")));
        assert_eq!(lib.file_of("Plage01"), Some(&mods.join("Plage01.unr")));
        assert_eq!(lib.file_of("MyPackage"), Some(&mods.join("MyPackage.u")));
        assert_eq!(lib.file_of("MyMap"), Some(&mods.join("MyMap.unr")));
        assert_eq!(lib.file_of("XIII"), Some(&game.join("System").join("XIII.u")));
        assert_eq!(lib.file_of("Extra"), None);
        assert_eq!(lib.file_of("Added"), None);
        assert_eq!(map_path_in(&game, "Plage01", Some(&o)), mods.join("Plage01.unr"));
        assert_eq!(map_path_in(&game, "mymap.unr", Some(&o)), mods.join("MyMap.unr"));
        assert!(!map_path_in(&game, "Added", Some(&o)).is_file());
        assert!(!map_path_in(&game, "Extra", Some(&o)).is_file());
        // Negative control: no overlay, the game's files.
        let lib = Library::new_in(&game, None).unwrap();
        assert_eq!(lib.file_of("XIIIMenu"), Some(&game.join("TexturesPC").join("XIIIMenu.utx")));
        assert_eq!(lib.file_of("Plage01"), Some(&game.join("Maps").join("Plage01.unr")));
        assert_eq!(lib.file_of("MyPackage"), None);
        assert!(lib.file_of("Added").is_some());
        assert_eq!(map_path_in(&game, "Added", None), game.join("Maps").join("Added.unr"));
        let _ = std::fs::remove_dir_all(&game);
        let _ = std::fs::remove_dir_all(&mods);
    }

    /// A case-sensitive file system (Linux, Android) with every name in lower case (the GOG
    /// release's system\engine.u, a copy made by a tool): the ini's and XIII.exe's folders are
    /// still found, each name in any case, and a stray copy elsewhere still does not win.
    #[test]
    fn lowercase_layout() {
        let game = game_with(&["system/engine.u", "texturespc/xiiimenustart.utx", "texturespc_backup/xiiimenustart.utx", "staticmeshes/rocks.usx", "maps/mapmenu.unr"], "");
        std::fs::rename(game.join("System").join("XIII.ini"), game.join("system").join("xiii.ini")).ok();
        let _ = std::fs::remove_dir(game.join("System"));
        std::fs::write(game.join("system").join("xiii.ini"), STOCK).unwrap();
        assert_eq!(file(&game, "XIIIMenuStart").to_ascii_lowercase(), "texturespc/xiiimenustart.utx");
        assert_eq!(file(&game, "Engine").to_ascii_lowercase(), "system/engine.u");
        assert_eq!(file(&game, "Rocks").to_ascii_lowercase(), "staticmeshes/rocks.usx");
        assert!(map_path(&game, "MapMenu").is_file());
        let _ = std::fs::remove_dir_all(&game);
    }

    /// A never-started install (a fresh GOG or Steam copy) has Default.ini and no XIII.ini yet:
    /// its Paths are read from Default.ini, the file XIII.exe copies to XIII.ini on its first start.
    #[test]
    fn default_ini_before_the_first_start() {
        let ini = STOCK.replace("[Core.System]\n", "[Core.System]\nPaths=..\\TexturesAI\\*.utx\n");
        let game = game_with(&["TexturesPC/XIIIMenuStart.utx", "TexturesAI/XIIIMenuStart.utx"], &ini);
        let with_xiii_ini = search_paths(&game);
        std::fs::rename(game.join("System").join("XIII.ini"), game.join("System").join("Default.ini")).unwrap();
        assert!(!game.join("System").join("XIII.ini").exists());
        assert_eq!(search_paths(&game), with_xiii_ini);
        assert_eq!(file(&game, "XIIIMenuStart"), "TexturesAI/XIIIMenuStart.utx");
        // XIII.ini wins once the game has created it.
        std::fs::write(game.join("System").join("XIII.ini"), STOCK).unwrap();
        assert_eq!(file(&game, "XIIIMenuStart"), "TexturesPC/XIIIMenuStart.utx");
        let _ = std::fs::remove_dir_all(&game);
    }

    /// System before System\PC (inserted at index 1), an extension only in its own folder, and
    /// names the original's folders lack still found in the other folders, as before.
    #[test]
    fn order_extension_and_fallback() {
        let game = game_with(&["System/Engine.u", "System/PC/Engine.u", "System/PC/PCOnly.u", "Maps/Engine.utx", "Misc/Extra.utx"], STOCK);
        assert_eq!(file(&game, "engine"), "System/Engine.u");
        assert_eq!(file(&game, "pconly"), "System/PC/PCOnly.u");
        assert_eq!(file(&game, "extra"), "Misc/Extra.utx");
        let _ = std::fs::remove_dir_all(&game);
    }

    /// The real game (OXIII_GAME): every package the original's folders hold is indexed to its
    /// file there, and a stock install has no name outside them that it would miss.
    #[test]
    fn stock_game_files() {
        let Some(game) = crate::env::var_os("OXIII_GAME").map(PathBuf::from) else {
            eprintln!("OXIII_GAME not set: nothing to check");
            return;
        };
        let lib = Library::new(&game).unwrap();
        for (dir, ext) in search_paths(&game) {
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let p = e.path();
                if p.extension().and_then(|x| x.to_str()).is_some_and(|x| x.eq_ignore_ascii_case(&ext)) {
                    let stem = p.file_stem().unwrap().to_string_lossy().to_ascii_lowercase();
                    assert!(lib.file_of(&stem).is_some());
                }
            }
        }
        assert!(lib.file_of("XIIIMenuStart").unwrap().parent().unwrap().file_name().unwrap().to_string_lossy().eq_ignore_ascii_case("TexturesPC"));
        // A damaged file where the original looks first and the real package in another
        // folder: the real one is read (negative control: no copy, nothing read).
        let real = std::fs::read(lib.file_of("GUIContent").unwrap()).unwrap();
        let fake = game_with(&["TexturesPC/GUIContent.utx"], STOCK);
        std::fs::write(fake.join("TexturesPC/GUIContent.utx"), &real[..64]).unwrap();
        assert!(Library::new(&fake).unwrap().get("GUIContent").is_none());
        std::fs::create_dir_all(fake.join("Copy")).unwrap();
        std::fs::write(fake.join("Copy/GUIContent.utx"), &real).unwrap();
        let mut lib = Library::new(&fake).unwrap();
        assert!(lib.file_of("GUIContent").unwrap().starts_with(fake.join("TexturesPC")));
        assert!(lib.get("GUIContent").is_some());
        assert!(lib.file_of("GUIContent").unwrap().starts_with(fake.join("Copy")));
        let _ = std::fs::remove_dir_all(&fake);
    }

    /// Damaged copies only: nothing is read, and each failure is skipped without a panic.
    #[test]
    fn damaged_files_only() {
        let game = game_with(&["TexturesPC/Broken.utx", "Other/Broken.utx"], STOCK);
        let mut lib = Library::new(&game).unwrap();
        assert!(lib.get("Broken").is_none());
        assert!(lib.explain_missing("Broken.Thing").contains("cannot be parsed"));
        assert!(lib.explain_missing("Absent.Thing").contains("none of the game folders"));
        let _ = std::fs::remove_dir_all(&game);
    }
}

#[cfg(test)]
mod ps2_map_tests {
    use super::*;

    /// A mod's PS2 package named like a game package (XIIISound) is read only while a PS2 map is
    /// loaded: the menus and the game's maps keep the game's file (their music, their weapon
    /// sounds), and leaving the PS2 map gives the game's file back.
    #[test]
    fn a_ps2_package_replaces_the_games_only_on_a_ps2_map() {
        let game = PathBuf::from("game/Sounds/XIIISound.uax");
        let ps2 = PathBuf::from("Mods/Bar/maps/XIIISound.uax");
        let own = PathBuf::from("Mods/Bar/maps/Bar01Voices.uax");
        let mut files = HashMap::from([("xiiisound".to_string(), game.clone())]);
        let extra = vec![("XIIISound".to_string(), ps2.clone()), ("Bar01Voices".to_string(), own.clone())];
        let swaps = add_extra_files(&mut files, &extra, |p| p == ps2.as_path());
        assert_eq!(files.get("xiiisound"), Some(&game));
        assert_eq!(files.get("bar01voices"), Some(&own));
        let mut lib = Library { revision: 1, files, loaded: HashMap::new(), resolved: HashMap::new(), prepared: HashMap::new(), others: HashMap::new(), ps2_swaps: swaps, ps2_on: false };
        assert_eq!(lib.file_of("XIIISound"), Some(&game));
        lib.set_ps2_map(true);
        assert_eq!(lib.file_of("XIIISound"), Some(&ps2));
        assert_eq!(lib.fresh_copy().file_of("XIIISound"), Some(&ps2));
        lib.set_ps2_map(false);
        assert_eq!(lib.file_of("XIIISound"), Some(&game));
        // A mod's package of a name the game does not have is found on every map.
        assert_eq!(lib.file_of("Bar01Voices"), Some(&own));
    }

    /// Without a PS2 package, a registered file never takes a game package's name.
    #[test]
    fn a_pc_package_never_takes_a_game_name() {
        let game = PathBuf::from("game/Sounds/XIIISound.uax");
        let mut files = HashMap::from([("xiiisound".to_string(), game.clone())]);
        let swaps = add_extra_files(&mut files, &[("XIIISound".to_string(), PathBuf::from("Mods/X/XIIISound.uax"))], |_| false);
        assert!(swaps.is_empty());
        assert_eq!(files.get("xiiisound"), Some(&game));
    }
}
