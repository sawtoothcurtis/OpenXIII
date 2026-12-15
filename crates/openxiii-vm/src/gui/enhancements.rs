//! The Video page's Graphics line and its Enhancements page (not in the original game): what each
//! visual improvement of the improved build is set to.
//!
//! - Graphics = Original: exactly the original PC game's look (every line below at its Original
//!   value, the 4:3 display). Enhanced: every improvement on, at the values of [`Enhancements::enhanced`].
//!   Custom: the player's own choice of each line, kept in [OpenXIII.Video] of XIII.ini.
//! - Custom exists once it has been made (`CustomCreated=True`, or a profile of an earlier version
//!   with its own quality values, see [`Vm::custom_enhancements`]); its values stay when Original
//!   or Enhanced is chosen, and come back with Custom.
//!
//! Custom's keys: RenderScale, MSAA, AnisotropicFiltering and ShadowQuality (the keys earlier
//! versions wrote for Enhanced), and HudSize, ShadowDistance, EffectsAllAngles, SmoothFlares,
//! RainDrops, Flashback, LoadingScreen, SharpMenus, SharpText, StoryRecaps, MenuSize, FieldOfView, SpeechBubbles. A value missing or not
//! understood is Enhanced's.
//!
//! The faithful build has none of it: always Original.

use crate::video_settings as vs;
use crate::Vm;
use std::sync::atomic::{AtomicU64, Ordering};

/// The Graphics line's three modes, in its order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GraphicsMode {
    #[default]
    Original,
    Enhanced,
    Custom,
}

impl GraphicsMode {
    pub const ALL: [GraphicsMode; 3] = [GraphicsMode::Original, GraphicsMode::Enhanced, GraphicsMode::Custom];

    /// Ini text of the Graphics key.
    pub fn text(self) -> &'static str {
        match self {
            GraphicsMode::Original => "Original",
            GraphicsMode::Enhanced => "Enhanced",
            GraphicsMode::Custom => "Custom",
        }
    }

    /// The Graphics key read (any case); None when absent or unknown.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.text().eq_ignore_ascii_case(s.trim()))
    }

    /// Anything but the original's look.
    pub fn improved(self) -> bool {
        self != GraphicsMode::Original
    }
}

/// HUD size values of the Enhancements page (percent of the improved build's HUD, laid out on a
/// 1280 x 720 screen); 0 is Original, the HUD in real pixels as in the PC game.
pub const HUD_SIZES: [u32; 7] = [0, 50, 60, 75, 100, 125, 150];

/// Every line of the Enhancements page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Enhancements {
    /// Internal resolution of the 3D world, percent (100: the frame's).
    pub render_scale: u32,
    /// Samples per pixel (1: none).
    pub msaa: u32,
    /// Anisotropic filtering (1: none).
    pub anisotropy: u32,
    /// Side of the shadow targets: 256 the original's, 0 Auto, 1024, 2048.
    pub shadow_quality: u32,
    /// HUD size, one of [`HUD_SIZES`] (0: real pixels).
    pub hud_size: u32,
    /// Shadows drawn much further, more than the original's 8 at once.
    pub shadow_distance: bool,
    /// Smoke, particles and sprites judged by their real size (effects_angle.rs).
    pub angle_effects: bool,
    /// Halos that fade in and out and hide behind walls (effects_angle.rs, halos). Only with
    /// `angle_effects`.
    pub smooth_flares: bool,
    /// The Xbox version's drops on the screen in the rain and snow (screen_drops.rs).
    pub rain_drops: bool,
    /// The Xbox version's look of the memory scenes (flashbacks).
    pub flashback_xbox: bool,
    /// The loading animation centred and scaled in a 640 x 480 frame, as on console.
    pub loading_console: bool,
    /// Smoothed onomatopoeias and character outlines in the menus.
    pub sharp_menus: bool,
    /// Enlarged text read with the bicubic filter.
    pub sharp_text: bool,
    /// The console's story recaps between levels.
    pub story_recaps: bool,
    /// The menus at the size that follows the screen (off: the original's own size).
    pub menus_scaled: bool,
    /// Horizontal field of view of the world in degrees, one of [`FOV_CHOICES`]; [`FOV_ORIGINAL`]
    /// changes nothing. This machine's own choice, never the host's (display_format.rs).
    pub fov: u32,
    /// A character's line drawn in a bubble over the speaker (speech_bubbles.rs). Off in every
    /// mode unless the player chooses it in Custom.
    pub speech_bubbles: bool,
}

