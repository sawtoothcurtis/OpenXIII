use openxiii_vm::lobby_hooks::Role as LobbyRole;
use openxiii_vm::lockstep_chat::{ChatEffect, ChatLine};
use openxiii_vm::lockstep_lobby::{Game as LobbyGame, LobbyEvent, LobbyLink, Phase};
use openxiii_vm::lockstep_lobby_screen as lobby_screen;

/// Time between two pictures of the host's menus sent to its guest.
const SCREEN_EVERY: Duration = Duration::from_millis(50);
/// XIIILocalMessage's Lifetime, and the end of it during which HudMessage fades out (seconds).
const MESSAGE_LIFE: f32 = 4.0;
const MESSAGE_FADE: f32 = 0.25;
/// HudMessage's MAXDISPLAYEDMESSAGES.
const MESSAGES_MAX: usize = 7;
/// The Co-op page may forget the host's choice for a moment while the menu map loads again.
const HOST_GRACE: Duration = Duration::from_secs(1);
/// A host's port still taken (an earlier game closing) is tried again after this.
const PORT_RETRY: Duration = Duration::from_secs(2);

/// This machine's place in the lobby a network game came from, to go back to it together when
/// that game is left from an in-game menu.
#[derive(Clone, Debug)]
pub(crate) struct LobbyReturn {
    pub(crate) host: bool,
    /// Guest: its travel to the host.
    pub(crate) join: Option<openxiii_vm::lobby_hooks::Join>,
}

/// The network co-op lobby of this machine (openxiii-vm: lockstep_lobby.rs, lobby_hooks.rs).
#[derive(Default)]
pub(crate) struct LobbyPlay {
    link: Option<LobbyLink>,
    chat: ChatLine,
    messages: Vec<(String, Instant)>,
    sums: lobby_screen::TextureSums,
    /// Guest: the host's screen.
    screen: Option<lobby_screen::Screen>,
    /// Host: the last screen given, and when.
    shown: Vec<u8>,
    shown_at: Option<Instant>,
    /// Host: the textures this guest was given, or being packed on another thread.
    textures: std::collections::HashMap<u64, Option<std::thread::JoinHandle<Vec<u8>>>>,
    not_hosting: Option<Instant>,
    port_taken: Option<Instant>,
    /// The lobby kept going by another thread while a map loads.
    loading: Option<openxiii_vm::lockstep_lobby::KeepAlive>,
}

impl LobbyPlay {
    fn message(&mut self, text: String) {
        if self.messages.len() >= MESSAGES_MAX {
            self.messages.remove(0);
        }
        self.messages.push((text, Instant::now()));
    }

    /// The names of this machine's player and the other one, told apart as in the game's chat.
    fn names(&self) -> (String, String) {
        let Some(l) = self.link.as_ref().map(|l| &l.lobby) else { return Default::default() };
        let (first, second) = if l.is_host() { (&l.local.name, &l.other.name) } else { (&l.other.name, &l.local.name) };
        let names = openxiii_vm::lockstep_chat::chat_names(&[Some(first.clone()), Some(second.clone())]);
        let name = |i: usize| names[i].clone().unwrap_or_else(|| format!("Player {}", i + 1));
        if l.is_host() {
            (name(0), name(1))
        } else {
            (name(1), name(0))
        }
    }

    fn say(&mut self, line: &str) {
        let Some((command, text)) = line.split_once(' ') else { return };
        if !command.eq_ignore_ascii_case("Say") && !command.eq_ignore_ascii_case("TeamSay") || text.trim().is_empty() {
            return;
        }
        let name = self.names().0;
        if let Some(l) = self.link.as_mut().filter(|l| l.lobby.connected()) {
            l.lobby.say(text);
            self.message(format!("{name}: {text}"));
        }
    }

