//! Lockstep co-op (improved build): each player's in-game menu runs on their own machine only.
//!
//! Every machine runs the whole game, both players included. The menus are scripts of the same
//! game (XIIIRootWindow and its pages), and they used to run on every machine too: the other
//! player's menu was made, ticked and laid out here at their screen size, at every step, and its
//! pages (Video, Enhancements...) ran this machine's own settings code for them. Here a player's
//! in-game menu (their Escape or Start: XIIIPlayerController.ShowMenu, XIIIConsole.ShowTheMenu)
//! opens on their own machine only, outside the game: its random numbers are the drawing's, its
//! keys never go into the player's command, and what it asks of the game itself goes to every
//! machine through that command, run at the same step everywhere:
//! - the menu being open (`PlayerCmd::menu`): the player's bIsInMenu (what the menu's
//!   XIIIRootWindow.UWindows.BeginState / EndState set through SetPause, coop.rs
//!   coop_menu_pause) and their input reset (the menu's ResetInputs);
//! - what its pages ask of the game (`PlayerCmd::menu_acts`): a console command (key bindings,
//!   window and display commands, whose machine part stays that player's own, console.rs), a
//!   travel (Main menu), the checkpoint loaded again (Retry), the keys reset to their defaults.
//!
//! The failure menu (a mission failed: the game's own ShowTheMenu for every player, one menu in
//! the whole window that both players use) stays the game's, on every machine.

use crate::player_input::{IST_PRESS, IST_RELEASE, IST_TYPE};
use crate::types::FuncId;
use crate::value::{ObjId, Value};
use crate::Vm;

/// What the in-game menu's opening is for this machine (`Vm::lockstep_show_the_menu`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShowMenu {
    /// This machine's player's menu: it opens here, outside the game.
    Here,
    /// The other machine's player's menu: it opens there only.
    Elsewhere,
}

/// A console command a menu runs that only reads, or that only this machine's menu needs at
/// once: it runs on this machine as the menu asked. Anything else is the game's.
fn local_only_command(command: &str) -> bool {
    let word = command.split_whitespace().next().unwrap_or("").to_ascii_uppercase();
    // Reads (GETCURRENTRES, GETCOLORDEPTHS...), a binding read (KEYBINDING KEY), a key's name.
    word.starts_with("GET") || word == "KEYBINDING" || word == "KEYNAME"
}

/// The menu keys of a gamepad state (as `coop_pad_input`'s, without the stick's repeat): up,
/// down, left, right, Enter (A), Escape (B or Start), as bits 0 to 5.
pub(crate) fn pad_menu_bits(state: &crate::pad::PadState) -> u8 {
    const STICK: i32 = 16384;
    let b = state.buttons;
    let [lx, ly, ..] = state.axes;
    let keys = [b[10] || ly < -STICK, b[11] || ly > STICK, b[12] || lx < -STICK, b[13] || lx > STICK, b[0], b[1] || b[7]];
    keys.iter().enumerate().fold(0u8, |m, (i, &k)| if k { m | 1 << i } else { m })
}

/// The keys of [`pad_menu_bits`], in bit order.
const PAD_MENU_KEYS: [u8; 6] = [0x26, 0x28, 0x25, 0x27, 0x0D, 0x1B];

impl Vm {
    /// This machine's own menu is running (its random numbers are the drawing's, what it asks of
    /// the game waits for its player's next command).
    pub(crate) fn lockstep_local_scope(&self) -> bool {
        self.lockstep.as_ref().is_some_and(|l| l.local_depth > 0)
    }

    /// Enters this machine's own menu (nested calls allowed): the drawing's random generator.
    /// The result goes to `lockstep_local_end`.
    pub(crate) fn lockstep_local_begin(&mut self) -> bool {
        let seed = self.seed;
        let first = self.lockstep.as_ref().is_some_and(|l| l.local_depth == 0);
        let kept = if first { self.lockstep_menu_kept() } else { Vec::new() };
        let Some(l) = self.lockstep.as_mut() else { return false };
        if first {
            l.pc_kept = kept;
        }
        l.local_depth += 1;
        let swapped = l.game_seed.is_none();
        if swapped {
            l.game_seed = Some(seed);
            self.seed = l.draw_seed;
        }
        swapped
    }

