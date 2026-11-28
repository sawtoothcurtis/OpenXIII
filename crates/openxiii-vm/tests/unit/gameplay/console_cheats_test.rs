//! The typed console's cheat commands (UWindowsViewport::Exec's refused list): taken in a game
//! on this machine by the improved build, refused as in the original by the faithful build and in
//! network games.
use std::path::{Path, PathBuf};

use crate::value::{ObjId, Value};
use crate::{NativeField as Field, Vm};

fn game() -> Option<PathBuf> {
    let g = PathBuf::from(openxiii_package::env::var_os("OXIII_GAME")?);
    g.join("System").exists().then_some(g)
}

fn plage01(game: &Path) -> (Vm, ObjId, ObjId) {
    let mut vm = Vm::new();
    vm.ipdrv.offline = true;
    vm.load_dir(&game.join("System")).unwrap();
    let url = crate::travel::start_url(&game.join("System"), "Plage01");
    vm.url = url.clone();
    vm.load_map(&game.join("Maps").join("Plage01.unr")).unwrap();
    let game_class = vm.game_class_for(&url);
    let gi = vm.start_game(&game_class, &url.options_string()).unwrap();
    vm.begin_play();
    let pc = vm.spawn_play_actors(gi, &url.portal, &url.options_string(), None).unwrap()[0];
    let pawn = vm.native_prop(pc, Field::Pawn).as_object().unwrap();
    (vm, pc, pawn)
}

fn god(vm: &Vm, pc: ObjId) -> bool {
    vm.propr(pc, "bGodMode").as_bool()
}

#[test]
fn typed_god_in_a_solo_game() {
    let Some(game) = game() else {
        eprintln!("OXIII_GAME not set: nothing to check");
        return;
    };
    let (mut vm, pc, _) = plage01(&game);
    let level = vm.level.unwrap();
    assert!(!vm.propr(level, "bAllowCheat").as_bool(), "the stock level does not allow cheats");
    assert!(vm.propr(pc, "CheatManager").as_object().is_some(), "PostBeginPlay makes the CheatManager in standalone");
    assert!(!god(&vm, pc));
    vm.console_command_out(pc, "god");
    // Improved build: the command reaches CheatManager.God; faithful build: refused as before.
    assert_eq!(god(&vm, pc), crate::improved::input::console_cheats_allowed(false, true));
    // A network game (NetMode listen server) refuses it in both builds: back to the original.
    let (mut net, net_pc, _) = plage01(&game);
    let net_level = net.level.unwrap();
    net.set_prop(net_level, "NetMode", Value::Byte(2));
    net.console_command_out(net_pc, "god");
    assert!(!god(&net, net_pc), "a network game keeps the refusal");
}
