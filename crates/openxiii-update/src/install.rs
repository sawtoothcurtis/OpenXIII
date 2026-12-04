//! Putting a new version's files in place of the old ones, all or nothing: every file of the new
//! tree is moved into the install folder, the file it replaces (if any) first moved aside. On any
//! error every move is undone in reverse order, so the old version stays exactly as it was. Files the
//! new version does not have (the player's own mods, for example) are never touched.

use std::io;
use std::path::{Path, PathBuf};

/// Inside the install folder: the new version, unpacked (same drive, so moves are renames).
pub const NEW_DIR: &str = ".openxiii-update-new";
/// Inside the install folder: the files the new version replaced, until it is in place.
pub const OLD_DIR: &str = ".openxiii-update-old";

/// Relative paths of every file under `root`, sorted. Links (symbolic links, junctions) are refused.
pub fn files_under(root: &Path) -> io::Result<Vec<PathBuf>> {
    fn walk(root: &Path, rel: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
        for entry in std::fs::read_dir(root.join(rel))? {
            let entry = entry?;
            let rel = rel.join(entry.file_name());
            let kind = std::fs::symlink_metadata(root.join(&rel))?.file_type();
            if kind.is_symlink() {
                return Err(io::Error::new(io::ErrorKind::InvalidData, format!("link in the new version: {}", rel.display())));
            } else if kind.is_dir() {
                walk(root, &rel, out)?;
            } else {
                out.push(rel);
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(root, Path::new(""), &mut out)?;
    out.sort();
    Ok(out)
}

/// The file is in use for a moment (Windows: sharing or lock violation, access denied), as when an
/// antivirus or the search indexer reads a file that was just written.
fn busy(e: &io::Error) -> bool {
    cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32 | 33))
}

/// Renames `from` to `to`, trying again while the file is busy, for `patience` at most (waits
/// growing from 50 ms to 1 s between tries).
pub fn rename_patiently(from: &Path, to: &Path, patience: std::time::Duration) -> io::Result<()> {
    let start = std::time::Instant::now();
    let mut wait = std::time::Duration::from_millis(50);
    loop {
        match std::fs::rename(from, to) {
            Err(e) if busy(&e) && start.elapsed() + wait <= patience => {
                std::thread::sleep(wait);
                wait = (wait * 2).min(std::time::Duration::from_secs(1));
            }
            r => return r,
        }
    }
}

enum Step {
    /// A folder the new version needed, created in the install folder.
    Created(PathBuf),
    /// The old file at this relative path, moved into `old`.
    Saved(PathBuf),
    /// The new file at this relative path, moved from `new` into the install folder.
    Placed(PathBuf),
}

/// Moves every file of `new` into `install`; a file it replaces is first moved into `old`. `mv` does
/// each of these moves (a rename; tests make it fail). On error, everything is put back as it was and
/// the error says why. Returns the number of files installed.
pub fn install_tree(new: &Path, install: &Path, old: &Path, mv: &mut dyn FnMut(&Path, &Path) -> io::Result<()>) -> Result<usize, String> {
    let files = files_under(new).map_err(|e| format!("the new version could not be read: {e}"))?;
    let mut done = Vec::new();
    let result = (|| -> Result<(), String> {
        for rel in &files {
            let target = install.join(rel);
            for dir in folders_to_create(install, rel) {
                std::fs::create_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                done.push(Step::Created(dir));
            }
            match std::fs::symlink_metadata(&target) {
                Ok(m) if m.is_file() => {
                    let saved = old.join(rel);
                    if let Some(parent) = saved.parent() {
                        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
                    }
                    mv(&target, &saved).map_err(|e| format!("{} could not be replaced: {e}", rel.display()))?;
                    done.push(Step::Saved(rel.clone()));
                }
                Ok(_) => return Err(format!("{} is a folder or a link in the install folder", rel.display())),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("{}: {e}", rel.display())),
            }
            mv(&new.join(rel), &target).map_err(|e| format!("{} could not be installed: {e}", rel.display()))?;
            done.push(Step::Placed(rel.clone()));
        }
        Ok(())
    })();
    match result {
        Ok(()) => Ok(files.len()),
        Err(e) => {
            let not_restored = undo(done, new, install, old);
            Err(if not_restored.is_empty() { e } else { format!("{e}; could not be restored: {}", not_restored.join(", ")) })
        }
    }
}