    /// Leaves this machine's own menu (`swapped`: `lockstep_local_begin`'s result).
    pub(crate) fn lockstep_local_end(&mut self, swapped: bool) {
        let last = self.lockstep.as_ref().is_some_and(|l| l.local_depth == 1);
        if last {
            // What the menu wrote on its player's controller and HUD messages is the game's to set.
            let kept = self.lockstep.as_mut().map(|l| std::mem::take(&mut l.pc_kept)).unwrap_or_default();
            for (n, (o, props)) in kept.into_iter().enumerate() {
                if let Some(x) = self.objects.get_mut(o).and_then(|x| x.as_mut()) {
                    for (i, v) in props.into_iter().enumerate() {
                        if i < x.props.len() && x.props[i] != v {
                            x.props[i] = v;
                        }
                    }
                }
            }
        }
        let seed = self.seed;
        let Some(l) = self.lockstep.as_mut() else { return };
        l.local_depth = l.local_depth.saturating_sub(1);
        if swapped {
            if let Some(g) = l.game_seed.take() {
                l.draw_seed = seed;
                self.seed = g;
            }
        }
    }

    /// This machine's player's controller, then each message of its HUD (XIIIBaseHud.HudMsg and
    /// its NextHudMsg chain), with their properties now.
    fn lockstep_menu_kept(&self) -> Vec<(ObjId, Vec<Value>)> {
        let Some(pc) = self.lockstep_own_pc() else { return Vec::new() };
        let mut out = Vec::new();
        let mut objects = vec![pc];
        objects.extend(self.lockstep_hud_messages(pc));
        for o in objects {
            if let Some(x) = self.objects.get(o).and_then(|x| x.as_ref()) {
                out.push((o, x.props.iter().cloned().collect()));
            }
        }
        out
    }

    /// The messages shown on player `pc`'s HUD (XIIIBaseHud.HudMsg, then each NextHudMsg).
    fn lockstep_hud_messages(&self, pc: ObjId) -> Vec<ObjId> {
        let mut out = Vec::new();
        let Some(hud) = self.propr(pc, "myHUD").as_object().filter(|&h| self.alive(h) && self.is_a(h, "XIIIBaseHud")) else { return out };
        let mut m = self.propr(hud, "HudMsg").as_object();
        while let Some(o) = m.filter(|&o| self.alive(o) && !out.contains(&o)) {
            out.push(o);
            m = self.propr(o, "NextHudMsg").as_object();
        }
        out
    }

    /// The in-game menu opened for player `pc`, on every machine at the step of their command:
    /// what its first page does to the game (XIIIMenuInGame.Created: each message of the
    /// player's HUD loses bIsSpecial and ends now, MyMessage.EndOfLife = Level.TimeSeconds).
    /// The page itself runs on the player's machine only, outside the game.
    fn lockstep_menu_opened(&mut self, pc: ObjId) {
        let now = self.level.map_or(0.0, |lv| self.propr(lv, "TimeSeconds").as_float());
        for m in self.lockstep_hud_messages(pc) {
            self.set_prop(m, "bIsSpecial", Value::Bool(false));
            if let Value::Struct(name, mut fields) = self.prop(m, "MyMessage") {
                // HUDLocalizedMessage: Message, Switch, RelatedPRI, OptionalObject, EndOfLife, ...
                if let Some(f) = fields.get_mut(4) {
                    *f = Value::Float(now);
                    self.set_prop(m, "MyMessage", Value::Struct(name, fields));
                }
            }
        }
    }

    /// This machine's player's controller.
    fn lockstep_own_pc(&self) -> Option<ObjId> {
        let rank = self.lockstep.as_ref()?.local_rank?;
        self.coop.players.get(rank).copied().filter(|&pc| self.alive(pc))
    }

    /// GUIController `o` is this machine's player's, with their in-game menu open here: the game
    /// does not see it (its keys, its tick and its drawing are this machine's own).
    pub(crate) fn lockstep_gui_local(&self, o: ObjId) -> bool {
        if !self.lockstep.as_ref().is_some_and(|l| l.local_menu) {
            return false;
        }
        let Some(viewport) = self.lockstep_own_pc().and_then(|pc| self.propr(pc, "Player").as_object()) else { return false };
        self.propr(o, "ViewportOwner").as_object() == Some(viewport) && self.is_a(o, "GUIController")
    }

    /// XIIIConsole.ShowTheMenu(myC) during a step of a lockstep session: a session player's
    /// in-game menu (not the failure menu of an ended game, which is the game's), opened here or
    /// on the other machine. None: as the game does.
    pub(crate) fn lockstep_show_the_menu(&self, f: FuncId, args: &[Option<Value>]) -> Option<ShowMenu> {
        let l = self.lockstep.as_ref()?;
        let function = &self.functions[f];
        if !function.name.eq_ignore_ascii_case("ShowTheMenu") || !self.classes[function.owner].name.eq_ignore_ascii_case("XIIIConsole") {
            return None;
        }
        if !self.engine.client.session_graphics.in_step {
            return None;
        }
        let pc = args.first().and_then(|a| a.as_ref()).and_then(Value::as_object)?;
        let rank = self.coop.players.iter().position(|&p| p == pc)?;
        let game = self.level.and_then(|lv| self.propr(lv, "Game").as_object()).filter(|&g| self.alive(g));
        if game.is_none_or(|g| self.propr(g, "bGameEnded").as_bool()) || self.url.map.to_ascii_lowercase().starts_with("mapmenu") {
            return None;
        }
        Some(if l.local_rank == Some(rank) { ShowMenu::Here } else { ShowMenu::Elsewhere })
    }

