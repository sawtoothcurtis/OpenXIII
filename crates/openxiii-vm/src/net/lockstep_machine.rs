//! Lockstep co-op: each machine's own display settings (Graphics, Custom's values, V-sync, the
//! fullscreen mode, the monitor's modes, brightness, contrast and gamma), known by every machine
//! through the commands (`PlayerCmd::machine`). A player's Video and Enhancements pages are
//! simulated by both machines: while one of them runs on the machine that is not its player's
//! (`video_page_scope_begin`), what it reads of the display settings is that player's, never the
//! machine's running the copy, so that both copies show and compute the same lines; and what it
//! asks of the display (brightness, contrast, gamma) does not change this machine's.

use crate::enhancements::{Enhancements, GraphicsMode};
use crate::lockstep::Reader;
use crate::value::ObjId;
use crate::video_settings::{FullscreenMode, VsyncMode};
use crate::Vm;

/// One machine's display settings, as its Video pages read them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MachineSettings {
    /// Graphics line: index in [`GraphicsMode::ALL`].
    pub graphics: u8,
    /// Custom's values (`Enhancements::pack`), None while Custom has never been made.
    pub custom: Option<u64>,
    /// V-sync of Original, then of Enhanced (index in [`VsyncMode::ALL`]).
    pub vsync: [u8; 2],
    /// The window is fullscreen.
    pub fullscreen: bool,
    /// FullscreenMode=Borderless in [OpenXIII.Video].
    pub borderless: bool,
    /// The window's size.
    pub window: (u32, u32),
    /// The monitor's modes (width, height, bits per pixel) and its native resolution.
    pub display_modes: Vec<(u32, u32, u32)>,
    pub native: Option<(u32, u32)>,
    /// Brightness, contrast, gamma.
    pub color: [f32; 3],
}

/// What a page's scope changed (`page_rank`, `page_owner`), given back at its end.
pub(crate) type PageScope = (Option<usize>, Option<usize>);

impl MachineSettings {
    pub fn encode(&self, out: &mut Vec<u8>) {
        out.push(self.graphics);
        out.push(u8::from(self.custom.is_some()) | u8::from(self.fullscreen) << 1 | u8::from(self.borderless) << 2 | u8::from(self.native.is_some()) << 3);
        if let Some(c) = self.custom {
            out.extend_from_slice(&c.to_le_bytes());
        }
        out.extend_from_slice(&self.vsync);
        out.extend_from_slice(&self.window.0.to_le_bytes());
        out.extend_from_slice(&self.window.1.to_le_bytes());
        if let Some((w, h)) = self.native {
            out.extend_from_slice(&w.to_le_bytes());
            out.extend_from_slice(&h.to_le_bytes());
        }
        let n = self.display_modes.len().min(u16::MAX as usize);
        out.extend_from_slice(&(n as u16).to_le_bytes());
        for &(w, h, b) in &self.display_modes[..n] {
            out.extend_from_slice(&(w as u16).to_le_bytes());
            out.extend_from_slice(&(h as u16).to_le_bytes());
            out.push(b as u8);
        }
        for c in self.color {
            out.extend_from_slice(&c.to_bits().to_le_bytes());
        }
    }

    pub fn decode(r: &mut Reader) -> Option<MachineSettings> {
        let graphics = r.u8()?;
        let flags = r.u8()?;
        let custom = if flags & 1 != 0 { Some(u64::from(r.u32()?) | u64::from(r.u32()?) << 32) } else { None };
        let vsync = [r.u8()?, r.u8()?];
        let window = (r.u32()?, r.u32()?);
        let native = if flags & 8 != 0 { Some((r.u32()?, r.u32()?)) } else { None };
        let n = r.u16()?;
        let mut display_modes = Vec::with_capacity(usize::from(n));
        for _ in 0..n {
            display_modes.push((u32::from(r.u16()?), u32::from(r.u16()?), u32::from(r.u8()?)));
        }
        let color = [f32::from_bits(r.u32()?), f32::from_bits(r.u32()?), f32::from_bits(r.u32()?)];
        Some(MachineSettings { graphics, custom, vsync, fullscreen: flags & 2 != 0, borderless: flags & 4 != 0, window, display_modes, native, color })
    }

