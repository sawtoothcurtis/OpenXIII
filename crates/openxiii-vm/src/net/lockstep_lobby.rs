//! Network co-op in lockstep, improved build: the lobby, from the moment the host chooses "Host
//! LAN game" to the meeting of the two machines (lockstep_meet.rs).
//!
//! The host's port is open from that moment: its game is listed on the Join page at once and a
//! guest can connect while the host still chooses the game. The guest is then shown the host's
//! menus (the list of what the host draws, lockstep_lobby_screen.rs), both machines show the
//! other player's character on the character screen, and both players can write to each other.
//! The meeting takes the lobby's own socket over: the guest connects once.
//!
//! Nothing here is part of the simulation: no session exists yet, and none of it goes into the
//! state fingerprint.
//!
//! [`Lobby`] makes and reads datagrams; [`LobbyLink`] puts it on a socket.

use std::collections::VecDeque;
use std::net::{SocketAddr, UdpSocket};
use std::time::Instant;

use crate::lockstep::{put_bytes, Reader, MAGIC, PROTOCOL};
use crate::lockstep_find::{call_datagram, here_datagram, is_find, Listing, GUEST_FIND_PORT, GUEST_LOBBY_PORT};
use std::net::Ipv4Addr;
use crate::lockstep_meet::refusal;
use crate::lockstep_pace::{chunks_past, Pace, PacedStream};

pub(crate) const KIND_LOBBY: u8 = 10;

const SUB_HELLO: u8 = 1;
const SUB_REFUSE: u8 = 2;
const SUB_STATE: u8 = 3;
const SUB_LEAVE: u8 = 4;
const SUB_BULK: u8 = 5;
const SUB_BULK_ACK: u8 = 6;

/// Bytes of a screen or texture in one datagram.
const CHUNK: usize = 1000;
/// Largest screen or texture accepted (compressed).
const BULK_MAX: usize = 32 * 1024 * 1024;
/// Time between two state datagrams (seconds); a change is sent at once.
const STATE_EVERY: f64 = 0.1;
/// Time between two requests of a guest not answered yet (seconds).
const HELLO_EVERY: f64 = 0.25;
/// A machine not heard from for this long is gone: longer than the load of the character screen,
/// during which a machine says nothing.
const SILENCE: f64 = 30.0;
/// Chat lines in one state datagram.
const LINES_PER_STATE: usize = 2;
/// Longest chat line (the console's own limit, in characters).
const LINE_MAX: usize = 240;
/// Textures asked for in one state datagram.
const WANTED_MAX: usize = 8;

/// What a machine shows now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// The menus (the guest watches the host's).
    #[default]
    Menus,
    /// The character screen.
    Characters,
    /// The game is chosen and this machine waits for the meeting.
    Meeting,
}

impl Phase {
    fn from_u8(v: u8) -> Phase {
        match v {
            1 => Phase::Characters,
            2 => Phase::Meeting,
            _ => Phase::Menus,
        }
    }
}

/// One player, as the other machine sees them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Side {
    pub phase: Phase,
    pub name: String,
    /// Character and variant shown on the character screen (roster indices), once there.
    pub choice: Option<(u8, u8)>,
    pub ready: bool,
}

/// What the two machines must have in common, as the meeting compares it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Game {
    pub build: String,
    pub checksum: u64,
    pub parts: String,
    pub mods: String,
}

/// What happened, for the game window.
#[derive(Clone, Debug, PartialEq)]
pub enum LobbyEvent {
    /// The other machine is in the lobby.
    Arrived,
    /// The other machine left, or is no longer heard.
    Left,
    /// Guest: the host refused this game (its reason, as the meeting's).
    Refused(String),
    /// A line from the other player.
    Chat(String),
    /// Guest: a picture of the host's screen (compressed list).
    Screen(Vec<u8>),
    /// Guest: a texture asked for (compressed).
    Texture(Vec<u8>),
}

/// Streams of the host to its guest: the screen, and the textures its own files lack.
const STREAM_SCREEN: usize = 0;
const STREAM_TEXTURE: usize = 1;

/// A large piece being sent, in chunks.
#[derive(Default)]
struct Sending {
    id: u32,
    data: Vec<u8>,
    stream: PacedStream,
    active: bool,
}

impl Sending {
    fn start(&mut self, data: Vec<u8>) {
        let stream = PacedStream::new(data.len().div_ceil(CHUNK));
        *self = Sending { id: self.id + 1, data, stream, active: true };
    }
}

