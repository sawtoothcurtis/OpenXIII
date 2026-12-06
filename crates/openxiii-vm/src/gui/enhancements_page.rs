//! Improved build only: the Enhancements page, opened by the Video page's Enhancements button
//! (video_menu.rs). It is a second XIIIMenuVideoClientWindow: the game's own page, its panel,
//! title, focus highlight and help bar, with its own lines hidden and one line per improvement in
//! their place (enhancements.rs): Field of view, Render scale, Anti-aliasing, Anisotropic filtering, Shadow
//! quality, Shadow distance, Stable effects, Smooth flares (greyed while the effects are
//! off), Rain drops, Flashback, Loading screen, HUD size, Sharp menus, Sharp text, Story recaps, Speech bubbles.
//!
//! [`ROWS`] lines are shown at a time; the list scrolls with the focus (Up / Down, the wheel),
//! with the Select level page's scroll bar beside it. Under the lines, a help box describes the
//! focused one. Left / Right (or a click on an arrow) change a line; nothing is applied before
//! Enter, which makes Graphics Custom with the page's values (applied and written to the ini)
//! and stays on the page. Escape goes back to the Video page and forgets what Enter did not
//! take. The
//! page's own key handler is never called: its Enter would apply and save the video settings.

use crate::added_text::Text;
use crate::enhancements::{Enhancements, FOV_CHOICES, HUD_SIZES};
use crate::value::{ObjId, Value};
use crate::video_menu::{factor_label, shadow_label};
use crate::{Result, Vm};

/// A line of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    FieldOfView,
    RenderScale,
    Antialiasing,
    Anisotropy,
    ShadowQuality,
    ShadowDistance,
    EffectsAngles,
    SmoothFlares,
    RainDrops,
    Flashback,
    LoadingScreen,
    HudSize,
    MenuSize,
    SharpMenus,
    SharpText,
    StoryRecaps,
    SpeechBubbles,
}

impl Line {
    pub const ALL: [Line; 17] = [
        Line::FieldOfView,
        Line::RenderScale,
        Line::Antialiasing,
        Line::Anisotropy,
        Line::ShadowQuality,
        Line::ShadowDistance,
        Line::EffectsAngles,
        Line::SmoothFlares,
        Line::RainDrops,
        Line::Flashback,
        Line::LoadingScreen,
        Line::HudSize,
        Line::MenuSize,
        Line::SharpMenus,
        Line::SharpText,
        Line::StoryRecaps,
        Line::SpeechBubbles,
    ];

    /// Its caption, and the short form used when the caption does not fit.
    pub fn caption(self) -> (Text, Text) {
        match self {
            Line::FieldOfView => (Text::VideoFieldOfView, Text::VideoFieldOfViewShort),
            Line::RenderScale => (Text::VideoRenderScale, Text::VideoRenderScale),
            Line::Antialiasing => (Text::VideoAntialiasing, Text::VideoAntialiasing),
            Line::Anisotropy => (Text::VideoTextureFilter, Text::VideoTextureFilterShort),
            Line::ShadowQuality => (Text::VideoShadowQuality, Text::VideoShadowQualityShort),
            Line::ShadowDistance => (Text::VideoShadowDistance, Text::VideoShadowDistanceShort),
            Line::EffectsAngles => (Text::VideoEffectsAngles, Text::VideoEffectsAnglesShort),
            Line::SmoothFlares => (Text::VideoSmoothFlares, Text::VideoSmoothFlaresShort),
            Line::RainDrops => (Text::VideoRainDrops, Text::VideoRainDropsShort),
            Line::Flashback => (Text::VideoFlashback, Text::VideoFlashback),
            Line::LoadingScreen => (Text::VideoLoadingScreen, Text::VideoLoadingScreenShort),
            Line::HudSize => (Text::VideoHudSize, Text::VideoHudSizeShort),
            Line::MenuSize => (Text::VideoMenuSize, Text::VideoMenuSizeShort),
            Line::SharpMenus => (Text::VideoSharpMenus, Text::VideoSharpMenus),
            Line::SharpText => (Text::VideoSharpText, Text::VideoSharpText),
            Line::StoryRecaps => (Text::VideoStoryRecaps, Text::VideoStoryRecapsShort),
            Line::SpeechBubbles => (Text::VideoSpeechBubbles, Text::VideoSpeechBubblesShort),
        }
    }

