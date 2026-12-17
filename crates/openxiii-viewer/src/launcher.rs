//! Game launched on its own (OpenXIII's XIII.exe opened without arguments, from Explorer): on the first
//! launch, the player points to the original game's XIII.exe; its folder is kept in
//! %APPDATA%\OpenXIII\OpenXIII.ini, next to the player's saves and ini files (the original game
//! folder is only read). Texts in English: this launcher is the one of the released version.

use std::path::{Path, PathBuf};

/// Mark of the playable version (window title, dialog boxes).
pub const MARK: &str = concat!("OpenXIII ", env!("CARGO_PKG_VERSION"));

/// Folder of OpenXIII's settings and saves (Android: the saves are in [`folder_saves`]).
pub fn folder_data() -> PathBuf {
    // Linux: ~/.local/share/OpenXIII (XDG_DATA_HOME), unless APPDATA is set.
    #[cfg(target_os = "linux")]
    if openxiii_package::env::var_os("APPDATA").is_none() {
        let xdg = openxiii_package::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
        if let Some(d) = xdg.or_else(|| openxiii_package::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share"))) {
            return d.join("OpenXIII");
        }
    }
    openxiii_package::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir()).join("OpenXIII")
}

/// The folder of shared storage that holds "save" (shared_saves.rs), set at startup.
#[cfg(target_os = "android")]
static SAVES: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

#[cfg(target_os = "android")]
pub fn set_folder_saves(dir: PathBuf) {
    let _ = SAVES.set(dir);
}

/// Folder that holds the player's "save" folder: [`folder_data`], except on Android.
pub fn folder_saves() -> PathBuf {
    #[cfg(target_os = "android")]
    if let Some(dir) = SAVES.get() {
        return dir.clone();
    }
    folder_data()
}

/// Linux: original game folder given as the only argument (game folder, its System or its
/// XIII.exe); kept for later launches without an argument.
#[cfg(target_os = "linux")]
pub fn game_gives(path_buf: &Path) -> Option<PathBuf> {
    let dir = game_of_folder(path_buf).or_else(|| game_exe(path_buf))?;
    keep_game(&dir);
    Some(dir)
}

fn file_settings() -> PathBuf {
    folder_data().join("OpenXIII.ini")
}

/// A XIII folder: System\Engine.u, System\XIII.ini and Maps\MapMenu.unr, each name in any case
/// (the GOG release has system\engine.u; Linux and macOS file systems tell the cases apart).
/// A never-started install has System\Default.ini instead of XIII.ini (XIII.exe creates XIII.ini
/// from it on its first start): accepted too.
fn valid_game(root: &Path) -> bool {
    use openxiii_package::child_any_case;
    let system = openxiii_package::system_dir(root);
    // MapMenu.unr in Maps, or where the game's XIII.ini sends the maps (XIII+: Maps\BaseSP).
    let menu = child_any_case(&child_any_case(root, "Maps"), "MapMenu.unr").is_file() || openxiii_package::library::map_path(root, "MapMenu.unr").is_file();
    child_any_case(&system, "Engine.u").is_file() && openxiii_package::system_ini(&system).is_file() && menu
}

fn game_kept() -> Option<PathBuf> {
    let text_value = std::fs::read_to_string(file_settings()).ok()?;
    let dir = text_value.lines().find_map(|l| l.trim().strip_prefix("GameDir=")).map(|d| PathBuf::from(d.trim()))?;
    valid_game(&dir).then_some(dir)
}

fn keep_game(dir: &Path) {
    let _ = std::fs::create_dir_all(folder_data());
    let _ = std::fs::write(file_settings(), format!("[OpenXIII]\r\nGameDir={}\r\n", dir.display()));
}

/// The XIII folder containing the chosen exe (System\XIII.exe, or XIII.exe at the root).
#[cfg(target_os = "linux")]
fn game_exe(exe: &Path) -> Option<PathBuf> {
    exe.ancestors().skip(1).take(2).find(|d| valid_game(d)).map(Path::to_path_buf)
}

/// The XIII folder from a chosen folder: the game's own folder, or its System folder (named
/// System, or holding XIII.exe or Engine.u) whose parent is the game. None: not the game.
pub(crate) fn game_of_folder(dir: &Path) -> Option<PathBuf> {
    if valid_game(dir) {
        return Some(dir.to_path_buf());
    }
    let named_system = dir.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("System"));
    let looks_system = named_system || openxiii_package::child_any_case(dir, "XIII.exe").is_file() || openxiii_package::child_any_case(dir, "Engine.u").is_file();
    dir.parent().filter(|p| looks_system && valid_game(p)).map(Path::to_path_buf)
}

/// Error shown when the chosen folder is not the original game.
#[cfg(windows)]
const NOT_THE_GAME: &str = "This folder does not contain the original XIII game. Choose the XIII folder or its System folder.";

#[cfg(windows)]
pub fn message(title: &str, text_value: &str) {
    let _ = rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title(title).set_description(text_value).set_buttons(rfd::MessageButtons::Ok).show();
}

