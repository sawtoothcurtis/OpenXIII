//! Edition extensions for console commands, level selection, and transitions.

use crate::{ObjId, Vm};

pub(crate) fn start_url(vm: &mut Vm, url: &str) -> String {
    vm.multi_join_start_url(url)
}

pub(crate) fn local_players_command(vm: &mut Vm, word: &str, rest: &str) -> Option<String> {
    vm.local_players_exec(word, rest)
}

pub(crate) fn resolution_offered(vm: &Vm, w: i32, h: i32) -> bool {
    let (cw, ch) = vm.viewport_size_x_y();
    crate::video_settings::resolutions_with_current(vm.menu_resolutions(), (cw.max(0) as u32, ch.max(0) as u32))
        .contains(&(w as u32, h as u32))
}

/// Graphics: Original with a Borderless key: fullscreen is exclusive at the original's
/// resolution (Vm::fullscreen_size).
pub(crate) fn original_fullscreen(vm: &mut Vm) -> bool {
    vm.borderless_key() && !vm.graphics_setting()
}

/// The Video page's Enter with Borderless chosen: its SETRES changes neither the window nor the
/// saved sizes (video_menu.rs, keep_sizes).
pub(crate) fn setres_keeps_sizes(vm: &Vm) -> bool {
    vm.improved.video_menu.keep_sizes
}

pub(crate) fn level_selection_page(vm: &Vm) -> Option<ObjId> {
    vm.menu_main().or_else(|| vm.load_page_in_front()).or_else(|| vm.select_level_page_in_front())
}

pub(crate) fn menu_sound(vm: &mut Vm, native: &str, sound: String) -> Option<String> {
    if native == "PlayMenu" {
        if !vm.menu_mouse_plays(&sound) {
            return None;
        }
        if vm.improved.menu_boxes.arrival_only && crate::menu_sounds::is_main_page(&sound) && vm.engine.client.session_graphics.enhanced() {
            return Some(crate::menu_sounds::MAIN_ARRIVAL.to_owned());
        }
    }
    Some(sound)
}

/// Improved build: Cine2.InitCheckPoint places a cinematic pawn on its checkpoint's navigation
/// point, which stands about 100 units above the floor, so the pawn falls when the level is
/// restarted there (Toits01, "Major Jones 3"). A walking pawn that collides with the world is
/// swept down onto the floor instead; with no floor within reach it stays where it was placed.
pub(crate) fn checkpoint_cine_to_floor(vm: &mut Vm, a: ObjId) {
    use crate::NativeField as Field;
    // The native itself is on top of the script stack, its caller just below.
    let Some(&caller) = vm.stack.len().checked_sub(2).and_then(|i| vm.stack.get(i)) else { return };
    let func = &vm.functions[caller];
    if !func.name.eq_ignore_ascii_case("InitCheckPoint") || !vm.classes[func.owner].name.eq_ignore_ascii_case("Cine2") {
        return;
    }
    if vm.native_prop(a, Field::Physics).as_byte() != 1 || !vm.native_prop(a, Field::CollideWorld).as_bool() {
        return;
    }
    let placed = vm.native_prop(a, Field::Location).as_vector();
    let rot = vm.native_prop(a, Field::Rotation).as_rotator();
    let mut hit = crate::physics::CheckResult::new(1.0);
    vm.move_actor(a, [0.0, 0.0, -256.0], rot, &mut hit, false, true, false, false);
    if hit.time >= 1.0 {
        vm.far_move_actor(a, placed, false, false, false);
    }
}

/// Horizontal unit vector of a ladder volume's LookDir (towards its wall), if it has one.
fn ladder_look(vm: &Vm, ladder: ObjId) -> Option<[f32; 3]> {
    let l = vm.propr(ladder, "LookDir").as_vector();
    let n = (l[0] * l[0] + l[1] * l[1]).sqrt();
    (n > 0.01).then(|| [l[0] / n, l[1] / n, 0.0])
}