    /// After this machine's player's ShowTheMenu ran here: their menu is open here or not (the
    /// same call closes an open menu).
    pub(crate) fn lockstep_menu_shown(&mut self) {
        let open = self.lockstep_own_pc().is_some_and(|pc| self.coop_menu_open(pc));
        let pad = self.lockstep.as_ref().and_then(|l| l.real_pads.as_ref()).map_or(self.pads.states, |r| r.0).iter().flatten().next().map(pad_menu_bits).unwrap_or(0);
        if let Some(l) = self.lockstep.as_mut() {
            if open && !l.local_menu {
                // The buttons held when it opened (Start) are not the menu's.
                l.local_pad_menu = pad;
            }
            l.local_menu = open;
        }
    }

    /// This machine's player's menu is still open here (closed by its own keys or pages).
    fn lockstep_menu_refresh(&mut self) -> bool {
        if !self.lockstep.as_ref().is_some_and(|l| l.local_menu) {
            return false;
        }
        let open = self.lockstep_own_pc().is_some_and(|pc| self.coop_menu_open(pc));
        if let Some(l) = self.lockstep.as_mut() {
            l.local_menu = open;
        }
        open
    }

    /// A key, button, axis or typed character of this machine's player given to their own menu,
    /// here (never to the game).
    fn lockstep_menu_key(&mut self, key: u8, action: u8, value: f32) {
        let Some(viewport) = self.lockstep_own_pc().and_then(|pc| self.propr(pc, "Player").as_object()) else { return };
        let Value::Array(items) = self.prop(viewport, "LocalInteractions") else { return };
        let controllers: Vec<ObjId> = items.iter().filter_map(Value::as_object).filter(|&o| self.alive_object(o) && self.is_a(o, "GUIController")).collect();
        let swapped = self.lockstep_local_begin();
        let kept = std::mem::replace(&mut self.current_viewport, Some(viewport));
        for o in controllers {
            let taken = if action == IST_TYPE { self.gui_controller_key_type(o, key) } else { self.gui_controller_key_event(o, key, action, value) };
            if taken {
                break;
            }
        }
        self.current_viewport = kept;
        self.lockstep_local_end(swapped);
    }

    fn alive_object(&self, o: ObjId) -> bool {
        self.objects.get(o).is_some_and(|x| x.is_some())
    }

    /// This machine's input since the last command, while its player's menu is open here: the
    /// menu takes it (keys, mouse, typed characters, the gamepad's menu keys); what comes after
    /// the menu closed goes on to the game. The Windows mouse moves the menu's cursor at once.
    pub(crate) fn lockstep_menu_input(&mut self, events: Vec<(u8, u8, f32)>, wmouse: Option<(f32, f32)>, pad: Option<&crate::pad::PadState>) -> Vec<(u8, u8, f32)> {
        if !self.lockstep_menu_refresh() {
            return events;
        }
        if let (Some((x, y)), Some(viewport)) = (wmouse, self.lockstep_own_pc().and_then(|pc| self.propr(pc, "Player").as_object())) {
            self.set_prop(viewport, "WindowsMouseX", Value::Float(x));
            self.set_prop(viewport, "WindowsMouseY", Value::Float(y));
        }
        let mut out = Vec::new();
        for (key, action, value) in events {
            if !self.lockstep_menu_refresh() {
                out.push((key, action, value));
                continue;
            }
            self.lockstep_menu_key(key, action, value);
        }
        if let Some(state) = pad {
            let now = pad_menu_bits(state);
            let before = self.lockstep.as_ref().map_or(0, |l| l.local_pad_menu);
            if let Some(l) = self.lockstep.as_mut() {
                l.local_pad_menu = now;
            }
            for (bit, &key) in PAD_MENU_KEYS.iter().enumerate() {
                let (was, is) = (before & (1 << bit) != 0, now & (1 << bit) != 0);
                if was != is && self.lockstep_menu_refresh() {
                    self.lockstep_menu_key(key, if is { IST_PRESS } else { IST_RELEASE }, 0.0);
                }
            }
        }
        out
    }