/// The game's own field of view (the player controller's DefaultFOV, horizontal across 4:3).
pub const FOV_ORIGINAL: u32 = 85;
/// Field of view values of the Enhancements page.
pub const FOV_CHOICES: [u32; 11] = [70, 75, 80, 85, 90, 95, 100, 105, 110, 115, 120];

impl Default for Enhancements {
    fn default() -> Self {
        Self::ORIGINAL
    }
}

/// The boolean lines, in their bit order (packing).
const BITS: usize = 10;
/// Speech bubbles' bit (packing), after the field of view's.
const SPEECH_BUBBLES_BIT: u32 = 56;

impl Enhancements {
    /// The original game's look.
    pub const ORIGINAL: Enhancements = Enhancements {
        render_scale: 100,
        msaa: 1,
        anisotropy: 1,
        shadow_quality: 256,
        hud_size: 0,
        shadow_distance: false,
        angle_effects: false,
        smooth_flares: false,
        rain_drops: false,
        flashback_xbox: false,
        loading_console: false,
        sharp_menus: false,
        sharp_text: false,
        story_recaps: false,
        menus_scaled: false,
        fov: FOV_ORIGINAL,
        speech_bubbles: false,
    };

    /// Graphics: Enhanced: every improvement on. The quality values are the ones earlier versions
    /// had by default with Enhanced (smooth on a modest machine: no multisampling, Auto shadows).
    pub const fn enhanced() -> Enhancements {
        Enhancements {
            render_scale: vs::RENDER_SCALE_DEFAULT,
            msaa: vs::MSAA_DEFAULT,
            anisotropy: if cfg!(target_os = "android") { 4 } else { 16 },
            shadow_quality: 0,
            hud_size: 100,
            shadow_distance: true,
            angle_effects: true,
            smooth_flares: true,
            rain_drops: true,
            flashback_xbox: true,
            loading_console: true,
            sharp_menus: true,
            sharp_text: true,
            story_recaps: true,
            menus_scaled: true,
            fov: FOV_ORIGINAL,
            speech_bubbles: false,
        }
    }

    /// The values of a mode (Custom: `custom`, or Enhanced's when it has none).
    pub fn of_mode(mode: GraphicsMode, custom: Option<Enhancements>) -> Enhancements {
        match mode {
            GraphicsMode::Original => Self::ORIGINAL,
            GraphicsMode::Enhanced => Self::enhanced(),
            GraphicsMode::Custom => custom.unwrap_or_else(Self::enhanced),
        }
    }

    fn flags(&self) -> [bool; BITS] {
        [
            self.shadow_distance,
            self.angle_effects,
            self.smooth_flares,
            self.rain_drops,
            self.flashback_xbox,
            self.loading_console,
            self.sharp_menus,
            self.sharp_text,
            self.story_recaps,
            self.menus_scaled,
        ]
    }

    /// One number holding every line (process-wide state, the lockstep profile).
    pub fn pack(&self) -> u64 {
        let mut v = u64::from(self.render_scale.min(511))
            | u64::from(self.msaa.min(15)) << 9
            | u64::from(self.anisotropy.min(31)) << 13
            | u64::from(self.shadow_quality.min(4095)) << 18
            | u64::from(self.hud_size.min(255)) << 30
            | u64::from(self.fov.min(255)) << 48;
        for (i, on) in self.flags().into_iter().enumerate() {
            if on {
                v |= 1 << (38 + i);
            }
        }
        if self.speech_bubbles {
            v |= 1 << SPEECH_BUBBLES_BIT;
        }
        v
    }

    pub fn unpack(v: u64) -> Enhancements {
        let bit = |i: usize| v & (1 << (38 + i)) != 0;
        Enhancements {
            render_scale: (v & 511) as u32,
            msaa: (v >> 9 & 15) as u32,
            anisotropy: (v >> 13 & 31) as u32,
            shadow_quality: (v >> 18 & 4095) as u32,
            hud_size: (v >> 30 & 255) as u32,
            shadow_distance: bit(0),
            angle_effects: bit(1),
            smooth_flares: bit(2),
            rain_drops: bit(3),
            flashback_xbox: bit(4),
            loading_console: bit(5),
            sharp_menus: bit(6),
            sharp_text: bit(7),
            story_recaps: bit(8),
            menus_scaled: bit(9),
            // Never written by older machines and processes: the original's.
            fov: match (v >> 48 & 255) as u32 {
                0 => FOV_ORIGINAL,
                f => f,
            },
            speech_bubbles: v & (1 << SPEECH_BUBBLES_BIT) != 0,
        }
    }

