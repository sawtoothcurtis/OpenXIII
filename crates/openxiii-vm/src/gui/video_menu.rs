//! Improved build only: the Video options page (XIIIMenuVideoClientWindow, PC) with OpenXIII's
//! lines.
//!
//! After the page's Created, lines like its Resolution line are added, and every line is laid
//! out with the page's own spacing formula (LineSpace = 29 + (370 - n * 29) / (n + 1), YOrg = 27
//! + LineSpace), which also places the focus highlight drawn by Paint. From the top: the page's
//! Brightness, Gamma and Contrast, then Graphics (Original, Enhanced, and Custom once it has been
//! made: enhancements.rs), Display (full screen, borderless, window; not on Android), the page's
//! Resolution (every mode of the monitor), V-sync (Off or On; it goes round, both arrows always
//! shown), Enhancements (a button that opens the Enhancements page, enhancements_page.rs) and the
//! page's Default.
//!
//! Original is the original PC game's look: full screen or a window, V-sync on or off, and the
//! 4:3 resolutions from 640 x 480 to 1600 x 1200 are its own. With Original chosen, a borderless
//! display or another resolution makes the page Custom, starting from Original's values; so does
//! changing a line of the Enhancements page, starting from the mode chosen then. Switching to
//! Original shows the original's display and resolution nearest to the ones on the lines (given
//! back if the page goes to Enhanced or Custom again without a change).
//!
//! Left / Right change a line (as the page does for Resolution); Enter writes the values to
//! [OpenXIII.Video] (video_settings.rs, enhancements.rs) and asks the display for the new mode
//! before the page's own Enter (SETRES with the chosen resolution, SaveConfig); Escape leaves
//! them. Default puts the sliders back (the page's own), and Graphics back to Original (from
//! Original) or Enhanced, V-sync on; Custom's values stay.

use crate::added_text::Text;
use crate::enhancements::{self as enh, Enhancements, GraphicsMode};
use crate::value::{ObjId, Value};
use crate::video_settings::{self as vs, FullscreenMode, VsyncMode};
use crate::{Result, Vm};

/// The page's new lines and what is chosen on them.
#[derive(Default, Clone, Debug)]
pub struct VideoMenu {
    pub page: Option<ObjId>,
    /// Display: FullscreenMode::ALL (None on Android).
    pub mode: Option<ObjId>,
    pub graphics: Option<ObjId>,
    /// V-sync: Off, On (Classic) (VsyncMode::ALL); it goes round, with both arrows shown.
    pub vsync: Option<ObjId>,
    pub res: Option<ObjId>,
    /// The button that opens the Enhancements page.
    pub enhancements: Option<ObjId>,
    /// Unapplied V-sync choices for Original and the improved modes while the page is open.
    vsync_choices: [Option<VsyncMode>; 2],
    /// Graphics as chosen on the page.
    pub graphics_mode: GraphicsMode,
    /// Custom's values as on the page (None: Custom not made yet).
    pub custom: Option<Enhancements>,
    /// Custom's values changed on the page: Enter writes them.
    pub custom_changed: bool,
    /// The Resolution line's list with Enhanced or Custom: every mode of the monitor.
    pub res_all: Vec<(u32, u32)>,
    /// The original's own sizes (the page's GetAvailableRes list: the monitor's 4:3 modes from
    /// 640 x 480 to 1600 x 1200), the start of the line's list with Original.
    pub res_original: Vec<(u32, u32)>,
    /// The page's own lines before Resolution (Brightness, Gamma, Contrast) and after it
    /// (Default), as Created made them.
    before: Vec<Option<ObjId>>,
    after: Vec<Option<ObjId>>,
    /// Display line on Borderless (not Original): the Resolution line greyed on the desktop's
    /// size, with its size and text colour from before, given back when the line leaves
    /// Borderless.
    res_kept: Option<((u32, u32), Value)>,
    /// Enter with the Display line on Borderless: the page's SETRES keeps the saved window and
    /// fullscreen sizes (a borderless window always covers the desktop).
    pub(crate) keep_sizes: bool,
    /// Indices of the Graphics, Display and Resolution lines last seen (a click on an arrow
    /// changes them without a key).
    seen: [i32; 3],
    /// Switched to Original: the Display line's index and the Resolution line's size it changed.
    clamped: (Option<i32>, Option<(u32, u32)>),
    /// The Enhancements page is open over this one.
    pub(crate) sub_open: bool,
    /// The page was opened from the in-game menu's Video line (pause_video.rs).
    pub(crate) from_pause: bool,
    /// The page is to be opened again (its root, from the in-game menu, frames to wait): Enter
    /// keeps the player on the Video page, made again at the menus' new size.
    pub(crate) reopen: Option<(ObjId, bool, u8)>,
    /// The menus' layout while this page is open: (wide display, menus scaled) as when it was
    /// shown (improved/graphics.rs, video_layout_hold).
    pub(crate) layout_hold: Option<(bool, bool)>,
    /// The settings as the page last showed or wrote them; another split-screen player's page
    /// may have written others since (video_pages_follow_settings).
    shown_settings: Option<ShownSettings>,
    /// The V-sync line's index when the page last showed the settings.
    shown_vsync: i32,
}

/// Graphics, Custom's values and the V-sync of Original and of the improved modes, as written.
type ShownSettings = (GraphicsMode, Option<Enhancements>, [VsyncMode; 2]);

/// The page's spacing (XIIIMenuVideoClientWindow.Created): (LineSpace, YOrg) for `n` lines.
pub fn line_layout(n: i32) -> (i32, i32) {
    let line_space = 29 + (370 - n * 29) / (n + 1);
    (line_space, 27 + line_space)
}

/// The Display line is offered (not on Android: the screen is the window).
pub const MODE_LINE: bool = !cfg!(target_os = "android");

/// Text of each choice of a line.
pub fn mode_label(m: FullscreenMode) -> Text {
    match m {
        FullscreenMode::Windowed => Text::VideoWindowed,
        FullscreenMode::Borderless => Text::VideoBorderless,
        FullscreenMode::Exclusive => Text::VideoExclusive,
    }
}

pub fn graphics_label(m: GraphicsMode) -> Text {
    match m {
        GraphicsMode::Original => Text::VideoGraphicsOriginal,
        GraphicsMode::Enhanced => Text::VideoGraphicsEnhanced,
        GraphicsMode::Custom => Text::VideoGraphicsCustom,
    }
}

/// "100%", "4x"; 1 sample (or no anisotropy) is "Off".
pub(crate) fn factor_label(v: u32, off: &str) -> String {
    if v <= 1 {
        off.to_string()
    } else {
        format!("{v}x")
    }
}

