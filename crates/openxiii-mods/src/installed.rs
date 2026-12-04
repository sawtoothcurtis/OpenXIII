//! Mods installed the classic way, straight into the XIII game folder: the game's files are
//! compared with the list of the original game's files (path, size, CRC-32; never contents,
//! `data/original-files.txt`). A file missing from the list was added by a mod; a listed file
//! whose size or CRC-32 differs was overwritten by one. Only the kinds of files the game reads
//! count ([`crate::classic::GAME_EXTENSIONS`]): logs, settings, saves and the programs are left
//! out.
//!
//! The changes are grouped for the Mods page: each added map (in Maps or MapsUser) with the added
//! files named after it, a known mod with its files, and everything else in one "Other changes"
//! entry. An entry made of added files only can be turned off: its files are left out of what the
//! game reads (openxiii_package::overlay), nothing is deleted. An entry with an overwritten file
//! is always on: the game's own file is gone.
//!
//! Telling an added file needs only its name and an overwritten one its size, so the startup
//! reads no file. The CRC-32s are worked out for the Mods page only, and kept in a cache by size
//! and modification time.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::classic::is_game_file;

/// Prefix of the lines of the list of mods turned off (crate::DISABLED_FILE) that name an entry
/// of the game folder. `*` cannot be in a Windows folder name, so no mod folder can take it.
pub const ENTRY_PREFIX: &str = "*xiii:";
/// Name of the "Other changes" entry (after [`ENTRY_PREFIX`]).
pub const OTHER: &str = "*other";

/// Folders of the game folder never searched (the game's own saves and cache, OpenXIII's Mods).
const SKIPPED_FOLDERS: &[&str] = &["save", "cache", "mods"];

/// Original files: path -> (size, CRC-32) of each known release.
fn original() -> &'static HashMap<String, Vec<(u64, u32)>> {
    static LIST: OnceLock<HashMap<String, Vec<(u64, u32)>>> = OnceLock::new();
    LIST.get_or_init(|| parse_list(include_str!("../data/original-files.txt")))
}

fn parse_list(text: &str) -> HashMap<String, Vec<(u64, u32)>> {
    let mut out: HashMap<String, Vec<(u64, u32)>> = HashMap::new();
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let mut it = line.split('\t');
        let (Some(rel), Some(size), Some(crc)) = (it.next(), it.next(), it.next()) else { continue };
        let (Ok(size), Ok(crc)) = (size.parse(), u32::from_str_radix(crc.trim(), 16)) else { continue };
        out.entry(rel.to_string()).or_default().push((size, crc));
    }
    out
}

/// A file of the game folder the game reads.
#[derive(Debug, Clone, PartialEq)]
pub struct GameFile {
    /// Game-relative path, lower case, "/" separators.
    pub rel: String,
    pub path: PathBuf,
    pub size: u64,
    /// Modification time, in nanoseconds since 1970 (0 when unknown).
    pub modified: u64,
}

/// The files of the game folder `game` the game reads, in path order.
pub fn scan_game(game: &Path) -> Vec<GameFile> {
    let mut out = Vec::new();
    scan(game, "", &mut out);
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    out
}

fn scan(dir: &Path, rel: &str, out: &mut Vec<GameFile>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.filter_map(Result::ok) {
        let name = e.file_name().to_string_lossy().to_lowercase();
        let child = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
        let Ok(meta) = e.metadata() else { continue };
        if meta.is_dir() {
            if !(rel.is_empty() && SKIPPED_FOLDERS.contains(&name.as_str())) {
                scan(&e.path(), &child, out);
            }
        } else if is_game_file(&name) {
            let modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64);
            out.push(GameFile { rel: child, path: e.path(), size: meta.len(), modified });
        }
    }
}

/// The game's files by file name (lower case) -> their game paths: where a classic mod's flat
/// file goes (crate::classic::target).
pub fn names_index(files: &[GameFile]) -> HashMap<String, Vec<String>> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for f in files {
        out.entry(f.rel.rsplit('/').next().unwrap_or(&f.rel).to_string()).or_default().push(f.rel.clone());
    }
    out
}