#[cfg(not(windows))]
pub fn message(title: &str, text_value: &str) {
    eprintln!("{title}: {text_value}");
    // Linux, opened from the file manager: no terminal shows the log, the desktop's own dialog
    // tells the player (zenity on GNOME, kdialog on KDE).
    #[cfg(target_os = "linux")]
    linux_dialog::error(title, text_value);
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(key: i32) -> i16;
}

/// Shift held at launch: the player picks the original game again.
#[cfg(windows)]
fn shift_held() -> bool {
    const VK_SHIFT: i32 = 0x10;
    unsafe { GetAsyncKeyState(VK_SHIFT) as u16 & 0x8000 != 0 }
}

/// Original game folder: the kept one (unless Shift is held), otherwise asked from the player (None if they
/// give up).
#[cfg(windows)]
pub fn folder_game() -> Option<PathBuf> {
    if !shift_held() {
        if let Some(dir) = game_kept() {
            return Some(dir);
        }
    }
    const HOME_TEXT: &str = "OpenXIII needs the files of the original game XIII (2003), which you must own.\n\n\
             Please select the original game's folder: the XIII folder, or its System folder.\n\n\
             The original game is only read, never modified.";
    // Home screen with the "desktop shortcut" box (unchecked at first); plain dialog without it if
    // the task dialog is not available.
    let shortcut = match crate::desktop_shortcut::ask_with_checkbox(MARK, HOME_TEXT, "Create a desktop shortcut") {
        Some((ok, shortcut)) => {
            if !ok {
                return None;
            }
            shortcut
        }
        None => {
            let home_screen = rfd::MessageDialog::new().set_level(rfd::MessageLevel::Info).set_title(MARK).set_description(HOME_TEXT).set_buttons(rfd::MessageButtons::OkCancel).show();
            if home_screen != rfd::MessageDialogResult::Ok {
                return None;
            }
            false
        }
    };
    let me = std::env::current_exe().ok().and_then(|p| p.canonicalize().ok());
    loop {
        // A folder picker (IFileOpenDialog with FOS_PICKFOLDERS); Cancel: None, the game quits.
        let folder = rfd::FileDialog::new().set_title("Select the original game's folder (XIII or XIII\\System)").pick_folder()?;
        if me.as_deref().and_then(Path::parent).is_some_and(|d| folder.canonicalize().ok().as_deref() == Some(d)) {
            message(MARK, "This is OpenXIII's own folder. Choose the XIII folder of the original game, or its System folder.");
            continue;
        }
        match game_of_folder(&folder) {
            Some(dir) => {
                keep_game(&dir);
                if shortcut {
                    crate::desktop_shortcut::create_on_desktop();
                }
                return Some(dir);
            }
            None => message(MARK, NOT_THE_GAME),

        }
    }
}

#[cfg(all(not(windows), not(target_os = "linux")))]
pub fn folder_game() -> Option<PathBuf> {
    game_kept()
}

/// Linux: the kept folder, otherwise asked with the desktop's folder picker, as on Windows (None if
/// the player gives up). Without a picker, the way to give it on the command line.
#[cfg(target_os = "linux")]
pub fn folder_game() -> Option<PathBuf> {
    if let Some(dir) = game_kept() {
        return Some(dir);
    }
    const HOME_TEXT: &str = "OpenXIII needs the files of the original game XIII (2003), which you must own.\n\n\
             Please select the original game's folder: the XIII folder, or its System folder.\n\n\
             The original game is only read, never modified.";
    if !linux_dialog::available() {
        eprintln!("{MARK}: {HOME_TEXT}\nRun it once with the original game's folder: ./OpenXIII /path/to/XIII");
        return None;
    }
    if !linux_dialog::question(MARK, HOME_TEXT) {
        return None;
    }
    let me = std::env::current_exe().ok().and_then(|p| p.canonicalize().ok());
    loop {
        let folder = linux_dialog::pick_folder("Select the original game's folder (XIII or XIII/System)")?;
        if me.as_deref().and_then(Path::parent).is_some_and(|d| folder.canonicalize().ok().as_deref() == Some(d)) {
            message(MARK, "This is OpenXIII's own folder. Choose the XIII folder of the original game, or its System folder.");
            continue;
        }
        match game_of_folder(&folder) {
            Some(dir) => {
                keep_game(&dir);
                return Some(dir);
            }
            None => message(MARK, "This folder does not contain the original XIII game. Choose the XIII folder or its System folder."),
        }
    }
}

/// The desktop's dialogs, through zenity (GNOME, most desktops) or kdialog (KDE), when a screen
/// is there.
#[cfg(target_os = "linux")]
mod linux_dialog {
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    fn screen() -> bool {
        std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some()
    }

    fn has(program: &str) -> bool {
        std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
    }