    /// The help line shown while it is focused.
    pub fn help(self) -> Text {
        match self {
            Line::FieldOfView => Text::HelpFieldOfView,
            Line::RenderScale => Text::HelpRenderScale,
            Line::Antialiasing => Text::HelpAntialiasing,
            Line::Anisotropy => Text::HelpAnisotropy,
            Line::ShadowQuality => Text::HelpShadowQuality,
            Line::ShadowDistance => Text::HelpShadowDistance,
            Line::EffectsAngles => Text::HelpEffectsAngles,
            Line::SmoothFlares => Text::HelpSmoothFlares,
            Line::RainDrops => Text::HelpRainDrops,
            Line::Flashback => Text::HelpFlashback,
            Line::LoadingScreen => Text::HelpLoadingScreen,
            Line::HudSize => Text::HelpHudSize,
            Line::MenuSize => Text::HelpMenuSize,
            Line::SharpMenus => Text::HelpSharpMenus,
            Line::SharpText => Text::HelpSharpText,
            Line::StoryRecaps => Text::HelpStoryRecaps,
            Line::SpeechBubbles => Text::HelpSpeechBubbles,
        }
    }

    /// Its value in `e` (a number of its choices; 0 / 1 for a choice of two).
    pub fn get(self, e: &Enhancements) -> u32 {
        match self {
            Line::FieldOfView => e.fov,
            Line::RenderScale => e.render_scale,
            Line::Antialiasing => e.msaa,
            Line::Anisotropy => e.anisotropy,
            Line::ShadowQuality => e.shadow_quality,
            Line::HudSize => e.hud_size,
            Line::ShadowDistance => e.shadow_distance.into(),
            Line::EffectsAngles => e.angle_effects.into(),
            Line::SmoothFlares => e.smooth_flares.into(),
            Line::RainDrops => e.rain_drops.into(),
            Line::Flashback => e.flashback_xbox.into(),
            Line::LoadingScreen => e.loading_console.into(),
            Line::SharpMenus => e.sharp_menus.into(),
            Line::SharpText => e.sharp_text.into(),
            Line::StoryRecaps => e.story_recaps.into(),
            Line::SpeechBubbles => e.speech_bubbles.into(),
            Line::MenuSize => e.menus_scaled.into(),
        }
    }

    pub fn set(self, e: &mut Enhancements, v: u32) {
        let on = v != 0;
        match self {
            Line::FieldOfView => e.fov = v,
            Line::RenderScale => e.render_scale = v,
            Line::Antialiasing => e.msaa = v,
            Line::Anisotropy => e.anisotropy = v,
            Line::ShadowQuality => e.shadow_quality = v,
            Line::HudSize => e.hud_size = v,
            Line::ShadowDistance => e.shadow_distance = on,
            Line::EffectsAngles => e.angle_effects = on,
            Line::SmoothFlares => e.smooth_flares = on,
            Line::RainDrops => e.rain_drops = on,
            Line::Flashback => e.flashback_xbox = on,
            Line::LoadingScreen => e.loading_console = on,
            Line::SharpMenus => e.sharp_menus = on,
            Line::SharpText => e.sharp_text = on,
            Line::StoryRecaps => e.story_recaps = on,
            Line::SpeechBubbles => e.speech_bubbles = on,
            Line::MenuSize => e.menus_scaled = on,
        }
    }
}

/// Shadow quality choices, from the original's: 256, Auto, 1024, 2048 (not on Android).
pub fn shadow_choices() -> Vec<u32> {
    if cfg!(target_os = "android") { vec![256, 0, 1024] } else { vec![256, 0, 1024, 2048] }
}

/// Lines shown at a time.
pub const ROWS: usize = 8;
/// Their place in the page's units (heights times fScaleTo): the first line's top and the pitch.
const Y_ORG: i32 = 66;
const LINE_SPACE: i32 = 36;
/// The help box under the lines (x, y, w, h) and the scroll bar beside them (x, w).
const HELP: [f32; 4] = [308.0, 351.0, 300.0, 72.0];
const SCROLL_X: f32 = 614.0;
const SCROLL_W: f32 = 5.0;