/// Text of a shadow quality choice (side of the shadow targets, 0: Auto; 256 the original's).
pub fn shadow_label(v: u32) -> Text {
    match v {
        256 => Text::VideoOriginalValue,
        1024 => Text::VideoShadowsHigh,
        2048 => Text::VideoShadowsVeryHigh,
        _ => Text::VideoShadowsAuto,
    }
}

/// Free space kept on each side of a line's caption (page units across).
const CAPTION_MARGIN: f32 = 4.0;

/// Text colour of a greyed line (as the Co-op page's greyed settings).
pub(crate) const GREYED_TEXT: [u8; 4] = [120, 120, 120, 255];

/// The Enhancements button: centred on the page's Default button (408, width 100).
const BUTTON_X: f32 = 358.0;
const BUTTON_W: f32 = 200.0;

impl Vm {
    /// Hook of XIIIMenuVideoClientWindow.Created, Paint, ShowWindow and InternalOnKeyEvent and of
    /// its lines' BeforePaint (Vm::call): the result when handled here, otherwise the arguments
    /// back. The Enhancements page is the same class (enhancements_page.rs).
    #[allow(clippy::type_complexity)]
    pub(crate) fn video_menu_call(
        &mut self,
        f: usize,
        this: ObjId,
        args: Vec<Option<Value>>,
    ) -> std::result::Result<Result<(Value, Vec<Option<Value>>)>, Vec<Option<Value>>> {
        // Split screen: the pages of the player whose page this is.
        if !self.improved.video_pages_set_aside.is_empty() {
            self.video_pages_bring(this);
        }
        let d = &self.functions[f];
        // A line's caption: the short form when the full one does not fit.
        if d.name == "BeforePaint" {
            if let Some((long, short)) = self.video_line_caption(this) {
                return Ok(self.video_menu_caption(f, this, args, long, short));
            }
        }
        if d.state.is_some() || !self.classes[d.owner].name.eq_ignore_ascii_case("XIIIMenuVideoClientWindow") {
            return Err(args);
        }
        let args = match self.enhancements_page_call(f, this, args) {
            Ok(r) => return Ok(r),
            Err(args) => args,
        };
        match self.functions[f].name.as_str() {
            "Created" => {
                self.video_pages_set_aside_for(this);
                let r = self.call_inner(f, this, args);
                if r.is_ok() {
                    self.video_menu_created(this);
                }
                Ok(r)
            }
            // A click on an arrow changes a line's Index without a key: the page follows it
            // before it is drawn.
            "Paint" if self.improved.video_menu.page == Some(this) => {
                // Back from the Enhancements page without a ShowWindow.
                if self.improved.video_menu.sub_open && self.improved.enhancements_page.page.is_none() {
                    self.improved.video_menu.sub_open = false;
                }
                self.video_menu_sync();
                Err(args)
            }
            "ShowWindow" if self.improved.video_menu.page == Some(this) => {
                if self.improved.video_menu.sub_open {
                    // Back from the Enhancements page: the page's own ShowWindow would put its
                    // sliders back to their values when it was made.
                    self.improved.video_menu.sub_open = false;
                    let kept = self.video_menu_keep_sliders(this);
                    let r = self.call_inner(f, this, args);
                    self.video_menu_restore_sliders(this, kept);
                    return Ok(r);
                }
                let r = self.call_inner(f, this, args);
                self.video_menu_show();
                Ok(r)
            }
            "InternalOnKeyEvent" if self.improved.video_menu.page == Some(this) => {
                let byte = |i: usize| args.get(i).cloned().flatten().map_or(0, |v| v.as_int());
                let (key, state) = (byte(0), byte(1));
                if state != 1 && state != 2 {
                    return Ok(self.call_inner(f, this, args));
                }
                let focused = self.propr(this, "FocusedControl").as_object();
                let default_button = self.propr(this, "DefaultButton").as_object();
                // Enter sent by a click on the help bar's Accept is always Accept, whatever line
                // the mouse left the focus on (the page's own Enter on Default would put the
                // defaults back instead, and on Enhancements open its page again).
                let from_bar = key == 0x0D && self.improved.help_bar.pressed.is_some();
                let focused = focused.filter(|_| !from_bar);
                if matches!(key, 0x0D | 0x01) && focused.is_some() && focused == default_button {
                    let r = self.call_inner(f, this, args);
                    self.video_menu_defaults();
                    return Ok(r);
                }
                if matches!(key, 0x0D | 0x01) && focused.is_some() && focused == self.improved.video_menu.enhancements {
                    self.video_menu_open_enhancements(this);
                    return Ok(Ok((Value::Bool(true), self.key_event_outs(f, &args))));
                }
                if key == 0x0D {
                    self.video_menu_apply();
                    // From the help bar with the focus on Default: the page's own Enter must
                    // accept, not put the defaults back.
                    let held = if from_bar { self.propr(this, "FocusedControl").as_object().filter(|c| Some(*c) == default_button) } else { None };
                    if held.is_some() {
                        self.set_prop(this, "FocusedControl", Value::Object(self.improved.video_menu.graphics));
                    }
                    // Not in the original, whose Enter goes back to the Options page: the player
                    // stays on the Video page, made again once the page's own Enter has closed
                    // it (at the menus' new size; after the new display mode or resolution, if
                    // one was asked).
                    let root = self.propr(this, "myRoot").as_object();
                    let from_pause = self.improved.video_menu.from_pause;
                    // Lockstep co-op: the size the page's SETRES asks for, which the page made
                    // again at once shows until that player's window has it (video_page_window).
                    let chosen = self.video_menu_res_shown().filter(|_| self.lockstep.is_some() && self.improved.video_menu.res_kept.is_none());
                    let r = self.call_inner(f, this, args);
                    if let Some((w, h)) = chosen.filter(|_| r.is_ok()) {
                        self.video_page_window_asked((w as i32, h as i32));
                    }
                    self.improved.video_menu.keep_sizes = false;
                    let closed = self.gui_local().and_then(|c| self.propr(c, "ActivePage").as_object()) != Some(this);
                    if let Some(root) = root.filter(|_| closed && r.is_ok()) {
                        // Lockstep co-op: at once, at this step on every machine (only the page's
                        // player's own machine has a display change waiting).
                        let display_change = self.pending_resize.is_some() || self.pending_display_mode.is_some();
                        let wait = if display_change && self.lockstep.is_none() { 3 } else { 0 };
                        self.improved.video_menu.reopen = Some((root, from_pause, wait));
                        self.video_page_reopen_step();
                    }
                    return Ok(r);
                }
                if matches!(key, 0x25 | 0x27) {
                    let m = self.improved.video_menu.clone();
                    if let Some(c) = focused.filter(|&c| [m.mode, m.vsync, m.graphics].contains(&Some(c))) {
                        let n = self.combo_items(c).len() as i32;
                        let i = self.propr(c, "Index").as_int() + if key == 0x25 { -1 } else { 1 };
                        // Not in the original: the V-sync line goes round (Off after On).
                        let i = if Some(c) == m.vsync && n > 0 { i.rem_euclid(n) } else { i.clamp(0, (n - 1).max(0)) };
                        self.combo_select(c, i);
                        self.video_menu_sync();
                        return Ok(Ok((Value::Bool(true), self.key_event_outs(f, &args))));
                    }
                    // The page's own Resolution line, then what its new value means.
                    let r = self.call_inner(f, this, args);
                    self.video_menu_sync();
                    return Ok(r);
                }
                Ok(self.call_inner(f, this, args))
            }
            _ => Err(args),
        }
    }