    fn tool() -> Option<&'static str> {
        if !screen() {
            return None;
        }
        ["zenity", "kdialog"].into_iter().find(|t| has(t))
    }

    pub fn available() -> bool {
        tool().is_some()
    }

    fn run(args: &[&str]) -> Option<std::process::Output> {
        let (program, rest) = args.split_first()?;
        Command::new(program).args(rest).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()
    }

    pub fn error(title: &str, text: &str) {
        match tool() {
            Some("zenity") => drop(run(&["zenity", "--error", "--no-markup", "--title", title, "--text", text])),
            Some(_) => drop(run(&["kdialog", "--title", title, "--error", text])),
            None => {}
        }
    }

    /// OK / Cancel; true for OK.
    pub fn question(title: &str, text: &str) -> bool {
        let out = match tool() {
            Some("zenity") => run(&["zenity", "--question", "--no-markup", "--title", title, "--text", text, "--ok-label", "Select the game's folder", "--cancel-label", "Quit"]),
            Some(_) => run(&["kdialog", "--title", title, "--yesno", text]),
            None => None,
        };
        out.is_some_and(|o| o.status.success())
    }

    pub fn pick_folder(title: &str) -> Option<PathBuf> {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
        let out = match tool() {
            Some("zenity") => run(&["zenity", "--file-selection", "--directory", "--title", title, "--filename", &format!("{home}/")]),
            Some(_) => run(&["kdialog", "--title", title, "--getexistingdirectory", &home]),
            None => None,
        }?;
        let text = String::from_utf8_lossy(&out.stdout).trim_end_matches(['\n', '\r']).to_string();
        (out.status.success() && !text.is_empty()).then(|| PathBuf::from(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake game folder: System\Engine.u, System\XIII.ini, System\XIII.exe and Maps\MapMenu.unr.
    fn fake_game(root: &Path) {
        std::fs::create_dir_all(root.join("System")).unwrap();
        std::fs::create_dir_all(root.join("Maps")).unwrap();
        for f in ["System/Engine.u", "System/XIII.ini", "System/XIII.exe", "Maps/MapMenu.unr"] {
            std::fs::write(root.join(f), b"").unwrap();
        }
    }

    /// The game's folder and its System folder both give the game's folder; another folder, and
    /// a System folder without the game around it, give nothing.
    #[test]
    fn game_folder_from_the_root_or_its_system_folder() {
        let base = std::env::temp_dir().join(format!("oxiii-game-folder-{}", std::process::id()));
        let game = base.join("XIII");
        fake_game(&game);
        assert_eq!(game_of_folder(&game).as_deref(), Some(game.as_path()), "root");
        assert_eq!(game_of_folder(&game.join("System")).as_deref(), Some(game.as_path()), "System");
        assert_eq!(game_of_folder(&game.join("Maps")), None, "another folder of the game");
        let other = base.join("Other");
        std::fs::create_dir_all(other.join("System")).unwrap();
        assert_eq!(game_of_folder(&other), None, "wrong folder");
        assert_eq!(game_of_folder(&other.join("System")), None, "a System folder without the game");
        // Negative control: without Maps\MapMenu.unr the root is not the game.
        std::fs::remove_file(game.join("Maps").join("MapMenu.unr")).unwrap();
        assert_eq!(game_of_folder(&game), None);
        assert_eq!(game_of_folder(&game.join("System")), None);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// The GOG release's names (system\engine.u, lowercase): accepted from the root and from its
    /// system folder, which matters on Linux and macOS where the file system tells cases apart.
    #[test]
    fn game_folder_with_the_gog_release_names() {
        let base = std::env::temp_dir().join(format!("oxiii-game-folder-gog-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let game = base.join("XIII");
        std::fs::create_dir_all(game.join("system")).unwrap();
        std::fs::create_dir_all(game.join("Maps")).unwrap();
        for f in ["system/engine.u", "system/XIII.ini", "system/xiii.exe", "Maps/MapMenu.unr"] {
            std::fs::write(game.join(f), b"").unwrap();
        }
        assert_eq!(game_of_folder(&game).as_deref(), Some(game.as_path()), "root");
        assert_eq!(game_of_folder(&game.join("system")).as_deref(), Some(game.as_path()), "system");
        // Negative control: without the engine package the folder is refused.
        std::fs::remove_file(game.join("system").join("engine.u")).unwrap();
        assert_eq!(game_of_folder(&game), None);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A never-started install (fresh GOG or Steam copy): System\Default.ini, no XIII.ini yet.
    /// Accepted from the root and from its System folder; with neither ini, refused.
    #[test]
    fn game_folder_before_the_first_start() {
        let base = std::env::temp_dir().join(format!("oxiii-game-folder-fresh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let game = base.join("XIII");
        fake_game(&game);
        std::fs::rename(game.join("System").join("XIII.ini"), game.join("System").join("Default.ini")).unwrap();
        assert_eq!(game_of_folder(&game).as_deref(), Some(game.as_path()), "root");
        assert_eq!(game_of_folder(&game.join("System")).as_deref(), Some(game.as_path()), "System");
        // Negative control: without any ini the folder is refused.
        std::fs::remove_file(game.join("System").join("Default.ini")).unwrap();
        assert_eq!(game_of_folder(&game), None);
        let _ = std::fs::remove_dir_all(&base);
    }
}