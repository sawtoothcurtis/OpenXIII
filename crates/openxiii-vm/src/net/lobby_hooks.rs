//! Improved build only, network co-op in lockstep: the menus' side of the lobby
//! (lockstep_lobby.rs, run by the game window).
//!
//! - The guest's join is held while the host chooses the game: the guest watches the host's
//!   menus, then goes on to its own character screen when the host is there.
//! - On the character screen, the second page is the other machine's player: their choice and
//!   confirmation come from the lobby, this machine's devices never drive it. As in split
//!   screen, the host is player 1 on the left and the guest player 2 on the right.
//! - The chat line and its messages over the menus, as the game draws them during play.
//!
//! Nothing here runs during a game: the lobby ends when the two machines have met.

use crate::canvas::HudDraw;
use crate::character_screen::{Choice, SCREEN_OPTION};
use crate::local_play::{CoopMode, CoopSession};
use crate::Vm;

/// This machine's place in the lobby.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Host,
    Guest,
}

/// A client's travel to the host: URL, travel type, items.
pub type Join = (String, u8, bool);

#[derive(Default)]
pub struct LobbyHooks {
    role: Option<Role>,
    /// Guest: the join chosen on the Co-op page, until the guest leaves the lobby.
    join: Option<Join>,
    /// Guest: the join waits (the guest watches the host's menus).
    held: bool,
    /// Guest: the character screen closes to watch the host's menus again.
    watch_again: bool,
    /// The other player is here (their page shows them).
    pub(crate) present: bool,
}

impl Vm {
    /// The window's lobby, as it runs now (None: no lobby).
    pub fn lobby_set_role(&mut self, role: Option<Role>) {
        self.improved.lobby.role = role;
        if role.is_none() {
            self.improved.lobby.present = false;
        }
    }

    pub(crate) fn lobby_role(&self) -> Option<Role> {
        self.improved.lobby.role
    }

    /// The Co-op page's Host LAN game is chosen (also while the menus come back from the
    /// character screen).
    pub fn lobby_hosting(&self) -> bool {
        crate::lockstep::wanted()
            && (self.local_play().coop.is_some_and(|c| c.mode == CoopMode::LanHost) || self.improved.character_screen.reopen_coop == Some(CoopMode::LanHost))
    }

    /// Host, back in its lobby with the guest who was gone from the game: the last checkpoint is
    /// loaded again for both, as Continue does. False: no checkpoint, the host chooses.
    pub fn lobby_resume(&mut self) -> bool {
        if !self.lobby_hosting() || !self.url.map.to_ascii_lowercase().starts_with("mapmenu") || !self.save_device().is_some_and(|d| d.is_there_a_checkpoint()) {
            return false;
        }
        self.change_local_play(|p| {
            p.coop = Some(CoopSession { mode: CoopMode::LanHost, start: Some(crate::local_play::CoopStart::Continue) });
        });
        self.load_at_checkpoint(0)
    }

    /// Guest: the URL of the join chosen on the Co-op page (None: not joining).
    pub fn lobby_joining(&self) -> Option<&str> {
        self.improved.lobby.join.as_ref().map(|j| j.0.as_str())
    }

    /// Guest: the join waits for the host to reach its character screen.
    pub fn lobby_watching(&self) -> bool {
        self.improved.lobby.held
    }

    /// The travel to a host `join` waits here (True), or goes on to the character screen.
    pub(crate) fn lobby_hold_join(&mut self, join: &Join) -> bool {
        let l = &mut self.improved.lobby;
        if !crate::lockstep::wanted() || l.join.is_some() && !l.held {
            return false;
        }
        l.join = Some(join.clone());
        l.held = true;
        self.client_travel = None;
        self.log.push(format!("Log: Lobby: joining {}, the host chooses the game", join.0));
        true
    }

    /// Guest: the host is on its character screen, this machine goes on to its own.
    pub fn lobby_go_on(&mut self) {
        let l = &mut self.improved.lobby;
        // On the menus only: the character screen being left goes back there first.
        if !l.held || l.watch_again || !self.url.map.to_ascii_lowercase().starts_with("mapmenu") {
            return;
        }
        l.held = false;
        self.client_travel = l.join.clone();
        self.change_local_play(|p| {
            p.coop = Some(CoopSession { mode: CoopMode::LanJoin, start: None });
            p.characters = None;
        });
    }