    /// Local split screen: each player has their own in-game menus, so two Video pages (and two
    /// Enhancements pages) can be open at once. The pages called are those of one player; the
    /// others' are kept aside (video_pages_set_aside) and brought back when one of their pages
    /// or lines is called. Without it, the second player's Video page took the first's place:
    /// the first's lines lost their handling (no Enhancements page, an Enter that only went back
    /// to the in-game menu).
    pub(crate) fn video_pages_bring(&mut self, this: ObjId) {
        let owns = |m: &VideoMenu, e: &crate::enhancements_page::EnhPage| {
            [m.page, m.vsync, m.graphics, m.mode, m.res, m.enhancements, e.page].contains(&Some(this)) || e.rows.contains(&this)
        };
        if owns(&self.improved.video_menu, &self.improved.enhancements_page) {
            return;
        }
        let Some(i) = self.improved.video_pages_set_aside.iter().position(|(m, e)| owns(m, e)) else { return };
        let (m, e) = self.improved.video_pages_set_aside.remove(i);
        let current = (std::mem::replace(&mut self.improved.video_menu, m), std::mem::replace(&mut self.improved.enhancements_page, e));
        if current.0.page.is_some_and(|p| self.alive(p)) {
            self.improved.video_pages_set_aside.push(current);
        }
        self.video_pages_follow_settings();
    }

    /// The settings written now (what a page shows when it is shown).
    fn video_settings_now(&mut self) -> ShownSettings {
        (self.graphics_mode(), self.custom_enhancements(), [self.profile_vsync(false), self.profile_vsync(true)])
    }

    /// The Graphics line (or Custom's values) was changed on this page and not written yet.
    pub(crate) fn video_menu_graphics_changed(&self) -> bool {
        let m = &self.improved.video_menu;
        m.custom_changed || m.shown_settings.as_ref().is_none_or(|s| s.0 != m.graphics_mode)
    }

    /// Local split screen: the settings this page shows taken again where another player's page
    /// wrote new ones since, on every line this player has not changed (Graphics, V-sync and the
    /// Enhancements page's lines); what this player changed stays. With two pages open, each kept
    /// the settings of the moment it was shown, and its Enter wrote them back over the other
    /// player's (anisotropic filtering turned off by one player came back on when the other one
    /// accepted their own page).
    fn video_pages_follow_settings(&mut self) {
        let Some(shown) = self.improved.video_menu.shown_settings else { return };
        let now = self.video_settings_now();
        if now == shown {
            return;
        }
        let m = self.improved.video_menu.clone();
        let vsync_kept = m.vsync.is_some_and(|c| self.propr(c, "Index").as_int() == m.shown_vsync);
        if !self.video_menu_graphics_changed() {
            self.improved.video_menu.custom = now.1;
            self.video_menu_set_graphics(now.0, false, false);
        }
        if let (Some(c), true) = (m.vsync, vsync_kept) {
            self.improved.video_menu.vsync_choices = [None; 2];
            let mode = now.2[usize::from(self.improved.video_menu.graphics_mode.improved())];
            self.combo_select(c, mode.index() as i32);
        }
        // The Enhancements page: its lines this player has not changed show the new values.
        if self.improved.enhancements_page.page.is_some_and(|p| self.alive(p)) {
            let current = self.video_menu_enhancements_shown();
            self.enhancements_page_follow_values(current);
        }
        self.video_menu_shown_now();
    }

    /// The settings as written now are the ones the page shows.
    fn video_menu_shown_now(&mut self) {
        let now = self.video_settings_now();
        let vsync = self.combo_index(self.improved.video_menu.vsync);
        let m = &mut self.improved.video_menu;
        m.shown_settings = Some(now);
        m.shown_vsync = vsync;
    }

    /// A Video page `page` is being made: the pages open for another player are set aside
    /// (their state kept); the same player's earlier page (made again after Enter) is replaced.
    fn video_pages_set_aside_for(&mut self, page: ObjId) {
        let mut aside = std::mem::take(&mut self.improved.video_pages_set_aside);
        aside.retain(|(m, _)| m.page.is_some_and(|p| p != page && self.alive(p)));
        self.improved.video_pages_set_aside = aside;
        let Some(old) = self.improved.video_menu.page.filter(|&p| p != page && self.alive(p)) else { return };
        let root = |vm: &Self, p: ObjId| vm.propr(p, "myRoot").as_object();
        let (a, b) = (root(self, old), root(self, page));
        if a.is_none() || a == b || !self.local_split() {
            return;
        }
        let current = (std::mem::take(&mut self.improved.video_menu), std::mem::take(&mut self.improved.enhancements_page));
        self.improved.video_pages_set_aside.push(current);
    }

    /// The Video pages set aside that wait to be made again after their Enter
    /// ([`VideoMenu::reopen`]), each frame.
    pub(crate) fn video_pages_reopen_set_aside(&mut self) {
        while let Some(i) = self.improved.video_pages_set_aside.iter().position(|(m, _)| m.reopen.is_some()) {
            let (m, e) = self.improved.video_pages_set_aside.remove(i);
            let current = (std::mem::replace(&mut self.improved.video_menu, m), std::mem::replace(&mut self.improved.enhancements_page, e));
            self.video_page_reopen_step();
            // The current pages back to the fore, the stepped ones aside (still waiting, or made).
            let stepped = (std::mem::replace(&mut self.improved.video_menu, current.0), std::mem::replace(&mut self.improved.enhancements_page, current.1));
            let waits = stepped.0.reopen.is_some();
            self.improved.video_pages_set_aside.push(stepped);
            if waits {
                break;
            }
        }
    }

    /// A line whose caption may need its short form: (full, short).
    fn video_line_caption(&self, c: ObjId) -> Option<(Text, Text)> {
        if self.improved.video_menu.page.is_some() && self.improved.video_menu.vsync == Some(c) {
            return Some((Text::VideoVsync, Text::VideoVsyncShort));
        }
        self.enhancements_line_caption(c)
    }

