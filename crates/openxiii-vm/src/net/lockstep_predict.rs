//! Lockstep co-op, drawing only: this machine's player drawn where its own keys take it.
//!
//! A step runs once every machine has its commands, so this machine's own commands wait for
//! the input delay (several steps over Wi-Fi) before they move its player: walking felt heavy.
//! Each frame, the player's pawn is moved over the commands this machine already sent but the
//! game has not run yet, by the game's own walking and falling physics (the solo collisions),
//! from the last step's state; the frame draws the view from there. Everything that moving
//! wrote is put back right after (the pawn's and every other written object's properties, the
//! random generator, the log, the ladder exits under way), and nothing it would have told the
//! game happens meanwhile (no event, no octree move; the contacts it made go back with the
//! rest): the game never sees it, and the next step runs the same commands for real.
//!
//! Jumping and crouching are predicted too, as XIIIPlayerController's PlayerWalking does them:
//! the Jump command (bPressedJump) makes XIIIPawn.DoJump's jump, the crouch key toggles the
//! crouch as PlayerInput does (iDuckMem), and ProcessMove gives it to the pawn (bWantsToCrouch,
//! which the walking physics turns into a crouch). The crouch's own eye movement is the step's:
//! the place given for the view keeps the pawn's eyes where the step's are when it crouches or
//! stands up (`eye_place`), and the steps lower or raise the view as the game does.

use std::collections::HashSet;

use crate::lockstep::PlayerCmd;
use crate::physics::{PHYS_FALLING, PHYS_WALKING};
use crate::player_input::{IST_PRESS, IST_RELEASE};
use crate::value::{ObjId, Value};
use crate::NativeField as F;
use crate::Vm;

/// What a prediction wrote, to be put back: the objects' properties before their first write.
#[derive(Default)]
pub(crate) struct Journal {
    seen: HashSet<ObjId>,
    kept: Vec<(ObjId, Vec<Value>)>,
}

/// Buttons predicted (the index in `HeldKeys::down`).
const BUTTONS: usize = 7;

/// The movement buttons of this machine's player (bUp, bDown, bLeft, bRight, bAltRun, bAltJump,
/// bAltDuck as its controller has them after the last step), and what each key does of them.
#[derive(Default, Debug, Clone)]
pub struct HeldKeys {
    down: [bool; BUTTONS],
    /// The bindings these buttons were read from (their profile's), and each key's part.
    buttons: Option<Vec<KeyPart>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Button {
    Up,
    Down,
    Left,
    Right,
    /// bAltRun (the Walking key).
    AltRun,
    /// bAltJump (the Jump key: it also stands a crouched player up).
    AltJump,
    /// bAltDuck (the crouch key, a toggle).
    AltDuck,
}

/// What a key's binding does that the prediction follows: the buttons it holds, and whether
/// its press runs the Jump command (bPressedJump).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct KeyPart {
    buttons: u8,
    jump: bool,
}

/// One step's walking wish: forward and sideways at full range -1…1 (the keys' bUp / bDown,
/// bLeft / bRight as DealWithPlayerInputEvent reads them, or the move stick's push).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wish {
    pub forward: f32,
    pub strafe: f32,
    /// The Walking key is held (bAltRun).
    pub alt_run: bool,
}

/// The buttons a binding's command presses ("button bUp", an alias of it, the default "Jump"
/// alias "Button bAltJump | Jump | Axis aUp Speed=+300.0"...), and its Jump command.
fn button_of(bindings: &crate::input::Bindings, key: u8) -> KeyPart {
    let name = Vm::key_name(i32::from(key));
    if name.is_empty() {
        return KeyPart::default();
    }
    let Some(command) = bindings.command(name) else { return KeyPart::default() };
    let mut command = command.to_ascii_lowercase();
    for _ in 0..4 {
        let alias = bindings.alias_list().iter().find(|(n, _)| command.split('|').any(|part| part.trim() == n.to_ascii_lowercase())).map(|(_, c)| c.to_ascii_lowercase());
        match alias {
            Some(c) if c != command => command = c,
            _ => break,
        }
    }
    // The game's default aliases (DefUser.ini) when the profile has none of its own.
    if bindings.alias_list().iter().all(|(n, _)| !command.split('|').any(|part| part.trim() == n.to_ascii_lowercase())) {
        command = match command.trim() {
            "moveforward" => "button bup".into(),
            "movebackward" => "button bdown".into(),
            "strafeleft" => "button bleft".into(),
            "straferight" => "button bright".into(),
            "jump" => "button baltjump | jump | axis aup speed=+300.0".into(),
            "duck" => "button baltduck | duck | axis aup speed=-300.0".into(),
            _ => command,
        };
    }
    let mut out = KeyPart::default();
    for part in command.split('|') {
        let mut words = part.split_whitespace();
        match words.next() {
            Some("button") => {
                let b = match words.next() {
                    Some("bup") => Button::Up,
                    Some("bdown") => Button::Down,
                    Some("bleft") => Button::Left,
                    Some("bright") => Button::Right,
                    Some("baltrun") => Button::AltRun,
                    Some("baltjump") => Button::AltJump,
                    Some("baltduck") => Button::AltDuck,
                    _ => continue,
                };
                out.buttons |= 1 << b as u8;
            }
            Some("jump") if words.next().is_none() => out.jump = true,
            _ => {}
        }
    }
    out
}

