//! Cut content: levels cut from the game, rebuilt as a mod from the disc of another build the
//! player owns (the Extras page's Cut content tab).
//!
//! The build is read where it is (the folder of the build the player chose: a copy of the disc's
//! files, a drive, or a folder holding its disc image), never copied: only the files an item needs are read from it, each checked against the
//! build it comes from (SHA-256) before anything is written. The mod is then written into the
//! Mods folder with a list of the files written ([`MANIFEST`]), and [`uninstall`] removes those
//! files only.

use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// List of the files an install wrote, one path per line relative to the item's folder, written
/// last in that folder.
pub const MANIFEST: &str = "installed-files.txt";

/// A file an item reads from the disc.
#[derive(Debug)]
pub struct DiscFile {
    /// Its path on the disc ("SOUNDS/PS2/FIX.HX2"), or in the disc's UMOD archive
    /// ("MapsPSX2\\Bar01.unr") when `in_umd`.
    pub path: &'static str,
    pub in_umd: bool,
    /// SHA-256 of the file in the build the item comes from (upper-case hex).
    pub sha256: &'static str,
    /// Where the item's mod keeps it (relative to its folder); None: only read to build other
    /// files.
    pub out: Option<&'static str>,
}

/// An item of the Cut content tab.
#[derive(Debug)]
pub struct Item {
    /// The level's map ("Bar01").
    pub map: &'static str,
    /// Its name in Select level and on the Extras page (also the `name` of its mod.toml's
    /// select_level table).
    pub name: &'static str,
    /// The mod's folder in the Mods folder.
    pub folder: &'static str,
    /// The archive of the disc that holds the game's files.
    pub umd: &'static str,
    pub files: &'static [DiscFile],
    /// Meshes of the disc's packages the mod brings as glTF models (the game decodes them: the
    /// files above give their packages).
    pub meshes: &'static [DiscMesh],
    /// The mod's mod.toml.
    pub mod_toml: &'static str,
}

/// A mesh of a disc package written into the mod as a glTF model.
#[derive(Debug)]
pub struct DiscMesh {
    /// The package that holds it: a file of the item's list (its `path`) and its package name.
    pub package: (&'static str, &'static str),
    /// Packages its materials come from that the PC game lacks (file of the list, package name).
    pub textures: &'static [(&'static str, &'static str)],
    /// The StaticMesh's name in the package.
    pub mesh: &'static str,
    /// The model's path in the mod, without extension ("models/megots": megots.gltf, its .bin
    /// and its textures' PNG files beside it).
    pub out: &'static str,
}

/// Bar01 (Bar fight), the level of the XIII PS2 pre-production build of 22 May 2003: its files
/// as they are on that disc (the Bar01 creator's list) and the Barfight mod made from them.
pub const BAR01: Item = Item {
    map: "Bar01",
    name: "Bar fight",
    folder: "Barfight",
    umd: "PSX2GAME.UMD",
    files: &[
        DiscFile { path: "MapsPSX2\\Bar01.unr", in_umd: true, sha256: "64A2838CD4A4B59C57165A7B219B0459A09AD920C14E73B6E7FA506FB66F297C", out: Some("maps/Bar01.unr") },
        DiscFile {
            path: "StaticMeshesPSX2\\statibarfight.usx",
            in_umd: true,
            sha256: "6A23181CB1970B7662B1305EE6CC51EF1E558EE19BEB2686F554426E040AE564",
            out: Some("maps/StatiBarFight.usx"),
        },
        DiscFile { path: "TexturesPSX2\\XIIIbar.utx", in_umd: true, sha256: "29DEE0566CB440E45DCCBF7F48474FE40683DFA95AA880541280984DA38D22B0", out: None },
        DiscFile { path: "System\\XIDPawn.u", in_umd: true, sha256: "A0563AD0BF296A0B394A96487A80C5814CEEF6372A98BDE3A017BB0C9B31FF27", out: Some("maps/XIDPawnPS2.u") },
        DiscFile { path: "System\\XIII.u", in_umd: true, sha256: "C34CA4632EFDC8C219237A0B31698AD2164AD3AFDEEEF98EE97FAD5A7DE9897A", out: Some("maps/XIIIPS2.u") },
        DiscFile { path: "Sounds\\Bar01Voices.uax", in_umd: true, sha256: "8BB62E1537E749152F15F39C1B19A812F32FE623C1D017D6857D462482580A8B", out: Some("maps/Bar01Voices.uax") },
        DiscFile { path: "Sounds\\XIIISound.uax", in_umd: true, sha256: "CDB6B8C1E5F534C399A93DD11EE864524D7C888EF9FC0CDD46DC82B1912762E2", out: Some("maps/XIIISound.uax") },
        DiscFile { path: "SOUNDS/PS2/BAR01.HX2", in_umd: false, sha256: "69A33BF2B4DA166708759BCD6D2F7AC7F611D1E7D7D657E36A9F4735756584FD", out: Some("maps/bar01.hx2") },
        DiscFile { path: "SOUNDS/PS2/FIX.HX2", in_umd: false, sha256: "D9C80413DD8453DE7C36353743E2B7E8AE9AF9DBA45DED258F23BD71E8112D86", out: Some("maps/fix.hx2") },
        DiscFile { path: "SOUNDS/PS2/DATA.HOS", in_umd: false, sha256: "52E620C1B5A7CFE6CDE40BEFC10FF4CB3E262A25974B800260422C97B9066882", out: Some("maps/Data.hos") },
        DiscFile { path: "SOUNDS/PS2/DATA.HST", in_umd: false, sha256: "43A733753C599DE7CBC1F4FF58B5D7E1A50CB1366267769581EAAB328070F9FC", out: Some("maps/Data.hst") },
    ],
    // Cigarette butts: the only mesh of the map the PC game lacks.
    meshes: &[DiscMesh {
        package: ("StaticMeshesPSX2\\statibarfight.usx", "StatiBarFight"),
        textures: &[("TexturesPSX2\\XIIIbar.utx", "XIIIbar")],
        mesh: "megots",
        out: "models/megots",
    }],
    mod_toml: include_str!("cut_content/barfight.toml"),
};

