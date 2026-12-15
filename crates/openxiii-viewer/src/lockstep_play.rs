//! Network co-op in lockstep, the display layer's side (the VM's is openxiii_vm::lockstep): each
//! step, this machine's player's devices are taken out of the VM as a command, the commands of
//! every player for the step are awaited, the step runs, then its fingerprint is sent.

use std::time::{Duration, Instant};

use crate::renderer::{self, Camera, Renderer};
use crate::{degrees, draw_viewport_frame, game};

use openxiii_vm::lockstep::{Agreement, Desync, PlayerCmd, Profile, Session};
use openxiii_vm::lockstep_meet::{pack, unpack, MeetPoll, Meeting, Met};
use openxiii_vm::Vm;

thread_local! {
    /// Lockstep co-op: screen effect passes of the view drawn next (made by the step).
    pub(super) static LOCKSTEP_FX: std::cell::RefCell<Option<Vec<openxiii_vm::screen_fx::FxPass>>> = const { std::cell::RefCell::new(None) };
    /// Lockstep co-op: the shadow work of the other players' views, drawn with this frame's.
    pub(super) static LOCKSTEP_SHADOW_JOBS: std::cell::RefCell<Vec<renderer::ShadowRender>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Lockstep co-op: the step's own view output while the frame draws a scene seen from the
    /// turned camera (Vm::preview_scene). The shadows are game state: they are updated from what
    /// the step drew, the same on every machine.
    pub(super) static LOCKSTEP_STEP_SCENE: std::cell::RefCell<Option<openxiii_vm::client::ViewOutput>> = const { std::cell::RefCell::new(None) };
}

/// Where the players' commands come from.
pub enum Source {
    /// The other machine, over the network.
    Net(Box<Session>),
    /// Both players on this machine (player 1: keyboard and mouse, player 2: the first gamepad).
    Local,
}

pub struct Runner {
    pub(crate) session: Option<openxiii_vm::lockstep::SessionContext>,
    pub source: Source,
    /// Every player's screen size, in player order.
    pub sizes: Vec<(i32, i32)>,
    /// Step being simulated, from the session's start.
    pub step: u64,
    /// A step began and its end is still to be done.
    open: bool,
    /// The first difference with the other machine was reported.
    pub reported: bool,
    /// A full fingerprint difference was reported (once).
    pub full_reported: bool,
    /// How long to wait for the other machine before giving up.
    pub timeout: Duration,
    /// The step is waiting for the other machine (seconds), for the waiting sign.
    pub waiting: f64,
    /// Seconds of waiting this machine's player chose to add to the timeout (Wait, on the choice
    /// Escape opens during a wait: lockstep_gone_key).
    pub patience: f64,
    /// Step whose own commands were already taken and sent (window, `poll`).
    prepared: Option<u64>,
    wait_from: std::time::Instant,
    /// Step whose state fingerprint was computed (window).
    pub hashed: Option<u64>,
    /// The other machine stopped sending (the session ended early).
    pub lost: bool,
    /// Each player's own settings (player order), applied by the VM to that player.
    pub profiles: Vec<Option<Profile>>,
    /// Instant look: this machine's mouse moves sent but not simulated yet.
    pub look: LookAhead,
    /// Long frames of this machine written in the log (at most STALL_NOTES_MAX).
    long_frames: u64,
    /// This machine's player drawn where its own commands take it (lockstep_predict.rs).
    pub predict: Prediction,
}

/// Seconds a prediction's correction takes to fade (to 1/e).
const PREDICT_SMOOTH: f32 = 0.08;
/// A correction longer than this (Unreal units) is shown at once.
const PREDICT_SNAP: f32 = 96.0;

/// This machine's player drawn ahead (drawing only, lockstep_predict.rs): its view drawn where
/// the commands it sent and the game has not run yet take its pawn, by the solo's walking; what
/// the game then makes of them, when it differs, is reached smoothly.
#[derive(Default)]
pub struct Prediction {
    /// The last frame's place for its last command: (step after which it holds, pawn place).
    last: Option<(u64, [f32; 3])>,
    /// Correction still to fade (added to the predicted place).
    err: [f32; 3],
    /// Last frame's offset of the drawn camera from the one drawn without prediction.
    applied: [f32; 3],
    at: Option<Instant>,
}

fn predict_on() -> bool {
    return true;
}

fn add3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn len3(a: [f32; 3]) -> f32 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

impl Prediction {
    /// The drawn camera's place this frame: `places` (the pawn after the last step `base`, then
    /// after each command sent), `step_camera` the last step's camera place, `normal` the
    /// camera drawn without prediction; None: `normal` as it is.
    fn camera(&mut self, places: Option<&[[f32; 3]]>, base: u64, step_camera: Option<[f32; 3]>, normal: Option<[f32; 3]>, alpha: f32) -> Option<[f32; 3]> {
        let now = Instant::now();
        let dt = self.at.replace(now).map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.25));
        let decay = (-dt / PREDICT_SMOOTH).exp();
        let reference = normal.or(step_camera);
        let (Some(places), Some(cam), Some(reference)) = (places.filter(|p| !p.is_empty()), step_camera, reference) else {
            // Back to the steps' camera: what was ahead fades.
            self.last = None;
            self.err = [0.0; 3];
            self.applied = self.applied.map(|v| v * decay);
            if len3(self.applied) < 0.05 || len3(self.applied) > PREDICT_SNAP {
                self.applied = [0.0; 3];
                return None;
            }
            return reference.map(|r| add3(r, self.applied));
        };
        let n = places.len() - 1;
        // What this frame's commands make of the last frame's last place: the difference fades.
        if let Some((step, place)) = self.last {
            if step >= base && step - base <= n as u64 {
                self.err = add3(self.err, sub3(place, places[(step - base) as usize]));
            }
        }
        self.err = self.err.map(|v| v * decay);
        if len3(self.err) > PREDICT_SNAP {
            self.err = [0.0; 3];
        }
        self.last = Some((base + n as u64, places[n]));
        let off = |k: usize| sub3(places[k], places[0]);
        let ahead = if n == 0 { [0.0; 3] } else { [0, 1, 2].map(|i| off(n - 1)[i] + (off(n)[i] - off(n - 1)[i]) * alpha) };
        let drawn = add3(add3(cam, ahead), self.err);
        self.applied = sub3(drawn, reference);
        Some(drawn)
    }

}

/// Instant look (drawing only): the view turns of this machine's player that the session has
/// not simulated yet (each command carries the turn its frames integrated, `PlayerCmd::turn`,
/// and waits for the input delay) are added to the simulated rotation, so that the drawn view is
/// where the steps will put it. When a step did not apply its turn (a cinematic, a menu, a
/// script holding the view), nothing is added until a step applies one again.
#[derive(Default)]
pub struct LookAhead {
    /// (step that will simulate it, yaw, pitch).
    pending: std::collections::VecDeque<(u64, f32, f32)>,
    last: Option<[i32; 3]>,
    /// The last step with a turn did not apply it.
    held: bool,
}

impl LookAhead {
    fn sent(&mut self, step: u64, cmd: &PlayerCmd) {
        if let Some((y, p)) = cmd.turn {
            if y != 0.0 || p != 0.0 {
                self.pending.push_back((step, y, p));
            }
        }
    }

    /// Step `step` was simulated, the local controller's rotation now `rotation`: its turn
    /// leaves the queue; a turn of some size the rotation did not follow holds the look.
    fn simulated(&mut self, step: u64, rotation: Option<[i32; 3]>) {
        let (mut y, mut p) = (0.0f32, 0.0f32);
        while self.pending.front().is_some_and(|e| e.0 <= step) {
            if let Some((s, dy, dp)) = self.pending.pop_front() {
                if s == step {
                    y += dy;
                    p += dp;
                }
            }
        }
        if let (Some(before), Some(now)) = (self.last, rotation) {
            let d = |a: i32, b: i32| ((b - a) as i16) as f32;
            let (ry, rp) = (d(before[1], now[1]), d(before[0], now[0]));
            let size = y.abs().max(p.abs());
            if size >= 30.0 {
                let followed = ry.abs().max(rp.abs());
                self.held = followed < size * 0.2;
            }
        }
        self.last = rotation;
    }

    /// (yaw, pitch) to add to the drawn view: the turns still waiting and `fresh`, this frame's
    /// turn not sent yet.
    pub fn offset(&self, fresh: (f32, f32)) -> (i32, i32) {
        if self.held {
            return (0, 0);
        }
        let (y, p) = self.pending.iter().fold(fresh, |a, e| (a.0 + e.1, a.1 + e.2));
        (y.round() as i32, p.round() as i32)
    }
}

impl Runner {
    pub fn new(source: Source, sizes: Vec<(i32, i32)>) -> Runner {
        Runner { session: None, source, sizes, step: 0, open: false, reported: false, full_reported: false, timeout: Duration::from_secs(20), waiting: 0.0, patience: 0.0, prepared: None, wait_from: std::time::Instant::now(), hashed: None, lost: false, profiles: Vec::new(), look: LookAhead::default(), long_frames: 0, predict: Prediction::default() }
    }

    /// The host's session, when this machine hosts one.
    pub(crate) fn host_session(&mut self) -> Option<&mut openxiii_vm::lockstep::Session> {
        match &mut self.source {
            Source::Net(s) if s.role == openxiii_vm::lockstep::Role::Host => Some(s),
            _ => None,
        }
    }

    /// This machine's player (0: player 1).
    pub fn local_player(&self) -> Option<usize> {
        match &self.source {
            Source::Net(s) => Some(s.local),
            _ => None,
        }
    }

    /// Before the step's tick: this machine's commands taken and sent, every player's awaited,
    /// the step begun in the VM. False: the step cannot run (the other machine is gone).
    pub fn begin(&mut self, vm: &mut Vm) -> bool {
        if !vm.lockstep_on() {
            if let Some(session) = &self.session { vm.session = session.clone(); }
            vm.lockstep_start(self.sizes.clone());
            vm.lockstep_set_profiles(self.profiles.clone());
        }
        if let Some(l) = vm.lockstep.as_mut() {
            l.local_rank = self.local_player();
        }
        let step = self.step;
        let cmds = match &mut self.source {
            Source::Local => {
                let p1 = vm.lockstep_harvest(true, false);
                let p2 = vm.lockstep_harvest(false, true);
                vec![p1, p2]
            }
            Source::Net(s) => {
                #[allow(unused_mut)]
                let mut own = vm.lockstep_harvest(true, true);
                s.push_local(step, own);
                let mut waited = 0.0;
                let got = s.wait(step, self.timeout, |w| waited = w);
                self.waiting = waited;
                if waited > 0.0 {
                }
                match got {
                    Some(c) => c,
                    None => {
                        self.lost = true;
                        return false;
                    }
                }
            }
        };
        vm.lockstep_begin_step(step, cmds);
        self.open = true;
        true
    }

    /// The window's way of [`Runner::begin`], never blocking: this machine's commands for the
    /// step are taken and sent once, then each call looks whether every player's have come.
    /// Some(true): the step began; Some(false): still waiting (draw and come back); None: the
    /// other machine is gone.
    pub fn poll(&mut self, vm: &mut Vm) -> Option<bool> {
        let Source::Net(_) = &self.source else { return Some(self.begin(vm)) };
        if !vm.lockstep_on() {
            if let Some(session) = &self.session { vm.session = session.clone(); }
            vm.lockstep_start(self.sizes.clone());
            vm.lockstep_set_profiles(self.profiles.clone());
        }
        if let Some(l) = vm.lockstep.as_mut() {
            l.local_rank = self.local_player();
        }
        let step = self.step;
        let Source::Net(s) = &mut self.source else { return None };
        if self.prepared != Some(step) {
            #[allow(unused_mut)]
            let mut own = vm.lockstep_harvest(true, true);
            let sent = own.clone();
            s.push_local(step, own);
            // The step that will simulate it (the input delay later).
            self.look.sent(step + s.effective_delay(step), &sent);
            self.prepared = Some(step);
            self.wait_from = std::time::Instant::now();
        }
        s.pump();
        let Some(cmds) = s.commands(step) else {
            self.waiting = self.wait_from.elapsed().as_secs_f64();
            // Gone: it said goodbye, or nothing came from it for the whole timeout (a machine
            // still on its video or its loading picture keeps sending its keep-alive).
            // While the other machine says it is in the background (Android's home screen), it
            // is waited for longer.
            let timeout = s.timeout_now(self.timeout).as_secs_f64() + self.patience;
            if s.peer_left || self.waiting > timeout && s.silent_for() > timeout {
                return None;
            }
            return Some(false);
        };
        // A stall: the step waited longer than a step for the other machine (shorter waits are the
        // window's frame rhythm, not a hold-up anyone sees).
        if self.waiting > 0.0 {
            let waited = self.wait_from.elapsed().as_secs_f64();
            if waited > 1.0 / f64::from(openxiii_vm::lockstep::STEP_HZ) {
                // The log (every build): each wait long enough to be seen, with what the other
                // machine was doing meanwhile: silent (no datagram: its game or the link held)
                // or still sending (its steps behind: its frames slower than the session's).
                if waited >= STALL_NOTE_MIN && s.stats.stalls < STALL_NOTES_MAX {
                    let behind = s.remote_simulated().map_or(String::from("none yet"), |r| format!("{}", step as i64 - r as i64));
                    eprintln!(
                        "lockstep: waited {:.0} ms at step {step} (last datagram {:.0} ms ago, its steps behind by {behind}, rtt {:.0} ms, delay {})",
                        waited * 1000.0,
                        s.silent_for() * 1000.0,
                        s.stats.rtt * 1000.0,
                        s.effective_delay(step)
                    );
                }
                s.stats.stalls += 1;
                s.note_wait();
                s.stats.stall_time += waited;
                s.stats.longest_stall = s.stats.longest_stall.max(waited);
            }
        }
        self.waiting = 0.0;
        self.patience = 0.0;
        vm.lockstep_begin_step(step, cmds);
        self.open = true;
        Some(true)
    }