    /// Host: the textures its guest lacks, packed on their own threads (a large one takes a
    /// while), then given.
    fn give_textures(&mut self) {
        let Some(link) = self.link.as_mut() else { return };
        for sum in std::mem::take(&mut link.lobby.wanted) {
            if self.textures.contains_key(&sum) {
                continue;
            }
            let Some((mips, fine)) = lobby_screen::texture_to_send(sum, &self.sums) else { continue };
            let packing = std::thread::Builder::new().name("lobby texture".into()).spawn(move || lobby_screen::pack_texture(sum, &mips, fine));
            self.textures.insert(sum, packing.ok());
        }
        for packing in self.textures.values_mut() {
            if packing.as_ref().is_some_and(|p| p.is_finished()) {
                if let Some(Ok(data)) = packing.take().map(|p| p.join()) {
                    link.lobby.give_texture(data);
                }
            }
        }
    }
}

impl crate::App {
    /// Once a frame, and before a load: the lobby opens and closes with the Co-op page's choice,
    /// hears the other machine and tells it what this one does.
    pub(crate) fn lobby_frame(&mut self) {
        // A load under way (its warm-up runs a frame): the lobby's thread keeps it until the end.
        if self.viewer.lobby.loading.is_some() {
            return;
        }
        let meeting = self.lockstep_meeting.as_ref().map(|m| m.guest);
        let Some(g) = self.game.as_mut() else { return };
        if self.lockstep.is_some() || self.lockstep_intro.is_some() {
            // The two machines met: the lobby is over on both, nothing to say.
            if let Some(link) = self.viewer.lobby.link.take() {
                self.viewer.lobby_session = Some(LobbyReturn { host: link.lobby.is_host(), join: g.vm.lobby_join_kept() });
                self.viewer.lobby = LobbyPlay::default();
                g.vm.lobby_met();
            }
            return;
        }
        let lobby = &mut self.viewer.lobby;
        let hosting = g.vm.lobby_hosting() || meeting == Some(false);
        let joining = g.vm.lobby_joining().map(str::to_string);
        lobby.not_hosting = if hosting { None } else { lobby.not_hosting.or_else(|| Some(Instant::now())) };
        let over = match lobby.link.as_ref().map(|l| l.lobby.is_host()) {
            Some(true) => joining.is_some() || lobby.not_hosting.is_some_and(|t| t.elapsed() > HOST_GRACE),
            Some(false) => joining.is_none(),
            None => false,
        };
        if over {
            eprintln!("lobby: over (hosting {hosting}, joining {})", joining.is_some());
            self.lobby_close();
            return;
        }
        if lobby.link.is_none() && meeting.is_none() && (hosting || joining.is_some()) && lobby.port_taken.is_none_or(|t| t.elapsed() > PORT_RETRY) {
            let name = g.vm.coop_chat_name();
            let mods = mods_in_use(&self.options.game);
            let data = DataParts::read(&self.options.game, &mods.common);
            let game = LobbyGame { build: BUILD_ID.into(), checksum: data.checksum(), parts: data.parts(), mods: mods.wire() };
            let link = match &joining {
                Some(url) => {
                    let url = openxiii_vm::travel::Url::parse(None, url, openxiii_vm::travel::TRAVEL_ABSOLUTE);
                    let port = url.port.filter(|&p| p > 0).map_or(PORT, |p| p as u16);
                    match std::net::ToSocketAddrs::to_socket_addrs(&(url.host.as_str(), port)).ok().and_then(|mut a| a.find(|x| x.is_ipv4())) {
                        Some(addr) => LobbyLink::join(addr, game, &name),
                        None => Err("the host's address is not valid".to_string()),
                    }
                }
                None => LobbyLink::host(g.vm.lobby_port(), game, &name),
            };
            match link {
                Ok(mut l) => {
                    eprintln!("lobby: open ({}), port {}", if joining.is_some() { "joining" } else { "hosting" }, l.port());
                    if joining.is_none() {
                        l.call_guests(openxiii_vm::coop_page::guest_addresses());
                    }
                    *lobby = LobbyPlay { link: Some(l), ..Default::default() };
                }
                Err(e) if joining.is_some() => {
                    g.vm.lobby_meeting_over(false);
                    self.lockstep_fail(&e);
                    return;
                }
                // The start of the game tells it if the port is still taken then.
                Err(e) => {
                    eprintln!("lobby: {e}");
                    lobby.port_taken = Some(Instant::now());
                }
            }
        }
        let Some(link) = lobby.link.as_mut() else {
            g.vm.lobby_set_role(None);
            return;
        };
        let host = link.lobby.is_host();
        g.vm.lobby_set_role(Some(if host { LobbyRole::Host } else { LobbyRole::Guest }));
        // What this machine does now.
        let phase = match meeting {
            Some(_) => Phase::Meeting,
            None if g.vm.lobby_on_characters() => Phase::Characters,
            None => Phase::Menus,
        };
        let local = &mut link.lobby.local;
        local.phase = phase;
        (local.choice, local.ready) = match phase {
            Phase::Menus => (None, false),
            Phase::Characters => g.vm.lobby_local_choice().map_or((None, false), |(c, ready)| (Some(c), ready)),
            Phase::Meeting => (Some(g.vm.local_play().characters.map_or((0, 0), |c| c[0])), true),
        };
        link.meeting = meeting.is_some();
        let events = link.poll();
        let (connected, waited) = (link.lobby.connected(), link.lobby.silence(link.now()));
        let peer = link.lobby.peer();
        let lang = g.vm.text_language().to_string();
        let mut failed = None;
        for e in events {
            use openxiii_vm::added_text::{fill, text, Text};
            match e {
                LobbyEvent::Arrived => {
                    eprintln!("lobby: the other machine is here");
                    // Kept: a host joined is asked directly next time, a guest that came is called.
                    match (&joining, peer) {
                        (Some(url), _) => openxiii_vm::coop_page::keep_joined_address(url),
                        (None, Some(std::net::SocketAddr::V4(p))) => openxiii_vm::coop_page::keep_guest_address(*p.ip()),
                        _ => {}
                    }
                    lobby.shown.clear();
                    lobby.textures.clear();
                    if host {
                        let name = lobby.names().1;
                        lobby.message(fill(text(&lang, Text::LanPlayerJoined), &[&name]));
                    }
                }
                LobbyEvent::Left if host => {
                    eprintln!("lobby: the other machine left");
                    lobby.chat = ChatLine::default();
                }
                LobbyEvent::Left => failed = Some("the other player left".to_string()),
                LobbyEvent::Refused(why) => failed = Some(why),
                LobbyEvent::Chat(line) => {
                    let name = lobby.names().1;
                    lobby.message(format!("{name}: {line}"));
                }
                LobbyEvent::Screen(b) => {
                    if let Some(s) = lobby_screen::unpack_screen(&b) {
                        lobby.screen = Some(s);
                    }
                }
                LobbyEvent::Texture(b) => {
                    lobby_screen::take_texture(&b);
                }
            }
        }
        if !host && !connected && waited > MEET_WAIT as f64 {
            failed = Some("the host does not answer".to_string());
        }
        if let Some(why) = failed {
            eprintln!("lobby: {why}");
            if let Some(m) = self.lockstep_meeting.take() {
                m.meeting.cancel();
            }
            self.lockstep_fail(&why);
            return;
        }
        if host {
            lobby.give_textures();
        }
        let Some(other) = lobby.link.as_ref().filter(|_| connected).map(|l| l.lobby.other.clone()) else {
            g.vm.lobby_show_remote(None);
            return;
        };
        // The other player's page: once they are on their character screen, or past it.
        let here = other.phase != Phase::Menus;
        let waits = other.phase == Phase::Meeting;
        let choice = other.choice.or(waits.then_some((0, 0)));
        g.vm.lobby_show_remote(here.then_some((choice, other.ready || waits)));
        if host {
            if std::mem::take(&mut self.viewer.rejoin_resumes) {
                eprintln!("lobby: the guest is back, the game goes on from the last checkpoint: {}", g.vm.lobby_resume());
            }
            return;
        }
        // The guest goes where its host is.
        if here {
            g.vm.lobby_go_on();
        } else if !g.vm.lobby_watching() {
            if let Some(m) = self.lockstep_meeting.take() {
                m.meeting.cancel();
                self.lobby_watch_after_meeting();
            } else {
                g.vm.lobby_watch_again();
            }
        }
    }