/// Every item of the Cut content tab, top to bottom.
pub const ITEMS: &[&Item] = &[&BAR01];

/// Why an install did not happen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallError {
    /// The file chosen is neither a disc image nor a disc's folder.
    NotADisc,
    /// A disc, but not the build the item comes from (a file missing or different).
    WrongDisc,
    /// The item's folder already exists in the Mods folder and was not written by an install.
    FolderTaken(PathBuf),
    /// Reading or writing failed (the system's message).
    Io(String),
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InstallError::NotADisc => write!(f, "not a disc image"),
            InstallError::WrongDisc => write!(f, "not the expected disc"),
            InstallError::FolderTaken(p) => write!(f, "{} already exists", p.display()),
            InstallError::Io(e) => write!(f, "{e}"),
        }
    }
}

const SECTOR: u64 = 2048;
const UMOD_MAGIC: u32 = 0x9FE3_C5A3;

fn le32(b: &[u8], p: usize) -> u32 {
    u32::from_le_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]])
}

fn io(e: impl std::fmt::Display) -> InstallError {
    InstallError::Io(e.to_string())
}

/// A disc: an ISO9660 image, a folder holding the disc's files (a drive, a copy), or the files
/// a folder picker opened (the disc's path of each, and the file).
enum Disc {
    Iso { file: File, entries: Vec<(String, u64, u64)> },
    Folder(PathBuf),
    Files(Vec<(String, File)>),
}

impl Disc {
    /// The disc at `path`: a folder (see `open_folder`), an ISO image, or a file of a disc's
    /// folder (its folder is the disc).
    fn open(path: &Path, umd: &str) -> Result<Disc, InstallError> {
        if path.is_dir() {
            return Disc::open_folder(path, umd);
        }
        let file = File::open(path).map_err(io)?;
        Disc::of_file(file, Some(path), umd)
    }

