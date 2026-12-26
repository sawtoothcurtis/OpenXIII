//! PC gamepads read by gilrs and passed to the VM as WinDrv saw them (DirectInput,
//! the VM's pad.rs): enumeration (UWindowsClient::EnumJoysticksCallback,
//! at most 4), then the DIJOYSTATE state of each gamepad every frame.
//!
//! An XInput gamepad seen by DirectInput (HID compatibility driver): lX / lY left stick
//! (Y down), lZ combined triggers (left towards +, right towards −), lRx / lRy right stick
//! (Y down), lRz zero; buttons 1 A, 2 B, 3 X, 4 Y, 5 LB, 6 RB, 7 Back, 8 Start, 9 left
//! stick, 10 right stick; the d-pad is the POV hat, which XIII does not read.
//!
//! Hot plugging: the list is redone at each `poll` (gamepads still connected kept in their
//! order, new ones appended); main.rs's loop then redoes NbJoy (set_pad_count) when the count
//! changes, like on Android.
//!
//! A PlayStation gamepad that gilrs does not list on Windows is read by sony_hid.rs.

use gilrs::{Axis, Button, Gilrs};
use openxiii_vm::pad::PadState;

use crate::pad_keys::{B_A, B_B, B_BACK, B_HIGH, B_LB, B_LEFT, B_LOW, B_RB, B_RIGHT, B_START, B_THUMB_L, B_THUMB_R, B_X, B_Y};
use crate::sony_hid::{unlisted, Reading, SonyPad, SonyPads};

/// At most 4 gamepads (EnumJoysticksCallback).
const MAX_PADS: usize = 4;
/// Stick dead zone of the combined gamepad (`merged`).
const DEAD_ZONE: f32 = 0.25;
/// Trigger dead zone of the combined gamepad.
const TRIGGER_DEAD_ZONE: f32 = 0.1;
/// Seconds between two attempts when gilrs could not start.
const RETRY_SECONDS: u64 = 2;

/// A stick inside a round dead zone is at rest; past it, as it is.
fn stick(x: f32, y: f32, dead_zone: f32) -> (f32, f32) {
    if x.hypot(y) < dead_zone {
        (0.0, 0.0)
    } else {
        (x, y)
    }
}

pub struct Pads {
    gilrs: Option<Gilrs>,
    /// PlayStation gamepads read from their HID reports (Windows).
    sony: Option<SonyPads>,
    /// Those gilrs does not list, read at the last `refresh`.
    sony_read: Vec<SonyPad>,
    /// Last failed gilrs start.
    last_try: std::time::Instant,
    /// Connected gamepads, in order (aJoyHandle).
    list: Vec<Pad>,
    /// Local co-op: the d-pad is added to the buttons given to the game (11 to 14), for the
    /// players whose gamepad the game reads itself. Otherwise the buttons are the original ten.
    pub dpad_buttons: bool,
    /// Dead zone of the right stick of the combined gamepad: [`DEAD_ZONE`], or the first player's
    /// own when it is smaller (`set_look_dead_zone`).
    look_dead_zone: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum PadId {
    Gilrs(gilrs::GamepadId),
    Sony(u32),
}

/// Added to a PlayStation gamepad's number in `ids`, apart from gilrs's numbers.
const SONY_ID: u64 = 1 << 32;

/// gilrs's buttons and pad_keys.rs's bits, in the order of the game's buttons (the d-pad last).
const GILRS_BUTTONS: [(Button, u32); 14] = [
    (Button::South, B_A),
    (Button::East, B_B),
    (Button::West, B_X),
    (Button::North, B_Y),
    (Button::LeftTrigger, B_LB),
    (Button::RightTrigger, B_RB),
    (Button::Select, B_BACK),
    (Button::Start, B_START),
    (Button::LeftThumb, B_THUMB_L),
    (Button::RightThumb, B_THUMB_R),
    (Button::DPadUp, B_HIGH),
    (Button::DPadDown, B_LOW),
    (Button::DPadLeft, B_LEFT),
    (Button::DPadRight, B_RIGHT),
];

struct Pad {
    id: PadId,
    /// Vibration, created on first request (None: no force feedback).
    engines: Option<Engines>,
    /// No force feedback (creation refused once: no further attempts).
    without_vibrations: bool,
}

/// The two motors of a gamepad: one permanent effect per motor, whose strength (gain) is set.
/// Dropping it frees the effects.
struct Engines {
    big: gilrs::ff::Effect,
    small: gilrs::ff::Effect,
    force: [f32; 2],
    plays: bool,
}

/// Gamepad vibration wanted: yes, unless OXIII_RUMBLE=0. The scripts' bUseRumble option
/// (User.ini, [XIII.XIIIPlayerController], true by default) also turns it off.
/// The game gets its vibration manager (the consoles' UForceFeedbackManager): improved build only,
/// with a gamepad and vibrations wanted. The PC original never creates it (no ForceFeedbackManager:
/// RumbleFX does nothing), so the faithful build has none.
pub fn vibration_manager_wanted(improved: bool, gamepad: bool, wanted: bool) -> bool {
    improved && gamepad && wanted
}

pub fn vibrations_wanted() -> bool {
    openxiii_package::env::var("OXIII_RUMBLE").map_or(true, |v| v.trim() != "0")
}

impl Engines {
    fn new(gilrs: &mut Gilrs, id: gilrs::GamepadId) -> Option<Self> {
        use gilrs::ff::{BaseEffect, BaseEffectType, EffectBuilder, Replay, Ticks};
        if !gilrs.gamepad(id).is_ff_supported() {
            return None;
        }
        let permanent = |kind| BaseEffect {
            kind,
            scheduling: Replay { after: Ticks::from_ms(0), play_for: Ticks::from_ms(1000), with_delay: Ticks::from_ms(0) },
            envelope: Default::default(),
        };
        let mut effect_value = |kind| EffectBuilder::new().add_effect(permanent(kind)).gamepads(&[id]).gain(0.0).finish(gilrs).ok();
        let big = effect_value(BaseEffectType::Strong { magnitude: u16::MAX })?;
        let small = effect_value(BaseEffectType::Weak { magnitude: u16::MAX })?;
        eprintln!("gamepad: rumble ready");
        Some(Engines { big, small, force: [0.0; 2], plays: false })
    }

