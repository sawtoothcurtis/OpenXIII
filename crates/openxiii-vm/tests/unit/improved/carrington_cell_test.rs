//! Hual02, Carrington's cell (needs the game: OXIII_GAME). XIII reaches the cell door, and the door
//! is unlocked at several moments around the start of dial_liberation: 1 s after NearCellDoor
//! (inside Carrington's "wait time 2", before the dialogue), once the dialogue has started, and
//! during it. Each time Carrington must leave the cell (his script reaches Carrington_sort) and the
//! player must be released by the script. Without the door unlocked, his script stays where the
//! original keeps it (waiting for the door).

use crate::value::{ObjId, Value};
use crate::Vm;
use std::path::{Path, PathBuf};

const STEP: f32 = 1.0 / 30.0;
const WINDOW: (i32, i32) = (1152, 864);

pub(super) fn game() -> Option<PathBuf> {
    openxiii_package::env::var_os("OXIII_GAME").map(PathBuf::from).filter(|g| g.join("System").exists())
}

fn solo_map(game: &Path, map: &str) -> (Vm, ObjId) {
    let (vm, players) = map_with_players(game, map, false);
    (vm, players[0])
}

/// The map started solo, or in local co-op (two players on this screen).
pub(super) fn map_with_players(game: &Path, map: &str, coop: bool) -> (Vm, Vec<ObjId>) {
    let mut vm = Vm::new();
    vm.ipdrv.offline = true;
    vm.load_dir(&game.join("System")).unwrap();
    let url = crate::travel::start_url(&game.join("System"), map);
    vm.url = url.clone();
    let map_path = game.join("Maps").join(format!("{map}.unr"));
    vm.load_map(&map_path).unwrap();
    // Collision geometry as `oxiii simulate` builds it: the world without the movers, each mover
    // with its own shape.
    let data = std::fs::read(&map_path).unwrap();
    let package = openxiii_package::Package::parse(&data).unwrap();
    let mut library = openxiii_package::library::Library::new(game).unwrap();
    library.insert(map, map_path.clone(), data, package);
    let movers: Vec<ObjId> = vm.actors.iter().copied().filter(|&a| vm.is_a(a, "Mover")).collect();
    let names: std::collections::HashSet<String> = movers.iter().filter_map(|&a| vm.objects[a].as_ref().map(|o| o.name.to_lowercase())).collect();
    let world = openxiii_assets::world::build_world_excluding(&mut library, map, &names).expect("the map's world");
    let tags = vm.adopt_world_materials(&world.collision_materials, &world.collision_tags);
    vm.collision = Some(openxiii_assets::collision::CollisionMesh::new_tagged(world.collision, tags));
    for a in movers {
        if let Value::Asset(mesh) = vm.prop(a, "StaticMesh") {
            if let Some(tris) = openxiii_assets::world::static_mesh_triangles(&mut library, &mesh) {
                vm.set_mover_shape(a, tris);
            }
        }
    }
    let class = vm.game_class_for(&url);
    let gi = vm.start_game(&class, &url.options_string()).unwrap();
    vm.begin_play();
    if coop {
        vm.set_coop(true);
    }
    let players = vm.spawn_play_actors(gi, &url.portal, &url.options_string(), None).unwrap();
    vm.audio_init(game, map);
    vm.audio_start_level();
    // The intro's comic effect is over (Cine2 waits for it before it plays).
    let infos: Vec<ObjId> = vm.actors.iter().copied().filter(|&a| vm.objects[a].is_some() && vm.is_a(a, "MapInfo")).collect();
    for mi in infos {
        vm.set_prop(mi, "EndCartoonEffect", Value::Bool(true));
    }
    (vm, players)
}

pub(super) fn ticks(vm: &mut Vm, seconds: f32) {
    for _ in 0..(seconds / STEP).round() as usize {
        // One engine frame as `oxiii simulate` runs it: level, draw, then sound on the level clock
        // (the voices' ends warn the cinematic scripts).
        let now = vm.level_time as f64;
        vm.audio_listeners_from_viewports();
        vm.audio_set_clock(now + STEP as f64);
        vm.tick(STEP);
        let _ = vm.draw_viewports(WINDOW);
        vm.audio_set_clock(now);
        vm.audio_tick(STEP);
    }
}

fn teleport(vm: &mut Vm, pc: ObjId, x: f32, y: f32, z: f32) {
    let pawn = vm.prop(pc, "Pawn").as_object().expect("a pawn");
    let mut args = [Value::vector(x, y, z)];
    let _ = crate::natives::call(vm, "SetLocation", pawn, &mut args, &[true]);
    vm.set_prop(pawn, "Velocity", Value::vector(0.0, 0.0, 0.0));
    vm.set_prop(pawn, "Physics", Value::Byte(2));
}

