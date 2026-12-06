//! Classic XIII mods: a folder of the Mods folder without `mod.toml` that holds the game's own
//! kinds of files (packages `.u`, `.utx`, `.usx`, `.uax`, `.ukx`, `.umx`, maps `.unr`, texts
//! `.int` and its translations, sound banks `.hxc` / `.hsc`, videos `.bik`), as a mod made for
//! the original game ships them: laid out like the game folder (`System\`, `Maps\`,
//! `Sounds\PC\`…) or all in one folder. Turned on, its files are read instead of the game's
//! files of the same name, or in addition to them (openxiii_package::overlay); the game folder is
//! never written to.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::Conflict;

/// Extensions of the files the game reads that a mod may bring or replace (lower case).
pub const GAME_EXTENSIONS: &[&str] = &["u", "utx", "usx", "uax", "ukx", "umx", "unr", "int", "frt", "det", "itt", "est", "hxc", "hsc", "bik"];

/// File `name` is one the game reads (by its extension).
pub fn is_game_file(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| GAME_EXTENSIONS.iter().any(|g| g.eq_ignore_ascii_case(e)))
}

/// Folders of the game folder a classic mod mirrors (lower case).
const GAME_FOLDERS: &[&str] = &["system", "maps", "mapsuser", "sounds", "textures", "texturespc", "staticmeshes", "animations", "music", "video", "server"];

/// A classic mod of the Mods folder.
#[derive(Debug, Clone, PartialEq)]
pub struct ClassicMod {
    /// Name of its folder (its name on the Mods page).
    pub folder_name: String,
    pub folder: PathBuf,
    /// Its game files, in path order.
    pub files: Vec<ClassicFile>,
}

impl ClassicMod {
    /// What the game says about it on the network: its folder name, "classic" as its version,
    /// and the fingerprint of its files (as for a mod with a mod.toml).
    pub fn id(&self) -> crate::ModId {
        let mut files = Vec::new();
        crate::collect_files(&self.folder, &self.folder, &mut files);
        files.sort();
        let mut h = crate::Fnv::new(0);
        for (rel, path) in files {
            h.write(rel.as_bytes());
            h.write(&[0]);
            h.write(&std::fs::read(&path).unwrap_or_default());
            h.write(&[0]);
        }
        crate::ModId { name: self.folder_name.clone(), version: "classic".into(), fingerprint: format!("{:016X}", h.finish()) }
    }
}

/// A game file of a classic mod.
#[derive(Debug, Clone, PartialEq)]
pub struct ClassicFile {
    /// Path inside the mod's game folder ("System/MyPackage.u", or "MyPackage.u" when flat).
    pub rel: String,
    pub path: PathBuf,
}

/// Game files under `dir` ("/" separators, relative to `root`), in path order.
fn game_files(root: &Path, dir: &Path, out: &mut Vec<ClassicFile>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.filter_map(Result::ok) {
        let path = e.path();
        if path.is_dir() {
            game_files(root, &path, out);
        } else if is_game_file(&e.file_name().to_string_lossy()) {
            if let Ok(rel) = path.strip_prefix(root) {
                let rel = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
                out.push(ClassicFile { rel, path });
            }
        }
    }
}

/// The classic mod in folder `dir` (named `folder_name`), if it holds game files. A folder that
/// only wraps the mod (one sub-folder, no file of the game beside it: "MyMod\XIII\System\…") is
/// looked through.
pub fn read(folder_name: &str, dir: &Path) -> Option<ClassicMod> {
    let mut root = dir.to_path_buf();
    for _ in 0..4 {
        let entries: Vec<PathBuf> = std::fs::read_dir(&root).ok()?.filter_map(Result::ok).map(|e| e.path()).collect();
        let subdirs: Vec<&PathBuf> = entries.iter().filter(|p| p.is_dir()).collect();
        let has_files = entries.iter().any(|p| p.is_file() && p.file_name().is_some_and(|n| is_game_file(&n.to_string_lossy())));
        let known = subdirs.iter().any(|d| d.file_name().is_some_and(|n| GAME_FOLDERS.contains(&n.to_string_lossy().to_lowercase().as_str())));
        if has_files || known || subdirs.len() != 1 {
            break;
        }
        root = subdirs[0].clone();
    }
    let mut files = Vec::new();
    game_files(&root, &root, &mut files);
    if files.is_empty() {
        return None;
    }
    files.sort_by(|a, b| a.rel.to_lowercase().cmp(&b.rel.to_lowercase()));
    Some(ClassicMod { folder_name: folder_name.to_string(), folder: dir.to_path_buf(), files })
}