    /// For this machine's player's next command: their menu's state when it changed, and what
    /// it asked of the game.
    pub(crate) fn lockstep_menu_cmd(&mut self) -> (Option<bool>, Vec<String>) {
        self.lockstep_menu_refresh();
        let Some(l) = self.lockstep.as_mut() else { return (None, Vec::new()) };
        let changed = (l.local_menu != l.menu_sent).then_some(l.local_menu);
        l.menu_sent = l.local_menu;
        (changed, std::mem::take(&mut l.menu_out))
    }

    /// In this machine's own menu: what it asks of the game (`act`) waits for its player's next
    /// command. False outside it (the game runs it now).
    pub(crate) fn lockstep_menu_defer(&mut self, act: String) -> bool {
        if !self.lockstep_local_scope() {
            return false;
        }
        if let Some(l) = self.lockstep.as_mut() {
            l.menu_out.push(act);
        }
        true
    }

    /// In this machine's own menu: console command `command` is the game's (it goes to every
    /// machine with the player's next command). False: it runs here now.
    pub(crate) fn lockstep_menu_console(&mut self, command: &str) -> bool {
        !local_only_command(command) && self.lockstep_menu_defer(format!("exec {command}"))
    }

    /// At a step, player `rank`'s menu opened or closed on their machine (`open`), and what it
    /// asked of the game (`acts`), on every machine.
    pub(crate) fn lockstep_menu_apply(&mut self, rank: usize, open: Option<bool>, acts: Vec<String>) {
        let Some(pc) = self.coop.players.get(rank).copied().filter(|&pc| self.alive(pc)) else { return };
        if let Some(open) = open {
            if let Some(l) = self.lockstep.as_mut() {
                if l.menu_open.len() <= rank {
                    l.menu_open.resize(rank + 1, false);
                }
                l.menu_open[rank] = open;
            }
            // XIIIRootWindow.UWindows BeginState / EndState: the player's bMenuIsActive, and bIsInMenu
            // in a game with several players (no pause); the menu's ResetInputs, for this player.
            self.set_prop(pc, "bIsInMenu", Value::Bool(open));
            if self.is_a(pc, "XIIIPlayerController") {
                self.set_prop(pc, "bMenuIsActive", Value::Bool(open));
            }
            if let Some(slot) = self.viewport_slot_of(pc) {
                self.reset_slot_input(slot);
            }
            if open {
                self.lockstep_menu_opened(pc);
            }
        }
        for act in acts {
            let (word, rest) = act.split_once(' ').unwrap_or((act.as_str(), ""));
            let result = match word {
                // As the menu's own ConsoleCommand (the player's), not a typed cheat.
                "exec" => {
                    let kept = std::mem::replace(&mut self.command_from_pc, true);
                    let r = self.console_command_out(pc, rest);
                    self.command_from_pc = kept;
                    format!("{}", r.0)
                }
                // PlayerController.ClientTravel(URL, TravelType, bItems).
                "travel" => {
                    let mut parts = rest.splitn(3, ' ');
                    let (t, items, url) = (parts.next().unwrap_or("0"), parts.next().unwrap_or("0"), parts.next().unwrap_or(""));
                    let args = vec![Value::Str(url.to_string()), Value::Byte(t.parse().unwrap_or(0)), Value::Bool(items == "1")];
                    format!("{:?}", self.call_named(pc, "ClientTravel", args).map(|_| ()))
                }
                // GUIController.LoadAtCheckpoint(ForceLoadAtMapStart).
                "checkpoint" => format!("{}", self.load_at_checkpoint(rest.parse().unwrap_or(0))),
                // GUIController.ResetKeyboard, from the player's own root window.
                "resetkeys" => {
                    let root = self.propr(pc, "Player").as_object().and_then(|v| match self.prop(v, "LocalInteractions") {
                        Value::Array(items) => items.iter().filter_map(Value::as_object).find(|&o| self.is_a(o, "GUIController")),
                        _ => None,
                    });
                    match root {
                        Some(r) => format!("{:?}", self.call_named(r, "ResetKeyboard", vec![]).map(|_| ())),
                        None => "no menu".into(),
                    }
                }
                _ => "unknown".into(),
            };
            let _ = result;
        }
    }

    /// The in-game menu of player `pc` is open as the game knows it (lockstep co-op: their
    /// commands; otherwise their menu itself).
    pub(crate) fn player_menu_open(&self, pc: ObjId) -> bool {
        match self.lockstep.as_ref() {
            Some(l) if true => self.coop.players.iter().position(|&p| p == pc).is_some_and(|r| l.menu_open.get(r).copied().unwrap_or(false)),
            _ => self.coop_menu_open(pc),
        }
    }

    /// A menu object (pages, controls, styles, fonts, root windows): never the game's.
    pub(crate) fn gui_object(&self, o: ObjId) -> bool {
        ["GUIComponent", "GUIController", "GUIStyles", "GUIFont"].iter().any(|c| self.is_a(o, c))
    }
}