/// How a file of the game folder differs from the original game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Not a file of the original game.
    Added,
    /// A file of the original game with other contents.
    Overwritten,
}

/// The changed files among `files`. `crc` gives the CRC-32 of a file whose size is one of the
/// original's (None: not worked out; the file then counts as the original's).
fn changes(files: &[GameFile], list: &HashMap<String, Vec<(u64, u32)>>, crc: &mut dyn FnMut(&GameFile) -> Option<u32>) -> Vec<(usize, Change)> {
    let mut out = Vec::new();
    for (i, f) in files.iter().enumerate() {
        match list.get(&f.rel) {
            None => out.push((i, Change::Added)),
            Some(known) if !known.iter().any(|(s, _)| *s == f.size) => out.push((i, Change::Overwritten)),
            Some(known) => {
                if let Some(c) = crc(f) {
                    if !known.iter().any(|&(s, k)| s == f.size && k == c) {
                        out.push((i, Change::Overwritten));
                    }
                }
            }
        }
    }
    out
}

/// A group of changed files of the game folder, as the Mods page lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Its line in the list of mods turned off ([`ENTRY_PREFIX`] and its name).
    pub id: String,
    /// The map or mod name ([`OTHER`] for the other changes).
    pub name: String,
    /// Game paths of its added files.
    pub added: Vec<String>,
    /// Game paths of its overwritten files.
    pub overwritten: Vec<String>,
}

impl Entry {
    /// Overwritten files cannot be left out: the entry is always on.
    pub fn always_on(&self) -> bool {
        !self.overwritten.is_empty()
    }

    /// The "Other changes" entry.
    pub fn is_other(&self) -> bool {
        self.name == OTHER
    }

    /// All its files, in path order.
    pub fn files(&self) -> Vec<String> {
        let mut v: Vec<String> = self.added.iter().chain(&self.overwritten).cloned().collect();
        v.sort();
        v
    }
}

fn file_name(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

fn stem(rel: &str) -> &str {
    let n = file_name(rel);
    n.rsplit_once('.').map_or(n, |(s, _)| s)
}

/// The changed files grouped: each added map with the files named after it
/// (same name, or a name that starts with the map's when it has 4 letters or more:
/// "MyMapVoices.uax"), then the other changes. Entries sorted by name, "Other changes" last.
fn group(files: &[GameFile], changed: &[(usize, Change)]) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut taken = vec![false; changed.len()];
    let add = |entries: &mut Vec<Entry>, name: &str, rel: &str, change: Change| {
        let i = match entries.iter().position(|e| e.name.eq_ignore_ascii_case(name)) {
            Some(i) => i,
            None => {
                entries.push(Entry { id: format!("{ENTRY_PREFIX}{name}"), name: name.to_string(), added: Vec::new(), overwritten: Vec::new() });
                entries.len() - 1
            }
        };
        match change {
            Change::Added => entries[i].added.push(rel.to_string()),
            Change::Overwritten => entries[i].overwritten.push(rel.to_string()),
        }
    };
    // Added maps.
    let maps: Vec<String> = changed
        .iter()
        .enumerate()
        .filter(|(k, (i, c))| !taken[*k] && *c == Change::Added && is_map_path(&files[*i].rel))
        .map(|(_, (i, _))| stem(&files[*i].rel).to_string())
        .collect();
    let mut map_names: Vec<String> = Vec::new();
    for m in maps {
        if !map_names.contains(&m) {
            map_names.push(m);
        }
    }
    // Real case of each map's name, from its file.
    let shown = |m: &str| files.iter().filter(|f| f.rel.ends_with(".unr") && stem(&f.rel) == m).find_map(|f| f.path.file_stem().map(|s| s.to_string_lossy().into_owned())).unwrap_or_else(|| m.to_string());
    for (k, &(i, change)) in changed.iter().enumerate() {
        if taken[k] {
            continue;
        }
        let s = stem(&files[i].rel);
        // The longest map name that names this file.
        let owner = map_names.iter().filter(|m| s == m.as_str() || (m.len() >= 4 && s.starts_with(m.as_str()))).max_by_key(|m| m.len());
        if let Some(m) = owner {
            if change == Change::Added || s == m.as_str() {
                add(&mut entries, &shown(m), &files[i].rel, change);
                taken[k] = true;
            }
        }
    }
    entries.sort_by_key(|e| e.name.to_lowercase());
    for (k, &(i, change)) in changed.iter().enumerate() {
        if !taken[k] {
            add(&mut entries, OTHER, &files[i].rel, change);
        }
    }
    for e in &mut entries {
        e.added.sort();
        e.overwritten.sort();
    }
    entries
}