    /// Guest, its meeting over because the host went back to its menus: they are watched again.
    fn lobby_watch_after_meeting(&mut self) {
        self.lockstep_title("");
        if let Some(g) = self.game.as_mut() {
            g.vm.lobby_meeting_over(true);
        }
        self.lockstep_menus_back();
    }

    /// Host, at each frame its game waits for its guest (`waiting`): the game is listed on the
    /// Join pages and the guests are called, as in the lobby. A guest who joins takes both
    /// machines to the host's lobby, from where the game goes on at its last checkpoint.
    pub(crate) fn rejoin_frame(&mut self, waiting: bool) {
        let net = self.lockstep.as_mut().and_then(|r| r.host_session());
        let Some(session) = net.filter(|_| waiting) else {
            if self.viewer.rejoin.take().is_some() {
                eprintln!("lobby: the game goes on, not listed any more");
            }
            return;
        };
        let came = session.visitors();
        if self.viewer.rejoin.is_none() {
            // (What came before the wait is old: the lobby's own last datagrams.)
            let Some(sock) = session.socket() else { return };
            let Some(g) = self.game.as_mut() else { return };
            let mods = mods_in_use(&self.options.game);
            let data = DataParts::read(&self.options.game, &mods.common);
            let game = LobbyGame { build: BUILD_ID.into(), checksum: data.checksum(), parts: data.parts(), mods: mods.wire() };
            let mut link = LobbyLink::over(sock, game, &g.vm.coop_chat_name());
            eprintln!("lobby: the guest is gone, the game in progress is listed, port {}", link.port());
            link.call_guests(openxiii_vm::coop_page::guest_addresses());
            self.viewer.rejoin = Some(link);
            return;
        }
        let Some(link) = self.viewer.rejoin.as_mut() else { return };
        for (b, from) in came {
            if link.lobby.welcomes(&b) {
                eprintln!("lobby: the guest at {from} joins the game in progress again");
                self.viewer.rejoin = None;
                self.viewer.rejoin_resumes = true;
                self.lockstep_to_lobby("");
                return;
            }
            link.feed(&b, from);
        }
        link.poll();
    }