    /// The other machine simulated step `step` or a later one (it is in the level loaded for
    /// that step), or left; the session's datagrams are sent and read meanwhile. Always true
    /// for a session that is not over the network.
    pub fn other_reached(&mut self, step: u64) -> bool {
        let Source::Net(s) = &mut self.source else { return true };
        s.pump();
        s.peer_left || s.remote_simulated().is_some_and(|r| r >= step)
    }

    /// How many steps this machine's clock runs ahead of the other machine's (network sessions,
    /// when known; see `Session::clock_ahead`).
    pub fn clock_ahead(&self) -> Option<f64> {
        match &self.source {
            Source::Net(s) => s.clock_ahead(),
            _ => None,
        }
    }

    /// The session's datagrams sent and read, no step taken (a video before the first level):
    /// the other machine keeps hearing from this one.
    pub fn keep_alive(&mut self) {
        if let Source::Net(s) = &mut self.source {
            s.pump();
        }
    }

    /// The other machine skipped the New game video (or is already past it), or left: this
    /// machine's video stops too.
    pub fn other_skipped(&self) -> bool {
        match &self.source {
            Source::Net(s) => s.peer_skipped || s.peer_left,
            _ => false,
        }
    }

    /// This machine goes to the background (Android: the home screen) or is back: the other
    /// machine is told, so that it waits for this one instead of ending the session.
    pub fn tell_paused(&mut self, on: bool) {
        if let Source::Net(s) = &mut self.source {
            s.tell_paused(on);
        }
    }

    /// This machine's player skipped the New game video: the other machine is told.
    pub fn tell_skip(&mut self) {
        if let Source::Net(s) = &mut self.source {
            s.skip_video();
        }
    }

    /// After the step (tick and every player's view): the VM's real devices back, the
    /// fingerprint sent and compared. A new difference with the other machine is returned once.
    pub fn end(&mut self, vm: &mut Vm) -> Option<Desync> {
        if !std::mem::take(&mut self.open) {
            return None;
        }
        vm.lockstep_end_step();
        let fp = vm.lockstep_fingerprint();
        let step = self.step;
        // This step's slice of the periodic full fingerprint (lockstep_full.rs).
        let full = vm.lockstep_full_slice(step);
        if let Some(local) = self.local_player() {
            let rotation = vm.coop.players.get(local).copied().map(|pc| vm.propr(pc, "Rotation").as_rotator());
            self.look.simulated(step, rotation);
        }
        self.step += 1;
        if let Source::Net(s) = &mut self.source {
            s.simulated(step, fp);
            if let Some((period, f)) = full {
                s.simulated_full(period, f);
            }
            // A difference the full fingerprint saw (detection only: the game goes on).
            if let Some((period, part)) = s.full_desync.filter(|_| !self.full_reported) {
                self.full_reported = true;
                let line = format!("FULL DIFFERENCE period={period} (steps {} to {}) part={part}", period * openxiii_vm::lockstep_full::PERIOD, (period + 1) * openxiii_vm::lockstep_full::PERIOD - 1);
                eprintln!("lockstep: {line}");
            }
            s.pump();
            if let Some(d) = s.desync.clone().filter(|_| !self.reported) {
                self.reported = true;
                return Some(d);
            }
        }
        None
    }

    /// End of the session: the other machine is told, the last fingerprints exchanged.
    pub fn finish(&mut self) {
        if let Source::Net(s) = &mut self.source {
            // A moment for the last datagrams (fingerprints) to cross.
            let until = std::time::Instant::now() + Duration::from_millis(500);
            while std::time::Instant::now() < until && !s.peer_left {
                s.pump();
                std::thread::sleep(Duration::from_millis(5));
            }
            s.bye();
        }
    }
}

/// This machine's player's own settings as blob entries: its User.ini and its gamepad settings
/// (its first local player's).
pub fn profile_entries(vm: &mut Vm, pads: &openxiii_vm::gamepad_config::GamepadConfig) -> Vec<(String, Vec<u8>)> {
    let user = vm.config.as_mut().map(|c| c.file_text("User")).unwrap_or_default();
    let system = vm.config.as_mut().map(|c| c.file_text("System")).unwrap_or_default();
    let mut own = openxiii_vm::gamepad_config::GamepadConfig::default();
    own.players[0] = pads.players[0];
    let graphics = local_graphics_profile_value();
    let name = vm.coop_chat_name();
    vec![
        ("profile/User.ini".into(), user.into_bytes()),
        ("profile/Gamepad.ini".into(), own.to_text().into_bytes()),
        ("profile/Graphics".into(), graphics.as_bytes().to_vec()),
        ("profile/Enhancements".into(), local_enhancements_profile_value().into_bytes()),
        ("profile/System.ini".into(), system.into_bytes()),
        // Its name in the co-op chat (the Co-op page's, else the multiplayer one).
        ("profile/CoopName".into(), name.into_bytes()),
    ]
}

/// A player's settings from blob entries (see [`profile_entries`]); None without a User.ini.
pub fn profile_of(entries: &[(String, Vec<u8>)]) -> Option<Profile> {
    let get = |n: &str| entries.iter().find(|e| e.0 == n).map(|e| String::from_utf8_lossy(&e.1).into_owned());
    let mut p = Profile::from_texts(&get("profile/User.ini")?, &get("profile/Gamepad.ini").unwrap_or_default());
    p.enhanced = get("profile/Graphics").map(|g| g.trim() == "1");
    p.enhancements = get("profile/Enhancements").and_then(|t| openxiii_vm::enhancements::from_profile_text(&t)).map(|e| e.pack());
    p.name = get("profile/CoopName").map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
    Some(p)
}

fn fnv(h: &mut u64, b: &[u8]) {
    for &x in b {
        *h ^= u64::from(x);
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

/// Checksum of a map's file (both machines must have the same).
pub fn map_checksum(game: &std::path::Path, map: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let name = map.split(['?', '#']).next().unwrap_or(map).to_ascii_lowercase();
    let name = name.strip_suffix(".unr").unwrap_or(&name).to_string();
    let mut found = false;
    if let Ok(dir) = std::fs::read_dir(game.join("Maps")) {
        for e in dir.flatten() {
            let f = e.file_name().to_string_lossy().to_ascii_lowercase();
            if f == format!("{name}.unr") {
                if let Ok(b) = std::fs::read(e.path()) {
                    fnv(&mut h, &b);
                    found = true;
                }
            }
        }
    }
    // Not one of the game's maps: a mod's (its level, as the game finds it).
    if !found {
        if let Ok(b) = std::fs::read(openxiii_package::library::map_path(game, &format!("{name}.unr"))) {
            fnv(&mut h, &b);
        }
    }
    h
}

/// Game version and data checksum both machines must share: this build's version, the sizes of
/// the game's code packages and the mods in use.
/// This build's identity (build.rs): commit and changes, game features, tools, pointer width
/// and byte order, profile. Not the renderer features nor the operating system / processor
/// family: the lockstep simulation uses portable math.
pub const BUILD_ID: &str = env!("OXIII_BUILD_ID");

/// What the data checksum both machines must share ([`DataParts::checksum`]) is made of: this
/// build's version, the game's code packages (System\*.u), its sound banks and voice packages
/// (Sounds\*.uax, Sounds\PC\*.hxc/*.hsc), each with its size, and the mods in use.
pub struct DataParts {
    pub system: std::path::PathBuf,
    /// (lowercase name, size), sorted.
    pub code: Vec<(String, u64)>,
    /// The two sound folders, each with its (lowercase name, size), sorted.
    pub sounds: Vec<(std::path::PathBuf, Vec<(String, u64)>)>,
    pub mods: Vec<String>,
}

/// The entry `name` of `dir` whatever its case (the folders of a copy made on another system
/// may be named "sounds" or "pc"), `dir/name` when none.
fn sub_any_case(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let exact = dir.join(name);
    if exact.is_dir() {
        return exact;
    }
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .find(|e| e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(name)) && e.path().is_dir())
        .map_or(exact, |e| e.path())
}

impl DataParts {
    pub fn read(game: &std::path::Path, mods: &[String]) -> DataParts {
        let files = |dir: &std::path::Path, keep: &dyn Fn(&str) -> bool| -> Vec<(String, u64)> {
            let mut v: Vec<(String, u64)> = std::fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().to_ascii_lowercase();
                    keep(&n).then(|| (n, e.metadata().map_or(0, |m| m.len())))
                })
                .collect();
            v.sort();
            v
        };
        let system = openxiii_package::system_dir(game);
        let code = files(&system, &|n| n.ends_with(".u"));
        // The sound banks and voice packages: a voice of another length or language would time
        // the scenes differently.
        let sounds_dir = sub_any_case(game, "Sounds");
        let pc = sub_any_case(&sounds_dir, "PC");
        let sound = |n: &str| n.ends_with(".uax") || n.ends_with(".hxc") || n.ends_with(".hsc");
        let sounds = vec![(sounds_dir.clone(), files(&sounds_dir, &sound)), (pc.clone(), files(&pc, &sound))];
        DataParts { system, code, sounds, mods: mods.to_vec() }
    }

    /// The checksum both machines compare.
    pub fn checksum(&self) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        fnv(&mut h, openxiii_vm::lockstep::GAME_VERSION.as_bytes());
        fnv(&mut h, &openxiii_vm::lockstep::PROTOCOL.to_le_bytes());
        for (n, l) in self.code.iter().chain(self.sounds.iter().flat_map(|(_, v)| v.iter())) {
            fnv(&mut h, n.as_bytes());
            fnv(&mut h, &l.to_le_bytes());
        }
        for m in &self.mods {
            fnv(&mut h, m.as_bytes());
        }
        h
    }

    /// The version, then each part's own checksum, "version=…;code=…;sounds=…;mods=…"
    /// (Meeting::set_parts): every input of the checksum is in one part.
    pub fn parts(&self) -> String {
        let sum = |items: &mut dyn Iterator<Item = &(String, u64)>| {
            let mut h = 0xcbf2_9ce4_8422_2325u64;
            for (n, l) in items {
                fnv(&mut h, n.as_bytes());
                fnv(&mut h, &l.to_le_bytes());
            }
            h
        };
        let mut m = 0xcbf2_9ce4_8422_2325u64;
        for x in &self.mods {
            fnv(&mut m, x.as_bytes());
            fnv(&mut m, b"\n");
        }
        format!("version={}.{};code={:016x};sounds={:016x};mods={m:016x}", openxiii_vm::lockstep::GAME_VERSION, openxiii_vm::lockstep::PROTOCOL, sum(&mut self.code.iter()), sum(&mut self.sounds.iter().flat_map(|(_, v)| v.iter())))
    }

    /// The text of the co-op fingerprint file: every file and mod taken into account.
    pub fn report(&self, game: &std::path::Path, role: &str) -> String {
        use std::fmt::Write;
        let mut s = String::new();
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let _ = writeln!(s, "OpenXIII network co-op fingerprint, written when a co-op game is hosted or joined.");
        let _ = writeln!(s, "Both machines must have the same fingerprint. Compare this file with the other machine's.");
        let _ = writeln!(s);
        let _ = writeln!(s, "Written: {secs} (seconds since 1970, UTC)");
        let _ = writeln!(s, "Role: {role}");
        let _ = writeln!(s, "Version: {} (protocol {})", openxiii_vm::lockstep::GAME_VERSION, openxiii_vm::lockstep::PROTOCOL);
        let _ = writeln!(s, "Build: {BUILD_ID}");
        let _ = writeln!(s, "Game folder: {}", game.display());
        let _ = writeln!(s, "Fingerprint: {:016x}", self.checksum());
        let _ = writeln!(s, "Parts: {}", self.parts());
        let _ = writeln!(s);
        let _ = writeln!(s, "[code] {} ({} file(s))", self.system.display(), self.code.len());
        for (n, l) in &self.code {
            let _ = writeln!(s, "{n}\t{l}");
        }
        for (dir, v) in &self.sounds {
            let _ = writeln!(s);
            let _ = writeln!(s, "[sounds] {} ({} file(s){})", dir.display(), v.len(), if dir.is_dir() { "" } else { ", folder not found" });
            for (n, l) in v {
                let _ = writeln!(s, "{n}\t{l}");
            }
        }
        let _ = writeln!(s);
        #[cfg(feature = "mods")]
        let folder = openxiii_mods::mods_folder().map_or_else(|| "none".to_string(), |d| d.display().to_string());
        #[cfg(not(feature = "mods"))]
        let folder = "none (this build has no mods)".to_string();
        let _ = writeln!(s, "[mods] {folder} ({} mod(s) in use)", self.mods.len());
        for m in &self.mods {
            let _ = writeln!(s, "{m}");
        }
        s
    }
}

