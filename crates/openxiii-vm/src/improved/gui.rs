//! Menu behavior for the improved edition.

use crate::gui::{IST_PRESS, IST_RELEASE};
use crate::{gui::MenuFrame, ObjId, Vm};

/// The in-game menus' Video line, whatever Graphics is: with Original it is the way back to
/// Enhanced without leaving the game (pause_video.rs).
pub(crate) fn offer_pause_video(vm: &mut Vm, page: ObjId, multiplayer: bool) {
    if multiplayer {
        vm.pause_video_multi_created(page);
    } else {
        vm.pause_video_created(page);
    }
}

/// Menu cursor step of one mouse movement (UGUIController key event, IK_MouseX / IK_MouseY).
/// The original floors it with FISTP(delta - 0.5), which rounds ties to even: +1 becomes 0 and
/// -1 becomes -2, so with a mouse that reports many one-count moves (high polling rate, Wine)
/// the cursor barely goes right or up and runs left and down. The improved build takes the
/// movement as it is (a whole count), whatever Graphics.
pub(crate) fn menu_mouse_step(_vm: &Vm, delta: f32) -> f32 {
    if crate::gui::original_menu_input() {
        return crate::gui::fistp_dword(delta - 0.5);
    }
    crate::gui::fistp_dword(delta)
}

pub(crate) fn character_screen_open(vm: &Vm) -> bool {
    vm.character_screen_on()
}

pub(crate) fn begin_wide_menu(vm: &mut Vm, frame: &MenuFrame, canvas_width: f32, _: bool) -> bool {
    vm.wide_menu_begin(frame, canvas_width);
    true
}

pub(crate) fn end_wide_menu(vm: &mut Vm, start: usize) {
    vm.wide_menu_end(start);
}

/// Before the views of a frame are drawn (video_page_view.rs).
pub(crate) fn before_views(vm: &mut Vm) {
    vm.video_page_view_update();
}

/// Split screen: another player's menu covers the view of `pc` (video_page_view.rs).
pub(crate) fn view_covered(vm: &Vm, pc: ObjId) -> bool {
    vm.video_page_covers(pc)
}

/// Each frame of the menus, with the window's real size still in place: the Video page waiting to
/// be made again (video_menu.rs; made inside the menus' scaled frame it would read the scaled
/// size as the window's resolution).
pub(crate) fn before_menu_frame(vm: &mut Vm, ctrl: ObjId) {
    vm.video_page_reopen_step();
    vm.video_pages_reopen_set_aside();
    let page = vm.gof_pub(ctrl, "ActivePage");
    // Each player's menus (split screen) noted apart: the page in front of each changes alone.
    let changed = JOURNAL_PAGE.with(|j| {
        let mut j = j.borrow_mut();
        match j.iter_mut().find(|(c, _)| *c == ctrl) {
            Some((_, p)) => std::mem::replace(p, page) != page,
            None => {
                j.push((ctrl, page));
                true
            }
        }
    });
    if changed {
        let name = match page {
            Some(p) if vm.improved.enhancements_page.page == Some(p) => "Enhancements".to_string(),
            Some(p) => vm.path_name(p),
            None => "none".to_string(),
        };
        let (w, h) = vm.window_size_x_y();
        crate::video_settings::journal(&format!("menu page in front: {name}, window {w}x{h}"));
    }
}

pub(crate) fn prepare_menu_figures(vm: &mut Vm) {
    vm.menu_figures_apply();
    vm.select_page_jones_fit();
}

pub(crate) fn update_menu_hover(vm: &mut Vm, ctrl: ObjId) {
    vm.menu_mouse_settle(ctrl);
    vm.help_bar_hover(ctrl);
}

pub(crate) fn help_bar_frame(vm: &mut Vm, ctrl: ObjId, drawn: bool) {
    vm.help_bar_frame(ctrl, drawn);
}