    pub fn graphics_mode(&self) -> GraphicsMode {
        GraphicsMode::ALL.get(usize::from(self.graphics)).copied().unwrap_or(GraphicsMode::Original)
    }

    pub fn vsync_of(&self, enhanced: bool) -> VsyncMode {
        VsyncMode::from_index(i32::from(self.vsync[usize::from(enhanced)]))
    }

    pub fn custom_values(&self) -> Option<Enhancements> {
        self.custom.map(Enhancements::unpack)
    }

    /// The Display mode line's value (`Vm::menu_fullscreen_mode`).
    pub fn menu_fullscreen_mode(&self) -> FullscreenMode {
        if !self.fullscreen {
            FullscreenMode::Windowed
        } else if self.borderless {
            FullscreenMode::Borderless
        } else {
            FullscreenMode::Exclusive
        }
    }
}

impl Vm {
    /// This machine's display settings now (what its player's next command carries when they
    /// changed).
    pub(crate) fn machine_settings_now(&mut self) -> MachineSettings {
        let graphics = self.graphics_mode();
        let custom = self.custom_enhancements().map(|e| e.pack());
        let vsync = [self.profile_vsync(false).index() as u8, self.profile_vsync(true).index() as u8];
        let borderless = self.borderless_key();
        let (w, h) = self.window_size_x_y();
        MachineSettings {
            graphics: GraphicsMode::ALL.iter().position(|&g| g == graphics).unwrap_or(0) as u8,
            custom,
            vsync,
            fullscreen: self.fullscreen,
            borderless,
            window: (w.max(0) as u32, h.max(0) as u32),
            display_modes: self.display_modes.clone(),
            native: self.screen_native,
            color: self.client_color,
        }
    }

    /// The command's display settings of this machine's player: this machine's when they changed
    /// since the last ones sent (the first command always carries them).
    pub(crate) fn lockstep_machine_cmd(&mut self) -> Option<MachineSettings> {
        self.lockstep.as_ref()?.local_rank?;
        // Read with this machine's own values (not a page's player's).
        let l = self.lockstep.as_mut()?;
        let kept = (l.page_rank.take(), l.page_owner.take());
        let now = self.machine_settings_now();
        let l = self.lockstep.as_mut()?;
        (l.page_rank, l.page_owner) = kept;
        if l.machine_sent.as_ref() == Some(&now) {
            return None;
        }
        l.machine_sent = Some(now.clone());
        Some(now)
    }

    /// The display settings of the player of rank `rank` from their command, on every machine
    /// at the same step.
    pub(crate) fn lockstep_set_machine(&mut self, rank: usize, settings: MachineSettings) {
        if let Some(l) = self.lockstep.as_mut() {
            if l.machines.len() <= rank {
                l.machines.resize(rank + 1, None);
            }
            l.machines[rank] = Some(settings);
        }
    }

    /// Lockstep co-op: a function of the Video or Enhancements page `this` (or one of its lines)
    /// starts. Its window is its player's (`page_owner`); when the page is the other machine's
    /// player's, their display settings are read too (`page_rank`), until `video_page_scope_end`
    /// (the values to give back).
    pub(crate) fn video_page_scope_begin(&mut self, this: ObjId) -> Option<PageScope> {
        self.lockstep.as_ref()?;
        let pc = self.page_owner(this)?;
        let rank = self.coop.players.iter().position(|&p| p == pc)?;
        let foreign = self.lockstep_foreign(pc);
        let l = self.lockstep.as_mut()?;
        let kept = (l.page_rank, l.page_owner);
        if foreign {
            l.page_rank = Some(rank);
        }
        l.page_owner = Some(rank);
        Some(kept)
    }

    pub(crate) fn video_page_scope_end(&mut self, scope: Option<PageScope>) {
        if let (Some(kept), Some(l)) = (scope, self.lockstep.as_mut()) {
            (l.page_rank, l.page_owner) = kept;
        }
    }