    /// Guest: the host went back to its menus, this machine watches them again.
    pub fn lobby_watch_again(&mut self) {
        let l = &mut self.improved.lobby;
        if l.join.is_none() || l.held {
            return;
        }
        l.held = true;
        if self.improved.character_screen.on {
            l.watch_again = true;
            self.improved.character_screen.back = true;
        }
    }

    /// Guest: the lobby ended while its character screen was shown. It is left as by its own
    /// "back", its pages closed first (left open, the menus came back as a white page until a
    /// key). False elsewhere, and when the host's menus are watched again (`lobby_watch_again`,
    /// `lobby_meeting_over`).
    pub fn lobby_guest_characters_back(&mut self) -> bool {
        // Not its role: the lobby is already closed here.
        let joining = self.local_play().coop.is_some_and(|c| c.mode == CoopMode::LanJoin);
        let leave = joining && !self.improved.lobby.held && self.improved.character_screen.on;
        if leave {
            self.improved.character_screen.back = true;
        }
        leave
    }

    /// Guest: out of the lobby, back to the Co-op page's Join step.
    pub fn lobby_leave(&mut self) {
        let l = &mut self.improved.lobby;
        l.join = None;
        l.held = false;
        l.watch_again = false;
        if self.improved.character_screen.on {
            self.improved.character_screen.back = true;
        } else {
            self.improved.character_screen.reopen_coop = Some(CoopMode::LanJoin);
            self.network_page_left();
        }
    }

    /// Guest: its meeting or its lobby ended. `again`: the host's menus are watched again;
    /// otherwise the lobby is over, the Co-op page comes back on its Join step.
    pub fn lobby_meeting_over(&mut self, again: bool) {
        let l = &mut self.improved.lobby;
        let joined = l.join.is_some();
        l.held = again && joined;
        l.watch_again = false;
        if joined && !again {
            l.join = None;
            self.improved.character_screen.reopen_coop = Some(CoopMode::LanJoin);
        }
    }

    /// Guest: the join it watches the host's menus with (kept by the window when the two machines
    /// meet, to come back to the host's lobby after the game).
    pub fn lobby_join_kept(&self) -> Option<Join> {
        self.improved.lobby.join.clone()
    }

    /// Guest, back on its menus after a network game its host and it left together: it joins
    /// the host's lobby again with the same travel, and watches the host's menus.
    pub(crate) fn lobby_rejoin(&mut self, join: Join) {
        self.log.push(format!("Log: Lobby: back to the host's lobby at {}", join.0));
        let l = &mut self.improved.lobby;
        l.join = Some(join);
        l.held = true;
        l.watch_again = false;
    }

    /// The two machines met: the lobby is over.
    pub fn lobby_met(&mut self) {
        self.improved.lobby = LobbyHooks::default();
    }

    /// The port the host's lobby and its meeting use.
    pub fn lobby_port(&self) -> u16 {
        crate::coop_address::DEFAULT_PORT
    }

    /// Host: the menus come back on the Co-op page's game step (the wait for the guest given up).
    pub fn lobby_back_to_game_step(&mut self) {
        self.improved.character_screen.reopen_coop = Some(CoopMode::LanHost);
    }

    /// The character screen is left by "back": the Co-op page to open on the menus (None: the
    /// guest watches the host's menus again).
    pub(crate) fn lobby_character_screen_left(&mut self, reopen: Option<CoopMode>) -> Option<CoopMode> {
        let l = &mut self.improved.lobby;
        if std::mem::take(&mut l.watch_again) {
            return None;
        }
        l.join = None;
        l.held = false;
        reopen
    }

    /// The map being loaded is the character screen of a lobby: two pages, side by side.
    pub fn lobby_two_pages(&self, url: &crate::travel::Url) -> bool {
        self.improved.lobby.role.is_some() && url.has_option(SCREEN_OPTION)
    }

    /// Page `p` of the character screen shows the other machine's player.
    pub(crate) fn lobby_remote_page(&self, p: usize) -> bool {
        p == 1 && self.improved.lobby.role.is_some()
    }

    /// The number (from 0) of the player of page `p`: the host is the first one.
    pub(crate) fn lobby_player_number(&self, p: usize) -> usize {
        match self.improved.lobby.role {
            Some(Role::Guest) => 1 - p.min(1),
            _ => p,
        }
    }