/// The page open over the Video page.
#[derive(Default, Clone, Debug)]
pub struct EnhPage {
    /// Set while the page is being opened, so its Created makes the rows.
    pending: bool,
    pub page: Option<ObjId>,
    /// The [`ROWS`] combo boxes shown, each showing line `top + row` (as the Select level
    /// page's rows: the list scrolls under them, no control is hidden or shown).
    pub rows: Vec<ObjId>,
    /// The values each line offers, and their labels.
    choices: Vec<Vec<u32>>,
    labels: Vec<Vec<String>>,
    /// First line shown, line focused.
    pub top: usize,
    pub focus: usize,
    /// The values on the page: applied as soon as one changes (Graphics then is Custom).
    pub values: Enhancements,
    /// A value was changed on the page.
    pub changed: bool,
    /// The values the page was opened with (or last accepted): a line whose value differs from
    /// its own here was changed by this player.
    base: Enhancements,
    /// Graphics and Custom's values when the page was opened: what Escape puts back.
    start: (crate::enhancements::GraphicsMode, Option<Enhancements>),
    /// Each line's caption as it fits its box: true for the short form. Measured at the page's
    /// first Paint (empty until then) and again after the window changes size (`measured_ratio`):
    /// a row never shows a caption wider than its box,
    /// not even for the frame in which it changes line.
    pub(crate) short: Vec<bool>,
    /// Height of the rows' text in the canvas's font, measured with the captions (0 until then).
    text_h: f32,
    /// The rows' ratio (XIIIComboControl OldRatioX / OldRatioY) the captions were measured at:
    /// a window that changes size with the page open has them measured again.
    pub(crate) measured_ratio: (f32, f32),
    /// Text colour of a row before it was greyed.
    text_color: Option<Value>,
    /// Row given the focus last (a focus moved by the mouse shows as a change).
    applied: Option<usize>,
    /// The rows' indices as last set (a click on an arrow changes one).
    shown: Vec<i32>,
}

impl EnhPage {
    /// `o` is one of the rows of the open page (a list that scrolls: gui.rs, menu_control_at).
    pub(crate) fn is_row(&self, o: ObjId) -> bool {
        self.page.is_some() && self.rows.contains(&o) && !crate::mutant("enh_rows_not_list")
    }
}

impl Vm {
    /// Opens the page over `video` (the Video page) showing `values`. False when it could not.
    pub(crate) fn open_enhancements_page(&mut self, video: ObjId, values: Enhancements) -> bool {
        let (Some(root), Some(class)) = (self.propr(video, "myRoot").as_object(), self.class("XIIIMenuVideoClientWindow")) else { return false };
        let start = (self.graphics_mode(), self.custom_enhancements());
        self.improved.enhancements_page = EnhPage { pending: true, values, base: values, start, ..EnhPage::default() };
        let opened = self.call_named(root, "OpenMenuWithClass", vec![Value::Class(Some(class))]).map(|v| v.as_bool()).unwrap_or(false);
        self.improved.enhancements_page.pending = false;
        opened && self.improved.enhancements_page.page.is_some()
    }

    /// The page is the one in front.
    pub fn enhancements_page_in_front(&self) -> Option<ObjId> {
        let page = self.improved.enhancements_page.page?;
        self.objects.get(page).is_some_and(|o| o.is_some()).then_some(page)
    }

    /// The page's row `c`: the caption and short form of the line it shows (BeforePaint).
    pub(crate) fn enhancements_line_caption(&self, c: ObjId) -> Option<(Text, Text)> {
        let p = &self.improved.enhancements_page;
        p.page?;
        let row = p.rows.iter().position(|&r| r == c)?;
        // Once measured, the rows hold the right form themselves.
        if !p.short.is_empty() {
            return None;
        }
        Line::ALL.get(p.top + row).map(|l| l.caption())
    }