    /// The window of the player whose Video page is running, from the step's sizes (the same on
    /// every machine); None outside such a page.
    pub(crate) fn video_page_window(&self) -> Option<(i32, i32)> {
        let l = self.lockstep.as_ref()?;
        let rank = l.page_owner?;
        l.page_size_asked.get(rank).copied().flatten().or_else(|| l.sizes.get(rank).copied())
    }

    /// The running page's player asked for a window of `size` (their page's Enter): their pages show
    /// it until their window has changed.
    pub(crate) fn video_page_window_asked(&mut self, size: (i32, i32)) {
        let Some(l) = self.lockstep.as_mut() else { return };
        let Some(rank) = l.page_owner else { return };
        if l.sizes.get(rank) == Some(&size) {
            return;
        }
        if l.page_size_asked.len() <= rank {
            l.page_size_asked.resize(rank + 1, None);
        }
        l.page_size_asked[rank] = Some(size);
    }

    /// The display settings a page of the other machine's player reads now (None: this
    /// machine's own, outside such a page or without that player's settings).
    pub(crate) fn video_page_machine(&self) -> Option<&MachineSettings> {
        let l = self.lockstep.as_ref()?;
        l.machines.get(l.page_rank?)?.as_ref()
    }

    /// Brightness, contrast and gamma with their ini keys, to give them back after a command
    /// of the other machine's player (`console_command`): that machine's own display.
    pub(crate) fn display_color_kept(&mut self) -> ([f32; 3], [Option<String>; 3]) {
        let keys = ["Brightness", "Contrast", "Gamma"];
        let texts = keys.map(|k| self.config.as_mut().and_then(|c| c.get_string("WinDrv.WindowsClient", k, "System")));
        (self.client_color, texts)
    }