/// Game folder where a file of extension `ext` goes when the mod does not say (flat mod) and the
/// game has no file of its name.
fn default_folder(ext: &str) -> &'static str {
    match ext {
        "unr" => "maps",
        "utx" => "texturespc",
        "usx" => "staticmeshes",
        "uax" => "sounds",
        "ukx" => "animations",
        "umx" => "music",
        "hxc" | "hsc" => "sounds/pc",
        "bik" => "video",
        _ => "system",
    }
}

/// The game path (lower case, "/" separators) of mod file `rel`. `game_names` lists the game's
/// files by file name (lower case) -> their game paths. A file of a game folder layout keeps its
/// path ("Textures" being the game's "TexturesPC"), unless the game has the file under that name
/// in one other, deeper place only ("System/XIDInterf.u" for the game's "System/PC/XIDInterf.u");
/// a file the mod puts in a sub-folder the game does not have ("Maps/BaseSP/Banque01.unr", copies
/// the game never reads) keeps its path. A flat file takes the place of the game's file of the
/// same name, or goes to the folder of its kind.
pub fn target(rel: &str, game_names: &HashMap<String, Vec<String>>) -> String {
    let parts: Vec<String> = rel.split(['/', '\\']).filter(|p| !p.is_empty()).map(str::to_lowercase).collect();
    let name = parts.last().cloned().unwrap_or_default();
    let same_name = game_names.get(&name).map(Vec::as_slice).unwrap_or_default();
    if parts.len() >= 2 && GAME_FOLDERS.contains(&parts[0].as_str()) {
        let mut mirrored = parts.clone();
        if mirrored[0] == "textures" {
            mirrored[0] = "texturespc".into();
        }
        let mirrored = mirrored.join("/");
        let depth = |p: &str| p.matches('/').count();
        if same_name.len() == 1 && same_name[0] != mirrored && depth(&same_name[0]) >= depth(&mirrored) {
            return same_name[0].clone();
        }
        return mirrored;
    }
    if let Some(first) = same_name.iter().min() {
        return first.clone();
    }
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    format!("{}/{name}", default_folder(ext))
}