/// The entries of game folder files `files` told by name and size only (no file read): what the
/// startup needs to leave out the entries turned off. The game paths `owned` (the files of the
/// classic mods of the Mods folder) belong to those mods and are in no entry: a mod copied both
/// in the Mods folder and in the game folder is one mod.
pub fn quick_entries(files: &[GameFile], owned: &[String]) -> Vec<Entry> {
    let changed = changes(files, original(), &mut |_| None);
    group(files, &without(files, changed, owned))
}

/// `changed` without the files of game paths `owned`.
fn without(files: &[GameFile], changed: Vec<(usize, Change)>, owned: &[String]) -> Vec<(usize, Change)> {
    changed.into_iter().filter(|(i, _)| !owned.contains(&files[*i].rel)).collect()
}

/// The entries of `entries` that are classic mods of the Mods folder copied in the game folder
/// too: an entry named as one of the folder names `classic` goes to that mod (one mod, one row).
/// Returns the other entries and, for each classic mod met, the entries it took.
pub fn merge_into_classic(entries: Vec<Entry>, classic: &[String]) -> (Vec<Entry>, Vec<(String, Entry)>) {
    let mut rest = Vec::new();
    let mut merged = Vec::new();
    for e in entries {
        match classic.iter().find(|c| !e.is_other() && c.eq_ignore_ascii_case(&e.name)) {
            Some(c) => merged.push((c.clone(), e)),
            None => rest.push(e),
        }
    }
    (rest, merged)
}

/// Game path `rel` (lower case, "/" separators) is a map the game reads: a `.unr` file right in
/// `Maps` or `MapsUser` (the game does not look in their sub-folders).
pub fn is_map_path(rel: &str) -> bool {
    rel.ends_with(".unr") && ["maps/", "mapsuser/"].iter().any(|d| rel.strip_prefix(d).is_some_and(|n| !n.contains('/')))
}

/// Game path `rel` (lower case, "/" separators) is a file of the original game.
pub fn is_original(rel: &str) -> bool {
    original().contains_key(rel)
}

/// The game paths of the added files of the entries of `entries` turned off in `disabled` (the
/// list of mods turned off): left out of what the game reads. The overwritten files stay.
pub fn hidden_files(entries: &[Entry], disabled: &[String]) -> Vec<String> {
    entries.iter().filter(|e| crate::is_disabled(disabled, &e.id)).flat_map(|e| e.added.iter().cloned()).collect()
}

/// CRC-32 of the file at `path`.
fn crc32_of(path: &Path) -> Option<u32> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = crc32fast::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(h.finalize())
}

/// Name of the CRC-32 cache file in OpenXIII's own folder.
pub const CACHE_FILE: &str = "game-files-crc.txt";