    /// This machine is on the character screen, or on its way there.
    pub fn lobby_on_characters(&self) -> bool {
        self.improved.character_screen.on || matches!(self.improved.character_screen.held, Some(crate::character_page::Held::Request { .. }))
    }

    /// This machine's player on the character screen: (character, variant) and ready.
    pub fn lobby_local_choice(&self) -> Option<((u8, u8), bool)> {
        let s = &self.improved.character_screen;
        let c = s.shown.first().filter(|_| s.on)?;
        Some(((c.character as u8, c.variant as u8), s.confirmed.first().copied().unwrap_or(false)))
    }

    /// The other machine's player on the character screen (None: nobody yet): what changed is
    /// shown on their page.
    pub fn lobby_show_remote(&mut self, remote: Option<(Option<(u8, u8)>, bool)>) {
        self.improved.lobby.present = remote.is_some();
        if self.improved.lobby.role.is_none() || !self.improved.character_screen.on || self.improved.character_screen.shown.len() < 2 {
            return;
        }
        let (choice, ready) = remote.unwrap_or((None, false));
        let choice = choice.map(|(c, v)| Choice { character: usize::from(c), variant: usize::from(v) }).filter(|c| c.variant_data().is_some());
        let confirmed = |vm: &Vm| vm.improved.character_screen.confirmed.get(1).copied().unwrap_or(false);
        if let Some(choice) = choice.filter(|&c| c != self.improved.character_screen.shown[1]) {
            if confirmed(self) {
                self.character_page_confirm(1, false);
            }
            if let Some(v) = self.improved.character_screen.variants.get_mut(1).and_then(|v| v.get_mut(choice.character)) {
                *v = choice.variant;
            }
            self.screen_show(1, choice);
        }
        // Ready only with a character known here.
        let ready = ready && choice.is_some();
        if ready != confirmed(self) {
            self.character_page_confirm(1, ready);
        }
    }

    /// The menus' text box that takes the typed characters, if one has the focus.
    pub fn lobby_text_box_focused(&self) -> bool {
        self.cursor_menu(None).is_some_and(|(ctrl, ..)| self.menu_text_field(ctrl).is_some())
    }

    /// Is `key` bound to the chat (Talk, "T" by default) in this player's controls?
    pub fn lobby_talk_key(&mut self, key: u8) -> bool {
        let name = Self::key_name(i32::from(key));
        let bound = self.config.as_mut().and_then(|c| c.get_string("Engine.Input", name, "User"));
        bound.as_deref().and_then(crate::lockstep_chat::talk_binding).is_some()
    }

    /// Over the host's screen on its guest's `w` x `h` window: whose screen it is, a tag of the
    /// character screen's look (white, thin black border, drop shadow) at the top, and this
    /// machine's keys in a smaller one at the bottom.
    pub fn lobby_tag_draws(&mut self, w: f32, h: f32, tag: &str, keys: &str) -> Vec<HudDraw> {
        let mut out = Vec::new();
        for (label, k, bottom) in [(tag, (h / 480.0).max(1.0), false), (keys, (h / 720.0).max(0.75), true)] {
            if label.is_empty() {
                continue;
            }
            let (tiles, tw, th) = self.free_text(MESSAGE_FONT, 0.0, 0.0, label, [0, 0, 0, 255]);
            let (bw, bh) = (((tw + 28.0) * k).round(), ((th + 10.0) * k).round());
            let x = ((w - bw) / 2.0).round();
            let y = if bottom { h - bh - (h * 0.012).round() } else { (h * 0.012).round() };
            let (t, s) = ((k * 1.5).round().max(1.0), (bh * 0.12).round().max(2.0));
            out.push(Vm::rectangle_free(x + s, y + s, x + bw + s, y + bh + s, [0, 0, 0, 255]));
            out.push(Vm::rectangle_free(x, y, x + bw, y + bh, [0, 0, 0, 255]));
            out.push(Vm::rectangle_free(x + t, y + t, x + bw - t, y + bh - t, [255, 255, 255, 255]));
            for mut d in tiles {
                crate::gui::place_scaled(&mut d, k, [(x + 14.0 * k).round(), (y + (bh - th * k) / 2.0).round()]);
                out.push(d);
            }
        }
        out
    }