    /// The build in the folder the player chose: the folder itself when it holds the build's
    /// `umd`; else the one folder in it that does (the player chose the folder above); else the
    /// one disc image (.iso) in it.
    fn open_folder(dir: &Path, umd: &str) -> Result<Disc, InstallError> {
        if find_in(dir, umd).is_some() {
            return Ok(Disc::Folder(dir.to_path_buf()));
        }
        let entries: Vec<PathBuf> = std::fs::read_dir(dir).map_err(io)?.flatten().map(|e| e.path()).collect();
        let inner: Vec<&PathBuf> = entries.iter().filter(|p| p.is_dir() && find_in(p, umd).is_some()).collect();
        if let [one] = inner[..] {
            return Ok(Disc::Folder(one.clone()));
        }
        let iso = |p: &&PathBuf| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("iso"));
        let images: Vec<&PathBuf> = entries.iter().filter(iso).collect();
        match images[..] {
            [one] => Disc::of_file(File::open(one).map_err(io)?, None, umd),
            _ => Err(InstallError::NotADisc),
        }
    }

    /// The disc in the open `file`: an ISO image, or (when its `path` is known) a file of a
    /// disc's folder.
    fn of_file(mut file: File, path: Option<&Path>, umd: &str) -> Result<Disc, InstallError> {
        let mut pvd = vec![0; SECTOR as usize];
        let iso = file.seek(SeekFrom::Start(16 * SECTOR)).is_ok() && file.read_exact(&mut pvd).is_ok() && &pvd[1..6] == b"CD001";
        if !iso {
            return match path.and_then(Path::parent) {
                Some(dir) if find_in(dir, umd).is_some() => Ok(Disc::Folder(dir.to_path_buf())),
                _ => Err(InstallError::NotADisc),
            };
        }
        let mut entries = Vec::new();
        let (root, size) = (le32(&pvd, 156 + 2) as u64, le32(&pvd, 156 + 10) as u64);
        list_dir(&mut file, root, size, "", &mut entries, 0)?;
        Ok(Disc::Iso { file, entries })
    }

    /// Size of the disc's file `name` ("SOUNDS/PS2/FIX.HX2", any case).
    fn size(&mut self, name: &str) -> Option<u64> {
        match self {
            Disc::Folder(root) => folder_path(root, name).and_then(|p| p.metadata().ok()).map(|m| m.len()),
            Disc::Iso { entries, .. } => entries.iter().find(|(n, _, _)| n.eq_ignore_ascii_case(name)).map(|e| e.2),
            Disc::Files(files) => files.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).and_then(|(_, f)| f.metadata().ok()).map(|m| m.len()),
        }
    }

    /// `len` bytes from `offset` of the disc's file `name`.
    fn read(&mut self, name: &str, offset: u64, len: usize) -> Result<Vec<u8>, InstallError> {
        let (mut file, start) = match self {
            Disc::Folder(root) => (File::open(folder_path(root, name).ok_or(InstallError::WrongDisc)?).map_err(io)?, 0),
            Disc::Iso { file, entries } => {
                let &(_, extent, _) = entries.iter().find(|(n, _, _)| n.eq_ignore_ascii_case(name)).ok_or(InstallError::WrongDisc)?;
                (file.try_clone().map_err(io)?, extent * SECTOR)
            }
            Disc::Files(files) => {
                let (_, file) = files.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).ok_or(InstallError::WrongDisc)?;
                (file.try_clone().map_err(io)?, 0)
            }
        };
        let mut buf = vec![0; len];
        file.seek(SeekFrom::Start(start + offset)).and_then(|_| file.read_exact(&mut buf)).map_err(io)?;
        Ok(buf)
    }
}

/// The entry of folder `dir` named `name`, any case.
fn find_in(dir: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name)).map(|e| e.path())
}

/// The file `name` ("SOUNDS/PS2/FIX.HX2") of a disc folder, any case.
fn folder_path(root: &Path, name: &str) -> Option<PathBuf> {
    name.split('/').try_fold(root.to_path_buf(), |p, part| find_in(&p, part))
}

/// Lists a directory of an ISO image and its sub-directories: (path in upper case, extent, size).
fn list_dir(file: &mut File, extent: u64, size: u64, prefix: &str, out: &mut Vec<(String, u64, u64)>, depth: usize) -> Result<(), InstallError> {
    if depth > 16 || size > 16 << 20 {
        return Err(InstallError::NotADisc);
    }
    let mut data = vec![0; size as usize];
    file.seek(SeekFrom::Start(extent * SECTOR)).and_then(|_| file.read_exact(&mut data)).map_err(|_| InstallError::NotADisc)?;
    let mut p = 0usize;
    while p < data.len() {
        let len = data[p] as usize;
        if len == 0 {
            p = (p / SECTOR as usize + 1) * SECTOR as usize;
            continue;
        }
        if p + 33 > data.len() || p + 33 + data[p + 32] as usize > data.len() {
            return Err(InstallError::NotADisc);
        }
        let (ext, sz) = (le32(&data, p + 2) as u64, le32(&data, p + 10) as u64);
        let (flags, name_len) = (data[p + 25], data[p + 32] as usize);
        let raw = &data[p + 33..p + 33 + name_len];
        if raw != [0] && raw != [1] {
            let name = String::from_utf8_lossy(raw).split(';').next().unwrap_or("").to_ascii_uppercase();
            let path = format!("{prefix}{name}");
            if flags & 2 != 0 {
                list_dir(file, ext, sz, &format!("{path}/"), out, depth + 1)?;
            } else {
                out.push((path, ext, sz));
            }
        }
        p += len;
    }
    Ok(())
}