fn carrington(vm: &Vm) -> ObjId {
    vm.actors.iter().copied().find(|&a| vm.objects[a].as_ref().is_some_and(|o| o.name.eq_ignore_ascii_case("Cine2"))).expect("Carrington (Cine2)")
}

/// The line Carrington's controller runs now, and the index of a label of his current script.
fn line(vm: &Vm, pawn: ObjId) -> (i32, String) {
    let c = vm.prop(pawn, "Controller").as_object().expect("a controller");
    let i = vm.prop(c, "ScriptedActionIndex").as_int();
    let text = match vm.prop(pawn, "tabActions2") {
        Value::Array(lines) => lines.get(i.max(0) as usize).map(|l| l.to_string()).unwrap_or_default(),
        _ => String::new(),
    };
    (i, text)
}

fn label(vm: &Vm, pawn: ObjId, name: &str) -> i32 {
    match vm.prop(pawn, "tabActions2") {
        Value::Array(lines) => lines.iter().position(|l| matches!(l, Value::Str(s) if s == &format!("' {name}"))).map_or(-1, |i| i as i32),
        _ => -1,
    }
}

/// Ticks until `done` (at most `max` seconds); false when it never came.
fn until(vm: &mut Vm, max: f32, done: impl Fn(&Vm) -> bool) -> bool {
    for _ in 0..(max / STEP) as usize {
        if done(vm) {
            return true;
        }
        ticks(vm, STEP);
    }
    done(vm)
}

/// Carrington's controller: the script he plays (2: after XIII entered the shaft) and its next line.
fn script(vm: &Vm) -> (i32, i32) {
    let pawn = carrington(vm);
    let c = vm.prop(pawn, "Controller").as_object();
    (vm.prop(pawn, "CurrentTabActionIndex").as_int(), c.map_or(-1, |c| vm.prop(c, "ScriptedActionIndex").as_int()))
}

/// XIII enters the shaft once Carrington's first script plays; once Carrington waits for him
/// (dial_conduit over, "wait event NearCellDoor"), XIII stands at the cell door. The door is
/// unlocked `unlock` s after Carrington armed his "on event" jump (None: never). Returns
/// Carrington's line `wait` s later.
fn run(game: &Path, unlock: Option<f32>, wait: f32) -> (Vm, ObjId, i32) {
    let (mut vm, pc) = solo_map(game, "Hual02");
    assert!(until(&mut vm, 20.0, |vm| script(vm).0 == 1), "Carrington's first script (MapStart): {:?}", script(&vm));
    ticks(&mut vm, 1.0);
    assert!(vm.console_command(pc, "CauseEvent Carring_ShaftEnter"));
    assert!(until(&mut vm, 120.0, |vm| script(vm) == (2, 13)), "Carrington waits at the cell: {:?}", script(&vm));
    teleport(&mut vm, pc, -9958.0, 2600.0, -140.0);
    assert!(until(&mut vm, 2.0, |vm| script(vm) == (2, 14)), "NearCellDoor: {:?}", script(&vm));
    if let Some(u) = unlock {
        ticks(&mut vm, u);
        assert!(vm.console_command(pc, "CauseEvent Carrington_CellDoorUnlocked"));
    }
    ticks(&mut vm, wait);
    let pawn = carrington(&vm);
    let sort = label(&vm, pawn, "Carrington_sort");
    (vm, pawn, sort)
}

#[test]
fn carrington_leaves_the_cell_whenever_the_door_is_unlocked() {
    let Some(game) = game() else {
        eprintln!("OXIII_GAME not set: skipped");
        return;
    };
    let mutant = false;
    // Inside "wait time 2", before dial_liberation (0.3, 1 and 1.9 s: the reported lock), just
    // after the dialogue started (2.6 s), during its first lines (6 s).
    for unlock in [0.3, 1.0, 1.9, 2.6, 6.0] {
        let (vm, pawn, sort) = run(&game, Some(unlock), 40.0);
        assert!(sort >= 0, "Carrington_sort label");
        let (i, text) = line(&vm, pawn);
        assert!(i > sort, "unlock {unlock} s after NearCellDoor: Carrington stays before line {i} \"{text}\"");
        let applied = vm.log.iter().any(|l| l.contains("Hual02 Carrington"));
        assert_eq!(applied, !mutant && unlock < 2.0, "unlock {unlock} s: the fix acts only before the dialogue starts");
    }
    if mutant {
        return;
    }
    // Never unlocked: the original wait at "wait event Carrington_CellDoorUnlocked".
    let (vm, pawn, sort) = run(&game, None, 40.0);
    let (i, _) = line(&vm, pawn);
    let waiting = match vm.prop(pawn, "tabActions2") {
        Value::Array(lines) => lines.get((i - 1).max(0) as usize).map(|l| l.to_string()).unwrap_or_default(),
        _ => String::new(),
    };
    assert!(i < sort && waiting.contains("wait event Carrington_CellDoorUnlocked"), "no unlock: after \"{waiting}\"");
}