/// A large piece being received.
#[derive(Default)]
struct Receiving {
    id: u32,
    total: usize,
    chunks: Vec<Option<Vec<u8>>>,
    contiguous: usize,
    done: bool,
}

pub struct Lobby {
    host: bool,
    /// This machine's number in this lobby, and the other's once known: a datagram of an earlier
    /// lobby is told apart.
    id: u32,
    other_id: u32,
    peer: Option<SocketAddr>,
    connected: bool,
    closed: bool,
    game: Game,
    pub local: Side,
    pub other: Side,
    listing: Option<Listing>,
    sent_local: Option<Side>,
    last_state: f64,
    last_hello: f64,
    last_heard: f64,
    seq: u32,
    heard_seq: u32,
    /// Lines the other machine has not acknowledged, with their numbers.
    lines: VecDeque<(u32, String)>,
    next_line: u32,
    heard_line: u32,
    ack_due: bool,
    sending: [Sending; 2],
    pace: Pace,
    receiving: [Receiving; 2],
    bulk_ack_due: [bool; 2],
    next_screen: Option<Vec<u8>>,
    textures: VecDeque<Vec<u8>>,
    /// Guest: checksums of the textures it lacks. Host: those the guest asks for.
    pub wanted: Vec<u64>,
    events: Vec<LobbyEvent>,
    out: Vec<(Vec<u8>, SocketAddr)>,
    /// The log: the addresses whose first lobby datagram was written down.
    heard_from: Vec<SocketAddr>,
    /// Guest: "no answer" written down once.
    no_answer_told: bool,
}

/// Guest: the log says it heard nothing from the host after this long (seconds).
const NO_ANSWER_AFTER: f64 = 10.0;
/// The log: the addresses whose first datagram is written down, at most.
const HEARD_FROM_MAX: usize = 16;

impl Lobby {
    fn new(host: bool, id: u32, game: Game, name: &str) -> Lobby {
        Lobby {
            host,
            id: id.max(1),
            other_id: 0,
            peer: None,
            connected: false,
            closed: false,
            game,
            local: Side { name: name.to_string(), ..Side::default() },
            other: Side::default(),
            listing: None,
            sent_local: None,
            last_state: f64::NEG_INFINITY,
            last_hello: f64::NEG_INFINITY,
            last_heard: 0.0,
            seq: 0,
            heard_seq: 0,
            lines: VecDeque::new(),
            next_line: 1,
            heard_line: 0,
            ack_due: false,
            sending: Default::default(),
            pace: Pace::default(),
            receiving: Default::default(),
            bulk_ack_due: [false; 2],
            next_screen: None,
            textures: VecDeque::new(),
            wanted: Vec::new(),
            events: Vec::new(),
            out: Vec::new(),
            heard_from: Vec::new(),
            no_answer_told: false,
        }
    }

    /// The log: the first lobby datagram from `from` (once per address).
    fn note_heard(&mut self, from: SocketAddr, what: &str, bytes: usize) {
        if self.heard_from.len() < HEARD_FROM_MAX && !self.heard_from.contains(&from) {
            self.heard_from.push(from);
            eprintln!("lobby: first datagram from {from} ({what}, {bytes} bytes)");
        }
    }

    /// The host's lobby, listed on the Join page under `name` at `port`.
    pub fn host(id: u32, game: Game, name: &str, port: u16) -> Lobby {
        let listing = Listing { id: u64::from(id.max(1)), name: name.to_string(), map: String::new(), port, build: game.build.clone(), checksum: game.checksum };
        let mut l = Lobby::new(true, id, game, name);
        l.listing = Some(listing);
        l
    }

    /// A guest's lobby, asking the host at `addr`.
    pub fn join(id: u32, game: Game, name: &str, addr: SocketAddr, now: f64) -> Lobby {
        let mut l = Lobby::new(false, id, game, name);
        l.peer = Some(addr);
        l.last_heard = now;
        l
    }

    pub fn is_host(&self) -> bool {
        self.host
    }

    /// The other machine is here.
    pub fn connected(&self) -> bool {
        self.connected
    }

    /// The other machine's address, once it is here.
    pub fn peer(&self) -> Option<SocketAddr> {
        self.peer.filter(|_| self.connected)
    }