fn player_pawn(vm: &Vm, a: ObjId) -> bool {
    use crate::NativeField as Field;
    vm.native_object(a, Field::Controller).is_some_and(|c| vm.propr(c, "bIsPlayer").as_bool())
}

/// Improved build: a ladder under water. The water volume outranks the ladder volume, so a
/// swimmer pushing against a ladder only met its wall until it came up to the surface on its
/// own. A player who swims towards the wall of a ladder volume they are in, facing it as
/// LadderVolume.PawnEnteredVolume asks (0.9), rises along it instead; above the water the
/// ladder takes them as usual.
pub(crate) fn ladder_swim_accel(vm: &Vm, a: ObjId, accel: [f32; 3]) -> [f32; 3] {
    use crate::NativeField as Field;
    let h = (accel[0] * accel[0] + accel[1] * accel[1]).sqrt();
    if h < 1.0 || !ladder_assist(player_pawn(vm, a)) {
        return accel;
    }
    let loc = vm.native_prop(a, Field::Location).as_vector();
    let yaw = vm.native_prop(a, Field::Rotation).as_rotator()[1] as f64 * std::f64::consts::PI / 32768.0;
    let facing = [yaw.cos() as f32, yaw.sin() as f32];
    let on_ladder = vm.touching_of(a).into_iter().any(|v| {
        vm.objects.get(v).is_some_and(|o| o.is_some())
            && vm.is_a(v, "LadderVolume")
            && vm.encompasses(v, loc)
            && ladder_look(vm, v).is_some_and(|l| facing[0] * l[0] + facing[1] * l[1] > 0.9 && (accel[0] * l[0] + accel[1] * l[1]) > 0.7 * h)
    });
    if on_ladder {
        [accel[0] * 0.25, accel[1] * 0.25, h]
    } else {
        accel
    }
}

/// Improved build: the top of a ladder. When the climber pushes up near the ladder volume's top
/// or a ledge stops them (Plage01's second pontoon ladder held the player under the deck for
/// good, PRock01a's dropped them back on the ladder again and again), they carry on to the first
/// floor the ladder leads to (`ladder_floor`), within two and a half heights above them: up at
/// the ladder's speed to the floor's height, then forward onto it at the same speed, one step a
/// frame like the climb itself, so the view never jumps or drops (`ladder_exit_continue`,
/// leaving the volume on the way included). Letting go of the forward key stops it, except
/// inside the ledge, which is always cleared; with no floor, nothing changes.
pub(crate) fn ladder_top(vm: &mut Vm, a: ObjId, dt: f32, start: [f32; 3]) {
    use crate::physics::PHYS_LADDER;
    use crate::NativeField as Field;
    if vm.native_prop(a, Field::Physics).as_byte() != PHYS_LADDER || !ladder_assist(player_pawn(vm, a)) {
        return;
    }
    let accel = vm.native_prop(a, Field::Acceleration).as_vector();
    if accel == [0.0; 3] || accel[2] < 0.0 {
        return;
    }
    let Some(ladder) = vm.propr(a, "OnLadder").as_object() else { return };
    let Some(look) = ladder_look(vm, ladder) else { return };
    if accel[0] * look[0] + accel[1] * look[1] <= 0.0 {
        return;
    }
    let loc = vm.native_prop(a, Field::Location).as_vector();
    // A new exit if the climb has just stalled or nears the volume's top, past which the
    // climber would drop off the ladder: this frame's climb stands, the exit takes the next.
    let stalled = loc[2] - start[2] <= 0.25 * vm.propr(a, "LadderSpeed").as_float() * dt;
    let h = vm.native_prop(a, Field::CollisionHeight).as_float();
    let near_top = vm.brush_box(ladder).is_some_and(|(_, max)| loc[2] + h >= max[2]);
    if !stalled && !near_top {
        return;
    }
    if let Some(target) = ladder_floor(vm, a, ladder, loc, look) {
        vm.ladder_exits.insert(a, (ladder, target, vm.level_time));
    }
}