impl HeldKeys {
    fn part(&mut self, bindings: Option<&crate::input::Bindings>, key: u8) -> KeyPart {
        if self.buttons.is_none() {
            let Some(b) = bindings else { return KeyPart::default() };
            self.buttons = Some((0..=255u8).map(|k| button_of(b, k)).collect());
        }
        self.buttons.as_ref().and_then(|v| v.get(usize::from(key)).copied()).unwrap_or_default()
    }

    /// The bindings changed: their buttons are read again.
    pub fn bindings_changed(&mut self) {
        self.buttons = None;
    }

    /// The buttons after command `cmd`'s events (UInput's Button command: a press of any key
    /// bound to it sets it, a release clears it; ResetInput clears them all). True when a press
    /// ran the Jump command.
    fn apply(&mut self, bindings: Option<&crate::input::Bindings>, cmd: &PlayerCmd) -> bool {
        if cmd.reset {
            self.down = [false; BUTTONS];
        }
        let mut jump = false;
        for &(key, action, _) in &cmd.events {
            let part = self.part(bindings, key);
            for b in 0..BUTTONS {
                if part.buttons & (1 << b) == 0 {
                    continue;
                }
                match action {
                    IST_PRESS => self.down[b] = true,
                    IST_RELEASE => self.down[b] = false,
                    _ => {}
                }
            }
            jump |= part.jump && action == IST_PRESS;
        }
        jump
    }

    /// The wish of the keys held, then of `cmd`'s move stick or gamepad (as
    /// DealWithPlayerInputEvent: bDown over bUp, bRight over bLeft, a pushed stick over both).
    fn wish(&mut self, bindings: Option<&crate::input::Bindings>, cmd: &PlayerCmd) -> Wish {
        let _ = bindings;
        let mut w = Wish::default();
        if self.down[Button::Up as usize] {
            w.forward = 1.0;
        }
        if self.down[Button::Down as usize] {
            w.forward = -1.0;
        }
        if self.down[Button::Left as usize] {
            w.strafe = -1.0;
        }
        if self.down[Button::Right as usize] {
            w.strafe = 1.0;
        }
        w.alt_run = self.down[Button::AltRun as usize];
        let stick = match cmd.pad {
            Some(p) => Some((p.axes[0] as f32 / 32768.0, p.axes[1] as f32 / 32768.0)),
            None => cmd.mv,
        };
        if let Some((x, y)) = stick {
            let (strafe, forward) = crate::player_input::analog_move(x, y);
            if strafe != 0.0 || forward != 0.0 {
                w = Wish { forward, strafe, alt_run: w.alt_run };
            }
        }
        w
    }
}

/// The place drawn for a predicted pawn at `at` whose collision height went from `step` (the
/// last step's) to `now`: crouching lowers the pawn by the difference and raises its eyes by
/// as much (Pawn.StartCrouch, EndCrouch), so the view stays where it was until the steps move
/// the eyes.
fn eye_place(at: [f32; 3], step: f32, now: f32) -> [f32; 3] {
    [at[0], at[1], at[2] + (step - now)]
}