    /// Hooks of the page's XIIIMenuVideoClientWindow functions (video_menu_call).
    #[allow(clippy::type_complexity)]
    pub(crate) fn enhancements_page_call(
        &mut self,
        f: usize,
        this: ObjId,
        args: Vec<Option<Value>>,
    ) -> std::result::Result<Result<(Value, Vec<Option<Value>>)>, Vec<Option<Value>>> {
        let name = self.functions[f].name.clone();
        if name == "Created" && self.improved.enhancements_page.pending {
            self.improved.enhancements_page.pending = false;
            let r = self.call_inner(f, this, args);
            if r.is_ok() {
                self.enhancements_page_created(this);
            }
            return Ok(r);
        }
        if self.improved.enhancements_page.page != Some(this) {
            return Err(args);
        }
        match name.as_str() {
            "ShowWindow" => {
                let r = self.call_inner(f, this, args);
                // The page's ShowWindow shows its own help bar: Back and Accept.
                self.enhancements_page_rows();
                Ok(r)
            }
            "Paint" => {
                let canvas = args.first().cloned().flatten().and_then(|v| v.as_object());
                if let Some(c) = canvas {
                    self.enhancements_page_measure(c);
                }
                self.enhancements_page_follow();
                let r = self.call_inner(f, this, args);
                if let Some(c) = canvas {
                    self.enhancements_page_paint(this, c);
                }
                Ok(r)
            }
            "InternalOnKeyEvent" => {
                let byte = |i: usize| args.get(i).cloned().flatten().map_or(0, |v| v.as_int());
                let (key, state) = (byte(0), byte(1));
                let outs = self.key_event_outs(f, &args);
                // A mouse button: the page's own handling (a click on a row's arrows changes its
                // value; nothing else of the page answers a click here, its lines are hidden).
                if matches!(key, 0x01 | 0x02 | 0x04) {
                    return Ok(self.call_inner(f, this, args));
                }
                if state == 1 || state == 2 {
                    self.enhancements_page_key(this, key);
                }
                Ok(Ok((Value::Bool(true), outs)))
            }
            _ => Err(args),
        }
    }

    /// After the page's own Created: its lines hidden, the rows made.
    fn enhancements_page_created(&mut self, page: ObjId) {
        for c in self.controls(page).into_iter().flatten() {
            self.set_prop(c, "bVisible", Value::Bool(false));
            self.set_prop(c, "bNeverFocus", Value::Bool(true));
        }
        self.keep_out_of_saved_menu_stack(page);
        self.set_prop(page, "TitleText", Value::Str(self.added_text(Text::VideoEnhancements).to_string()));
        // Its help bar over the game too (pause_video.rs).
        self.pause_video_page_help_bar(page);
        let caps = self.video_caps.clone();
        let off = self.added_text(Text::VideoOff).to_string();
        let mut choices = Vec::new();
        let mut all_labels = Vec::new();
        for line in Line::ALL {
            let values: Vec<u32> = match line {
                Line::FieldOfView => FOV_CHOICES.to_vec(),
                Line::RenderScale => caps.render_scale_choices(),
                Line::Antialiasing => caps.msaa_choices(),
                Line::Anisotropy => caps.anisotropy_choices(),
                Line::ShadowQuality => shadow_choices(),
                Line::HudSize => HUD_SIZES.to_vec(),
                _ => vec![0, 1],
            };
            let labels: Vec<String> = values
                .iter()
                .map(|&v| match line {
                    Line::FieldOfView => format!("{v}°"),
                    Line::RenderScale => format!("{v}%"),
                    Line::Antialiasing | Line::Anisotropy => factor_label(v, &off),
                    Line::ShadowQuality => self.added_text(shadow_label(v)).to_string(),
                    Line::HudSize if v == 0 => self.added_text(Text::VideoOriginalValue).to_string(),
                    Line::HudSize => format!("{v}%"),
                    Line::ShadowDistance => self.added_text(if v == 0 { Text::VideoOriginalValue } else { Text::VideoExtended }).to_string(),
                    Line::Flashback => self.added_text(if v == 0 { Text::VideoPc } else { Text::VideoXbox }).to_string(),
                    Line::LoadingScreen => self.added_text(if v == 0 { Text::VideoPc } else { Text::VideoConsole }).to_string(),
                    Line::MenuSize => self.added_text(if v == 0 { Text::VideoOriginalValue } else { Text::VideoScaled }).to_string(),
                    _ => self.added_text(if v == 0 { Text::VideoNo } else { Text::VideoYes }).to_string(),
                })
                .collect();
            choices.push(values);
            all_labels.push(labels);
        }
        let mut rows = Vec::new();
        for _ in 0..ROWS.min(Line::ALL.len()) {
            let Some(c) = self.video_combo(page, Line::ALL[0].caption().0, Vec::new()) else { return };
            rows.push(c);
        }
        let text_color = rows.first().map(|&c| self.prop(c, "TextColor"));
        let s = self.page_scale(page);
        for (r, &c) in rows.iter().enumerate() {
            self.set_prop(c, "WinTop", Value::Float((Y_ORG + LINE_SPACE * r as i32) as f32 * s / 480.0));
        }
        self.set_prop(page, "LineSpace", Value::Int(LINE_SPACE));
        self.set_prop(page, "YOrg", Value::Int(Y_ORG));
        self.set_prop(page, "Controls", Value::Array(rows.iter().map(|&c| Value::Object(Some(c))).collect()));
        let p = &mut self.improved.enhancements_page;
        p.page = Some(page);
        p.rows = rows;
        p.choices = choices;
        p.labels = all_labels;
        p.top = 0;
        p.focus = 0;
        p.applied = None;
        p.text_color = text_color;
        self.enhancements_page_rows();
    }

