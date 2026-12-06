//! Original console commands, level selection, and transitions.

use crate::{ObjId, Vm};

pub(crate) fn start_url(_: &mut Vm, url: &str) -> String {
    url.to_owned()
}

pub(crate) fn local_players_command(_: &mut Vm, _: &str, _: &str) -> Option<String> {
    None
}

pub(crate) fn resolution_offered(_: &Vm, _: i32, _: i32) -> bool {
    false
}

pub(crate) fn original_fullscreen(_: &mut Vm) -> bool {
    false
}

pub(crate) fn setres_keeps_sizes(_: &Vm) -> bool {
    false
}

pub(crate) fn level_selection_page(vm: &Vm) -> Option<ObjId> {
    vm.menu_main()
}

pub(crate) fn menu_sound(_: &mut Vm, _: &str, sound: String) -> Option<String> {
    Some(sound)
}

pub(crate) fn checkpoint_cine_to_floor(_: &mut Vm, _: ObjId) {}

pub(crate) fn ladder_swim_accel(_: &Vm, _: ObjId, accel: [f32; 3]) -> [f32; 3] {
    accel
}

pub(crate) fn ladder_top(_: &mut Vm, _: ObjId, _: f32, _: [f32; 3]) {}

pub(crate) fn ladder_exit_continue(_: &mut Vm, _: ObjId, _: f32) -> bool {
    false
}

/// Whether the ladder help of the improved build applies to a pawn: never in this build.
#[cfg(test)]
pub(crate) fn ladder_assist(_player: bool) -> bool {
    false
}