    fn head(&self, sub: u8) -> Vec<u8> {
        let mut b = MAGIC.to_vec();
        b.push(KIND_LOBBY);
        b.extend_from_slice(&PROTOCOL.to_le_bytes());
        b.push(sub);
        b.extend_from_slice(&self.id.to_le_bytes());
        b.extend_from_slice(&self.other_id.to_le_bytes());
        b
    }

    fn send(&mut self, b: Vec<u8>) {
        if let Some(p) = self.peer {
            self.out.push((b, p));
        }
    }

    /// A line this player wrote.
    pub fn say(&mut self, text: &str) {
        let text: String = text.chars().filter(|c| !c.is_control()).take(LINE_MAX).collect();
        if !self.connected || text.trim().is_empty() {
            return;
        }
        self.lines.push_back((self.next_line, text));
        self.next_line += 1;
        self.last_state = f64::NEG_INFINITY;
    }

    /// Host: the screen as drawn now. Only the latest one goes once the one under way arrived.
    pub fn show_screen(&mut self, data: Vec<u8>) {
        if self.connected {
            self.next_screen = Some(data);
        }
    }

    /// Host: the last screen given has reached the guest.
    pub fn screen_idle(&self) -> bool {
        self.next_screen.is_none() && !self.sending[STREAM_SCREEN].active
    }

    /// Host: a texture the guest asked for.
    pub fn give_texture(&mut self, data: Vec<u8>) {
        if self.connected {
            self.textures.push_back(data);
        }
    }

    /// This machine leaves the lobby.
    pub fn leave(&mut self) {
        if self.peer.is_some() && !self.closed {
            let b = self.head(SUB_LEAVE);
            for _ in 0..3 {
                self.send(b.clone());
            }
        }
        self.closed = true;
    }

    /// The other machine is gone: a host waits for another guest, a guest's lobby is over.
    fn forget_other(&mut self) {
        let was = self.connected;
        self.connected = false;
        self.other = Side::default();
        self.other_id = 0;
        self.sent_local = None;
        self.heard_seq = 0;
        self.lines.clear();
        self.next_line = 1;
        self.heard_line = 0;
        self.sending = Default::default();
        self.pace = Pace::default();
        self.receiving = Default::default();
        self.bulk_ack_due = [false; 2];
        self.next_screen = None;
        self.textures.clear();
        self.wanted.clear();
        if self.host {
            self.peer = None;
        } else {
            self.closed = true;
        }
        if was || !self.host {
            self.events.push(LobbyEvent::Left);
        }
    }

    /// True for a datagram of the lobby.
    pub fn is_lobby(b: &[u8]) -> bool {
        b.len() > 5 && b[..4] == MAGIC[..] && b[4] == KIND_LOBBY
    }

    /// Host: `b` is the hello of a guest this game can play with.
    pub fn welcomes(&self, b: &[u8]) -> bool {
        self.host && Self::is_lobby(b) && self.acceptable_hello(b).unwrap_or(false)
    }

    fn acceptable_hello(&self, b: &[u8]) -> Option<bool> {
        let mut r = Reader::new(b.get(5..)?);
        let (proto, sub) = (r.u16()?, r.u8()?);
        let _ids = (r.u32()?, r.u32()?);
        if sub != SUB_HELLO {
            return Some(false);
        }
        let checksum = r.u64()?;
        let mut text = || r.bytes().map(|b| String::from_utf8_lossy(b).into_owned());
        let theirs = Game { checksum, build: text()?, parts: text()?, mods: text()? };
        Some(refusal(&self.game, &theirs, proto != PROTOCOL).is_none())
    }

    /// A datagram that came.
    pub fn receive(&mut self, b: &[u8], from: SocketAddr, now: f64) {
        if self.closed {
            return;
        }
        if is_find(b) {
            // Listed while the guest's place is free.
            let listed = self.listing.is_some() && !self.connected;
            self.note_heard(from, if listed { "a search, answered" } else { "a search, not answered" }, b.len());
            if let Some(l) = self.listing.as_ref().filter(|_| !self.connected) {
                self.out.push((here_datagram(l), from));
            }
        } else if Self::is_lobby(b) {
            let _ = self.read(b, from, now);
        }
    }

