//! Improved build only: the Extras page, opened by the main menu's Extras box. Two tabs on the
//! left edge of the box: Mods (below) and Cut content (the levels cut from the game, rebuilt from
//! the disc of another build the player owns: INSTALL asks for the build's folder, builds the level
//! into the Mods folder on another thread (cut_install.rs) and the game restarts to load it;
//! UNINSTALL removes what the install wrote). Left / Right, LB / RB, the d-pad or a click / tap
//! on a tab change the tab.
//!
//! The Mods tab lists the mods of the
//! Mods folder, each with a check box; turning one on or off writes the Mods folder's list of
//! mods turned off (openxiii_mods::DISABLED_FILE), which the next launch honours (mods load at
//! startup). Two checked mods that set the same thing are shown in red, live, with the other mod
//! and what both set (openxiii_mods::find_conflicts, the checks made at load time).
//!
//! Drawn like the in-game Skills page (XIIIMenuCompetencesIngame): the white message box of
//! UCanvas::DrawMsgboxBackground with its bands, the title on a white tab, one row every 40
//! units of the 640 × 480 menu (arrow on the focused row, check box, name), and the focused
//! row's text at the bottom of the box. The check mark and the arrow are the game's own
//! textures, read from the installed game. Keyboard, mouse, gamepad and touch.
//!
//! The first row is Co-op, shipped with the game: checked by default, it can be unchecked but
//! not removed (no folder). Its state is a line of the same list of mods turned off
//! ([`COOP_ENTRY`]) and, like the mods, it applies at next launch: unchecked, the main menu has
//! no Co-op box and the multiplayer pages no players setting (openxiii_vm::menu_boxes::set_coop_box).
//!
//! Below it, the mods turned on, then the mods turned off, each group in folder-name order
//! (case ignored). A row keeps its place while the page is open, so that the row just checked
//! or unchecked does not move under the cursor: the order is made again when the page is opened.
//! The mods load in folder-name order whatever their place here, and the conflicts shown follow
//! that load order. The example mods (Mods\_Examples) are not listed: an example becomes a mod
//! when its folder is copied into the Mods folder. The names catalog is written by the game
//! itself at startup (openxiii_vm::mod_catalog), so the page has no row for it.
//!
//! The mods (and Co-op) are read once, at startup: a row whose box differs from what this run
//! loaded (turned on or off here, or a mod copied into Mods while the game runs) says "Restart
//! needed" in red under its name, until its box is set back. A mod in conflict with another
//! checked one has a red "!" beside its box, on both rows of the pair.
//!
//! Classic XIII mods (folders of the Mods folder holding game files without mod.toml) are listed
//! with the mods, under their folder name. The changes made straight in the XIII folder by a mod
//! installed the original game's way come last, one row per added map or known mod and one for
//! the other changes (openxiii_mods::installed): first as the startup told them (names and sizes),
//! then, once a thread has checked every file of the game folder, with the files overwritten. A
//! row of added files only can be turned off (they are left out at next launch, nothing is
//! deleted); a row with an overwritten file is always on, and says how to make it switchable.
//!
//! It is a full-screen page: an opaque white background covers the whole screen, and while it is
//! open the main menu behind gets no input (keys, buttons, wheel and gamepad go to the page;
//! the cursor still moves, but the menu is not hovered: Vm::set_menu_overlay).

use crate::choice_level::{ButtonsMenu, Finger};
use openxiii_vm::added_text::{self, fill, Text};
use openxiii_vm::canvas::HudDraw;
use openxiii_mods::cut_content::Installed;
use openxiii_vm::Vm;

const FONT: &str = "XIIIFonts.PoliceF16";
/// The Skills page's font for the text at the bottom of the box.
const SMALL_FONT: &str = "XIIIFonts.XIIIConsoleFont";
/// XIIIMenuCompetencesIngame.ValidatedTex: the check mark.
const VALID_TEX: &str = "XIIIMenu.HUD.Valid";
/// XIIIMenuCompetencesIngame.ArrowText: the arrow of the focused row.
const ARROW_TEX: &str = "XIIIMenuStart.Control_Console.fleche_droite";
// Colours B, G, R, A (HudDraw).
const WHITE: [u8; 4] = [255, 255, 255, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];
const RED: [u8; 4] = [0, 0, 200, 255];
const GREY: [u8; 4] = [110, 110, 110, 255];
/// The page's background: opaque white over the whole screen (nothing of the menu shows).
const PAGE: [u8; 4] = WHITE;
/// Rows shown at once (one fewer than the Skills page's eight: the room under the list holds a
/// mod's whole description at 480 pixels high).
const ROWS: usize = 7;
/// Message box of the Skills page, in 640 × 480 units: x, y, band width, band height, w, h.
const MSGBOX: [f32; 6] = [120.0, 50.0, 10.0, 10.0, 420.0, 390.0];

/// The built-in Co-op entry's name in the list of mods turned off. `*` cannot be in a Windows
/// folder name, so no mod folder can take it.
pub const COOP_ENTRY: &str = "*co-op";

/// Co-op is on for the Mods folder `folder` (on when there is no folder or no list).
pub fn coop_enabled(folder: Option<&std::path::Path>) -> bool {
    folder.is_none_or(|f| !openxiii_mods::is_disabled(&openxiii_mods::read_disabled(f), COOP_ENTRY))
}

/// The lines earlier builds wrote for their built-in flamethrower and loading recaps rows (the
/// flamethrower is an example mod, the recaps the Video page's Story recaps line): they turn
/// nothing on or off, and go when the list is written.
const OLD_BUILTIN_LINES: &[&str] = &["*flamethrower=on", "*xbox-recaps=on"];

/// What the game read at startup: the folders of the mods it loaded, and whether Co-op was on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AtStart {
    pub mods: Vec<String>,
    pub coop: bool,
}

/// Co-op as the game read it at startup (main.rs, with the Co-op box of the main menu).
static COOP_AT_START: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// Records Co-op's state read at startup (first call wins).
pub fn note_coop_at_start(on: bool) {
    let _ = COOP_AT_START.set(on);
}

/// What this run read at startup; None when the mods were not read (no restart to ask for).
fn at_start() -> Option<AtStart> {
    Some(AtStart { mods: openxiii_mods::loaded_at_start()?.to_vec(), coop: COOP_AT_START.get().copied().unwrap_or(true) })
}

/// Row name `name` is one of the entries shipped with the game (no folder).
fn builtin_name(name: &str) -> bool {
    name == COOP_ENTRY
}

/// The line of the list of mods turned off for row `m`, if its state needs one: a mod or Co-op
/// unchecked.
fn off_line(m: &openxiii_mods::Listing) -> Option<String> {
    (!m.enabled).then(|| m.folder_name.clone())
}

/// Keys of the page (keyboard or gamepad).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Up,
    Down,
    Toggle,
    Back,
    /// Previous / next tab.
    Left,
    Right,
}

/// Tabs of the Extras page, left to right in the keys' order (top to bottom on screen).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tab {
    #[default]
    Mods,
    Cut,
}

impl Tab {
    const ALL: [Tab; 2] = [Tab::Mods, Tab::Cut];

    fn label(self) -> Text {
        match self {
            Tab::Mods => Text::ModsTitle,
            Tab::Cut => Text::CutContentTab,
        }
    }

    fn index(self) -> usize {
        Tab::ALL.iter().position(|&t| t == self).unwrap_or(0)
    }
}

/// An entry of the Cut content tab: a level cut from the game, made from another build.
struct CutEntry {
    /// Name, in English in every language like the tab names.
    name: &'static str,
    /// What it is made from and where it goes (openxiii_mods::cut_content); its map is written
    /// small under the name.
    item: &'static openxiii_mods::cut_content::Item,
    /// The build it needs, under the map.
    requires: Text,
    /// Its description at the bottom of the box.
    about: Text,
    /// The wrong-disc message: this folder is not the build it needs.
    not_the_disc: Text,
}

/// The Cut content tab's rows, top to bottom.
const CUT_ENTRIES: [CutEntry; 1] = [CutEntry {
    name: "Bar fight",
    item: &openxiii_mods::cut_content::BAR01,
    requires: Text::CutRequiresPs2Beta,
    about: Text::CutBarfightAbout,
    not_the_disc: Text::CutNotPs2Beta,
}];
const CUT_ROWS: usize = CUT_ENTRIES.len();

/// Why an install or an uninstall failed, for its message box.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum CutError {
    /// A disc, not the one the level comes from.
    WrongDisc,
    /// Not a disc image nor a disc's folder.
    NotADisc,
    /// The level's folder is already in the Mods folder (put there by other means).
    FolderTaken,
    /// No Mods folder known.
    NoModsFolder,
    /// This system has no folder picker for the build (Android, for now).
    NoPicker,
    /// Reading or writing failed (the system's message).
    Io(String),
}

impl From<openxiii_mods::cut_content::InstallError> for CutError {
    fn from(e: openxiii_mods::cut_content::InstallError) -> CutError {
        use openxiii_mods::cut_content::InstallError as E;
        match e {
            E::WrongDisc => CutError::WrongDisc,
            E::NotADisc => CutError::NotADisc,
            E::FolderTaken(_) => CutError::FolderTaken,
            E::Io(m) => CutError::Io(m),
        }
    }
}

/// The Cut content install flow of the focused row: what the row and the page show.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum CutState {
    /// INSTALL (or, installed, UNINSTALL) on the row.
    #[default]
    Idle,
    /// The system's folder picker open for the build's folder.
    Choosing,
    /// The level being built: a progress bar (share done) in place of INSTALL.
    Progress(f32),
    /// A message box: installed.
    Done,
    /// A message box: the install failed, and why.
    Error(CutError),
    /// A message box asking to confirm the uninstall (Yes / No).
    ConfirmUninstall,
    /// A message box: uninstalled.
    Uninstalled,
}