/// The game files of classic mods `mods` (loaded in this order): game path -> mod file. When two
/// mods bring the same game file the later one wins and a conflict says so.
pub fn overlay_files(mods: &[ClassicMod], game_names: &HashMap<String, Vec<String>>) -> (Vec<(String, PathBuf)>, Vec<Conflict>) {
    let mut out: Vec<(String, PathBuf, &str)> = Vec::new();
    let mut conflicts = Vec::new();
    for m in mods {
        for f in &m.files {
            let t = target(&f.rel, game_names);
            if let Some(i) = out.iter().position(|(o, _, _)| *o == t) {
                Conflict::note(&mut conflicts, out[i].2, &m.folder_name, format!("file {t}"));
                out.remove(i);
            }
            out.push((t, f.path.clone(), &m.folder_name));
        }
    }
    (out.into_iter().map(|(t, p, _)| (t, p)).collect(), conflicts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn names(paths: &[&str]) -> HashMap<String, Vec<String>> {
        let mut m: HashMap<String, Vec<String>> = HashMap::new();
        for p in paths {
            m.entry(p.rsplit('/').next().unwrap().to_string()).or_default().push(p.to_string());
        }
        m
    }

    #[test]
    fn where_the_files_go() {
        let game = names(&["system/xiii.u", "system/pc/xidinterf.u", "texturespc/xiiimenu.utx", "maps/plage01.unr", "sounds/pc/plage01.hxc"]);
        // Game layout.
        assert_eq!(target("System/MyPackage.u", &game), "system/mypackage.u");
        assert_eq!(target("Maps/MyMap.unr", &game), "maps/mymap.unr");
        assert_eq!(target("Sounds/PC/MyMap.hxc", &game), "sounds/pc/mymap.hxc");
        assert_eq!(target("Textures/Poster.utx", &game), "texturespc/poster.utx");
        // The game's only file of that name, elsewhere.
        assert_eq!(target("System/XIDInterf.u", &game), "system/pc/xidinterf.u");
        assert_eq!(target("Textures/XIIIMenu.utx", &game), "texturespc/xiiimenu.utx");
        // Flat: the game's file of that name, else the folder of its kind.
        assert_eq!(target("plage01.unr", &game), "maps/plage01.unr");
        assert_eq!(target("XIII.u", &game), "system/xiii.u");
        assert_eq!(target("MyMap.hxc", &game), "sounds/pc/mymap.hxc");
        assert_eq!(target("MyMapVoices.uax", &game), "sounds/mymapvoices.uax");
        assert_eq!(target("MyMap.int", &game), "system/mymap.int");
        // A sub-folder the game does not have, under a game folder: kept (not the game's map).
        assert_eq!(target("Maps/BaseSP/Plage01.unr", &game), "maps/basesp/plage01.unr");
        // A folder the game does not have: read as flat.
        assert_eq!(target("Extras/XIII.u", &game), "system/xiii.u");
    }

    #[test]
    fn a_folder_of_game_files_is_a_classic_mod() {
        let tmp = tempfile::tempdir().unwrap();
        let m = tmp.path().join("MyMap");
        fs::create_dir_all(m.join("Maps")).unwrap();
        fs::create_dir_all(m.join("Sounds").join("PC")).unwrap();
        fs::write(m.join("Maps").join("MyMap.unr"), b"map").unwrap();
        fs::write(m.join("Sounds").join("PC").join("MyMap.hxc"), b"bank").unwrap();
        fs::write(m.join("README.txt"), b"how to install").unwrap();
        let c = read("MyMap", &m).unwrap();
        assert_eq!(c.files.iter().map(|f| f.rel.as_str()).collect::<Vec<_>>(), ["Maps/MyMap.unr", "Sounds/PC/MyMap.hxc"]);
        // A wrapping folder is looked through.
        let w = tmp.path().join("Wrapped");
        fs::create_dir_all(w.join("XIII").join("System")).unwrap();
        fs::write(w.join("XIII").join("System").join("MyPackage.u"), b"u").unwrap();
        assert_eq!(read("Wrapped", &w).unwrap().files[0].rel, "System/MyPackage.u");
        // Negative control: no game file, no mod.
        let n = tmp.path().join("Notes");
        fs::create_dir_all(n.join("sub")).unwrap();
        fs::write(n.join("sub").join("readme.txt"), b"text").unwrap();
        assert_eq!(read("Notes", &n), None);
    }

    #[test]
    fn the_later_mod_wins() {
        let file = |rel: &str, p: &str| ClassicFile { rel: rel.into(), path: PathBuf::from(p) };
        let a = ClassicMod { folder_name: "A".into(), folder: "A".into(), files: vec![file("System/X.u", "a/x"), file("Maps/M.unr", "a/m")] };
        let b = ClassicMod { folder_name: "B".into(), folder: "B".into(), files: vec![file("X.u", "b/x")] };
        let (files, conflicts) = overlay_files(&[a, b], &names(&["system/x.u"]));
        assert_eq!(files, vec![("maps/m.unr".to_string(), PathBuf::from("a/m")), ("system/x.u".to_string(), PathBuf::from("b/x"))]);
        assert_eq!(conflicts.len(), 1);
        assert_eq!((conflicts[0].first.as_str(), conflicts[0].second.as_str(), conflicts[0].what.as_str()), ("A", "B", "file system/x.u"));
    }
}