    fn read(&mut self, b: &[u8], from: SocketAddr, now: f64) -> Option<()> {
        let mut r = Reader::new(b.get(5..)?);
        let proto = r.u16()?;
        let sub = r.u8()?;
        let (id, to) = (r.u32()?, r.u32()?);
        if sub == SUB_HELLO {
            self.note_heard(from, if self.host { "a guest's hello" } else { "a hello, this machine joins" }, b.len());
            return self.read_hello(&mut r, proto, id, from, now);
        }
        // Everything else is from the other machine, in this lobby (a guest that gives up before
        // it heard the host does not know the host's number yet).
        let for_us = to == self.id || (sub == SUB_LEAVE && id == self.other_id);
        if self.peer != Some(from) || proto != PROTOCOL || !for_us || (self.connected && id != self.other_id) {
            self.note_heard(from, "not for this lobby", b.len());
            return None;
        }
        self.note_heard(from, "the other machine", b.len());
        match sub {
            SUB_REFUSE if !self.host && !self.connected => {
                let why = String::from_utf8_lossy(r.bytes()?).into_owned();
                self.closed = true;
                self.events.push(LobbyEvent::Refused(why));
            }
            SUB_LEAVE => self.forget_other(),
            SUB_STATE => {
                if !self.connected {
                    self.connected = true;
                    self.other_id = id;
                    self.events.push(LobbyEvent::Arrived);
                }
                self.last_heard = now;
                self.read_state(&mut r)?;
            }
            SUB_BULK if !self.host && self.connected => {
                self.last_heard = now;
                self.read_bulk(&mut r)?;
            }
            SUB_BULK_ACK if self.host && self.connected => {
                self.last_heard = now;
                let (stream, id, contiguous, past) = (usize::from(r.u8()?), r.u32()?, r.u32()? as usize, r.u64()?);
                let s = self.sending.get_mut(stream).filter(|s| s.active && s.id == id)?;
                s.stream.acknowledged(contiguous, past, &mut self.pace, now);
                if s.stream.done() {
                    s.active = false;
                    s.data = Vec::new();
                }
            }
            _ => {}
        }
        Some(())
    }

    fn read_hello(&mut self, r: &mut Reader, proto: u16, id: u32, from: SocketAddr, now: f64) -> Option<()> {
        if !self.host || (self.connected && self.peer != Some(from)) {
            return None;
        }
        // The same guest again (its answer was lost), or its game started again.
        if self.connected {
            if id == self.other_id {
                self.last_state = f64::NEG_INFINITY;
                return None;
            }
            self.forget_other();
        }
        let checksum = r.u64()?;
        let mut text = || r.bytes().map(|b| String::from_utf8_lossy(b).into_owned());
        let theirs = Game { checksum, build: text()?, parts: text()?, mods: text()? };
        let name = text()?;
        if let Some(why) = refusal(&self.game, &theirs, proto != PROTOCOL) {
            eprintln!("lobby: the guest at {from} refused: {why}");
            let mut b = self.head(SUB_REFUSE);
            let at = b.len() - 4;
            b[at..].copy_from_slice(&id.to_le_bytes());
            put_bytes(&mut b, why.as_bytes());
            self.out.push((b, from));
            return None;
        }
        self.peer = Some(from);
        self.other_id = id;
        self.other.name = name;
        self.connected = true;
        self.last_heard = now;
        self.last_state = f64::NEG_INFINITY;
        self.events.push(LobbyEvent::Arrived);
        Some(())
    }

    fn read_state(&mut self, r: &mut Reader) -> Option<()> {
        let seq = r.u32()?;
        let phase = Phase::from_u8(r.u8()?);
        let choice = (r.u8()?, r.u8()?, r.u8()?);
        let ready = r.u8()? != 0;
        let name = String::from_utf8_lossy(r.bytes()?).into_owned();
        // Datagrams can cross: an older state changes nothing.
        let newer = seq > self.heard_seq;
        if newer {
            self.heard_seq = seq;
            self.other = Side { phase, name, choice: (choice.0 != 0).then_some((choice.1, choice.2)), ready };
        }
        let heard = r.u32()?;
        while self.lines.front().is_some_and(|l| l.0 <= heard) {
            self.lines.pop_front();
        }
        for _ in 0..r.u8()? {
            let n = r.u32()?;
            let line = String::from_utf8_lossy(r.bytes()?).into_owned();
            self.ack_due = true;
            if n == self.heard_line + 1 {
                self.heard_line = n;
                self.events.push(LobbyEvent::Chat(line));
            }
        }
        let mut wanted = Vec::new();
        for _ in 0..r.u8()? {
            wanted.push(r.u64()?);
        }
        if self.host && newer {
            self.wanted = wanted;
        }
        Some(())
    }