/// Improved build: a ladder exit under way (`ladder_top`) carries on in place of the climb, or
/// of the fall once the climber is out of the ladder volume, as long as a key is held. Whether
/// it moved the pawn this frame.
pub(crate) fn ladder_exit_continue(vm: &mut Vm, a: ObjId, dt: f32) -> bool {
    use crate::NativeField as Field;
    let Some(exit) = vm.ladder_exits.remove(&a) else { return false };
    if (vm.level_time - exit.2).abs() >= 0.5 || !ladder_assist(player_pawn(vm, a)) {
        return false;
    }
    let loc = vm.native_prop(a, Field::Location).as_vector();
    // Moved elsewhere meanwhile (a teleport, a cinematic): the exit is over.
    let (h, r) = (vm.native_prop(a, Field::CollisionHeight).as_float(), vm.native_prop(a, Field::CollisionRadius).as_float());
    let (dx, dy) = (exit.1[0] - loc[0], exit.1[1] - loc[1]);
    if (dx * dx + dy * dy).sqrt() > 4.0 * r + 8.0 || !(-8.0..=2.5 * h + 8.0).contains(&(exit.1[2] - loc[2])) {
        return false;
    }
    // Keys released: the climber stops, but never inside the ledge being cleared.
    if vm.native_prop(a, Field::Acceleration).as_vector() == [0.0; 3] && ladder_place_free(vm, a, loc) {
        return false;
    }
    ladder_exit_step(vm, a, exit.0, exit.1, dt);
    true
}

/// One frame of a ladder exit toward `target`: up first, then across, at the ladder's speed.
fn ladder_exit_step(vm: &mut Vm, a: ObjId, ladder: ObjId, target: [f32; 3], dt: f32) {
    use crate::NativeField as Field;
    let loc = vm.native_prop(a, Field::Location).as_vector();
    let step = vm.propr(a, "LadderSpeed").as_float().max(1.0) * dt;
    let next = if loc[2] < target[2] {
        [loc[0], loc[1], (loc[2] + step).min(target[2])]
    } else {
        let (dx, dy) = (target[0] - loc[0], target[1] - loc[1]);
        let dist = (dx * dx + dy * dy).sqrt();
        if dist <= step {
            // On the floor: placed as any move would (FindSpot), then left to land on it.
            if vm.far_move_actor(a, target, false, false, false) {
                vm.set_native_prop(a, Field::Velocity, crate::value::Value::vector(0.0, 0.0, 0.0));
            }
            return;
        }
        [loc[0] + dx / dist * step, loc[1] + dy / dist * step, target[2]]
    };
    // Through the ledge that held the climber: no collision on the way, as the climb carries on.
    vm.far_move_actor(a, next, false, true, false);
    vm.set_native_prop(a, Field::Velocity, crate::value::Value::vector(0.0, 0.0, 0.0));
    vm.ladder_exits.insert(a, (ladder, target, vm.level_time));
}