    /// Which lines need their short caption, measured with the canvas's SmallFont in a row's
    /// caption box (as XIIIComboControl.Paint draws it: FirstBoxWidth less its arrow and a
    /// margin), once the rows have been laid out; again when the rows have been laid out for
    /// another window size (Alt+Enter or the window resized with the page open: the captions,
    /// the text height and the rows' whole-pixel tops were the first size's).
    pub(crate) fn enhancements_page_measure(&mut self, c: ObjId) {
        let p = &self.improved.enhancements_page;
        let Some(&row) = p.rows.first() else { return };
        let ratio = (self.propr(row, "OldRatioX").as_float(), self.propr(row, "OldRatioY").as_float());
        if !p.short.is_empty() && (p.measured_ratio == ratio) {
            return;
        }
        let split = self.propr(row, "fSplitX").as_float();
        let room = self.propr(row, "FirstBoxWidth").as_float() - (32.0 + 2.0 * 4.0) * split;
        if room <= 0.0 {
            return;
        }
        // The rows' text height in the canvas's own font (XIIIComboControl.BeforePaint centres
        // the text with it): the rows are then set on whole pixels (enhancements_page_tops).
        let text_h = self.select_text_size(c, "Ag").1;
        self.improved.enhancements_page.text_h = text_h;
        let font = self.prop(c, "Font");
        let small = self.prop(c, "SmallFont");
        self.set_prop(c, "Font", small);
        let short: Vec<bool> = Line::ALL
            .iter()
            .map(|l| {
                let full = self.added_text(l.caption().0).to_string();
                self.select_text_size(c, &full).0 > room
            })
            .collect();
        self.set_prop(c, "Font", font);
        self.improved.enhancements_page.short = short;
        self.improved.enhancements_page.measured_ratio = ratio;
        self.enhancements_page_tops();
        self.enhancements_page_rows();
    }

    /// The rows placed so that their text starts on a whole pixel. A row's text is drawn at its
    /// top plus (box height - text height) / 2 + 1 (XIIIComboControl.BeforePaint), in pixels that
    /// are rarely whole when the menus keep the original's size on a large screen (a 640 x 480
    /// page on 800 x 600 pixels: every row of this page started on a half pixel, and each letter,
    /// drawn without filtering, then fell on the line above or below as its own height rounded).
    fn enhancements_page_tops(&mut self) {
        let p = self.improved.enhancements_page.clone();
        let Some(page) = p.page else { return };
        let s = self.page_scale(page);
        let ry = self.propr(page, "fRatioY").as_float();
        if ry <= 0.0 || p.text_h <= 0.0 {
            return;
        }
        let box_h = 29.0 * s * ry;
        for (r, &c) in p.rows.iter().enumerate() {
            let top = (Y_ORG + LINE_SPACE * r as i32) as f32 * s * ry;
            let text = top + (box_h - p.text_h) / 2.0 + 1.0;
            let top = top + (text.round() - text);
            self.set_prop(c, "WinTop", Value::Float(top / (480.0 * ry)));
        }
    }

    /// A line can take the focus (not greyed).
    fn enhancements_line_open(&self, i: usize) -> bool {
        Line::ALL[i] != Line::SmoothFlares || self.improved.enhancements_page.values.angle_effects
    }