    /// XIIIComboControl.BeforePaint of a line: the full caption, or its short form when the full
    /// one is wider than the caption's box (XIIIComboControl.Paint draws it with the canvas's
    /// SmallFont, PoliceF16, centred in FirstBoxWidth - 32 * fSplitX, its arrow beyond), with a
    /// margin so that it does not touch the box's edge or the arrow.
    fn video_menu_caption(&mut self, f: usize, combo: ObjId, args: Vec<Option<Value>>, long: Text, short: Text) -> Result<(Value, Vec<Option<Value>>)> {
        let full = self.added_text(long).to_string();
        self.set_prop(combo, "Text", Value::Str(full.clone()));
        let r = self.call_inner(f, combo, args.clone());
        let Some(c) = args.first().cloned().flatten().and_then(|v| v.as_object()) else { return r };
        let split = self.propr(combo, "fSplitX").as_float();
        let room = self.propr(combo, "FirstBoxWidth").as_float() - (32.0 + 2.0 * CAPTION_MARGIN) * split;
        let font = self.prop(c, "Font");
        let small = self.prop(c, "SmallFont");
        self.set_prop(c, "Font", small);
        let mut a = [Value::Str(full.into()), Value::Float(0.0), Value::Float(0.0)];
        self.canvas_native("TextSize", c, &mut a, &[true; 3]);
        self.set_prop(c, "Font", font);
        if a[1].as_float() <= room {
            return r;
        }
        let short = self.added_text(short).to_string();
        self.set_prop(combo, "Text", Value::Str(short));
        self.call_inner(f, combo, args)
    }

    /// Index `i` of combo box `c` selected (XIIIComboControl.SetSelectedIndex: arrows too).
    pub(crate) fn combo_select(&mut self, c: ObjId, i: i32) {
        let _ = self.call_named(c, "SetSelectedIndex", vec![Value::Int(i)]);
        // The V-sync line goes round: both arrows stay (SetSelectedIndex hides one at each end).
        if Some(c) == self.improved.video_menu.vsync {
            self.set_prop(c, "bShowLeftArrow", Value::Bool(true));
            self.set_prop(c, "bShowRightArrow", Value::Bool(true));
        }
    }

    /// A combo box like the page's Resolution line (308, width 300, height 29), with `items`.
    pub(crate) fn video_combo(&mut self, page: ObjId, label: Text, items: Vec<String>) -> Option<ObjId> {
        let class = self.class("XIIIComboControl")?;
        let scale = self.page_scale(page);
        let args = vec![Value::Class(Some(class)), Value::Float(308.0), Value::Float(0.0), Value::Float(300.0), Value::Float(29.0 * scale)];
        let c = self.call_named(page, "CreateControl", args).ok()?.as_object()?;
        self.set_prop(c, "Items", Value::Array(items.into_iter().map(Value::Str).collect()));
        self.set_prop(c, "Text", Value::Str(self.added_text(label).to_string()));
        self.set_prop(c, "bArrows", Value::Bool(true));
        Some(c)
    }

    /// A button like the page's Default (height 29, its border).
    fn video_button(&mut self, page: ObjId, label: Text, x: f32, w: f32) -> Option<ObjId> {
        let class = self.class("XIIIButton")?;
        let args = vec![Value::Class(Some(class)), Value::Float(x), Value::Float(0.0), Value::Float(w), Value::Float(29.0)];
        let b = self.call_named(page, "CreateControl", args).ok()?.as_object()?;
        self.set_prop(b, "Text", Value::Str(self.added_text(label).to_string()));
        self.set_prop(b, "bUseBorder", Value::Bool(true));
        Some(b)
    }

    /// After Created (PC page, with its Resolution line): the new lines, then all lines laid out.
    fn video_menu_created(&mut self, page: ObjId) {
        self.improved.video_menu = VideoMenu::default();
        let Some(res) = self.propr(page, "ResCombo").as_object() else { return };
        // Resolution: every mode of the monitor instead of GetAvailableRes's 4:3 list, in every
        // mode (an empty list, without modes, keeps the page's own). The window's own size is in
        // the list even when the monitor has no such mode.
        let (w, h) = self.window_size_x_y();
        let mut res_all = vs::resolutions_with_current(self.menu_resolutions(), (w.max(0) as u32, h.max(0) as u32));
        let page_list: Vec<(u32, u32)> = self.combo_items(res).iter().filter_map(|s| parse_res(s)).collect();
        if res_all.is_empty() {
            res_all = page_list.clone();
        }
        // Original: the page's own list, as the original game and earlier versions show it.
        let mut res_original: Vec<(u32, u32)> = page_list.into_iter().filter(|&(w, h)| enh::original_resolution(w, h)).collect();
        if res_original.is_empty() {
            res_original = res_all.iter().copied().filter(|&(w, h)| enh::original_resolution(w, h)).collect();
        }
        let graphics = self.video_combo(page, Text::VideoGraphics, Vec::new());
        let mode = if MODE_LINE {
            let items = FullscreenMode::ALL.iter().map(|&m| self.added_text(mode_label(m)).to_string()).collect();
            self.video_combo(page, Text::VideoDisplayMode, items)
        } else {
            None
        };
        let vsync_items = VsyncMode::ALL.map(|m| self.added_text(vsync_label(m)).to_string()).to_vec();
        let vsync = self.video_combo(page, Text::VideoVsync, vsync_items);
        let enhancements = self.video_button(page, Text::VideoEnhancements, BUTTON_X, BUTTON_W);
        self.improved.video_menu = VideoMenu { page: Some(page), mode, graphics, vsync, res: Some(res), enhancements, res_all, res_original, ..VideoMenu::default() };
        // The layout of the menus this page is being made in.
        self.improved.video_menu.layout_hold = None;
        let old: Vec<Option<ObjId>> = self.controls(page);
        let at = old.iter().position(|&c| c == Some(res)).unwrap_or(old.len());
        self.improved.video_menu.before = old[..at].to_vec();
        self.improved.video_menu.after = old.get(at + 1..).unwrap_or(&[]).to_vec();
        self.video_menu_layout();
        self.video_menu_show();
        crate::video_settings::journal(&format!(
            "Video page made: window {w}x{h}, {} resolutions ({} original), shown {:?}, other player's: {}",
            self.improved.video_menu.res_all.len(),
            self.improved.video_menu.res_original.len(),
            self.video_menu_res_shown(),
            self.video_page_machine().is_some()
        ));
    }