/// Name of the co-op fingerprint file.
const FINGERPRINT_FILE: &str = "co-op-fingerprint.txt";

/// Where the co-op fingerprint file goes: next to XIII.exe (Android: the OpenXIII folder of
/// shared storage, where the Mods folder is, so that it can be copied over USB).
fn fingerprint_places() -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    #[cfg(target_os = "android")]
    {
        #[cfg(feature = "mods")]
        if let Some(d) = openxiii_mods::mods_folder().and_then(|m| m.parent().map(std::path::Path::to_path_buf)) {
            out.push(d);
        }
        out.push(std::path::PathBuf::from("/sdcard/OpenXIII"));
    }
    #[cfg(not(target_os = "android"))]
    if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(std::path::Path::to_path_buf)) {
        out.push(d);
    }
    out.push(crate::launcher::folder_data());
    out
}

/// Writes the co-op fingerprint file (see [`DataParts::report`]); its path, if written.
fn write_fingerprint(text: &str) -> Option<std::path::PathBuf> {
    for d in fingerprint_places() {
        let _ = std::fs::create_dir_all(&d);
        let file = d.join(FINGERPRINT_FILE);
        if std::fs::write(&file, text).is_ok() {
            eprintln!("lockstep: co-op fingerprint written to {}", file.display());
            return Some(file);
        }
    }
    None
}

/// Adds `line` at the end of the co-op fingerprint file written last (a refusal).
fn note_in_fingerprint(file: &std::path::Path, line: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(file) {
        let _ = writeln!(f, "\n{line}");
    }
}

/// It is always written to stderr and to the session's log.
pub(crate) fn differ_shown() -> bool {
    {
        false
    }
}

/// A line about the session's network (end of a capture run, testing).
pub fn report(r: &Runner) -> String {
    match &r.source {
        Source::Net(s) => {
            let st = &s.stats;
            format!(
                "lockstep: {} steps, stalls {} ({:.2} s in all, longest {:.3} s), rtt {:.1} ms (max {:.1}), delay {} (max {}), sent {} received {}, fingerprints compared {}, desync {}, full fingerprints compared {} (difference {})",
                r.step,
                st.stalls,
                st.stall_time,
                st.longest_stall,
                st.rtt * 1000.0,
                st.rtt_max * 1000.0,
                st.delay,
                st.delay_max,
                st.sent,
                st.received,
                st.compared,
                s.desync.as_ref().map_or("none".to_string(), |d| format!("step {} ({}; {} steps, the last {})", d.step, d.kind, st.differed, st.last_differed)),
                s.full_compared,
                s.full_desync.map_or("none".to_string(), |(p, part)| format!("period {p}, {part}"))
            )
        }
        _ => format!("lockstep: {} steps (no network)", r.step),
    }
}

/// Port of a lockstep session when the address gives none (the game's own).
pub const PORT: u16 = 7777;
/// How long a host waits for its guest, and a guest for its host (seconds).
const MEET_WAIT: u64 = 600;
/// Seconds a step must have waited for the other machine before Escape opens the Wait / Quit
/// choice (shorter waits are the network's rhythm; Escape then opens the in-game menu as usual).
const GONE_CHOICE_AFTER: f64 = 0.5;
/// The host lists its game in progress again after waiting this long for its guest (a moment's
/// wait is the link's).
const GONE_LISTED_AFTER: f64 = 3.0;
/// Real time a late machine may owe the session, in steps (beyond it, the session slows down).
const CATCH_UP: u32 = 8;
/// Clock sync: steps of advance over the other machine left alone (the estimate's own noise),
/// how much slower the session time passes per step of advance beyond it, and at most.
const CLOCK_DEAD: f64 = 0.5;
const CLOCK_SLOW_PER_STEP: f64 = 0.04;
const CLOCK_SLOW_MAX: f64 = 0.1;

fn clock_sync_on() -> bool {
    {
        true
    }
}
/// Waits for the other machine and frames of this one written one by one in the log: from this
/// long (seconds), at most this many in a session.
const STALL_NOTE_MIN: f64 = 0.05;
const STALL_NOTES_MAX: u64 = 300;

/// Steps the window may run in one frame to catch up: a slow machine that ran more drew longer
/// and longer frames, each owing more steps to the next (a spiral of 5 to 8 steps a frame).
const STEPS_PER_FRAME: u32 = 3;
/// Frames in a row a late machine may leave undrawn, its time going to the steps.
const UNDRAWN_IN_A_ROW: u32 = 1;

fn steps_per_frame() -> u32 {
    STEPS_PER_FRAME
}

fn undrawn_in_a_row() -> u32 {
    UNDRAWN_IN_A_ROW
}

/// The mods this machine plays with: the ones both machines must have the same (`common`,
/// "<folder>:<sum>", counted in the data checksum), and the levels the map-only mods bring
/// (`levels`: lowercase map, mod folder, sum), compared level by level (a session ends when it
/// goes to a level the two machines do not share).
#[derive(Default)]
pub struct ModsInUse {
    pub common: Vec<String>,
    pub levels: Vec<(String, String, String)>,
}

impl ModsInUse {
    /// The list a meeting sends (Meeting::set_mods).
    pub fn wire(&self) -> String {
        let clean = |s: &str| s.replace([';', '\n'], "_");
        let common = self.common.iter().map(|c| format!("c:{}", clean(c)));
        let levels = self.levels.iter().map(|(m, f, s)| format!("m:{}:{}:{s}", clean(m).replace(':', "_"), clean(f)));
        common.chain(levels).collect::<Vec<_>>().join(";")
    }
}

/// The mods this machine plays with (see [`ModsInUse`]), the ones the game loaded: not the
/// examples, the guide or an earlier package's examples folder, nor a mod turned off
/// (openxiii_mods::discover); none when the mods are turned off (--no-mods, OXIII_NO_MODS=1).
fn mods_in_use(game: &std::path::Path) -> ModsInUse {
    #[cfg(feature = "mods")]
    {
        // Each mod's checksum: its files' relative names and sizes.
        fn walk(dir: &std::path::Path, base: &std::path::Path, out: &mut Vec<(String, u64)>) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, base, out);
                } else {
                    let rel = p.strip_prefix(base).map_or(String::new(), |r| r.to_string_lossy().to_ascii_lowercase().replace('\\', "/"));
                    out.push((rel, e.metadata().map_or(0, |m| m.len())));
                }
            }
        }
        let sum = |p: &std::path::Path| {
            let mut files = Vec::new();
            walk(p, p, &mut files);
            files.sort();
            let mut h = 0xcbf2_9ce4_8422_2325u64;
            for (f, l) in files {
                fnv(&mut h, f.as_bytes());
                fnv(&mut h, &l.to_le_bytes());
            }
            format!("{h:016x}")
        };
        let mut out = ModsInUse::default();
        if openxiii_mods::disabled(&std::env::args().collect::<Vec<_>>()) {
            return out;
        }
        let Some(folder) = openxiii_mods::mods_folder() else { return out };
        let found = openxiii_mods::discover(&folder);
        let mut library = None;
        for m in &found.mods {
            let name = m.folder_name.to_ascii_lowercase();
            match map_only_levels(m, game, &mut library) {
                Some(levels) => {
                    let s = sum(&m.folder);
                    out.levels.extend(levels.into_iter().map(|l| (l, name.clone(), s.clone())));
                }
                None => out.common.push(format!("{name}:{}", sum(&m.folder))),
            }
        }
        // The classic mods change the game's own files: always counted.
        for c in &found.classic {
            out.common.push(format!("{}:{}", c.folder_name.to_ascii_lowercase(), sum(&folder.join(&c.folder_name))));
        }
        out.common.sort();
        out.levels.sort();
        out
    }
    #[cfg(not(feature = "mods"))]
    {
        let _ = game;
        ModsInUse::default()
    }
}

/// The levels (lowercase map names) of mod `m` when all it does stays in its own levels, so
/// that a session that never goes to them plays the same with or without it: it brings maps
/// (and packages they use), and everything else it changes is on those maps only (models,
/// sounds and textures replaced may also be ones the game does not have, its own packages').
/// None (the mod counts in the
/// data checksum) for anything else: keys, characters, packages or banks to load, first-person
/// arms, new classes, scripts, changes on other maps or on a selector ("*", "solo"), and values
/// or replacements of what the game has. `library`: the game's packages, read when first needed.
#[cfg(feature = "mods")]
fn map_only_levels(m: &openxiii_mods::Mod, game: &std::path::Path, library: &mut Option<Option<openxiii_package::library::Library>>) -> Option<Vec<String>> {
    let own = openxiii_mods::own_maps::find(&m.folder, &m.folder_name);
    let levels: Vec<String> = own.iter().filter(|p| p.map).map(|p| p.name.to_ascii_lowercase()).collect();
    if levels.is_empty() || !m.actions.is_empty() || !m.characters.is_empty() || !m.loads.is_empty() || !m.arms.is_empty() || !m.new_classes.is_empty() || !m.scripts.is_empty() {
        return None;
    }
    let own_level = |map: &str| levels.iter().any(|l| l.eq_ignore_ascii_case(map));
    if !m.edits.iter().all(|e| own_level(&e.map)) || !m.select_levels.iter().all(|s| own_level(&s.map)) {
        return None;
    }
    // "Package.Object": an object the game does not have, in one of the mod's own packages or
    // in a package of the game (a PS2 package that stands in for the game's on the mod's map).
    let mut outside_game = |path: &str| {
        let Some((package, _)) = path.split_once('.') else { return false };
        let ours = own.iter().any(|p| !p.map && p.name.eq_ignore_ascii_case(package));
        let lib = library.get_or_insert_with(|| openxiii_package::library::Library::new(game).ok());
        let Some(lib) = lib.as_mut() else { return false };
        let in_game = lib.file_of(package).is_some_and(|f| !f.starts_with(&m.folder));
        (ours || in_game) && !(in_game && lib.resolve(path).is_some())
    };
    // Class values only on the mod's own maps: a value given for every map loads its class's
    // package on every map (mod_preload.rs), even a class of the mod's own packages (Barfight's
    // XIDPawnPS2 brings its PS2 classes into every level, and the full fingerprint of a session
    // with it on one machine only differed from the first period on).
    let values = m.overrides.iter().all(|o| o.map.as_deref().is_some_and(own_level));
    let replaced = m.sounds.iter().filter_map(|s| s.replace.as_deref()).chain(m.textures.iter().filter_map(|t| t.replace.as_deref())).chain(m.models.iter().filter_map(|x| x.replace.as_deref())).collect::<Vec<_>>();
    (values && replaced.into_iter().all(|r| outside_game(r))).then_some(levels)
}

/// The reason a session cannot go to `map`: a level a mod brings on one machine only, or in
/// another version on each (`levels`: lowercase map, mod folder, from the meeting).
fn other_level(levels: &[(String, String)], map: &str) -> Option<String> {
    let (_, folder) = levels.iter().find(|(m, _)| m.eq_ignore_ascii_case(map))?;
    Some(format!("other level: {map} (mod {folder})"))
}

/// A lockstep meeting under way in the window (it keeps drawing while it waits).
pub struct MeetState {
    pub meeting: Meeting,
    /// The travel that started it (the host's start map; the guest's join of the host).
    pub req: openxiii_vm::travel::TravelRequest,
    pub guest: bool,
    pub size: (i32, i32),
    pub extra: u32,
    pub start_mode: Option<openxiii_vm::local_play::CoopStart>,
    pub mine: Vec<(String, Vec<u8>)>,
    /// The co-op fingerprint file written for this meeting (a refusal is added to it).
    pub fingerprint: Option<std::path::PathBuf>,
}

/// "Chars=1.0,3.2" of a start's settings: both players' (roster index, variant).
fn characters_of(settings: &str) -> Option<[(u8, u8); 2]> {
    let v = settings.split(';').find_map(|kv| kv.strip_prefix("Chars="))?;
    let mut it = v.split(',').map(|c| {
        let (r, k) = c.split_once('.')?;
        Some((r.parse::<u8>().ok()?, k.parse::<u8>().ok()?))
    });
    Some([it.next()??, it.next()??])
}

/// The rank of the view this machine presents: its own player's, or during a cinematic the
/// player it holds (Vm::coop_cine_shown_rank), as split screen shows that one alone. Drawing
/// only: every machine still makes every view in player order.
pub(super) fn shown_rank(g: &game::Game, r: &Runner) -> usize {
    let local = r.local_player().unwrap_or(0);
    g.vm.coop_cine_shown_rank().filter(|&k| k < g.vm.engine.client.viewports.len()).unwrap_or(local)
}

