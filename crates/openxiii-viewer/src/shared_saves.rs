//! Android: the player's "save" folder (profiles, saved games, ini files) kept in the OpenXIII
//! folder of shared storage, where a file manager or a computer over USB reaches it. The saves
//! that earlier versions kept in the app's private storage are copied there once.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Name a file has while it is copied, so that an interrupted copy never passes for a save.
const COPYING: &str = ".openxiii-copying";
/// File written then removed to know whether the shared folder can be written.
const WRITE_TEST: &str = ".openxiii-write-test";

/// The folder that holds "save": `shared_root`, or `private_root` when the shared one cannot be
/// written or the copy failed (tried again at the next launch). `marker` is written once the
/// private saves are copied. The private folder is only read: it stays as a backup.
///
/// A file already in the shared folder is never replaced: OpenXIII and OpenXIII Classic are two
/// apps that share it, as both editions share %APPDATA%\OpenXIII on PC, and the second one
/// started must not damage the saves of the first.
pub fn choose(private_root: &Path, shared_root: &Path, marker: &Path) -> PathBuf {
    let (from, to) = (private_root.join("save"), shared_root.join("save"));
    if let Err(e) = check_writable(&to) {
        println!("OpenXIII: cannot write in {}: {e}", to.display());
        return private_root.to_path_buf();
    }
    if marker.exists() {
        return shared_root.to_path_buf();
    }
    let copied = match std::fs::symlink_metadata(&from) {
        Ok(_) => copy_new_files(&from, &to),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    };
    if let Err(e) = copied {
        println!("OpenXIII: saves not copied to {}: {e}", to.display());
        return private_root.to_path_buf();
    }
    if let Err(e) = std::fs::write(marker, b"1") {
        // The next launch copies again, which changes nothing that is already there.
        println!("OpenXIII: cannot write {}: {e}", marker.display());
    }
    shared_root.to_path_buf()
}

fn check_writable(dir: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let test = dir.join(WRITE_TEST);
    std::fs::write(&test, b"1")?;
    std::fs::remove_file(&test)
}

/// Copies the files of `from` that `to` does not have, with their folders; symbolic links are
/// left out.
fn copy_new_files(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let (kind, target) = (entry.file_type()?, to.join(entry.file_name()));
        if kind.is_dir() {
            copy_new_files(&entry.path(), &target)?;
        } else if kind.is_file() {
            copy_new_file(&entry.path(), &target)?;
        }
    }
    Ok(())
}

fn copy_new_file(from: &Path, to: &Path) -> io::Result<()> {
    match std::fs::symlink_metadata(to) {
        Ok(_) => {
            println!("OpenXIII: {} is already there, kept", to.display());
            return Ok(());
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let temporary = to.with_file_name(COPYING);
    // Not std::fs::copy: it also sets the permissions, which shared storage may refuse.
    let copied = std::fs::read(from).and_then(|bytes| {
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temporary, to)
    });
    if copied.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    copied
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A private folder with a profile and an ini file, and paths for the shared folder and the
    /// marker; removed at the end of the test.
    struct Phone {
        base: PathBuf,
        private: PathBuf,
        shared: PathBuf,
        marker: PathBuf,
    }

    impl Phone {
        fn new(name: &str) -> Phone {
            let base = std::env::temp_dir().join(format!("oxiii-shared-saves-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            let private = base.join("private");
            std::fs::create_dir_all(private.join("save").join("System")).unwrap();
            std::fs::write(private.join("save").join("XIII.pro"), b"private profile").unwrap();
            std::fs::write(private.join("save").join("System").join("User.ini"), b"private ini").unwrap();
            Phone { shared: base.join("shared"), marker: private.join("saves-in-shared-folder"), private, base }
        }

        fn choose(&self) -> PathBuf {
            choose(&self.private, &self.shared, &self.marker)
        }

        fn shared_file(&self, name: &str) -> Option<Vec<u8>> {
            std::fs::read(self.shared.join("save").join(name)).ok()
        }
    }

    impl Drop for Phone {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut out: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        out.sort();
        out
    }

    #[test]
    fn copies_the_private_saves_once_and_leaves_them_in_place() {
        let p = Phone::new("copy");
        assert_eq!(p.choose(), p.shared);
        assert_eq!(p.shared_file("XIII.pro").as_deref(), Some(&b"private profile"[..]));
        assert_eq!(p.shared_file("System/User.ini").as_deref(), Some(&b"private ini"[..]));
        // No test file or half copy left behind.
        assert_eq!(names(&p.shared.join("save")), ["System", "XIII.pro"]);
        assert_eq!(names(&p.shared.join("save").join("System")), ["User.ini"]);
        assert!(p.marker.exists());
        assert_eq!(std::fs::read(p.private.join("save").join("XIII.pro")).unwrap(), b"private profile");
        assert_eq!(std::fs::read(p.private.join("save").join("System").join("User.ini")).unwrap(), b"private ini");
    }

    /// The saves of the other edition, already there, are kept; the missing ones are added.
    /// Replacing the file in `copy_new_file` makes this test fail.
    #[test]
    fn never_replaces_a_file_already_there() {
        let p = Phone::new("keep");
        std::fs::create_dir_all(p.shared.join("save")).unwrap();
        std::fs::write(p.shared.join("save").join("XIII.pro"), b"shared profile").unwrap();
        assert_eq!(p.choose(), p.shared);
        assert_eq!(p.shared_file("XIII.pro").as_deref(), Some(&b"shared profile"[..]));
        assert_eq!(p.shared_file("System/User.ini").as_deref(), Some(&b"private ini"[..]));
        assert!(p.marker.exists());
    }

    /// Once copied, a save the player deleted does not come back.
    #[test]
    fn copies_nothing_once_the_marker_is_there() {
        let p = Phone::new("marker");
        std::fs::write(&p.marker, b"1").unwrap();
        assert_eq!(p.choose(), p.shared);
        assert_eq!(names(&p.shared.join("save")), [""; 0]);
    }

    #[test]
    fn stays_private_when_the_shared_folder_cannot_be_written() {
        let p = Phone::new("refused");
        std::fs::write(&p.shared, b"a file, not a folder").unwrap();
        assert_eq!(p.choose(), p.private);
        assert!(!p.marker.exists());
    }

    /// A copy that fails half way is tried again at the next launch.
    #[test]
    fn stays_private_until_the_copy_succeeds() {
        let p = Phone::new("retry");
        std::fs::create_dir_all(p.shared.join("save")).unwrap();
        // A file where the System folder must go.
        std::fs::write(p.shared.join("save").join("System"), b"").unwrap();
        assert_eq!(p.choose(), p.private);
        assert!(!p.marker.exists());
        std::fs::remove_file(p.shared.join("save").join("System")).unwrap();
        assert_eq!(p.choose(), p.shared);
        assert_eq!(p.shared_file("System/User.ini").as_deref(), Some(&b"private ini"[..]));
        assert!(p.marker.exists());
    }

    #[test]
    fn new_player_goes_straight_to_the_shared_folder() {
        let p = Phone::new("new");
        std::fs::remove_dir_all(p.private.join("save")).unwrap();
        assert_eq!(p.choose(), p.shared);
        assert!(p.shared.join("save").is_dir());
        assert!(p.marker.exists());
    }
}