    fn set(&mut self, force: [f32; 2]) {
        if force == self.force {
            return;
        }
        self.force = force;
        let gains = self.big.set_gain(force[0]).and(self.small.set_gain(force[1]));
        let plays = force != [0.0; 2];
        let mut r = Ok(());
        if plays != self.plays {
            self.plays = plays;
            r = if plays { self.big.play().and(self.small.play()) } else { self.big.stop().and(self.small.stop()) };
        }
        let report = gains.is_err() || r.is_err();
        if report {
            eprintln!("vibrations {:.2} {:.2}: {gains:?} {r:?}", force[0], force[1]);
        }
    }
}

/// New gamepad order: those of `current` still in `connected`, in their order, then the
/// other connected ones in their order, at most `max`.
fn pad_order<T: PartialEq + Copy>(current: &[T], connected: &[T], max: usize) -> Vec<T> {
    let mut out: Vec<T> = current.iter().copied().filter(|id| connected.contains(id)).collect();
    for &id in connected {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out.truncate(max);
    out
}

impl Pads {
    /// Enumeration at client startup: the connected gamepads, at most 4. Without gilrs, a new
    /// attempt is made every 2 seconds.
    pub fn new() -> Option<Self> {
        let mut pads =
            Pads { gilrs: None, sony: SonyPads::start(), sony_read: Vec::new(), last_try: std::time::Instant::now(), list: Vec::new(), dpad_buttons: false, look_dead_zone: DEAD_ZONE };
        match Gilrs::new() {
            Ok(mut gilrs) => {
                // Windows.Gaming.Input (gilrs) sees no gamepad right after launch: they
                // arrive as "Connected" events a few milliseconds later. We
                // wait for them at most half a second, and 100 ms after the last arrival.
                let start_value = std::time::Instant::now();
                let mut last_value: Option<std::time::Instant> = None;
                while start_value.elapsed().as_millis() < 500 && last_value.is_none_or(|d| d.elapsed().as_millis() < 100) {
                    while let Some(e) = gilrs.next_event() {
                        if matches!(e.event, gilrs::EventType::Connected) {
                            last_value = Some(std::time::Instant::now());
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                pads.gilrs = Some(gilrs);
                pads.refresh();
            }
            Err(e) => eprintln!("gamepads: gilrs unavailable ({e}), new attempt every {RETRY_SECONDS} s"),
        }
        eprintln!("gamepads: {}", pads.list.len());
        Some(pads)
    }

    /// Pending events, then the list of connected gamepads (kept order, new ones at the end).
    fn refresh(&mut self) {
        if self.gilrs.is_none() && self.last_try.elapsed().as_secs() >= RETRY_SECONDS {
            self.last_try = std::time::Instant::now();
            self.gilrs = Gilrs::new().ok();
            if self.gilrs.is_some() {
                eprintln!("gamepads: gilrs started");
            }
        }
        let mut plugged = false;
        let mut connected: Vec<PadId> = Vec::new();
        let mut products: Vec<(u16, u16)> = Vec::new();
        if let Some(gilrs) = &mut self.gilrs {
            while let Some(e) = gilrs.next_event() {
                plugged |= matches!(e.event, gilrs::EventType::Connected | gilrs::EventType::Disconnected);
            }
            for (id, g) in gilrs.gamepads().filter(|(_, g)| g.is_connected()) {
                connected.push(PadId::Gilrs(id));
                products.extend(g.vendor_id().zip(g.product_id()));
            }
        }
        self.sony_read = self.sony.as_ref().map_or_else(Vec::new, |s| unlisted(&s.read(), &products));
        connected.extend(self.sony_read.iter().map(|p| PadId::Sony(p.id)));
        let current: Vec<PadId> = self.list.iter().map(|p| p.id).collect();
        let order = pad_order(&current, &connected, MAX_PADS);
        if order == current {
            return;
        }
        plugged |= order.iter().chain(&current).any(|id| matches!(id, PadId::Sony(_)));
        // A removed gamepad drops its vibration effects.
        let mut old = std::mem::take(&mut self.list);
        self.list = order
            .into_iter()
            .map(|id| match old.iter().position(|p| p.id == id) {
                Some(i) => old.swap_remove(i),
                None => Pad { id, engines: None, without_vibrations: false },
            })
            .collect();
        drop(old);
        if plugged {
            eprintln!("gamepads: {} connected", self.list.len());
        }
        let mut line = format!("gamepads seen: {}", self.list.len());
        for (k, p) in self.list.iter().enumerate() {
            let id = match p.id {
                PadId::Gilrs(id) => id,
                PadId::Sony(id) => {
                    let (vendor, product) = self.sony_read.iter().find(|s| s.id == id).map_or((0, 0), |s| (s.vendor, s.product));
                    line.push_str(&format!(" | {k}: PlayStation gamepad read directly (id {id}, {vendor:04x}:{product:04x})"));
                    continue;
                }
            };
            let Some(gilrs) = &self.gilrs else { continue };
            let g = gilrs.gamepad(id);
            let uuid: String = g.uuid().iter().map(|b| format!("{b:02x}")).collect();
            line.push_str(&format!(" | {k}: \"{}\" (os \"{}\", id {}, uuid {uuid}, mapping {:?})", g.name(), g.os_name(), usize::from(id), g.mapping_source()));
        }
        crate::renderer::diag(&line);
    }

    /// Strength of the two motors (large, small; 0 to 1) of each force-feedback client: client k
    /// goes to the k-th gamepad.
    pub fn vibrate(&mut self, forces: &[[f32; 2]; 4]) {
        let Some(gilrs) = &mut self.gilrs else { return };
        for (k, pad) in self.list.iter_mut().enumerate() {
            let f = forces[k];
            if pad.engines.is_none() {
                if f == [0.0; 2] || pad.without_vibrations {
                    continue;
                }
                // No vibration for a gamepad read directly: nothing is sent to it.
                pad.engines = match pad.id {
                    PadId::Gilrs(id) => Engines::new(gilrs, id),
                    PadId::Sony(_) => None,
                };
                if pad.engines.is_none() {
                    eprintln!("gamepad {k}: no rumble");
                    pad.without_vibrations = true;
                    continue;
                }
            }
            if let Some(m) = pad.engines.as_mut() {
                m.set(f);
            }
        }
    }

    /// Identity of each gamepad, in order (stays the same while it is plugged in).
    pub fn ids(&self) -> Vec<u64> {
        self.list
            .iter()
            .map(|p| match p.id {
                PadId::Gilrs(id) => usize::from(id) as u64,
                PadId::Sony(id) => SONY_ID + u64::from(id),
            })
            .collect()
    }

    /// Number of gamepads (NbJoy).
    pub fn count(&self) -> usize {
        self.list.len()
    }

    /// State of a connected gamepad: axes −1…1 (Y down) and triggers 0…1, buttons as pad_keys.rs's
    /// bits.
    fn reading(&self, id: PadId) -> Option<Reading> {
        let id = match id {
            PadId::Gilrs(id) => id,
            PadId::Sony(id) => return self.sony_read.iter().find(|p| p.id == id).map(|p| p.reading),
        };
        let g = self.gilrs.as_ref()?.gamepad(id);
        if !g.is_connected() {
            return None;
        }
        let axis = |a: Axis| g.axis_data(a).map_or(0.0, |d| d.value());
        let trigger = |b: Button| g.button_data(b).map_or(0.0, |d| d.value());
        let axes = [
            axis(Axis::LeftStickX),
            -axis(Axis::LeftStickY),
            axis(Axis::RightStickX),
            -axis(Axis::RightStickY),
            trigger(Button::LeftTrigger2),
            trigger(Button::RightTrigger2),
        ];
        let buttons = GILRS_BUTTONS.iter().filter(|&&(b, _)| g.is_pressed(b)).fold(0, |bits, &(_, bit)| bits | bit);
        Some(Reading { axes, buttons })
    }

    /// Level selection buttons (choice_level.rs), all gamepads: d-pad or left stick
    /// up / down, A, B, X, Y, LB, RB. Read after `poll`.
    pub fn menu(&self) -> crate::choice_level::ButtonsMenu {
        let mut b = crate::choice_level::ButtonsMenu::default();
        for r in self.list.iter().filter_map(|p| self.reading(p.id)) {
            let (x, y) = (r.axes[0], r.axes[1]);
            let pressed = |bit: u32| r.buttons & bit != 0;
            b.left |= pressed(B_LEFT) || x < -0.5;
            b.right |= pressed(B_RIGHT) || x > 0.5;
            b.high |= pressed(B_HIGH) || y < -0.5;
            b.low_value |= pressed(B_LOW) || y > 0.5;
            b.validate |= pressed(B_A);
            b.return_value |= pressed(B_B);
            b.open_flag |= pressed(B_Y);
            b.weapons |= pressed(B_X);
            b.previous |= pressed(B_LB);
            b.next_one |= pressed(B_RB);
        }
        b
    }

    /// All gamepads combined (the most deflected axis, buttons of either), None without a
    /// gamepad, in pad_android.rs's format: axes lx, ly, rx, ry (−1…1, Y down, dead zone), lt,
    /// rt (0…1); buttons as pad_keys.rs's bits. Read after `poll`.
    pub fn merged(&self) -> Option<([f32; 6], u32)> {
        self.merged_where(|_| true)
    }

    /// The first player's dead zone of the look stick (0…1, gamepad_config.rs): one smaller than
    /// the combined gamepad's own must not be cut here. The game applies the dead zone itself.
    pub fn set_look_dead_zone(&mut self, dead_zone: f32) {
        self.look_dead_zone = DEAD_ZONE.min(dead_zone);
    }

    /// `merged` of the gamepads whose number (handle) `keep` accepts.
    pub fn merged_where(&self, keep: impl Fn(usize) -> bool) -> Option<([f32; 6], u32)> {
        let mut out: Option<([f32; 6], u32)> = None;
        let kept = self.list.iter().enumerate().filter(|(i, _)| keep(*i)).filter_map(|(_, p)| self.reading(p.id));
        for Reading { axes: a, buttons: bits } in kept {
            let (lx, ly) = stick(a[0].clamp(-1.0, 1.0), a[1].clamp(-1.0, 1.0), DEAD_ZONE);
            let (rx, ry) = stick(a[2].clamp(-1.0, 1.0), a[3].clamp(-1.0, 1.0), self.look_dead_zone);
            let t = |v: f32| if v < TRIGGER_DEAD_ZONE { 0.0 } else { v.min(1.0) };
            let pad_axes = [lx, ly, rx, ry, t(a[4]), t(a[5])];
            let (axes, buttons_list) = out.get_or_insert(([0.0; 6], 0));
            for (a, v) in axes.iter_mut().zip(pad_axes) {
                if v.abs() > a.abs() {
                    *a = v;
                }
            }
            *buttons_list |= bits;
        }
        out
    }

    /// Reads the pending events (gamepads plugged or removed) then the state of each gamepad.
    pub fn poll(&mut self) -> Vec<PadState> {
        self.refresh();
        let dpad = self.dpad_buttons;
        self.list
            .iter()
            .map(|p| {
                let r = self.reading(p.id).unwrap_or_default();
                let di = |v: f32| (v.clamp(-1.0, 1.0) * 32767.0) as i32;
                let axes = [di(r.axes[0]), di(r.axes[1]), di(r.axes[4] - r.axes[5]), di(r.axes[2]), di(r.axes[3]), 0];
                let mut buttons = [false; 16];
                for (i, &(_, bit)) in GILRS_BUTTONS.iter().enumerate().filter(|&(i, _)| dpad || i < 10) {
                    buttons[i] = r.buttons & bit != 0;
                }
                PadState { axes, buttons }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{pad_order, stick, DEAD_ZONE, GILRS_BUTTONS};

    /// The combined gamepad's right stick: a dead zone smaller than 0.25 lets the small pushes
    /// through; the default one (40 %) and every larger one cut what they always did.
    #[test]
    fn small_look_dead_zone_is_not_cut_here() {
        let mut pads = super::Pads { gilrs: None, sony: None, sony_read: Vec::new(), last_try: std::time::Instant::now(), list: Vec::new(), dpad_buttons: false, look_dead_zone: DEAD_ZONE };
        for (own, cut) in [(0.05, 0.05), (0.15, 0.15), (0.25, DEAD_ZONE), (0.4, DEAD_ZONE)] {
            pads.set_look_dead_zone(own);
            assert_eq!(pads.look_dead_zone, cut);
            assert_eq!(stick(cut - 0.01, 0.0, pads.look_dead_zone), (0.0, 0.0));
            assert_eq!(stick(0.0, cut + 0.01, pads.look_dead_zone), (0.0, cut + 0.01));
        }
        // Negative control: a push of 0.2 is lost with the default dead zone.
        assert_eq!(stick(0.2, 0.0, DEAD_ZONE), (0.0, 0.0));
    }

    /// `poll` numbers the game's buttons by place in this table, `merged` and the PlayStation
    /// gamepads by bit: both say the same button.
    #[test]
    fn button_places_are_their_bits() {
        for (i, &(b, bit)) in GILRS_BUTTONS.iter().enumerate() {
            assert_eq!(bit, 1 << i, "{b:?}");
        }
    }

    #[test]
    fn order_kept_added_removed_max() {
        // Nothing then a first gamepad.
        assert_eq!(pad_order::<u32>(&[], &[], 4), Vec::<u32>::new());
        assert_eq!(pad_order(&[], &[7], 4), vec![7]);
        // Kept order even if the connected list is sorted differently; new ones at the end.
        assert_eq!(pad_order(&[5, 2], &[1, 2, 5], 4), vec![5, 2, 1]);
        // Removal: the others keep their order.
        assert_eq!(pad_order(&[5, 2, 1], &[1, 5], 4), vec![5, 1]);
        // Removal then plugged again: back at the end.
        assert_eq!(pad_order(&[5, 1], &[1, 2, 5], 4), vec![5, 1, 2]);
        // At most 4.
        assert_eq!(pad_order(&[], &[1, 2, 3, 4, 5, 6], 4), vec![1, 2, 3, 4]);
        assert_eq!(pad_order(&[6, 5, 4, 3], &[1, 2, 3, 4, 5, 6], 4), vec![6, 5, 4, 3]);
        // A fifth gamepad takes the place of one removed.
        assert_eq!(pad_order(&[6, 5, 4, 3], &[1, 3, 4, 5], 4), vec![5, 4, 3, 1]);
        // Everything removed.
        assert_eq!(pad_order(&[1, 2], &[], 4), Vec::<u32>::new());
    }

    /// Random sequences: never more than the maximum, no duplicates, only connected
    /// gamepads, and the relative order of the kept ones never changes.
    #[test]
    fn order_random_sequences() {
        let mut seed: u32 = 0x9E37_79B9;
        let mut draw = |n: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) % n
        };
        let mut current: Vec<u32> = Vec::new();
        for _ in 0..2000 {
            let connected: Vec<u32> = (0..8).filter(|_| draw(3) != 0).collect();
            let next = pad_order(&current, &connected, 4);
            assert!(next.len() <= 4);
            assert!(next.iter().all(|id| connected.contains(id)));
            let mut sorted = next.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(sorted.len(), next.len());
            let kept: Vec<u32> = current.iter().copied().filter(|id| connected.contains(id)).take(4).collect();
            assert_eq!(&next[..kept.len()], &kept[..]);
            assert_eq!(next.len(), connected.len().min(4));
            current = next;
        }
    }
}

#[cfg(test)]
mod faithful_rumble_tests {
    /// The faithful build never creates the vibration manager, even with a gamepad (the PC
    /// original has none). Negative control: the improved build with a gamepad does; without a
    /// gamepad or with vibrations off, neither does.
    #[test]
    fn the_faithful_build_has_no_vibration_manager() {
        assert!(!super::vibration_manager_wanted(false, true, true));
        assert!(super::vibration_manager_wanted(true, true, true));
        assert!(!super::vibration_manager_wanted(true, false, true));
        assert!(!super::vibration_manager_wanted(true, true, false));
    }
}