/// Lockstep co-op: another player's view (a cinematic, shown_rank) has their screen's size;
/// shown in this window, it is scaled to fit, centred, keeping its shape (scene and canvas),
/// instead of being drawn at that size from the window's corner (cut off on a smaller screen,
/// a black strip on a larger one). Drawing only.
pub(super) fn fit_view_to_window(f: &mut openxiii_vm::client::ViewportFrame, client: (u32, u32)) {
    let (w, h) = (f.rect[2].max(1) as f32, f.rect[3].max(1) as f32);
    let (cw, ch) = (client.0.max(1) as f32, client.1.max(1) as f32);
    if (w, h) == (cw, ch) {
        return;
    }
    let s = (cw / w).min(ch / h);
    let (fw, fh) = ((w * s).round(), (h * s).round());
    let (ox, oy) = (((cw - fw) / 2.0).round(), ((ch - fh) / 2.0).round());
    // The canvas's primitives stay relative to the view's origin (draw_viewport_frame adds it).
    for d in &mut f.hud {
        openxiii_vm::gui::place_scaled(d, s, [0.0, 0.0]);
    }
    if let Some(r) = f.scene.as_mut() {
        let at = |v: i32, origin: i32| (v - origin) as f32 * s;
        *r = [(ox + at(r[0], f.rect[0])) as i32, (oy + at(r[1], f.rect[1])) as i32, (r[2] as f32 * s) as i32, (r[3] as f32 * s) as i32];
    }
    f.rect = [ox as i32, oy as i32, fw as i32, fh as i32];
}

/// Advance every split-screen viewport during fixed-step capture in player order.
pub(super) fn draw_capture_views(
    g: &mut game::Game,
    size: (u32, u32),
) {
    for (_i, slot) in g.active_viewports().into_iter().enumerate() {
        let drawn = g.draw_viewport(slot, size);
        if let Some(f) = drawn {
            let _ = g.vm.screen_fx_frame(f.player, f.view.map(|v| v.1));
        }
    }
}

/// Lockstep co-op: the shadow update split screen does at the present of another player's
/// view (`update_shadows` for viewport `slot`), with that view's own output and view put in the
/// VM meanwhile; its shadow work, to draw with this machine's frame.
fn other_view_shadows(
    r: &Renderer,
    g: &mut game::Game,
    c: &game::Characters,
    output: &mut openxiii_vm::client::ViewOutput,
    view: Option<(Option<openxiii_vm::value::ObjId>, [f32; 3], [i32; 3])>,
    slot: u8,
    frame: u32,
) -> Vec<renderer::ShadowRender> {
    let Some((_, eye, _)) = view else { return Vec::new() };
    let vm_output = g.vm.swap_view_output(std::mem::take(output));
    let kept_view = g.swap_view(view);
    let jobs = g.update_shadows(c, eye, &|k| r.cartoon_dir(k), frame, Some(slot));
    *output = g.vm.swap_view_output(vm_output);
    g.swap_view(kept_view);
    jobs
}

/// Frames of the level drawn off screen behind the loading picture of a session's travel, once a
/// step made this machine's view (`lockstep_hold_frame`), before the picture goes.
const HOLD_WARM_FRAMES: u32 = 4;

/// Steps both machines simulate behind the loading picture of a session's travel before it goes
/// (`lockstep_hold_frame`): a second of the level.
const HOLD_SETTLE_STEPS: u64 = 60;

