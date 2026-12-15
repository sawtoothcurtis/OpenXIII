//! Ordered improved script hooks installed around the common VM dispatch.
use crate::call_hooks::{Arguments, CallResult};
use crate::types::FuncId;
use crate::value::{ObjId, Value};
use crate::Vm;
use std::ops::ControlFlow::{self, Break, Continue};

macro_rules! edition_hooks {
    ($($group:ident { $($hook:ident [$($name:literal),*];)* })*) => {
        #[derive(Clone, Copy)]
        pub(crate) enum Hook { $($($hook,)*)* }

        $(pub(crate) const $group: &[(Hook, &[&str])] = &[
            $((Hook::$hook, &[$($name),*]),)*
        ];)*
    };
}

edition_hooks! {
    BEFORE_VERSUS {
        SpeechBubble ["DrawDlg"];
        BankKey ["Timer"];
        CarringtonCell ["Trigger"];
    }
    BEFORE_COMIC_FRAME {
        MenuMouse ["FocusFirst"];
        HelpBarClick ["DisplayHelpBar"];
        WideMenu ["SetObjectives", "DisplayHelpBar"];
        HelpBarFit ["DisplayHelpBar"];
    }
    AFTER_COMIC_FRAME {
        HudSetup ["HUDSetup"];
        MenuBoxes ["Created", "Paint", "AfterPaint", "InternalOnClick", "InternalOnKeyEvent", "StartPressed"];
        Controls ["Created", "Paint", "BeforePaint", "InternalOnClick", "InternalOnKeyEvent"];
        PauseVideo ["Created", "Paint", "InternalOnClick"];
        CoopContinue ["EndOfVideo"];
        VideoMenu ["BeforePaint", "Created", "Paint", "ShowWindow", "InternalOnKeyEvent"];
        LocalTexts ["ProcessMessage", "DrawHudCartoonSFXMsg"];
        DialogLayout ["DrawDlg"];
        ObjectiveLayout ["DrawMsg"];
        ComboResize ["Update"];
        OpeningPanels ["DrawCartoonWindowBis"];
        PanelShot ["Timer"];
        EditBoxWidth ["BeforePaint"];
        HeldAgain ["ServerChangedItem"];
    }
}

