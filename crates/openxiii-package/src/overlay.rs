//! Files that stand in for the game's own, set once at startup by the mods build: the files of the
//! classic XIII mods of the Mods folder (raw packages, maps, sound banks laid out as in the game
//! folder), which take the place of the game's files of the same name or come in addition to
//! them, and the files a mod added to the game folder itself that the player turned off, which
//! are left out. The game folder is never written to.
//!
//! Without a call to [`set`] (no classic mod, nothing turned off, or a build without mods),
//! every lookup returns at once and the game reads its own files exactly as before.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

/// The replaced, added and hidden files of the game folder.
#[derive(Debug, Default, Clone)]
pub struct Overlay {
    /// The game folder, as [`normalize`] writes it.
    root: String,
    /// Game-relative path (lower case, "/" separators) -> file read instead.
    files: HashMap<String, PathBuf>,
    /// Game-relative paths (lower case, "/" separators) of the files left out.
    hidden: HashSet<String>,
}

/// `path` as one comparable string: absolute, "/" separators, lower case, "." and ".." parts
/// resolved without touching the disk, no "\\?\" prefix.
fn normalize(path: &Path) -> String {
    let abs = if path.is_absolute() { path.to_path_buf() } else { std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()) };
    let mut parts: Vec<String> = Vec::new();
    let mut prefix = String::new();
    for c in abs.components() {
        match c {
            Component::Prefix(p) => {
                let s = p.as_os_str().to_string_lossy().replace('\\', "/");
                prefix = s.trim_start_matches("//?/").trim_start_matches("//./").to_lowercase();
            }
            Component::RootDir | Component::CurDir => {}
            Component::ParentDir => {
                parts.pop();
            }
            Component::Normal(n) => parts.push(n.to_string_lossy().to_lowercase()),
        }
    }
    format!("{prefix}/{}", parts.join("/"))
}

/// A game-relative path as the overlay keys it: lower case, "/" separators, no "." part.
pub fn key(rel: &str) -> String {
    rel.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".").map(str::to_lowercase).collect::<Vec<_>>().join("/")
}

impl Overlay {
    /// The overlay of game folder `game`: `files` (game-relative path, file read instead) and
    /// `hidden` (game-relative paths left out). For the same path, the last of `files` wins.
    pub fn new(game: &Path, files: Vec<(String, PathBuf)>, hidden: Vec<String>) -> Overlay {
        Overlay { root: normalize(game), files: files.into_iter().map(|(r, p)| (key(&r), p)).collect(), hidden: hidden.iter().map(|r| key(r)).collect() }
    }

    /// Nothing replaced, added or hidden.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.hidden.is_empty()
    }

    /// The game-relative key of `path`, when it lies inside the game folder.
    fn rel_of(&self, path: &Path) -> Option<String> {
        let n = normalize(path);
        n.strip_prefix(&self.root)?.strip_prefix('/').map(str::to_string)
    }

    /// The file read instead of the game's file `path` (which may not exist: an added file).
    pub fn replacement(&self, path: &Path) -> Option<&PathBuf> {
        if self.files.is_empty() {
            return None;
        }
        self.files.get(&self.rel_of(path)?)
    }

    /// The game's file `path` is left out.
    pub fn is_hidden(&self, path: &Path) -> bool {
        !self.hidden.is_empty() && self.rel_of(path).is_some_and(|r| self.hidden.contains(&r))
    }

    /// The files read in the game folder's sub-folder `dir` (any depth) and the game path each
    /// stands for, in game-path order.
    pub fn files_under(&self, dir: &Path) -> Vec<(PathBuf, PathBuf)> {
        let Some(base) = self.rel_of(dir) else {
            // The game folder itself.
            if normalize(dir) != self.root {
                return Vec::new();
            }
            return self.sorted(|_| true);
        };
        let prefix = format!("{base}/");
        self.sorted(|r| r.starts_with(&prefix))
    }

    fn sorted(&self, keep: impl Fn(&str) -> bool) -> Vec<(PathBuf, PathBuf)> {
        let mut v: Vec<(&String, &PathBuf)> = self.files.iter().filter(|(r, _)| keep(r)).collect();
        v.sort();
        let root = PathBuf::from(&self.root);
        v.into_iter().map(|(r, p)| (root.join(r), p.clone())).collect()
    }

    /// The file to read for the game's file `path`: its replacement, or `path` itself; None when
    /// it is hidden.
    pub fn read_path(&self, path: PathBuf) -> Option<PathBuf> {
        if self.is_hidden(&path) {
            return None;
        }
        Some(self.replacement(&path).cloned().unwrap_or(path))
    }
}

static OVERLAY: OnceLock<Overlay> = OnceLock::new();

/// Sets the overlay of the game folder (once, at startup, before any game file is read; first
/// call wins). An empty overlay is not kept.
pub fn set(overlay: Overlay) {
    if !overlay.is_empty() {
        let _ = OVERLAY.set(overlay);
    }
}

/// The overlay, if one was set.
pub fn get() -> Option<&'static Overlay> {
    OVERLAY.get()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_inside_the_game_folder() {
        // Paths only: nothing is read.
        let tmp = std::env::temp_dir().join("oxiii-overlay-paths");
        let game = tmp.join("XIII");
        let mod_file = tmp.join("Mods").join("MyMod").join("MyPackage.u");
        let o = Overlay::new(&game, vec![("System\\MyPackage.u".into(), mod_file.clone())], vec!["Maps/Extra.unr".into()]);
        // Any case, any separator, ".." parts.
        assert_eq!(o.replacement(&game.join("system").join("mypackage.U")), Some(&mod_file));
        assert_eq!(o.replacement(&game.join("System").join("..").join("System").join("MyPackage.u")), Some(&mod_file));
        assert!(o.is_hidden(&game.join("MAPS").join("extra.unr")));
        // Negative controls: another file, another folder with the same layout.
        assert_eq!(o.replacement(&game.join("System").join("XIII.u")), None);
        assert_eq!(o.replacement(&tmp.join("Other").join("System").join("MyPackage.u")), None);
        assert!(!o.is_hidden(&game.join("Maps").join("Plage01.unr")));
        assert_eq!(o.read_path(game.join("Maps").join("Extra.unr")), None);
        assert_eq!(o.read_path(game.join("System").join("MyPackage.u")), Some(mod_file.clone()));
        assert_eq!(o.files_under(&game.join("System")), vec![(PathBuf::from(normalize(&game)).join("system/mypackage.u"), mod_file.clone())]);
        assert!(o.files_under(&game.join("Maps")).is_empty());
        assert_eq!(o.files_under(&game).len(), 1);
        assert!(Overlay::new(&game, Vec::new(), Vec::new()).is_empty());
    }
}