/// The page asked the game to start again once this run has quit (after an install or an
/// uninstall: the mods are read at startup).
static RESTART_AFTER_EXIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The game is to start again once this run has quit.
pub fn ask_restart() {
    RESTART_AFTER_EXIT.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// The game will start again once this run has quit.
pub fn restart_asked() -> bool {
    RESTART_AFTER_EXIT.load(std::sync::atomic::Ordering::Relaxed)
}

/// End of the program: the game started again with the same arguments, if the page asked for
/// it (desktop systems). On Windows the quitting window is still shown and in the foreground
/// (window.rs leaves it visible when a restart is asked): Windows only lets the foreground
/// process put another process' window in front, so the new game's window, which opens a few
/// seconds later, is brought in front from here, then this run ends: otherwise it may open
/// behind the other windows, as if the game had not started again.
pub fn restart_if_asked() {
    if !restart_asked() {
        return;
    }
    #[cfg(not(target_os = "android"))]
    // No output inherited: this run's outputs may be the pipe of its log file, which closes when
    // it ends; the new game then stopped at its first line written (a broken pipe).
    match std::env::current_exe().and_then(|exe| {
        use std::process::Stdio;
        std::process::Command::new(exe).args(std::env::args_os().skip(1)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
    }) {
        Ok(child) => {
            println!("restarted: pid {}", child.id());
            #[cfg(windows)]
            restart_foreground::hand_over(child.id());
        }
        Err(e) => eprintln!("restart failed: {e}"),
    }
}

#[cfg(windows)]
mod restart_foreground {
    use std::ffi::c_void;

    #[link(name = "user32")]
    extern "system" {
        fn AllowSetForegroundWindow(process: u32) -> i32;
        fn EnumWindows(callback: extern "system" fn(*mut c_void, isize) -> i32, data: isize) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, process: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: *mut c_void) -> i32;
        fn GetWindow(hwnd: *mut c_void, command: u32) -> *mut c_void;
        fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
        fn GetForegroundWindow() -> *mut c_void;
    }

    /// GetWindow: the owner window.
    const GW_OWNER: u32 = 4;
    /// How long the new game's window is waited for (a slow disk, a first shader compilation).
    const WAIT: std::time::Duration = std::time::Duration::from_secs(30);

    struct Search {
        process: u32,
        found: *mut c_void,
    }

    extern "system" fn visit(hwnd: *mut c_void, data: isize) -> i32 {
        // SAFETY: `data` is the address of the Search given to EnumWindows below, alive during
        // the enumeration; the calls only read window attributes.
        unsafe {
            let search = &mut *(data as *mut Search);
            let mut process = 0;
            GetWindowThreadProcessId(hwnd as isize, &mut process);
            if process == search.process && IsWindowVisible(hwnd) != 0 && GetWindow(hwnd, GW_OWNER).is_null() {
                search.found = hwnd;
                return 0;
            }
        }
        1
    }

    /// The visible top-level window of `process`, if it has one yet.
    fn window_of(process: u32) -> Option<*mut c_void> {
        let mut search = Search { process, found: std::ptr::null_mut() };
        // SAFETY: the callback only reads through the pointer to `search`, which outlives the call.
        unsafe { EnumWindows(visit, &mut search as *mut Search as isize) };
        (!search.found.is_null()).then_some(search.found)
    }

    /// The new game `process` may take the foreground; its window is put in front as soon as
    /// it is shown, or nothing is done after WAIT if it never is (the new game still runs).
    pub fn hand_over(process: u32) {
        // SAFETY: plain user32 calls with a process id and window handles found by EnumWindows.
        unsafe {
            AllowSetForegroundWindow(process);
            let start = std::time::Instant::now();
            while start.elapsed() < WAIT {
                if let Some(hwnd) = window_of(process) {
                    if GetForegroundWindow() != hwnd {
                        SetForegroundWindow(hwnd);
                    }
                    println!("restarted window in front: {}", GetForegroundWindow() == hwnd);
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            println!("restarted window not seen in {} s", WAIT.as_secs());
        }
    }
}

/// How each Cut content row's level is in the Mods folder `mods`.
fn cut_installed(mods: Option<&std::path::Path>) -> Vec<Installed> {
    CUT_ENTRIES.iter().map(|e| mods.map_or(Installed::No, |m| openxiii_mods::cut_content::installed(e.item, m))).collect()
}

/// The buttons of a message box.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Buttons {
    Ok,
    YesNo,
}

/// The game restarts to read the Mods folder again (mods load at startup): after an install or
/// an uninstall, on desktop systems.
const RESTARTS: bool = cfg!(not(target_os = "android"));

impl CutState {

    /// The message box's title, text and buttons for row `e`, if this state shows one, in the
    /// game's language `lang`.
    fn message(&self, e: &CutEntry, lang: &str) -> Option<(String, String, Buttons)> {
        let tr = |t: Text| added_text::text(lang, t);
        let level = format!("{} ({})", e.name, e.item.map);
        let then = |t: Text| format!("{} {}", fill(tr(t), &[&level]), tr(if RESTARTS { Text::RestartsNow } else { Text::RestartToApply }));
        Some(match self {
            // The cut levels are listed at the bottom of Select level (under Cut content).
            CutState::Done => (tr(Text::CutDoneTitle).to_string(), then(Text::CutDone), Buttons::Ok),
            CutState::Error(why) => {
                let text = match why {
                    // The player chooses a folder (the build's, or one holding its disc image).
                    CutError::WrongDisc | CutError::NotADisc => tr(e.not_the_disc).to_string(),
                    CutError::FolderTaken => fill(tr(Text::CutFolderTaken), &[e.item.folder]),
                    CutError::NoModsFolder => tr(Text::NoModsFolder).to_string(),
                    CutError::NoPicker => tr(Text::CutNoPicker).to_string(),
                    CutError::Io(m) => fill(tr(Text::CutWriteFailed), &[m]),
                };
                (tr(Text::CutFailedTitle).to_string(), text, Buttons::Ok)
            }
            CutState::ConfirmUninstall => (tr(Text::CutUninstallTitle).to_string(), fill(tr(Text::CutConfirmUninstall), &[&level]), Buttons::YesNo),
            CutState::Uninstalled => (tr(Text::CutUninstalledTitle).to_string(), then(Text::CutUninstalled), Buttons::Ok),
            _ => return None,
        })
    }
}

/// Step between two Cut content rows (name, map, build: three lines), from the list's top (55),
/// in 640 × 480 units.
const CUT_STEP: f32 = 60.0;
/// Tabs' left side (the Skills page's title tab) and the right limit they keep from the rows
/// (the rows' band starts at 225).
const TAB_LEFT: f32 = 80.0;
const TAB_RIGHT_MAX: f32 = 222.0;
/// Tabs' top (the title tab's), height and gap, in 640 × 480 units.
const TAB_TOP: f32 = 110.0;
const TAB_H: f32 = 40.0;
const TAB_GAP: f32 = 10.0;
/// XIIIWindow.Grey3Color: the text of a Yes / No box button without the focus
/// (XIIIMenuYesNoWindow.Paint).
const GREY3: [u8; 4] = [127, 127, 127, 255];

/// The mods of the folder, which are turned off and the conflicts of the checked ones: the
/// page's model, without drawing.
#[derive(Default, Debug)]
pub struct ModList {
    pub folder: Option<std::path::PathBuf>,
    pub mods: Vec<openxiii_mods::Listing>,
    /// Every mod of the folder as the game reads it (turned off or not), for the conflicts.
    loaded: Vec<openxiii_mods::Mod>,
    /// Every classic mod of the folder (turned off or not), for the conflicts.
    classic: Vec<openxiii_mods::classic::ClassicMod>,
    /// The classic mods also installed in the game folder, with their files there: one row each,
    /// whose box turns both copies on or off (openxiii_mods::installed::AtStart).
    pub copies: Vec<(String, Vec<String>)>,
    /// Conflicts between the checked mods.
    pub conflicts: Vec<openxiii_mods::Conflict>,
    /// What the game read at startup (None: no restart is ever asked for).
    pub at_start: Option<AtStart>,
}

impl ModList {
    /// Reads the Mods folder (`folder`; none: nothing to list), against what this run loaded.
    pub fn read(folder: Option<std::path::PathBuf>) -> ModList {
        Self::read_with(folder, at_start())
    }

    /// Reads the Mods folder against `at_start`, what the game read when it started.
    pub fn read_with(folder: Option<std::path::PathBuf>, at_start: Option<AtStart>) -> ModList {
        let mut mods = folder.as_deref().map(openxiii_mods::list_mods).unwrap_or_default();
        // Shown: the mods turned on first, then the others, by folder name with case ignored.
        mods.sort_by_cached_key(|m| (!m.enabled, m.folder_name.to_lowercase(), m.folder_name.clone()));
        let coop = openxiii_mods::Listing { folder_name: COOP_ENTRY.into(), name: "Co-op".into(), version: String::new(), enabled: coop_enabled(folder.as_deref()), kind: Default::default() };
        mods.insert(0, coop);
        let all = folder.as_deref().map(openxiii_mods::discover_all).unwrap_or_default();
        let mut l = ModList { folder, mods, loaded: all.mods, classic: all.classic, copies: Vec::new(), conflicts: Vec::new(), at_start };
        if let Some(start) = openxiii_mods::installed::at_start() {
            l.set_in_game(start.entries.clone());
            l.copies = start.copies.clone();
        }
        l.recompute();
        l
    }

    /// The rows of the changes made straight in the game folder become `entries`: a row already
    /// listed keeps its place (and its box), a new one comes last.
    pub fn set_in_game(&mut self, entries: Vec<openxiii_mods::installed::Entry>) {
        let disabled = self.folder.as_deref().map(openxiii_mods::read_disabled).unwrap_or_default();
        self.mods.retain(|m| !matches!(&m.kind, openxiii_mods::ListingKind::InGame(e) if !entries.iter().any(|n| n.id.eq_ignore_ascii_case(&e.id))));
        for e in entries {
            match self.mods.iter_mut().find(|m| m.folder_name.eq_ignore_ascii_case(&e.id)) {
                Some(row) => {
                    if e.always_on() {
                        row.enabled = true;
                    }
                    row.kind = openxiii_mods::ListingKind::InGame(e);
                }
                None => self.mods.push(openxiii_mods::Listing {
                    folder_name: e.id.clone(),
                    name: e.name.clone(),
                    version: String::new(),
                    enabled: e.always_on() || !openxiii_mods::is_disabled(&disabled, &e.id),
                    kind: openxiii_mods::ListingKind::InGame(e),
                }),
            }
        }
    }

    /// The game folder entry of row `i`, if it is one.
    fn in_game(&self, i: usize) -> Option<&openxiii_mods::installed::Entry> {
        match &self.mods.get(i)?.kind {
            openxiii_mods::ListingKind::InGame(e) => Some(e),
            _ => None,
        }
    }

    /// Row `i` cannot be turned off (a game folder entry with an overwritten file).
    pub fn always_on(&self, i: usize) -> bool {
        self.in_game(i).is_some_and(|e| e.always_on())
    }

    /// Conflicts of the checked mods, loaded in folder order as at startup.
    fn recompute(&mut self) {
        let on: Vec<openxiii_mods::Mod> =
            self.loaded.iter().filter(|m| self.mods.iter().any(|l| l.enabled && l.folder_name.eq_ignore_ascii_case(&m.folder_name))).cloned().collect();
        self.conflicts = openxiii_mods::find_conflicts(&on);
        // Classic mods that bring the same game file (the later folder's is read).
        let classic: Vec<openxiii_mods::classic::ClassicMod> =
            self.classic.iter().filter(|m| self.mods.iter().any(|l| l.enabled && l.folder_name.eq_ignore_ascii_case(&m.folder_name))).cloned().collect();
        if classic.len() > 1 {
            let names = openxiii_mods::installed::at_start().map(|s| openxiii_mods::installed::names_index(&openxiii_mods::installed::scan_game(&s.game))).unwrap_or_default();
            self.conflicts.extend(openxiii_mods::classic::overlay_files(&classic, &names).1);
        }
    }

    /// Turns mod `i` on or off, checks the conflicts again and writes the list of the mods
    /// turned off. The folder names already in the file that are not listed (a mod folder
    /// removed since) are kept.
    pub fn toggle(&mut self, i: usize) -> std::io::Result<()> {
        if self.always_on(i) {
            return Ok(());
        }
        let Some(m) = self.mods.get_mut(i) else { return Ok(()) };
        m.enabled = !m.enabled;
        self.recompute();
        let Some(folder) = &self.folder else { return Ok(()) };
        // The built-in entry is listed even without a Mods folder: the folder is made for its line.
        if !folder.is_dir() {
            std::fs::create_dir_all(folder)?;
        }
        let mut off: Vec<String> = openxiii_mods::read_disabled(folder)
            .into_iter()
            .filter(|d| !OLD_BUILTIN_LINES.iter().any(|o| d.eq_ignore_ascii_case(o)) && !self.mods.iter().any(|m| m.folder_name.eq_ignore_ascii_case(d)))
            .collect();
        off.extend(self.mods.iter().filter_map(off_line));
        openxiii_mods::write_disabled(folder, &off)
    }

    /// Row `i`'s box differs from what the game read at startup: a restart applies it.
    pub fn needs_restart(&self, i: usize) -> bool {
        let (Some(s), Some(m)) = (&self.at_start, self.mods.get(i)) else { return false };
        if self.always_on(i) {
            return false;
        }
        match m.folder_name.as_str() {
            COOP_ENTRY => m.enabled != s.coop,
            f => m.enabled != s.mods.iter().any(|l| l.eq_ignore_ascii_case(f)),
        }
    }

    /// Row `i` is a checked mod in conflict with another checked one (its "!").
    pub fn conflict_mark(&self, i: usize) -> bool {
        !self.conflicts_of(i).is_empty()
    }

    /// Row `i` is the built-in entry (Co-op).
    pub fn is_builtin(&self, i: usize) -> bool {
        self.mods.get(i).is_some_and(|m| builtin_name(&m.folder_name))
    }

    /// Number of built-in rows (first in the list).
    fn builtin_count(&self) -> usize {
        self.mods.iter().take_while(|m| builtin_name(&m.folder_name)).count()
    }

    /// Name shown on row `i` in language `lang`.
    fn shown_name(&self, i: usize, lang: &str) -> String {
        match self.mods.get(i) {
            Some(_) if self.is_builtin(i) => added_text::text(lang, Text::MenuCoop).to_string(),
            Some(_) if self.in_game(i).is_some_and(|e| e.is_other()) => added_text::text(lang, Text::InGameOther).to_string(),
            Some(m) => m.name.clone(),
            None => String::new(),
        }
    }

    /// Name shown for mod folder `folder` (its mod.toml name, else the folder).
    fn name_of<'a>(&'a self, folder: &'a str) -> &'a str {
        self.mods.iter().find(|m| m.folder_name.eq_ignore_ascii_case(folder)).map_or(folder, |m| m.name.as_str())
    }

    /// Conflicts of mod `i` (checked): the other mod's name, what both set, and whether this one
    /// wins (loaded later).
    pub fn conflicts_of(&self, i: usize) -> Vec<(&str, &str, bool)> {
        let Some(m) = self.mods.get(i).filter(|m| m.enabled) else { return Vec::new() };
        self.conflicts
            .iter()
            .filter(|c| c.involves(&m.folder_name))
            .map(|c| (self.name_of(c.other(&m.folder_name)), c.what.as_str(), c.second.eq_ignore_ascii_case(&m.folder_name)))
            .collect()
    }

    /// Description of mod `i` from its mod.toml (author, description), if any.
    /// `lang`: the game's language (added_text).
    fn about(&self, i: usize, lang: &str) -> String {
        let Some(l) = self.mods.get(i) else { return String::new() };
        let version = |author: Option<&str>| match author {
            Some(a) => fill(added_text::text(lang, Text::VersionBy), &[&l.version, a]) + ".",
            None => fill(added_text::text(lang, Text::Version), &[&l.version]) + ".",
        };
        let Some(m) = self.loaded.iter().find(|m| m.folder_name.eq_ignore_ascii_case(&l.folder_name)) else { return version(None) };
        let mut s = version(m.info.author.as_deref());
        if let Some(d) = &m.info.description {
            s.push(' ');
            s.push_str(d);
        }
        s
    }

    /// Paragraphs shown at the bottom of the box for mod `i`, before wrapping: its full name
    /// (cut with "..." in the list when long), its description, then its conflicts in red.
    fn details(&self, i: usize, lang: &str) -> Vec<(String, [u8; 4])> {
        if self.mods.get(i).is_none() {
            return Vec::new();
        }
        if self.is_builtin(i) {
            let about = format!("{}. {}", added_text::text(lang, Text::IncludedWithGame), added_text::text(lang, Text::CoopEntryAbout));
            let mut out = vec![(self.shown_name(i, lang), BLACK), (about, BLACK)];
            if self.needs_restart(i) {
                out.push((added_text::text(lang, Text::RestartNeededAbout).to_string(), RED));
            }
            return out;
        }
        let about = match (&self.mods[i].kind, self.in_game(i)) {
            (openxiii_mods::ListingKind::Classic { files }, _) => fill(added_text::text(lang, Text::ClassicAbout), &[&file_list(files)]),
            (_, Some(e)) if e.always_on() => fill(added_text::text(lang, Text::InGameAlwaysOnAbout), &[&file_list(&e.files())]),
            (_, Some(e)) => fill(added_text::text(lang, Text::InGameAbout), &[&file_list(&e.files())]),
            _ => self.about(i, lang),
        };
        let mut out = vec![(self.shown_name(i, lang), BLACK), (about, BLACK)];
        if let Some((_, copy)) = self.copies.iter().find(|(n, _)| n.eq_ignore_ascii_case(&self.mods[i].folder_name)) {
            out.push((fill(added_text::text(lang, Text::ClassicAlsoInGame), &[&file_list(copy)]), BLACK));
        }
        if self.needs_restart(i) {
            out.push((added_text::text(lang, Text::RestartNeededAbout).to_string(), RED));
        }
        for (other, what, wins) in self.conflicts_of(i) {
            let t = if wins { Text::ConflictThisWins } else { Text::ConflictOtherWins };
            out.push((fill(added_text::text(lang, t), &[other, &added_text::what(lang, what)]), RED));
        }
        out
    }
}

/// The files `files` for the text at the bottom of the box: the first ones, then how many more.
fn file_list(files: &[String]) -> String {
    const SHOWN: usize = 6;
    let mut s = files.iter().take(SHOWN).map(String::as_str).collect::<Vec<_>>().join(", ");
    if files.len() > SHOWN {
        s.push_str(&format!(" (+{})", files.len() - SHOWN));
    }
    s
}

/// Layout of the last frame, in screen pixels (for the mouse and fingers).
#[derive(Clone, Copy, Default)]
struct Set {
    back: [f32; 4],
    /// The tabs, in [`Tab::ALL`]'s order.
    tabs: [[f32; 4]; 2],
    msgbox: [f32; 4],
    /// Rows: left, top of the first, right, row step.
    rows: [f32; 4],
    row_h: f32,
    /// The INSTALL button of each Cut content row.
    install: [[f32; 4]; CUT_ROWS],
}

fn inside(r: [f32; 4], (x, y): (f32, f32)) -> bool {
    x >= r[0] && x < r[2] && y >= r[1] && y < r[3]
}

/// A press (mouse or finger) followed until release: where it started and the first row then.
#[derive(Clone, Copy)]
struct Press {
    start: (f32, f32),
    high: usize,
    slides: bool,
}

#[derive(Default)]
pub struct ModsPage {
    /// Page open over the main menu.
    pub open: bool,
    /// Tab shown.
    tab: Tab,
    list: ModList,
    choice: usize,
    high: usize,
    set: Set,
    mouse: (f32, f32),
    /// Where the page lies on the menus' page (Vm::added_page_screen: the menus at their own size
    /// give a page no larger than theirs, centred), and the width of the menus' page (the mouse
    /// cursor is drawn at the menus' size): `place_on`.
    origin: (f32, f32),
    menus_width: u32,
    /// Error of the last write (the system's message; shown on the page).
    error: Option<String>,
    /// Gamepads: previous state (edges); hidden from the game while open and until released.
    pad_before: ButtonsMenu,
    pad_mask: bool,
    /// Improved build: up / down held repeat like the other menus (the VM's menu_repeat.rs).
    pad_repeat: openxiii_vm::menu_repeat::DirectionRepeat,
    /// A mouse press taken by the page: its release too.
    click_taken: bool,
    press: Option<Press>,
    /// Touch screen: the finger followed by the page.
    finger: Option<u64>,
    /// Focus moves since the last [`ModsPage::take_ticks`]: each plays the menus' focus tick.
    ticks: u32,
    /// The row under the mouse at its last move (None: over no row).
    mouse_row: Option<usize>,
    /// The tab under the mouse at its last move (None: over no tab).
    mouse_tab: Option<Tab>,
    /// The mouse over an INSTALL button at its last move.
    mouse_install: bool,
    /// Focused row of the Cut content tab.
    cut_choice: usize,
    /// The install flow of the focused Cut content row.
    cut_state: CutState,
    /// How each Cut content row's level is in the Mods folder (read when the page opens and
    /// after an install or an uninstall; testing may set it).
    cut_installed: Vec<Installed>,
    /// The running install's news (cut_install.rs).
    cut_job: Option<std::sync::mpsc::Receiver<super::cut_install::Event>>,
    /// The message box's buttons: OK (or Yes), and No.
    ok: [f32; 4],
    no: [f32; 4],
    /// Yes / No box: the focus on No.
    no_focus: bool,
    /// The game quits and starts again (after an install or an uninstall, on OK).
    restart: bool,
    /// The game's text language at the last draw (the message boxes, the folder picker's title).
    lang: String,
    /// Tests: the Mods folder and the disc used instead of the real ones (no folder picker).
    #[cfg(test)]
    test_cut: Option<(std::path::PathBuf, std::path::PathBuf)>,
    /// The check of the game folder's files, while it runs (mod_setup::check_game_folder).
    game_check: Option<std::sync::mpsc::Receiver<Vec<openxiii_mods::installed::Entry>>>,
}

impl ModsPage {

    /// The game is to quit and start again (after the OK of an install or an uninstall): asked
    /// once.
    pub fn take_restart(&mut self) -> bool {
        std::mem::take(&mut self.restart)
    }

    /// Tab `tab` shown; a change of tab is a focus tick.
    fn select_tab(&mut self, tab: Tab) {
        if tab != self.tab {
            self.ticks += 1;
            self.tab = tab;
            self.press = None;
            self.mouse_row = None;
            self.mouse_tab = None;
            self.mouse_install = false;
        }
    }

    /// Opens the page on the mods of the Mods folder, always on the Mods tab.
    pub fn open(&mut self) {
        self.reopen(ModList::read(openxiii_mods::mods_folder()), openxiii_vm::mod_setup::check_game_folder());
    }

    /// The page opened afresh on `list`: Mods tab, first row; only the gamepads' state and the
    /// mouse are kept.
    fn reopen(&mut self, list: ModList, game_check: Option<std::sync::mpsc::Receiver<Vec<openxiii_mods::installed::Entry>>>) {
        let cut_installed = cut_installed(self.mods_dir().as_deref());
        #[cfg(test)]
        let test_cut = self.test_cut.take();
        // An install still running (the page was closed meanwhile) goes on, shown on its tab.
        let (cut_job, cut_state) = match self.cut_job.take() {
            Some(job) => (Some(job), std::mem::take(&mut self.cut_state)),
            None => (None, CutState::Idle),
        };
        *self = ModsPage {
            open: true,
            tab: Tab::Mods,
            list,
            game_check,
            cut_installed,
            cut_job,
            cut_state,
            pad_mask: true,
            pad_before: self.pad_before,
            mouse: self.mouse,
            #[cfg(test)]
            test_cut,
            ..Default::default()
        };
    }

    /// How Cut content row `i`'s level is in the Mods folder.
    fn installed_row(&self, i: usize) -> Installed {
        self.cut_installed.get(i).copied().unwrap_or(Installed::No)
    }

    /// Where the page is pointed at: the mouse, or the finger held down on the screen (None: a
    /// finger lifted).
    fn pointer(&self, mouse: (f32, f32)) -> Option<(f32, f32)> {
        match (self.finger, self.press) {
            (Some(_), Some(p)) => Some(p.start),
            (Some(_), None) => None,
            _ => Some(mouse),
        }
    }

    /// The tab pointed at among `tabs` (screen pixels).
    fn pointed_tab(&self, tabs: &[[f32; 4]], mouse: (f32, f32)) -> Option<Tab> {
        let at = self.pointer(mouse)?;
        Tab::ALL.iter().zip(tabs).find(|(_, r)| inside(**r, at)).map(|(t, _)| *t)
    }

    /// The button of the focused Cut content row pressed (Enter, A, a click or a tap): INSTALL
    /// asks for the build's folder (the system's folder picker) and builds the level on another
    /// thread; UNINSTALL asks to confirm. A level put in the Mods folder by other means has no
    /// button.
    fn install(&mut self) {
        if self.cut_state != CutState::Idle {
            return;
        }
        let entry = &CUT_ENTRIES[self.cut_choice.min(CUT_ROWS - 1)];
        let installed = self.installed_row(self.cut_choice);
        if installed != Installed::Otherwise {
            self.ticks += 1;
        }
        match installed {
            Installed::ByInstall => {
                self.no_focus = true;
                self.cut_state = CutState::ConfirmUninstall;
            }
            Installed::Otherwise => {}
            Installed::No => match self.mods_dir() {
                None => self.cut_state = CutState::Error(CutError::NoModsFolder),
                Some(mods) => match self.start_job(entry.item, mods) {
                    Some(job) => {
                        self.cut_job = Some(job);
                        self.cut_state = CutState::Choosing;
                    }
                    None => self.cut_state = CutState::Error(CutError::NoPicker),
                },
            },
        }
    }

    /// The Mods folder the Cut content levels go into.
    fn mods_dir(&self) -> Option<std::path::PathBuf> {
        #[cfg(test)]
        if let Some((mods, _)) = &self.test_cut {
            return Some(mods.clone());
        }
        openxiii_mods::mods_folder()
    }

    /// The install of `item` into `mods` started: the folder picker, then the install thread.
    fn start_job(&self, item: &'static openxiii_mods::cut_content::Item, mods: std::path::PathBuf) -> Option<std::sync::mpsc::Receiver<super::cut_install::Event>> {
        #[cfg(test)]
        if let Some((_, disc)) = &self.test_cut {
            return Some(super::cut_install::start(item, Some(disc.clone()), mods, None));
        }
        super::cut_install::start_with_picker(item, mods, added_text::text(&self.lang, Text::CutPickerTitle))
    }

    /// The running install's news: the progress bar, then the message box.
    fn poll_install(&mut self) {
        use super::cut_install::Event;
        let Some(job) = &self.cut_job else { return };
        loop {
            match job.try_recv() {
                Ok(Event::Progress(p)) => self.cut_state = CutState::Progress(p),
                Ok(Event::Cancelled) => {
                    self.cut_job = None;
                    self.cut_state = CutState::Idle;
                    return;
                }
                Ok(Event::Done(result)) => {
                    self.cut_job = None;
                    self.cut_state = match result {
                        Ok(_) => CutState::Done,
                        Err(e) => CutState::Error(e.into()),
                    };
                    self.cut_installed = cut_installed(self.mods_dir().as_deref());
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.cut_job = None;
                    self.cut_state = CutState::Error(CutError::Io("the install stopped".into()));
                    return;
                }
            }
        }
    }

    /// A button of the message box pressed: `yes` for OK and Yes. After an install or an
    /// uninstall the game restarts (desktop systems); Yes of the uninstall box removes what the
    /// install wrote.
    fn answer_message(&mut self, yes: bool) {
        self.ticks += 1;
        let state = std::mem::take(&mut self.cut_state);
        match state {
            CutState::Done | CutState::Uninstalled => self.restart = RESTARTS,
            CutState::ConfirmUninstall if yes => {
                let item = CUT_ENTRIES[self.cut_choice.min(CUT_ROWS - 1)].item;
                self.cut_state = match self.mods_dir() {
                    None => CutState::Error(CutError::NoModsFolder),
                    Some(mods) => match openxiii_mods::cut_content::uninstall(item, &mods) {
                        Ok(_) => CutState::Uninstalled,
                        Err(e) => CutState::Error(e.into()),
                    },
                };
                self.cut_installed = cut_installed(self.mods_dir().as_deref());
            }
            _ => {}
        }
    }

    /// The message box shown, if any (its title, text and buttons), in the game's language.
    fn message(&self) -> Option<(String, String, Buttons)> {
        self.cut_state.message(&CUT_ENTRIES[self.cut_choice.min(CUT_ROWS - 1)], &self.lang)
    }

    /// Focus on Cut content row `i`; a move to another row is a focus tick.
    fn focus_cut(&mut self, i: usize) {
        if i != self.cut_choice {
            self.ticks += 1;
        }
        self.cut_choice = i;
    }

    /// Focus on row `i`; a move to another row is a focus tick, as on the game's own buttons.
    fn focus_row(&mut self, i: usize) {
        if i != self.choice {
            self.ticks += 1;
        }
        self.choice = i;
    }

    /// The mouse over row `i`: the focus moves there with its tick, and coming back onto the
    /// focused row after the mouse was over no row ticks too (this page is OpenXIII's own: every
    /// entry onto a row ticks, the owner's choice).
    fn hover_row(&mut self, i: usize) {
        if i == self.choice && self.mouse_row.is_none() {
            self.ticks += 1;
        }
        self.focus_row(i);
    }

    /// Focus ticks to play since the last call (the game window plays them with the game's
    /// MnCurseur, openxiii_vm::menu_sounds).
    pub fn take_ticks(&mut self) -> u32 {
        std::mem::take(&mut self.ticks)
    }

    /// Rows of the list: the built-in entries and the mods (Mods tab), the cut levels (Cut
    /// content tab).
    fn rows(&self) -> usize {
        match self.tab {
            Tab::Mods => self.list.mods.len(),
            Tab::Cut => CUT_ROWS,
        }
    }

    fn toggle(&mut self) {
        self.error = self.list.toggle(self.choice).err().map(|e| e.to_string());
    }

    /// Paragraphs at the bottom of the box for the focused row, before wrapping: an error or the
    /// row's text, then the on / off help in grey.
    fn bottom_paragraphs(&self, lang: &str, gamepad: bool) -> Vec<(String, [u8; 4])> {
        let mut out: Vec<(String, [u8; 4])> = Vec::new();
        if self.tab == Tab::Cut {
            let e = &CUT_ENTRIES[self.cut_choice.min(CUT_ROWS - 1)];
            out.push((format!("{} ({})", e.name, e.item.map), BLACK));
            out.push((added_text::text(lang, e.about).to_string(), BLACK));
            match self.installed_row(self.cut_choice) {
                Installed::No => out.push((fill(added_text::text(lang, Text::CutInstallHelp), &[added_text::text(lang, Text::CutInstall)]), BLACK)),
                Installed::ByInstall => out.push((fill(added_text::text(lang, Text::CutUninstallHelp), &[added_text::text(lang, Text::CutUninstall)]), BLACK)),
                Installed::Otherwise => {}
            }
            out.push((added_text::text(lang, if gamepad { Text::HelpTabsPad } else { Text::HelpTabsKeys }).to_string(), GREY));
            return out;
        }
        if let Some(e) = &self.error {
            out.push((fill(added_text::text(lang, Text::CannotWrite), &[openxiii_mods::DISABLED_FILE, e]), RED));
        } else if self.choice < self.list.mods.len() {
            out.extend(self.list.details(self.choice, lang));
        }
        out.push((added_text::text(lang, if gamepad { Text::HelpPad } else { Text::HelpKeys }).to_string(), GREY));
        out.retain(|(t, _)| !t.trim().is_empty());
        out
    }

    /// Keeps the focused row on screen.
    fn follow(&mut self) {
        if self.choice < self.high {
            self.high = self.choice;
        } else if self.choice >= self.high + ROWS {
            self.high = self.choice + 1 - ROWS;
        }
    }

    /// Keyboard or gamepad key, page open. As on the Skills page, up from the first row goes to
    /// the last one and down from the last to the first.
    pub fn key(&mut self, k: Key) {
        let n = self.rows();
        // Message box: Enter / A press the focused button, Esc / B answer No (or OK); Left /
        // Right move between Yes and No.
        if let Some((_, _, buttons)) = self.message() {
            match k {
                Key::Toggle => self.answer_message(buttons == Buttons::Ok || !self.no_focus),
                Key::Back => self.answer_message(buttons == Buttons::Ok),
                Key::Left | Key::Right if buttons == Buttons::YesNo => {
                    self.no_focus = !self.no_focus;
                    self.ticks += 1;
                }
                _ => {}
            }
            return;
        }
        // An install running: only Esc / B (the page closes, the install goes on).
        if matches!(self.cut_state, CutState::Choosing | CutState::Progress(_)) {
            if k == Key::Back {
                self.open = false;
            }
            return;
        }
        match k {
            Key::Left => self.select_tab(Tab::Mods),
            Key::Right => self.select_tab(Tab::Cut),
            Key::Back => self.open = false,
            // Cut content: up / down move between the rows, Enter / A press the row's INSTALL.
            Key::Up if self.tab == Tab::Cut => self.focus_cut((self.cut_choice + CUT_ROWS - 1) % CUT_ROWS),
            Key::Down if self.tab == Tab::Cut => self.focus_cut((self.cut_choice + 1) % CUT_ROWS),
            Key::Toggle if self.tab == Tab::Cut => self.install(),
            _ if self.tab == Tab::Cut => return,
            Key::Up if n > 0 => self.focus_row((self.choice + n - 1) % n),
            Key::Down if n > 0 => self.focus_row((self.choice + 1) % n),
            Key::Toggle if n > 0 => self.toggle(),
            _ => {}
        }
        self.follow();
    }

    /// Row under screen point `pos`, if any.
    fn row_at(&self, pos: (f32, f32)) -> Option<usize> {
        let [left, top, right, step] = self.set.rows;
        if self.tab == Tab::Cut {
            // Every row shown: no scrolling.
            let k = ((pos.1 - top) / step).floor();
            return (pos.0 >= left && pos.0 < right && step > 0.0 && k >= 0.0 && (k as usize) < CUT_ROWS).then_some(k as usize);
        }
        if pos.0 < left || pos.0 >= right || step <= 0.0 {
            return None;
        }
        let k = ((pos.1 - top) / step).floor();
        // The row's band: half a step above and below its centre line.
        if k < 0.0 || k >= ROWS as f32 {
            return None;
        }
        let i = self.high + k as usize;
        (i < self.rows()).then_some(i)
    }

    /// A tap or a click released at `pos`: a row turns its mod on or off; Back closes the page
    /// (elsewhere on the page: nothing).
    fn tap(&mut self, pos: (f32, f32)) {
        if let Some((_, _, buttons)) = self.message() {
            if inside(self.ok, pos) {
                self.answer_message(true);
            } else if buttons == Buttons::YesNo && inside(self.no, pos) {
                self.answer_message(false);
            }
            return;
        }
        if inside(self.set.back, pos) {
            self.open = false;
        } else if let Some(&tab) = Tab::ALL.iter().find(|t| inside(self.set.tabs[t.index()], pos)) {
            self.select_tab(tab);
        } else if self.tab == Tab::Cut {
            if let Some(i) = self.set.install.iter().position(|r| inside(*r, pos)) {
                self.focus_cut(i);
                self.install();
            }
        } else if let Some(i) = self.row_at(pos) {
            self.focus_row(i);
            self.toggle();
        }
    }

    /// A press (or a finger) moved to `pos`: drags the list when it has more rows than shown.
    fn moves(&mut self, pos: (f32, f32)) {
        let step = self.set.row_h.max(1.0);
        let max = self.rows().saturating_sub(ROWS);
        if self.tab == Tab::Cut {
            // One row: nothing scrolls (the Mods tab keeps its own place in its list).
            if let Some(p) = &mut self.press {
                p.slides |= (pos.1 - p.start.1).abs() > step * 0.5 || (pos.0 - p.start.0).abs() > step * 0.5;
            }
            return;
        }
        if let Some(p) = &mut self.press {
            let dy = pos.1 - p.start.1;
            if !p.slides && (dy.abs() > step * 0.5 || (pos.0 - p.start.0).abs() > step * 0.5) {
                p.slides = true;
            }
            if p.slides {
                self.high = (p.high as f32 - dy / step).round().clamp(0.0, max as f32) as usize;
            }
        }
    }

    fn release(&mut self, pos: (f32, f32)) {
        if let Some(p) = self.press.take() {
            if !p.slides {
                self.tap(pos);
            }
        }
    }

    /// Mouse button, page open: a click on a row turns its mod on or off, on Back closes.
    pub fn click(&mut self, pressed: bool) -> bool {
        if !self.open {
            return std::mem::take(&mut self.click_taken) && !pressed;
        }
        if pressed {
            self.click_taken = true;
            self.press = Some(Press { start: self.mouse, high: self.high, slides: false });
            return true;
        }
        // The release of the click that opened the page (on the menu box) is the game's.
        if !std::mem::take(&mut self.click_taken) {
            return false;
        }
        self.release(self.mouse);
        true
    }

    /// Touch screen, page open: a tap acts as a click, a drag scrolls the list. True if the
    /// page takes the finger.
    pub fn touch(&mut self, id: u64, phase: Finger, pos: (f32, f32)) -> bool {
        let pos = (pos.0 - self.origin.0, pos.1 - self.origin.1);
        match phase {
            Finger::Pose if self.open && self.finger.is_none() => {
                self.finger = Some(id);
                self.press = Some(Press { start: pos, high: self.high, slides: false });
                true
            }
            Finger::Moves if self.finger == Some(id) => {
                self.moves(pos);
                true
            }
            Finger::Raised if self.finger == Some(id) => {
                self.finger = None;
                if self.open {
                    self.release(pos);
                }
                true
            }
            Finger::Cancels if self.finger == Some(id) => {
                self.finger = None;
                self.press = None;
                true
            }
            _ => false,
        }
    }

    /// Mouse wheel, page open.
    pub fn wheel(&mut self, notches: f32) {
        if self.tab == Tab::Cut {
            return;
        }
        let max = self.rows().saturating_sub(ROWS) as i32;
        self.high = (self.high as i32 - notches.round() as i32).clamp(0, max) as usize;
    }

    /// Gamepads: d-pad up / down, A toggles, B goes back, d-pad left / right and LB / RB change
    /// the tab. Returns whether the gamepads are hidden from the game this frame.
    pub fn pad(&mut self, b: ButtonsMenu) -> bool {
        let before = std::mem::replace(&mut self.pad_before, b);
        let held = [self.open && b.high, self.open && b.low_value, false, false];
        let repeats = self.pad_repeat.update(held, openxiii_vm::menu_repeat::clock());
        if self.open {
            if (b.high && !before.high) || repeats[0] {
                self.key(Key::Up);
            } else if (b.low_value && !before.low_value) || repeats[1] {
                self.key(Key::Down);
            } else if b.validate && !before.validate {
                self.key(Key::Toggle);
            } else if b.return_value && !before.return_value {
                self.key(Key::Back);
            } else if (b.left && !before.left) || (b.previous && !before.previous) {
                self.key(Key::Left);
            } else if (b.right && !before.right) || (b.next_one && !before.next_one) {
                self.key(Key::Right);
            }
        }
        if !self.open && b == ButtonsMenu::default() {
            self.pad_mask = false;
        }
        self.pad_mask
    }

    /// Draws the page on a `w` × `h` image when open (closed outside the main menu).
    pub fn draw(&mut self, vm: &mut Vm, w: u32, h: u32, gamepad: bool, quads: &mut Vec<HudDraw>) {
        if !self.open {
            return;
        }
        if vm.menu_main().is_none() {
            self.open = false;
            return;
        }
        self.draw_page(vm, w, h, gamepad, quads);
    }

    /// The page lies at `origin` on a menus' page `menus_width` pixels wide (the GUI's MouseX /
    /// MouseY and a finger are on that page): Vm::added_page_screen.
    pub fn place_on(&mut self, origin: (f32, f32), menus_width: u32) {
        (self.origin, self.menus_width) = (origin, menus_width);
    }

    pub(crate) fn draw_page(&mut self, vm: &mut Vm, w: u32, h: u32, gamepad: bool, quads: &mut Vec<HudDraw>) {
        // The game folder checked: its rows get the overwritten files.
        if let Some(entries) = self.game_check.as_ref().and_then(|r| r.try_recv().ok()) {
            self.game_check = None;
            self.list.set_in_game(entries);
        }
        self.poll_install();
        let (wf, hf) = (w as f32, h as f32);
        // fRatioX / fRatioY of the menus: 640 × 480 units stretched over the screen; the fonts
        // grow by whole steps.
        let (rx, ry) = (wf / 640.0, hf / 480.0);
        let s = (h / 480).max(1) as f32;
        // On the page (laid out on Vm::added_page_screen and placed with the menus); the cursor
        // as the menus draw it, moved from the menus' page onto this one.
        let (ox, oy) = self.origin;
        let cursor = vm.cursor_menu_page(if self.menus_width > 0 { self.menus_width } else { w }).map(|(p, tile)| {
            let tile = tile.map(|mut t| {
                openxiii_vm::gui::place_scaled(&mut t, 1.0, [-ox, -oy]);
                t
            });
            ((p.0 - ox, p.1 - oy), tile)
        });
        let mouse = cursor.as_ref().map_or(self.mouse, |c| c.0);
        let moved = mouse != self.mouse;
        self.mouse = mouse;
        if self.click_taken && moved {
            self.moves(mouse);
        }
        let px = |x: f32, y: f32, w: f32, h: f32| [x * rx, y * ry, (x + w) * rx, (y + h) * ry];

        quads.push(Vm::rectangle_free(0.0, 0.0, wf, hf, PAGE));
        let [ox, oy, lw, lh, bw, bh] = MSGBOX;
        msgbox_background(quads, px(ox, oy, bw, bh), lw * rx, lh * ry, wf, hf);
        self.set.msgbox = px(ox, oy, bw, bh);

        // The tabs, one under the other on the box's left edge where the Skills page has its
        // title tab, both always framed. The game's buttons (XIIIButton) are opaque with a black
        // frame and black text when they have the focus, half transparent (bGlassLook) when
        // they do not; they take the focus when watched (bFocusOnWatch) and have no pressed
        // look. The shown tab has the focus look and is open on the box. The other is white
        // with a full Grey3Color frame (so it closes the bands' lines it covers) and Grey3Color
        // text (the game's unfocused button text, XIIIMenuYesNoWindow.Paint); while the mouse
        // is over it (or a finger is down on it) it takes the focus look, the mouse entering it
        // playing the focus tick (XIIIGUIBaseButton.MouseEnter).
        let lang = vm.text_language().to_string();
        self.lang.clone_from(&lang);
        let tr = |t: Text| added_text::text(&lang, t);
        let (_, th) = text(vm, FONT, 0.0, 0.0, s, tr(Text::ModsTitle), BLACK, &mut Vec::new());
        let tabs = tab_layout(vm, s, rx, ry, &Tab::ALL.map(|t| tr(t.label())));
        let rects: Vec<[f32; 4]> = tabs.iter().map(|(r, _)| *r).collect();
        if moved && self.press.is_none() {
            let under = Tab::ALL.iter().zip(&rects).find(|(_, r)| inside(**r, mouse)).map(|(t, _)| *t);
            if under.is_some_and(|t| t != self.tab) && under != self.mouse_tab {
                self.ticks += 1;
            }
            self.mouse_tab = under;
        }
        let pointed = self.pointed_tab(&rects, mouse);
        for (k, (r, lines)) in tabs.iter().enumerate() {
            let shown = Tab::ALL[k] == self.tab;
            let focus = shown || pointed == Some(Tab::ALL[k]);
            button_box(quads, *r, focus);
            if shown {
                // Open on the box: no border on the side inside it.
                quads.push(Vm::rectangle_free(r[2] - 1.0, r[1], r[2] + 2.0, r[3], WHITE));
            }
            let lh = th * 0.95;
            let mut y = r[1] + (r[3] - r[1] - lh * lines.len() as f32) / 2.0 + (lh - th) / 2.0;
            for line in lines {
                let lw = width_of(vm, FONT, s, line);
                text(vm, FONT, r[0] + ((r[2] - r[0]) - lw) / 2.0, y, s, line, if focus { BLACK } else { GREY3 }, quads);
                y += lh;
            }
            self.set.tabs[k] = *r;
        }

        // Rows: centre line at 75 + 40 k; arrow at 230, check box at 260, name at 300.
        let step = 40.0 * ry;
        self.set.rows = [225.0 * rx, 55.0 * ry, (ox + bw) * rx, step];
        self.set.row_h = step;
        if self.tab == Tab::Mods {
            let n = self.list.mods.len();
            let rows = self.rows();
            self.high = self.high.min(rows.saturating_sub(ROWS));
            if moved && self.press.is_none() {
                let under = self.row_at(mouse);
                if let Some(i) = under {
                    self.hover_row(i);
                }
                self.mouse_row = under;
            }
            let right = (ox + bw - 10.0) * rx;
            // No mod besides the built-in entries: the message on the row below them, from the
            // rows' left side (the tabs stand left of it).
            let builtin = self.list.builtin_count();
            let no_mods = match &self.list.folder {
                Some(f) if f.is_dir() => tr(Text::NoMods),
                _ => tr(Text::NoModsFolder),
            };
            if n == builtin && self.high == 0 {
                text(vm, FONT, ROW_LEFT * rx, (75.0 + 40.0 * builtin as f32) * ry - th / 2.0, s, no_mods, BLACK, quads);
            }
            for k in 0..ROWS.min(rows.saturating_sub(self.high)) {
                let i = self.high + k;
                let yc = (75.0 + 40.0 * k as f32) * ry;
                let cell = |x: f32| [x * rx, yc - 10.0 * ry, (x + 20.0) * rx, yc + 10.0 * ry];
                if i == self.choice {
                    let a = cell(230.0);
                    quads.push(Vm::rectangle_free(a[0], a[1], a[2], a[3], WHITE));
                    match vm.texture_free(ARROW_TEX, a[0], a[1], a[2], a[3], WHITE) {
                        Some(t) => quads.push(t),
                        None => {
                            text(vm, FONT, a[0] + 4.0 * rx, yc - th / 2.0, s, ">", BLACK, quads);
                        }
                    }
                }
                let b = cell(260.0);
                bordered(quads, b, WHITE);
                let m = &self.list.mods[i];
                if m.enabled {
                    match vm.texture_free(VALID_TEX, b[0], b[1], b[2], b[3], BLACK) {
                        Some(t) => quads.push(t),
                        None => {
                            text(vm, FONT, b[0] + 4.0 * rx, yc - th / 2.0, s, "X", BLACK, quads);
                        }
                    }
                }
                let enabled = m.enabled;
                let conflicts = self.list.conflicts_of(i);
                let builtin = self.list.is_builtin(i);
                // A mod in conflict: a red "!" between its box and its name.
                if self.list.conflict_mark(i) {
                    text(vm, FONT, 284.0 * rx, yc - th / 2.0, s, "!", RED, quads);
                }
                // The line under the name: "Restart needed" and the first conflict in red, else the
                // built-in tag in grey.
                let mut below: Vec<String> = Vec::new();
                if self.list.needs_restart(i) {
                    below.push(tr(Text::RestartNeeded).to_string());
                }
                if let Some((other, what, _)) = conflicts.first() {
                    let more = if conflicts.len() > 1 { fill(tr(Text::ConflictMore), &[&(conflicts.len() - 1).to_string()]) } else { String::new() };
                    below.push(fill(tr(Text::ConflictShort), &[other, &added_text::what(&lang, what)]) + &more);
                }
                let tag = match (&m.kind, self.list.always_on(i)) {
                    _ if builtin => tr(Text::IncludedWithGame),
                    (openxiii_mods::ListingKind::Classic { .. }, _) => tr(Text::ClassicTag),
                    (openxiii_mods::ListingKind::InGame(_), true) => tr(Text::InGameAlwaysOnTag),
                    (openxiii_mods::ListingKind::InGame(_), false) => tr(Text::InGameTag),
                    _ => "",
                };
                let (below, below_color) = match below.is_empty() {
                    false => (below.join(" - "), RED),
                    true => (tag.to_string(), GREY),
                };
                let name = fit(vm, FONT, s, &self.list.shown_name(i, &lang), right - 300.0 * rx);
                // With a line below it, the name moves up to leave room for it.
                let ny = if below.is_empty() { yc - th / 2.0 } else { yc - th + 2.0 * ry };
                text(vm, FONT, 300.0 * rx, ny, s, &name, if enabled { BLACK } else { GREY }, quads);
                if !below.is_empty() {
                    let line = fit(vm, SMALL_FONT, s, &below, right - 300.0 * rx);
                    text(vm, SMALL_FONT, 300.0 * rx, yc + 2.0 * ry, s, &line, below_color, quads);
                }
            }
            // "more above" / "more below": in the left column of the box, where no row text goes
            // (the arrow starts at 230, the names at 260 and 300).
            if self.high > 0 {
                let (x, y) = more_label_at(true, rx, ry);
                text(vm, SMALL_FONT, x, y, s, tr(Text::MoreAbove), GREY, quads);
            }
            if self.high + ROWS < rows {
                let (x, y) = more_label_at(false, rx, ry);
                text(vm, SMALL_FONT, x, y, s, tr(Text::MoreBelow), GREY, quads);
            }
        } else {
            self.draw_cut_rows(vm, s, rx, ry, th, mouse, moved, &lang, quads);
        }

        // Back tab, across the bottom edge of the box (taps and clicks; Esc / B too).
        // "Back" is the original game's word ([XIIIWindow] BackText of XIDInterf), in capitals.
        let word = vm.original_text("XIIIWindow", "BackText", "XIDInterf").unwrap_or_else(|| "Back".into()).to_uppercase();
        let back = back_label(&word, gamepad);
        let (tab, kh) = back_tab(vm, &back, s, rx, ry);
        self.set.back = tab;
        bordered(quads, tab, if inside(tab, mouse) { [225, 225, 225, 255] } else { WHITE });
        text(vm, FONT, tab[0] + 15.0 * rx, tab[1] + (tab[3] - tab[1] - kh) / 2.0, s, &back, BLACK, quads);

        // Text of the focused row at the bottom of the box, wrapped around the Back tab and made
        // smaller when it needs more room than the box has: no line is ever dropped.
        let paragraphs = self.bottom_paragraphs(&lang, gamepad);
        for l in bottom_layout(vm, s, &BottomArea::of(rx, ry, tab), &paragraphs) {
            text(vm, SMALL_FONT, l.x, l.y, l.scale, &l.text, l.color, quads);
        }
        if let Some((title, body, buttons)) = self.message() {
            self.draw_message(vm, s, rx, ry, &title, &body, buttons, mouse, moved, quads);
        }
        if let Some((_, Some(tile))) = cursor {
            quads.push(tile);
        }
    }

    /// A message box over the page, in the look of the game's Yes / No box
    /// (XIIIMenuYesNoWindow: FondMenu with a border, the text centred in black, the focused
    /// button bordered with black text, the other one without border in Grey3Color, the mouse
    /// over a button giving it the focus), wider for the texts: title, text, then OK or Yes / No.
    #[allow(clippy::too_many_arguments)]
    fn draw_message(&mut self, vm: &mut Vm, s: f32, rx: f32, ry: f32, title: &str, body: &str, buttons: Buttons, mouse: (f32, f32), moved: bool, quads: &mut Vec<HudDraw>) {
        let b = [170.0 * rx, 150.0 * ry, 470.0 * rx, 330.0 * ry];
        bordered(quads, b, WHITE);
        let (tw, th) = text(vm, FONT, 0.0, 0.0, s, title, BLACK, &mut Vec::new());
        let cx = (b[0] + b[2]) / 2.0;
        text(vm, FONT, cx - tw / 2.0, b[1] + 20.0 * ry, s, title, BLACK, quads);
        // The text, cut at the spaces into lines as wide as the box less its margins.
        let room = b[2] - b[0] - 40.0 * rx;
        let mut lines: Vec<String> = Vec::new();
        for word in body.split_whitespace() {
            // French puts a space before ? ! : ; and %: the mark stays with the word before it.
            let mark = matches!(word, "?" | "!" | ":" | ";" | "%");
            match lines.last_mut() {
                Some(l) if mark || width_of(vm, SMALL_FONT, s, &format!("{l} {word}")) <= room => {
                    l.push(' ');
                    l.push_str(word);
                }
                _ => lines.push(word.to_string()),
            }
        }
        let (_, sh) = text(vm, SMALL_FONT, 0.0, 0.0, s, "A", BLACK, &mut Vec::new());
        let mut y = b[1] + 20.0 * ry + th + 20.0 * ry;
        for l in &lines {
            let lw = width_of(vm, SMALL_FONT, s, l);
            text(vm, SMALL_FONT, cx - lw / 2.0, y, s, l, BLACK, quads);
            y += sh;
        }
        // The buttons on the box's bottom line: OK alone (so focused), or Yes and No, in the
        // original game's words (XIDInterf: the Yes / No box's, the password box's OK), in capitals.
        let word = |vm: &mut Vm, section: &str, key: &str, fallback: &str| vm.original_text(section, key, "XIDInterf").unwrap_or_else(|| fallback.into()).to_uppercase();
        let labels: Vec<String> = match buttons {
            Buttons::Ok => vec![word(vm, "XIIIMenuEnterPasswordWindow", "OKText", "OK")],
            Buttons::YesNo => vec![word(vm, "XIIIMenuYesNoWindow", "YesText", "YES"), word(vm, "XIIIMenuYesNoWindow", "NoText", "NO")],
        };
        let n = labels.len() as f32;
        let mut rects = Vec::new();
        for (i, label) in labels.iter().enumerate() {
            let (kw, _) = text(vm, FONT, 0.0, 0.0, s, label, BLACK, &mut Vec::new());
            let w = (kw + 30.0 * rx).max(70.0 * rx);
            let x = cx + (i as f32 - (n - 1.0) / 2.0) * 110.0 * rx;
            rects.push([x - w / 2.0, b[3] - 50.0 * ry, x + w / 2.0, b[3] - 20.0 * ry]);
        }
        if buttons == Buttons::YesNo && moved {
            if let Some(i) = rects.iter().position(|r| inside(*r, mouse)) {
                if (i == 1) != self.no_focus {
                    self.no_focus = i == 1;
                    self.ticks += 1;
                }
            }
        }
        for (i, (label, r)) in labels.iter().zip(&rects).enumerate() {
            let focus = buttons == Buttons::Ok || (i == 1) == self.no_focus;
            let (kw, kh) = text(vm, FONT, 0.0, 0.0, s, label, BLACK, &mut Vec::new());
            if focus {
                bordered(quads, *r, WHITE);
            }
            text(vm, FONT, (r[0] + r[2]) / 2.0 - kw / 2.0, r[1] + (r[3] - r[1] - kh) / 2.0, s, label, if focus { BLACK } else { GREY3 }, quads);
        }
        self.ok = rects[0];
        self.no = rects.get(1).copied().unwrap_or([0.0; 4]);
    }

    /// The Cut content tab's rows, from [`CUT_ENTRIES`], laid out like the mods' (arrow on the
    /// focused row) without a check box: the name, the map small and grey under it, then the
    /// build it needs; INSTALL at the right of each row.
    #[allow(clippy::too_many_arguments)]
    fn draw_cut_rows(&mut self, vm: &mut Vm, s: f32, rx: f32, ry: f32, th: f32, mouse: (f32, f32), moved: bool, lang: &str, quads: &mut Vec<HudDraw>) {
        let tr = |t: Text| added_text::text(lang, t);
        let step = CUT_STEP * ry;
        self.set.rows[3] = step;
        self.set.row_h = step;
        if moved && self.press.is_none() {
            let under = self.row_at(mouse);
            if let Some(i) = under {
                self.focus_cut(i);
            }
            self.mouse_row = under;
        }
        let right = (MSGBOX[0] + MSGBOX[4] - 10.0) * rx;
        let (_, kh) = text(vm, FONT, 0.0, 0.0, s, tr(Text::CutInstall), BLACK, &mut Vec::new());
        let (_, sh) = text(vm, SMALL_FONT, 0.0, 0.0, s, "Bar01", BLACK, &mut Vec::new());
        let pointer = self.pointer(mouse);
        let mut over_any = false;
        for (k, e) in CUT_ENTRIES.iter().enumerate() {
            let yc = 55.0 * ry + step * (k as f32 + 0.5);
            let top = yc - (th + 2.0 * sh) / 2.0;
            let installed = self.installed_row(k);
            let progress = match self.cut_state {
                CutState::Choosing if k == self.cut_choice => Some(0.0),
                CutState::Progress(p) if k == self.cut_choice => Some(p),
                _ => None,
            };
            // The row's button: INSTALL, or UNINSTALL once installed (none for a level put in
            // the Mods folder by other means).
            let label = match installed {
                Installed::No => Some(tr(Text::CutInstall)),
                Installed::ByInstall => Some(tr(Text::CutUninstall)),
                Installed::Otherwise => None,
            };
            let mut room_right = right;
            self.set.install[k] = [0.0; 4];
            if let Some(p) = progress {
                // The level being built: a bar in place of INSTALL, the step written under it.
                let bar = [right - 150.0 * rx, top + th * 0.25, right, top + th * 0.75];
                bordered(quads, bar, WHITE);
                quads.push(Vm::rectangle_free(bar[0], bar[1], bar[0] + (bar[2] - bar[0]) * p.clamp(0.0, 1.0), bar[3], BLACK));
                let line = if self.cut_state == CutState::Choosing {
                    tr(Text::CutChoosing).to_string()
                } else {
                    fill(tr(Text::CutBuilding), &[&(p * 100.0).floor().to_string()])
                };
                let lw = width_of(vm, SMALL_FONT, s, &line);
                text(vm, SMALL_FONT, right - lw, top + th, s, &line, GREY, quads);
                room_right = bar[0].min(right - lw);
            } else if let Some(label) = label {
                // Beside the name and map lines (the build line below runs the row's whole
                // width), a button in the tabs' states: framed in Grey3Color with Grey3Color
                // text, the focus look (black frame and text) while the mouse is over it or a
                // finger is down on it, the mouse entering it playing the tick.
                let (kw, _) = text(vm, FONT, 0.0, 0.0, s, label, BLACK, &mut Vec::new());
                let button = [right - kw - 30.0 * rx, top, right, top + th + sh];
                room_right = button[0];
                over_any |= inside(button, mouse);
                let focus = pointer.is_some_and(|at| inside(button, at));
                button_box(quads, button, focus);
                text(vm, FONT, button[0] + 15.0 * rx, button[1] + (button[3] - button[1] - kh) / 2.0, s, label, if focus { BLACK } else { GREY3 }, quads);
                self.set.install[k] = button;
            }
            if k == self.cut_choice {
                let a = [230.0 * rx, yc - 10.0 * ry, 250.0 * rx, yc + 10.0 * ry];
                quads.push(Vm::rectangle_free(a[0], a[1], a[2], a[3], WHITE));
                match vm.texture_free(ARROW_TEX, a[0], a[1], a[2], a[3], WHITE) {
                    Some(t) => quads.push(t),
                    None => {
                        text(vm, FONT, a[0] + 4.0 * rx, yc - th / 2.0, s, ">", BLACK, quads);
                    }
                }
            }
            let room = room_right - 10.0 * rx - 260.0 * rx;
            let mut y = top;
            let name = fit(vm, FONT, s, e.name, room);
            text(vm, FONT, 260.0 * rx, y, s, &name, BLACK, quads);
            y += th;
            let map = fit(vm, SMALL_FONT, s, e.item.map, room);
            text(vm, SMALL_FONT, 260.0 * rx, y, s, &map, GREY, quads);
            y += sh;
            if installed != Installed::No {
                text(vm, SMALL_FONT, 260.0 * rx, y, s, tr(Text::CutInstalled), GREY, quads);
            } else {
                // A little below the button's frame, which ends where this line would start.
                let requires = fit(vm, SMALL_FONT, s, tr(e.requires), right - 260.0 * rx);
                text(vm, SMALL_FONT, 260.0 * rx, y + 4.0 * ry, s, &requires, BLACK, quads);
            }
        }
        if moved && self.press.is_none() {
            if over_any && !self.mouse_install {
                self.ticks += 1;
            }
            self.mouse_install = over_any;
        }
    }
}

/// The tabs on the box's left edge, in screen pixels, each with its label's lines: one under the
/// other from the title tab's place, all as wide as the widest label (with the title tab's 20
/// units each side, less for a word too wide), never into the rows (from 225). A label too wide is
/// written on two lines, cut at the space nearest its middle, and the tab grows to hold them.
fn tab_layout(vm: &mut Vm, s: f32, rx: f32, ry: f32, labels: &[&str]) -> Vec<([f32; 4], Vec<String>)> {
    // The title tab's margins (20 units each side), down to 4 for a word that needs it.
    let full = (TAB_RIGHT_MAX - TAB_LEFT) * rx;
    let room = full - 8.0 * rx;
    let (_, th) = text(vm, FONT, 0.0, 0.0, s, "MODS", BLACK, &mut Vec::new());
    let split = |vm: &mut Vm, label: &str| -> Vec<String> {
        if width_of(vm, FONT, s, label) <= room || !label.contains(' ') {
            return vec![fit(vm, FONT, s, label, room)];
        }
        let middle = label.len() / 2;
        let cut = label.match_indices(' ').map(|(i, _)| i).min_by_key(|&i| i.abs_diff(middle)).unwrap_or(0);
        [&label[..cut], &label[cut + 1..]].iter().map(|l| fit(vm, FONT, s, l.trim(), room)).collect()
    };
    let lines: Vec<Vec<String>> = labels.iter().map(|&l| split(vm, l)).collect();
    let widest = lines.iter().flatten().map(|l| width_of(vm, FONT, s, l)).fold(0.0f32, f32::max);
    let pad = (20.0 * rx).min((full - widest) / 2.0);
    let (left, right) = (TAB_LEFT * rx, (TAB_LEFT * rx + widest + 2.0 * pad).min(TAB_RIGHT_MAX * rx));
    let mut top = TAB_TOP * ry;
    lines
        .into_iter()
        .map(|l| {
            let h = (TAB_H * ry).max(th * 0.95 * l.len() as f32 + 10.0 * ry);
            let r = [left, top, right, top + h];
            top += h + TAB_GAP * ry;
            (r, l)
        })
        .collect()
}

/// UCanvas::DrawMsgboxBackground (the canvas.rs native) with `only_center` false:
/// the white box `b` outlined in black, and the white bands outlined in black around it (`lw`,
/// `lh` wide) out to the screen's edges, as the Skills page draws it.
fn msgbox_background(quads: &mut Vec<HudDraw>, b: [f32; 4], lw: f32, lh: f32, clip_x: f32, clip_y: f32) {
    let [ox, oy, x2, y2] = b;
    let (w, h) = (x2 - ox, y2 - oy);
    let rect = |q: &mut Vec<HudDraw>, x: f32, y: f32, xl: f32, yl: f32, c: [u8; 4]| q.push(Vm::rectangle_free(x, y, x + xl, y + yl, c));
    let low = clip_y * 0.95 - oy;
    rect(quads, 0.0, oy - lh - 2.0, clip_x, lh + 4.0, BLACK);
    rect(quads, w + ox - 2.0, oy, lw + 4.0, h, BLACK);
    rect(quads, ox, h + oy - 2.0, clip_x - ox, lh + 4.0, BLACK);
    rect(quads, ox - lw - 2.0, oy, lw + 4.0, low, BLACK);
    rect(quads, 0.0, oy - lh, clip_x, lh, WHITE);
    rect(quads, w + ox, oy, lw, h, WHITE);
    rect(quads, ox, h + oy, clip_x - ox, lh, WHITE);
    rect(quads, ox - lw, oy, lw, low, WHITE);
    rect(quads, ox, oy, w, h, WHITE);
    rect(quads, ox - 1.0, oy - 1.0, w + 2.0, 2.0, BLACK);
    rect(quads, ox - 1.0, oy - 1.0, 2.0, h + 2.0, BLACK);
    rect(quads, ox - 1.0, h + oy - 1.0, w + 2.0, 2.0, BLACK);
    rect(quads, w + ox - 1.0, oy - 1.0, 2.0, h + 2.0, BLACK);
}

/// Where "more above" (`above`) or "more below" is written, in screen pixels: the left column
/// of the box, beside the first and the last row shown.
fn more_label_at(above: bool, rx: f32, ry: f32) -> (f32, f32) {
    let y = if above { 62.0 } else { 62.0 + 40.0 * (ROWS - 1) as f32 };
    (130.0 * rx, y * ry)
}

/// Left side of the arrow of the focused row (230), the leftmost thing a row draws.
const ROW_LEFT: f32 = 230.0;

/// Label of the Back tab: the game's word and the key or button that does the same.
fn back_label(word: &str, gamepad: bool) -> String {
    if gamepad {
        format!("{word} (B)")
    } else if cfg!(target_os = "android") {
        word.to_string()
    } else {
        format!("{word} [Esc]")
    }
}

/// The Back tab across the bottom edge of the box, in screen pixels, and its text's height.
fn back_tab(vm: &mut Vm, label: &str, s: f32, rx: f32, ry: f32) -> ([f32; 4], f32) {
    let [_, oy, _, _, bw, bh] = MSGBOX;
    let ox = MSGBOX[0];
    let (kw, kh) = text(vm, FONT, 0.0, 0.0, s, label, BLACK, &mut Vec::new());
    ([(ox + bw - 10.0) * rx - kw - 30.0 * rx, (oy + bh - 15.0) * ry, (ox + bw - 10.0) * rx, (oy + bh + 15.0) * ry], kh)
}

/// Where the text of the focused row goes, in screen pixels: from under the list (342) to the
/// box's bottom edge, the whole width of the box above the Back tab and up to the tab beside it.
/// The menus are 640 × 480 units stretched over the window while the fonts only grow by whole
/// steps (one step up to 959 pixels high), so the number of lines that fit changes with the
/// window: the layout is made in pixels, with the text measured.
#[derive(Clone, Copy, Debug)]
struct BottomArea {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    tab: [f32; 4],
    /// Gap kept from the tab.
    gap: f32,
}

impl BottomArea {
    fn of(rx: f32, ry: f32, tab: [f32; 4]) -> BottomArea {
        let [ox, oy, _, _, bw, bh] = MSGBOX;
        BottomArea { left: 130.0 * rx, top: 342.0 * ry, right: (ox + bw - 10.0) * rx, bottom: (oy + bh) * ry - 3.0 * ry, tab, gap: 8.0 * rx }
    }

    /// Right end of a line from `y` to `y + h`: the box's, or the tab's left side less the gap
    /// when the line is beside the tab.
    fn right_at(&self, y: f32, h: f32) -> f32 {
        if y + h > self.tab[1] - 2.0 && y < self.tab[3] + 2.0 {
            self.right.min(self.tab[0] - self.gap)
        } else {
            self.right
        }
    }
}

/// One line of the text at the bottom of the box, in screen pixels.
#[derive(Clone, Debug)]
struct BottomLine {
    x: f32,
    y: f32,
    /// Width of the text drawn.
    width: f32,
    /// Width the line had room for.
    room: f32,
    height: f32,
    scale: f32,
    text: String,
    color: [u8; 4],
}

/// Sizes of the text tried, from the menus' own down: the first where every line fits.
const BOTTOM_SCALES: [f32; 5] = [1.0, 0.9, 0.8, 0.7, 0.6];

/// The paragraphs laid out in `area`: wrapped at spaces (a word wider than a line, such as a
/// file path, goes on over the next lines), at the largest size where all of them fit. Only a
/// text too long even at the smallest size (a mod's own description) ends with "...".
fn bottom_layout(vm: &mut Vm, s: f32, area: &BottomArea, paragraphs: &[(String, [u8; 4])]) -> Vec<BottomLine> {
    for (k, f) in BOTTOM_SCALES.iter().enumerate() {
        let last = k + 1 == BOTTOM_SCALES.len();
        if let Some(lines) = bottom_lines(vm, s * f, area, paragraphs, last) {
            return lines;
        }
    }
    Vec::new()
}

/// Height of a line of the small font at scale `scale`.
fn small_line_height(vm: &mut Vm, scale: f32) -> f32 {
    let (_, h) = text(vm, SMALL_FONT, 0.0, 0.0, scale, "Ag", BLACK, &mut Vec::new());
    h.max(6.0 * scale)
}

/// The paragraphs at scale `scale`; None if they do not all fit (unless `last`: then the last
/// line that fits ends with "...").
fn bottom_lines(vm: &mut Vm, scale: f32, area: &BottomArea, paragraphs: &[(String, [u8; 4])], last: bool) -> Option<Vec<BottomLine>> {
    let sh = small_line_height(vm, scale);
    let mut out: Vec<BottomLine> = Vec::new();
    let mut y = area.top;
    for (paragraph, color) in paragraphs {
        let mut words: std::collections::VecDeque<String> = paragraph.split_whitespace().map(String::from).collect();
        let mut line = String::new();
        loop {
            let width = area.right_at(y, sh) - area.left;
            let word = words.pop_front();
            if let Some(w) = &word {
                let candidate = if line.is_empty() { w.clone() } else { format!("{line} {w}") };
                if width_of(vm, SMALL_FONT, scale, &candidate) <= width {
                    line = candidate;
                    continue;
                }
                if line.is_empty() {
                    // A word wider than the line: as much of it as fits, the rest on the next.
                    let (head, rest) = split_word(vm, scale, w, width);
                    line = head;
                    words.push_front(rest);
                } else {
                    words.push_front(w.clone());
                }
            } else if line.is_empty() {
                break;
            }
            if y + sh > area.bottom {
                if !last {
                    return None;
                }
                if let Some(l) = out.last_mut() {
                    l.text = fit(vm, SMALL_FONT, scale, &format!("{} ...", l.text), l.room);
                    l.width = width_of(vm, SMALL_FONT, scale, &l.text);
                }
                return Some(out);
            }
            let text_width = width_of(vm, SMALL_FONT, scale, &line);
            out.push(BottomLine { x: area.left, y, width: text_width, room: width, height: sh, scale, text: std::mem::take(&mut line), color: *color });
            y += sh;
            if word.is_none() {
                break;
            }
        }
    }
    Some(out)
}

/// The longest start of `word` that fits in `width` (one character at least), and the rest.
fn split_word(vm: &mut Vm, scale: f32, word: &str, width: f32) -> (String, String) {
    let chars: Vec<char> = word.chars().collect();
    let mut n = 1;
    while n < chars.len() && width_of(vm, SMALL_FONT, scale, &chars[..n + 1].iter().collect::<String>()) <= width {
        n += 1;
    }
    (chars[..n].iter().collect(), chars[n..].iter().collect())
}

/// A framed button of the page (the tabs, INSTALL), white and opaque: with the focus, the game's
/// focused XIIIButton (black border); without it, a Grey3Color frame.
fn button_box(quads: &mut Vec<HudDraw>, r: [f32; 4], focus: bool) {
    if focus {
        bordered(quads, r, WHITE);
        return;
    }
    let (x1, y1, x2, y2) = (r[0] - 2.0, r[1] - 2.0, r[2] + 2.0, r[3] + 2.0);
    quads.push(Vm::rectangle_free(r[0], r[1], r[2], r[3], WHITE));
    quads.push(Vm::rectangle_free(x1, y1, x2, r[1], GREY3));
    quads.push(Vm::rectangle_free(x1, r[3], x2, y2, GREY3));
    quads.push(Vm::rectangle_free(x1, r[1], r[0], r[3], GREY3));
    quads.push(Vm::rectangle_free(r[2], r[1], x2, r[3], GREY3));
}

/// A rectangle of colour `c` with the menus' black border (bUseBorder).
fn bordered(quads: &mut Vec<HudDraw>, r: [f32; 4], c: [u8; 4]) {
    quads.push(Vm::rectangle_free(r[0] - 2.0, r[1] - 2.0, r[2] + 2.0, r[3] + 2.0, BLACK));
    quads.push(Vm::rectangle_free(r[0], r[1], r[2], r[3], c));
}

/// Text in font `font` (the menu font if missing) at (x, y), scaled `s` times; its scaled width
/// and height.
#[allow(clippy::too_many_arguments)]
fn text(vm: &mut Vm, font: &str, x: f32, y: f32, s: f32, t: &str, color: [u8; 4], quads: &mut Vec<HudDraw>) -> (f32, f32) {
    let (mut cases, mut tw, mut th) = vm.scaled_text(font, x, y, s, t, color);
    if cases.is_empty() && font != FONT && !t.is_empty() {
        (cases, tw, th) = vm.scaled_text(FONT, x, y, s, t, color);
    }
    quads.extend(cases);
    (tw, th)
}

fn width_of(vm: &mut Vm, font: &str, s: f32, t: &str) -> f32 {
    text(vm, font, 0.0, 0.0, s, t, WHITE, &mut Vec::new()).0
}

/// `t` cut with "..." to fit in `width` pixels.
fn fit(vm: &mut Vm, font: &str, s: f32, t: &str, width: f32) -> String {
    if width_of(vm, font, s, t) <= width {
        return t.to_string();
    }
    let mut cut: String = t.to_string();
    while !cut.is_empty() {
        cut.pop();
        let c = format!("{}...", cut.trim_end());
        if width_of(vm, font, s, &c) <= width {
            return c;
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_mod(root: &std::path::Path, folder: &str, name: &str, extra: &str) {
        let dir = root.join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(openxiii_mods::MANIFEST), format!("[mod]\nname = \"{name}\"\nversion = \"1.0\"\n{extra}")).unwrap();
    }

    fn temp(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("oxiii-mods-page-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// Turning a mod off and on rewrites the list the next launch reads; a folder already listed
    /// but gone is kept.
    #[test]
    fn toggle_writes_the_disabled_list() {
        let dir = temp("toggle");
        write_mod(&dir, "alpha", "Alpha", "");
        write_mod(&dir, "beta", "Beta", "");
        openxiii_mods::write_disabled(&dir, &["gone".into()]).unwrap();
        let mut l = ModList::read(Some(dir.clone()));
        assert_eq!(l.mods.iter().map(|m| (m.name.as_str(), m.enabled)).collect::<Vec<_>>(), [("Co-op", true), ("Alpha", true), ("Beta", true)]);
        l.toggle(2).unwrap();
        assert_eq!(openxiii_mods::read_disabled(&dir), ["gone", "beta"]);
        assert_eq!(openxiii_mods::discover(&dir).mods.len(), 1);
        l.toggle(2).unwrap();
        assert_eq!(openxiii_mods::read_disabled(&dir), ["gone"]);
        assert!(ModList::read(Some(dir.clone())).mods.iter().all(|m| m.enabled));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A classic XIII mod is listed under its folder name with its files; the changes made
    /// straight in the XIII folder come last: a row of added files turns off like a mod (its
    /// line in the list of mods turned off), a row with an overwritten file stays on and asks
    /// for no restart. Negative control: a folder of other files is not listed.
    #[test]
    fn classic_and_game_folder_rows() {
        use openxiii_mods::installed::{Entry, ENTRY_PREFIX, OTHER};
        let dir = temp("classic");
        write_mod(&dir, "alpha", "Alpha", "");
        std::fs::create_dir_all(dir.join("MyMap").join("Maps")).unwrap();
        std::fs::write(dir.join("MyMap").join("Maps").join("MyMap.unr"), b"map").unwrap();
        std::fs::create_dir_all(dir.join("notes")).unwrap();
        std::fs::write(dir.join("notes").join("readme.txt"), b"text").unwrap();
        let at_start = AtStart { mods: vec!["alpha".into(), "MyMap".into(), format!("{ENTRY_PREFIX}DM_Mine")], coop: true };
        let mut l = ModList::read_with(Some(dir.clone()), Some(at_start));
        assert_eq!(l.mods.iter().map(|m| m.folder_name.as_str()).collect::<Vec<_>>(), [COOP_ENTRY, "alpha", "MyMap"]);
        assert_eq!(l.details(2, "int")[1].0, "Mod made for the original game: Maps/MyMap.unr. On: these files are read instead of the game's files of the same name, or in addition to them. The XIII folder is not changed.");
        l.copies = vec![("MyMap".into(), vec!["sounds/pc/mymap.hsc".into()])];
        assert_eq!(l.details(2, "frt")[2].0, "Aussi installé dans le dossier de XIII (sounds/pc/mymap.hsc) : cette case active et désactive les deux copies ensemble.");
        let entry = |name: &str, added: &[&str], overwritten: &[&str]| Entry {
            id: format!("{ENTRY_PREFIX}{name}"),
            name: name.into(),
            added: added.iter().map(|s| s.to_string()).collect(),
            overwritten: overwritten.iter().map(|s| s.to_string()).collect(),
        };
        l.set_in_game(vec![entry("DM_Mine", &["mapsuser/dm_mine.unr"], &[]), entry(OTHER, &["texturespc/hd.utx"], &["maps/plage01.unr"])]);
        assert_eq!(l.mods.len(), 5);
        assert_eq!(l.shown_name(4, "frt"), "Autres changements");
        assert!(l.always_on(4) && !l.always_on(3));
        assert!(!l.needs_restart(3) && !l.needs_restart(4));
        assert!(l.details(4, "int")[1].0.starts_with("Installed straight in the XIII folder, always on: it replaced files of the game (maps/plage01.unr, texturespc/hd.utx)."));
        // Always on: the box does not move.
        l.toggle(4).unwrap();
        assert!(l.mods[4].enabled);
        assert!(openxiii_mods::read_disabled(&dir).is_empty());
        // Added files only: turned off like a mod.
        l.toggle(3).unwrap();
        assert_eq!(openxiii_mods::read_disabled(&dir), [format!("{ENTRY_PREFIX}DM_Mine")]);
        assert!(l.needs_restart(3));
        l.toggle(2).unwrap();
        assert_eq!(openxiii_mods::read_disabled(&dir), ["MyMap".to_string(), format!("{ENTRY_PREFIX}DM_Mine")]);
        // A second check keeps the rows in place.
        l.set_in_game(vec![entry(OTHER, &["texturespc/hd.utx"], &["maps/plage01.unr"]), entry("DM_Mine", &["mapsuser/dm_mine.unr"], &[])]);
        assert_eq!(l.mods[3].name, "DM_Mine");
        assert!(!l.mods[3].enabled);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Conflicts follow the check boxes live: two checked mods setting the same value are shown
    /// on both rows with the other's name; unchecking one clears them.
    #[test]
    fn conflicts_follow_the_boxes() {
        let dir = temp("conflicts");
        write_mod(&dir, "a", "Fast Magnum", "[class.\"XIII.Magnum\"]\nReloadCount = 5\n");
        write_mod(&dir, "b", "Slow Magnum", "[class.\"XIII.Magnum\"]\nReloadCount = 9\n");
        write_mod(&dir, "c", "Other", "[class.\"XIII.Beretta\"]\nReloadCount = 2\n");
        let mut l = ModList::read(Some(dir.clone()));
        assert_eq!(l.conflicts_of(1), [("Slow Magnum", "value XIII.Magnum.ReloadCount", false)]);
        assert_eq!(l.conflicts_of(2), [("Fast Magnum", "value XIII.Magnum.ReloadCount", true)]);
        assert_eq!(l.details(1, "int")[2].0, "Conflicts with Slow Magnum on value XIII.Magnum.ReloadCount: Slow Magnum's value is used.");
        assert_eq!(l.details(2, "frt")[2].0, "Conflit avec Fast Magnum sur valeur XIII.Magnum.ReloadCount : la valeur de ce mod est utilisée.");
        assert!(l.conflicts_of(3).is_empty() && l.conflicts_of(0).is_empty());
        l.toggle(2).unwrap();
        assert!(l.conflicts.is_empty());
        assert!(l.conflicts_of(1).is_empty() && l.conflicts_of(2).is_empty());
        l.toggle(2).unwrap();
        assert_eq!(l.conflicts.len(), 1);
        // Read again with a turned off: listed after the mods turned on, no conflict until it is
        // checked.
        l.toggle(1).unwrap();
        let mut l = ModList::read(Some(dir.clone()));
        assert_eq!(l.mods[3].folder_name, "a");
        assert!(!l.mods[3].enabled && l.conflicts.is_empty());
        l.toggle(3).unwrap();
        assert_eq!(l.conflicts.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Co-op is the first row, checked by default, shipped with the game (no folder, no
    /// conflicts). Unchecking it writes its line in the list of mods turned off, which the next
    /// launch reads (coop_enabled); the mods' own lines are kept; checking it again removes it.
    /// Without a Mods folder, the folder is made for the line.
    #[test]
    fn coop_entry_is_saved_with_the_mods() {
        let dir = temp("coop");
        write_mod(&dir, "alpha", "Alpha", "");
        openxiii_mods::write_disabled(&dir, &["alpha".into()]).unwrap();
        assert!(coop_enabled(Some(&dir)) && coop_enabled(None));
        let mut l = ModList::read(Some(dir.clone()));
        assert!(l.is_builtin(0) && !l.is_builtin(1));
        assert!(l.mods[0].enabled && !l.mods[1].enabled);
        assert_eq!(l.shown_name(0, "det"), "Koop");
        assert_eq!(l.details(0, "frt")[1].0.split(". ").next(), Some("Fourni avec le jeu"));
        l.toggle(0).unwrap();
        assert_eq!(openxiii_mods::read_disabled(&dir), [COOP_ENTRY, "alpha"]);
        assert!(!coop_enabled(Some(&dir)));
        // The mods do not see the line (no folder of that name), and reading again keeps it off.
        assert!(openxiii_mods::discover_all(&dir).mods.iter().all(|m| m.folder_name != COOP_ENTRY));
        let mut l = ModList::read(Some(dir.clone()));
        assert!(!l.mods[0].enabled && l.conflicts.is_empty());
        l.toggle(0).unwrap();
        assert_eq!(openxiii_mods::read_disabled(&dir), ["alpha"]);
        assert!(coop_enabled(Some(&dir)));
        let _ = std::fs::remove_dir_all(&dir);
        // No Mods folder yet.
        let none = temp("coop-none");
        let mut l = ModList::read(Some(none.clone()));
        assert_eq!(l.mods.len(), 1);
        l.toggle(0).unwrap();
        assert!(!coop_enabled(Some(&none)));
        let _ = std::fs::remove_dir_all(&none);
    }

    /// The loading recaps are no longer a row (the Video page's Story recaps line): the line an
    /// earlier build wrote for its built-in row gives no row, turns no mod off, and goes when the
    /// list is written again (the mods' own lines and Co-op's are kept). Negative control: the
    /// list read before any writing still has it.
    #[test]
    fn old_recaps_line_is_ignored_and_dropped() {
        let dir = temp("recaps");
        write_mod(&dir, "alpha", "Alpha", "");
        openxiii_mods::write_disabled(&dir, &[COOP_ENTRY.into(), "*xbox-recaps=on".into()]).unwrap();
        let mut l = ModList::read(Some(dir.clone()));
        assert_eq!(l.mods.iter().map(|m| m.folder_name.as_str()).collect::<Vec<_>>(), [COOP_ENTRY, "alpha"]);
        assert_eq!(openxiii_mods::discover(&dir).mods.len(), 1, "the line turns no mod off");
        assert_eq!(openxiii_mods::read_disabled(&dir), [COOP_ENTRY, "*xbox-recaps=on"]);
        l.toggle(1).unwrap();
        assert_eq!(openxiii_mods::read_disabled(&dir), [COOP_ENTRY, "alpha"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Below Co-op: the mods turned on, then those turned off, each group by
    /// folder name with case ignored; a row keeps its place until the page is read again. The
    /// load order (folder names, as the game loads them) is unchanged, and the conflicts follow
    /// it. Negative control: that load order is not the order shown.
    #[test]
    fn mods_on_first_then_off_by_folder_name() {
        let dir = temp("order");
        let same = "[class.\"XIII.Magnum\"]\nReloadCount = 5\n";
        write_mod(&dir, "Zeta", "Zeta", same);
        write_mod(&dir, "alpha", "Alpha", "");
        write_mod(&dir, "beta", "Beta", same);
        write_mod(&dir, "Gamma", "Gamma", "");
        openxiii_mods::write_disabled(&dir, &["alpha".into(), "Gamma".into()]).unwrap();
        let shown = |l: &ModList| l.mods.iter().map(|m| m.folder_name.clone()).collect::<Vec<_>>();
        let mut l = ModList::read(Some(dir.clone()));
        assert_eq!(shown(&l), [COOP_ENTRY, "beta", "Zeta", "alpha", "Gamma"]);
        // Load order: folder names as they sort, "Zeta" before "beta"; beta, loaded later, wins.
        let loaded: Vec<String> = openxiii_mods::discover_all(&dir).mods.iter().map(|m| m.folder_name.clone()).collect();
        assert_eq!(loaded, ["Gamma", "Zeta", "alpha", "beta"]);
        assert_ne!(loaded, shown(&l)[1..], "negative control: the load order is not the order shown");
        assert_eq!(l.conflicts_of(1), [("Zeta", "value XIII.Magnum.ReloadCount", true)]);
        assert_eq!(l.conflicts_of(2), [("Beta", "value XIII.Magnum.ReloadCount", false)]);
        // Toggled: the row stays where it is while the page is open...
        l.toggle(3).unwrap();
        l.toggle(1).unwrap();
        assert_eq!(shown(&l), [COOP_ENTRY, "beta", "Zeta", "alpha", "Gamma"]);
        assert!(l.mods[3].enabled && !l.mods[1].enabled);
        // ...and the next reading puts it in its group.
        let l = ModList::read(Some(dir.clone()));
        assert_eq!(shown(&l), [COOP_ENTRY, "alpha", "Zeta", "beta", "Gamma"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The flamethrower is an example mod like the others: in Mods\_Examples it is neither
    /// listed nor loaded, and the line an earlier build wrote for its built-in row is ignored
    /// (no error, no row) and dropped when the list is written again; copied into the Mods
    /// folder, it is listed and loaded at its folder name's place among the mods.
    #[test]
    fn flamethrower_is_an_example_like_the_others() {
        let mods = temp("flamethrower");
        write_mod(&mods, "alpha", "Alpha", "");
        write_mod(&mods.join(openxiii_mods::EXAMPLES_DIR), "flamethrower", "Flamethrower", "");
        openxiii_mods::write_disabled(&mods, &[OLD_BUILTIN_LINES[0].into()]).unwrap();
        let names = |d: &openxiii_mods::Discovery| d.mods.iter().map(|m| m.folder_name.clone()).collect::<Vec<_>>();
        let d = openxiii_mods::discover(&mods);
        assert_eq!(names(&d), ["alpha"]);
        assert!(d.problems.is_empty(), "{:?}", d.problems);
        let mut l = ModList::read(Some(mods.clone()));
        assert_eq!(l.mods.iter().map(|m| m.folder_name.as_str()).collect::<Vec<_>>(), [COOP_ENTRY, "alpha"]);
        l.toggle(1).unwrap();
        assert_eq!(openxiii_mods::read_disabled(&mods), ["alpha"], "the old line goes");
        l.toggle(1).unwrap();
        // Copied into the Mods folder: a mod as any other.
        write_mod(&mods, "flamethrower", "Flamethrower", "");
        assert_eq!(names(&openxiii_mods::discover(&mods)), ["alpha", "flamethrower"]);
        let l = ModList::read(Some(mods.clone()));
        assert_eq!(l.mods.iter().map(|m| m.folder_name.as_str()).collect::<Vec<_>>(), [COOP_ENTRY, "alpha", "flamethrower"]);
        assert!(!l.is_builtin(2) && l.mods[2].enabled);
        let _ = std::fs::remove_dir_all(&mods);
    }

    /// Restart needed: a row whose box differs from what the game read at startup, toggled here
    /// and not set back, or a mod copied into Mods since; Co-op too. Negative control: without a
    /// startup state (mods not read then), no row asks for it.
    #[test]
    fn restart_needed_follows_the_startup_state() {
        let dir = temp("restart");
        write_mod(&dir, "alpha", "Alpha", "");
        write_mod(&dir, "copied", "Copied later", "");
        let start = AtStart { mods: vec!["alpha".into()], coop: true };
        let needs = |l: &ModList| l.mods.iter().enumerate().filter(|(i, _)| l.needs_restart(*i)).map(|(_, m)| m.folder_name.clone()).collect::<Vec<_>>();
        let mut l = ModList::read_with(Some(dir.clone()), Some(start.clone()));
        assert_eq!(l.mods.iter().map(|m| m.folder_name.as_str()).collect::<Vec<_>>(), [COOP_ENTRY, "alpha", "copied"]);
        assert_eq!(needs(&l), ["copied"], "copied while the game runs: shown checked, not loaded");
        l.toggle(1).unwrap();
        assert_eq!(needs(&l), ["alpha", "copied"], "turned off here: still loaded");
        l.toggle(1).unwrap();
        assert_eq!(needs(&l), ["copied"], "set back: nothing to apply");
        l.toggle(0).unwrap();
        assert_eq!(needs(&l), [COOP_ENTRY, "copied"], "Co-op too");
        assert_eq!(l.details(0, "frt").last().map(|d| (d.0.as_str(), d.1)), Some(("Ce changement s'appliquera au prochain lancement du jeu.", RED)));
        let l = ModList::read_with(Some(dir.clone()), None);
        assert!(needs(&l).is_empty(), "negative control: no startup state, no restart asked");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two checked mods in conflict: the "!" on both rows; on neither once one is unchecked, nor
    /// on the third mod. Negative control: the rows of mods that share nothing never have it.
    #[test]
    fn conflict_mark_on_both_rows() {
        let dir = temp("mark");
        write_mod(&dir, "a", "Fast Magnum", "[class.\"XIII.Magnum\"]\nReloadCount = 5\n");
        write_mod(&dir, "b", "Slow Magnum", "[class.\"XIII.Magnum\"]\nReloadCount = 9\n");
        write_mod(&dir, "c", "Other", "[class.\"XIII.Beretta\"]\nReloadCount = 2\n");
        let mut l = ModList::read(Some(dir.clone()));
        let marks = |l: &ModList| (0..l.mods.len()).filter(|&i| l.conflict_mark(i)).collect::<Vec<_>>();
        assert_eq!(marks(&l), [1, 2]);
        l.toggle(2).unwrap();
        assert!(marks(&l).is_empty());
        assert!(!l.conflict_mark(3) && !l.conflict_mark(0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn page(n: usize) -> ModsPage {
        let mods = (0..n).map(|i| openxiii_mods::Listing { folder_name: format!("m{i}"), name: format!("M{i}"), version: "1".into(), enabled: true, kind: Default::default() }).collect();
        ModsPage { open: true, list: ModList { mods, ..Default::default() }, ..Default::default() }
    }

    /// The bottom text starts with the full name, even when the list cuts it.
    #[test]
    fn details_start_with_the_full_name() {
        let mut p = page(2);
        let long = "A Very Long Mod Name That Does Not Fit In The List Row At All";
        p.list.mods[1].name = long.into();
        let d = p.list.details(1, "int");
        assert_eq!(d[0], (long.to_string(), BLACK));
        assert_eq!(d[1], ("Version 1.".to_string(), BLACK));
        assert_eq!(d.len(), 2);
        assert!(p.list.details(5, "int").is_empty());
        assert_eq!(p.list.details(1, "frt")[1].0, "Version 1.");
        assert_eq!(p.list.details(1, "itt")[1].0, "Versione 1.");
    }

    /// Keys move within the list (wrapping as on the Skills page) and Back closes.
    #[test]
    fn keys() {
        let mut p = page(3);
        p.key(Key::Down);
        p.key(Key::Down);
        assert_eq!(p.choice, 2);
        p.key(Key::Toggle);
        assert!(!p.list.mods[2].enabled);
        p.key(Key::Down);
        assert_eq!(p.choice, 0);
        p.key(Key::Up);
        assert_eq!(p.choice, p.rows() - 1);
        p.key(Key::Back);
        assert!(!p.open);
    }

    /// Every focus move plays the menus' tick, the wraps from the last row to the first and back
    /// included; Enter and Back move nothing and tick nothing. Negative control: a key on a list
    /// of one row moves nothing and ticks nothing.
    #[test]
    fn focus_moves_tick() {
        let mut p = page(3);
        let n = p.rows();
        for _ in 0..n {
            p.key(Key::Down);
        }
        assert_eq!((p.choice, p.take_ticks()), (0, n as u32), "down through the list and round to the top");
        p.key(Key::Up);
        assert_eq!((p.choice, p.take_ticks()), (n - 1, 1), "up from the top: the last row, one tick");
        p.key(Key::Toggle);
        p.key(Key::Back);
        assert_eq!(p.take_ticks(), 0, "Enter and Back tick nothing");
        let mut one = page(1);
        assert_eq!(one.rows(), 1);
        one.key(Key::Down);
        one.key(Key::Up);
        assert_eq!(one.take_ticks(), 0, "a single row: no move, no tick");
    }

    /// The mouse ticks on entering another row, and on coming back onto the focused row after
    /// being over no row; moving within the row ticks nothing. Negative control: without the
    /// mouse leaving (mouse_row kept), the same row ticks nothing.
    #[test]
    fn mouse_back_onto_the_focused_row_ticks() {
        let mut p = page(3);
        let mut at = |p: &mut ModsPage, row: Option<usize>| {
            if let Some(i) = row {
                p.hover_row(i);
            }
            p.mouse_row = row;
            p.take_ticks()
        };
        assert_eq!(at(&mut p, Some(1)), 1, "onto another row");
        assert_eq!(at(&mut p, Some(1)), 0, "within the same row");
        assert_eq!(at(&mut p, None), 0, "over no row");
        assert_eq!(at(&mut p, Some(1)), 1, "back onto the focused row");
        assert_eq!(p.choice, 1);
    }

    /// The focused row stays on screen with more mods than rows.
    #[test]
    fn long_list_scrolls() {
        let mut p = page(12);
        for _ in 0..9 {
            p.key(Key::Down);
        }
        assert_eq!((p.choice, p.high), (9, 9 + 1 - ROWS));
        for _ in 9..p.rows() {
            p.key(Key::Down);
        }
        assert_eq!((p.choice, p.high), (0, 0));
    }

    /// Taps: on a row it toggles that mod, on Back it closes, elsewhere nothing (the page covers
    /// the whole screen); a drag scrolls without toggling.
    #[test]
    fn taps_and_drags() {
        let mut p = page(12);
        p.set = Set { back: [400.0, 420.0, 500.0, 460.0], msgbox: [120.0, 50.0, 540.0, 440.0], rows: [225.0, 55.0, 540.0, 40.0], row_h: 40.0, ..Default::default() };
        assert!(p.touch(1, Finger::Pose, (320.0, 120.0)));
        assert!(p.touch(1, Finger::Raised, (320.0, 120.0)));
        assert_eq!(p.choice, 1);
        assert!(!p.list.mods[1].enabled);
        p.touch(2, Finger::Pose, (320.0, 300.0));
        p.touch(2, Finger::Moves, (320.0, 200.0));
        p.touch(2, Finger::Raised, (320.0, 200.0));
        assert_eq!(p.high, 3);
        assert!(p.list.mods.iter().filter(|m| !m.enabled).count() == 1);
        p.touch(3, Finger::Pose, (450.0, 440.0));
        p.touch(3, Finger::Raised, (450.0, 440.0));
        assert!(!p.open);
        let mut p = page(2);
        p.set = Set { back: [400.0, 420.0, 500.0, 460.0], msgbox: [120.0, 50.0, 540.0, 440.0], rows: [225.0, 55.0, 540.0, 40.0], row_h: 40.0, ..Default::default() };
        p.touch(1, Finger::Pose, (20.0, 20.0));
        p.touch(1, Finger::Raised, (20.0, 20.0));
        assert!(p.open, "outside the box: the page stays open");
        assert!(p.list.mods.iter().all(|m| m.enabled));
    }

    /// Tabs: Left / Right (keys and gamepad, d-pad or LB / RB) and a tap on a tab change the
    /// tab, each change one tick; on Cut content the keys move and toggle nothing, and the Mods
    /// tab keeps its focus and scroll. Negative control: Right on Cut content (already shown)
    /// changes nothing and ticks nothing.
    #[test]
    fn tabs_change_with_keys_pad_and_taps() {
        let mut p = page(12);
        let dir = temp("cut-tabs");
        p.test_cut = Some((dir.join("Mods"), dir.join("missing.iso")));
        for _ in 0..9 {
            p.key(Key::Down);
        }
        let (choice, high) = (p.choice, p.high);
        p.take_ticks();
        p.key(Key::Right);
        assert_eq!((p.tab, p.take_ticks()), (Tab::Cut, 1));
        p.key(Key::Right);
        assert_eq!((p.tab, p.take_ticks()), (Tab::Cut, 0), "negative control: already shown");
        p.key(Key::Down);
        p.key(Key::Toggle);
        p.wheel(-3.0);
        assert_eq!(p.take_ticks(), 1, "Enter presses INSTALL: the menu sound, the install started");
        assert_eq!((p.choice, p.high), (choice, high), "Cut content moves nothing of the Mods tab");
        assert!(p.list.mods.iter().all(|m| m.enabled), "Cut content toggles no mod");
        assert_eq!(p.bottom_paragraphs("int", false)[0].0, "Bar fight (Bar01)");
        assert_eq!(p.bottom_paragraphs("frt", true).last().map(|d| d.1), Some(GREY));
        // The install's failure (no disc there) closed, as the tab keys wait for it.
        wait_install(&mut p);
        assert!(matches!(p.cut_state, CutState::Error(_)), "{:?}", p.cut_state);
        p.key(Key::Back);
        p.take_ticks();
        p.key(Key::Left);
        assert_eq!((p.tab, p.choice, p.high, p.take_ticks()), (Tab::Mods, choice, high, 1));
        // Gamepad: d-pad right, then LB.
        p.pad(ButtonsMenu { right: true, ..Default::default() });
        p.pad(ButtonsMenu::default());
        assert_eq!(p.tab, Tab::Cut);
        p.pad(ButtonsMenu { previous: true, ..Default::default() });
        assert_eq!(p.tab, Tab::Mods);
        p.pad(ButtonsMenu { next_one: true, ..Default::default() });
        assert_eq!(p.tab, Tab::Cut);
        // Taps on the tabs; a tap on the Cut content row toggles nothing.
        p.set = Set { tabs: [[80.0, 110.0, 200.0, 150.0], [80.0, 160.0, 200.0, 200.0]], back: [400.0, 420.0, 500.0, 460.0], msgbox: [120.0, 50.0, 540.0, 440.0], rows: [225.0, 55.0, 540.0, 40.0], row_h: 40.0, ..Default::default() };
        p.touch(1, Finger::Pose, (320.0, 70.0));
        p.touch(1, Finger::Raised, (320.0, 70.0));
        assert!(p.list.mods.iter().all(|m| m.enabled) && p.tab == Tab::Cut);
        p.touch(2, Finger::Pose, (100.0, 130.0));
        p.touch(2, Finger::Raised, (100.0, 130.0));
        assert_eq!(p.tab, Tab::Mods);
        p.touch(3, Finger::Pose, (100.0, 180.0));
        p.touch(3, Finger::Raised, (100.0, 180.0));
        assert_eq!(p.tab, Tab::Cut);
        assert!(p.open);
    }

    /// The page always opens on the Mods tab, first row, whatever was shown when it closed.
    /// Negative control: the tab and row before the reopening are the Cut content tab and row 2.
    #[test]
    fn opens_on_the_mods_tab() {
        let mut p = page(3);
        p.key(Key::Down);
        p.key(Key::Down);
        p.key(Key::Right);
        p.key(Key::Back);
        assert_eq!((p.open, p.tab, p.choice), (false, Tab::Cut, 2));
        p.reopen(ModList::default(), None);
        assert_eq!((p.open, p.tab, p.choice, p.high), (true, Tab::Mods, 0, 0));
        assert_eq!(ModsPage::default().tab, Tab::Mods);
    }

    /// Waits for the running install's end (its message box), at most 30 s.
    fn wait_install(p: &mut ModsPage) {
        let start = std::time::Instant::now();
        while p.cut_job.is_some() && start.elapsed().as_secs() < 30 {
            p.poll_install();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// The tab pointed at: under the mouse, or under a finger held down (not where the mouse
    /// was left); a lifted finger points at nothing. INSTALL tapped, or Enter on Cut content,
    /// starts the install (one tick; the disc asked for, here a file that is no disc: the
    /// failure's message box), toggles nothing and changes no tab; a tap beside it plays
    /// nothing (negative control).
    #[test]
    fn pointed_tab_and_install() {
        let tabs = [[80.0, 110.0, 200.0, 150.0], [80.0, 160.0, 200.0, 200.0]];
        let mut p = page(2);
        let dir = temp("cut-pointed");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("notes.txt"), b"not a disc").unwrap();
        p.test_cut = Some((dir.join("Mods"), dir.join("notes.txt")));
        assert_eq!(p.pointed_tab(&tabs, (100.0, 180.0)), Some(Tab::Cut));
        assert_eq!(p.pointed_tab(&tabs, (100.0, 130.0)), Some(Tab::Mods));
        assert_eq!(p.pointed_tab(&tabs, (300.0, 130.0)), None);
        p.touch(1, Finger::Pose, (100.0, 180.0));
        assert_eq!(p.pointed_tab(&tabs, (300.0, 130.0)), Some(Tab::Cut), "the finger, not the mouse");
        p.touch(1, Finger::Cancels, (100.0, 180.0));
        assert_eq!(p.pointed_tab(&tabs, (300.0, 130.0)), None);
        p.key(Key::Right);
        p.take_ticks();
        p.set = Set { tabs, install: [[440.0, 70.0, 530.0, 100.0]], back: [400.0, 420.0, 500.0, 460.0], msgbox: [120.0, 50.0, 540.0, 440.0], rows: [225.0, 55.0, 540.0, 40.0], row_h: 40.0 };
        p.touch(3, Finger::Pose, (400.0, 85.0));
        p.touch(3, Finger::Raised, (400.0, 85.0));
        assert_eq!((p.take_ticks(), p.cut_state.clone()), (0, CutState::Idle), "negative control: beside INSTALL");
        p.touch(2, Finger::Pose, (480.0, 85.0));
        p.touch(2, Finger::Raised, (480.0, 85.0));
        assert_eq!((p.open, p.tab, p.take_ticks()), (true, Tab::Cut, 1));
        assert!(p.cut_job.is_some(), "the install started");
        wait_install(&mut p);
        assert_eq!(p.cut_state, CutState::Error(CutError::NotADisc));
        assert!(p.message().is_some_and(|(_, text, b)| text == "This folder is not the XIII PS2 prototype build (22 May 2003)." && b == Buttons::Ok));
        p.key(Key::Toggle);
        assert_eq!((p.cut_state.clone(), p.take_ticks(), p.take_restart()), (CutState::Idle, 1, false), "OK after a failure: no restart");
        p.key(Key::Toggle);
        assert_eq!((p.tab, p.take_ticks()), (Tab::Cut, 1));
        wait_install(&mut p);
        assert!(p.list.mods.iter().all(|m| m.enabled));
        assert!(!dir.join("Mods").join("Barfight").exists(), "nothing written");
        p.key(Key::Back);
        let bottom = p.bottom_paragraphs("frt", false);
        assert!(bottom.iter().any(|(t, _)| t.contains("sur INSTALLER et") && t.contains("build prototype PS2")), "{bottom:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The install flow's message boxes: the wrong-disc text names the disc; Done and
    /// Uninstalled close on OK (a tap on it, or Enter) and ask for the restart; a failure closes
    /// without. Installed by the page: UNINSTALL asks Yes / No with No focused, No keeps the
    /// level, Yes removes the install's files only. A level put there by other means has no
    /// button.
    #[test]
    fn install_and_uninstall_flow() {
        use openxiii_mods::cut_content::{write_install, BAR01};
        let dir = temp("cut-flow");
        std::fs::create_dir_all(&dir).unwrap();
        let mods = dir.join("Mods");
        let mut p = page(1);
        p.test_cut = Some((mods.clone(), dir.join("none.iso")));
        p.key(Key::Right);
        p.cut_state = CutState::Error(CutError::WrongDisc);
        assert!(p.message().is_some_and(|(_, text, _)| text == "This folder is not the XIII PS2 prototype build (22 May 2003)."));
        p.cut_state = CutState::Done;
        assert!(p.message().is_some_and(|(_, text, _)| text.starts_with("Bar fight (Bar01) has been added at the bottom of the level selection.")));
        // In the game's language: every box translated, the level's name kept.
        p.lang = "frt".into();
        assert_eq!(p.message().map(|(title, _, _)| title), Some("Installation terminée".to_string()));
        assert!(p.message().is_some_and(|(_, text, _)| text.starts_with("Bar fight (Bar01) a été ajouté en bas de la sélection des niveaux.")));
        for lang in openxiii_vm::added_text::LANGUAGES {
            p.lang = lang.into();
            for state in [CutError::WrongDisc, CutError::FolderTaken, CutError::NoModsFolder, CutError::NoPicker, CutError::Io("x".into())].map(CutState::Error).into_iter().chain([CutState::Done, CutState::ConfirmUninstall, CutState::Uninstalled]) {
                p.cut_state = state;
                let (title, text, _) = p.message().unwrap();
                assert!(!title.is_empty() && !text.contains('{') && (lang == "int" || !text.contains("level")), "{lang}: {title} / {text}");
            }
        }
        p.lang = String::new();
        p.cut_state = CutState::Done;
        p.ok =[280.0, 280.0, 360.0, 310.0];
        p.take_ticks();
        p.key(Key::Left);
        p.touch(1, Finger::Pose, (100.0, 100.0));
        p.touch(1, Finger::Raised, (100.0, 100.0));
        assert_eq!((p.tab, p.cut_state.clone(), p.take_ticks()), (Tab::Cut, CutState::Done, 0), "the box takes only its buttons");
        p.touch(2, Finger::Pose, (300.0, 290.0));
        p.touch(2, Finger::Raised, (300.0, 290.0));
        assert_eq!((p.cut_state.clone(), p.take_ticks(), p.take_restart()), (CutState::Idle, 1, RESTARTS));
        assert!(!p.take_restart(), "asked once");
        // Installed by the page (its list of files): UNINSTALL, its help, then Yes / No.
        let installed = write_install(&BAR01, &mods, &[("maps/Bar01.unr".into(), b"map".to_vec())]).unwrap();
        std::fs::write(installed.join("mine.txt"), b"mine").unwrap();
        let list = std::mem::take(&mut p.list);
        p.reopen(list, None);
        p.key(Key::Right);
        assert_eq!(p.installed_row(0), Installed::ByInstall);
        assert!(p.bottom_paragraphs("frt", false).iter().any(|(t, _)| t.contains("DÉSINSTALLER")));
        p.take_ticks();
        p.key(Key::Toggle);
        assert_eq!((p.cut_state.clone(), p.no_focus), (CutState::ConfirmUninstall, true));
        p.key(Key::Toggle);
        assert_eq!((p.cut_state.clone(), p.installed_row(0)), (CutState::Idle, Installed::ByInstall), "No keeps it");
        p.key(Key::Toggle);
        p.key(Key::Back);
        assert_eq!(p.cut_state, CutState::Idle, "Esc answers No");
        p.key(Key::Toggle);
        p.key(Key::Left);
        assert!(!p.no_focus);
        p.key(Key::Toggle);
        assert_eq!(p.cut_state, CutState::Uninstalled);
        assert!(!installed.join("maps").exists() && !installed.join("mod.toml").exists());
        assert!(installed.join("mine.txt").is_file(), "a file the install did not write stays");
        assert_eq!(p.installed_row(0), Installed::Otherwise);
        p.key(Key::Toggle);
        assert_eq!((p.cut_state.clone(), p.take_restart()), (CutState::Idle, RESTARTS));
        // Put there by other means: no button, Enter does nothing.
        p.take_ticks();
        p.key(Key::Toggle);
        assert_eq!((p.cut_state.clone(), p.take_ticks()), (CutState::Idle, 0));
        assert!(!p.bottom_paragraphs("frt", false).iter().any(|(t, _)| t.contains("INSTALLER")), "no button: no help");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// What the layout test checks: every character of the paragraphs drawn (no line dropped,
    /// nothing cut), each line inside the area, and none over the Back tab.
    fn check_bottom(paragraphs: &[(String, [u8; 4])], lines: &[BottomLine], area: &BottomArea) -> Result<(), String> {
        let chars = |t: &mut dyn Iterator<Item = &str>| t.flat_map(|x| x.chars()).filter(|c| !c.is_whitespace()).collect::<String>();
        let wanted = chars(&mut paragraphs.iter().map(|(t, _)| t.as_str()));
        let drawn = chars(&mut lines.iter().map(|l| l.text.as_str()));
        if wanted != drawn {
            return Err(format!("text lost: wanted {wanted:?}, drawn {drawn:?}"));
        }
        let t = area.tab;
        for l in lines {
            let r = [l.x, l.y, l.x + l.width, l.y + l.height];
            if r[0] < area.left - 0.5 || r[1] < area.top - 0.5 || r[3] > area.bottom + 0.5 || r[2] > area.right + 0.5 {
                return Err(format!("line {:?} out of the box {area:?}", l.text));
            }
            if r[0] < t[2] && r[2] > t[0] - 2.0 && r[1] < t[3] && r[3] > t[1] - 2.0 {
                return Err(format!("line {:?} {r:?} over the Back tab {t:?}", l.text));
            }
        }
        Ok(())
    }

    /// Every row's text at the bottom of the box (Co-op, every example mod with its
    /// conflicts, an error), in the 5 languages, with the keyboard
    /// and the gamepad, at 854 × 480, 800 × 600, 1024 × 576 and 1280 × 720: all of it drawn, inside
    /// the box, clear of the Back tab. Negative controls: a dropped line, a line moved onto the
    /// tab and a description too long for any size are each caught.
    #[test]
    fn bottom_text_fits_at_every_size() {
        let Ok(game) = openxiii_package::env::var("OXIII_GAME") else {
            eprintln!("skipped: needs the game's files (OXIII_GAME)");
            return;
        };
        let mut vm = Vm::new();
        vm.load_dir(&std::path::Path::new(&game).join("System")).unwrap();
        assert!(width_of(&mut vm, SMALL_FONT, 1.0, "Mods") > 0.0, "the game's fonts are read");
        let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/mods");
        // Nothing loaded at startup, Co-op off then: every row says a restart is needed, the
        // longest texts.
        let start = AtStart { mods: Vec::new(), coop: false };
        let mut p = ModsPage { open: true, list: ModList::read_with(Some(examples), Some(start)), ..Default::default() };
        assert!(p.list.mods.len() >= 9, "the example mods are listed");
        assert!((0..p.list.mods.len()).all(|i| p.list.needs_restart(i)));
        // The original game's word for Back in each language, in capitals.
        let backs = ["BACK", "RETOUR", "ZURÜCK", "INDIETRO", "ATRÁS"];
        let (mut cases, mut smallest) = (0, 1.0f32);
        for (li, lang) in openxiii_vm::added_text::LANGUAGES.iter().enumerate() {
            for (w, h) in [(854u32, 480u32), (800, 600), (1024, 576), (1280, 720)] {
                let (rx, ry, s) = (w as f32 / 640.0, h as f32 / 480.0, (h / 480).max(1) as f32);
                for gamepad in [false, true] {
                    let (tab, _) = back_tab(&mut vm, &back_label(backs[li], gamepad), s, rx, ry);
                    let area = BottomArea::of(rx, ry, tab);
                    let mut sets = Vec::new();
                    for choice in 0..p.rows() {
                        p.choice = choice;
                        sets.push(p.bottom_paragraphs(lang, gamepad));
                    }
                    p.choice = 1;
                    p.error = Some("Access is denied. (os error 5)".into());
                    sets.push(p.bottom_paragraphs(lang, gamepad));
                    p.error = None;
                    p.tab = Tab::Cut;
                    sets.push(p.bottom_paragraphs(lang, gamepad));
                    p.tab = Tab::Mods;
                    for paragraphs in &sets {
                        let lines = bottom_layout(&mut vm, s, &area, paragraphs);
                        if let Err(e) = check_bottom(paragraphs, &lines, &area) {
                            panic!("{lang} {w}x{h} gamepad {gamepad}: {e}\n{lines:#?}");
                        }
                        smallest = smallest.min(lines.first().map_or(s, |l| l.scale) / s);
                        cases += 1;
                    }
                }
            }
        }
        // "more above" / "more below": left of every row's drawing (arrow, box, name), inside the
        // box, in every language and size. Negative control: at x = 470 (where they were) they
        // reach the names' column.
        for lang in openxiii_vm::added_text::LANGUAGES {
            for (w, h) in [(854u32, 480u32), (800, 600), (1024, 576), (1280, 720)] {
                let (rx, ry, s) = (w as f32 / 640.0, h as f32 / 480.0, (h / 480).max(1) as f32);
                for (above, t) in [(true, Text::MoreAbove), (false, Text::MoreBelow)] {
                    let label = added_text::text(lang, t);
                    let (x, _) = more_label_at(above, rx, ry);
                    let lw = width_of(&mut vm, SMALL_FONT, s, label);
                    assert!(x >= MSGBOX[0] * rx && x + lw <= ROW_LEFT * rx - 2.0, "{lang} {w}x{h}: {label:?} from {x} to {} reaches the rows (from {})", x + lw, ROW_LEFT * rx);
                    // The names' column: from 300 to the box's right side less 10.
                    let names = [300.0 * rx, (MSGBOX[0] + MSGBOX[4] - 10.0) * rx];
                    assert!(470.0 * rx < names[1] && 470.0 * rx + lw > names[0], "negative control: the old place is in the names' column");
                    assert!(!(x < names[1] && x + lw > names[0]), "{lang} {w}x{h}: {label:?} in the names' column");
                }
            }
        }
        // The tabs: their labels whole (never cut with "..."), inside the tab, left of the rows
        // and above "more below", in every language and size, the 4:3 page of the wide screens
        // (1440 × 1080) included.
        for lang in openxiii_vm::added_text::LANGUAGES {
            for (w, h) in [(640u32, 480u32), (854, 480), (800, 600), (1024, 576), (1024, 768), (1280, 720), (1440, 1080)] {
                let (rx, ry, s) = (w as f32 / 640.0, h as f32 / 480.0, (h / 480).max(1) as f32);
                let labels = Tab::ALL.map(|t| added_text::text(lang, t.label()));
                let tabs = tab_layout(&mut vm, s, rx, ry, &labels);
                for ((r, lines), label) in tabs.iter().zip(labels) {
                    assert_eq!(lines.join(" "), label, "{lang} {w}x{h}: tab label cut");
                    assert!(r[2] <= TAB_RIGHT_MAX * rx + 0.5 && r[3] < more_label_at(false, rx, ry).1, "{lang} {w}x{h}: tab {r:?} reaches the rows");
                    for l in lines {
                        assert!(width_of(&mut vm, FONT, s, l) <= r[2] - r[0], "{lang} {w}x{h}: {l:?} wider than its tab {r:?}");
                    }
                }
                assert!(tabs[0].0[3] < tabs[1].0[1], "{lang} {w}x{h}: tabs overlap");
            }
        }
        eprintln!("{cases} texts laid out; smallest size used: {smallest:.1} of the menus' own");
        // At least: every language, size and input, with the 9 example mods, Co-op and the text
        // after an error.
        assert!(cases >= openxiii_vm::added_text::LANGUAGES.len() * 4 * 2 * (8 + 1 + 1), "{cases} texts laid out");
        // Readable everywhere: never under 0.7 of the menus' own size (the longest is an example mod
        // with its conflict lines at 854 × 480).
        assert!(smallest >= 0.7 - 1e-3, "a text needs a size under 0.7: shorten it");

        // Negative controls, at 854 × 480 in French on the Co-op row.
        let (rx, ry) = (854.0 / 640.0, 1.0);
        let (tab, _) = back_tab(&mut vm, &back_label("RETOUR", false), 1.0, rx, ry);
        let area = BottomArea::of(rx, ry, tab);
        p.choice = 0;
        let paragraphs = p.bottom_paragraphs("frt", false);
        let lines = bottom_layout(&mut vm, 1.0, &area, &paragraphs);
        assert!(check_bottom(&paragraphs, &lines, &area).is_ok());
        let mut dropped = lines.clone();
        dropped.pop();
        assert!(check_bottom(&paragraphs, &dropped, &area).is_err(), "a dropped line is caught");
        let mut onto_tab = lines.clone();
        let l = onto_tab.last_mut().unwrap();
        (l.x, l.y) = (tab[0] - l.width / 2.0, tab[1]);
        assert!(check_bottom(&paragraphs, &onto_tab, &area).is_err(), "a line over the tab is caught");
        let long = vec![("word ".repeat(400), BLACK)];
        let lines = bottom_layout(&mut vm, 1.0, &area, &long);
        assert!(lines.last().is_some_and(|l| l.text.ends_with("...")), "a text too long ends with ...");
        assert!(check_bottom(&long, &lines, &area).is_err(), "a cut text is caught");
    }
}