    /// Every row shows its line (`top + row`): caption, choices, value, Smooth flares greyed
    /// while the effects are off; the focused line's row has the focus.
    fn enhancements_page_rows(&mut self) {
        let p = self.improved.enhancements_page.clone();
        let mut shown = Vec::new();
        for (r, &c) in p.rows.iter().enumerate() {
            let i = p.top + r;
            let Some(&line) = Line::ALL.get(i) else { continue };
            let (long, short) = line.caption();
            let caption = if p.short.get(i).copied().unwrap_or(false) { short } else { long };
            self.set_prop(c, "Text", Value::Str(self.added_text(caption).to_string()));
            self.set_prop(c, "Items", Value::Array(p.labels[i].iter().cloned().map(Value::Str).collect()));
            let at = crate::video_settings::closest_index(&p.choices[i], line.get(&p.values)) as i32;
            if self.enhancements_line_open(i) {
                if let Some(color) = p.text_color.clone() {
                    self.video_menu_grey(c, Some(color));
                }
                self.combo_select(c, at);
            } else {
                self.combo_select(c, at);
                self.video_menu_grey(c, None);
            }
            shown.push(at);
        }
        self.improved.enhancements_page.shown = shown;
        let want = p.focus.checked_sub(p.top).filter(|&r| r < p.rows.len());
        for (r, &c) in p.rows.iter().enumerate() {
            // The row alone loses its focus (GUIComponent.LoseFocus would blur the page too,
            // whose keys, the wheel and clicks then went nowhere): blurry.
            if Some(r) != want && self.propr(c, "bHasFocus").as_bool() {
                self.gui_event_pub(c, "MenuStateChange", vec![Value::Byte(0)]);
            }
        }
        if let Some(r) = want {
            let c = p.rows[r];
            if !self.propr(c, "bHasFocus").as_bool() {
                let _ = self.call_named(c, "SetFocus", vec![Value::Object(None)]);
            }
        }
        self.improved.enhancements_page.applied = want;
    }

    /// Before Paint: a focus moved by the mouse, and a value changed by a click on an arrow,
    /// become the page's.
    fn enhancements_page_follow(&mut self) {
        let p = self.improved.enhancements_page.clone();
        // The row the mouse gave the focus: another one than the row focused last (which may
        // still say it has it).
        let focused = (0..p.rows.len()).find(|&r| Some(r) != p.applied && self.propr(p.rows[r], "bHasFocus").as_bool() && self.enhancements_line_open(p.top + r));
        let mut changed = false;
        if let Some(r) = focused.filter(|&r| p.top + r < Line::ALL.len()) {
            self.improved.enhancements_page.focus = p.top + r;
            changed = true;
        }
        let mut values = p.values;
        for (r, &c) in p.rows.iter().enumerate() {
            let i = p.top + r;
            let at = self.propr(c, "Index").as_int();
            if p.shown.get(r).is_some_and(|&was| was != at) {
                if let Some(&v) = p.choices.get(i).and_then(|ch| ch.get(at.max(0) as usize)) {
                    Line::ALL[i].set(&mut values, v);
                }
            }
        }
        if values != p.values {
            self.improved.enhancements_page.values = values;
            self.improved.enhancements_page.changed = true;
            changed = true;
        }
        // The cursor over no row took the focus away: the page would get no key (the wheel, a
        // click) until a row has it again; the focused line's row keeps it, as the Select level
        // page's rows.
        let held = p.focus.checked_sub(p.top).and_then(|r| p.rows.get(r)).is_some_and(|&c| self.propr(c, "bHasFocus").as_bool());
        changed |= !held;
        if changed {
            self.enhancements_page_rows();
        }
    }