/// Unreal's compact index (UMOD directory).
fn compact_index(b: &[u8], p: &mut usize) -> Option<i64> {
    let x = *b.get(*p)?;
    *p += 1;
    let mut v = (x & 0x3f) as i64;
    if x & 0x40 != 0 {
        let mut shift = 6;
        loop {
            let y = *b.get(*p)?;
            *p += 1;
            v |= ((y & 0x7f) as i64) << shift;
            shift += 7;
            if y & 0x80 == 0 || shift > 34 {
                break;
            }
        }
    }
    Some(if x & 0x80 != 0 { -v } else { v })
}

/// The files of a UMOD archive of `size` bytes, from its directory: (name, offset, size).
fn umod_entries(disc: &mut Disc, umd: &str, size: u64) -> Result<Vec<(String, u64, u64)>, InstallError> {
    if size < 20 {
        return Err(InstallError::WrongDisc);
    }
    let tail = disc.read(umd, size - 20, 20)?;
    if le32(&tail, 0) != UMOD_MAGIC {
        return Err(InstallError::WrongDisc);
    }
    let dir_at = le32(&tail, 4) as u64;
    if dir_at >= size - 20 {
        return Err(InstallError::WrongDisc);
    }
    let dir = disc.read(umd, dir_at, (size - 20 - dir_at) as usize)?;
    let mut p = 0;
    let count = compact_index(&dir, &mut p).ok_or(InstallError::WrongDisc)?;
    let mut out = Vec::new();
    for _ in 0..count.clamp(0, 100_000) {
        let len = compact_index(&dir, &mut p).ok_or(InstallError::WrongDisc)?.max(0) as usize;
        if p + len + 12 > dir.len() {
            return Err(InstallError::WrongDisc);
        }
        let name = String::from_utf8_lossy(&dir[p..p + len.saturating_sub(1)]).into_owned();
        p += len;
        let (off, sz) = (le32(&dir, p) as u64, le32(&dir, p + 4) as u64);
        p += 12;
        if off + sz > size {
            return Err(InstallError::WrongDisc);
        }
        out.push((name, off, sz));
    }
    Ok(out)
}

/// A file read from the disc for an item.
pub struct ReadFile {
    pub file: &'static DiscFile,
    pub bytes: Vec<u8>,
}

/// Reads the files of `item` from the disc at `path` and checks each against the build it comes
/// from. `progress` gets the share read so far (0 to 1).
pub fn read_disc(item: &'static Item, path: &Path, progress: &mut dyn FnMut(f32)) -> Result<Vec<ReadFile>, InstallError> {
    read_from(item, Disc::open(path, item.umd)?, progress)
}

/// As `read_disc`, from an image already open (a file the system's picker gave, with no path
/// the game may open): an ISO image only.
pub fn read_disc_file(item: &'static Item, file: File, progress: &mut dyn FnMut(f32)) -> Result<Vec<ReadFile>, InstallError> {
    read_from(item, Disc::of_file(file, None, item.umd)?, progress)
}

/// The disc's files `item` reads by their own path: its `umd` first, then the others (what a
/// folder picker that gives files, not paths, has to open: `read_disc_files`).
pub fn wanted_paths(item: &Item) -> Vec<&'static str> {
    std::iter::once(item.umd).chain(item.files.iter().filter(|f| !f.in_umd).map(|f| f.path)).collect()
}

/// As `read_disc`, from the files of the build's folder already open (a folder picker that gives
/// files, not paths): `files` holds the path of each among `wanted_paths` and the file.
pub fn read_disc_files(item: &'static Item, files: Vec<(String, File)>, progress: &mut dyn FnMut(f32)) -> Result<Vec<ReadFile>, InstallError> {
    read_from(item, Disc::Files(files), progress)
}