    /// The page's lines, laid out: Brightness, Gamma, Contrast, Graphics, Display, Resolution,
    /// V-sync, Enhancements, Default.
    fn video_menu_layout(&mut self) {
        let m = self.improved.video_menu.clone();
        let (Some(page), Some(res)) = (m.page, m.res) else { return };
        let mut lines: Vec<Option<ObjId>> = m.before.clone();
        lines.extend([m.graphics, m.mode].into_iter().flatten().map(Some));
        lines.push(Some(res));
        lines.extend([m.vsync, m.enhancements].into_iter().flatten().map(Some));
        lines.extend(m.after.iter().copied());
        let (line_space, y_org) = line_layout(lines.len() as i32);
        self.set_prop(page, "LineSpace", Value::Int(line_space));
        self.set_prop(page, "YOrg", Value::Int(y_org));
        let s = self.page_scale(page);
        for c in lines.iter().flatten() {
            self.set_prop(*c, "bVisible", Value::Bool(true));
            self.set_prop(*c, "bNeverFocus", Value::Bool(false));
        }
        for (i, c) in lines.iter().enumerate() {
            if let Some(c) = *c {
                self.set_prop(c, "WinTop", Value::Float((y_org + line_space * i as i32) as f32 * s / 480.0));
            }
        }
        self.set_prop(page, "Controls", Value::Array(lines.into_iter().map(Value::Object).collect()));
    }

    /// The lines show the current values (ShowWindow, and after Created).
    fn video_menu_show(&mut self) {
        self.video_layout_hold_begin();
        let m = self.improved.video_menu.clone();
        let mode = self.graphics_mode();
        let custom = self.custom_enhancements();
        let vm = &mut self.improved.video_menu;
        vm.graphics_mode = mode;
        vm.custom = custom;
        vm.custom_changed = false;
        vm.vsync_choices = [None; 2];
        vm.clamped = (None, None);
        vm.sub_open = false;
        if let Some((_, color)) = vm.res_kept.take() {
            if let Some(res) = m.res {
                self.video_menu_grey(res, Some(color));
            }
        }
        self.video_menu_graphics_items();
        if let Some(c) = m.mode {
            let cur = self.menu_fullscreen_mode();
            let i = FullscreenMode::ALL.iter().position(|&x| x == cur).unwrap_or(0);
            self.combo_select(c, i as i32);
        }
        if let Some(c) = m.vsync {
            let v = self.profile_vsync(mode.improved());
            self.combo_select(c, v.index() as i32);
        }
        let (w, h) = self.window_size_x_y();
        self.video_menu_res_list((w.max(0) as u32, h.max(0) as u32));
        // Original with a Borderless key runs exclusive fullscreen: the line shows it.
        if mode == GraphicsMode::Original {
            self.video_menu_clamp();
        }
        self.video_menu_res_borderless();
        self.video_menu_seen();
        self.video_menu_shown_now();
    }

    /// The Graphics line's choices (Custom once made) and its selection.
    fn video_menu_graphics_items(&mut self) {
        let m = self.improved.video_menu.clone();
        let Some(c) = m.graphics else { return };
        let modes: Vec<GraphicsMode> = GraphicsMode::ALL.into_iter().filter(|&g| g != GraphicsMode::Custom || m.custom.is_some()).collect();
        let items = modes.iter().map(|&g| Value::Str(self.added_text(graphics_label(g)).to_string())).collect();
        self.set_prop(c, "Items", Value::Array(items));
        let i = modes.iter().position(|&g| g == m.graphics_mode).unwrap_or(0);
        self.combo_select(c, i as i32);
    }

    fn video_menu_graphics_shown(&self) -> GraphicsMode {
        let m = &self.improved.video_menu;
        m.graphics.and_then(|c| GraphicsMode::ALL.get(self.propr(c, "Index").as_int().max(0) as usize).copied()).unwrap_or(m.graphics_mode)
    }

    fn combo_index(&self, c: Option<ObjId>) -> i32 {
        c.map_or(-1, |c| self.propr(c, "Index").as_int())
    }

    fn video_menu_seen(&mut self) {
        let m = self.improved.video_menu.clone();
        self.improved.video_menu.seen = [self.combo_index(m.graphics), self.combo_index(m.mode), self.combo_index(m.res)];
    }

    /// Items of a combo box.
    pub(crate) fn combo_items(&self, c: ObjId) -> Vec<String> {
        match self.prop(c, "Items") {
            Value::Array(a) => a.iter().filter_map(|v| if let Value::Str(s) = v { Some(s.to_string()) } else { None }).collect(),
            _ => Vec::new(),
        }
    }

    /// The Resolution line's value on the page.
    fn video_menu_res_shown(&self) -> Option<(u32, u32)> {
        let res = self.improved.video_menu.res?;
        self.combo_items(res).get(self.propr(res, "Index").as_int().max(0) as usize).and_then(|s| parse_res(s))
    }

    /// A line changed (key or click): what it means for the others.
    fn video_menu_sync(&mut self) {
        let m = self.improved.video_menu.clone();
        let now = [self.combo_index(m.graphics), self.combo_index(m.mode), self.combo_index(m.res)];
        if now[0] != m.seen[0] {
            let to = self.video_menu_graphics_shown();
            self.video_menu_set_graphics(to, true, false);
        }
        if now[1] != m.seen[1] {
            self.improved.video_menu.clamped.0 = None;
            if self.improved.video_menu.graphics_mode == GraphicsMode::Original && self.video_menu_mode_shown() == Some(FullscreenMode::Borderless) {
                self.video_menu_custom_from_current();
            }
        }
        if now[2] != m.seen[2] && self.improved.video_menu.res_kept.is_none() {
            self.improved.video_menu.clamped.1 = None;
            let original = self.video_menu_res_shown().map_or(true, |(w, h)| enh::original_resolution(w, h));
            if self.improved.video_menu.graphics_mode == GraphicsMode::Original && !original {
                self.video_menu_custom_from_current();
            }
        }
        self.video_menu_res_borderless();
        self.video_menu_seen();
    }