    fn read_bulk(&mut self, r: &mut Reader) -> Option<()> {
        let (stream, id, total, index) = (usize::from(r.u8()?), r.u32()?, r.u32()? as usize, r.u32()? as usize);
        let data = r.bytes()?;
        let count = total.div_ceil(CHUNK).max(1);
        if total > BULK_MAX || index >= count {
            return None;
        }
        let expected = if index + 1 == count { total - (count - 1) * CHUNK } else { CHUNK };
        if data.len() != expected {
            return None;
        }
        let rec = self.receiving.get_mut(stream)?;
        if id > rec.id {
            *rec = Receiving { id, total, chunks: vec![None; count], contiguous: 0, done: false };
        } else if id < rec.id || rec.total != total {
            return None;
        }
        self.bulk_ack_due[stream] = true;
        if rec.done {
            return None;
        }
        if rec.chunks[index].is_none() {
            rec.chunks[index] = Some(data.to_vec());
        }
        while rec.contiguous < count && rec.chunks[rec.contiguous].is_some() {
            rec.contiguous += 1;
        }
        if rec.contiguous == count {
            rec.done = true;
            let whole: Vec<u8> = std::mem::take(&mut rec.chunks).into_iter().flatten().flatten().collect();
            self.events.push(if stream == STREAM_SCREEN { LobbyEvent::Screen(whole) } else { LobbyEvent::Texture(whole) });
        }
        Some(())
    }

    /// What happened since the last call.
    pub fn events(&mut self) -> Vec<LobbyEvent> {
        std::mem::take(&mut self.events)
    }

    /// Seconds the other machine has been silent (a guest: since it first asked).
    pub fn silence(&self, now: f64) -> f64 {
        now - self.last_heard
    }

    /// The datagrams due at `now`, to send.
    pub fn due(&mut self, now: f64) -> Vec<(Vec<u8>, SocketAddr)> {
        if self.closed {
            return std::mem::take(&mut self.out);
        }
        if !self.connected {
            if !self.host && !self.no_answer_told && now - self.last_heard >= NO_ANSWER_AFTER {
                self.no_answer_told = true;
                eprintln!("lobby: no answer from the host at {} after {NO_ANSWER_AFTER:.0} s", self.peer.map_or_else(|| "?".to_string(), |p| p.to_string()));
            }
            if !self.host && now - self.last_hello >= HELLO_EVERY {
                let first = self.last_hello == f64::NEG_INFINITY;
                self.last_hello = now;
                let mut b = self.head(SUB_HELLO);
                b.extend_from_slice(&self.game.checksum.to_le_bytes());
                for t in [&self.game.build, &self.game.parts, &self.game.mods, &self.local.name] {
                    put_bytes(&mut b, t.as_bytes());
                }
                if first {
                    eprintln!("lobby: hello of {} bytes, every {HELLO_EVERY} s", b.len());
                }
                self.send(b);
            }
            return std::mem::take(&mut self.out);
        }
        if self.silence(now) > SILENCE {
            self.forget_other();
            return std::mem::take(&mut self.out);
        }
        let changed = self.sent_local.as_ref() != Some(&self.local);
        if changed || std::mem::take(&mut self.ack_due) || now - self.last_state >= STATE_EVERY {
            self.last_state = now;
            self.sent_local = Some(self.local.clone());
            let b = self.state_datagram();
            self.send(b);
        }
        for stream in [STREAM_SCREEN, STREAM_TEXTURE] {
            self.stream_due(stream, now);
            if std::mem::take(&mut self.bulk_ack_due[stream]) {
                let rec = &self.receiving[stream];
                let (id, contiguous) = (rec.id, rec.contiguous);
                let past = chunks_past(&rec.chunks, contiguous);
                let mut b = self.head(SUB_BULK_ACK);
                b.push(stream as u8);
                b.extend_from_slice(&id.to_le_bytes());
                b.extend_from_slice(&(contiguous as u32).to_le_bytes());
                b.extend_from_slice(&past.to_le_bytes());
                self.send(b);
            }
        }
        std::mem::take(&mut self.out)
    }