fn read_from(item: &'static Item, mut disc: Disc, progress: &mut dyn FnMut(f32)) -> Result<Vec<ReadFile>, InstallError> {
    let umd_size = disc.size(item.umd).ok_or(InstallError::WrongDisc)?;
    let umd = umod_entries(&mut disc, item.umd, umd_size)?;
    // Where each file is (disc file, offset, size), all found before anything is read.
    let mut places = Vec::new();
    for f in item.files {
        let place = if f.in_umd {
            let (_, off, size) = umd.iter().find(|(n, _, _)| n.eq_ignore_ascii_case(f.path)).ok_or(InstallError::WrongDisc)?;
            (item.umd.to_string(), *off, *size)
        } else {
            (f.path.to_string(), 0, disc.size(f.path).ok_or(InstallError::WrongDisc)?)
        };
        places.push(place);
    }
    let total: u64 = places.iter().map(|p| p.2).sum::<u64>().max(1);
    let mut done = 0u64;
    let mut out = Vec::new();
    for (f, (name, off, size)) in item.files.iter().zip(places) {
        // Read in parts, so the progress moves within a large file.
        let mut bytes = Vec::with_capacity(size as usize);
        let mut hash = Sha256::new();
        while (bytes.len() as u64) < size {
            let n = (size - bytes.len() as u64).min(4 << 20) as usize;
            let part = disc.read(&name, off + bytes.len() as u64, n)?;
            hash.update(&part);
            bytes.extend_from_slice(&part);
            done += n as u64;
            progress(done as f32 / total as f32);
        }
        let hex: String = hash.finalize().iter().map(|b| format!("{b:02X}")).collect();
        if hex != f.sha256 {
            return Err(InstallError::WrongDisc);
        }
        out.push(ReadFile { file: f, bytes });
    }
    Ok(out)
}

/// The item's folder in the Mods folder `mods`.
pub fn folder_of(item: &Item, mods: &Path) -> PathBuf {
    mods.join(item.folder)
}

/// How an item is in the Mods folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Installed {
    No,
    /// Written by an install: it can be uninstalled.
    ByInstall,
    /// Its folder is there, put by other means (a pack, by hand): left alone.
    Otherwise,
}

pub fn installed(item: &Item, mods: &Path) -> Installed {
    let dir = folder_of(item, mods);
    if dir.join(MANIFEST).is_file() {
        Installed::ByInstall
    } else if dir.exists() {
        Installed::Otherwise
    } else {
        Installed::No
    }
}

/// A relative path an install may write: plain names only, no way out of the item's folder.
fn safe(rel: &str) -> bool {
    !rel.is_empty() && !rel.starts_with(['/', '\\']) && rel.split(['/', '\\']).all(|p| !p.is_empty() && p != "." && p != ".." && !p.contains(':'))
}

/// Writes the item's mod into the Mods folder `mods`: `files` (relative path, bytes), its
/// mod.toml, then the list of what was written. A folder already there is left alone (error);
/// on a failure, what was written is removed.
pub fn write_install(item: &Item, mods: &Path, files: &[(String, Vec<u8>)]) -> Result<PathBuf, InstallError> {
    let dir = folder_of(item, mods);
    if dir.exists() {
        return Err(InstallError::FolderTaken(dir));
    }
    let mut all: Vec<(&str, &[u8])> = files.iter().map(|(p, b)| (p.as_str(), b.as_slice())).collect();
    all.push(("mod.toml", item.mod_toml.as_bytes()));
    if let Some((bad, _)) = all.iter().find(|(p, _)| !safe(p)) {
        return Err(InstallError::Io(format!("invalid path {bad}")));
    }
    let mut written: Vec<String> = Vec::new();
    let result = (|| {
        std::fs::create_dir_all(&dir).map_err(io)?;
        for (rel, bytes) in &all {
            let path = dir.join(rel);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(io)?;
            }
            std::fs::write(&path, bytes).map_err(io)?;
            written.push(rel.replace('\\', "/"));
        }
        let list: String = written.iter().map(|w| format!("{w}\n")).collect();
        std::fs::write(dir.join(MANIFEST), list).map_err(io)
    })();
    if let Err(e) = result {
        remove_listed(&dir, &written);
        return Err(e);
    }
    Ok(dir)
}

/// Removes the files `listed` of `dir`, then the folders they leave empty (up to `dir` itself);
/// nothing else is touched. Returns how many files were removed.
fn remove_listed(dir: &Path, listed: &[String]) -> usize {
    let mut removed = 0;
    let mut folders: Vec<PathBuf> = Vec::new();
    for rel in listed.iter().filter(|r| safe(r)) {
        let path = dir.join(rel);
        if path.is_file() && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
        let mut p = path.parent();
        while let Some(f) = p.filter(|f| f.starts_with(dir) && *f != dir) {
            if !folders.iter().any(|x| x == f) {
                folders.push(f.to_path_buf());
            }
            p = f.parent();
        }
    }
    // Deepest first; remove_dir fails on a folder that is not empty, which is kept.
    folders.sort_by_key(|f| std::cmp::Reverse(f.components().count()));
    for f in folders {
        let _ = std::fs::remove_dir(f);
    }
    let _ = std::fs::remove_dir(dir);
    removed
}