    /// Graphics `to` chosen on the page: V-sync shows that mode's preference, Original shows the
    /// original's display and resolution, and another mode gives back the ones Original changed
    /// (`restore`). Nothing is applied before Enter, unless `apply` (the Enhancements page's own
    /// Enter).
    fn video_menu_set_graphics(&mut self, to: GraphicsMode, restore: bool, apply: bool) {
        let m = self.improved.video_menu.clone();
        let from = m.graphics_mode;
        if let Some(c) = m.vsync {
            let shown = VsyncMode::from_index(self.propr(c, "Index").as_int());
            self.improved.video_menu.vsync_choices[usize::from(from.improved())] = (shown != self.profile_vsync(from.improved())).then_some(shown);
            let mode = self.improved.video_menu.vsync_choices[usize::from(to.improved())].unwrap_or_else(|| self.profile_vsync(to.improved()));
            self.combo_select(c, mode.index() as i32);
        }
        // The Resolution line's own choice (not the desktop's size it shows while greyed).
        self.video_menu_res_ungrey();
        let shown = self.video_menu_res_shown();
        self.improved.video_menu.graphics_mode = to;
        // The list of the mode, on the same size (or the nearest).
        if let Some(size) = shown {
            self.video_menu_res_list(size);
        }
        if to == GraphicsMode::Original {
            self.video_menu_clamp();
        } else if from == GraphicsMode::Original {
            let clamped = std::mem::take(&mut self.improved.video_menu.clamped);
            if restore {
                if let (Some(c), Some(i)) = (m.mode, clamped.0) {
                    self.combo_select(c, i);
                }
                if let Some(size) = clamped.1 {
                    self.video_menu_res_list(size);
                }
            }
        }
        self.video_menu_graphics_items();
        self.video_menu_res_borderless();
        self.video_menu_seen();
        if apply {
            self.video_menu_apply_graphics();
        }
    }

    /// The Display and Resolution lines on Original's values (exclusive fullscreen, one of the
    /// original's sizes), what was changed kept in `clamped`.
    fn video_menu_clamp(&mut self) {
        let m = self.improved.video_menu.clone();
        if let Some(c) = m.mode.filter(|_| self.video_menu_mode_shown() == Some(FullscreenMode::Borderless)) {
            self.improved.video_menu.clamped.0 = Some(self.propr(c, "Index").as_int());
            let i = FullscreenMode::ALL.iter().position(|&x| x == FullscreenMode::Exclusive).unwrap_or(0);
            self.combo_select(c, i as i32);
        }
        if let Some((w, h)) = self.video_menu_res_shown() {
            if !enh::original_resolution(w, h) {
                if let Some(j) = vs::nearest_resolution(&m.res_original, (w, h)) {
                    self.improved.video_menu.clamped.1 = Some((w, h));
                    self.video_menu_res_list(m.res_original[j]);
                }
            }
        }
    }

    /// The Resolution line's list for Graphics as chosen: with Original, the original's sizes
    /// (640 x 480 up to 1600 x 1200, the page's own list) then the monitor's larger ones, which
    /// make the page Custom; with Enhanced or Custom, every mode of the monitor. Earlier
    /// versions' Original list had no size between the original's: the monitor's 720 x 480 next
    /// to 640 x 480 made the page Custom at the first step.
    pub(crate) fn video_menu_res_choices(&self, mode: GraphicsMode) -> Vec<(u32, u32)> {
        let m = &self.improved.video_menu;
        if mode != GraphicsMode::Original || m.res_original.is_empty() {
            return m.res_all.clone();
        }
        let mut list = m.res_original.clone();
        list.extend(m.res_all.iter().copied().filter(|&r| above_original(r)));
        list
    }

    /// The Resolution line shows the list of Graphics as chosen, on `size` (or the nearest).
    fn video_menu_res_list(&mut self, size: (u32, u32)) {
        let m = self.improved.video_menu.clone();
        let Some(res) = m.res else { return };
        let list = self.video_menu_res_choices(m.graphics_mode);
        if list.is_empty() {
            return;
        }
        let i = vs::nearest_resolution(&list, size).unwrap_or(0) as i32;
        let items = list.iter().map(|(w, h)| Value::Str(format!("{w}x{h}"))).collect();
        self.set_prop(res, "Items", Value::Array(items));
        self.combo_select(res, i);
        if let Some(page) = m.page {
            self.set_prop(page, "OnRes", Value::Int(i));
        }
    }

    /// The Resolution line given back its choice and colour if it was greyed on the desktop's
    /// size (Borderless).
    fn video_menu_res_ungrey(&mut self) {
        let m = self.improved.video_menu.clone();
        let (Some(res), Some((size, color))) = (m.res, m.res_kept) else { return };
        self.improved.video_menu.res_kept = None;
        self.video_menu_grey(res, Some(color));
        self.video_menu_res_list(size);
    }

    /// A setting the original does not have chosen on the page: Custom, starting from the mode
    /// chosen (Custom's own values when it is Custom already).
    fn video_menu_custom_from_current(&mut self) {
        let m = self.improved.video_menu.clone();
        if m.graphics_mode == GraphicsMode::Custom {
            return;
        }
        self.improved.video_menu.custom = Some(Enhancements::of_mode(m.graphics_mode, None));
        self.improved.video_menu.custom_changed = true;
        self.improved.video_menu.clamped = (None, None);
        self.video_menu_set_graphics(GraphicsMode::Custom, false, false);
    }

    /// The values the Enhancements page shows for the mode chosen.
    pub(crate) fn video_menu_enhancements_shown(&self) -> Enhancements {
        let m = &self.improved.video_menu;
        Enhancements::of_mode(m.graphics_mode, m.custom)
    }

    /// The Enhancements page accepted (its Enter) with `values`: if they differ from the mode's,
    /// they are Custom's, the page is Custom, and Graphics is applied and written at once.
    pub(crate) fn video_menu_enhancements_accepted(&mut self, values: Enhancements, changed: bool) {
        if !changed {
            return;
        }
        self.improved.video_menu.custom = Some(values);
        self.improved.video_menu.custom_changed = true;
        self.improved.video_menu.clamped = (None, None);
        self.video_menu_set_graphics(GraphicsMode::Custom, false, true);
    }

    /// The menus' size or shape accepted on the Enhancements page differs from the one the pages
    /// were opened with: both pages are closed, and made again with it at once, the Enhancements
    /// page back on the same line (`top`, `focus`). False when nothing had to change.
    pub(crate) fn video_pages_rebuild(&mut self, sub: ObjId, top: usize, focus: usize) -> bool {
        let m = self.improved.video_menu.clone();
        let wanted = (self.graphics_mode().improved(), self.graphics_enhancements().menus_scaled);
        let (Some(page), Some(held)) = (m.page, m.layout_hold) else { return false };
        if held == wanted {
            return false;
        }
        let Some(root) = self.propr(page, "myRoot").as_object() else { return false };
        self.improved.enhancements_page.page = None;
        let _ = sub;
        let _ = self.call_named(root, "CloseMenu", vec![Value::Bool(true)]);
        let _ = self.call_named(root, "CloseMenu", vec![Value::Bool(true)]);
        self.improved.video_menu.reopen = Some((root, m.from_pause, 0));
        self.video_page_reopen_step();
        // The Enhancements page again over the new Video page.
        if let Some(page) = self.improved.video_menu.page.filter(|&p| p != page) {
            let values = self.video_menu_enhancements_shown();
            if self.open_enhancements_page(page, values) {
                self.improved.video_menu.sub_open = true;
                self.enhancements_page_place(top, focus);
            }
        }
        true
    }