    /// Host: the session ends here, back to its lobby (listed, waiting for a guest).
    fn lockstep_to_lobby(&mut self, why: &str) {
        self.viewer.rejoin = None;
        self.lockstep_end(why);
        self.lockstep_menus_back();
        self.viewer.lobby_session = None;
        self.viewer.lobby_return = Some(LobbyReturn { host: true, join: None });
    }

    /// Host whose guest was lost (its game closed, its network gone): told, and back in its
    /// lobby, where the guest can join again. False: this machine is the guest.
    fn lockstep_lost_guest(&mut self, why: &str) -> bool {
        if self.lockstep.as_mut().and_then(|r| r.host_session()).is_none() {
            return false;
        }
        self.viewer.rejoin_resumes = true;
        self.lockstep_to_lobby(why);
        self.viewer.lockstep_notice = Some(lockstep_reason(why));
        true
    }

    pub(crate) fn lobby_open(&self) -> bool {
        self.viewer.lobby.link.is_some() || self.viewer.lobby.loading.is_some()
    }

    /// A map load starts (the frames stop until it ends): the lobby goes on on another thread.
    pub(crate) fn lobby_load_start(&mut self) {
        // A meeting or a session reads the same socket: another reader would take their
        // datagrams (the lobby is over, or the meeting hands its datagrams over).
        if self.lockstep.is_some() || self.lockstep_intro.is_some() || self.lockstep_meeting.is_some() {
            return;
        }
        let lobby = &mut self.viewer.lobby;
        if lobby.loading.is_none() {
            lobby.loading = lobby.link.take().map(LobbyLink::keep_alive);
        }
    }

    /// The map load ended: the lobby is this thread's again.
    pub(crate) fn lobby_load_end(&mut self) {
        let lobby = &mut self.viewer.lobby;
        if let Some(k) = lobby.loading.take() {
            lobby.link = k.end();
        }
    }