pub(crate) fn cursor_range(vm: &Vm, width: i32) -> (i32, i32) {
    vm.help_bar_cursor_range(width)
}

pub(crate) fn help_bar_touch(vm: &mut Vm, ctrl: ObjId, x: f32, y: f32) -> Option<Option<u8>> {
    vm.help_bar_touch_key(ctrl, x, y)
}

pub(crate) fn help_bar_lift(vm: &mut Vm) {
    vm.help_bar_untouch();
}

pub(crate) fn menu_part_at(vm: &Vm, x: f32, y: f32) -> Option<usize> {
    vm.select_gear_at(x, y)
}

pub(crate) fn is_list_row(vm: &Vm, control: ObjId) -> bool {
    if vm.improved.menu_boxes.select.is_row(control) {
        return true;
    }
    // The Enhancements page's rows (or a part of one): its list scrolls under them as the Select
    // level page's does, by the wheel, so a finger dragged over them scrolls it too.
    let mut c = Some(control);
    for _ in 0..4 {
        let Some(o) = c else { break };
        if vm.improved.enhancements_page.is_row(o) {
            return true;
        }
        c = vm.gof_pub(o, "MenuOwner");
    }
    false
}

pub(crate) fn overlay_open(vm: &Vm) -> bool {
    vm.menu_overlay_open()
}

pub(crate) fn mouse_key_event(vm: &mut Vm, ctrl: ObjId, key: u8, action: u8, delta: f32) -> Option<bool> {
    if vm.gof_pub(ctrl, "ViewportOwner").is_some() && vm.gof_pub(ctrl, "ViewportOwner") == vm.local_viewport() {
        if let Some(r) = vm.menu_mouse_key(ctrl, key, action, delta) {
            return Some(r);
        }
        if key == 0x01 {
            if action == IST_PRESS {
                return Some(vm.gui_controller_key_event_in(ctrl, key, action, delta, true));
            }
            if action == IST_RELEASE && vm.improved.menu_mouse.click.is_some() {
                let r = vm.gui_controller_key_event_in(ctrl, key, action, delta, false);
                vm.menu_mouse_click_end(ctrl, key, action);
                return Some(r);
            }
        }
    }
    None
}

pub(crate) fn menu_key_event(vm: &mut Vm, ctrl: ObjId, key: u8, action: u8, click_sound: bool) -> Option<bool> {
    if let Some(result) = vm.help_bar_click_key(ctrl, key, action) {
        return Some(result);
    }
    if click_sound {
        vm.menu_mouse_click_begin(ctrl, key, action);
    }
    // Escape on a box whose only button is Cancel (the multiplayer Join page's "Connecting"
    // box) is that Cancel, as Backspace is in XIIIMsgBox.InternalOnKeyEvent: in the original,
    // XIIIWindow.InternalOnKeyEvent eats Escape there and the box can only be left by
    // Backspace or its button.
    if key == 0x1B && action == IST_PRESS && escape_cancels_box(vm, ctrl) {
        return Some(vm.gui_controller_key_event_in(ctrl, 0x08, action, 0.0, false));
    }
    (vm.character_screen_on() && crate::character_page::swallowed_on_screen(key)).then_some(true)
}

/// The controller's active page is an XIIIMsgBox with a single button, its Cancel button.
fn escape_cancels_box(vm: &Vm, ctrl: ObjId) -> bool {
    let Some(page) = vm.gof_pub(ctrl, "ActivePage").filter(|&p| vm.is_a(p, "XIIIMsgBox")) else { return false };
    let cancel = vm.propr(page, "CancelButton").as_object();
    let buttons: Vec<Option<ObjId>> = match vm.propr(page, "Buttons") {
        crate::value::Value::Array(b) => b.iter().map(crate::value::Value::as_object).collect(),
        _ => Vec::new(),
    };
    cancel.is_some() && buttons == [cancel]
}