    /// The Video page asked again ([`VideoMenu::reopen`]) is opened once its wait is over (each
    /// frame, Vm::refresh_graphics): the menus first take their new layout.
    pub(crate) fn video_page_reopen_step(&mut self) {
        let Some((root, from_pause, wait)) = self.improved.video_menu.reopen else { return };
        if wait > 0 {
            self.improved.video_menu.reopen = Some((root, from_pause, wait - 1));
            return;
        }
        self.improved.video_menu.reopen = None;
        if self.objects.get(root).is_none_or(|o| o.is_none()) {
            return;
        }
        self.improved.video_menu.layout_hold = None;
        self.refresh_graphics();
        self.pause_video_open_page(root, from_pause);
    }

    /// The page is the other machine's player's (lockstep co-op: made here too, as every
    /// player's menus are): its choices change that machine's display, not this one's.
    pub(crate) fn video_page_foreign(&mut self) -> bool {
        self.improved.video_menu.page.and_then(|p| self.page_owner(p)).is_some_and(|pc| self.lockstep_foreign(pc))
    }

    /// Graphics as chosen on the page applied and written (the Enhancements page's Enter), with
    /// the display mode it asks for (Original has no borderless mode).
    fn video_menu_apply_graphics(&mut self) {
        if self.video_page_foreign() {
            // What that player's machine writes, known here at the same step.
            let m = self.improved.video_menu.clone();
            self.video_page_machine_written(m.graphics_mode, m.custom.filter(|_| m.custom_changed), None, [None; 2]);
            self.improved.video_menu.custom_changed = false;
            let written = self.video_settings_now();
            self.improved.video_menu.shown_settings = Some(written);
            return;
        }
        let m = self.improved.video_menu.clone();
        let was = self.current_fullscreen_mode();
        self.set_graphics_mode(m.graphics_mode, m.custom.filter(|_| m.custom_changed));
        if let Some(c) = self.config.as_mut() {
            c.flush();
        }
        self.improved.video_menu.custom_changed = false;
        // Graphics and Custom as written are the page's (its V-sync line waits for its Enter).
        let written = self.video_settings_now();
        self.improved.video_menu.shown_settings = Some(written);
        let now = self.current_fullscreen_mode();
        if now != was {
            self.pending_display_mode = Some(now);
        }
    }

    /// The Display line's value on the page (None without the line).
    fn video_menu_mode_shown(&self) -> Option<FullscreenMode> {
        let c = self.improved.video_menu.mode?;
        FullscreenMode::ALL.get(self.propr(c, "Index").as_int().max(0) as usize).copied()
    }

    /// Enhanced or Custom with the Display line on Borderless: the Resolution line is greyed (a
    /// borderless window covers the desktop, whatever the size) and shows the desktop's size;
    /// another mode gives the line and its choice back.
    fn video_menu_res_borderless(&mut self) {
        let m = self.improved.video_menu.clone();
        let Some(res) = m.res else { return };
        let borderless = m.graphics_mode.improved() && self.video_menu_mode_shown() == Some(FullscreenMode::Borderless);
        match (borderless, m.res_kept) {
            (true, None) => {
                let desktop = self.screen_native.unwrap_or_else(|| {
                    let (w, h) = self.window_size_x_y();
                    (w.max(0) as u32, h.max(0) as u32)
                });
                let shown: Vec<(u32, u32)> = self.combo_items(res).iter().filter_map(|s| parse_res(s)).collect();
                let i = vs::nearest_resolution(&shown, desktop).unwrap_or(0) as i32;
                let kept = self.video_menu_res_shown().unwrap_or(desktop);
                self.improved.video_menu.res_kept = Some((kept, self.prop(res, "TextColor")));
                self.combo_select(res, i);
                if let Some(page) = m.page {
                    self.set_prop(page, "OnRes", Value::Int(i));
                }
                self.video_menu_grey(res, None);
            }
            (false, Some(_)) => self.video_menu_res_ungrey(),
            _ => {}
        }
    }

    /// A line greyed (None: no focus, no input, no arrows, the greyed colour) or given back with
    /// its text colour (its arrows come back with its next combo_select).
    pub(crate) fn video_menu_grey(&mut self, c: ObjId, color: Option<Value>) {
        let greyed = color.is_none();
        self.set_prop(c, "bNeverFocus", Value::Bool(greyed));
        self.set_prop(c, "bAcceptsInput", Value::Bool(!greyed));
        if greyed {
            self.set_prop(c, "bShowLeftArrow", Value::Bool(false));
            self.set_prop(c, "bShowRightArrow", Value::Bool(false));
        }
        self.set_prop(c, "TextColor", color.unwrap_or_else(|| crate::canvas::color_value(GREYED_TEXT)));
    }

    /// Default (after the page's own, which puts the sliders back): Graphics back to Original
    /// from Original, otherwise Enhanced (Custom's values stay), V-sync on.
    fn video_menu_defaults(&mut self) {
        let to = if self.improved.video_menu.graphics_mode == GraphicsMode::Original { GraphicsMode::Original } else { GraphicsMode::Enhanced };
        self.video_menu_set_graphics(to, true, false);
        if let Some(c) = self.improved.video_menu.vsync {
            self.combo_select(c, vs::vsync_profile_default(to.improved()).index() as i32);
        }
    }

    /// The Enhancements button: its page opened over this one.
    fn video_menu_open_enhancements(&mut self, page: ObjId) {
        let values = self.video_menu_enhancements_shown();
        if self.open_enhancements_page(page, values) {
            self.improved.video_menu.sub_open = true;
        }
    }

    /// The page's sliders and the values Escape puts back, before its own ShowWindow.
    fn video_menu_keep_sliders(&mut self, page: ObjId) -> Vec<(String, Value)> {
        let mut kept = Vec::new();
        for name in ["OldBright", "OldGamma", "OldContrast", "OnRes"] {
            kept.push((name.to_string(), self.prop(page, name)));
        }
        for name in ["BrightnessSlider", "GammaSlider", "ContrastSlider"] {
            if let Some(s) = self.propr(page, name).as_object() {
                let v = self.call_named(s, "GetValue", Vec::new()).unwrap_or(Value::Float(0.0));
                kept.push((name.to_string(), v));
            }
        }
        if let Some(res) = self.improved.video_menu.res {
            kept.push(("ResIndex".to_string(), Value::Int(self.propr(res, "Index").as_int())));
        }
        kept
    }

