//! Original PC gamepad input uses movement keys and has no menu direction repeat.
use crate::{pad::PadState, value::ObjId, Vm};

/// Whether the typed console takes the cheat commands: only when the level has bAllowCheat
/// (UWindowsViewport::Exec's refusal, as in the original), whatever the game.
pub(crate) fn console_cheats_allowed(level_allows: bool, _game_on_this_machine: bool) -> bool {
    level_allows
}

/// No aim settings here (the page that sets them is the improved build's): the game's own response.
pub(crate) fn gamepad_look_tune(tune: crate::gamepad_config::LookTune) -> crate::gamepad_config::LookTune {
    tune.game_response()
}

pub(crate) fn movement_keys(x: i32, y: i32) -> [bool; 4] {
    const THRESHOLD: i32 = 11469;
    [y < -THRESHOLD, y > THRESHOLD, x < -THRESHOLD, x > THRESHOLD]
}

impl Vm {
    pub(crate) fn menu_stick_directions(&mut self, _: usize, pad: &PadState, _: bool) -> ([bool; 4], [bool; 4]) {
        let [x, y, ..] = pad.axes;
        ([y < -16384, y > 16384, x < -16384, x > 16384], [false; 4])
    }

    pub(crate) fn record_movement_stick(&mut self, _: ObjId, _: (f32, f32)) {}

    pub(crate) fn analog_player_movement(&self, _: ObjId) -> Option<(f32, f32)> {
        None
    }
}