impl Hook {
    pub(crate) fn run(self, vm: &mut Vm, f: FuncId, this: ObjId, mut args: Arguments) -> ControlFlow<CallResult, Arguments> {
        match self {
            Self::SpeechBubble => {
                // Around the co-op and solo layout hooks: the call runs them again.
                args = match vm.speech_bubble_call(f, this, args) {
                    Ok(r) => return Break(r),
                    Err(args) => args,
                };
            }
            Self::BankKey => {
                if vm.bank_key_timer(f, this) {
                    return Break(Ok((Value::Void, vec![None; args.len()])));
                }
            }
            Self::CarringtonCell => vm.carrington_cell_unlock(f, this),
            Self::MenuMouse => {
                if vm.menu_mouse_focus_first(f, this, &args) {
                    let r = vm.call(f, this, args);
                    vm.menu_mouse_focus_first_end(this);
                    return Break(r);
                }
            }
            Self::HelpBarClick => {
                if vm.help_bar_click_begin(f, this, &args) {
                    let r = vm.call(f, this, args);
                    vm.help_bar_click_end();
                    return Break(r);
                }
            }
            Self::WideMenu => {
                if vm.improved.wide_menu.is_some() {
                    let c = args.first().and_then(|a| a.as_ref()).and_then(|a| a.as_object());
                    if let Some(call) = vm.wide_menu_call(f, this, c) {
                        let r = vm.call(f, this, args);
                        vm.wide_menu_call_end(call);
                        return Break(r);
                    }
                }
            }
            Self::HelpBarFit => {
                if let Some((c, org_x, org_y, clip_y)) = vm.help_bar_fit(f, this, &args) {
                    let r = vm.call(f, this, args);
                    vm.help_bar_fit_end(c, org_x, org_y, clip_y);
                    return Break(r);
                }
            }
            Self::HudSetup => {
                if crate::display_format::active(vm.engine.client.session_graphics) {
                    if let Some(c) = vm.hud_setup_wide_canvas(f, &args) {
                        let r = vm.call_inner(f, this, args);
                        vm.hud_setup_wide(this, c);
                        return Break(r);
                    }
                }
            }
            Self::MenuBoxes => {
                args = match vm.menu_boxes_call(f, this, args) {
                    Ok(r) => return Break(r),
                    Err(args) => args,
                };
            }
            Self::Controls => {
                args = match vm.controls_entry_call(f, this, args) {
                    Ok(r) => return Break(r),
                    Err(args) => args,
                };
            }
            Self::PauseVideo => {
                args = match vm.pause_video_call(f, this, args) {
                    Ok(r) => return Break(r),
                    Err(args) => args,
                };
            }
            Self::CoopContinue => {
                if vm.coop_continue_end_of_video(f, this) {
                    return Break(Ok((Value::Void, vec![None; args.len()])));
                }
            }
            Self::EditBoxWidth => {
                if let Some(kept) = vm.edit_box_unending_begin(this) {
                    let r = vm.call(f, this, args);
                    vm.edit_box_unending_end(this, kept);
                    return Break(r);
                }
            }
            Self::VideoMenu => {
                // Lockstep co-op: a page of the other machine's player, its script body included,
                // reads that player's display settings (lockstep_machine.rs).
                let foreign = vm.lockstep_on() && vm.page_owner(this).is_some_and(|pc| vm.lockstep_foreign(pc));
                let scope = vm.video_page_scope_begin(this);
                let page = foreign && vm.is_a(this, "XIIIMenuVideoClientWindow");
                let r = match vm.video_menu_call(f, this, args) {
                    Ok(r) => Ok(r),
                    Err(args) if page => Ok(vm.call_inner(f, this, args)),
                    Err(args) => Err(args),
                };
                vm.video_page_scope_end(scope);
                args = match r {
                    Ok(r) => return Break(r),
                    Err(args) => args,
                };
            }
            Self::LocalTexts => {
                args = match vm.lockstep_objective_call(f, this, args) {
                    Ok(r) => return Break(r),
                    Err(args) => args,
                };
                vm.lockstep_local_message(f, this);
            }
            Self::DialogLayout => {
                // Co-op has its own hook (CoopDialog) around the same layout.
                if !vm.coop.on {
                    if let Some(layout) = vm.coop_dialog_layout_before(f, this, &args) {
                        vm.coop.dialog_layout_busy = true;
                        let r = vm.call(f, this, args);
                        vm.coop.dialog_layout_busy = false;
                        vm.coop_dialog_layout_after(this, layout);
                        return Break(r);
                    }
                }
            }
            Self::ObjectiveLayout => vm.objective_layout_follow_canvas(f, this, &args),
            Self::ComboResize => vm.combo_resize_before_update(f, this),
            Self::OpeningPanels => vm.opening_panels_follow_canvas(f, this, &args),
            Self::PanelShot => {
                // Last hook of the list: the script body itself, as HudSetup.
                if let Some((hud, pc, default_fov, factors)) = vm.panel_shot_fov_begin(f, this) {
                    let r = vm.call_inner(f, this, args);
                    vm.set_prop(pc, "DefaultFOV", default_fov);
                    vm.panel_shot_end(hud, factors);
                    return Break(r);
                }
            }
            Self::HeldAgain => {
                if let Some(held) = vm.held_again_begin(this, &args) {
                    let r = vm.call_inner(f, this, args);
                    vm.held_again_end(held);
                    return Break(r);
                }
            }
        }
        Continue(args)
    }
}