/// The entries of game folder `game`, every file of the original's size checked by its CRC-32
/// (the Mods page). The CRC-32s are kept in `cache` (a file of OpenXIII's own folder), by game
/// path, size and modification time, so that only new or changed files are read again.
pub fn full_entries(game: &Path, cache: Option<&Path>, owned: &[String]) -> Vec<Entry> {
    let files = scan_game(game);
    let mut known: HashMap<(String, u64, u64), u32> = HashMap::new();
    if let Some(text) = cache.and_then(|c| std::fs::read_to_string(c).ok()) {
        for line in text.lines() {
            let p: Vec<&str> = line.split('\t').collect();
            if let [rel, size, modified, crc] = p[..] {
                if let (Ok(s), Ok(m), Ok(c)) = (size.parse(), modified.parse(), u32::from_str_radix(crc, 16)) {
                    known.insert((rel.to_string(), s, m), c);
                }
            }
        }
    }
    let mut seen: Vec<(String, u64, u64, u32)> = Vec::new();
    let changed = changes(&files, original(), &mut |f| {
        let key = (f.rel.clone(), f.size, f.modified);
        let c = known.get(&key).copied().or_else(|| crc32_of(&f.path))?;
        seen.push((key.0, key.1, key.2, c));
        Some(c)
    });
    if let Some(cache) = cache {
        let mut text = String::new();
        for (rel, s, m, c) in &seen {
            text.push_str(&format!("{rel}\t{s}\t{m}\t{c:08x}\n"));
        }
        if seen.len() != known.len() || seen.iter().any(|(r, s, m, c)| known.get(&(r.clone(), *s, *m)) != Some(c)) {
            if let Some(dir) = cache.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(cache, text);
        }
    }
    group(&files, &without(&files, changed, owned))
}

/// What the startup found in the game folder (the Mods page compares with it).
#[derive(Debug, Clone, Default)]
pub struct AtStart {
    pub game: PathBuf,
    /// The game folder entries.
    pub entries: Vec<Entry>,
    /// Game paths of the files of the classic mods (on or off), which no entry lists.
    pub owned: Vec<String>,
    /// The classic mods also found in the game folder, with the game paths of their files added
    /// there: their box turns both copies on or off.
    pub copies: Vec<(String, Vec<String>)>,
}

static AT_START: OnceLock<AtStart> = OnceLock::new();

/// Records what the startup found in the game folder (first call wins).
pub fn set_at_start(state: AtStart) {
    let _ = AT_START.set(state);
}

