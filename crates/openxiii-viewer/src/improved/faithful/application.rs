struct ViewerState;

/// This build's Windows package in a release (openxiii-update installs it).
#[cfg(not(target_os = "android"))]
const UPDATE_PACKAGE: &str = "OpenXIII-Classic-windows.zip";

/// Name of this build's desktop shortcut: the two editions can be installed side by side.
#[cfg(windows)]
const SHORTCUT_NAME: &str = "OpenXIII Classic";

impl ViewerState {
    fn new(_options: &Options) -> Self {
        Self
    }
}

fn prepare_menu_art(_game: &Path) {}

fn character_selection_active(_g: &game::Game) -> bool {
    false
}

fn configure_lockstep_play() {
    openxiii_vm::lockstep::set_wanted(false);
}

fn configure_first_launch(_options: &Options, _root: &Path) {}

fn configure_level_menu(_options: &Options) {}

fn configure_coop_menu() {}

fn configure_join_file(_options: &Options) {}

fn prepare_installed_pictures(_options: &Options) {}

fn configure_character_screen(_options: &Options) {}

/// Improved build: the game started again after it quit, if its Extras page asked for it.
fn restart_after_exit() {}

include!("window.rs");
include!("level_loading.rs");
include!("menu_overlay.rs");
include!("fixed_capture.rs");
include!("menu_navigation.rs");