    fn enhancements_page_key(&mut self, page: ObjId, key: i32) {
        let n = Line::ALL.len();
        match key {
            // Up, Down: the next line that can take the focus, round the list.
            0x26 | 0x28 => {
                let step = if key == 0x26 { n - 1 } else { 1 };
                let mut i = self.improved.enhancements_page.focus;
                for _ in 0..n {
                    i = (i + step) % n;
                    if self.enhancements_line_open(i) {
                        break;
                    }
                }
                self.enhancements_page_focus(i);
                let _ = self.play_menu_sound(crate::menu_sounds::MenuSound::Tick);
            }
            // The mouse wheel scrolls the list.
            0xEC | 0xED => {
                let p = &mut self.improved.enhancements_page;
                let last = n.saturating_sub(ROWS);
                p.top = if key == 0xEC { p.top.saturating_sub(1) } else { (p.top + 1).min(last) };
                p.focus = p.focus.clamp(p.top, p.top + ROWS - 1);
                if !self.enhancements_line_open(self.improved.enhancements_page.focus) {
                    let f = self.improved.enhancements_page.focus;
                    self.improved.enhancements_page.focus = if f > self.improved.enhancements_page.top { f - 1 } else { f + 1 };
                }
                self.enhancements_page_rows();
            }
            0x25 | 0x27 => {
                let p = self.improved.enhancements_page.clone();
                let i = p.focus;
                if !self.enhancements_line_open(i) {
                    return;
                }
                let choices = &p.choices[i];
                let at = crate::video_settings::closest_index(choices, Line::ALL[i].get(&p.values)) as i32;
                let to = (at + if key == 0x25 { -1 } else { 1 }).clamp(0, choices.len() as i32 - 1) as usize;
                if to as i32 != at {
                    Line::ALL[i].set(&mut self.improved.enhancements_page.values, choices[to]);
                    self.improved.enhancements_page.changed = true;
                    self.enhancements_page_rows();
                }
            }
            // Enter: the values applied and written; the player stays on the page,
            // as on the Video page (not in the original, whose Enter leaves the page). If the
            // menus' size changed, both pages are made again with it.
            0x0D => {
                let p = self.improved.enhancements_page.clone();
                crate::video_settings::journal(&format!("Enhancements page: Enter (changed {})", p.changed));
                let values = self.enhancements_page_merged(&p);
                self.video_menu_enhancements_accepted(values, p.changed);
                let e = &mut self.improved.enhancements_page;
                e.values = values;
                e.base = values;
                if values != p.values {
                    self.enhancements_page_rows();
                }
                if !self.video_page_foreign() {
                    if let Some(c) = self.config.as_mut() {
                        c.flush();
                    }
                }
                let start = (self.graphics_mode(), self.custom_enhancements());
                let e = &mut self.improved.enhancements_page;
                e.changed = false;
                e.start = start;
                // The menus' own validation sound (MnValid): the values were taken.
                let _ = self.play_menu_sound(crate::menu_sounds::MenuSound::Enter);
                self.video_pages_rebuild(page, p.top, p.focus);
            }
            // Escape: back to the Video page; what Enter did not take is forgotten.
            0x1B | 0x08 => {
                let _ = self.play_menu_sound(crate::menu_sounds::MenuSound::Back);
                self.enhancements_page_close(page, true);
            }
            _ => {}
        }
    }

    /// The values Enter accepts: the lines this player changed on the page, over the settings as
    /// they are now (local split screen: the other player's page may have written some since
    /// this one was opened; alone, they are the values the page opened with). The page's own
    /// values written as a whole put back what the other player had changed meanwhile.
    pub(crate) fn enhancements_page_merged(&mut self, p: &EnhPage) -> Enhancements {
        // The settings as they are now: Graphics as chosen on the Video page when its line was
        // changed there (not written yet), otherwise as written.
        let mut values = if self.video_menu_graphics_changed() {
            self.video_menu_enhancements_shown()
        } else {
            Enhancements::of_mode(self.graphics_mode(), self.custom_enhancements())
        };
        for line in Line::ALL.into_iter().filter(|l| l.get(&p.values) != l.get(&p.base)) {
            line.set(&mut values, line.get(&p.values));
        }
        values
    }

    /// Another player wrote new settings (`current`): every line this player has not changed
    /// on the page shows them.
    pub(crate) fn enhancements_page_follow_values(&mut self, current: Enhancements) {
        let p = &mut self.improved.enhancements_page;
        for line in Line::ALL {
            if line.get(&p.values) == line.get(&p.base) {
                line.set(&mut p.values, line.get(&current));
                line.set(&mut p.base, line.get(&current));
            }
        }
        self.enhancements_page_rows();
    }

    /// The page made again: back on the line it was on.
    pub(crate) fn enhancements_page_place(&mut self, top: usize, focus: usize) {
        let n = Line::ALL.len();
        let e = &mut self.improved.enhancements_page;
        e.top = top.min(n.saturating_sub(ROWS));
        e.focus = focus.min(n - 1);
        self.enhancements_page_rows();
    }

    /// Line `i` focused, the list scrolled to show it.
    fn enhancements_page_focus(&mut self, i: usize) {
        let p = &mut self.improved.enhancements_page;
        p.focus = i;
        if i < p.top {
            p.top = i;
        } else if i >= p.top + ROWS {
            p.top = i + 1 - ROWS;
        }
        self.enhancements_page_rows();
    }

    fn enhancements_page_close(&mut self, page: ObjId, cancel: bool) {
        crate::video_settings::journal(if cancel { "Enhancements page left by Escape" } else { "Enhancements page closed" });
        self.improved.enhancements_page.page = None;
        if let Some(root) = self.propr(page, "myRoot").as_object() {
            let _ = self.call_named(root, "CloseMenu", vec![Value::Bool(cancel)]);
        }
    }