/// The folders between `install` and the file `rel` that do not exist yet, outermost first.
fn folders_to_create(install: &Path, rel: &Path) -> Vec<PathBuf> {
    let mut missing: Vec<PathBuf> = rel.parent().into_iter().flat_map(Path::ancestors).filter(|a| !a.as_os_str().is_empty()).map(|a| install.join(a)).take_while(|a| !a.exists()).collect();
    missing.reverse();
    missing
}

const UNDO_PATIENCE: std::time::Duration = std::time::Duration::from_secs(15);

/// Undoes `done` from the last step to the first. Returns what could not be put back.
fn undo(done: Vec<Step>, new: &Path, install: &Path, old: &Path) -> Vec<String> {
    let mut failed = Vec::new();
    for step in done.into_iter().rev() {
        let r = match &step {
            Step::Placed(rel) => rename_patiently(&install.join(rel), &new.join(rel), UNDO_PATIENCE),
            Step::Saved(rel) => rename_patiently(&old.join(rel), &install.join(rel), UNDO_PATIENCE),
            Step::Created(dir) => std::fs::remove_dir(dir),
        };
        if let Err(e) = r {
            failed.push(match step {
                Step::Placed(rel) | Step::Saved(rel) => format!("{} ({e})", rel.display()),
                Step::Created(dir) => format!("{} ({e})", dir.display()),
            });
        }
    }
    failed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn put(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    /// Every folder and file of `root` with its bytes, the update's own folders left out.
    fn snapshot(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
        fn walk(root: &Path, rel: &Path, out: &mut BTreeMap<PathBuf, Option<Vec<u8>>>) {
            for e in std::fs::read_dir(root.join(rel)).unwrap() {
                let e = e.unwrap();
                let name = e.file_name();
                if rel.as_os_str().is_empty() && (name == NEW_DIR || name == OLD_DIR) {
                    continue;
                }
                let rel = rel.join(name);
                if e.file_type().unwrap().is_dir() {
                    out.insert(rel.clone(), None);
                    walk(root, &rel, out);
                } else {
                    out.insert(rel.clone(), Some(std::fs::read(root.join(&rel)).unwrap()));
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(root, Path::new(""), &mut out);
        out
    }

    /// An old version (with the player's own mod) and a new one unpacked next to it.
    fn trees(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let install = std::env::temp_dir().join(format!("openxiii-update-install-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&install);
        put(&install, "XIII.exe", "old exe");
        put(&install, "version.txt", "0.1.2");
        put(&install, "Mods/mine/mod.txt", "the player's mod");
        put(&install, "data/a.bin", "old a");
        let new = install.join(NEW_DIR).join("OpenXIII");
        put(&new, "XIII.exe", "new exe");
        put(&new, "version.txt", "0.1.3");
        put(&new, "data/a.bin", "new a");
        put(&new, "data/sub/deep/b.bin", "new b");
        put(&new, "Mods/_Guide/guide.txt", "new guide");
        let old = install.join(OLD_DIR);
        (install, new, old)
    }

    #[test]
    fn installs_and_keeps_the_players_files() {
        let (install, new, old) = trees("ok");
        let n = install_tree(&new, &install, &old, &mut |a, b| std::fs::rename(a, b)).unwrap();
        assert_eq!(n, 5);
        let s = snapshot(&install);
        assert_eq!(s[Path::new("XIII.exe")].as_deref(), Some(&b"new exe"[..]));
        assert_eq!(s[Path::new("version.txt")].as_deref(), Some(&b"0.1.3"[..]));
        assert_eq!(s[Path::new("data/sub/deep/b.bin")].as_deref(), Some(&b"new b"[..]));
        assert_eq!(s[Path::new("Mods/mine/mod.txt")].as_deref(), Some(&b"the player's mod"[..]));
        assert_eq!(std::fs::read(old.join("XIII.exe")).unwrap(), b"old exe");
        assert_eq!(files_under(&old).unwrap().len(), 3);
        let _ = std::fs::remove_dir_all(&install);
    }

    #[test]
    fn a_failure_anywhere_leaves_the_old_version_byte_identical() {
        // Fails the k-th move (2 per replaced file, 1 per added file: 8 in all), for every k.
        for k in 0..8 {
            let (install, new, old) = trees(&format!("fail{k}"));
            let before = snapshot(&install);
            let new_before = snapshot(&new);
            let mut calls = 0;
            let r = install_tree(&new, &install, &old, &mut |a, b| {
                calls += 1;
                if calls == k + 1 {
                    Err(io::Error::new(io::ErrorKind::PermissionDenied, "locked"))
                } else {
                    std::fs::rename(a, b)
                }
            });
            let e = r.unwrap_err();
            assert!(e.contains("locked") && !e.contains("restored"), "{k}: {e}");
            assert_eq!(snapshot(&install), before, "move {k}");
            assert_eq!(snapshot(&new), new_before, "move {k}");
            assert!(files_under(&old).map_or(true, |f| f.is_empty()), "move {k}");
            let _ = std::fs::remove_dir_all(&install);
        }
    }

    /// Opens `path` with no sharing (no other program can move it) for `hold`, or until the returned
    /// sender is dropped.
    #[cfg(windows)]
    fn lock(path: PathBuf, hold: std::time::Duration) -> (std::thread::JoinHandle<()>, std::sync::mpsc::Sender<()>) {
        use std::os::windows::fs::OpenOptionsExt;
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let t = std::thread::spawn(move || {
            let f = std::fs::OpenOptions::new().read(true).share_mode(0).open(path).unwrap();
            ready_tx.send(()).unwrap();
            let _ = rx.recv_timeout(hold);
            drop(f);
        });
        ready_rx.recv().unwrap();
        (t, tx)
    }

    #[cfg(windows)]
    #[test]
    fn a_file_busy_for_a_moment_is_waited_for() {
        let (install, new, old) = trees("busy");
        let (t, _keep) = lock(install.join("version.txt"), std::time::Duration::from_secs(2));
        let start = std::time::Instant::now();
        let n = install_tree(&new, &install, &old, &mut |a, b| rename_patiently(a, b, std::time::Duration::from_secs(15))).unwrap();
        assert_eq!(n, 5);
        assert!(start.elapsed() >= std::time::Duration::from_millis(1500), "{:?}", start.elapsed());
        assert_eq!(std::fs::read(install.join("version.txt")).unwrap(), b"0.1.3");
        t.join().unwrap();
        let _ = std::fs::remove_dir_all(&install);
    }

    #[cfg(windows)]
    #[test]
    fn a_file_busy_for_good_rolls_back() {
        let (install, new, old) = trees("busy-forever");
        let before = snapshot(&install);
        let (t, keep) = lock(install.join("version.txt"), std::time::Duration::from_secs(600));
        let e = install_tree(&new, &install, &old, &mut |a, b| rename_patiently(a, b, std::time::Duration::from_secs(1))).unwrap_err();
        assert!(e.contains("version.txt could not be replaced") && e.contains("32"), "{e}");
        drop(keep);
        t.join().unwrap();
        assert_eq!(snapshot(&install), before);
        assert!(files_under(&old).map_or(true, |f| f.is_empty()));
        let _ = std::fs::remove_dir_all(&install);
    }

    #[test]
    fn a_folder_in_place_of_a_file_is_refused() {
        let (install, new, old) = trees("folder");
        std::fs::remove_file(install.join("version.txt")).unwrap();
        std::fs::create_dir(install.join("version.txt")).unwrap();
        let before = snapshot(&install);
        let e = install_tree(&new, &install, &old, &mut |a, b| std::fs::rename(a, b)).unwrap_err();
        assert!(e.contains("version.txt"), "{e}");
        assert_eq!(snapshot(&install), before);
        let _ = std::fs::remove_dir_all(&install);
    }
}
