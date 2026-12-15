//! Network co-op in lockstep: the meeting of the two machines before the first step (lockstep.rs).
//!
//! The guest says hello (version, data checksum, screen size, its wishes); the host answers with
//! its start (map and options, settings of the game) or refuses. Then each machine sends the other
//! its blob, in chunks with a checksum: its player's own settings (keys, mouse, gamepad, view), and
//! for the host the save the start loads. Nothing blocks: [`Meeting::poll`] is called again and
//! again (by the window once a frame, so that it keeps drawing while it waits), until the session
//! is ready.

use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use crate::lockstep::{put_bytes, Agreement, Reader, Role, Session, DELAY_MAX, DELAY_MIN, KIND_BYE, MAGIC, PROTOCOL};
use crate::lockstep_pace::{chunks_past, Pace, PacedStream};
use crate::lockstep_find::{here_datagram, is_find, Listing, KIND_FIND};

pub(crate) const KIND_HELLO: u8 = 1;
pub(crate) const KIND_WELCOME: u8 = 2;
pub(crate) const KIND_REFUSE: u8 = 3;
/// A host's `compose` that begins with this refuses the guest with the rest as the reason (the
/// guest is told at once, the host goes on waiting for a guest).
pub const COMPOSE_REFUSAL: &str = "\u{1}refused:";
pub(crate) const KIND_STEPS: u8 = 4;
pub(crate) const KIND_BLOB: u8 = 6;
pub(crate) const KIND_BLOB_ACK: u8 = 7;

/// Bytes of a blob in one datagram.
const CHUNK: usize = 1000;
/// The largest blob a machine accepts (its settings, the start state and the host's save
/// files are far below): a datagram announcing more is not believed.
const BLOB_MAX: usize = 8 * 1024 * 1024;
/// Time between two hellos of a guest not answered yet (seconds).
const HELLO_EVERY: f64 = 0.25;