    fn video_menu_restore_sliders(&mut self, page: ObjId, kept: Vec<(String, Value)>) {
        for (name, v) in kept {
            match name.as_str() {
                "BrightnessSlider" | "GammaSlider" | "ContrastSlider" => {
                    if let Some(s) = self.propr(page, &name).as_object() {
                        let _ = self.call_named(s, "SetValue", vec![v]);
                    }
                }
                "ResIndex" => {
                    if let Some(res) = self.improved.video_menu.res {
                        self.combo_select(res, v.as_int());
                    }
                }
                _ => self.set_prop(page, &name, v),
            }
        }
        self.video_menu_res_borderless();
        self.video_menu_seen();
    }

    /// Enter: the values written; a new display mode asked of the display, the window's state
    /// changed first so that the page's SETRES keeps the size in the keys of the new mode.
    fn video_menu_apply(&mut self) {
        // Lockstep co-op: the Video page of the other machine's player (made here too, as every
        // player's menus are) changes that machine's display settings, not this one's.
        if self.improved.video_menu.page.and_then(|p| self.page_owner(p)).is_some_and(|pc| self.lockstep_foreign(pc)) {
            self.video_menu_apply_foreign();
            return;
        }
        let m = self.improved.video_menu.clone();
        if m.page.is_none() {
            return;
        }
        let mode = self.video_menu_mode_shown();
        crate::video_settings::journal(&format!("Video page: Enter, Graphics {:?}, display {mode:?}, resolution {:?}", m.graphics_mode, self.video_menu_res_shown()));
        // Borderless (its Resolution line greyed): the page's SETRES keeps the saved sizes.
        self.improved.video_menu.keep_sizes = m.res_kept.is_some();
        // The window's mode now, and the line's value when the page was shown.
        let was = self.current_fullscreen_mode();
        let shown = self.menu_fullscreen_mode();
        // A Borderless key Original shows as full screen stays (for Enhanced or Custom again).
        if let Some(mode) = mode.filter(|&x| x != shown && m.clamped.0.is_none()) {
            self.set_fullscreen_mode_key(mode);
            self.fullscreen = mode.is_fullscreen();
        }
        // Local split screen: only what this player changed on the page is written, over the
        // settings as they are now (another player's page may have written some since this one
        // was shown: video_pages_follow_settings). Alone, what the page shows is what is written.
        let all = false;
        let graphics_changed = all || self.video_menu_graphics_changed();
        if graphics_changed {
            let custom = m.custom.filter(|_| m.custom_changed);
            self.set_graphics_mode(m.graphics_mode, custom);
        } else {
            self.refresh_graphics();
        }
        // A new display mode asked of the display: the line's, or Graphics' own (Original has
        // no borderless mode: from Borderless it goes exclusive, as from exclusive fullscreen).
        let now = self.current_fullscreen_mode();
        if now != was {
            self.pending_display_mode = Some(now);
        }
        let vsync_changed = all || graphics_changed || self.combo_index(m.vsync) != m.shown_vsync;
        if let Some(c) = m.vsync.filter(|_| vsync_changed) {
            let improved = m.graphics_mode.improved();
            let mut choices = self.improved.video_menu.vsync_choices;
            choices[usize::from(improved)] = Some(VsyncMode::from_index(self.propr(c, "Index").as_int()));
            for (profile, choice) in [false, true].into_iter().zip(choices) {
                if let Some(mode) = choice {
                    if mode != self.profile_vsync(profile) {
                        self.write_profile_vsync(profile, mode);
                    }
                }
            }
            self.refresh_vsync();
        }
        self.improved.video_menu.custom_changed = false;
        self.video_menu_shown_now();
    }
}

impl Vm {
    /// Enter on the Video page of the other machine's player: what that machine writes (Graphics,
    /// Custom's values, display mode, V-sync), taken as that player's settings at the same step
    /// on this machine, and the page's own state as that machine leaves it.
    fn video_menu_apply_foreign(&mut self) {
        let m = self.improved.video_menu.clone();
        if m.page.is_none() {
            return;
        }
        self.improved.video_menu.keep_sizes = m.res_kept.is_some();
        let shown = self.menu_fullscreen_mode();
        let mode = self.video_menu_mode_shown().filter(|&x| x != shown && m.clamped.0.is_none());
        let graphics_changed = self.video_menu_graphics_changed();
        let vsync_changed = graphics_changed || self.combo_index(m.vsync) != m.shown_vsync;
        let mut vsync = [None; 2];
        if let Some(c) = m.vsync.filter(|_| vsync_changed) {
            let mut choices = m.vsync_choices;
            choices[usize::from(m.graphics_mode.improved())] = Some(VsyncMode::from_index(self.propr(c, "Index").as_int()));
            vsync = choices;
        }
        let custom = m.custom.filter(|_| m.custom_changed && graphics_changed);
        self.video_page_machine_written(m.graphics_mode, custom, mode, vsync);
        self.improved.video_menu.custom_changed = false;
        self.video_menu_shown_now();
    }

    /// The display settings of the other machine's player whose page is running, as their
    /// machine writes them now.
    fn video_page_machine_written(&mut self, graphics: GraphicsMode, custom: Option<Enhancements>, mode: Option<FullscreenMode>, vsync: [Option<VsyncMode>; 2]) {
        let Some(rank) = self.lockstep.as_ref().and_then(|l| l.page_rank) else { return };
        let Some(mut s) = self.video_page_machine().cloned() else { return };
        s.graphics = GraphicsMode::ALL.iter().position(|&g| g == graphics).unwrap_or(0) as u8;
        if let Some(c) = custom {
            s.custom = Some(c.pack());
        }
        if let Some(mode) = mode {
            s.borderless = mode == FullscreenMode::Borderless;
            s.fullscreen = mode.is_fullscreen();
        }
        for (i, v) in vsync.into_iter().enumerate() {
            if let Some(v) = v {
                s.vsync[i] = v.index() as u8;
            }
        }
        self.lockstep_set_machine(rank, s);
    }
}

/// The V-sync line's label of a mode.
fn vsync_label(mode: VsyncMode) -> Text {
    match mode {
        VsyncMode::Off => Text::VideoVsyncOff,
        VsyncMode::Classic => Text::VideoVsyncOn,
    }
}

/// A size past the original's largest, 1600 x 1200, in the list's order (wider, or as wide and
/// taller): offered after the original's sizes with Original, where it makes the page Custom.
pub(crate) fn above_original((w, h): (u32, u32)) -> bool {
    w > 1600 || (w == 1600 && h > 1200)
}

/// "1024x768" read.
fn parse_res(s: &str) -> Option<(u32, u32)> {
    let (w, h) = s.trim().split_once(['x', 'X'])?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

#[cfg(test)]
#[path = "../../tests/unit/gui/video_menu_test.rs"]
mod tests;