thread_local! {
    /// The menu page last logged as in front.
    static JOURNAL_PAGE: std::cell::RefCell<Vec<(ObjId, Option<ObjId>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// On a scaled menu the raw mouse delta may land on a different control than the Windows cursor.
pub(crate) fn track_cursor_motion(vm: &mut Vm, ctrl: ObjId, old: (i32, i32), new: (i32, i32)) {
    if old == new || !vm.engine.client.session_graphics.enhanced() || vm.gof_pub(ctrl, "ActivePage").is_none() {
        return;
    }
    let dragging = vm.gof_pub(ctrl, "ActiveControl").is_some_and(|a| {
        vm.propr(a, "MenuState").as_byte() == crate::gui::MSAT_PRESSED && vm.propr(a, "bCaptureMouse").as_bool()
    });
    if !dragging {
        vm.gui_look_under_cursor(ctrl, (new.0 - old.0) as f32, (new.1 - old.1) as f32);
    }
}

impl Vm {
    /// Before XIIIComboControl.Update. Update fits a combo box's two boxes to its window's ratio
    /// when that ratio changes, but sizes the caption box (FirstBoxWidth, in pixels) only once
    /// (bCalculateSize); afterwards the value box takes whatever width is left. When the window
    /// changes size with a page open (Alt+Enter, the pause menu's Video line, a window dragged to
    /// another size), the caption box kept the old window's width: on the Enhancements page taken
    /// from 640 x 448 to 1920 x 1200, captions in boxes a third of their width and values in
    /// boxes far too wide. The caption box is scaled by the ratio's change before Update runs, so
    /// both boxes keep the share the page gave them.
    pub(crate) fn combo_resize_before_update(&mut self, f: crate::types::FuncId, this: ObjId) {
        if !self.classes[self.functions[f].owner].name.eq_ignore_ascii_case("XIIIComboControl") {
            return;
        }
        let (old, new) = (self.propr(this, "OldRatioX").as_float(), self.propr(this, "fRatioX").as_float());
        if old <= 0.0 || new <= 0.0 || old == new || self.propr(this, "bCalculateSize").as_bool() || self.propr(this, "Text").as_name().is_empty() {
            return;
        }
        let first = self.propr(this, "FirstBoxWidth").as_float();
        self.set_prop(this, "FirstBoxWidth", crate::value::Value::Float(first * new / old));
    }
}

/// The opening comic panels' picture of one HUD (CWndFullScreen.Timer into its CWndMat): the
/// game's DefaultFOV at that moment and the factors it was widened by, to take it again when the
/// player changes them while the panels are shown.
#[derive(Clone, Debug)]
pub(crate) struct PanelShot {
    hud: ObjId,
    base_fov: f32,
    factors: PanelFactors,
}

/// Factors of the live view the picture is taken as: on the tangent of its horizontal half angle,
/// the Enhancements page's field of view (display_format::world_widen) and the view's own widening
/// (a whole window's Hor+, display_format::hor_plus; a split-screen view's coop::split_view_fov_of);
/// then the picture's `RenderView::stretch`, the view's ratio to 4:3 (its height a 4:3 view's).
type PanelFactors = (Option<f32>, Option<f32>, Option<f32>);

/// The panels' picture rectangle (CWndFullScreen.Timer: Update(0, 0, 255, 255, ...)).
const PANEL_SHOT_RECT: [i32; 4] = [0, 0, 255, 255];

/// ViewFOV of the picture: `base` (DefaultFOV) widened by both factors, as the live view.
fn panel_shot_angle(base: f32, (fov, view, _): PanelFactors) -> f32 {
    let k = fov.unwrap_or(1.0) as f64 * view.unwrap_or(1.0) as f64;
    let half = (base.clamp(1.0, 170.0) as f64).to_radians() * 0.5;
    ((half.tan() * k).atan() * 2.0).to_degrees() as f32
}

impl Vm {
    fn panel_shot_factors(&self, pc: ObjId) -> PanelFactors {
        let widen = self.player_world_widen(Some(pc));
        if self.local_split() {
            return (widen, self.split_panel_view_widen(pc), self.split_panel_stretch(pc));
        }
        let hor = crate::display_format::hor_plus(self.view_widen_window().0, self.view_widen_window().1, self.engine.client.session_graphics);
        (widen, hor, hor)
    }

    /// Size of player `pc`'s split-screen view (`viewport_rect_of`, as its live view is drawn).
    fn split_panel_view(&self, pc: ObjId) -> Option<(u32, u32)> {
        let rect = self.viewport_rect_of(pc, self.display_window);
        (rect[2] > 0 && rect[3] > 0).then_some((rect[2] as u32, rect[3] as u32))
    }

    /// Split screen: a player's live view is not widened by the window's Hor+ (view_widen_window)
    /// but takes the angle of `split_view_angle` on its own view (110 degrees across a 32:9 half),
    /// the same factor on the tangent of any angle of that player's. The picture under the opening
    /// panels was taken at the game's DefaultFOV, so the grey panels were framed much narrower
    /// than the live one beside them. That factor, `None` when it changes nothing.
    fn split_panel_view_widen(&self, pc: ObjId) -> Option<f32> {
        let (w, h) = self.split_panel_view(pc)?;
        let base = Some(self.propr(pc, "DefaultFOV").as_float()).filter(|&f| f > 0.0).unwrap_or(85.0).clamp(1.0, 170.0);
        let live = self.split_view_angle(Some(pc), base, w, h);
        let k = ((live as f64).to_radians() * 0.5).tan() / ((base as f64).to_radians() * 0.5).tan();
        ((k - 1.0).abs() > 1e-6).then_some(k as f32)
    }

    /// Split screen: the picture's height is a 4:3 view's of the player's own view, as a whole
    /// window's picture keeps a 4:3 window's (`panel_shot_end`).
    fn split_panel_stretch(&self, pc: ObjId) -> Option<f32> {
        let (w, h) = self.split_panel_view(pc)?;
        crate::display_format::hor_plus_factor(w, h)
    }

    /// Before CWndFullScreen.Timer: the level's opening comic panels (XIIIBaseHud.DrawCartoonWindowBis)
    /// are pieces of one picture of the player's view, taken by this Timer into the HUD's CWndMat with
    /// ViewFOV = DefaultFOV, around a hole that shows the live view itself. In the original (4:3 only,
    /// no field of view setting) both show the same view. The improved build widens the live view only,
    /// with the field of view chosen on the Enhancements page (display_format::world_widen) and on a
    /// window wider than 4:3 (Hor+), so the grey pictured panels were framed narrower than the live one
    /// beside them. For the length of the Timer, DefaultFOV is the angle whose tangent carries the same
    /// factors, so the picture is taken as the live view is drawn; it is restored right after (the
    /// returned controller and value), and `panel_shot_end` keeps a 4:3 window's height in the picture.
    /// The picture is recorded with its factors so `panel_shot_follow` takes it again when they change.
    pub(crate) fn panel_shot_fov_begin(&mut self, f: crate::types::FuncId, this: ObjId) -> Option<(ObjId, ObjId, crate::value::Value, PanelFactors)> {
        if !self.classes[self.functions[f].owner].name.eq_ignore_ascii_case("CWndFullScreen") {
            return None;
        }
        let hud = self.propr(this, "MyHudForFX").as_object().filter(|&h| self.objects.get(h).is_some_and(|o| o.is_some()))?;
        let pc = self.propr(hud, "XIIIPlayerOwner").as_object()?;
        let factors = self.panel_shot_factors(pc);
        let default_fov = self.propr(pc, "DefaultFOV").clone();
        let mut shots = std::mem::take(&mut self.improved.panel_shots);
        shots.retain(|s| s.hud != hud && self.objects.get(s.hud).is_some_and(|o| o.is_some()));
        shots.push(PanelShot { hud, base_fov: default_fov.as_float(), factors });
        self.improved.panel_shots = shots;
        if (factors.0, factors.1) != (None, None) {
            self.set_prop(pc, "DefaultFOV", crate::value::Value::Float(panel_shot_angle(default_fov.as_float(), factors)));
        }
        Some((hud, pc, default_fov, factors))
    }

    /// After CWndFullScreen.Timer: the picture's vertical angle is a 4:3 window's (Hor+ widens the
    /// width only), as the live view's.
    pub(crate) fn panel_shot_end(&mut self, hud: ObjId, (_, _, stretch): PanelFactors) {
        let Some(material) = self.propr(hud, "CWndMat").as_object() else { return };
        if let Some(view) = self.render_views.get_mut(&material).and_then(|v| v.iter_mut().find(|v| v.rect == PANEL_SHOT_RECT)) {
            view.stretch = stretch.unwrap_or(1.0);
        }
    }

    /// While the opening comic panels are shown: when the field of view (Enhancements page) or the
    /// window's shape changed since their picture was taken, the live panel follows at once but the
    /// grey pictured ones kept the old framing until the level was started again. The picture is
    /// taken again from the same place and direction, with the new factors (as panel_shot_fov_begin
    /// would have taken it).
    fn panel_shot_follow(&mut self, hud: ObjId) {
        let Some(i) = self.improved.panel_shots.iter().position(|s| s.hud == hud) else { return };
        let Some(pc) = self.propr(hud, "XIIIPlayerOwner").as_object().filter(|&p| self.objects.get(p).is_some_and(|o| o.is_some())) else { return };
        let factors = self.panel_shot_factors(pc);
        let shot = &self.improved.panel_shots[i];
        if factors == shot.factors {
            return;
        }
        let base = shot.base_fov;
        let Some(material) = self.propr(hud, "CWndMat").as_object() else { return };
        self.render_serial += 1;
        let serial = self.render_serial;
        let Some(view) = self.render_views.get_mut(&material).and_then(|v| v.iter_mut().find(|v| v.rect == PANEL_SHOT_RECT)) else { return };
        view.fov = if (factors.0, factors.1) == (None, None) { base } else { panel_shot_angle(base, factors) };
        view.stretch = factors.2.unwrap_or(1.0);
        view.serial = serial;
        let (location, rotation, fov, scene) = (view.location, view.rotation, view.fov, view.filter[3] < 0xff);
        self.improved.panel_shots[i].factors = factors;
        if scene {
            self.render_target_scene(material, location, rotation, fov, (255, 255));
        }
    }

    /// Before HudObjectifMessage.DrawMsg (solo and split screen, each HUD's copy on its own canvas): an
    /// objective message is laid out once, on the canvas of its first frame (ProcessMessage when
    /// MyMessage.NumLines == 0: box width fXSize from ClipX, line breaks "#N" written into StringMessage).
    /// When the window changes size while it is shown (the opening comic panels' "Follow Major Jones.", the
    /// pause menu's Video line, Alt+Enter), the box kept the old window's width. When the canvas changed
    /// since the layout, the original text is given back with NumLines = 0 and fXSize = 0 (as
    /// SetUpLocalizedMessage leaves them), so ProcessMessage runs again on this canvas. In split screen a
    /// view's canvas also changes with the window and when the picture goes from split views to one view
    /// (cinematics, flashbacks), as the dialogue boxes' (coop_dialog_layout_before).
    pub(crate) fn objective_layout_follow_canvas(&mut self, f: crate::types::FuncId, this: ObjId, args: &[Option<crate::value::Value>]) {
        use crate::value::Value;
        if !self.functions[f].name.eq_ignore_ascii_case("DrawMsg") || !self.is_a(this, "HudObjectifMessage") {
            return;
        }
        let Some(c) = args.first().and_then(|a| a.as_ref()).and_then(Value::as_object) else { return };
        let clip = (self.cf(c, "ClipX"), self.cf(c, "ClipY"));
        // HUDLocalizedMessage: Message, Switch, RelatedPRI, OptionalObject, EndOfLife, StartOfLife,
        // LifeTime, bDrawing, numLines, StringMessage, DrawColor, bCenter, fXSize.
        let Value::Struct(name, mut fields) = self.prop(this, "MyMessage") else { return };
        if fields.len() < 13 {
            return;
        }
        let mut layouts = std::mem::take(&mut self.improved.objective_layouts);
        if fields[8].as_int() == 0 {
            layouts.retain(|l| l.0 != this && self.objects.get(l.0).is_some_and(|o| o.is_some()));
            layouts.push((this, clip.0, clip.1, fields[9].as_name()));
        } else if let Some(l) = layouts.iter_mut().find(|l| l.0 == this) {
            if (l.1, l.2) != clip {
                (l.1, l.2) = clip;
                fields[8] = Value::Int(0);
                fields[9] = Value::Str(l.3.clone());
                fields[12] = Value::Float(0.0);
                self.set_prop(this, "MyMessage", Value::Struct(name, fields));
            }
        }
        self.improved.objective_layouts = layouts;
    }
}

impl Vm {
    /// Before XIIIBaseHud.DrawCartoonWindowBis: the level's opening comic panels are placed once,
    /// at the first frame (HudCartoonInit), in pixels of the canvas of that frame (X[0] = ClipX *
    /// 0.08, Y[0] = ClipY * 0.08 in every layout), while the black frame around the live panel
    /// follows the canvas of each frame. When the window changes size during these panels
    /// (Alt+Enter, a size chosen in the menus, the first frame drawn before the window took its
    /// size), they kept the old window's place: laid out for 1920 x 1200 and drawn on 1024 x 768,
    /// they went off the right and bottom of the screen. The panels' places (X, Y, W, H and their
    /// starting places InitX...InitH, from which the pictured pieces are cut) are scaled to the
    /// new canvas, as if they had been laid out on it.
    pub(crate) fn opening_panels_follow_canvas(&mut self, f: crate::types::FuncId, this: ObjId, args: &[Option<crate::value::Value>]) {
        if !self.functions[f].name.eq_ignore_ascii_case("DrawCartoonWindowBis") || !self.propr(this, "HudCartoonInit").as_bool() {
            return;
        }
        self.panel_shot_follow(this);
        {
            self.opening_panels_scale(this, args);
        }
    }

    fn opening_panels_scale(&mut self, this: ObjId, args: &[Option<crate::value::Value>]) {
        use crate::value::Value;
        let Some(c) = args.first().and_then(|a| a.as_ref()).and_then(|a| a.as_object()) else { return };
        let first = |vm: &Self, name: &str| match vm.propr(this, name) {
            Value::Array(v) => v.first().map(|x| x.as_float()),
            _ => None,
        };
        let (Some(x0), Some(y0)) = (first(self, "InitX"), first(self, "InitY")) else { return };
        let (old_w, old_h) = (x0 / 0.08, y0 / 0.08);
        let (w, h) = (self.cf(c, "ClipX"), self.cf(c, "ClipY"));
        if old_w <= 0.0 || old_h <= 0.0 || w <= 0.0 || h <= 0.0 || ((old_w - w).abs() < 0.5 && (old_h - h).abs() < 0.5) {
            return;
        }
        for (names, k) in [(["X", "W", "InitX", "InitW"], w / old_w), (["Y", "H", "InitY", "InitH"], h / old_h)] {
            for name in names {
                if let Value::Array(v) = self.propr(this, name).clone() {
                    let scaled = v.iter().map(|x| Value::Float(x.as_float() * k)).collect();
                    self.set_prop(this, name, Value::Array(scaled));
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/gui/opening_panels_test.rs"]
mod opening_panels_tests;