    /// This machine leaves the lobby.
    pub(crate) fn lobby_close(&mut self) {
        self.lobby_load_end();
        if let Some(l) = std::mem::take(&mut self.viewer.lobby).link {
            eprintln!("lobby: closed");
            l.leave();
        }
        if let Some(g) = self.game.as_mut() {
            g.vm.lobby_set_role(None);
        }
    }

    /// The meeting or the lobby ended without a game (given up, refused, no answer): the Co-op
    /// page comes back on the host's game step, or on the guest's Join step.
    fn lobby_stopped(&mut self) {
        let Some(host) = self.viewer.lobby.link.as_ref().map(|l| l.lobby.is_host()) else { return };
        let Some(g) = self.game.as_mut() else { return };
        if host {
            g.vm.lobby_back_to_game_step();
        } else {
            g.vm.lobby_meeting_over(false);
            self.lobby_close();
        }
    }

    /// The lobby's socket for the meeting that follows it (None: no lobby of that side).
    fn lobby_socket(&mut self, guest: bool) -> Option<std::net::UdpSocket> {
        let link = self.viewer.lobby.link.as_mut().filter(|l| l.lobby.is_host() != guest)?;
        link.meeting = true;
        link.socket().ok()
    }

    /// The lobby's datagrams the meeting read.
    fn lobby_feed(&mut self) {
        let Some(m) = self.lockstep_meeting.as_mut() else { return };
        for (b, from) in m.meeting.take_lobby() {
            if let Some(l) = self.viewer.lobby.link.as_mut() {
                l.feed(&b, from);
            }
        }
    }

    /// Guest: its meeting ended because the host gave its own up, the lobby going on: the host's
    /// menus are watched again. False: a real failure.
    fn lobby_host_gave_up(&mut self, why: &str) -> bool {
        let goes_on = why.contains("other player left") && self.viewer.lobby.link.as_ref().is_some_and(|l| !l.lobby.is_host() && l.lobby.connected());
        if goes_on {
            self.lobby_watch_after_meeting();
        }
        goes_on
    }

    /// Guest: the lobby ended on its character screen, left as by its own "back".
    pub(crate) fn lobby_guest_characters_back(&mut self) -> bool {
        self.game.as_mut().is_some_and(|g| g.vm.lobby_guest_characters_back())
    }

    /// The guest watches the host's menus, or waits for the host's answer: its devices move
    /// nothing.
    pub(crate) fn lobby_watching(&self) -> bool {
        self.game.as_ref().is_some_and(|g| g.vm.lobby_watching())
    }

    /// The gamepads are at rest for the game: watching, or the chat line open.
    pub(crate) fn lobby_has_pads(&self) -> bool {
        self.lobby_watching() || self.viewer.lobby.chat.open
    }

    /// The two machines are connected: their players can write to each other.
    #[cfg(target_os = "android")]
    pub(crate) fn lobby_chat_ready(&self) -> bool {
        self.viewer.lobby.link.as_ref().is_some_and(|l| l.lobby.connected())
    }

    /// The open chat line.
    pub(crate) fn lobby_chat_line(&self) -> Option<&ChatLine> {
        Some(&self.viewer.lobby.chat).filter(|c| c.open)
    }

    /// The phone's Chat button: the line opens, typed on the phone's keyboard.
    #[cfg(target_os = "android")]
    pub(crate) fn lobby_chat_from_panel(&mut self) {
        if self.lobby_chat_ready() && !self.viewer.lobby.chat.open {
            self.viewer.lobby.chat.open_from_panel();
        }
    }

    /// Android Back over the open line: dropped. False: no line open.
    #[cfg(target_os = "android")]
    pub(crate) fn lobby_chat_drop(&mut self) -> bool {
        let open = self.viewer.lobby.chat.open;
        if open {
            self.viewer.lobby.chat.drop_line();
        }
        open
    }