impl Vm {
    /// XIIIPawn.DoJump for a prediction (the sound and the animation are the step's): from
    /// the ground, standing, the jump's speed (a tiny one when jumping is not allowed here),
    /// plus a moving floor's, then falling.
    fn predict_do_jump(&mut self, pawn: ObjId) {
        if self.native_prop(pawn, F::IsCrouched).as_bool() || self.native_prop(pawn, F::WantsToCrouch).as_bool() || self.native_prop(pawn, F::Physics).as_byte() != PHYS_WALKING {
            return;
        }
        let jump_z = self.propr(pawn, "JumpZ").as_float();
        let mut v = self.native_prop(pawn, F::Velocity).as_vector();
        v[2] = if self.propr(pawn, "bAllowJump").as_bool() { jump_z } else { jump_z / 100.0 };
        if let Some(base) = self.native_object(pawn, F::Base).filter(|&b| !self.propr(b, "bWorldGeometry").as_bool()) {
            let bv = self.native_prop(base, F::Velocity).as_vector();
            v[0] += bv[0];
            v[1] += bv[1];
        }
        self.set_native_vector(pawn, F::Velocity, v);
        self.set_physics(pawn, PHYS_FALLING, None, [0.0; 3]);
    }

    /// A prediction is running: `obj`'s properties are kept before their first write.
    #[inline]
    pub(crate) fn predict_keep(&mut self, obj: ObjId) {
        let Some(j) = self.predict.as_mut() else { return };
        if !j.seen.insert(obj) {
            return;
        }
        if let Some(x) = self.objects.get(obj).and_then(|x| x.as_ref()) {
            j.kept.push((obj, x.props.iter().cloned().collect()));
        }
    }

    /// The bindings of player `rank` when the movement buttons are to be read from them.
    fn predict_bindings(&self, rank: usize) -> Option<crate::input::Bindings> {
        let l = self.lockstep.as_ref()?;
        if l.predict_keys.buttons.is_some() {
            return None;
        }
        l.profiles.get(rank)?.as_ref().map(|p| p.bindings.clone())
    }