    /// Smooth flares need the effects seen at all angles.
    pub fn smooth_flares_on(&self) -> bool {
        self.angle_effects && self.smooth_flares
    }
}

pub const KEY_CUSTOM_CREATED: &str = "CustomCreated";
pub const KEY_HUD_SIZE: &str = "HudSize";
pub const KEY_SHADOW_DISTANCE: &str = "ShadowDistance";
pub const KEY_EFFECTS_ALL_ANGLES: &str = "EffectsAllAngles";
pub const KEY_SMOOTH_FLARES: &str = "SmoothFlares";
pub const KEY_RAIN_DROPS: &str = "RainDrops";
pub const KEY_FLASHBACK: &str = "Flashback";
pub const KEY_LOADING_SCREEN: &str = "LoadingScreen";
pub const KEY_SHARP_MENUS: &str = "SharpMenus";
pub const KEY_SHARP_TEXT: &str = "SharpText";
pub const KEY_STORY_RECAPS: &str = "StoryRecaps";
pub const KEY_MENU_SIZE: &str = "MenuSize";
pub const KEY_FIELD_OF_VIEW: &str = "FieldOfView";
pub const KEY_SPEECH_BUBBLES: &str = "SpeechBubbles";

/// Field of view of an ini text: one of [`FOV_CHOICES`] (a trailing degree sign allowed); anything
/// else, `default`.
pub fn fov_from_text(s: Option<&str>, default: u32) -> u32 {
    let Some(t) = s.map(str::trim) else { return default };
    if t.eq_ignore_ascii_case("Original") {
        return FOV_ORIGINAL;
    }
    t.trim_end_matches('°').trim().parse::<u32>().ok().filter(|v| FOV_CHOICES.contains(v)).unwrap_or(default)
}

/// The boolean keys of Custom and their two words (false, true).
const TOGGLE_KEYS: [(&str, [&str; 2]); BITS] = [
    (KEY_SHADOW_DISTANCE, ["Original", "Extended"]),
    (KEY_EFFECTS_ALL_ANGLES, ["Off", "On"]),
    (KEY_SMOOTH_FLARES, ["Off", "On"]),
    (KEY_RAIN_DROPS, ["Off", "On"]),
    (KEY_FLASHBACK, ["PC", "Xbox"]),
    (KEY_LOADING_SCREEN, ["PC", "Console"]),
    (KEY_SHARP_MENUS, ["Off", "On"]),
    (KEY_SHARP_TEXT, ["Off", "On"]),
    (KEY_STORY_RECAPS, ["Off", "On"]),
    (KEY_MENU_SIZE, ["Original", "Scaled"]),
];

fn toggle_from_text(s: Option<&str>, words: [&str; 2], default: bool) -> bool {
    match s.map(str::trim) {
        Some(t) if t.eq_ignore_ascii_case(words[1]) || t.eq_ignore_ascii_case("true") || t == "1" => true,
        Some(t) if t.eq_ignore_ascii_case(words[0]) || t.eq_ignore_ascii_case("false") || t == "0" => false,
        _ => default,
    }
}

/// HUD size of an ini text: "Original", or a percent of [`HUD_SIZES`]; anything else, `default`.
pub fn hud_size_from_text(s: Option<&str>, default: u32) -> u32 {
    let Some(t) = s.map(str::trim) else { return default };
    if t.eq_ignore_ascii_case("Original") {
        return 0;
    }
    t.trim_end_matches('%').trim().parse::<u32>().ok().filter(|v| *v != 0 && HUD_SIZES.contains(v)).unwrap_or(default)
}

pub fn hud_size_text(v: u32) -> String {
    if v == 0 { "Original".to_string() } else { v.to_string() }
}