    fn state_datagram(&mut self) -> Vec<u8> {
        self.seq += 1;
        let mut b = self.head(SUB_STATE);
        b.extend_from_slice(&self.seq.to_le_bytes());
        b.push(self.local.phase as u8);
        let c = self.local.choice;
        b.extend_from_slice(&[u8::from(c.is_some()), c.map_or(0, |c| c.0), c.map_or(0, |c| c.1), u8::from(self.local.ready)]);
        put_bytes(&mut b, self.local.name.as_bytes());
        b.extend_from_slice(&self.heard_line.to_le_bytes());
        b.push(self.lines.len().min(LINES_PER_STATE) as u8);
        for (n, line) in self.lines.iter().take(LINES_PER_STATE) {
            b.extend_from_slice(&n.to_le_bytes());
            put_bytes(&mut b, line.as_bytes());
        }
        let wanted: &[u64] = if self.host { &[] } else { &self.wanted[..self.wanted.len().min(WANTED_MAX)] };
        b.push(wanted.len() as u8);
        for w in wanted {
            b.extend_from_slice(&w.to_le_bytes());
        }
        b
    }

    fn stream_due(&mut self, stream: usize, now: f64) {
        if !self.sending[stream].active {
            let next = if stream == STREAM_SCREEN { self.next_screen.take() } else { self.textures.pop_front() };
            let Some(data) = next else { return };
            self.sending[stream].start(data);
        }
        let s = &mut self.sending[stream];
        let (id, total) = (s.id, s.data.len());
        for i in s.stream.take_due(&mut self.pace, now, None) {
            let mut b = self.head(SUB_BULK);
            b.push(stream as u8);
            b.extend_from_slice(&id.to_le_bytes());
            b.extend_from_slice(&(total as u32).to_le_bytes());
            b.extend_from_slice(&(i as u32).to_le_bytes());
            put_bytes(&mut b, &self.sending[stream].data[i * CHUNK..((i + 1) * CHUNK).min(total)]);
            self.send(b);
        }
    }
}

/// A lobby on its socket.
pub struct LobbyLink {
    pub lobby: Lobby,
    sock: UdpSocket,
    started: Instant,
    /// The meeting reads the socket now: it hands the lobby's datagrams over ([`LobbyLink::feed`]).
    pub meeting: bool,
    /// The host's calls to the guests (see `lockstep_find::KIND_CALL`).
    calls: Calls,
}

/// Host: how often the guests known are called, while no guest is here (seconds).
const CALL_EVERY: f64 = 1.0;
/// Host: a round of calls to every address of the small VPN networks starts this often (seconds).
const SWEEP_EVERY: f64 = 10.0;
/// Host: calls sent a second at most, address by address.
const SWEEP_RATE: f64 = 64.0;
/// Host: a network is called address by address up to this size (a /24).
const SWEEP_NET_MAX: u32 = 256;
/// Host: addresses called in one round at most, and guests known at most.
const SWEEP_MAX: usize = 512;
const KNOWN_MAX: usize = 16;
/// Host: the log says what was called and heard this often while no guest came (seconds).
const CALLS_TOLD_EVERY: f64 = 10.0;

/// A host's calls: the guests it knows (kept from earlier games, or heard from) every second, and
/// every address of its small VPN networks (which carry no broadcast) every 10 s. A guest whose own datagrams do not get
/// through first (a phone on mobile data behind ZeroTier, a firewall that lets in only answers)
/// hears the call, lists the game and answers it.
#[derive(Default)]
struct Calls {
    /// Set by [`LobbyLink::call_guests`] (the game's host; not the tests' lobbies).
    on: bool,
    /// Tests: the ports called (the guests' ports without any) and no network called.
    ports: Vec<u16>,
    sweep_off: bool,
    known: Vec<Ipv4Addr>,
    sweep: Vec<Ipv4Addr>,
    nets: Vec<String>,
    last_call: Option<f64>,
    last_fill: Option<f64>,
    last_sweep: f64,
    sent: u64,
    last_told: f64,
}

/// The addresses of the small private VPN networks this machine is on (its own left out), and the
/// networks as text for the log.
fn sweep_addresses(locals: &[(Ipv4Addr, Ipv4Addr)], vpn: &[Ipv4Addr]) -> (Vec<Ipv4Addr>, Vec<String>) {
    let mut out = Vec::new();
    let mut nets = Vec::new();
    for &(a, m) in locals {
        let (ip, mask) = (u32::from(a), u32::from(m));
        let size = !mask;
        // Only a VPN, which carries no broadcast (a Wi-Fi's games answer the guest's broadcasts);
        // never a public or mobile network.
        if !vpn.contains(&a) || !a.is_private() || size < 2 || size >= SWEEP_NET_MAX {
            continue;
        }
        let net = ip & mask;
        nets.push(format!("{}/{}", Ipv4Addr::from(net), mask.count_ones()));
        for h in 1..size {
            let x = Ipv4Addr::from(net | h);
            if x != a && !out.contains(&x) && out.len() < SWEEP_MAX {
                out.push(x);
            }
        }
    }
    (out, nets)
}