/// What the startup found in the game folder, if the mods were read then.
pub fn at_start() -> Option<&'static AtStart> {
    AT_START.get()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gf(rel: &str, size: u64) -> GameFile {
        GameFile { rel: rel.into(), path: PathBuf::from(rel), size, modified: 0 }
    }

    const LIST: &str = "# header\nmaps/plage01.unr\t100\t0000000a\nsystem/xiii.u\t50\t0000000b\nsystem/xiii.u\t60\t0000000c\nsounds/pc/plage01.hxc\t70\t0000000d\n";

    #[test]
    fn added_and_overwritten_files() {
        let list = parse_list(LIST);
        let files = vec![
            gf("maps/plage01.unr", 100),
            gf("system/xiii.u", 60),
            gf("sounds/pc/plage01.hxc", 70),
            gf("maps/mymap.unr", 5),
            gf("mapsuser/dm_mine.unr", 6),
            gf("sounds/pc/dm_mine.hxc", 7),
            gf("sounds/mymapvoices.uax", 8),
            gf("system/mypackage.u", 9),
            gf("texturespc/hd.utx", 10),
            gf("maps/basesp/plage01.unr", 11),
        ];
        // Same sizes, the CRC-32 of the map differs.
        let crc = |f: &GameFile| match f.rel.as_str() {
            "maps/plage01.unr" => Some(0xff),
            "system/xiii.u" => Some(0x0c),
            _ => Some(0x0d),
        };
        let changed = changes(&files, &list, &mut |f| crc(f));
        assert_eq!(changed, vec![(0, Change::Overwritten), (3, Change::Added), (4, Change::Added), (5, Change::Added), (6, Change::Added), (7, Change::Added), (8, Change::Added), (9, Change::Added)]);
        let e = group(&files, &changed);
        let names: Vec<&str> = e.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["dm_mine", "mymap", OTHER]);
        assert_eq!(e[0].added, ["mapsuser/dm_mine.unr", "sounds/pc/dm_mine.hxc"]);
        assert_eq!(e[1].added, ["maps/mymap.unr", "sounds/mymapvoices.uax"]);
        // A map in a sub-folder of Maps (never read by the game) is not a map of its own.
        assert_eq!((e[2].added.clone(), e[2].overwritten.clone()), (vec!["maps/basesp/plage01.unr".to_string(), "system/mypackage.u".to_string(), "texturespc/hd.utx".to_string()], vec!["maps/plage01.unr".to_string()]));
        assert!(is_map_path("maps/mymap.unr") && is_map_path("mapsuser/dm_mine.unr") && !is_map_path("maps/basesp/plage01.unr") && !is_map_path("maps/mymap.hxc"));
        assert!(!e[1].always_on() && e[2].always_on());
        // Without the CRC-32s: the overwritten map of the same size is not seen, the rest is.
        let quick = group(&files, &changes(&files, &list, &mut |_| None));
        assert_eq!(quick[2].overwritten, Vec::<String>::new());
        assert_eq!(quick[1], e[1]);
        // Turned off: only added files are left out.
        let off = vec![format!("{ENTRY_PREFIX}mymap"), format!("{ENTRY_PREFIX}{OTHER}")];
        assert_eq!(hidden_files(&e, &off), ["maps/mymap.unr", "sounds/mymapvoices.uax", "maps/basesp/plage01.unr", "system/mypackage.u", "texturespc/hd.utx"]);
        // Negative control: the original game, nothing changed.
        let clean = vec![gf("maps/plage01.unr", 100), gf("system/xiii.u", 50)];
        assert!(changes(&clean, &list, &mut |f| if f.rel == "system/xiii.u" { Some(0x0b) } else { Some(0x0a) }).is_empty());
    }

    /// A game folder entry named as a classic mod of the Mods folder is that mod (one row);
    /// negative control: another name, and the other changes, stay entries.
    #[test]
    fn a_classic_mod_copied_in_the_game_folder_is_one_mod() {
        let e = |name: &str| Entry { id: format!("{ENTRY_PREFIX}{name}"), name: name.into(), added: vec![format!("maps/{name}.unr")], overwritten: Vec::new() };
        let (rest, merged) = merge_into_classic(vec![e("MyMap"), e("DM_Mine"), e(OTHER)], &["mymap".to_string(), OTHER.to_string()]);
        assert_eq!(rest.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["DM_Mine", OTHER]);
        assert_eq!(merged.len(), 1);
        assert_eq!((merged[0].0.as_str(), merged[0].1.name.as_str()), ("mymap", "MyMap"));
    }

    #[test]
    fn a_game_folder_on_disk() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        for (rel, data) in [("System/XIII.ini", "x"), ("System/XIII.log", "x"), ("Save/Slot.sav", "x"), ("Maps/Plage01.unr", "map"), ("MapsUser/MyMap.unr", "mine")] {
            let p = game.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, data).unwrap();
        }
        let files = scan_game(game);
        assert_eq!(files.iter().map(|f| f.rel.as_str()).collect::<Vec<_>>(), ["maps/plage01.unr", "mapsuser/mymap.unr"]);
        // The shipped list: Plage01 of 3 bytes is overwritten, MyMap added.
        let cache = tmp.path().join("cache").join(CACHE_FILE);
        let e = full_entries(game, Some(&cache), &[]);
        assert_eq!(e.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["MyMap", OTHER]);
        assert_eq!(e[1].overwritten, ["maps/plage01.unr"]);
        assert_eq!(quick_entries(&files, &[]), e);
        // The same map in a classic mod: no entry of its own.
        let owned = vec!["mapsuser/mymap.unr".to_string()];
        assert_eq!(full_entries(game, Some(&cache), &owned).iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), [OTHER]);
        assert_eq!(quick_entries(&files, &owned).len(), 1);
        assert!(is_original("maps/plage01.unr") && !is_original("mapsuser/mymap.unr"));
        assert!(original().len() > 500, "the list of the original files is shipped");
    }
}