/// Custom's values read from the texts of its keys (`get`: None when absent); what is missing or
/// not understood is Enhanced's.
pub fn from_texts(get: &mut dyn FnMut(&str) -> Option<String>) -> Enhancements {
    let d = Enhancements::enhanced();
    let quality = vs::VideoSettings::from_texts(None, get(vs::KEY_RENDER_SCALE).as_deref(), get(vs::KEY_MSAA).as_deref(), get(vs::KEY_ANISOTROPY).as_deref(), None);
    let shadow = get(vs::KEY_SHADOW_QUALITY);
    let mut e = Enhancements {
        render_scale: quality.render_scale,
        msaa: quality.msaa,
        anisotropy: if get(vs::KEY_ANISOTROPY).is_some() { quality.anisotropy } else { d.anisotropy },
        shadow_quality: if shadow.is_some() { vs::shadow_quality_from_text(shadow.as_deref()) } else { d.shadow_quality },
        hud_size: hud_size_from_text(get(KEY_HUD_SIZE).as_deref(), d.hud_size),
        fov: fov_from_text(get(KEY_FIELD_OF_VIEW).as_deref(), d.fov),
        speech_bubbles: toggle_from_text(get(KEY_SPEECH_BUBBLES).as_deref(), ["Off", "On"], d.speech_bubbles),
        ..d
    };
    let mut flags = d.flags();
    for (i, (key, words)) in TOGGLE_KEYS.iter().enumerate() {
        flags[i] = toggle_from_text(get(key).as_deref(), *words, flags[i]);
    }
    [e.shadow_distance, e.angle_effects, e.smooth_flares, e.rain_drops, e.flashback_xbox, e.loading_console, e.sharp_menus, e.sharp_text, e.story_recaps, e.menus_scaled] = flags;
    e
}

/// The keys and texts of Custom's values.
pub fn to_texts(e: &Enhancements) -> Vec<(&'static str, String)> {
    let mut out = vec![
        (vs::KEY_RENDER_SCALE, e.render_scale.to_string()),
        (vs::KEY_MSAA, e.msaa.to_string()),
        (vs::KEY_ANISOTROPY, e.anisotropy.to_string()),
        (vs::KEY_SHADOW_QUALITY, vs::shadow_quality_text(e.shadow_quality).to_string()),
        (KEY_HUD_SIZE, hud_size_text(e.hud_size)),
        (KEY_FIELD_OF_VIEW, e.fov.to_string()),
    ];
    for ((key, words), on) in TOGGLE_KEYS.iter().zip(e.flags()) {
        out.push((key, words[usize::from(on)].to_string()));
    }
    out.push((KEY_SPEECH_BUBBLES, ["Off", "On"][usize::from(e.speech_bubbles)].to_string()));
    out
}

/// This machine's Enhancements (Graphics Original, Enhanced or Custom's values), process-wide like
/// video_settings::ENHANCED.
static LOCAL: AtomicU64 = AtomicU64::new(0);
/// Whether LOCAL was ever set (until then: Original).
static LOCAL_SET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn store_local(e: Enhancements) {
    LOCAL.store(e.pack(), Ordering::Relaxed);
    LOCAL_SET.store(true, Ordering::Relaxed);
}

/// The values last stored by [`store_local`], if any (improved/graphics.rs).
pub(crate) fn stored_local() -> Option<Enhancements> {
    LOCAL_SET.load(Ordering::Relaxed).then(|| Enhancements::unpack(LOCAL.load(Ordering::Relaxed)))
}

/// This machine's own values (the renderer's quality, never shared): Original in the faithful
/// build, and until the ini is read.
pub fn local() -> Enhancements {
    crate::improved::graphics::local_enhancements()
}

/// The values the game uses now (in a lockstep session, the host's, see SessionGraphics).
pub fn current() -> Enhancements {
    vs::SessionGraphics::default().enhancements()
}

/// Profile text of a lockstep player's values (profile/Enhancements).
pub fn profile_text(e: &Enhancements) -> String {
    e.pack().to_string()
}

pub fn from_profile_text(s: &str) -> Option<Enhancements> {
    s.trim().parse::<u64>().ok().map(Enhancements::unpack)
}

/// The resolutions the original game offers: 4:3, 640 x 480 to 1600 x 1200.
pub fn original_resolution(w: u32, h: u32) -> bool {
    w * 3 == h * 4 && (640..=1600).contains(&w)
}

impl Vm {
    fn enhancement_key(&mut self, key: &str) -> Option<String> {
        self.config.as_mut()?.get_string(vs::SECTION, key, vs::FILE)
    }

    /// The Graphics line's mode: the key (Custom without values is Enhanced's values); a profile
    /// of an earlier version whose Enhanced has its own quality values is Custom.
    pub fn graphics_mode(&mut self) -> GraphicsMode {
        // Lockstep co-op: a Video page of the other machine's player reads theirs.
        if let Some(m) = self.video_page_machine() {
            return m.graphics_mode();
        }
        if let Some(mode) = vs::graphics_mode_override() {
            return mode;
        }
        self.stored_graphics_mode()
    }