/// A number for a new lobby.
fn fresh_id() -> u32 {
    let clock = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    let h = crate::lockstep_meet::checksum(&[clock.to_le_bytes(), u64::from(std::process::id()).to_le_bytes()].concat());
    ((h ^ (h >> 32)) as u32).max(1)
}

impl LobbyLink {
    pub fn host(port: u16, game: Game, name: &str) -> Result<LobbyLink, String> {
        let sock = UdpSocket::bind((crate::lockstep_meet::bind_ip(), port)).map_err(|e| format!("port {port}: {e}"))?;
        let _ = sock.set_nonblocking(true);
        let port = sock.local_addr().map_or(port, |a| a.port());
        let lobby = Lobby::host(fresh_id(), game, name, port);
        // Its own listing is never offered to this machine's Join page (lockstep_find.rs).
        if let Some(l) = lobby.listing.as_ref() {
            crate::lockstep_find::listed_here(l.id);
        }
        Ok(LobbyLink { lobby, sock, started: Instant::now(), meeting: false, calls: Calls::default() })
    }

    /// Host, its guest gone from a game in progress: the game is listed and the guests are called
    /// again over the session's socket, which the session goes on reading ([`LobbyLink::feed`]).
    pub fn over(sock: UdpSocket, game: Game, name: &str) -> LobbyLink {
        let port = sock.local_addr().map_or(0, |a| a.port());
        let lobby = Lobby::host(fresh_id(), game, name, port);
        if let Some(l) = lobby.listing.as_ref() {
            crate::lockstep_find::listed_here(l.id);
        }
        LobbyLink { lobby, sock, started: Instant::now(), meeting: true, calls: Calls::default() }
    }

    /// Host: the guests to call (those of earlier games).
    pub fn call_guests(&mut self, known: Vec<Ipv4Addr>) {
        self.calls.on = true;
        for a in known {
            if !self.calls.known.contains(&a) && self.calls.known.len() < KNOWN_MAX {
                self.calls.known.push(a);
            }
        }
        eprintln!("lobby: calling the guests known {:?} (ports {GUEST_FIND_PORT} and {GUEST_LOBBY_PORT})", self.calls.known);
    }

    /// Host: a guest heard from is called from now on.
    fn learn(&mut self, a: Ipv4Addr) {
        if !a.is_loopback() && !a.is_unspecified() && !self.calls.known.contains(&a) && self.calls.known.len() < KNOWN_MAX {
            self.calls.known.push(a);
        }
    }

    /// Host, no guest yet: the calls due.
    fn call(&mut self, now: f64) {
        let Some(listing) = self.lobby.listing.as_ref().filter(|_| self.lobby.host && !self.lobby.connected && !self.lobby.closed) else { return };
        if !self.calls.on {
            return;
        }
        let b = call_datagram(listing);
        let c = &mut self.calls;
        let mut to: Vec<Ipv4Addr> = Vec::new();
        if c.last_call.is_none_or(|t| now - t >= CALL_EVERY) {
            c.last_call = Some(now);
            to.extend(c.known.iter().copied());
        }
        if !c.sweep_off && c.last_fill.is_none_or(|t| now - t >= SWEEP_EVERY) && c.sweep.is_empty() {
            c.last_fill = Some(now);
            let (sweep, nets) = sweep_addresses(&crate::ipdrv::locals_addresses(), &crate::ipdrv::vpn_addresses());
            if nets != c.nets {
                eprintln!("lobby: calling every address of the VPN networks {nets:?} every {SWEEP_EVERY:.0} s ({} addresses)", sweep.len());
                c.nets = nets;
            }
            c.sweep = sweep;
            c.sweep.reverse();
            c.last_sweep = now;
        }
        let budget = (((now - c.last_sweep) * SWEEP_RATE / 2.0) as usize).min(64);
        if budget > 0 {
            c.last_sweep = now;
            for _ in 0..budget {
                match c.sweep.pop() {
                    Some(a) => to.push(a),
                    None => break,
                }
            }
        }
        let ports = if c.ports.is_empty() { vec![GUEST_FIND_PORT, GUEST_LOBBY_PORT] } else { c.ports.clone() };
        for a in to {
            for &port in &ports {
                let _ = self.sock.send_to(&b, SocketAddr::from((a, port)));
                c.sent += 1;
            }
        }
        if now - c.last_told >= CALLS_TOLD_EVERY {
            c.last_told = now;
            eprintln!("lobby: hosting for {now:.0} s, no guest yet: {} calls sent (guests known {:?}, networks {:?}); datagrams heard from {:?}", c.sent, c.known, c.nets, self.lobby.heard_from);
        }
    }