/// Hual02, Carrington's second script (Cine2.tabActions2): the lines this fix expects.
const CELL_ON_UNLOCK: usize = 13;
const CELL_DIAL: usize = 16;
const CELL_PORTE1: usize = 36;
const CELL_LINES: [(usize, &str); 3] = [
    (CELL_ON_UNLOCK, "on event Carrington_CellDoorUnlocked deverrouillage_porte1"),
    (CELL_DIAL, "dial dial_liberation"),
    (CELL_PORTE1, "' deverrouillage_porte1"),
];

/// The item a pawn takes back in hand, where the last frame left it (`held_again_begin`).
pub(crate) struct HeldAgain {
    held: ObjId,
    controller: ObjId,
    location: Value,
    rotation: Value,
}

impl Vm {
    /// Improved build: the choice goes round the items and comes back to the one in hand. It is put
    /// down, then XIIIPawn.ServerChangedItem brings the same one up again and
    /// first sends it to its default place, the controller's own location. The original draws it there
    /// for one frame, at the bottom left of the view, since the scene is drawn before RenderOverlays
    /// puts it back in front of the eye (another item is still hidden at that moment). Here it stays
    /// where it was. (A weapon chosen again never goes through that function.)
    pub(crate) fn held_again_begin(&mut self, pawn: ObjId, args: &Arguments) -> Option<HeldAgain> {
        let object = |i: usize| args.get(i).and_then(|a| a.as_ref()).and_then(|a| a.as_object());
        let held = object(0)?;
        if object(1) != Some(held) || self.propr(held, "bHidden").as_bool() {
            return None;
        }
        let controller = self.propr(pawn, "Controller").as_object()?;
        if self.propr(held, "Base").as_object() != Some(controller) || !self.is_a(controller, "PlayerController") {
            return None;
        }
        Some(HeldAgain { held, controller, location: self.prop(held, "Location"), rotation: self.prop(held, "Rotation") })
    }

    /// As RenderOverlays does: SetLocation, SetRotation, SetBase.
    pub(crate) fn held_again_end(&mut self, held: HeldAgain) {
        let HeldAgain { held, controller, location, rotation } = held;
        if self.objects.get(held).is_none_or(|o| o.is_none()) {
            return;
        }
        let _ = crate::natives::call(self, "SetLocation", held, &mut [location], &[true]);
        let _ = crate::natives::call(self, "SetRotation", held, &mut [rotation], &[true]);
        let _ = crate::natives::call(self, "SetBase", held, &mut [Value::Object(Some(controller))], &[true]);
    }

    /// Improved build, solo and co-op: Hual02, Carrington's cell (CineController2.Trigger). When
    /// XIII reaches the cell door (NearCellDoor), the script registers "on event
    /// Carrington_CellDoorUnlocked deverrouillage_porte1", rises for 2 s, then starts
    /// dial_liberation. The porte1 branch freezes the player and waits for the warning sent by that
    /// dialogue. A door unlocked during those 2 s (a pick begun before XIII stepped into the
    /// trigger) jumps there before the dialogue has started: no warning ever comes and the frozen
    /// cinematic view stays forever. Only in that window, the dialogue line the jump skips is run
    /// just before the jump; the script and every other moment are left as they are.
    pub(crate) fn carrington_cell_unlock(&mut self, f: FuncId, this: ObjId) {
        if !self.classes[self.functions[f].owner].name.eq_ignore_ascii_case("CineController2") {
            return;
        }
        if !self.prop(this, "Tag").as_name().eq_ignore_ascii_case("Carrington_CellDoorUnlocked") {
            return;
        }
        let Some(pawn) = self.prop(this, "Pawn").as_object() else { return };
        let Some(o) = self.objects.get(pawn).and_then(|o| o.as_ref()) else { return };
        if !o.outer.split('.').next().unwrap_or("").eq_ignore_ascii_case("Hual02") || !o.name.eq_ignore_ascii_case("Cine2") {
            return;
        }
        if self.prop(pawn, "CurrentTabActionIndex").as_int() != 2 {
            return;
        }
        let Value::Array(lines) = self.propr(pawn, "tabActions2") else { return };
        if !CELL_LINES.iter().all(|&(i, text)| lines.get(i).is_some_and(|l| matches!(l, Value::Str(s) if s == text))) {
            return;
        }
        // The porte1 jump is armed and the dialogue line not run yet (the index is the next line).
        let Value::Array(jumps) = self.propr(this, "nOnJump") else { return };
        if !jumps.iter().any(|j| j.as_int() == CELL_PORTE1 as i32) {
            return;
        }
        let index = self.prop(this, "ScriptedActionIndex");
        if !(CELL_ON_UNLOCK as i32 + 1..=CELL_DIAL as i32).contains(&index.as_int()) {
            return;
        }
        let _ = self.call_named(this, "Interpret", vec![Value::Str("dial dial_liberation".into())]);
        self.set_prop(this, "ScriptedActionIndex", index);
        self.log.push("Log: Hual02 Carrington: cell door unlocked before dial_liberation, dialogue started".to_string());
    }