    /// This machine's player's pawn moved over `pending`, its commands sent and not run yet (in
    /// step order), facing `yaw` (the drawn view's): the pawn's place after the last step, then
    /// after each pending command. None when the game moves the player some other way than
    /// walking or falling under its control (a ladder, swimming, the grapple, a cinematic...):
    /// the step's place is drawn.
    pub fn lockstep_predict(&mut self, pending: &[PlayerCmd], yaw: i32) -> Option<Vec<[f32; 3]>> {
        let _math = self.session.math.enter();
        if self.predict.is_some() {
            return None;
        }
        let pc = self.lockstep_local_controller()?;
        let rank = self.lockstep.as_ref()?.local_rank?;
        let pawn = self.native_object(pc, F::Pawn)?;
        if !self.objects.get(pawn).is_some_and(|o| o.is_some()) || self.native_prop(pawn, F::DeleteMe).as_bool() {
            return None;
        }
        let physics = self.native_prop(pawn, F::Physics).as_byte();
        if physics != PHYS_WALKING && physics != PHYS_FALLING {
            return None;
        }
        // Moved by its controller's walking state only (not a cinematic, a dead player, the
        // grapple...).
        let state = self.objects[pc].as_ref()?.state.clone().unwrap_or_default();
        if !state.eq_ignore_ascii_case("PlayerWalking") {
            return None;
        }
        // On the grapple's rope (ProcessMove's bHooked: the rope holds the pawn), or looking
        // through a zoom (ProcessMove slows the walk to 1 %): the step's place.
        if self.propr(pc, "bHooked").as_bool() || self.propr(pc, "DefaultFOV").as_float() != self.propr(pc, "DesiredFOV").as_float() {
            return None;
        }
        let start = self.native_prop(pawn, F::Location).as_vector();
        let mut out = vec![start];
        if pending.is_empty() {
            return Some(out);
        }
        let bindings = self.predict_bindings(rank);
        let mut keys = self.lockstep.as_ref()?.predict_keys.clone();
        keys.down = ["bUp", "bDown", "bLeft", "bRight", "bAltRun", "bAltJump", "bAltDuck"].map(|n| self.propr(pc, n).as_int() != 0);
        // Per command: the walking wish, the Jump command, bAltJump and bAltDuck held.
        let wishes: Vec<(Wish, bool, bool, bool)> = pending
            .iter()
            .map(|c| {
                let jump = keys.apply(bindings.as_ref(), c);
                let w = keys.wish(bindings.as_ref(), c);
                (w, jump, keys.down[Button::AltJump as usize], keys.down[Button::AltDuck as usize])
            })
            .collect();
        let input = self.propr(pc, "PlayerInput").as_object();
        // XIIIPlayerController.Jump: in a ladder's volume the player climbs, and a door that can
        // be climbed starts MayClimbDoor: not walking any more.
        if wishes.iter().any(|w| w.1) {
            let volume = self.native_object(pawn, F::PhysicsVolume);
            let climb = self.propr(pc, "MyInteraction").as_object().is_some_and(|i| self.propr(i, "bCanClimbDoor").as_bool());
            if volume.is_some_and(|v| self.is_a(v, "LadderVolume")) || climb {
                return None;
            }
        }
        if let Some(l) = self.lockstep.as_mut().filter(|l| l.predict_keys.buttons.is_none()) {
            l.predict_keys.buttons = keys.buttons.take();
        }
        let dilation = self.level.map(|l| self.propr(l, "TimeDilation").as_float()).filter(|&d| d != 0.0).unwrap_or(1.0);
        let dt = crate::lockstep::STEP * dilation;
        let seed = self.seed;
        let log = self.log.len();
        // Kept beside the objects' properties (improved/navigation.rs): the predicted fall takes a
        // ladder exit on its way, and the step would find it gone and drop the player back.
        let ladder_exits = self.ladder_exits.clone();
        let last_actor = self.octree_last_actor();
        let objects = self.objects.len();
        self.predict = Some(Box::default());
        self.predict_keep(pawn);
        self.predict_keep(pc);
        let accel_rate = self.propr(pawn, "AccelRate").as_float();
        // DealWithPlayerInputEvent's walk or run (bRun), which the controller's walking gives
        // its pawn (bIsWalking).
        let pct = input.map_or(0.0, |i| self.propr(i, "fPctWalkRun").as_float());
        // The crouch toggle (PlayerInput: iDuckMem, bDuckCheck), from the last step's.
        let force_crouch = input.is_some_and(|i| self.propr(i, "bForceCrouch").as_bool());
        let mut duck_mem = input.map_or(0, |i| self.propr(i, "iDuckMem").as_int());
        let mut duck_check = input.is_some_and(|i| self.propr(i, "bDuckCheck").as_bool());
        let height = self.native_prop(pawn, F::CollisionHeight).as_float();
        let config = self.propr(pc, "ConfigType").as_byte();
        let angle = yaw as f32 * (std::f32::consts::PI / 32768.0);
        let (s, c) = angle.sin_cos();
        for (w, jump, alt_jump, alt_duck) in wishes {
            if !self.objects.get(pawn).is_some_and(|o| o.is_some()) {
                break;
            }
            // PlayerInput: bDuck, the crouch toggled by each press of the crouch key, and the
            // Jump key standing a crouched player up.
            let can_crouch = self.propr(pawn, "bCanCrouch").as_bool();
            let duck = if force_crouch {
                1
            } else if can_crouch {
                if alt_duck && duck_check {
                    duck_check = false;
                    duck_mem = (duck_mem - 1).abs();
                } else if !alt_duck {
                    duck_check = true;
                }
                if alt_jump && 0 < duck_mem {
                    duck_check = false;
                    duck_mem = (duck_mem - 1).abs();
                }
                duck_mem
            } else {
                0
            };
            // XIIIPlayerController's PlayerWalking.PlayerMove: aForward along the view's
            // horizontal axis, aStrafe across it, at full range (beyond AccelRate: calcVelocity
            // takes AccelRate in that direction).
            let mut a = [c * w.forward - s * w.strafe, s * w.forward + c * w.strafe, 0.0];
            let len = (a[0] * a[0] + a[1] * a[1]).sqrt();
            if len > 0.0 {
                let k = accel_rate * w.forward.abs().max(w.strafe.abs()) / len;
                a = a.map(|v| v * k);
            }
            let walk = if config == 1 { w.forward * w.forward + w.strafe * w.strafe < pct * pct } else { w.forward.abs() < pct && w.strafe.abs() < pct } || w.alt_run;
            self.set_prop(pawn, "bIsWalking", Value::Bool(walk));
            self.set_native_vector(pawn, F::Acceleration, a);
            // ProcessMove: the jump (XIIIPawn.DoJump), then the crouch the player wants.
            if jump {
                self.predict_do_jump(pawn);
            }
            if self.native_prop(pawn, F::Physics).as_byte() != PHYS_FALLING {
                if duck == 0 {
                    self.set_native_prop(pawn, F::WantsToCrouch, Value::Bool(false));
                } else if can_crouch {
                    self.set_native_prop(pawn, F::WantsToCrouch, Value::Bool(true));
                }
            } else {
                duck_check = false;
                duck_mem = 0;
                self.set_native_prop(pawn, F::WantsToCrouch, Value::Bool(false));
            }
            self.pawn_perform_physics(pawn, dt);
            let at = self.native_prop(pawn, F::Location).as_vector();
            out.push(eye_place(at, height, self.native_prop(pawn, F::CollisionHeight).as_float()));
        }
        let journal = self.predict.take().filter(|_| true);
        if let Some(j) = journal {
            for (o, props) in j.kept {
                if let Some(x) = self.objects.get_mut(o).and_then(|x| x.as_mut()) {
                    for (i, v) in props.into_iter().enumerate() {
                        if i < x.props.len() {
                            x.props[i] = v;
                        }
                    }
                }
            }
        }
        self.seed = seed;
        self.log.truncate(log);
        self.place_last_actor(last_actor);
        {
            self.ladder_exits = ladder_exits;
        }
        if self.objects.len() != objects {
            return None;
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bindings() -> crate::input::Bindings {
        crate::input::Bindings::from_parts(
            &[("W".into(), "MoveForward".into()), ("S".into(), "MoveBackward".into()), ("A".into(), "StrafeLeft".into()), ("D".into(), "button bRight".into()), ("E".into(), "Use".into())],
            &[("MoveForward".into(), "button bUp".into()), ("MoveBackward".into(), "button bDown".into()), ("StrafeLeft".into(), "button bLeft".into())],
        )
    }

    fn press(key: &str, action: u8) -> PlayerCmd {
        PlayerCmd { events: vec![(Vm::key_code(key).unwrap(), action, 0.0)], ..Default::default() }
    }

    #[test]
    fn movement_keys_give_the_wish_of_deal_with_player_input() {
        let b = bindings();
        let mut k = HeldKeys::default();
        let none = PlayerCmd::default();
        k.apply(Some(&b), &press("W", IST_PRESS));
        assert_eq!(k.wish(Some(&b), &none), Wish { forward: 1.0, strafe: 0.0, alt_run: false });
        k.apply(Some(&b), &press("S", IST_PRESS));
        assert_eq!(k.wish(Some(&b), &none).forward, -1.0, "bDown is read after bUp");
        k.apply(Some(&b), &press("S", IST_RELEASE));
        k.apply(Some(&b), &press("A", IST_PRESS));
        k.apply(Some(&b), &press("D", IST_PRESS));
        assert_eq!(k.wish(Some(&b), &none), Wish { forward: 1.0, strafe: 1.0, alt_run: false });
        k.apply(Some(&b), &press("E", IST_PRESS));
        assert_eq!(k.down, [true, false, true, true, false, false, false], "a key without movement changes nothing");
        // Two keys of one button: releasing either releases the button (as UInput).
        let mut two = HeldKeys::default();
        let b2 = crate::input::Bindings::from_parts(&[("W".into(), "button bUp".into()), ("Up".into(), "button bUp".into())], &[]);
        two.apply(Some(&b2), &press("W", IST_PRESS));
        two.apply(Some(&b2), &press("Up", IST_PRESS));
        two.apply(Some(&b2), &press("Up", IST_RELEASE));
        assert_eq!(two.wish(Some(&b2), &none), Wish::default());
        k.apply(Some(&b), &PlayerCmd { reset: true, ..Default::default() });
        assert_eq!(k.wish(Some(&b), &none), Wish::default());
        // A pushed move stick over the keys.
        k.apply(Some(&b), &press("W", IST_PRESS));
        let w = k.wish(Some(&b), &PlayerCmd { mv: Some((1.0, 0.0)), ..Default::default() });
        assert_eq!((w.forward, w.strafe), (0.0, 1.0));
    }

    #[test]
    fn the_jump_key_holds_its_button_and_runs_the_jump() {
        let b = crate::input::Bindings::from_parts(
            &[("Space".into(), "Jump".into()), ("C".into(), "Duck".into())],
            &[("Jump".into(), "Button bAltJump | Jump | Axis aUp Speed=+300.0".into()), ("Duck".into(), "Button bAltDuck | Duck | Axis aUp Speed=-300.0".into())],
        );
        let mut k = HeldKeys::default();
        assert!(k.apply(Some(&b), &press("Space", IST_PRESS)), "a press of Jump jumps");
        assert!(k.down[Button::AltJump as usize]);
        assert!(!k.apply(Some(&b), &press("Space", IST_RELEASE)), "its release does not");
        assert!(!k.down[Button::AltJump as usize]);
        assert!(!k.apply(Some(&b), &press("C", IST_PRESS)), "the crouch key does not jump");
        assert!(k.down[Button::AltDuck as usize]);
    }
}