    /// A key (Windows virtual-key code) and the characters it typed. True: taken, the game does
    /// not see it (a release always goes on: the game may have seen the press).
    pub(crate) fn lobby_key(&mut self, vk: u8, pressed: bool, repeat: bool, text: Option<&str>) -> bool {
        let watching = self.lobby_watching();
        let lobby = &mut self.viewer.lobby;
        let connected = lobby.link.as_ref().is_some_and(|l| l.lobby.connected());
        if !pressed || !watching && !connected {
            return false;
        }
        if lobby.chat.open {
            let effect = lobby.chat.key_event(vk, openxiii_vm::player_input::IST_PRESS);
            for ch in text.into_iter().flat_map(str::chars).filter(|&c| (c as u32) < 256) {
                lobby.chat.key_type(ch as u32 as u8);
            }
            if let ChatEffect::Send(line) = effect {
                lobby.say(&line);
            }
            return true;
        }
        let Some(g) = self.game.as_mut() else { return false };
        if connected && !repeat && g.vm.lobby_talk_key(vk) && (watching || !g.vm.lobby_text_box_focused()) {
            lobby.chat.open(false);
            // The character of that key, which the line skips.
            lobby.chat.key_type(vk);
            return true;
        }
        if watching && vk == 0x1B {
            g.vm.lobby_leave();
        }
        watching
    }

    /// Over the picture: whose screen it is, the chat line and the messages.
    pub(crate) fn lobby_overlay(&mut self, w: f32, h: f32) -> Vec<openxiii_vm::canvas::HudDraw> {
        use openxiii_vm::added_text::{text, Text};
        let watching = self.lobby_watching() && self.viewer.lobby.screen.is_some();
        let lobby = &mut self.viewer.lobby;
        let Some(g) = self.game.as_mut().filter(|_| lobby.link.is_some()) else { return Vec::new() };
        let mut out = Vec::new();
        if watching {
            let lang = g.vm.text_language().to_string();
            // The chat line takes the place of the keys.
            let keys = if cfg!(target_os = "android") { Text::LobbyGuestTouch } else { Text::LobbyGuestKeys };
            let keys = if lobby.chat.open { "" } else { text(&lang, keys) };
            out.extend(g.vm.lobby_tag_draws(w, h, text(&lang, Text::LobbyHostScreen), keys));
        }
        lobby.messages.retain(|(_, at)| at.elapsed().as_secs_f32() < MESSAGE_LIFE);
        let messages: Vec<(String, f32)> = lobby.messages.iter().map(|(t, at)| (t.clone(), (MESSAGE_LIFE - at.elapsed().as_secs_f32()) / MESSAGE_FADE)).collect();
        let line = lobby.chat.open.then_some(lobby.chat.typed.as_str());
        if line.is_some() || !messages.is_empty() {
            out.extend(g.vm.lobby_chat_draws(w, h, line, &messages));
        }
        out
    }

}

impl crate::ViewerState {
    /// The menus' list `quads`, about to be drawn: shown to the guest (host), or replaced by the
    /// host's (guest).
    pub(crate) fn lobby_screen(&mut self, g: &mut game::Game, (w, h): (u32, u32), quads: &mut Vec<openxiii_vm::canvas::HudDraw>) {
        let lobby = &mut self.lobby;
        let Some(link) = lobby.link.as_mut().filter(|l| l.lobby.connected()) else { return };
        if link.lobby.is_host() {
            let watched = link.lobby.local.phase == Phase::Menus && link.lobby.other.phase == Phase::Menus;
            // No page yet (the menus coming back): the guest keeps the last one.
            if !watched || quads.is_empty() || !link.lobby.screen_idle() || lobby.shown_at.is_some_and(|t| t.elapsed() < SCREEN_EVERY) {
                return;
            }
            lobby.shown_at = Some(Instant::now());
            let data = lobby_screen::pack_screen(w, h, quads, &mut lobby.sums);
            if data != lobby.shown {
                lobby.shown = data.clone();
                link.lobby.show_screen(data);
            }
            return;
        }
        if !g.vm.lobby_watching() {
            return;
        }
        let Some(screen) = lobby.screen.as_ref() else { return };
        let (draws, missing) = screen.draws(w as f32, h as f32, &mut lobby.sums);
        link.lobby.wanted = missing;
        *quads = draws;
        // A light grey veil: these menus are the host's, not this player's.
        quads.push(lobby_screen::solid([0.0, 0.0, w as f32, h as f32], [128, 128, 128, 90]));
    }
}