    /// The open chat line and the messages received, over a `w` x `h` picture: the game's console
    /// line (XIIIConsole, Typing state) and its messages (HudMessage, bottom right), in their
    /// own fonts and colours, at the size the menus have there.
    pub fn lobby_chat_draws(&mut self, w: f32, h: f32, line: Option<&str>, messages: &[(String, f32)]) -> Vec<HudDraw> {
        let mut out = Vec::new();
        let k = (h / 600.0).max(1.0);
        // Colours in B, G, R, A.
        let mut text = |vm: &mut Vm, font: &str, t: &str, x: f32, y: f32, color: [u8; 4]| {
            let (tiles, _, _) = vm.free_text(font, 0.0, 0.0, t, color);
            for mut d in tiles {
                crate::gui::place_scaled(&mut d, k, [x.round(), y.round()]);
                out.push(d);
            }
        };
        let mut y = h * (1.0 - MARGIN);
        for (t, alpha) in messages {
            let lines = wrap(t, w * (1.0 - 2.0 * MARGIN) / 3.0 / k, |t| self.free_text(MESSAGE_FONT, 0.0, 0.0, t, [0; 4]).1);
            let (_, _, th) = self.free_text(MESSAGE_FONT, 0.0, 0.0, "A", [0; 4]);
            y -= (th + 2.0) * k * lines.len() as f32;
            let a = |v: u8| (f32::from(v) * alpha.clamp(0.0, 1.0)) as u8;
            for (i, l) in lines.iter().enumerate() {
                let tw = self.free_text(MESSAGE_FONT, 0.0, 0.0, l, [0; 4]).1;
                let (x, y) = (w * (1.0 - MARGIN) - (4.0 + tw) * k, y + i as f32 * (th + 2.0) * k);
                text(self, MESSAGE_FONT, l, x + k, y + k, [0, 0, 0, a(255)]);
                text(self, MESSAGE_FONT, l, x, y, [255, 255, 80, a(255)]);
            }
        }
        if let Some(line) = line {
            let shown = format!("[( {}_ )]", line.to_uppercase());
            let (_, tw, th) = self.free_text(CONSOLE_FONT, 0.0, 0.0, &shown, [0; 4]);
            let x = ((w - tw * k) / 2.0).round();
            let top = h - (8.0 + th) * k;
            let r = [x - 4.0 * k, top, x + (tw + 6.0) * k, top + (th + 4.0) * k];
            let t = k.round().max(1.0);
            let mut panel = Vec::new();
            panel.extend(self.texture_free("XIIIMenu.HUD.FondMsg", r[0], r[1], r[2], r[3], [100, 128, 128, 180]));
            if panel.is_empty() {
                panel.push(Vm::rectangle_free(r[0], r[1], r[2], r[3], [100, 128, 128, 180]));
            }
            for b in [[r[0], r[1], r[2], r[1] + t], [r[0], r[3] - t, r[2], r[3]], [r[0], r[1] + t, r[0] + t, r[3] - t], [r[2] - t, r[1] + t, r[2], r[3] - t]] {
                panel.push(Vm::rectangle_free(b[0], b[1], b[2], b[3], [200, 255, 255, 128]));
            }
            let y = h - (7.0 + th) * k;
            text(self, CONSOLE_FONT, &shown, x + k, y + k, [0, 0, 0, 255]);
            text(self, CONSOLE_FONT, &shown, x, y, [200, 255, 255, 200]);
            let at = out.len() - 2 * shown.chars().count().min(out.len() / 2);
            out.splice(at..at, panel);
        }
        out
    }
}

/// XIIIBaseHud's RightMargin and DownMargin, its message font, and XIIIConsole's font.
const MARGIN: f32 = 0.07;
const MESSAGE_FONT: &str = "XIIIFonts.PoliceF16";
const CONSOLE_FONT: &str = "XIIIFonts.XIIIConsoleFont";

/// `text` on lines no wider than `max` (HudMessage.ProcessMessage breaks between words).
fn wrap(text: &str, max: f32, mut width: impl FnMut(&str) -> f32) -> Vec<String> {
    let mut lines: Vec<String> = vec![String::new()];
    for word in text.split(' ') {
        let last = lines.last_mut().expect("never empty");
        let longer = if last.is_empty() { word.to_string() } else { format!("{last} {word}") };
        if last.is_empty() || width(&longer) < max {
            *last = longer;
        } else {
            lines.push(word.to_string());
        }
    }
    lines
}

#[cfg(test)]
#[path = "../../tests/unit/net/lobby_hooks_test.rs"]
mod tests;