    fn stored_graphics_mode(&mut self) -> GraphicsMode {
        let key = self.stored_graphics();
        let mode = match key.as_deref().and_then(GraphicsMode::parse) {
            Some(m) => m,
            None if key.is_some() => GraphicsMode::Original,
            None => {
                let older = vs::ENHANCED_KEYS.iter().any(|k| self.enhancement_key(k).is_some());
                if older { GraphicsMode::Enhanced } else { GraphicsMode::Original }
            }
        };
        if mode == GraphicsMode::Enhanced && self.enhancement_key(KEY_CUSTOM_CREATED).is_none() && self.older_custom_values() {
            return GraphicsMode::Custom;
        }
        mode
    }

    /// An earlier version's Enhanced with quality values of its own (they become Custom's).
    fn older_custom_values(&mut self) -> bool {
        let mut get = |k: &str| self.enhancement_key(k);
        let e = from_texts(&mut get);
        let d = Enhancements::enhanced();
        (e.render_scale, e.msaa, e.anisotropy, e.shadow_quality) != (d.render_scale, d.msaa, d.anisotropy, d.shadow_quality)
    }

    /// Custom's values, None while Custom has never been made.
    pub fn custom_enhancements(&mut self) -> Option<Enhancements> {
        if let Some(m) = self.video_page_machine() {
            return m.custom_values();
        }
        let created = self.enhancement_key(KEY_CUSTOM_CREATED).is_some_and(|v| toggle_from_text(Some(&v), ["False", "True"], false));
        if !created && self.graphics_mode() != GraphicsMode::Custom {
            return None;
        }
        let mut get = |k: &str| self.enhancement_key(k);
        Some(from_texts(&mut get))
    }

    /// Custom given up (the Enhancements page left with Escape when Custom did not exist before):
    /// its values stay in the ini, the Graphics line no longer offers it.
    pub fn forget_custom(&mut self) {
        if let Some(c) = self.config.as_mut() {
            c.set_string(vs::SECTION, KEY_CUSTOM_CREATED, "False", vs::FILE);
        }
    }

    /// The values of this machine's mode.
    pub fn graphics_enhancements(&mut self) -> Enhancements {
        let mode = self.graphics_mode();
        let custom = if mode == GraphicsMode::Custom { self.custom_enhancements() } else { None };
        Enhancements::of_mode(mode, custom)
    }