/// FNV-1a of a blob (its checksum).
pub fn checksum(b: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &x in b {
        h ^= u64::from(x);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// The names of the parts ("name=value;…") whose values differ between `ours` and `theirs`
/// (a part one side lacks differs). Empty when either side gives no parts.
pub fn differing_parts(ours: &str, theirs: &str) -> Vec<String> {
    let split = |s: &str| -> Vec<(String, String)> { s.split(';').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect() };
    let (a, b) = (split(ours), split(theirs));
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    for (k, v) in a.iter().chain(b.iter()) {
        let other = if a.iter().any(|(x, y)| x == k && y == v) { &b } else { &a };
        if !other.iter().any(|(x, y)| x == k && y == v) && !out.contains(k) {
            out.push(k.clone());
        }
    }
    out
}

/// What two machines' mods differ in, from their lists (see [`Meeting::set_mods`]): the folders
/// of the mods counted in the checksum that one machine has and the other has not (or has with
/// other files), then the levels of map-only mods that one has and the other has not (or has
/// from another mod, or with other files), as (lowercase map, mod folder). Both in name order.
pub fn mods_differences(ours: &str, theirs: &str) -> (Vec<String>, Vec<(String, String)>) {
    use std::collections::{BTreeMap, BTreeSet};
    type Lists = (BTreeSet<(String, String)>, BTreeMap<String, BTreeSet<(String, String)>>);
    let parse = |s: &str| -> Lists {
        let (mut common, mut maps): Lists = Default::default();
        for e in s.split(';') {
            if let Some((folder, sum)) = e.strip_prefix("c:").and_then(|r| r.rsplit_once(':')) {
                common.insert((folder.to_string(), sum.to_string()));
            } else if let Some((map, rest)) = e.strip_prefix("m:").and_then(|r| r.split_once(':')) {
                let (folder, sum) = rest.rsplit_once(':').unwrap_or((rest, ""));
                maps.entry(map.to_ascii_lowercase()).or_default().insert((folder.to_string(), sum.to_string()));
            }
        }
        (common, maps)
    };
    let ((a_common, a_maps), (b_common, b_maps)) = (parse(ours), parse(theirs));
    let mods: BTreeSet<String> = a_common.symmetric_difference(&b_common).map(|(f, _)| f.clone()).collect();
    let mut levels = Vec::new();
    let names: BTreeSet<&String> = a_maps.keys().chain(b_maps.keys()).collect();
    for map in names {
        let (a, b) = (a_maps.get(map), b_maps.get(map));
        if a != b {
            let folder = a.or(b).and_then(|s| s.iter().next()).map_or(String::new(), |(f, _)| f.clone());
            levels.push((map.clone(), folder));
        }
    }
    (mods.into_iter().collect(), levels)
}

/// Named files in one blob.
pub fn pack(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = (entries.len() as u32).to_le_bytes().to_vec();
    for (name, data) in entries {
        put_bytes(&mut out, name.as_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
    }
    out
}

/// See [`pack`]. None for a damaged blob.
pub fn unpack(b: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    if b.is_empty() {
        return Some(Vec::new());
    }
    let mut r = Reader::new(b);
    let n = r.u32()?;
    let mut out = Vec::new();
    for _ in 0..n {
        let name = String::from_utf8_lossy(r.bytes()?).into_owned();
        let len = r.u32()? as usize;
        out.push((name, r.take(len)?.to_vec()));
    }
    Some(out)
}

/// Why a host does not play with a guest whose game is `theirs` (None: the same game as `ours`):
/// another protocol or build first, then other game files or mods, the parts that differ named.
pub(crate) fn refusal(ours: &crate::lockstep_lobby::Game, theirs: &crate::lockstep_lobby::Game, other_protocol: bool) -> Option<String> {
    let same_build = theirs.build == ours.build;
    if other_protocol || !same_build {
        // Both builds' short ids (commit and features), for the logs.
        let short = |b: &str| b.split('|').take(2).collect::<Vec<_>>().join(" ");
        return Some(format!("other game version (host {}, guest {})", short(&ours.build), short(&theirs.build)));
    }
    if theirs.checksum == ours.checksum {
        return None;
    }
    let differ = differing_parts(&ours.parts, &theirs.parts);
    let (mods, _) = mods_differences(&ours.mods, &theirs.mods);
    Some(if differ.is_empty() {
        // Nothing to name (an older guest, or the same parts): both checksums
        // and parts for the logs and the fingerprint files.
        format!("other game files (code, sounds and voices) or mods (host {:016x} {}, guest {:016x} {})", ours.checksum, ours.parts, theirs.checksum, if theirs.parts.is_empty() { "-" } else { theirs.parts.as_str() })
    } else if differ.iter().any(|d| d == "mods") && !mods.is_empty() {
        format!("other game files or mods (differ: {}; mods: {}; host {}, guest {})", differ.join(", "), mods.join(", "), ours.parts, theirs.parts)
    } else {
        format!("other game files or mods (differ: {}; host {}, guest {})", differ.join(", "), ours.parts, theirs.parts)
    })
}

/// What the meeting gave.
pub struct Met {
    pub session: Box<Session>,
    /// The other player's screen size.
    pub peer_size: (i32, i32),
    /// Guest: the host's start (map, options, settings) and its map checksum. Host: what it sent.
    pub start: Agreement,
    /// The other machine's blob (see [`pack`]).
    pub blob: Vec<u8>,
    /// The levels mods bring that the two machines do not share (lowercase map, mod folder):
    /// a session that goes to one of them ends on both machines (see [`mods_differences`]).
    pub mod_levels: Vec<(String, String)>,
}

/// Where a meeting is.
pub enum MeetPoll {
    Waiting,
    Failed(String),
    Ready(Met),
}

#[derive(Default)]
struct Incoming {
    total: Option<usize>,
    count: usize,
    sum: u64,
    chunks: Vec<Option<Vec<u8>>>,
    contig: usize,
}

impl Incoming {
    /// A chunk of the other machine's blob: `total` bytes in `count` chunks of CHUNK bytes (the
    /// last one shorter), checksum `sum`. The first datagram fixes the blob; one that announces
    /// another blob, a size beyond BLOB_MAX, a count that does not match the size, an index past
    /// the count or a chunk of the wrong length is ignored. True: the chunk was taken (or was
    /// already there).
    fn accept(&mut self, total: usize, count: usize, index: usize, sum: u64, data: Option<&[u8]>) -> bool {
        if (total > BLOB_MAX || count != chunks_of(total)) {
            return false;
        }
        match self.total {
            None => *self = Incoming { total: Some(total), count, sum, chunks: vec![None; count], contig: 0 },
            Some(t) if t != total || self.count != count || self.sum != sum => return false,
            Some(_) => {}
        }
        if count == 0 {
            return true;
        }
        let Some(data) = data else { return false };
        let expected = if index + 1 == count { total - (count - 1) * CHUNK } else { CHUNK };
        if index >= self.count || data.len() != expected {
            return false;
        }
        if self.chunks[index].is_none() {
            self.chunks[index] = Some(data.to_vec());
        }
        while self.contig < self.count && self.chunks[self.contig].is_some() {
            self.contig += 1;
        }
        true
    }
}

/// The meeting, from either side (see the module).
pub struct Meeting {
    sock: UdpSocket,
    role: Role,
    peer: Option<SocketAddr>,
    ours: Agreement,
    compose: Box<dyn Fn(&str) -> String + Send>,
    size: (i32, i32),
    delay: u64,
    started: Instant,
    timeout: Duration,
    last_hello: f64,
    hello: Vec<u8>,
    welcome: Vec<u8>,
    peer_size: (i32, i32),
    start: Option<Agreement>,
    mine: Vec<u8>,
    mine_stream: PacedStream,
    pace: Pace,
    /// Chunks came since the last acknowledgement.
    ack_due: bool,
    inc: Incoming,
    /// Steps of the other machine that came before this one was ready (fed to the session).
    early: Vec<Vec<u8>>,
    peer_stepping: bool,
    /// Guest: why the host refused (it is asked again until the time is up: a host still in an
    /// earlier session may be the right one a moment later).
    refused: Option<String>,
    /// Host: the last refusal reason logged.
    refusal_logged: Option<String>,
    /// Host (improved build): what it answers to the Join page's finds while it waits
    /// (lockstep_find.rs); None: it does not answer.
    listing: Option<Listing>,
    /// This machine's data checksum part by part ("code=…;sounds=…;mods=…"), see [Meeting::set_parts].
    parts: String,
    /// This machine's mods ("c:<folder>:<sum>" for each mod counted in the checksum,
    /// "m:<map>:<folder>:<sum>" for each level a map-only mod brings), see [`Meeting::set_mods`].
    mods: String,
    /// See [`Met::mod_levels`] (the host works them out, the guest gets them with the welcome).
    mod_levels: Vec<(String, String)>,
    /// Host: a refusal not yet taken by [Meeting::take_refusal].
    refusal_new: Option<String>,
    /// The first error of a sending, logged once (a phone whose network went away: the guest
    /// would otherwise wait without a word).
    send_failed: std::cell::Cell<bool>,
    /// Guest: the silence of the host already logged.
    silence_logged: bool,
    /// Kinds of datagram already said in the log (the first of each).
    kinds_logged: u32,
    /// Datagrams of the lobby (lockstep_lobby.rs) read meanwhile, for the game window to hand over.
    lobby: Vec<(Vec<u8>, SocketAddr)>,
}

pub(crate) fn bind_ip() -> &'static str {
    bind_address()
}

fn chunks_of(len: usize) -> usize {
    len.div_ceil(CHUNK)
}

fn bind_address() -> &'static str {
    "0.0.0.0"
}

impl Meeting {
    /// Host: listens on `port` for a guest whose agreement matches `ours`. `compose` makes the
    /// start sent from the guest's wishes ("Key=value;…", empty for none).
    pub fn host(port: u16, ours: Agreement, compose: Box<dyn Fn(&str) -> String + Send>, size: (i32, i32), delay: Option<u64>, blob: Vec<u8>, timeout: Duration) -> Result<Meeting, String> {
        let sock = UdpSocket::bind((bind_ip(), port)).map_err(|e| format!("port {port}: {e}"))?;
        Ok(Self::host_on(sock, ours, compose, size, delay, blob, timeout))
    }

    /// [`Meeting::host`] on a socket already open (the lobby's, lockstep_lobby.rs).
    pub fn host_on(sock: UdpSocket, ours: Agreement, compose: Box<dyn Fn(&str) -> String + Send>, size: (i32, i32), delay: Option<u64>, blob: Vec<u8>, timeout: Duration) -> Meeting {
        Self::new(sock, Role::Host, None, ours, compose, size, delay.unwrap_or(2).clamp(DELAY_MIN, DELAY_MAX), blob, timeout)
    }

    /// Guest: asks `host` to join with our agreement (its start: our wishes, or empty).
    pub fn join(host: SocketAddr, ours: Agreement, size: (i32, i32), blob: Vec<u8>, timeout: Duration) -> Result<Meeting, String> {
        let sock = UdpSocket::bind((bind_ip(), 0)).map_err(|e| e.to_string())?;
        Ok(Self::join_on(sock, host, ours, size, blob, timeout))
    }

    /// [`Meeting::join`] on a socket already open (the lobby's, lockstep_lobby.rs).
    pub fn join_on(sock: UdpSocket, host: SocketAddr, ours: Agreement, size: (i32, i32), blob: Vec<u8>, timeout: Duration) -> Meeting {
        // The log: where this machine sends from (the interface its system routes `host` through).
        let route = crate::ipdrv::route_text(host);
        eprintln!("lockstep: joining the host at {host} (this machine's socket {}, {route}; adapters: {})", sock.local_addr().map_or_else(|_| "?".to_string(), |a| a.to_string()), crate::ipdrv::adapters_text());
        let mut m = Self::new(sock, Role::Guest, Some(host), ours, Box::new(|s: &str| s.to_string()), size, 2, blob, timeout);
        let mut hello = MAGIC.to_vec();
        hello.push(KIND_HELLO);
        hello.extend_from_slice(&PROTOCOL.to_le_bytes());
        hello.extend_from_slice(&(m.ours.checksum as u32).to_le_bytes());
        hello.extend_from_slice(&((m.ours.checksum >> 32) as u32).to_le_bytes());
        hello.extend_from_slice(&(size.0 as u32).to_le_bytes());
        hello.extend_from_slice(&(size.1 as u32).to_le_bytes());
        put_bytes(&mut hello, m.ours.start.as_bytes());
        put_bytes(&mut hello, m.ours.build.as_bytes());
        m.hello = hello;
        m
    }

    #[allow(clippy::too_many_arguments)]
    fn new(sock: UdpSocket, role: Role, peer: Option<SocketAddr>, ours: Agreement, compose: Box<dyn Fn(&str) -> String + Send>, size: (i32, i32), delay: u64, blob: Vec<u8>, timeout: Duration) -> Meeting {
        let _ = sock.set_nonblocking(true);
        Meeting {
            sock,
            role,
            peer,
            ours,
            compose,
            size,
            delay,
            started: Instant::now(),
            timeout,
            last_hello: f64::NEG_INFINITY,
            hello: Vec::new(),
            welcome: Vec::new(),
            peer_size: (0, 0),
            start: None,
            mine_stream: PacedStream::new(chunks_of(blob.len())),
            mine: blob,
            pace: Pace::default(),
            ack_due: false,
            inc: Incoming { total: None, count: 0, sum: 0, chunks: Vec::new(), contig: 0 },
            early: Vec::new(),
            peer_stepping: false,
            refused: None,
            refusal_logged: None,
            listing: None,
            parts: String::new(),
            mods: String::new(),
            mod_levels: Vec::new(),
            refusal_new: None,
            send_failed: std::cell::Cell::new(false),
            silence_logged: false,
            kinds_logged: 0,
            lobby: Vec::new(),
        }
    }

    /// This machine's mods (see the field), sent after the parts by the guest (call
    /// [`Meeting::set_parts`] first): the host names the mods that differ in its refusal, and
    /// works out the levels of map-only mods the two machines do not share.
    pub fn set_mods(&mut self, mods: &str) {
        self.mods = mods.to_string();
        if self.role == Role::Guest && !self.hello.is_empty() {
            put_bytes(&mut self.hello, mods.as_bytes());
        }
    }

    /// This machine's data checksum part by part ("code=…;sounds=…;mods=…", each part's own
    /// checksum): the guest sends it after its hello, the host compares it with its own when the
    /// whole checksum differs, so that the refusal says which part differs. The whole checksum
    /// alone still decides.
    pub fn set_parts(&mut self, parts: &str) {
        self.parts = parts.to_string();
        if self.role == Role::Guest && !self.hello.is_empty() {
            put_bytes(&mut self.hello, parts.as_bytes());
        }
    }

    /// Host: the reason of a refusal made since the last call (once per reason), for the
    /// player's own files.
    pub fn take_refusal(&mut self) -> Option<String> {
        self.refusal_new.take()
    }

    /// Host: answers the Join page's finds while it waits for its guest, with its player's
    /// `name` and its `map` (lockstep_find.rs).
    pub fn list_as(&mut self, name: &str, map: &str) {
        let port = self.sock.local_addr().map_or(0, |a| a.port());
        let clock = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
        let id = checksum(&[clock.to_le_bytes(), u64::from(std::process::id()).to_le_bytes()].concat());
        crate::lockstep_find::listed_here(id);
        self.listing = Some(Listing { id, name: name.to_string(), map: map.to_string(), port, build: self.ours.build.clone(), checksum: self.ours.checksum });
    }

    /// The lobby's datagrams read since the last call.
    pub fn take_lobby(&mut self) -> Vec<(Vec<u8>, SocketAddr)> {
        std::mem::take(&mut self.lobby)
    }

    /// Bytes received of the other machine's blob, and its size (for a progress line).
    pub fn progress(&self) -> (usize, usize) {
        let got = self.inc.chunks.iter().flatten().map(Vec::len).sum();
        (got, self.inc.total.unwrap_or(0))
    }

    /// The other machine answered (the meeting is past the hello).
    pub fn met(&self) -> bool {
        self.start.is_some()
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    fn send(&self, b: &[u8]) {
        if let Some(p) = self.peer {
            if let Err(e) = self.sock.send_to(b, p) {
                if !self.send_failed.replace(true) {
                    eprintln!("lockstep: cannot send to {p}: {e}");
                }
            }
        }
    }

    /// Sends what is due, reads what came; Ready once both blobs crossed.
    pub fn poll(&mut self) -> MeetPoll {
        if self.started.elapsed() > self.timeout {
            return MeetPoll::Failed(if self.start.is_none() {
                match (&self.refused, self.role) {
                    (Some(why), _) => format!("refused by the host: {why}"),
                    (None, Role::Host) => "no guest came".into(),
                    (None, Role::Guest) => "the host does not answer".into(),
                }
            } else {
                "the other machine stopped answering".into()
            });
        }
        // A hello or a welcome with the mods' lists may be longer than the other datagrams.
        let mut buf = vec![0u8; 65536];
        loop {
            let (n, from) = match self.sock.recv_from(&mut buf) {
                Ok(x) => x,
                Err(_) => break,
            };
            if let Some(why) = self.read(&buf[..n].to_vec(), from) {
                return MeetPoll::Failed(why);
            }
        }
        let now = self.now();
        // Guest: the host has said nothing for a while (wrong address, the host not hosting, or
        // no network between the two machines): said once in the log.
        if self.role == Role::Guest && self.start.is_none() && !self.silence_logged && now >= 10.0 {
            self.silence_logged = true;
            let local = self.sock.local_addr().map_or_else(|_| "?".to_string(), |a| a.to_string());
            eprintln!("lockstep: no answer from the host at {} after 10 s (this machine's socket {local}, sending {})", self.peer.map_or_else(|| "?".to_string(), |p| p.to_string()), if self.send_failed.get() { "failed" } else { "fine" });
        }
        if self.start.is_some() {
            self.send_blob(now);
            if std::mem::take(&mut self.ack_due) {
                self.send_ack();
            }
        } else if self.role == Role::Guest && now - self.last_hello >= HELLO_EVERY {
            self.last_hello = now;
            self.send(&self.hello);
        }
        let theirs_done = self.inc.total.is_some() && self.inc.contig >= self.inc.count;
        let mine_done = self.mine_stream.done() || self.peer_stepping;
        if self.start.is_none() || !theirs_done || !mine_done {
            return MeetPoll::Waiting;
        }
        let blob: Vec<u8> = self.inc.chunks.iter().flatten().flat_map(|c| c.iter().copied()).collect();
        let blob = blob[..self.inc.total.unwrap_or(0).min(blob.len())].to_vec();
        if checksum(&blob) != self.inc.sum {
            return MeetPoll::Failed("the other machine's settings or save arrived damaged".into());
        }
        // A last acknowledgement for the other machine, in case it still waits for ours.
        for _ in 0..3 {
            self.send_ack();
        }
        let Some(peer) = self.peer else { return MeetPoll::Failed("no other machine".into()) };
        let sock = match self.sock.try_clone() {
            Ok(s) => s,
            Err(e) => return MeetPoll::Failed(e.to_string()),
        };
        let _ = sock.set_nonblocking(false);
        let mut session = Session::new(sock, peer, self.role, self.delay);
        for b in std::mem::take(&mut self.early) {
            session.read(&b);
        }
        MeetPoll::Ready(Met { session: Box::new(session), peer_size: self.peer_size, start: self.start.clone().unwrap_or_default(), blob, mod_levels: self.mod_levels.clone() })
    }

    fn read(&mut self, b: &[u8], from: SocketAddr) -> Option<String> {
        let mut r = Reader::new(b);
        if r.take(4) != Some(&MAGIC[..]) {
            return None;
        }
        let kind = r.u8()?;
        if kind == crate::lockstep_lobby::KIND_LOBBY {
            if self.lobby.len() < 256 {
                self.lobby.push((b.to_vec(), from));
            }
            return None;
        }
        // The log: the first datagram of each kind from the other machine.
        if kind < 32 && self.kinds_logged & (1 << kind) == 0 {
            self.kinds_logged |= 1 << kind;
            eprintln!("lockstep: meeting: first datagram of kind {kind} from {from} after {:.1} s", self.now());
        }
        if self.peer.is_some_and(|p| p != from) && !(self.role == Role::Host && self.start.is_none()) {
            return None;
        }
        match kind {
            KIND_HELLO if self.role == Role::Host => {
                if self.start.is_some() {
                    // The guest did not get our welcome: again.
                    if self.peer == Some(from) {
                        let w = self.welcome.clone();
                        self.send(&w);
                    }
                    return None;
                }
                let (Some(proto), Some(sum), Some(w), Some(h)) = (r.u16(), r.u64(), r.u32(), r.u32()) else { return None };
                let start = r.bytes().map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
                let build = r.bytes().map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
                // The guest's checksum part by part and its mods (an older guest sends none).
                let their_parts = r.bytes().map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
                let their_mods = r.bytes().map(|b| String::from_utf8_lossy(b).into_owned());
                // The guest's start: empty (it takes the host's), its wishes ("Key=value;…"), or
                // the same start as the host's (both given it).
                let wishes = start.contains('=') && !start.contains('?') && !start.contains('|');
                let same_build = build == self.ours.build;
                let mismatch = proto != PROTOCOL || !same_build || sum != self.ours.checksum || !(start.is_empty() || wishes || start == self.ours.start);
                // The start the host makes for this guest (its wishes taken), or its refusal.
                let sent = if mismatch { String::new() } else { (self.compose)(if wishes { start.as_str() } else { "" }) };
                let composed_refusal = sent.strip_prefix(COMPOSE_REFUSAL).map(str::to_string);
                let composed = composed_refusal.is_some();
                if mismatch || composed {
                    let mut out = MAGIC.to_vec();
                    out.push(KIND_REFUSE);
                    let ours = crate::lockstep_lobby::Game { build: self.ours.build.clone(), checksum: self.ours.checksum, parts: self.parts.clone(), mods: self.mods.clone() };
                    let theirs = crate::lockstep_lobby::Game { build, checksum: sum, parts: their_parts, mods: their_mods.unwrap_or_default() };
                    let why = composed_refusal.unwrap_or_else(|| refusal(&ours, &theirs, proto != PROTOCOL).unwrap_or_else(|| "other map or start".to_string()));
                    // Logged once per reason (a refused guest says hello again until its time is up).
                    if self.refusal_logged.as_deref() != Some(why.as_str()) {
                        eprintln!("lockstep: refused a guest: {why}");
                        self.refusal_logged = Some(why.clone());
                        self.refusal_new = Some(why.clone());
                    }
                    put_bytes(&mut out, why.as_bytes());
                    // A refusal of the texts ends the hosting (Meeting::take_refusal): said again,
                    // the guest asks no more.
                    for _ in 0..if composed { 3 } else { 1 } {
                        let _ = self.sock.send_to(&out, from);
                    }
                    if composed {
                        self.peer = None;
                    }
                    return None;
                }
                self.peer = Some(from);
                self.peer_size = (w as i32, h as i32);
                let mut out = MAGIC.to_vec();
                out.push(KIND_WELCOME);
                out.extend_from_slice(&(self.size.0 as u32).to_le_bytes());
                out.extend_from_slice(&(self.size.1 as u32).to_le_bytes());
                out.extend_from_slice(&(self.delay as u32).to_le_bytes());
                put_bytes(&mut out, sent.as_bytes());
                out.extend_from_slice(&(self.ours.map_sum as u32).to_le_bytes());
                out.extend_from_slice(&((self.ours.map_sum >> 32) as u32).to_le_bytes());
                // The levels of map-only mods the two machines do not share, for both (a guest
                // that sent no mods: every level a map-only mod brings here).
                self.mod_levels = mods_differences(&self.mods, their_mods.as_deref().unwrap_or("")).1;
                let levels: Vec<String> = self.mod_levels.iter().map(|(m, f)| format!("{m}:{f}")).collect();
                put_bytes(&mut out, levels.join(";").as_bytes());
                self.welcome = out.clone();
                self.send(&out);
                self.start = Some(Agreement { checksum: self.ours.checksum, start: sent, map_sum: self.ours.map_sum, build: self.ours.build.clone() });
            }
            KIND_FIND if self.role == Role::Host && self.start.is_none() && is_find(b) => {
                if let Some(l) = &self.listing {
                    let _ = self.sock.send_to(&here_datagram(l), from);
                }
            }
            KIND_WELCOME if self.role == Role::Guest && self.start.is_none() => {
                let (Some(w), Some(h), Some(d)) = (r.u32(), r.u32(), r.u32()) else { return None };
                let start = r.bytes().map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
                let map_sum = r.u64().unwrap_or(0);
                let levels = r.bytes().map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
                self.mod_levels = levels.split(';').filter_map(|l| l.split_once(':')).map(|(m, f)| (m.to_string(), f.to_string())).collect();
                self.peer_size = (w as i32, h as i32);
                self.delay = u64::from(d);
                self.start = Some(Agreement { checksum: self.ours.checksum, start, map_sum, build: self.ours.build.clone() });
            }
            KIND_REFUSE if self.role == Role::Guest && self.start.is_none() => {
                let why = r.bytes().map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
                // A refusal is final (another build, other files or mods, another start): the
                // guest is told at once instead of after its whole wait.
                return Some(format!("refused by the host: {why}"));
            }
            KIND_BLOB if self.start.is_some() => {
                let (Some(total), Some(count), Some(index), Some(sum)) = (r.u32(), r.u32(), r.u32(), r.u64()) else { return None };
                let (total, count, index) = (total as usize, count as usize, index as usize);
                // A damaged or foreign datagram is dropped (Incoming::accept).
                if self.inc.accept(total, count, index, sum, r.bytes()) {
                    self.ack_due = true;
                }
            }
            KIND_BLOB_ACK if self.start.is_some() => {
                let (Some(contig), Some(past)) = (r.u32(), r.u64()) else { return None };
                let now = self.now();
                self.mine_stream.acknowledged(contig as usize, past, &mut self.pace, now);
            }
            // The other player gave up the meeting (`cancel`): the guest is told; the host waits
            // for another guest, as before this one came.
            KIND_BYE if self.peer == Some(from) && self.start.is_some() => {
                if self.role == Role::Guest {
                    return Some("the other player left".into());
                }
                eprintln!("lockstep: the guest left the meeting, waiting for another one");
                self.peer = None;
                self.start = None;
                self.welcome.clear();
                self.peer_size = (0, 0);
                self.mine_stream = PacedStream::new(chunks_of(self.mine.len()));
                self.pace = Pace::default();
                self.ack_due = false;
                self.inc = Incoming::default();
                self.early.clear();
                self.peer_stepping = false;
            }
            KIND_STEPS => {
                // The other machine is done with the meeting.
                self.peer_stepping = true;
                self.early.push(b.to_vec());
            }
            _ => {}
        }
        None
    }

    /// Sends the chunks of this machine's blob due at `now`.
    fn send_blob(&mut self, now: f64) {
        let due = self.mine_stream.take_due(&mut self.pace, now, None);
        if due.is_empty() {
            return;
        }
        let count = chunks_of(self.mine.len());
        let sum = checksum(&self.mine);
        let head = |index: usize| {
            let mut out = MAGIC.to_vec();
            out.push(KIND_BLOB);
            out.extend_from_slice(&(self.mine.len() as u32).to_le_bytes());
            out.extend_from_slice(&(count as u32).to_le_bytes());
            out.extend_from_slice(&(index as u32).to_le_bytes());
            out.extend_from_slice(&(sum as u32).to_le_bytes());
            out.extend_from_slice(&((sum >> 32) as u32).to_le_bytes());
            out
        };
        if count == 0 {
            // An empty blob: its header alone.
            self.send(&head(0));
            return;
        }
        for i in due {
            let mut out = head(i);
            put_bytes(&mut out, &self.mine[i * CHUNK..((i + 1) * CHUNK).min(self.mine.len())]);
            self.send(&out);
        }
    }

    fn send_ack(&self) {
        if self.inc.total.is_none() {
            return;
        }
        let mut out = MAGIC.to_vec();
        out.push(KIND_BLOB_ACK);
        // An empty blob counts as one chunk received.
        let contig = if self.inc.count == 0 { 1 } else { self.inc.contig };
        out.extend_from_slice(&(contig as u32).to_le_bytes());
        out.extend_from_slice(&chunks_past(&self.inc.chunks, self.inc.contig).to_le_bytes());
        self.send(&out);
    }

    /// This player gives the meeting up (Escape on the waiting sign): the other machine, once it
    /// answered, is told (a guest goes back to its menus, a host waits for another guest), and
    /// the socket is closed. A guest always tells its host (its welcome may have been lost on
    /// the way: the host may have met it already).
    pub fn cancel(self) {
        if self.start.is_some() || self.role == Role::Guest {
            let mut out = MAGIC.to_vec();
            out.push(KIND_BYE);
            for _ in 0..3 {
                self.send(&out);
            }
        }
    }

    /// Seconds since the meeting began.
    pub fn elapsed(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Blocking meeting (capture runs and tests): polls until ready or failed.
    pub fn wait(mut self) -> Result<Met, String> {
        loop {
            match self.poll() {
                MeetPoll::Ready(m) => return Ok(m),
                MeetPoll::Failed(e) => return Err(e),
                MeetPoll::Waiting => std::thread::sleep(Duration::from_millis(2)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    /// Damaged or hostile blob datagrams never break the meeting: a huge announced size, a count
    /// that does not match the size, an index past the count kept from the first datagram, a
    /// later datagram announcing another blob, chunks of the wrong length or missing data are
    /// all ignored; the right chunks still make the blob.
    #[test]
    fn blob_chunks_are_checked() {
        use super::{Incoming, BLOB_MAX, CHUNK};
        let blob: Vec<u8> = (0..2500u32).map(|i| i as u8).collect();
        let chunk = |i: usize| &blob[i * CHUNK..((i + 1) * CHUNK).min(blob.len())];
        let mut inc = Incoming::default();
        assert!(!inc.accept(BLOB_MAX + 1, (BLOB_MAX + 1).div_ceil(CHUNK), 0, 7, Some(&blob[..CHUNK])), "too big");
        assert!(!inc.accept(2500, 1_000_000, 0, 7, Some(chunk(0))), "count not the size's");
        assert!(inc.total.is_none(), "nothing fixed by a refused datagram");
        assert!(inc.accept(2500, 3, 1, 7, Some(chunk(1))));
        assert!(!inc.accept(2500, 3, 3, 7, Some(chunk(2))), "index past the count");
        assert!(!inc.accept(250_000, 250, 200, 7, Some(chunk(0))), "another blob announced later");
        assert!(!inc.accept(2500, 3, 1, 8, Some(chunk(1))), "another checksum");
        assert!(!inc.accept(2500, 3, 0, 7, Some(&blob[..10])), "short chunk");
        assert!(!inc.accept(2500, 3, 2, 7, Some(chunk(1))), "last chunk of the wrong length");
        assert!(!inc.accept(2500, 3, 0, 7, None), "no data");
        assert!(inc.accept(2500, 3, 0, 7, Some(chunk(0))));
        assert!(inc.accept(2500, 3, 2, 7, Some(chunk(2))));
        assert_eq!(inc.contig, 3);
        let got: Vec<u8> = inc.chunks.iter().flatten().flatten().copied().collect();
        assert_eq!(got, blob);
        // An empty blob: its header alone.
        let mut empty = Incoming::default();
        assert!(empty.accept(0, 0, 0, 1, None));
        assert_eq!(empty.total, Some(0));
    }

    use super::*;

    #[test]
    fn pack_round_trip() {
        let e = vec![("profile/User.ini".to_string(), b"[Engine.Input]\r\nW=MoveForward\r\n".to_vec()), ("save/x.sav".to_string(), vec![0u8; 5000])];
        assert_eq!(unpack(&pack(&e)), Some(e));
        assert_eq!(unpack(&[]), Some(Vec::new()));
    }

    #[test]
    fn meeting_over_loopback_with_blobs() {
        let port = 47_900 + (std::process::id() % 50) as u16;
        let a = Agreement { checksum: 7, start: "Plage01".into(), map_sum: 9, build: "b".into() };
        let big: Vec<u8> = (0..123_457u32).map(|i| (i * 31 % 251) as u8).collect();
        let host = Meeting::host(port, a.clone(), Box::new(|w: &str| format!("Plage01|{w}")), (1280, 720), Some(2), big.clone(), Duration::from_secs(20)).unwrap();
        let guest = Meeting::join(format!("127.0.0.1:{port}").parse().unwrap(), Agreement { checksum: 7, start: "Chars=1.0".into(), map_sum: 0, build: "b".into() }, (800, 600), b"mine".to_vec(), Duration::from_secs(20)).unwrap();
        let h = std::thread::spawn(move || host.wait());
        let g = guest.wait().unwrap();
        let h = h.join().unwrap().unwrap();
        assert_eq!(g.blob, big);
        assert_eq!(h.blob, b"mine".to_vec());
        assert_eq!(g.start.start, "Plage01|Chars=1.0");
        assert_eq!((g.peer_size, h.peer_size), ((1280, 720), (800, 600)));
    }

    /// On a link of 150 ms each way that loses nothing, the settings and save cross nearly without
    /// a datagram sent twice (a fixed 0.03 s sent each one about ten times).
    #[test]
    fn a_slow_link_is_not_flooded() {
        let free = || UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        let (port, relay) = (free().local_addr().unwrap().port(), free());
        let to_relay = relay.local_addr().unwrap();
        relay.set_read_timeout(Some(Duration::from_millis(1))).unwrap();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = stop.clone();
        let link = std::thread::spawn(move || {
            let host: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
            let (mut guest, mut chunks, mut buf) = (None, 0, [0u8; 2048]);
            let mut air = std::collections::VecDeque::new();
            while !flag.load(std::sync::atomic::Ordering::Relaxed) {
                if let Ok((n, from)) = relay.recv_from(&mut buf) {
                    if from != host {
                        guest = Some(from);
                    }
                    chunks += usize::from(n > 4 && buf[4] == KIND_BLOB);
                    air.push_back((Instant::now() + Duration::from_millis(150), from == host, buf[..n].to_vec()));
                }
                while air.front().is_some_and(|d: &(Instant, bool, Vec<u8>)| d.0 <= Instant::now()) {
                    let Some((_, to_guest, b)) = air.pop_front() else { break };
                    if let Some(to) = if to_guest { guest } else { Some(host) } {
                        let _ = relay.send_to(&b, to);
                    }
                }
            }
            chunks
        });
        let a = Agreement { checksum: 7, start: "Plage01".into(), map_sum: 9, build: "b".into() };
        let save: Vec<u8> = (0..150_000u32).map(|i| (i * 31 % 251) as u8).collect();
        let host = Meeting::host(port, a, Box::new(|w: &str| format!("Plage01|{w}")), (1280, 720), Some(2), save.clone(), Duration::from_secs(20)).unwrap();
        let guest = Meeting::join(to_relay, Agreement { checksum: 7, start: String::new(), map_sum: 0, build: "b".into() }, (800, 600), b"mine".to_vec(), Duration::from_secs(20)).unwrap();
        let h = std::thread::spawn(move || host.wait());
        let g = guest.wait().unwrap();
        let h = h.join().unwrap().unwrap();
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let chunks = link.join().unwrap();
        assert_eq!((g.blob, h.blob), (save, b"mine".to_vec()));
        // 150 chunks and the guest's one are needed.
        assert!((151..200).contains(&chunks), "{chunks} datagrams sent for 151 needed");
    }

    /// Two different builds never meet: the host refuses the guest whose build (commit, changes,
    /// features, platform) is not its own, and says which ones.
    #[test]
    fn other_build_is_refused() {
        let port = 47_960 + (std::process::id() % 30) as u16;
        let a = Agreement { checksum: 7, start: "Plage01".into(), map_sum: 9, build: "1111aaaa|dx11,improved|release|x86_64-pc-windows-msvc|release".into() };
        let host = Meeting::host(port, a, Box::new(|w: &str| format!("Plage01|{w}")), (1280, 720), Some(2), Vec::new(), Duration::from_secs(4)).unwrap();
        let other = Agreement { checksum: 7, start: String::new(), map_sum: 0, build: "2222bbbb+dirty|improved|release|x86_64-pc-windows-msvc|release".into() };
        let guest = Meeting::join(format!("127.0.0.1:{port}").parse().unwrap(), other, (800, 600), Vec::new(), Duration::from_secs(3)).unwrap();
        let h = std::thread::spawn(move || host.wait());
        let t = Instant::now();
        let g = guest.wait();
        assert!(t.elapsed() < Duration::from_millis(1500), "refusal told after {:?}", t.elapsed());
        let _ = h.join();
        let why = g.err().expect("refused");
        assert!(why.contains("refused by the host") && why.contains("other game version"), "{why}");
        assert!(why.contains("1111aaaa") && why.contains("2222bbbb+dirty"), "{why}");
    }

    /// Other game files are refused and the refusal names the parts that differ (the guest's
    /// parts follow its hello); a guest without parts gets the general reason. The whole checksum
    /// alone decides: the same parts with another checksum are still refused.
    #[test]
    fn other_files_are_refused_by_part() {
        let refuse = |guest_sum: u64, host_parts: &str, guest_parts: Option<&str>| {
            let port = UdpSocket::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
            let a = Agreement { checksum: 7, start: "Plage01".into(), map_sum: 9, build: "b".into() };
            let mut host = Meeting::host(port, a, Box::new(|w: &str| format!("Plage01|{w}")), (1280, 720), Some(2), Vec::new(), Duration::from_secs(4)).unwrap();
            host.set_parts(host_parts);
            let other = Agreement { checksum: guest_sum, start: String::new(), map_sum: 0, build: "b".into() };
            let mut guest = Meeting::join(format!("127.0.0.1:{port}").parse().unwrap(), other, (800, 600), Vec::new(), Duration::from_secs(3)).unwrap();
            if let Some(p) = guest_parts {
                guest.set_parts(p);
            }
            let h = std::thread::spawn(move || {
                let mut host = host;
                let t = Instant::now();
                while t.elapsed() < Duration::from_secs(2) {
                    let _ = host.poll();
                    if let Some(r) = host.take_refusal() {
                        return Some(r);
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                None
            });
            let why = guest.wait().err().expect("refused");
            (why, h.join().unwrap())
        };
        let (why, host_saw) = refuse(8, "code=1;sounds=2;mods=3", Some("code=1;sounds=5;mods=3"));
        assert!(why.contains("other game files") && why.contains("differ: sounds;"), "{why}");
        assert!(host_saw.is_some_and(|r| r.contains("differ: sounds;")));
        let (why, _) = refuse(8, "code=1;sounds=2;mods=3", Some("code=4;sounds=2;mods=6"));
        assert!(why.contains("differ: code, mods;"), "{why}");
        let (why, _) = refuse(8, "code=1;sounds=2;mods=3", None);
        assert!(why.contains("other game files (code, sounds and voices) or mods"), "{why}");
        let (why, _) = refuse(8, "code=1;sounds=2;mods=3", Some("code=1;sounds=2;mods=3"));
        assert!(why.contains("other game files"), "{why}");
        assert_eq!(super::differing_parts("a=1;b=2", "b=2;a=1"), Vec::<String>::new());
        assert_eq!(super::differing_parts("a=1;b=2", "a=1"), vec!["b".to_string()]);
        assert_eq!(super::differing_parts("", "a=1"), Vec::<String>::new());
    }

    /// The mods both machines must have the same are compared by folder; the levels the map-only
    /// mods bring do not stop the meeting: both machines are told which levels they do not
    /// share (one only has the mod, or another version, or another mod brings the same level).
    /// The refusal for common mods names their folders. Negative control: the same lists
    /// differ in nothing.
    #[test]
    fn map_only_mods_are_compared_by_level() {
        let host_mods = "c:shared:1;m:bar01:barfight:5;m:spads99:extra:7;m:same01:same:3";
        let guest_mods = "c:shared:1;m:spads99:extra:8;m:same01:same:3;m:hual99:other:2";
        let (common, levels) = mods_differences(host_mods, guest_mods);
        assert!(common.is_empty());
        assert_eq!(levels, vec![("bar01".to_string(), "barfight".to_string()), ("hual99".to_string(), "other".to_string()), ("spads99".to_string(), "extra".to_string())]);
        assert_eq!(mods_differences(host_mods, host_mods), (Vec::new(), Vec::new()));
        assert_eq!(mods_differences("c:a:1;c:b:2", "c:a:1;c:b:3;c:c:4").0, vec!["b".to_string(), "c".to_string()]);
        // Over the network: same checksum (the map-only mods are not in it), the levels given to
        // both machines.
        let port = UdpSocket::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
        let a = Agreement { checksum: 7, start: "Plage01".into(), map_sum: 9, build: "b".into() };
        let mut host = Meeting::host(port, a, Box::new(|w: &str| format!("Plage01|{w}")), (1280, 720), Some(2), Vec::new(), Duration::from_secs(10)).unwrap();
        host.set_parts("code=1;sounds=2;mods=3");
        host.set_mods(host_mods);
        let mut guest = Meeting::join(format!("127.0.0.1:{port}").parse().unwrap(), Agreement { checksum: 7, start: String::new(), map_sum: 0, build: "b".into() }, (800, 600), Vec::new(), Duration::from_secs(10)).unwrap();
        guest.set_parts("code=1;sounds=2;mods=3");
        guest.set_mods(guest_mods);
        let h = std::thread::spawn(move || host.wait());
        let g = guest.wait().expect("met");
        let h = h.join().unwrap().expect("met");
        assert_eq!(h.mod_levels, levels);
        assert_eq!(g.mod_levels, levels);
        // Common mods that differ: refused, the folders named.
        let port = UdpSocket::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
        let a = Agreement { checksum: 7, start: "Plage01".into(), map_sum: 9, build: "b".into() };
        let mut host = Meeting::host(port, a, Box::new(|w: &str| format!("Plage01|{w}")), (1280, 720), Some(2), Vec::new(), Duration::from_secs(4)).unwrap();
        host.set_parts("code=1;sounds=2;mods=3");
        host.set_mods("c:shared:1");
        let mut guest = Meeting::join(format!("127.0.0.1:{port}").parse().unwrap(), Agreement { checksum: 8, start: String::new(), map_sum: 0, build: "b".into() }, (800, 600), Vec::new(), Duration::from_secs(3)).unwrap();
        guest.set_parts("code=1;sounds=2;mods=4");
        guest.set_mods("c:shared:2;c:blaster:5");
        let h = std::thread::spawn(move || {
            let mut host = host;
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(2) {
                let _ = host.poll();
                std::thread::sleep(Duration::from_millis(2));
            }
        });
        let why = guest.wait().err().expect("refused");
        let _ = h.join();
        assert!(why.contains("differ: mods;") && why.contains("mods: blaster, shared;"), "{why}");
    }

    /// Polls `m` until `done` says so (at most 3 s); its last answer.
    fn poll_until(m: &mut Meeting, done: impl Fn(&MeetPoll, &Meeting) -> bool) -> MeetPoll {
        let t = Instant::now();
        loop {
            let p = m.poll();
            if done(&p, m) || t.elapsed() > Duration::from_secs(3) {
                return p;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// A meeting given up (Escape on the waiting sign) closes its socket at once and tells the
    /// other machine: a guest that leaves a host that met it lets the host wait for another
    /// guest (who then meets it); a host that leaves sends its met guest back to its menus at
    /// once ("the other player left"), long before its time is up; a guest whose host never
    /// answers leaves at once; the host's port is free again.
    #[test]
    fn a_meeting_given_up_tells_the_other_machine() {
        // A free port of this machine (another test or game may hold a fixed one).
        let port = UdpSocket::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
        let addr: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
        let a = Agreement { checksum: 7, start: "Plage01".into(), map_sum: 9, build: "b".into() };
        let wish = || Agreement { checksum: 7, start: String::new(), map_sum: 0, build: "b".into() };
        let long = Duration::from_secs(60);
        let mut host = Meeting::host(port, a.clone(), Box::new(|w: &str| format!("Plage01|{w}")), (1280, 720), Some(2), vec![1; 5000], long).unwrap();
        // A guest says hello, the host welcomes it, then the guest gives up.
        let mut guest = Meeting::join(addr, wish(), (800, 600), b"first".to_vec(), long).unwrap();
        assert!(matches!(guest.poll(), MeetPoll::Waiting));
        assert!(matches!(poll_until(&mut host, |_, m| m.met()), MeetPoll::Waiting));
        assert!(host.met(), "the host met the first guest");
        guest.cancel();
        let p = poll_until(&mut host, |_, m| !m.met());
        assert!(matches!(p, MeetPoll::Waiting), "the host keeps waiting, it does not fail");
        assert!(!host.met(), "the host waits for another guest");
        // Another guest meets it.
        let second = Meeting::join(addr, wish(), (640, 480), b"second".to_vec(), Duration::from_secs(10)).unwrap();
        let g = std::thread::spawn(move || second.wait());
        let h = match poll_until(&mut host, |p, _| !matches!(p, MeetPoll::Waiting)) {
            MeetPoll::Ready(m) => m,
            MeetPoll::Failed(e) => panic!("{e}"),
            MeetPoll::Waiting => panic!("the second guest never met the host"),
        };
        assert_eq!((h.blob.as_slice(), h.peer_size), (&b"second"[..], (640, 480)));
        let _ = g.join().unwrap().unwrap();
        drop(h);
        host.cancel();
        // A host that leaves its met guest: the guest is told at once.
        let mut host = Meeting::host(port, a.clone(), Box::new(|w: &str| format!("Plage01|{w}")), (1280, 720), Some(2), vec![1; 5000], long).unwrap();
        let mut guest = Meeting::join(addr, wish(), (800, 600), vec![2; 5000], long).unwrap();
        let t = Instant::now();
        while !guest.met() && t.elapsed() < Duration::from_secs(3) {
            assert!(matches!(guest.poll(), MeetPoll::Waiting));
            // The host is left where it is once the guest met it (still before the session).
            if !guest.met() {
                assert!(matches!(host.poll(), MeetPoll::Waiting));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(guest.met(), "the guest met the host");
        let t = Instant::now();
        host.cancel();
        match poll_until(&mut guest, |p, _| !matches!(p, MeetPoll::Waiting)) {
            MeetPoll::Failed(why) => assert!(why.contains("other player left"), "{why}"),
            _ => panic!("the guest was not told that the host left"),
        }
        assert!(t.elapsed() < Duration::from_secs(2));
        drop(guest);
        // The host's port is free again at once (its socket closed with the meeting).
        let host = Meeting::host(port, a.clone(), Box::new(|w: &str| w.to_string()), (1280, 720), Some(2), Vec::new(), long).expect("the port is free again");
        // A host still waiting, no guest ever came: given up, its port is free again too.
        host.cancel();
        let host = Meeting::host(port, a, Box::new(|w: &str| w.to_string()), (1280, 720), Some(2), Vec::new(), long).expect("the waiting host's port is free again");
        host.cancel();
        // A guest whose host never answers (nothing on that port): it leaves at once.
        let nobody: SocketAddr = format!("127.0.0.1:{}", port + 1).parse().unwrap();
        let mut guest = Meeting::join(nobody, wish(), (800, 600), Vec::new(), long).unwrap();
        assert!(matches!(guest.poll(), MeetPoll::Waiting));
        let t = Instant::now();
        guest.cancel();
        assert!(t.elapsed() < Duration::from_millis(500));
    }
}