/// The floor in front of a ladder that stops a climber at `loc`: where their cylinder rests on
/// it (a little above, so it falls back on it), if there is one. Only the floor at the ladder's
/// top counts: its height is within one body (two half heights) below the ladder volume's top and
/// half a body above it. At the foot of a ladder or halfway up, a pipe, a frame or the inside of
/// a wall in front of the climber is not a way off. The climber must also fit there, with an open
/// way to it (`ladder_way_open`).
fn ladder_floor(vm: &Vm, a: ObjId, ladder: ObjId, loc: [f32; 3], look: [f32; 3]) -> Option<[f32; 3]> {
    use crate::physics::CheckResult;
    use crate::NativeField as Field;
    let (h, r) = (vm.native_prop(a, Field::CollisionHeight).as_float(), vm.native_prop(a, Field::CollisionRadius).as_float());
    let (_, ladder_max) = vm.brush_box(ladder)?;
    let top = loc[2] + 2.5 * h;
    for d in [r + 4.0, 2.0 * r + 4.0, 3.0 * r + 4.0] {
        let (x, y) = (loc[0] + look[0] * d, loc[1] + look[1] * d);
        let mut hit = CheckResult::new(1.0);
        vm.single_line_check(&mut hit, Some(a), [x, y, loc[2]], [x, y, top], 0xdf, [r, r, h]);
        let above = hit.location[2] - h - ladder_max[2];
        if hit.time <= 0.0 || hit.time >= 1.0 || hit.normal[2] < 0.7 || hit.location[2] < loc[2] + 8.0 || above > h {
            continue;
        }
        let target = [hit.location[0], hit.location[1], hit.location[2] + 2.0];
        if above < -2.0 * h || !ladder_place_free(vm, a, target) || !ladder_way_open(vm, a, loc, target) {
            continue;
        }
        return Some(target);
    }
    None
}

/// Whether a climber at `loc` can be taken to `target`, up then across. Never through a mover (a
/// closed hatch). The ledge above them is passed through when they fit above it and all the way
/// across; a frame or rails around the ladder's top that the cylinder alone catches are passed
/// when the opening is clear at every height of the body, and on the way up.
fn ladder_way_open(vm: &Vm, a: ObjId, loc: [f32; 3], target: [f32; 3]) -> bool {
    use crate::physics::CheckResult;
    use crate::NativeField as Field;
    let (h, r) = (vm.native_prop(a, Field::CollisionHeight).as_float(), vm.native_prop(a, Field::CollisionRadius).as_float());
    let over = [loc[0], loc[1], target[2]];
    let clear = |from: [f32; 3], to: [f32; 3], extent: [f32; 3]| vm.single_line_check(&mut CheckResult::new(1.0), Some(a), to, from, 0xdf, extent);
    let fits = ladder_place_free(vm, a, over) && clear(over, target, [r - 1.0, r - 1.0, h - 1.0]);
    let opening = || {
        clear(loc, over, [0.0; 3])
            && [-0.9, -0.5, 0.0, 0.5, 0.9].iter().all(|k| {
                let z = target[2] + k * h;
                clear([over[0], over[1], z], [target[0], target[1], z], [0.0; 3])
            })
    };
    if !fits && !opening() {
        return false;
    }
    let half = (over[2] - loc[2]) / 2.0;
    let way_up = vm.multi_point_check([loc[0], loc[1], loc[2] + half], [r - 1.0, r - 1.0, h + half], 0xdf, false, true);
    !way_up.iter().any(|c| c.actor.is_some_and(|o| vm.is_a(o, "Mover")))
}

/// Whether the climber's cylinder, a unit slimmer all round, is clear of the world and of any
/// other actor that blocks it at `place`.
fn ladder_place_free(vm: &Vm, a: ObjId, place: [f32; 3]) -> bool {
    use crate::physics::CheckResult;
    use crate::NativeField as Field;
    let (h, r) = (vm.native_prop(a, Field::CollisionHeight).as_float() - 1.0, vm.native_prop(a, Field::CollisionRadius).as_float() - 1.0);
    // The actors' point check uses the flags of the last trace: a short one, with the climb's.
    let mut hit = CheckResult::new(1.0);
    vm.single_line_check(&mut hit, Some(a), place, [place[0], place[1], place[2] + 0.5], 0xdf, [r, r, h]);
    vm.multi_point_check(place, [r, r, h], 0xdf, true, true).iter().all(|c| c.actor.is_some_and(|o| o == a || vm.is_a(o, "Volume")))
}

/// Whether the ladder help applies to a pawn: the players' pawns.
pub(crate) fn ladder_assist(player: bool) -> bool {
    player
}