    /// Writes Graphics, and Custom's values when given (Custom then exists), and applies them at
    /// once. Written to disk at the next flush.
    pub fn set_graphics_mode(&mut self, mode: GraphicsMode, custom: Option<Enhancements>) {
        self.store_graphics(mode);
        if let Some(c) = self.config.as_mut() {
            if let Some(e) = custom {
                for (k, v) in to_texts(&e) {
                    c.set_string(vs::SECTION, k, &v, vs::FILE);
                }
                c.set_string(vs::SECTION, KEY_CUSTOM_CREATED, "True", vs::FILE);
            }
        }
        self.refresh_graphics();
        self.refresh_vsync();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_round_trip() {
        let mut e = Enhancements::enhanced();
        assert_eq!(Enhancements::unpack(e.pack()), e);
        assert_eq!(Enhancements::unpack(Enhancements::ORIGINAL.pack()), Enhancements::ORIGINAL);
        for (scale, msaa, aniso, shadow, hud, fov) in [(25, 8, 2, 2048, 150, 120), (400, 4, 16, 1024, 50, 90), (150, 2, 8, 256, 0, 85)] {
            e = Enhancements { render_scale: scale, msaa, anisotropy: aniso, shadow_quality: shadow, hud_size: hud, fov, ..e };
            assert_eq!(Enhancements::unpack(e.pack()), e);
        }
        // A value packed before the field of view existed: the original's.
        let older = Enhancements::enhanced().pack() & !(255 << 48);
        assert_eq!(Enhancements::unpack(older).fov, FOV_ORIGINAL);
        for i in 0..BITS {
            let v = Enhancements::ORIGINAL.pack() | 1 << (38 + i);
            let u = Enhancements::unpack(v);
            assert_eq!(u.flags().iter().filter(|b| **b).count(), 1, "bit {i}");
            assert!(u.flags()[i]);
        }
    }

    #[test]
    fn texts_round_trip() {
        let mut e = Enhancements::ORIGINAL;
        e.render_scale = 150;
        e.flashback_xbox = true;
        e.hud_size = 60;
        e.fov = 110;
        let t = to_texts(&e);
        let mut get = |k: &str| t.iter().find(|(key, _)| *key == k).map(|(_, v)| v.clone());
        assert_eq!(from_texts(&mut get), e);
        let t = to_texts(&Enhancements::enhanced());
        let mut get = |k: &str| t.iter().find(|(key, _)| *key == k).map(|(_, v)| v.clone());
        assert_eq!(from_texts(&mut get), Enhancements::enhanced());
        // Nothing written: Enhanced's values; a word not understood: Enhanced's too.
        assert_eq!(from_texts(&mut |_| None), Enhancements::enhanced());
        assert_eq!(from_texts(&mut |k| (k == KEY_RAIN_DROPS).then(|| "maybe".to_string())), Enhancements::enhanced());
        assert_eq!(hud_size_from_text(Some("Original"), 100), 0);
        assert_eq!(hud_size_from_text(Some("75%"), 100), 75);
        assert_eq!(hud_size_from_text(Some("80"), 100), 100);
        assert_eq!(fov_from_text(Some("110"), 85), 110);
        assert_eq!(fov_from_text(Some("100°"), 85), 100);
        assert_eq!(fov_from_text(Some("Original"), 100), FOV_ORIGINAL);
        assert_eq!(fov_from_text(Some("200"), 85), 85);
        assert_eq!(fov_from_text(None, 85), 85);
    }

    #[test]
    fn original_resolutions_of_the_pc_game() {
        for (w, h) in [(640, 480), (800, 600), (1024, 768), (1152, 864), (1280, 960), (1600, 1200)] {
            assert!(original_resolution(w, h), "{w}x{h}");
        }
        for (w, h) in [(1920, 1440), (1920, 1080), (1280, 1024), (2048, 1536), (320, 240)] {
            assert!(!original_resolution(w, h), "{w}x{h}");
        }
    }

    /// The Graphics key, Custom's existence and an earlier version's Enhanced with its own values.
    #[cfg(feature = "improved")]
    #[test]
    fn modes_read_and_written() {
        let ini = |text: &str| {
            let mut vm = Vm::new();
            let mut config = crate::config::ConfigCache::new(std::env::temp_dir());
            config.replace_file("XIII.ini", text);
            vm.config = Some(config);
            vm
        };
        let mut vm = ini("");
        assert_eq!((vm.graphics_mode(), vm.custom_enhancements()), (GraphicsMode::Original, None));
        let mut vm = ini("[OpenXIII.Video]\nGraphics=Enhanced\nRenderScale=100\nMSAA=1\nAnisotropicFiltering=16\nShadowQuality=Auto\n");
        assert_eq!((vm.graphics_mode(), vm.custom_enhancements()), (GraphicsMode::Enhanced, None));
        // An earlier version's own values: Custom, with them.
        let mut vm = ini("[OpenXIII.Video]\nGraphics=Enhanced\nRenderScale=150\nMSAA=4\n");
        assert_eq!(vm.graphics_mode(), GraphicsMode::Custom);
        let c = vm.custom_enhancements().expect("custom");
        assert_eq!((c.render_scale, c.msaa, c.rain_drops), (150, 4, true));
        // Written: Custom made, kept while Original runs.
        let mut custom = Enhancements::ORIGINAL;
        custom.rain_drops = true;
        vm.set_graphics_mode(GraphicsMode::Custom, Some(custom));
        assert_eq!((vm.graphics_mode(), vm.graphics_enhancements()), (GraphicsMode::Custom, custom));
        vm.set_graphics_mode(GraphicsMode::Original, None);
        assert_eq!((vm.graphics_mode(), vm.graphics_enhancements(), vm.custom_enhancements()), (GraphicsMode::Original, Enhancements::ORIGINAL, Some(custom)));
        assert_eq!(local(), Enhancements::ORIGINAL);
        vm.set_graphics_mode(GraphicsMode::Enhanced, None);
        assert_eq!((vm.graphics_mode(), local()), (GraphicsMode::Enhanced, Enhancements::enhanced()));
        vm.set_graphics_mode(GraphicsMode::Custom, None);
        assert_eq!(local(), custom);
        vm.set_graphics_mode(GraphicsMode::Original, None);
    }
}
