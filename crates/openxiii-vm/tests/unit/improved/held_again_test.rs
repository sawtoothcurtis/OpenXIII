//! The item in hand chosen again (needs the game: OXIII_GAME): the choice goes round and
//! comes back to the same one. At every frame it stays in front of the eye; the original sends it to
//! the controller's own place for the frame drawn before RenderOverlays. Solo, then both players of a
//! local co-op game (network co-op in lockstep runs the same).

use super::carrington_cell_test::{game, map_with_players, ticks};
use crate::value::{ObjId, Value};
use crate::Vm;

const STEP: f32 = 1.0 / 30.0;

/// `classes` given, the first one brought in hand with cNextItem, then cNextItem pressed until the choice
/// is back on it before it is put down. Returns how many frames had it at the controller's own place.
fn once_round(vm: &mut Vm, pc: ObjId, classes: &[&str]) -> usize {
    let pawn = vm.prop(pc, "Pawn").as_object().expect("a pawn");
    let place = vm.prop(pawn, "Location").as_vector();
    for class in classes {
        let class = vm.class(class).expect("the class");
        let mut args = [Value::Class(Some(class)), Value::Object(None), Value::Name(String::new().into()), Value::vector(place[0], place[1], place[2]), Value::rotator(0, 0, 0)];
        let item = crate::natives::call(vm, "Spawn", pawn, &mut args, &[true, false, false, true, false]).unwrap().as_object().expect("an item");
        vm.call_named(item, "GiveTo", vec![Value::Object(Some(pawn))]).unwrap();
    }
    let in_hand = |vm: &Vm| vm.prop(pawn, "SelectedItem").as_object().filter(|&i| vm.is_a(i, classes[0]) && !vm.prop(i, "bHidden").as_bool());
    for _ in 0..8 {
        if in_hand(vm).is_some() {
            break;
        }
        vm.call_named(pc, "cNextItem", vec![]).unwrap();
        ticks(vm, 3.0);
    }
    let held = in_hand(vm).unwrap_or_else(|| panic!("{} not in hand", classes[0]));
    for press in 0..12 {
        vm.call_named(pc, "cNextItem", vec![]).unwrap();
        if press > 0 && vm.prop(pawn, "PendingItem").as_object() == Some(held) {
            break;
        }
    }
    let (mut again, mut sent_away) = (false, 0);
    for _ in 0..90 {
        // Chosen again: ServerChangedItem hands it over once put down.
        ticks(vm, STEP);
        again |= vm.prop(pawn, "PendingItem").as_object().is_none();
        if vm.prop(pawn, "SelectedItem").as_object() != Some(held) {
            panic!("{} no longer in hand", classes[0]);
        }
        // Where the frame drew it (the scene comes before RenderOverlays).
        let Some(drawn) = vm.render_place.get(&held) else { continue };
        let (l, c) = (drawn.location, vm.prop(pc, "Location").as_vector());
        let d = [0, 1, 2].map(|k| l[k] - c[k]);
        sent_away += usize::from((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() < 0.01);
    }
    assert!(again, "{} was not brought up again", classes[0]);
    sent_away
}

#[test]
fn what_is_chosen_again_stays_in_front_of_the_eye() {
    let Some(game) = game() else {
        eprintln!("OXIII_GAME not set: skipped");
        return;
    };
    for coop in [false, true] {
        let (mut vm, players) = map_with_players(&game, "Toits01", coop);
        assert_eq!(players.len(), if coop { 2 } else { 1 });
        // The level's opening panels, when co-op plays them: no item is drawn until they are over.
        ticks(&mut vm, if coop { 50.0 } else { 1.0 });
        for (rank, pc) in players.into_iter().enumerate() {
            let sent_away = once_round(&mut vm, pc, &["Hook", "MedKit"]);
            println!("co-op {coop}, player {rank}: {sent_away} frames away");
            assert_eq!(sent_away, 0, "co-op {coop}, player {rank}: frames with the hook at the controller's own place");
        }
    }
}