impl crate::App {
    /// Lockstep co-op: while the window is minimized or hidden, Windows sends it no redraw, yet
    /// the other machine needs this one's steps: frames without drawing run at the steps' pace
    /// (sleeping between them, no busy loop), the game going on as with the window shown.
    pub(super) fn run_background_lockstep(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        use winit::application::ApplicationHandler;
        use winit::event::WindowEvent;
        use winit::event_loop::ControlFlow;
        let hidden = self.occluded || self.window.as_ref().and_then(|w| w.is_minimized()).unwrap_or(false);
        if self.lockstep.is_none() || self.game.is_none() || !hidden {
            if self.background_last.take().is_some() {
                event_loop.set_control_flow(ControlFlow::Wait);
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            return;
        }
        const PERIOD: std::time::Duration = std::time::Duration::from_micros(1_000_000 / openxiii_vm::lockstep::STEP_HZ as u64);
        let now = Instant::now();
        if self.background_last.is_none_or(|t| now - t >= PERIOD) {
            self.background_last = Some(now);
            if let Some(id) = self.window.as_ref().map(|w| w.id()) {
                self.background_frame = true;
                self.window_event(event_loop, id, WindowEvent::RedrawRequested);
                self.background_frame = false;
            }
        }
        let next = self.background_last.unwrap_or(now) + PERIOD;
        event_loop.set_control_flow(ControlFlow::WaitUntil(next));
    }

    /// Draw this machine's most recent lockstep view into the current frame.
    /// The camera place of this machine's view drawn ahead (`Prediction`), None: the steps'.
    fn lockstep_predicted_camera(&mut self, view: Option<(Option<openxiii_vm::value::ObjId>, [f32; 3], [i32; 3])>, normal: Option<[f32; 3]>, look_yaw: i32, own: bool, alpha: f32) -> Option<[f32; 3]> {
        let (Some(g), Some(l)) = (self.game.as_mut(), self.lockstep.as_mut()) else { return None };
        let base = l.step.wrapping_sub(1);
        let places = match (own, view, &l.source) {
            (true, Some((_, _, rot)), Source::Net(s)) => {
                let pending = s.local_from(l.step);
                let places = g.vm.lockstep_predict(&pending, rot[1].wrapping_add(look_yaw));
                places
            }
            _ => None,
        };
        l.predict.camera(places.as_deref(), base, view.map(|v| v.1), normal, alpha)
    }

    pub(super) fn draw_lockstep_view(
        &mut self,
        lockstep_view: Option<(openxiii_vm::client::ViewportFrame, Vec<openxiii_vm::screen_fx::FxPass>)>,
        client: (u32, u32),
        target: &wgpu::TextureView,
    ) {
        let sign = if lockstep_view.is_some() { self.lockstep_sign(client.0 as f32, client.1 as f32) } else { Vec::new() };
        let steps_only = false;
        // The presented view's player: this machine's, or a cinematic's (shown_rank, the same
        // rank the last step kept the view of).
        let local_rank = self.lockstep.as_ref().and_then(|l| l.local_player()).unwrap_or(0);
        let shown = match (&self.game, &self.lockstep) {
            (Some(g), Some(l)) => shown_rank(g, l),
            _ => local_rank,
        };
        let fresh = self.game.as_ref().and_then(|g| g.vm.lockstep.as_ref()).map_or((0.0, 0.0), |l| l.local_look.acc);
        // Another player's view (a cinematic): this machine's look does not turn it; nor while
        // the game holds this player's view whatever the look (a cinematic's NoControl, a
        // camera's view, the end of the game: Vm::lockstep_look_follows), where the drawn view
        // would turn with the mouse and jump back once the steps show it did not.
        let follows = match (&self.game, lockstep_view.as_ref().and_then(|(f, _)| f.player)) {
            (Some(g), Some(pc)) => g.vm.lockstep_look_follows(pc),
            _ => true,
        };
        let look = self.lockstep.as_ref().filter(|_| !steps_only && shown == local_rank && follows).map_or((0, 0), |l| l.look.offset(fresh));
        let step_place = false;
        let alpha = ((self.lockstep_time * f64::from(openxiii_vm::lockstep::STEP_HZ)) as f32).clamp(0.0, 1.0);
        let last_step = self.lockstep.as_ref().map_or(0, |l| l.step).wrapping_sub(1);
        let camera_from = match (self.lockstep_view_prev, lockstep_view.as_ref().and_then(|(f, _)| f.view)) {
            (Some((step, actor, from, _)), Some((now_actor, now, _)))
                if !step_place && step.wrapping_add(1) == self.lockstep_view_step && self.lockstep_view_step == last_step && actor == now_actor && {
                    let d = [0, 1, 2].map(|i| now[i] - from[i]);
                    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() <= openxiii_vm::lockstep_interp::SNAP_DISTANCE
                } =>
            {
                Some(from)
            }
            _ => None,
        };
        let camera_place = match (camera_from, lockstep_view.as_ref().and_then(|(f, _)| f.view)) {
            (Some(from), Some((_, now, _))) => Some([0, 1, 2].map(|i| from[i] + (now[i] - from[i]) * alpha)),
            _ => None,
        };
        // This machine's player drawn where the commands it sent take it (Prediction).
        let camera_place = if predict_on() { self.lockstep_predicted_camera(lockstep_view.as_ref().and_then(|(f, _)| f.view), camera_place, look.0, shown == local_rank && follows, alpha).or(camera_place) } else { camera_place };
        let step_turn = false;
        let camera_turn = match (camera_from, self.lockstep_view_prev, lockstep_view.as_ref().and_then(|(f, _)| f.view)) {
            (Some(_), Some((_, _, _, from_rot)), Some((_, _, now_rot))) if !step_turn && (!follows || shown != local_rank) => {
                view_turn_between(from_rot, now_rot, alpha)
            }
            _ => None,
        };
        let moved = camera_place.zip(lockstep_view.as_ref().and_then(|(f, _)| f.view)).is_some_and(|(p, v)| p != v.1) || camera_turn.is_some_and(|r| lockstep_view.as_ref().and_then(|(f, _)| f.view).is_some_and(|v| v.2 != r));
        let arms_turned = false;
        let first_person = lockstep_view.as_ref().and_then(|(f, _)| f.view).filter(|_| (look != (0, 0) || moved) && !arms_turned).map(|(_, location, rotation)| Camera {
            position: location,
            yaw: degrees(rotation[1]),
            pitch: degrees(rotation[0]),
            roll: degrees(rotation[2]),
        });
        // The camera the first-person models are drawn with: the step's (the look's turn left out).
        let step_camera = lockstep_view.as_ref().and_then(|(f, _)| f.view).map(|(_, l, r)| (l, r));
        // The HUD's icons over a world point: (anchors, primitives moved).
        let mut anchored = (0usize, 0usize);
        let lockstep_view = lockstep_view.map(|(mut f, fx)| {
            if let Some(v) = f.view.as_mut() {
                if let Some(r) = camera_turn {
                    v.2 = r;
                }
                v.2[1] = v.2[1].wrapping_add(look.0);
                // XIIIPlayerController.UpdateRotation's limits of the pitch (15500 up, 50000 down).
                let pitch = v.2[0].wrapping_add(look.1) & 65535;
                v.2[0] = if pitch > 15500 && pitch < (50000 + 15500) / 2 {
                    15500
                } else if pitch > (50000 + 15500) / 2 && pitch < 50000 {
                    50000
                } else {
                    pitch
                };
                if let Some(p) = camera_place {
                    v.1 = p;
                }
            }
            // The HUD's icons over a world point (a grapple's hook point, a hint frame, a
            // speaker's arrow) were placed with the step's camera: moved onto the drawn one.
            if let (Some(step), Some((_, l, r))) = (step_camera, f.view) {
                let anchors = std::mem::take(&mut f.anchors);
                anchored = (anchors.len(), openxiii_vm::lockstep_anchor::shift_hud(&mut f.hud, &anchors, step, (l, r)));
                f.anchors = anchors;
            }
            // Another player's view (a cinematic): made for that player's screen size, fitted
            // to this window.
            if shown != local_rank {
                fit_view_to_window(&mut f, client);
            }
            (f, fx)
        });
        let _ = anchored;
        if let (Some((f, fx)), Some(r), Some(g), Some(library)) = (lockstep_view, &mut self.renderer, &mut self.game, &mut self.library) {
            LOCKSTEP_FX.with(|l| *l.borrow_mut() = Some(fx));
            let slot = g.active_viewports().get(shown).copied().unwrap_or(0);
            // This machine's view output in the VM while its frame is drawn (the other
            // players' views were drawn after it in the step), then the VM as it was.
            let kept = self.lockstep_output.take().map(|o| (g.vm.swap_view_output(o), g.swap_view(f.view)));
            // Split screen updates the shadows at each view's present, in player order: the
            // views before this machine's one now (their work drawn with this frame), those after
            // it once this frame is drawn (drawn with the next one): the same work, in the same
            // order, on every machine.
            let local_rank = shown;
            if let Some(c) = self.characters.as_ref() {
                let frame = self.shadow_frame;
                let mut before = std::mem::take(&mut self.lockstep_shadow_after);
                for (rank, s, o, v) in self.lockstep_others.iter_mut().filter(|x| x.0 < local_rank) {
                    let _ = rank;
                    before.extend(other_view_shadows(r, g, c, o, *v, *s, frame));
                }
                LOCKSTEP_SHADOW_JOBS.with(|l| *l.borrow_mut() = before);
            }
            r.overlay_camera = first_person;
            let no_preview = false;
            // The kept scene lists are another step's than the shown view's: made for its camera.
            let other_output = self.lockstep_view_step != self.lockstep_output_step;
            // The frame's camera must be the last step's (the world it draws); counted otherwise.
            let no_interp = false;
            // With the camera between the two steps' cameras, this player's pawn and what it
            // draws in the world too; its first-person models in front of the step's camera, at
            // their place between the two steps' in its space (the weapon's sway and bob every
            // frame instead of once a step).
            let whole = camera_from.is_some();
            let mut interp = match (no_interp, f.player) {
                (false, Some(pc)) if whole => g.vm.lockstep_interp_begin(alpha, &[pc], true),
                (false, Some(pc)) => {
                    let mine: Vec<_> = [Some(pc), g.vm.native_prop(pc, openxiii_vm::NativeField::Pawn).as_object()].into_iter().flatten().collect();
                    g.vm.lockstep_interp_begin(alpha, &mine, false)
                }
                _ => None,
            };
            if let (false, true, Some(pc), Some(now), Some((_, _, from_place, from_rot))) = (no_interp, whole, f.player, step_camera, self.lockstep_view_prev) {
                if let Some(pawn) = g.vm.native_prop(pc, openxiii_vm::NativeField::Pawn).as_object() {
                    let offsets = g.vm.lockstep_first_person_offsets(pawn, (from_place, from_rot), now);
                    g.vm.lockstep_interp_first_person(&mut interp, &offsets, now, alpha);
                }
            }
            // The view drawn ahead (Prediction): this player's pawn and what it draws in the
            // world with it.
            if let (false, true, Some(pc), Some(l)) = (no_interp, predict_on(), f.player, self.lockstep.as_ref()) {
                if let Some(pawn) = g.vm.native_prop(pc, openxiii_vm::NativeField::Pawn).as_object().filter(|_| l.local_player().unwrap_or(0) == shown) {
                    g.vm.lockstep_interp_shift(&mut interp, pawn, l.predict.applied);
                }
            }
            // The grapples in use: the winch and the rope's near end in front of the drawn camera
            // when it is their player's, the rope one straight line from its hook.
            if !no_interp {
                let own = match (f.player, f.view, step_camera) {
                    (Some(pc), Some((actor, place, rotation)), Some(last)) => g
                        .vm
                        .native_prop(pc, openxiii_vm::NativeField::Pawn)
                        .as_object()
                        .filter(|&pawn| actor.is_some_and(|a| a == pawn || a == pc))
                        .map(|pawn| (pawn, openxiii_vm::lockstep_interp::GrappleView { prev: self.lockstep_view_prev.filter(|_| whole).map(|v| (v.2, v.3)), last, drawn: (place, rotation) })),
                    _ => None,
                };
                g.vm.lockstep_grapples_lay(&mut interp, alpha, own.map(|o| o.0), own.map(|o| o.1));
            }
            let preview = match (f.player, f.view) {
                // This player's own field of view (Enhancements page): the step's scene was seen
                // with the game's angle, the picture is wider. This machine's own look
                // (Graphics Original, Effects at all angles off): the step's scene was seen with
                // the session's.
                (Some(pc), Some((actor, location, rotation))) if (look != (0, 0) || moved || other_output || interp.is_some() || g.vm.player_world_widen(Some(pc)).is_some() || g.vm.lockstep_own_look_differs()) && kept.is_some() && f.scene.is_none() && !g.vm.only_post_render && !no_preview => {
                    let step = g.vm.view_output();
                    g.vm.preview_scene(slot, pc, actor, location, rotation, f.fov);
                    LOCKSTEP_STEP_SCENE.with(|l| *l.borrow_mut() = Some(step));
                    true
                }
                _ => false,
            };
            g.vm.preview_drawing = preview;
            let drawn = draw_viewport_frame(r, g, library, self.characters.as_ref(), &f, slot, self.shadow_frame, target, &sign);
            g.vm.lockstep_interp_end(interp);
            g.vm.preview_drawing = false;
            if preview {
                if let Some(step) = LOCKSTEP_STEP_SCENE.with(|l| l.borrow_mut().take()) {
                    let _ = g.vm.swap_view_output(step);
                }
            }
            r.overlay_camera = None;
            if let Some(camera) = drawn {
                self.camera = camera;
            }
            if let Some((vm_output, view)) = kept {
                self.lockstep_output = Some(g.vm.swap_view_output(vm_output));
                g.swap_view(view);
            }
            if let Some(c) = self.characters.as_ref() {
                let frame = self.shadow_frame;
                let mut after = Vec::new();
                for (_, s, o, v) in self.lockstep_others.iter_mut().filter(|x| x.0 > local_rank) {
                    after.extend(other_view_shadows(r, g, c, o, *v, *s, frame));
                }
                self.lockstep_shadow_after = after;
            }
        }
    }

    /// The window's size, as a player's screen size.
    fn lockstep_screen(&self) -> (i32, i32) {
        let size = self.draw_size();
        (size.width.max(1) as i32, size.height.max(1) as i32)
    }

    /// A network game that could not start or that ended without this player choosing it: the
    /// reason in the window's title, then on the menus (the Co-op page and a message box,
    /// `lockstep_notice_frame`); off the menus, back to them.
    pub(crate) fn lockstep_fail(&mut self, why: &str) {
        self.lockstep_title(why);
        self.set_lockstep_notice(why);
        self.lockstep_menus_back();
    }

    /// Escape, the gamepad's back or Android's back while meeting (the host waiting for its
    /// guest, or the guest joining a host that does not answer): the meeting is given up (the
    /// other machine told, the socket closed) and the menus come back on the pages left for it,
    /// without a message. True: the key was taken.
    pub(crate) fn lockstep_meet_cancel(&mut self) -> bool {
        let Some(state) = self.lockstep_meeting.take() else { return false };
        let MeetState { meeting, guest, .. } = *state;
        let after = meeting.elapsed();
        meeting.cancel();
        self.lobby_stopped();
        eprintln!("lockstep: the meeting was given up by this player ({}) after {after:.1} s", if guest { "joining" } else { "hosting" });
        self.lockstep_title("");
        self.lockstep_menus_back();
        true
    }

    /// A network game that did not start: this machine's menus again.
    fn lockstep_menus_back(&mut self) {
        if self.lobby_guest_characters_back() {
            return;
        }
        if let Some(g) = self.game.as_mut() {
            g.vm.lockstep_menu_back_wanted();
            if !g.vm.url.map.to_ascii_lowercase().starts_with("mapmenu") {
                // The menus come back on the pages left for the network game, as on any return
                // to the menus (a later CloseAll may have kept an empty list over them).
                if let Some(m) = self.lockstep_menus.as_ref() {
                    g.vm.give_saved_menu_stack(m);
                }
                g.vm.lockstep_back_to_menu();
            }
        }
    }

    fn lockstep_title(&mut self, note: &str) {
        if self.lockstep_note != note {
            self.lockstep_note = note.to_string();
            if let Some(w) = &self.window {
                let base = "OpenXIII".to_string();
                w.set_title(if note.is_empty() { base } else { format!("{base} - {note}") }.as_str());
            }
            if !note.is_empty() {
                eprintln!("lockstep: {note}");
            }
        }
    }

    /// --lockstep, a travel: the Co-op page's Host LAN game (a map with "Listen" and the co-op
    /// option) starts waiting for the guest; its Join LAN game (the host's address with the
    /// option) starts meeting the host. The meeting goes on frame after frame
    /// (`lockstep_meet_poll`, the window keeps drawing with a waiting sign), then both load the
    /// start map as a split-screen co-op game played in lockstep. Back to the menu, the session
    /// ends. False: no travel now.
    pub(crate) fn lockstep_travel(&mut self, req: &mut openxiii_vm::travel::TravelRequest) -> bool {
        use openxiii_vm::coop_address::COOP_OPTION;
        // The other machine learns where this one goes before the load blocks it.
        self.lobby_frame();
        let map = crate::map_stem(&req.url).to_ascii_lowercase();
        let menu = map.starts_with("mapmenu") || map.is_empty() && req.url.host.is_empty();
        if self.lockstep.is_some() {
            if menu {
                // Back to the menus by a player's in-game menu: played on both machines; the
                // machine of the other player tells its player who left.
                let local = self.lockstep.as_ref().and_then(|r| r.local_player());
                let by = self.game.as_ref().and_then(|g| g.vm.lockstep_leaving_player());
                self.lockstep_end("");
                self.note_departing_player(by, local);
            } else if let Some(why) = other_level(&self.lockstep_mod_levels, &map) {
                // A level a mod brings on one machine only: both machines reach this travel at
                // the same step and both stop there, back to their menus.
                self.lockstep_end(&why);
                self.lockstep_fail(&why);
                return false;
            }
            return true;
        }
        // Another travel while meeting: the meeting is given up (and a met session still on its
        // New game video).
        self.lockstep_intro_drop();
        if self.lockstep_meeting.take().is_some() {
            self.lockstep_title("");
        }
        if !req.url.has_option(COOP_OPTION) {
            return true;
        }
        // The host's own character screen (a stage before the start, its URL carries the co-op
        // options too) stays this machine's: the session starts with the start it then loads.
        // Without "Listen" and its port: no server-client game opens the port the session uses.
        if character_selection_travel(&mut req.url) { return true; }
        // The menus' latest choices (this player's character, the way the game starts).
        if let Some(p) = self.game.as_mut().and_then(|g| g.vm.take_local_play_change()) {
            self.local_play = p;
        }
        let size = self.lockstep_screen();
        // The menu pages this machine's menus kept when they were left (given back after the
        // session).
        self.lockstep_menus = self.game.as_ref().and_then(|g| g.vm.saved_menu_stack());
        let game_dir = self.options.game.clone();
        let mods = mods_in_use(&game_dir);
        let data = DataParts::read(&game_dir, &mods.common);
        let mods_wire = mods.wire();
        let checksum = data.checksum();
        // Every file and mod taken into account, in a file the player can send (both machines
        // must have the same).
        let fingerprint = write_fingerprint(&data.report(&game_dir, if req.url.host.is_empty() { "host" } else { "guest" }));
        // The levels the map-only mods bring: not in the fingerprint, compared when a session
        // goes to one of them.
        if let Some(file) = fingerprint.as_deref().filter(|_| !mods.levels.is_empty()) {
            let levels: Vec<String> = mods.levels.iter().map(|(m, f, s)| format!("{m} (mod {f}, {s})")).collect();
            note_in_fingerprint(file, &format!("Levels of mods, compared only when played: {}", levels.join(", ")));
        }
        let parts = data.parts();
        let extra = self.game.as_ref().map_or(0, |g| g.vm.coop_extra_enemies());
        let start_mode = self.local_play.coop.and_then(|c| c.start);
        let pads = self.gamepad_config;
        let mut mine = self.game.as_mut().map(|g| profile_entries(&mut g.vm, &pads)).unwrap_or_default();
        // Host: what the start loads besides its URL (travel items, music, checkpoints, the Select
        // level equipment), for the guest and for its own new VM.
        if req.url.host.is_empty() {
            if let Some(g) = self.game.as_ref() {
                mine.extend(g.vm.lockstep_start_entries());
            }
            let info: Vec<(String, Vec<u8>)> = req.info.iter().map(|(n, t)| (n.clone(), t.clone().into_bytes())).collect();
            mine.push(("start/info".into(), pack(&info)));
            if let Some((m, classes)) = &self.weapons_for {
                mine.push(("start/weapons".into(), std::iter::once(m.clone()).chain(classes.iter().map(|c| c.to_string())).collect::<Vec<_>>().join("\n").into_bytes()));
            }
        }
        let wait = Duration::from_secs(MEET_WAIT);
        let meeting = if !req.url.host.is_empty() {
            // Guest: the host's address; its own character goes with the request.
            let port = req.url.port.filter(|&p| p > 0).map_or(PORT, |p| p as u16);
            let addr = std::net::ToSocketAddrs::to_socket_addrs(&(req.url.host.as_str(), port)).ok().and_then(|mut a| a.find(|x| x.is_ipv4()));
            let Some(addr) = addr else {
                self.lockstep_fail("the host's address is not valid");
                return false;
            };
            let mut wish = self.local_play.characters.map_or(String::new(), |c| format!("Chars={}.{}", c[0].0, c[0].1));
            // The shapes of this copy's text languages: the host chooses the language both
            // machines simulate with (lockstep_texts.rs).
            let texts = openxiii_vm::lockstep_texts::shapes_wire(&openxiii_package::system_dir(&game_dir));
            if !texts.is_empty() {
                if !wish.is_empty() {
                    wish.push(';');
                }
                wish.push_str(&format!("Texts={texts}"));
            }
            let ours = Agreement { checksum, start: wish, map_sum: 0, build: BUILD_ID.into() };
            match self.lobby_socket(true) {
                Some(sock) => Ok(Meeting::join_on(sock, addr, ours, size, pack(&mine), wait)),
                None => Meeting::join(addr, ours, size, pack(&mine), wait),
            }
        } else {
            // Host: the map without the server-client options, with its difficulty (GameInfo's
            // globalconfig Difficulty, which InitGame reads from the URL first).
            let port = req.url.get_option("Port=").and_then(|p| p.parse().ok()).unwrap_or(PORT);
            req.url.options.retain(|o| {
                let key = o.split('=').next().unwrap_or("");
                !key.eq_ignore_ascii_case("Listen") && !key.eq_ignore_ascii_case(COOP_OPTION) && !key.eq_ignore_ascii_case("Port")
            });
            if !req.url.has_option("Difficulty") {
                let difficulty = self.game.as_mut().and_then(|g| g.vm.config.as_mut()).and_then(|c| c.get_string("Engine.GameInfo", "Difficulty", "System"));
                if let Some(d) = difficulty.filter(|d| d.trim().parse::<u8>().is_ok()) {
                    req.url.add_option(&format!("Difficulty={}", d.trim()));
                }
            }
            let (text_lang, sound_lang) = self.game.as_mut().and_then(|g| g.vm.config.as_mut()).map(|c| (c.language.clone(), c.get_string("HXAudio.HXAudioSubsystem", "SoundLanguage", "User").unwrap_or_default())).unwrap_or_default();
            let start_word = match start_mode {
                Some(openxiii_vm::local_play::CoopStart::NewGame) => "NewGame",
                Some(openxiii_vm::local_play::CoopStart::Continue) => "Continue",
                Some(openxiii_vm::local_play::CoopStart::Load) => "Load",
                Some(openxiii_vm::local_play::CoopStart::SelectLevel) => "SelectLevel",
                None => "None",
            };
            let start = format!("{}|ExtraEnemies={extra};Start={start_word};Clock={}", req.url.string(), openxiii_vm::lockstep::local_clock_now());
            let system = openxiii_package::system_dir(&game_dir);
            let our_texts = openxiii_vm::lockstep_texts::parse_shapes(&openxiii_vm::lockstep_texts::shapes_wire(&system));
            let ours = Agreement { checksum, start: start.clone(), map_sum: map_checksum(&game_dir, &map), build: BUILD_ID.into() };
            // Player 1's character is this machine's, player 2's the guest's (both or none).
            let own_char = self.local_play.characters.map(|c| c[0]);
            let compose = move |wishes: &str| {
                let theirs = wishes.split(';').find_map(|kv| kv.strip_prefix("Chars=")).and_then(|v| {
                    let (r, k) = v.split_once('.')?;
                    Some((r.parse::<u8>().ok()?, k.parse::<u8>().ok()?))
                });
                // Always both (the default one for a player who chose none): a character screen
                // must never come back on one machine only.
                let (a, b) = (own_char.unwrap_or((0, 0)), theirs.unwrap_or((0, 0)));
                // The texts both machines simulate with (the host's language or English), the
                // voices the host's; each machine shows its own language.
                let their_texts = openxiii_vm::lockstep_texts::parse_shapes(wishes.split(';').find_map(|kv| kv.strip_prefix("Texts=")).unwrap_or(""));
                let texts = match openxiii_vm::lockstep_texts::session_language(&text_lang, &our_texts, &their_texts) {
                    Ok((lang, why)) => {
                        let shape = our_texts.iter().find(|(l, _)| *l == lang).map_or(0, |x| x.1);
                        format!("Lang={lang},{sound_lang};Texts={why};Shape={shape:016x}")
                    }
                    // Refused at once, the guest told why (it goes on waiting for a guest).
                    Err(why) => return format!("{}{why}", openxiii_vm::lockstep_meet::COMPOSE_REFUSAL),
                };
                format!("{start};{texts};Chars={}.{},{}.{}", a.0, a.1, b.0, b.1)
            };
            let mut m = match self.lobby_socket(false) {
                Some(sock) => Ok(Meeting::host_on(sock, ours, Box::new(compose), size, Some(2), pack(&mine), wait)),
                None => Meeting::host(port, ours, Box::new(compose), size, Some(2), pack(&mine), wait),
            };
            if let (Ok(m), Some(g)) = (m.as_mut(), self.game.as_mut()) {
                list_coop_host(m, &mut g.vm, &crate::map_stem(&req.url));
            }
            m
        };
        match meeting {
            Ok(mut m) => {
                m.set_parts(&parts);
                m.set_mods(&mods_wire);
                let guest = !req.url.host.is_empty();
                self.lockstep_meeting = Some(Box::new(MeetState { meeting: m, req: req.clone(), guest, size, extra, start_mode, mine, fingerprint }));
                self.lockstep_title(if guest { "joining the host..." } else { "waiting for the other player..." });
                crate::mem_report::note("co-op meeting", self.renderer.as_ref().and_then(|r| r.gpu_memory()));
            }
            Err(e) => self.lockstep_fail(&e),
        }
        false
    }

    /// Once a frame: the meeting under way goes on; once both machines met, the session starts and
    /// the start map is loaded.
    pub(crate) fn lockstep_meet_poll(&mut self) {
        use openxiii_vm::local_play::{CoopMode, CoopSession};
        let Some(state) = self.lockstep_meeting.as_mut() else { return };
        let polled = state.meeting.poll();
        self.lobby_feed();
        let Some(state) = self.lockstep_meeting.as_mut() else { return };
        // The host's refusal of a guest, and the guest's refusal by its host, go into this
        // machine's fingerprint file.
        let refused = state.meeting.take_refusal();
        if let (Some(why), Some(file)) = (refused.as_ref(), state.fingerprint.as_deref()) {
            note_in_fingerprint(file, &format!("Refused a guest: {why}"));
        }
        // The game's texts differ (lockstep_texts.rs): the host is told too, and stops waiting.
        if let Some(why) = refused.filter(|w| w.contains(openxiii_vm::lockstep_texts::TEXTS_DIFFER)) {
            if let Some(state) = self.lockstep_meeting.take() {
                state.meeting.cancel();
            }
            self.lockstep_fail(&why);
            return;
        }
        let met = match polled {
            MeetPoll::Waiting => return,
            MeetPoll::Failed(e) => {
                if let Some(file) = state.fingerprint.as_deref().filter(|_| e.contains("other game files")) {
                    note_in_fingerprint(file, &format!("Meeting failed: {e}"));
                }
                self.lockstep_meeting = None;
                if !self.lobby_host_gave_up(&e) {
                    self.lockstep_fail(&e);
                }
                return;
            }
            MeetPoll::Ready(m) => m,
        };
        let Some(state) = self.lockstep_meeting.take() else { return };
        let MeetState { mut req, guest, size, extra, start_mode, mine, .. } = *state;
        let Met { mut session, peer_size, start, blob, mod_levels } = met;
        let theirs = unpack(&blob).unwrap_or_default();
        let game_dir = self.options.game.clone();
        // A level a mod brings on one machine only (or in another version): the session never
        // goes there (lockstep_travel), and never starts there.
        let start_map = if guest {
            let url = start.start.split_once('|').map_or(start.start.as_str(), |x| x.0);
            crate::map_stem(&openxiii_vm::travel::Url::parse(None, url, openxiii_vm::travel::TRAVEL_ABSOLUTE))
        } else {
            crate::map_stem(&req.url)
        };
        if let Some(why) = other_level(&mod_levels, &start_map) {
            session.bye();
            self.lockstep_fail(&why);
            return;
        }
        self.lockstep_mod_levels = mod_levels;
        let (sizes, extra, settings) = if guest {
            let (url, settings) = start.start.split_once('|').unwrap_or((start.start.as_str(), ""));
            let url = openxiii_vm::travel::Url::parse(None, url, openxiii_vm::travel::TRAVEL_ABSOLUTE);
            if map_checksum(&game_dir, &crate::map_stem(&url)) != start.map_sum {
                session.bye();
                self.lockstep_fail("the host's map is not the same as this one");
                return;
            }
            let extra = settings.split(';').find_map(|kv| kv.strip_prefix("ExtraEnemies=")).and_then(|v| v.parse().ok()).unwrap_or(0);
            req.url = url;
            (vec![peer_size, size], extra, settings.to_string())
        } else {
            (vec![size, peer_size], extra, start.start.split_once('|').map_or("", |x| x.1).to_string())
        };
        let characters = characters_of(&settings);
        // The way the game started, as the host's (the menus' co-op state the game reads).
        let start_mode = match settings.split(';').find_map(|kv| kv.strip_prefix("Start=")) {
            Some("NewGame") => Some(openxiii_vm::local_play::CoopStart::NewGame),
            Some("Continue") => Some(openxiii_vm::local_play::CoopStart::Continue),
            Some("Load") => Some(openxiii_vm::local_play::CoopStart::Load),
            Some("SelectLevel") => Some(openxiii_vm::local_play::CoopStart::SelectLevel),
            Some(_) => None,
            None => start_mode,
        };
        // The texts both machines simulate with, as the host chose them (lockstep_texts.rs), and
        // the host's voices.
        let language = settings.split(';').find_map(|kv| kv.strip_prefix("Lang=")).and_then(|v| v.split_once(',')).map(|(t, s)| (t.to_string(), s.to_string()));
        let texts_why = settings.split(';').find_map(|kv| kv.strip_prefix("Texts=")).unwrap_or("");
        if let Some((text, _)) = language.as_ref() {
            let shape = settings.split(';').find_map(|kv| kv.strip_prefix("Shape=")).and_then(|v| u64::from_str_radix(v, 16).ok());
            if openxiii_vm::lockstep_texts::text_shape(&openxiii_package::system_dir(&game_dir), text) != shape {
                session.bye();
                self.lockstep_fail(&format!("{}: the {text} texts differ in what the game reads (speakers, number of lines, empty texts)", openxiii_vm::lockstep_texts::TEXTS_DIFFER));
                return;
            }
            let reason = if texts_why == "host" { "the host's language, the same on both machines" } else { "English: the guest has not the host's language, or it differs" };
            eprintln!("lockstep: simulation texts: {text} ({reason}); voices: {}", language.as_ref().map_or("", |l| l.1.as_str()));
        }
        // The host's clock at the meeting, LevelInfo's date on both machines.
        let session_clock = settings.split(';').find_map(|kv| kv.strip_prefix("Clock=")).and_then(|v| v.parse().ok());
        // The class defaults are the host's User.ini on both machines; each player's own values
        // are put on their objects by the VM (Profile).
        let (host_entries, guest_entries) = if guest { (&theirs, &mine) } else { (&mine, &theirs) };
        // The start as the host has it: travel items, the Select level equipment, then (in
        // `travel`) the music and checkpoints of its new VM.
        let get = |n: &str| host_entries.iter().find(|e| e.0 == n).map(|e| e.1.clone());
        if let Some(info) = get("start/info").and_then(|b| unpack(&b)) {
            req.info = info.into_iter().map(|(n, t)| (n, String::from_utf8_lossy(&t).into_owned())).collect();
        }
        if guest {
            self.weapons_for = get("start/weapons").map(|b| {
                let text = String::from_utf8_lossy(&b).into_owned();
                let mut lines = text.split('\n').map(str::to_string);
                // The class names live as long as the game (the host's list is small).
                (lines.next().unwrap_or_default(), lines.map(|c| &*Box::leak(c.into_boxed_str())).collect())
            });
        }
        // The Select level equipment is session state, the same on both machines (the guest's
        // from the host's start, the host's own): the first arrival's equipment, the loadout given
        // again on a Retry of its level, the save slots read from the session's start.
        let (weapons, loadout, reads) = crate::choice_level::session_equipment(self.weapons_for.take());
        self.weapons_for = weapons;
        self.loadout = loadout;
        self.slot_reads_seen = reads;
        self.lockstep_start_state = Some(host_entries.iter().filter(|e| e.0.starts_with("start/")).cloned().collect());
        // The session's settings files: the host's (this machine's own sections kept), for every
        // VM of the session (ConfigCache::apply_session_ini).
        let host_file = |n: &str| host_entries.iter().find(|e| e.0 == n).map(|e| String::from_utf8_lossy(&e.1).into_owned());
        let ini = host_file("profile/User.ini").map(|u| (u, host_file("profile/System.ini")));
        // The session's saves are written into this machine's own profile only on the host.
        session.set_adaptive(true);
        let lp = openxiii_vm::local_play::LocalPlay { coop: Some(CoopSession { mode: CoopMode::SplitScreen, start: start_mode }), local_players: 2, characters };
        self.local_play = lp;
        if let Some(g) = &mut self.game {
            g.vm.set_local_play(lp);
            g.vm.set_coop_extra_enemies(extra);
        }
        // This machine's own text language, for its menus during the session.
        let local_text_language = self.game.as_ref().and_then(|g| g.vm.config.as_ref()).map(|c| c.language.clone());
        let _math = openxiii_math::Mode::Portable.enter();
        let mut runner = Runner::new(Source::Net(session), sizes);
        runner.session = Some(openxiii_vm::lockstep::SessionContext {
            math: openxiii_math::Mode::Portable,
            clock: session_clock,
            language,
            ini,
            host: !guest,
            local_text_language,
            ..Default::default()
        });
        runner.profiles = vec![profile_of(host_entries), profile_of(guest_entries)];
        // A new game: the main menu's New game video first, on both machines (each player can
        // skip it), then the first level. The host's menus asked for the level without the video
        // (coop_page.rs) so that the player who joins sees it too.
        let intro = openxiii_vm::coop_address::INTRO_OPTION;
        if req.url.has_option(intro) {
            req.url.options.retain(|o| !o.eq_ignore_ascii_case(intro));
            if self.game.as_mut().is_some_and(|g| g.vm.play_new_game_video()) {
                self.lockstep_intro_pad = self.lockstep_pad_buttons();
                self.lockstep_intro = Some(Box::new((runner, req)));
                self.lockstep_title("");
                return;
            }
        }
        self.lockstep_go(runner, req);
    }

    /// The session met (and its New game video over): it starts with its first level.
    fn lockstep_go(&mut self, runner: Runner, req: openxiii_vm::travel::TravelRequest) {
        self.lockstep = Some(runner);
        self.lockstep_time = 0.0;
        self.lockstep_undrawn = 0;
        self.lockstep_view = None;
        self.lockstep_output = None;
        self.lockstep_others.clear();
        self.lockstep_fresh = true;
        self.lockstep_title("");
        // As every travel of the main loop: the New game video's last frame taken away, then the
        // loading picture drawn (PaintProgress) before the load blocks, so that the load shows
        // it and the picture kept for the other machine is that one (a skipped video left its
        // frame on screen for the whole load, then a level still being set up).
        self.video_show = None;
        if let Some(r) = self.renderer.as_mut() {
            r.set_video(None);
        }
        // The video's sound stopped now: the travel gives the session a new VM, and the old
        // one's Stop would be lost with it (the sound went on into the level and the menus).
        self.apply_video_audio();
        self.paint_progress();
        self.travel_held(req);
    }

    /// Once a frame while the New game video of a met session plays: the other machine keeps
    /// hearing from this one; Enter, Escape, Space or a new gamepad press skips the video (as
    /// the main menu's), and once it is over the first level loads. The machine that gets there
    /// first waits on its loading picture for the other one (`lockstep_hold_frame`).
    pub(crate) fn lockstep_intro_poll(&mut self) {
        let Some(intro) = self.lockstep_intro.as_mut() else { return };
        intro.0.keep_alive();
        // A skip on the other machine is this one's too (one player skips for both).
        let remote = intro.0.other_skipped();
        let down = self.lockstep_pad_buttons();
        let pressed = down & !std::mem::replace(&mut self.lockstep_intro_pad, down) != 0;
        if pressed {
            self.lockstep_intro_skip();
        }
        let Some(g) = self.game.as_mut() else { return };
        if remote && g.vm.video_status() != 0 {
            eprintln!("lockstep: the other player skipped the video");
            g.vm.video_skip();
        }
        if g.vm.video_status() != 0 {
            return;
        }
        if let Some(intro) = self.lockstep_intro.take() {
            let (runner, req) = *intro;
            self.lockstep_go(runner, req);
        }
    }

    /// A key of the window while the New game video of a met session plays: true when it skips
    /// the video (the key goes no further).
    pub(crate) fn lockstep_intro_key(&mut self, code: winit::keyboard::KeyCode, pressed: bool) -> bool {
        use winit::keyboard::KeyCode;
        if self.lockstep_intro.is_none() || !matches!(code, KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Escape | KeyCode::Space) {
            return false;
        }
        if pressed {
            self.lockstep_intro_skip();
        }
        true
    }

    /// A key (Windows virtual-key code: the keyboard's, or the gamepad's as pad_keys.rs makes
    /// them) while a session step waits for the other machine. Escape opens a choice over the
    /// waiting sign: Wait (the wait starts again, its whole timeout ahead) or Quit (the session
    /// ends here, the other machine is told, this machine goes back to the Co-op page, as when
    /// its player leaves from the in-game menu). Up / Down choose, Enter confirms, Escape again
    /// is Wait. True when the key was taken (it goes no further: no in-game menu after the wait).
    pub(crate) fn lockstep_gone_key(&mut self, vk: u8, pressed: bool) -> bool {
        const VK_ESCAPE: u8 = 0x1B;
        const VK_RETURN: u8 = 0x0D;
        const VK_UP: u8 = 0x26;
        const VK_DOWN: u8 = 0x28;
        let waiting = self.lockstep.as_ref().is_some_and(|r| r.waiting > GONE_CHOICE_AFTER);
        if !waiting {
            self.lockstep_gone_choice = None;
            return false;
        }
        let Some(choice) = self.lockstep_gone_choice else {
            if vk == VK_ESCAPE {
                if pressed {
                    self.lockstep_gone_choice = Some(0);
                    eprintln!("lockstep: the wait's choice is shown (Wait / Quit)");
                }
                return true;
            }
            return false;
        };
        if !pressed {
            return matches!(vk, VK_ESCAPE | VK_RETURN | VK_UP | VK_DOWN);
        }
        match vk {
            VK_UP | VK_DOWN => self.lockstep_gone_choice = Some(1 - choice),
            VK_ESCAPE | VK_RETURN if vk == VK_ESCAPE || choice == 0 => {
                self.lockstep_gone_choice = None;
                if let Some(r) = self.lockstep.as_mut() {
                    // A whole new timeout from now (both the wait and the other machine's silence
                    // are measured from before).
                    let silent = match &r.source {
                        Source::Net(s) => s.silent_for(),
                        _ => 0.0,
                    };
                    r.patience = r.waiting.max(silent);
                }
                eprintln!("lockstep: this player chose to wait for the other machine");
            }
            VK_RETURN => {
                self.lockstep_gone_choice = None;
                eprintln!("lockstep: this player chose to quit while waiting for the other machine");
                let local = self.lockstep.as_ref().and_then(|r| r.local_player());
                self.lockstep_end("");
                self.lockstep_menus_back();
                self.note_departing_player(local, local);
            }
            _ => return false,
        }
        true
    }

    /// Android: the app goes to the background (`on`) or comes back during a session (or its New
    /// game video): the other machine is told (Runner::tell_paused).
    #[allow(dead_code)]
    pub(crate) fn lockstep_paused(&mut self, on: bool) {
        if let Some(r) = self.lockstep.as_mut() {
            r.tell_paused(on);
        }
        if let Some(intro) = self.lockstep_intro.as_mut() {
            intro.0.tell_paused(on);
        }
        eprintln!("lockstep: this machine {} the background", if on { "goes to" } else { "is back from" });
    }

    /// This machine's player skips the New game video of a met session: stopped here, and the
    /// other machine is told so that it stops too.
    fn lockstep_intro_skip(&mut self) {
        let Some(g) = self.game.as_mut() else { return };
        if g.vm.video_status() == 0 {
            return;
        }
        g.vm.video_skip();
        if let Some(intro) = self.lockstep_intro.as_mut() {
            intro.0.tell_skip();
        }
    }

    /// The meeting's session given up before its first level (another travel, the window
    /// closed): the other machine is told.
    fn lockstep_intro_drop(&mut self) {
        if let Some(intro) = self.lockstep_intro.take() {
            let (mut runner, _) = *intro;
            if let Source::Net(s) = &mut runner.source {
                s.bye();
            }
            if let Some(g) = self.game.as_mut() {
                g.vm.video_skip();
            }
            self.apply_video_audio();
        }
    }

    /// After a travel of a session, the loading picture is kept (warm_after_travel) until the
    /// other machine is in the level too: both players see it at the same time, instead of a
    /// level still being set up behind the waiting sign. This machine's steps go on behind the
    /// picture meanwhile (the session is the same whatever is shown): only the drawing waits.
    fn lockstep_hold_frame(&mut self) {
        let Some(first) = self.lockstep_hold.as_ref().map(|h| h.1) else { return };
        // Both machines past the level's first second of steps: each one's load and warm-up are
        // over and its steps come at their pace (a slow machine still making its first frames
        // left the other one on a revealed level held still for seconds, as if not loaded).
        let settle = HOLD_SETTLE_STEPS;
        let own = self.lockstep.as_ref().is_none_or(|r| r.step >= first + settle);
        let arrived = own && self.lockstep.as_mut().map_or(true, |r| r.other_reached(first + settle));
        // The level's warm-up after the travel (warm_after_travel) ran before the session's first
        // step: nothing of the level was drawn yet (no view). Behind the picture, this machine's
        // view is drawn off screen a few times once its steps made one, so that the level's
        // textures, pipelines and targets exist before the picture goes (on a slow machine the
        // level was otherwise seen being built, objects appearing one after the other).
        let warmed = self.lockstep_hold_warm >= HOLD_WARM_FRAMES;
        if arrived && warmed {
            eprintln!("lockstep: both machines a second into the level, the loading picture goes (from step {first}, now {}, {} frames warmed)", self.lockstep.as_ref().map_or(0, |r| r.step), self.lockstep_hold_warm);
            // The load told at the travel's start is over: the usual timeout again.
            if let Some(r) = self.lockstep.as_mut() {
                r.tell_paused(false);
            }
            self.lockstep_reveal();
            return;
        }
        // Drawn off screen at every frame of the hold once a view exists (at least
        // HOLD_WARM_FRAMES of them): what the level's first second brings out (the weapon raised
        // in hand, the characters coming in) is made behind the picture too.
        // One frame a step: while the other machine is waited for, the same step drawn again
        // would bring nothing out.
        let step = self.lockstep.as_ref().map(|r| r.step);
        let fresh = !warmed || self.lockstep_hold_drawn != step;
        let draw = self.lockstep_view.is_some() && fresh;
        if let Some(r) = self.renderer.as_mut() {
            r.warming = draw;
        }
        if draw {
            // Drawn off screen this frame (Renderer::warming: the surface is the picture's).
            self.lockstep_hold_warm += 1;
            self.lockstep_hold_drawn = step;
            self.lockstep_skip_draw = false;
            if self.lockstep_hold_warm == HOLD_WARM_FRAMES {
                eprintln!("lockstep: the level drawn {HOLD_WARM_FRAMES} times behind the loading picture");
            }
            return;
        }
        // The picture is shown by its own thread: this frame draws nothing, and waits a little
        // instead of spinning.
        self.lockstep_skip_draw = true;
        std::thread::sleep(std::time::Duration::from_millis(4));
    }

    /// The loading picture kept after a travel taken away (the other machine arrived, or the
    /// session ended).
    pub(crate) fn lockstep_reveal(&mut self) {
        if let Some((hold, _)) = self.lockstep_hold.take() {
            self.lockstep_hold_drawn = None;
            if let Some(r) = self.renderer.as_mut() {
                r.end_warming();
                if let Some(a) = r.hold_stop(hold) {
                    self.loading_anim = Some(a);
                }
            }
            self.last = std::time::Instant::now();
        }
    }

    /// The session is over (back to the menu, the other machine gone): this machine plays as
    /// before again.
    pub(crate) fn lockstep_end(&mut self, why: &str) {
        self.lockstep_gone_choice = None;
        self.lockstep_reveal();
        if let Some(mut r) = self.lockstep.take() {
            r.finish();
            eprintln!("{}", report(&r));
        }
        if let Some(g) = &mut self.game {
            // This machine's own settings as the session leaves them, kept after it (main.rs,
            // finish_travel); read before the session's side of the VM goes.
            if g.vm.lockstep_on() {
                self.lockstep_kept_settings = g.vm.lockstep_own_settings();
            }
            g.vm.lockstep_stop();
        }
        let _math = openxiii_math::Mode::default().enter();
        self.lockstep_restore = true;
        self.lockstep_view = None;
        self.lockstep_output = None;
        self.lockstep_others.clear();
        self.lockstep_title(why);
    }

    /// One frame of a lockstep session: the session's fixed steps the real time asks for (at most
    /// a few to catch up), each with every player's view made for that player's own screen.
    pub(crate) fn lockstep_steps(&mut self, dt: f32) {
        const STEP: f64 = 1.0 / openxiii_vm::lockstep::STEP_HZ as f64;
        self.lockstep_skip_draw = false;
        // A load's warm-up step (no time): not a step of the session.
        if dt <= 0.0 {
            return;
        }
        // The log (every build): a frame long enough to hold the other machine too (this
        // machine's own hitch: a load, a picture being made, the system).
        if f64::from(dt) >= STALL_NOTE_MIN {
            if let Some(r) = self.lockstep.as_mut().filter(|r| r.long_frames < STALL_NOTES_MAX) {
                r.long_frames += 1;
                eprintln!("lockstep: frame of {:.0} ms before step {}", f64::from(dt) * 1000.0, r.step);
                let renderer = &self.renderer;
                crate::mem_report::at_most_every(std::time::Duration::from_millis(500), "after a long frame", || renderer.as_ref().and_then(|r| r.gpu_memory()));
            }
        }
        // This frame's mouse look of this machine's player, for its next command.
        if let (Some(g), Some(r)) = (&mut self.game, &mut self.lockstep) {
            if let Some(i) = r.local_player() {
                g.vm.lockstep_local_look(i, dt);
            }
        }
        // Clock sync (pacing only): a machine whose clock runs ahead of the other one's lets its
        // session time pass a little slower (at most CLOCK_SLOW_MAX), so that both keep the same
        // margin before each other's commands, instead of one of them stopping short at every
        // late command and catching up just after (a hitch each time).
        let ahead = self.lockstep.as_ref().and_then(|r| r.clock_ahead()).filter(|_| clock_sync_on());
        let slow = ahead.map_or(0.0, |a| ((a - CLOCK_DEAD) * CLOCK_SLOW_PER_STEP).clamp(0.0, CLOCK_SLOW_MAX));
        self.lockstep_time = (self.lockstep_time + f64::from(dt) * (1.0 - slow)).min(STEP * f64::from(CATCH_UP) * 2.0);
        let size = self.lockstep_screen();
        let client = (size.0 as u32, size.1 as u32);
        let mut lost = false;
        let mut n = 0;
        // Catching up after a wait: the steps this frame's time asks for, plus one at most, so
        // that the game catches up over several frames instead of jumping forward (pacing only:
        // a little more latency for a while, no burst of steps in one frame).
        let cap = ((f64::from(dt) / STEP).ceil() as u32 + 1).clamp(2, steps_per_frame());
        let mut waited = false;
        while self.lockstep_time >= STEP && n < cap {
            let (Some(g), Some(r)) = (&mut self.game, &mut self.lockstep) else { return };
            // This machine's screen size changed: it goes with this player's next command.
            if let Some(i) = r.local_player() {
                if g.vm.lockstep_size(i).is_some_and(|s| s != size) {
                    if let Some(l) = g.vm.lockstep.as_mut() {
                        l.local_size = Some(size);
                    }
                }
            }
            match r.poll(&mut g.vm) {
                Some(true) => {
                }
                Some(false) => {
                    waited = true;
                    // Waiting because this machine runs ahead: the time of the wait is not owed
                    // (catching it up afterwards would put this machine ahead again, and the
                    // next late command would stop it again).
                    if ahead.is_some_and(|a| a > CLOCK_DEAD) {
                        self.lockstep_time = self.lockstep_time.min(STEP);
                    }
                    break;
                }
                None => {
                    lost = true;
                    break;
                }
            }
            let shown = shown_rank(g, r);
            if let Some(l) = g.vm.lockstep.as_mut() {
                l.shown_rank = Some(shown);
            }
            g.update(STEP as f32);
            let travel = g.vm.engine_travel_tick_start(STEP as f32);
            crate::game_log::write_value(&mut g.vm.log);
            if travel.is_none() && !g.vm.engine.video.draw_skipped {
                // (the drawn view gets the instant look in draw_frame_views)
                // This machine's view, or during a cinematic the view of the player it holds
                // (split screen shows that one alone): every machine shows the cinematic.
                let local = shown_rank(g, r);
                // This step's own view is presented when no other step runs in this frame after it.
                // A frame left undrawn (still late after its last step, below) presents none.
                let undrawn = n + 1 >= cap && self.lockstep_time - STEP >= STEP && self.lockstep_undrawn < undrawn_in_a_row();
                let presented = (self.lockstep_time - STEP < STEP || n + 1 >= cap) && !undrawn;
                let state_only = true;
                let mut others = Vec::new();
                for (i, slot) in g.active_viewports().into_iter().enumerate() {
                    // A view no frame draws (another player's, or this machine's on a step another
                    // one follows in this frame): only what the game reads back.
                    g.vm.view_state_only = state_only && (i != local || !presented);
                    let drawn = g.draw_viewport(slot, client);
                    g.vm.view_state_only = false;
                    if let Some(f) = drawn {
                        let fx = g.vm.screen_fx_frame(f.player, f.view.map(|v| v.1));
                        // The other players' views: what they drew, for the work split screen
                        // does at each view's present (the shadows of the actors that view drew).
                        if i != local {
                            others.push((i, slot, g.vm.view_output(), f.view));
                        }
                        let every = true;
                        // The previous step's camera, for a frame's camera between the two.
                        if i == local && (presented || every) {
                            self.lockstep_view_prev = self.lockstep_view.as_ref().and_then(|(v, _)| v.view).map(|(a, l, rot)| (self.lockstep_view_step, a, l, rot));
                        }
                        if i == local && !presented && every {
                            self.lockstep_view = Some((f.clone(), fx.clone()));
                            self.lockstep_view_step = r.step;
                        }
                        if i == local && presented {
                            self.lockstep_view_step = r.step;
                            self.lockstep_output_step = r.step;
                            // What this view left in the VM, for its frame (the views after it
                            // overwrite it): put back only while the frame is presented.
                            self.lockstep_output = Some(g.vm.view_output());
                            self.lockstep_view = Some((f, fx));
                        }
                    }
                }
                self.lockstep_others = others;
            }
            let desync = r.end(&mut g.vm);
            // The Select level equipment: given at a step on every machine.
            self.lockstep_equipment_now = true;
            self.give_start_equipment();
            self.lockstep_equipment_now = false;
            let (Some(g), Some(r)) = (&mut self.game, &mut self.lockstep) else { return };
            let _ = (&g, &r);
            if let Some(d) = desync {
                eprintln!("lockstep: DESYNC at step {} ({}): here {:08x?}, other machine {:08x?}", d.step, d.kind, d.local, d.remote);
                let (count, last) = g.vm.lockstep_last_actors(12);
                eprintln!("lockstep: after step {}: {count} actors here, the last ones made: {}", r.step.saturating_sub(1), last.join(" "));
                if differ_shown() {
                    self.lockstep_title(&format!("the two games differ (step {}, {})", d.step, d.kind));
                }
            }
            self.lockstep_time -= STEP;
            n += 1;
            if let Some(req) = travel {
                self.pending_travel = Some(req);
                self.lockstep_view = None;
                self.lockstep_output = None;
        self.lockstep_others.clear();
                break;
            }
        }
        // A machine still late after its frame's steps (the steps alone use its time): this frame
        // is not drawn, its time goes to the next frame's steps; never more than a few frames in
        // a row, so that the picture keeps moving. Drawing only: the steps and their commands
        // are the same whatever is drawn.
        let late = !waited && !lost && n >= cap && self.lockstep_time >= STEP && self.pending_travel.is_none();
        self.lockstep_skip_draw = late && self.lockstep_undrawn < undrawn_in_a_row();
        self.lockstep_undrawn = if self.lockstep_skip_draw { self.lockstep_undrawn + 1 } else { 0 };
        // The loading picture still kept for the other machine.
        if self.pending_travel.is_none() {
            self.lockstep_hold_frame();
        }
        // The two games went apart for good (lockstep.rs, `apart`): both players are told and go
        // back to the menus; a passing difference only goes to the log.
        let apart = self.lockstep.as_ref().is_some_and(|r| matches!(&r.source, Source::Net(s) if s.apart));
        if apart {
            let why = "the two games went apart";
            self.lockstep_end(why);
            self.lockstep_fail(why);
            return;
        }
        if lost {
            // The other machine said goodbye (it went back to its menus or closed the game), or
            // nothing came from it any more. After a difference of the games, the other machine
            // most likely left because its game went apart.
            let (left, differed) = self.lockstep.as_ref().map_or((false, false), |r| match &r.source {
                Source::Net(s) => (s.peer_left, s.desync.is_some()),
                _ => (false, false),
            });
            let why = if left && differed {
                "the two games went apart"
            } else if left {
                "the other player left"
            } else {
                "the other machine stopped answering"
            };
            if !differed && self.lockstep_lost_guest(why) {
                return;
            }
            self.lockstep_end(why);
            self.lockstep_fail(why);
            return;
        }
        let waiting = self.lockstep.as_ref().map_or(0.0, |r| r.waiting);
        self.rejoin_frame(waiting > GONE_LISTED_AFTER);
        // The other machine is back: the Wait / Quit choice goes away by itself.
        if waiting <= GONE_CHOICE_AFTER {
            self.lockstep_gone_choice = None;
        }
        if waiting > 0.25 {
            self.lockstep_title("waiting for the other player...");
            let renderer = &self.renderer;
            crate::mem_report::at_most_every(std::time::Duration::from_secs(1), "waiting for the other player", || renderer.as_ref().and_then(|r| r.gpu_memory()));
        } else if self.lockstep_note.starts_with("waiting") {
            self.lockstep_title("");
        }
    }
}

register_viewer_layer!("lockstep_menu");
register_viewer_layer!("lobby");

#[cfg(test)]
mod fingerprint_tests {
    use super::DataParts;