    /// After the page's Paint: the help box of the focused line and the scroll bar.
    fn enhancements_page_paint(&mut self, page: ObjId, c: ObjId) {
        let p = self.improved.enhancements_page.clone();
        let s = self.page_scale(page);
        let (rx, ry) = (self.propr(page, "fRatioX").as_float(), self.propr(page, "fRatioY").as_float());
        let Some(glass) = self.gui_local().map(|g| self.propr(g, "FondMenu").clone()) else { return };
        let help = self.added_text(Line::ALL[p.focus.min(Line::ALL.len() - 1)].help()).to_string();
        let box_px = [HELP[0] * rx, HELP[1] * s * ry, HELP[2] * rx, HELP[3] * s * ry];
        let style = self.prop(c, "Style");
        self.select_color(c, [255, 255, 255, 255]);
        self.set_prop(c, "Style", Value::Byte(1));
        self.set_prop(c, "bUseBorder", Value::Bool(true));
        self.select_draw_texture(page, c, box_px, glass.clone());
        self.set_prop(c, "bUseBorder", Value::Bool(false));
        let font = self.prop(c, "Font");
        let small = self.prop(c, "SmallFont");
        if !matches!(small, Value::Object(None) | Value::Void) {
            self.set_prop(c, "Font", small);
        }
        let margin = 8.0 * rx;
        let lines = self.enhancements_wrap(c, &help, box_px[2] - 2.0 * margin);
        let line_h = lines.first().map_or(0.0, |l| self.select_text_size(c, l).1);
        let total = line_h * lines.len() as f32;
        let mut y = box_px[1] + (box_px[3] - total) / 2.0;
        for l in &lines {
            self.select_draw_text(c, box_px[0] + margin, y, l, [0, 0, 0, 255]);
            y += line_h;
        }
        self.set_prop(c, "Font", font);
        self.select_color(c, [255, 255, 255, 255]);
        let n = Line::ALL.len();
        if n > ROWS {
            let top = (Y_ORG - 2) as f32 * s * ry;
            let height = ((ROWS as i32 - 1) * LINE_SPACE + 33) as f32 * s * ry;
            self.menu_scroll_bar(page, c, [SCROLL_X * rx, top, SCROLL_W * rx, height], p.top as f32 / n as f32, ROWS as f32 / n as f32, glass);
        }
        self.set_prop(c, "Style", style);
    }

    /// `text` cut into lines no wider than `room` pixels in the canvas's font, measured as DrawText
    /// draws them (with the canvas's letter spacing; TextSize leaves it out, and a line measured
    /// without it ran out of the box).
    fn enhancements_wrap(&mut self, c: ObjId, text: &str, room: f32) -> Vec<String> {
        let mut lines = Vec::new();
        let mut line = String::new();
        for word in text.split_whitespace() {
            let tried = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            let width = self.canvas_drawn_width(c, &tried);
            if !line.is_empty() && width > room {
                lines.push(std::mem::replace(&mut line, word.to_string()));
            } else {
                line = tried;
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_reads_and_writes_its_value() {
        for line in Line::ALL {
            let mut e = Enhancements::ORIGINAL;
            let v = match line {
                Line::FieldOfView => 110,
                Line::RenderScale => 150,
                Line::Antialiasing => 4,
                Line::Anisotropy => 8,
                Line::ShadowQuality => 1024,
                Line::HudSize => 75,
                _ => 1,
            };
            line.set(&mut e, v);
            assert_ne!(e, Enhancements::ORIGINAL, "{line:?} changes its value");
            assert_eq!(line.get(&e), v, "{line:?}");
            for other in Line::ALL.into_iter().filter(|&o| o != line) {
                assert_eq!(other.get(&e), other.get(&Enhancements::ORIGINAL), "{line:?} leaves {other:?}");
            }
        }
    }

    #[test]
    fn every_text_in_every_language() {
        for line in Line::ALL {
            let (long, short) = line.caption();
            for l in crate::added_text::LANGUAGES {
                for t in [long, short, line.help()] {
                    assert!(!crate::added_text::text(l, t).is_empty(), "{t:?} {l}");
                }
            }
        }
        assert_eq!(crate::added_text::text("int", Line::RainDrops.help()), "Raindrop effect in snowy levels, exclusive to the original Xbox version.");
    }
}