/// Removes what the install of `item` wrote (its list, then the list itself); any other file in
/// its folder stays, and so does the folder then. Returns how many files were removed.
pub fn uninstall(item: &Item, mods: &Path) -> Result<usize, InstallError> {
    let dir = folder_of(item, mods);
    let list = std::fs::read_to_string(dir.join(MANIFEST)).map_err(io)?;
    let listed: Vec<String> = list.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
    let mut all = listed.clone();
    all.push(MANIFEST.to_string());
    Ok(remove_listed(&dir, &all).saturating_sub(1).min(listed.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("oxiii-cut-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// An install writes its files, mod.toml and its list; uninstall removes exactly those and
    /// keeps a file the player added (and so the folders holding it). Negative controls: a
    /// folder already there is not written into; a list naming a path out of the folder removes
    /// nothing outside.
    #[test]
    fn install_list_and_uninstall() {
        let mods = temp("install");
        let files = vec![("maps/Bar01.unr".to_string(), b"map".to_vec()), ("models/megots.gltf".to_string(), b"{}".to_vec())];
        assert_eq!(installed(&BAR01, &mods), Installed::No);
        let dir = write_install(&BAR01, &mods, &files).unwrap();
        assert_eq!(installed(&BAR01, &mods), Installed::ByInstall);
        assert_eq!(std::fs::read_to_string(dir.join(MANIFEST)).unwrap(), "maps/Bar01.unr\nmodels/megots.gltf\nmod.toml\n");
        assert!(std::fs::read_to_string(dir.join("mod.toml")).unwrap().contains("[map.Bar01.select_level]"));
        assert_eq!(write_install(&BAR01, &mods, &files), Err(InstallError::FolderTaken(dir.clone())));
        std::fs::write(dir.join("maps").join("notes.txt"), b"mine").unwrap();
        assert_eq!(uninstall(&BAR01, &mods), Ok(3));
        assert!(dir.join("maps").join("notes.txt").is_file(), "a file the install did not write stays");
        assert!(!dir.join("maps").join("Bar01.unr").exists() && !dir.join("models").exists() && !dir.join(MANIFEST).exists());
        assert_eq!(installed(&BAR01, &mods), Installed::Otherwise);
        std::fs::remove_dir_all(&dir).unwrap();
        // A list naming paths out of the folder: they are not removed.
        let outside = mods.join("keep.txt");
        std::fs::write(&outside, b"keep").unwrap();
        let dir = write_install(&BAR01, &mods, &files).unwrap();
        std::fs::write(dir.join(MANIFEST), "../keep.txt\nC:/keep.txt\nmaps/Bar01.unr\n").unwrap();
        assert_eq!(uninstall(&BAR01, &mods), Ok(1));
        assert!(outside.is_file());
        let _ = std::fs::remove_dir_all(&mods);
    }

    /// Paths out of the item's folder are refused before anything is written.
    #[test]
    fn unsafe_paths_are_refused() {
        let mods = temp("unsafe");
        for bad in ["../x", "/x", "a/../../x", "C:\\x", ""] {
            assert!(matches!(write_install(&BAR01, &mods, &[(bad.to_string(), vec![1])]), Err(InstallError::Io(_))), "{bad}");
            assert_eq!(installed(&BAR01, &mods), Installed::No);
        }
        let _ = std::fs::remove_dir_all(&mods);
    }

    /// Writes a tiny ISO9660 image holding `files` (path in the root or one folder deep).
    fn iso(path: &Path, files: &[(&str, &[u8])]) {
        let mut img = vec![0u8; 18 * SECTOR as usize];
        let rec = |name: &str, extent: u32, size: u32, dir: bool| -> Vec<u8> {
            let n = name.as_bytes();
            let mut r = vec![0u8; 33 + n.len() + (n.len() + 1) % 2];
            r[0] = r.len() as u8;
            r[2..6].copy_from_slice(&extent.to_le_bytes());
            r[10..14].copy_from_slice(&size.to_le_bytes());
            r[25] = if dir { 2 } else { 0 };
            r[32] = n.len() as u8;
            r[33..33 + n.len()].copy_from_slice(n);
            r
        };
        // Folders: root at sector 18, then one sector per sub-folder, then the files.
        let mut folders: Vec<&str> = files.iter().filter_map(|(p, _)| p.split_once('/').map(|(d, _)| d)).collect();
        folders.dedup();
        let mut next = 19 + folders.len() as u32;
        let mut data_at = Vec::new();
        for (_, bytes) in files {
            data_at.push(next);
            next += (bytes.len() as u32).div_ceil(SECTOR as u32).max(1);
        }
        let mut sectors = vec![vec![0u8; SECTOR as usize]; next as usize - 18];
        let mut root: Vec<u8> = Vec::new();
        root.extend(rec("\0", 18, SECTOR as u32, true));
        root.extend(rec("\u{1}", 18, SECTOR as u32, true));
        for (k, d) in folders.iter().enumerate() {
            root.extend(rec(d, 19 + k as u32, SECTOR as u32, true));
            let mut sub: Vec<u8> = Vec::new();
            for (i, (p, bytes)) in files.iter().enumerate() {
                if let Some((fd, name)) = p.split_once('/') {
                    if fd == *d {
                        sub.extend(rec(&format!("{name};1"), data_at[i], bytes.len() as u32, false));
                    }
                }
            }
            sectors[1 + k][..sub.len()].copy_from_slice(&sub);
        }
        for (i, (p, bytes)) in files.iter().enumerate() {
            if !p.contains('/') {
                root.extend(rec(&format!("{p};1"), data_at[i], bytes.len() as u32, false));
            }
            let s = (data_at[i] - 18) as usize;
            for (c, chunk) in bytes.chunks(SECTOR as usize).enumerate() {
                sectors[s + c][..chunk.len()].copy_from_slice(chunk);
            }
        }
        sectors[0][..root.len()].copy_from_slice(&root);
        let pvd = &mut img[16 * SECTOR as usize..17 * SECTOR as usize];
        pvd[0] = 1;
        pvd[1..6].copy_from_slice(b"CD001");
        let r = rec("\0", 18, SECTOR as u32, true);
        pvd[156..156 + r.len()].copy_from_slice(&r);
        for s in sectors {
            img.extend(s);
        }
        std::fs::write(path, img).unwrap();
    }

    /// A UMOD archive holding `files`.
    fn umod(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut dir = vec![files.len() as u8];
        for (name, bytes) in files {
            let at = out.len() as u32;
            out.extend_from_slice(bytes);
            dir.push(name.len() as u8 + 1);
            dir.extend_from_slice(name.as_bytes());
            dir.push(0);
            dir.extend(at.to_le_bytes());
            dir.extend((bytes.len() as u32).to_le_bytes());
            dir.extend(0u32.to_le_bytes());
        }
        let dir_at = out.len() as u32;
        out.extend(dir);
        out.extend(UMOD_MAGIC.to_le_bytes());
        out.extend(dir_at.to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out
    }

    fn hex(b: &[u8]) -> String {
        Sha256::digest(b).iter().map(|x| format!("{x:02X}")).collect()
    }

    /// The disc reader finds the files in an ISO image (UMOD archive included) and in a disc's
    /// folder (also when a file of that folder, the folder above it or a folder holding only the
    /// image is chosen, or its files are given open), checks each file's SHA-256 and moves
    /// the progress to 1. Negative controls: a file changed on the disc is a wrong disc; a file
    /// that is not a disc image is refused.
    #[test]
    fn disc_image_and_folder() {
        let dir = temp("disc");
        let umd = umod(&[("Other\\x.u", b"other"), ("Maps\\Lvl.unr", b"level")]);
        let files: &'static [DiscFile] = Box::leak(Box::new([
            DiscFile { path: "Maps\\Lvl.unr", in_umd: true, sha256: Box::leak(hex(b"level").into_boxed_str()), out: Some("maps/Lvl.unr") },
            DiscFile { path: "SOUNDS/BANK.HX2", in_umd: false, sha256: Box::leak(hex(b"bank").into_boxed_str()), out: Some("maps/bank.hx2") },
        ]));
        let item: &'static Item = Box::leak(Box::new(Item { map: "Lvl", name: "Lvl", folder: "Lvl", umd: "GAME.UMD", files, meshes: &[], mod_toml: "" }));
        let image = dir.join("disc.iso");
        iso(&image, &[("GAME.UMD", &umd), ("SOUNDS/BANK.HX2", b"bank")]);
        let mut last = 0.0;
        let read = read_disc(item, &image, &mut |p| last = p).unwrap();
        assert_eq!(read.iter().map(|r| r.bytes.as_slice()).collect::<Vec<_>>(), [b"level".as_slice(), b"bank"]);
        assert_eq!(last, 1.0);
        // The same files in a folder, chosen by the folder or by one of its files.
        let folder = dir.join("drive");
        std::fs::create_dir_all(folder.join("sounds")).unwrap();
        std::fs::write(folder.join("game.umd"), &umd).unwrap();
        std::fs::write(folder.join("sounds").join("bank.hx2"), b"bank").unwrap();
        assert_eq!(read_disc(item, &folder, &mut |_| {}).unwrap().len(), 2);
        assert_eq!(read_disc(item, &folder.join("game.umd"), &mut |_| {}).unwrap().len(), 2);
        // The folder above the build's (dir holds drive, disc.iso and nothing else that is a
        // build: drive is taken), and a folder holding only the image.
        assert_eq!(read_disc(item, &dir, &mut |_| {}).unwrap().len(), 2);
        let images = dir.join("images");
        std::fs::create_dir_all(&images).unwrap();
        std::fs::copy(&image, images.join("XIII PS2 build.ISO")).unwrap();
        assert_eq!(read_disc(item, &images, &mut |_| {}).unwrap().len(), 2);
        // The build's files given open, as Android's folder picker gives them.
        assert_eq!(wanted_paths(item), ["GAME.UMD", "SOUNDS/BANK.HX2"]);
        let open = vec![("GAME.UMD".to_string(), File::open(folder.join("game.umd")).unwrap()), ("SOUNDS/BANK.HX2".to_string(), File::open(folder.join("sounds").join("bank.hx2")).unwrap())];
        assert_eq!(read_disc_files(item, open, &mut |_| {}).unwrap().len(), 2);
        // Negative controls: two images, or nothing of the build, in the folder; a build file
        // missing among those given open.
        std::fs::copy(&image, images.join("other.iso")).unwrap();
        assert_eq!(read_disc(item, &images, &mut |_| {}).err(), Some(InstallError::NotADisc));
        let empty = dir.join("empty");
        std::fs::create_dir_all(empty.join("sub")).unwrap();
        assert_eq!(read_disc(item, &empty, &mut |_| {}).err(), Some(InstallError::NotADisc));
        let open = vec![("GAME.UMD".to_string(), File::open(folder.join("game.umd")).unwrap())];
        assert_eq!(read_disc_files(item, open, &mut |_| {}).err(), Some(InstallError::WrongDisc));
        std::fs::write(folder.join("sounds").join("bank.hx2"), b"bank!").unwrap();
        assert_eq!(read_disc(item, &folder, &mut |_| {}).err(), Some(InstallError::WrongDisc));
        let not_disc = dir.join("notes.txt");
        std::fs::write(&not_disc, vec![7u8; 40000]).unwrap();
        assert_eq!(read_disc(item, &not_disc, &mut |_| {}).err(), Some(InstallError::NotADisc));
        // Given open (no path), such a file is no disc either.
        assert_eq!(read_disc_file(item, File::open(&not_disc).unwrap(), &mut |_| {}).err(), Some(InstallError::NotADisc));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Skipped without it.
    #[test]
    fn real_ps2_beta_disc() {
        let Some(path) = None::<std::ffi::OsString> else {
            eprintln!("skipped: needs the PS2 beta disc");
            return;
        };
        let read = read_disc(&BAR01, Path::new(&path), &mut |_| {}).unwrap();
        assert_eq!(read.len(), BAR01.files.len());
        // The same image given open, when it is an image; the folder's files given open (Android's
        // folder picker), and the folder above it, when it is a folder.
        let path = Path::new(&path);
        if path.is_file() {
            let open = read_disc_file(&BAR01, File::open(path).unwrap(), &mut |_| {}).unwrap();
            assert!(open.iter().zip(&read).all(|(a, b)| a.bytes == b.bytes));
        } else {
            // The build's folder: the one given, or the one in it (given the folder above).
            let build = match find_in(path, BAR01.umd) {
                Some(_) => path.to_path_buf(),
                None => std::fs::read_dir(path).unwrap().flatten().map(|e| e.path()).find(|p| find_in(p, BAR01.umd).is_some()).unwrap(),
            };
            let files = wanted_paths(&BAR01).into_iter().map(|w| (w.to_string(), File::open(folder_path(&build, w).unwrap()).unwrap())).collect();
            let open = read_disc_files(&BAR01, files, &mut |_| {}).unwrap();
            assert!(open.iter().zip(&read).all(|(a, b)| a.bytes == b.bytes));
            if let Some(above) = build.parent().filter(|p| std::fs::read_dir(p).map_or(0, |d| d.count()) == 1) {
                assert_eq!(read_disc(&BAR01, above, &mut |_| {}).unwrap().len(), read.len());
            }
        }
    }
}