    pub(crate) fn display_color_restore(&mut self, kept: ([f32; 3], [Option<String>; 3])) {
        self.client_color = kept.0;
        for (k, t) in ["Brightness", "Contrast", "Gamma"].into_iter().zip(kept.1) {
            if let (Some(c), Some(t)) = (self.config.as_mut(), t) {
                c.set_string("WinDrv.WindowsClient", k, &t, "System");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theirs() -> MachineSettings {
        MachineSettings {
            graphics: GraphicsMode::ALL.iter().position(|&g| g == GraphicsMode::Original).unwrap() as u8,
            custom: Some(0x1234_5678_9abc),
            vsync: [0, 1],
            fullscreen: true,
            borderless: false,
            window: (640, 480),
            display_modes: vec![(640, 480, 32), (800, 600, 32), (1024, 768, 32)],
            native: Some((800, 600)),
            color: [0.25, 0.5, 0.75],
        }
    }

    #[test]
    fn machine_settings_round_trip() {
        for s in [theirs(), MachineSettings::default(), MachineSettings { custom: None, native: None, display_modes: Vec::new(), ..theirs() }] {
            let mut out = Vec::new();
            s.encode(&mut out);
            out.push(0xEE);
            let mut r = Reader::new(&out);
            assert_eq!(MachineSettings::decode(&mut r), Some(s.clone()));
            assert_eq!(r.u8(), Some(0xEE), "the whole record read, nothing more");
            assert_eq!(MachineSettings::decode(&mut Reader::new(&out[..out.len() - 2])), None, "a cut record");
        }
        assert_eq!(theirs().menu_fullscreen_mode(), FullscreenMode::Exclusive);
        assert_eq!(MachineSettings { borderless: true, ..theirs() }.menu_fullscreen_mode(), FullscreenMode::Borderless);
        assert_eq!(MachineSettings::default().menu_fullscreen_mode(), FullscreenMode::Windowed);
    }

    /// Lockstep co-op: while a Video page of the other machine's player runs here, it reads that
    /// player's display settings (Graphics, window, the monitor's modes, V-sync); this machine's
    /// own otherwise, and its commands always carry its own, once per change.
    #[cfg(feature = "improved")]
    #[test]
    fn a_foreign_page_reads_its_players_settings() {
        let mut vm = Vm::new();
        let mut config = crate::config::ConfigCache::new(std::env::temp_dir());
        config.replace_file("XIII.ini", "[OpenXIII.Video]
Graphics=Enhanced
");
        vm.config = Some(config);
        vm.display_modes = vec![(640, 480, 32), (1920, 1080, 32), (2560, 1440, 32)];
        vm.screen_native = Some((2560, 1440));
        vm.lockstep_start(vec![(1920, 1080), (640, 480)]);
        vm.lockstep.as_mut().unwrap().local_rank = Some(0);
        vm.lockstep_set_machine(1, theirs());
        let own = (vm.graphics_mode(), vm.menu_resolutions(), vm.available_res());
        assert_eq!(own.0, GraphicsMode::Enhanced);
        let first = vm.lockstep_machine_cmd().expect("the first command carries them");
        assert_eq!(first.graphics_mode(), GraphicsMode::Enhanced);

        vm.lockstep.as_mut().unwrap().page_rank = Some(1);
        assert_eq!(vm.graphics_mode(), GraphicsMode::Original, "their Graphics");
        assert_eq!(vm.window_size_x_y(), (640, 480), "their window");
        assert_eq!(vm.menu_resolutions(), vec![(640, 480), (800, 600)], "their monitor, up to its native size");
        assert_eq!(vm.available_res(), crate::video::available_res_of(&theirs().display_modes));
        assert_eq!(vm.profile_vsync(true), VsyncMode::from_index(1));
        assert_eq!(vm.menu_fullscreen_mode(), FullscreenMode::Exclusive);
        assert_eq!(vm.custom_enhancements().map(|e| e.pack()), theirs().custom_values().map(|e| e.pack()));
        // The page's window is its player's, from the step's sizes (whichever viewport was last).
        vm.lockstep.as_mut().unwrap().page_owner = Some(1);
        assert_eq!(vm.window_size_x_y(), (640, 480));
        vm.lockstep.as_mut().unwrap().page_owner = Some(0);
        assert_eq!(vm.window_size_x_y(), (1920, 1080), "this machine's player's own page");
        // Their page's Enter asked for 800 x 600: shown until their window has changed.
        vm.lockstep.as_mut().unwrap().page_owner = Some(1);
        vm.video_page_window_asked((800, 600));
        assert_eq!(vm.window_size_x_y(), (800, 600));
        vm.lockstep_set_size(1, (800, 600));
        assert_eq!(vm.window_size_x_y(), (800, 600));
        assert_eq!(vm.lockstep.as_ref().unwrap().page_size_asked[1], None, "forgotten once the window has it");
        vm.lockstep_set_size(1, (640, 480));
        vm.lockstep.as_mut().unwrap().page_owner = None;
        // Their page running: this machine's own command, unchanged, is not sent again.
        assert_eq!(vm.lockstep_machine_cmd(), None);
        assert_eq!(vm.lockstep.as_ref().unwrap().page_rank, Some(1), "the page's scope kept");

        vm.lockstep.as_mut().unwrap().page_rank = None;
        assert_eq!((vm.graphics_mode(), vm.menu_resolutions(), vm.available_res()), own, "this machine's own again");
    }

    /// A brightness, contrast or gamma command of the other machine's player leaves this
    /// machine's display as it was (`console_command`).
    #[test]
    fn display_color_given_back() {
        let mut vm = Vm::new();
        let mut config = crate::config::ConfigCache::new(std::env::temp_dir());
        config.replace_file("XIII.ini", "[WinDrv.WindowsClient]
Brightness=0.5
Contrast=0.5
Gamma=1.0
");
        vm.config = Some(config);
        vm.client_color = [0.5, 0.5, 1.0];
        let kept = vm.display_color_kept();
        vm.client_color = [0.9, 0.1, 2.0];
        vm.config.as_mut().unwrap().set_string("WinDrv.WindowsClient", "Brightness", "0.9", "System");
        vm.display_color_restore(kept);
        assert_eq!(vm.client_color, [0.5, 0.5, 1.0]);
        assert_eq!(vm.config.as_mut().unwrap().get_string("WinDrv.WindowsClient", "Brightness", "System").as_deref(), Some("0.5"));
    }
}