    fn game(root: &std::path::Path, system: &str, sounds: &str, pc: &str, bank: usize) {
        std::fs::create_dir_all(root.join(system)).unwrap();
        std::fs::create_dir_all(root.join(sounds).join(pc)).unwrap();
        std::fs::write(root.join(system).join("Engine.u"), vec![0u8; 100]).unwrap();
        std::fs::write(root.join(system).join("XIII.ini"), b"x").unwrap();
        std::fs::write(root.join(sounds).join("Voices.uax"), vec![0u8; 30]).unwrap();
        std::fs::write(root.join(sounds).join(pc).join("Bank.hxc"), vec![0u8; bank]).unwrap();
    }

    /// The same game files in folders named in another case give the same fingerprint (a copy
    /// made on another system); a sound bank of another size changes it, and only its part.
    /// Mods count in their own part.
    #[test]
    fn fingerprint_parts() {
        let base = std::env::temp_dir().join(format!("oxiii-fingerprint-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (a, b, c) = (base.join("a"), base.join("b"), base.join("c"));
        game(&a, "System", "Sounds", "PC", 50);
        game(&b, "system", "sounds", "pc", 50);
        game(&c, "System", "Sounds", "PC", 51);
        let (pa, pb, pc) = (DataParts::read(&a, &[]), DataParts::read(&b, &[]), DataParts::read(&c, &[]));
        assert_eq!(pa.sounds[1].1, vec![("bank.hxc".to_string(), 50)]);
        // The version in the checksum is the game crates' (the same in the Android library, a
        // package of its own), and it is a part of its own.
        assert_eq!(openxiii_vm::lockstep::GAME_VERSION, env!("CARGO_PKG_VERSION"));
        assert!(pa.parts().starts_with(&format!("version={}.{};code=", openxiii_vm::lockstep::GAME_VERSION, openxiii_vm::lockstep::PROTOCOL)), "{}", pa.parts());
        assert_eq!(pa.checksum(), pb.checksum());
        assert_eq!(pa.parts(), pb.parts());
        assert_ne!(pa.checksum(), pc.checksum());
        assert_eq!(openxiii_vm::lockstep_meet::differing_parts(&pa.parts(), &pc.parts()), vec!["sounds".to_string()]);
        let pm = DataParts::read(&a, &["flamethrower:0123".to_string()]);
        assert_ne!(pa.checksum(), pm.checksum());
        assert_eq!(openxiii_vm::lockstep_meet::differing_parts(&pa.parts(), &pm.parts()), vec!["mods".to_string()]);
        let report = pm.report(&a, "host");
        assert!(report.contains("engine.u\t100") && report.contains("bank.hxc\t50") && report.contains("voices.uax\t30") && report.contains("flamethrower:0123"), "{report}");
        assert!(report.contains(&format!("Fingerprint: {:016x}", pm.checksum())));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A mod that brings levels and changes nothing outside them is compared level by level; a
    /// mod that also changes a class of the game everywhere, or brings no level, counts for the
    /// whole game. Negative control: the same map-only mod with one value set on every map
    /// counts for the whole game.
    #[cfg(feature = "mods")]
    #[test]
    fn map_only_mods() {
        let base = std::env::temp_dir().join(format!("oxiii-map-only-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let make = |name: &str, toml: &str, map: bool| {
            let dir = base.join(name);
            std::fs::create_dir_all(dir.join("maps")).unwrap();
            std::fs::write(dir.join("mod.toml"), format!("[mod]\nname = \"{name}\"\nversion = \"1.0\"\n\n{toml}")).unwrap();
            if map {
                std::fs::write(dir.join("maps").join("Arena01.unr"), b"map").unwrap();
                std::fs::write(dir.join("maps").join("ArenaProps.usx"), b"props").unwrap();
            }
        };
        make("Arena", "[map.Arena01.class.\"XIDCine.Fenetre\"]\nbVulnerableToFist = true\n", true);
        make("ArenaEverywhere", "[class.\"Engine.Pawn\"]\nHealth = 200\n", true);
        make("NoLevel", "[map.Plage01.class.\"XIDCine.Fenetre\"]\nbVulnerableToFist = true\n", false);
        // A value of a class of the mod's own package, for every map (Barfight's attachments).
        make("ArenaPropsEverywhere", "[class.\"ArenaProps.Stool\"]\nDrawScale = 1.0\n", true);
        let found = openxiii_mods::discover(&base);
        let game = base.join("no-game");
        let levels = |name: &str| {
            let m = found.mods.iter().find(|m| m.folder_name == name).unwrap_or_else(|| panic!("{name}: {:?}", found.problems));
            super::map_only_levels(m, &game, &mut None)
        };
        assert_eq!(levels("Arena"), Some(vec!["arena01".to_string()]));
        assert_eq!(levels("ArenaEverywhere"), None);
        assert_eq!(levels("NoLevel"), None);
        // With the game's packages read (OXIII_GAME), its class is one the game does not have.
        let real = openxiii_package::env::var("OXIII_GAME").map(std::path::PathBuf::from).unwrap_or_else(|_| game.clone());
        let m = found.mods.iter().find(|m| m.folder_name == "ArenaPropsEverywhere").expect("ArenaPropsEverywhere");
        assert_eq!(super::map_only_levels(m, &real, &mut None), None);
        let _ = std::fs::remove_dir_all(&base);
    }
}

/// The rotation `alpha` (0 to 1) of the way from the previous step's view rotation `from` to the
/// last step's `now`, by the shortest way; None when one axis turned more than an eighth of a
/// circle in the step (a cut: the new angle shown at once).
fn view_turn_between(from: [i32; 3], now: [i32; 3], alpha: f32) -> Option<[i32; 3]> {
    if (0..3).any(|i| (now[i].wrapping_sub(from[i]) as i16).unsigned_abs() > 8192) {
        return None;
    }
    Some(openxiii_vm::lockstep_interp::between(([0.0; 3], from), ([0.0; 3], now), alpha).1)
}

#[cfg(test)]
mod view_turn_tests {
    use super::view_turn_between;

    #[test]
    fn a_panning_view_turns_between_the_steps() {
        // Halfway through a pan of 600 units of yaw and 100 of pitch.
        assert_eq!(view_turn_between([0, 1000, 0], [100, 1600, 0], 0.5), Some([50, 1300, 0]));
        // Across 0: 65400 to 200 goes forward through 0 (336 units).
        assert_eq!(view_turn_between([0, 65400, 0], [0, 200, 0], 0.5), Some([0, 65568, 0]));
        // The ends.
        assert_eq!(view_turn_between([0, 1000, 0], [0, 1600, 0], 1.0), Some([0, 1600, 0]));
        // A cut (a quarter turn in one step): no turn between.
        assert_eq!(view_turn_between([0, 1000, 0], [0, 17384, 0], 0.5), None);
    }
}