    /// Improved build, solo and co-op: Banque01.STA_DonneCle.Timer, when the clerk takes the key
    /// back. The original puts the key away with XPC.NextWeapon + ChangedWeapon + PlayDown, made
    /// for a player holding the key or fists (the campaign gives no weapon before this point);
    /// with a real loaded weapon in hand (a chosen level and weapons) it switched to the next
    /// weapon by itself. Then only the rest is done: the event, the key removed, the state left.
    /// Returns true when it did the timer itself.
    pub(crate) fn bank_key_timer(&mut self, f: FuncId, this: ObjId) -> bool {
        let function = &self.functions[f];
        if !function.name.eq_ignore_ascii_case("Timer") || !function.state.as_deref().is_some_and(|s| s.eq_ignore_ascii_case("STA_DonneCle")) {
            return false;
        }
        if !self.classes[function.owner].name.eq_ignore_ascii_case("Banque01") {
            return false;
        }
        let Some(pc) = self.prop(this, "XPC").as_object().filter(|&p| self.coop_object_alive(p)) else { return false };
        let Some(pawn) = self.prop(pc, "Pawn").as_object().filter(|&p| self.coop_object_alive(p)) else { return false };
        if !self.prop(pc, "bWeaponMode").as_bool() {
            return false;
        }
        let Some(weapon) = self.prop(pawn, "Weapon").as_object().filter(|&w| self.coop_object_alive(w)) else { return false };
        if self.is_a(weapon, "Fists") || !self.call_named(weapon, "HasAmmo", vec![]).is_ok_and(|v| v.as_bool()) {
            return false;
        }
        let event = self.prop(this, "Event");
        let _ = self.call_named(this, "TriggerEvent", vec![event, Value::Object(None), Value::Object(None)]);
        // CleBanque = Keys(XPC.Pawn.FindInventoryType(class'Keys')): the first Keys carried.
        let mut inv = self.prop(pawn, "Inventory").as_object();
        let mut guard = 0;
        while let Some(i) = inv.filter(|&i| self.coop_object_alive(i)) {
            if self.is_a(i, "Keys") {
                self.set_prop(this, "CleBanque", Value::Object(Some(i)));
                let _ = self.call_named(i, "Destroy", vec![]);
                break;
            }
            inv = self.prop(i, "Inventory").as_object();
            guard += 1;
            if guard > 256 {
                break;
            }
        }
        let _ = self.call_named(this, "GotoState", vec![Value::Name("None".into())]);
        self.log.push("Log: bank key taken back, weapon kept in hand".to_string());
        true
    }
}

#[cfg(test)]
#[path = "../../tests/unit/improved/carrington_cell_test.rs"]
mod carrington_cell_test;

#[cfg(test)]
#[path = "../../tests/unit/improved/held_again_test.rs"]
mod held_again_test;