    pub fn join(addr: SocketAddr, game: Game, name: &str) -> Result<LobbyLink, String> {
        // The port the host calls (taken: any port).
        let sock = UdpSocket::bind((crate::lockstep_meet::bind_ip(), GUEST_LOBBY_PORT)).or_else(|_| UdpSocket::bind((crate::lockstep_meet::bind_ip(), 0))).map_err(|e| e.to_string())?;
        let _ = sock.set_nonblocking(true);
        eprintln!("lobby: joining the host at {addr} (this machine's socket {}, {}; adapters: {})", sock.local_addr().map_or_else(|_| "?".to_string(), |a| a.to_string()), crate::ipdrv::route_text(addr), crate::ipdrv::adapters_text());
        Ok(LobbyLink { lobby: Lobby::join(fresh_id(), game, name, addr, 0.0), sock, started: Instant::now(), meeting: false, calls: Calls::default() })
    }

    pub fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    pub fn port(&self) -> u16 {
        self.sock.local_addr().map_or(0, |a| a.port())
    }

    /// The same socket, for the meeting.
    pub fn socket(&self) -> Result<UdpSocket, String> {
        self.sock.try_clone().map_err(|e| e.to_string())
    }

    /// A lobby datagram the meeting read.
    pub fn feed(&mut self, b: &[u8], from: SocketAddr) {
        let now = self.now();
        self.lobby.receive(b, from, now);
    }

    /// Once a frame: reads what came, sends what is due.
    pub fn poll(&mut self) -> Vec<LobbyEvent> {
        let now = self.now();
        if !self.meeting {
            let mut buf = vec![0u8; 65536];
            // Bounded: a flood never holds a frame up.
            for _ in 0..512 {
                match self.sock.recv_from(&mut buf) {
                    Ok((n, from)) => {
                        // A guest heard from is called from now on (its search or its hello).
                        if let SocketAddr::V4(f) = from {
                            if self.lobby.host && (is_find(&buf[..n]) || Lobby::is_lobby(&buf[..n])) {
                                self.learn(*f.ip());
                            }
                        }
                        self.lobby.receive(&buf[..n], from, now)
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    // Windows: an earlier datagram reached no one ("port unreachable").
                    Err(_) => continue,
                }
            }
        }
        self.flush();
        self.lobby.events()
    }

    fn flush(&mut self) {
        let now = self.now();
        self.call(now);
        for (b, to) in self.lobby.due(now) {
            let _ = self.sock.send_to(&b, to);
        }
    }

    /// While this machine loads a map (its frames stopped, for a minute on a slow phone): another
    /// thread keeps reading and sending, so that the other machine never takes the load for a
    /// departure (`SILENCE`). Its events wait for [`KeepAlive::end`].
    pub fn keep_alive(mut self) -> KeepAlive {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::Builder::new().name("lobby keep-alive".into()).spawn(move || {
            let mut events = Vec::new();
            while !flag.load(std::sync::atomic::Ordering::Relaxed) {
                events.extend(self.poll());
                std::thread::sleep(std::time::Duration::from_millis(KEEP_ALIVE_EVERY_MS));
            }
            (self, events)
        });
        KeepAlive { stop, thread: thread.ok() }
    }

    /// This machine leaves: the other one is told.
    pub fn leave(mut self) {
        self.lobby.leave();
        self.flush();
    }
}

/// How often the lobby is polled while a load stops the frames.
const KEEP_ALIVE_EVERY_MS: u64 = 50;

/// A lobby kept going by another thread during a load ([`LobbyLink::keep_alive`]).
pub struct KeepAlive {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<(LobbyLink, Vec<LobbyEvent>)>>,
}

impl KeepAlive {
    /// The load is over: the lobby comes back, with the events heard meanwhile first.
    pub fn end(self) -> Option<LobbyLink> {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let (mut link, mut events) = self.thread?.join().ok()?;
        events.append(&mut link.lobby.events);
        link.lobby.events = events;
        Some(link)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/net/lockstep_lobby_test.rs"]
mod tests;
