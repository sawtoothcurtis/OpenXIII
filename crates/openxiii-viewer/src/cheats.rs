//! Cheats of the test builds (not in the original), behind the `cheats` feature: god mode,
//! infinite ammo, speed ×1/×2/×3 and console aim assist. Android sets them through the
//! Edit panel (touch_controls.rs); on the PC the game window takes no key for them (the F2
//! console's own commands stay). Without the feature, `ACTIVE` is false and nothing is
//! applied: the game is the original's. The effects on the game are in the VM (openxiii-vm
//! cheats.rs, and cheat_speed in the walking physics). The aim assist setting of every build
//! (Android's Edit panel) is in aim_assist.rs.

use std::time::Instant;

/// True in the "cheats" build (`cheats` feature), false in the normal build.
pub(crate) const ACTIVE: bool = cfg!(feature = "cheats");

/// Display duration of a cheat's message (seconds).
const MESSAGE_S: f32 = 2.5;

/// The keys the game window keeps for itself, with what each one does: none, every key goes
/// to the game (the cheats take no key either).
pub(crate) fn this_build_tool_keys() -> Vec<(&'static str, &'static str)> {
    Vec::new()
}

/// Wanted cheats, applied to the player every frame (each map has a new pawn).
#[derive(Default)]
pub(crate) struct Cheats {
    /// Invincibility: the controller's bGodMode.
    pub god: bool,
    /// Infinite ammo: magazine and reserve refilled every frame.
    pub ammo: bool,
    /// Wanted movement speed (1 = normal), applied by Vm::cheat_speed.
    pub speed_value: Option<f32>,
    /// Last message displayed (PC) and its time.
    pub message: Option<(String, Instant)>,
}

impl super::App {
    /// Wanted cheats applied to the player every frame: god mode on the controller, walking speed
    /// multiplied in the physics (Vm::cheat_speed; GroundSpeed is reset by the script
    /// every frame while armed), ammo full.
    pub(crate) fn apply_cheats(&mut self) {
        if !ACTIVE {
            return;
        }
        let Some(g) = &mut self.game else { return };
        let Some(pc) = g.controller else { return };
        let vm = &mut g.vm;
        vm.cheat_god(pc, self.cheats.god);
        let Some(pawn_value) = vm.propr(pc, "Pawn").as_object().filter(|&p| vm.objects.get(p).is_some_and(|o| o.is_some())) else { return };
        let mult = self.cheats.speed_value.unwrap_or(1.0);
        vm.cheat_speed = (mult != 1.0).then_some((pawn_value, mult));
        if self.cheats.ammo {
            vm.cheat_full_ammo(pawn_value);
        }
    }
}

/// Message of the last cheat, top left, for MESSAGE_S seconds.
pub(crate) fn draw_message(t: &Cheats, g: &mut super::game::Game, quads: &mut Vec<openxiii_vm::canvas::HudDraw>) {
    if let Some((m, when_value)) = &t.message {
        if when_value.elapsed().as_secs_f32() < MESSAGE_S {
            quads.extend(g.vm.free_text("XIIIFonts.PoliceF16", 16.0, 16.0, m, [255, 255, 255, 255]).0);
        }
    }
}

#[cfg(test)]
mod release_tests {
    use super::*;

    /// Text of every source file of the viewer, with its name.
    fn viewer_sources() -> Vec<(String, String)> {
        fn walk(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push((path.display().to_string(), std::fs::read_to_string(&path).unwrap()));
                }
            }
        }
        let mut out = Vec::new();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut out);
        out
    }

    /// The window keys of the cheats are gone: F5, F6, F7 and F11 go to the game in every
    /// build (the cheats are still reachable through the F2 console and Android's Edit panel).
    const FORMER_CHEAT_KEYS: [&str; 4] = ["F5", "F6", "F7", "F11"];

    /// Source text that would take one of `keys` in the game window: a winit key code.
    fn key_codes(keys: &[&str]) -> Vec<String> {
        keys.iter().map(|k| format!("KeyCode::{k}")).collect()
    }

    /// True if `text` takes one of the former cheat keys as a winit key code (whole names only:
    /// a longer name that starts the same does not count).
    fn takes_a_cheat_key(text: &str) -> bool {
        key_codes(&FORMER_CHEAT_KEYS).iter().any(|code| {
            text.match_indices(code.as_str()).any(|(i, m)| !text[i + m.len()..].starts_with(|c: char| c.is_ascii_alphanumeric()))
        })
    }

    /// The window keeps none of F5, F6, F7 and F11, and no viewer source reads them as key codes.
    #[test]
    fn no_build_takes_the_former_cheat_keys() {
        let kept: Vec<&str> = this_build_tool_keys().iter().map(|k| k.0).collect();
        for key in FORMER_CHEAT_KEYS {
            assert!(!kept.contains(&key), "{key} kept");
        }
        for (name, text) in viewer_sources() {
            assert!(!takes_a_cheat_key(&text), "{name} reads one of {FORMER_CHEAT_KEYS:?}");
            assert!(!text.contains(&format!("{}::{}(", "cheats", "of_key")), "{name} maps a key to a cheat");
        }
        // Negative controls: a mapping put back is found, other function keys are not taken for
        // the former cheat keys, and the scan does read the window's key handling (main.rs).
        let put_back = format!("        {}F7 => Some(Cheat::Speed),", "KeyCode::");
        assert!(takes_a_cheat_key(&put_back));
        assert!(!takes_a_cheat_key(&format!("{}F1 | {}F10 =>", "KeyCode::", "KeyCode::")));
        assert!(viewer_sources().iter().any(|(name, text)| name.ends_with("main.rs") && text.contains("KeyCode::")));
    }

    /// The game window keeps no key: every key goes to the game.
    #[test]
    fn a_release_build_has_no_tool_key() {
        assert!(this_build_tool_keys().is_empty());
    }
}
