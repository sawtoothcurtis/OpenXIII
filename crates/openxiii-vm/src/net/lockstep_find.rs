//! Network co-op in lockstep: finding the co-op games open on the local network, for the Join
//! page's list (improved build).
//!
//! A guest sends a small "find" datagram, a few times a second, to the game's default port on
//! every local broadcast address (one per network adapter, a VPN's included) and to
//! 255.255.255.255. A host whose meeting still waits for its guest (lockstep_meet.rs) answers
//! with a "here" datagram: its player's name, its map, its port, its build and the checksum of
//! its game files, so that the page can show a game this build would be refused by as another
//! version instead of a game to join. The classic multiplayer LAN list (ipdrv.rs, UdpBeacon) is
//! not used nor changed: co-op hosts are not listen servers.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

use crate::lockstep::{put_bytes, Reader, MAGIC, PROTOCOL};

pub(crate) const KIND_FIND: u8 = 8;
pub(crate) const KIND_HERE: u8 = 9;
/// A host's call to a guest it knows (or may find on a small network): the same body as a
/// "here" answer, sent unasked (see `GUEST_FIND_PORT`). Kind 10 is the lobby's.
pub(crate) const KIND_CALL: u8 = 11;

/// The Join page's search listens on this port when it is free, and the guest's lobby on the next
/// one: a host calls them there unasked. A network that drops what a phone starts (seen with
/// ZeroTier on a phone over mobile data) or a firewall that lets in only the answers to what this
/// machine sent still lets the two machines meet once the host has called first. Both are inside
/// the game's port range (7777 to 7790), which a firewall rule for the game already covers.
pub const GUEST_FIND_PORT: u16 = 7789;
pub const GUEST_LOBBY_PORT: u16 = 7790;
/// A game known only from a host's call: any real answer replaces its address (see `FASTER`).
const CALL_RTT: f64 = 5.0;

/// Time between two finds sent (seconds).
const FIND_EVERY: f64 = 0.4;
/// A host not heard from for this long leaves the list.
const FORGET: Duration = Duration::from_secs(3);
/// The broadcast addresses are asked for again this often (an adapter coming up, a VPN started).
const ADAPTERS_EVERY: f64 = 5.0;
/// Most hosts kept.
pub const FOUND_MAX: usize = 8;
/// Longest name or map kept from an answer (characters).
const TEXT_MAX: usize = 40;
/// Most datagrams read in one poll (the page polls once a frame): a network that keeps sending
/// never holds the frame up.
pub const READS_MAX: usize = 32;
/// Most broadcast addresses a find goes to (machines with many virtual adapters).
const TARGETS_MAX: usize = 16;

/// The listings this program answers with (its own lobby or meeting, the ids it drew).
static OWN_LISTINGS: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());
/// The own listings kept, at most (the oldest forgotten).
const OWN_LISTINGS_MAX: usize = 16;

/// This program lists a game under `id`: its own answer, heard back through a VPN whose address
/// the system does not report as this machine's, is never offered on its Join page.
pub fn listed_here(id: u64) {
    if let Ok(mut v) = OWN_LISTINGS.lock() {
        if !v.contains(&id) {
            if v.len() >= OWN_LISTINGS_MAX {
                v.remove(0);
            }
            v.push(id);
        }
    }
}

fn is_listed_here(id: u64) -> bool {
    OWN_LISTINGS.lock().is_ok_and(|v| v.contains(&id))
}

/// An answer from another address of a host already found replaces its address when it came
/// this much faster (the local network rather than a VPN that relays it).
const FASTER: f64 = 0.7;

/// This build and the checksum of its game files and mods, given by the game window (they are
/// the viewer's: its OXIII_BUILD_ID and the meeting's data checksum).
type OwnGame = Box<dyn Fn() -> (String, u64) + Send>;
static OWN_GAME: std::sync::Mutex<Option<OwnGame>> = std::sync::Mutex::new(None);

/// Sets how to know this build and its game files (see [`own_game`]).
pub fn set_own_game(f: OwnGame) {
    if let Ok(mut g) = OWN_GAME.lock() {
        *g = Some(f);
    }
}

/// This build and the checksum of its game files (None before the game window gave them).
pub fn own_game() -> Option<(String, u64)> {
    OWN_GAME.lock().ok().and_then(|g| g.as_ref().map(|f| f()))
}

/// What a waiting host says about its game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    /// A number the host drew for this game (the same host heard on two networks is one game).
    pub id: u64,
    /// Its player's co-op name.
    pub name: String,
    /// The map it starts on.
    pub map: String,
    /// The port its meeting listens on.
    pub port: u16,
    /// Its build (OXIII_BUILD_ID of the viewer).
    pub build: String,
    /// The checksum of its game files and mods (the meeting's agreement).
    pub checksum: u64,
}

/// The find datagram a guest sends.
pub fn find_datagram() -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.push(KIND_FIND);
    out.extend_from_slice(&PROTOCOL.to_le_bytes());
    out
}

/// True for a find datagram of this protocol.
pub fn is_find(b: &[u8]) -> bool {
    let mut r = Reader::new(b);
    r.take(4) == Some(&MAGIC[..]) && r.u8() == Some(KIND_FIND) && r.u16() == Some(PROTOCOL)
}

fn cut(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(TEXT_MAX).collect()
}

/// A host's answer.
pub fn here_datagram(l: &Listing) -> Vec<u8> {
    listing_datagram(KIND_HERE, l)
}

/// A host's call (see `KIND_CALL`).
pub fn call_datagram(l: &Listing) -> Vec<u8> {
    listing_datagram(KIND_CALL, l)
}

fn listing_datagram(kind: u8, l: &Listing) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.push(kind);
    out.extend_from_slice(&PROTOCOL.to_le_bytes());
    out.extend_from_slice(&l.port.to_le_bytes());
    out.extend_from_slice(&(l.id as u32).to_le_bytes());
    out.extend_from_slice(&((l.id >> 32) as u32).to_le_bytes());
    out.extend_from_slice(&(l.checksum as u32).to_le_bytes());
    out.extend_from_slice(&((l.checksum >> 32) as u32).to_le_bytes());
    put_bytes(&mut out, cut(&l.name).as_bytes());
    put_bytes(&mut out, cut(&l.map).as_bytes());
    put_bytes(&mut out, l.build.as_bytes());
    out
}

/// See [`here_datagram`]: the protocol of the host and what it said. None for anything else.
pub fn read_here(b: &[u8]) -> Option<(u16, Listing)> {
    read_listing(b).filter(|(call, ..)| !call).map(|(_, p, l)| (p, l))
}

/// A host's answer or call: whether it was a call, the host's protocol and what it said.
pub fn read_listing(b: &[u8]) -> Option<(bool, u16, Listing)> {
    let mut r = Reader::new(b);
    if r.take(4) != Some(&MAGIC[..]) {
        return None;
    }
    let call = match r.u8()? {
        KIND_HERE => false,
        KIND_CALL => true,
        _ => return None,
    };
    let proto = r.u16()?;
    let port = r.u16()?;
    let id = r.u64()?;
    let checksum = r.u64()?;
    let text = |r: &mut Reader| r.bytes().map(|b| cut(&String::from_utf8_lossy(b)));
    let name = text(&mut r)?;
    let map = text(&mut r)?;
    let build = String::from_utf8_lossy(r.bytes()?).into_owned();
    Some((call, proto, Listing { id, name, map, port, build, checksum }))
}

/// A co-op game found on the network.
#[derive(Clone, Debug)]
pub struct Found {
    /// Where to join it (the host's address as seen from here, its meeting's port).
    pub addr: SocketAddrV4,
    pub listing: Listing,
    /// This build could join it (same protocol, build and game files).
    pub same_game: bool,
    seen: Instant,
    /// Seconds between the last finds sent and this answer (the address's round trip).
    pub(crate) rtt: f64,
}

/// An answer read: a host already found is updated (its address replaced by this one when it
/// came clearly faster), a new one added.
fn merge_answer(found: &mut Vec<Found>, new: Found, log: bool) {
    // The same host heard on two networks (its LAN and a VPN, or this computer): one row.
    let same_host = |f: &Found| f.addr == new.addr || f.listing.id == new.listing.id;
    if let Some(f) = found.iter_mut().find(|f| same_host(f)) {
        if f.addr == new.addr {
            // A call says nothing of the round trip measured by the answers.
            if new.rtt < CALL_RTT {
                f.rtt = new.rtt;
            }
        } else if new.rtt < f.rtt * FASTER {
            // Nearer by this address (both machines on one Wi-Fi and in a VPN).
            if log {
                eprintln!("co-op search: {} reached faster at {} ({:.0} ms against {:.0} ms)", f.addr, new.addr, new.rtt * 1000.0, f.rtt * 1000.0);
            }
            f.addr = new.addr;
            f.rtt = new.rtt;
        }
        f.listing = new.listing;
        f.same_game = new.same_game;
        f.seen = new.seen;
    } else if found.len() < FOUND_MAX {
        found.push(new);
    }
}

/// The guest's side: sends finds and keeps the hosts that answered.
pub struct Finder {
    sock: UdpSocket,
    port: u16,
    /// This build and the checksum of its game files (None: every game shown as joinable).
    ours: Option<(String, u64)>,
    started: Instant,
    last_find: f64,
    last_adapters: f64,
    targets: Vec<SocketAddr>,
    /// Fixed targets (tests): the adapters are not asked.
    fixed: bool,
    /// Hosts asked directly as well (the address typed or kept on the Join page): a network
    /// that carries no broadcast (a VPN such as ZeroTier on a phone) still lists their game.
    direct: Vec<SocketAddr>,
    found: Vec<Found>,
    /// This program's own listings are left out (not in the tests, whose hosts run in-process).
    skip_own: bool,
    /// The log: what was asked and answered is written down (not in the tests).
    log: bool,
    /// The log: the addresses whose first answer was written down.
    heard: Vec<SocketAddrV4>,
    /// Hosts that called this machine: asked directly too, so that they answer.
    called: Vec<SocketAddr>,
    /// Datagrams read by the last poll.
    pub(crate) read_last: usize,
}

impl Finder {
    /// Finds the hosts waiting on `port` (the game's default one) on every local network.
    pub fn new(port: u16, ours: Option<(String, u64)>) -> std::io::Result<Finder> {
        let mut f = Self::make(port, ours, Vec::new(), false)?;
        f.skip_own = true;
        f.log = true;
        eprintln!("co-op search: listening on port {}", f.sock.local_addr().map_or(0, |a| a.port()));
        Ok(f)
    }

    /// This program's own listings are left out (as [`Finder::new`] does).
    pub fn skipping_own(mut self) -> Finder {
        self.skip_own = true;
        self
    }

    /// Finds the hosts waiting on `port` at the given addresses only (tests).
    pub fn at(port: u16, ours: Option<(String, u64)>, targets: Vec<Ipv4Addr>) -> std::io::Result<Finder> {
        let targets = targets.into_iter().map(|a| SocketAddr::V4(SocketAddrV4::new(a, port))).collect();
        Self::make(port, ours, targets, true)
    }

    fn make(port: u16, ours: Option<(String, u64)>, targets: Vec<SocketAddr>, fixed: bool) -> std::io::Result<Finder> {
        // The port hosts call (another game on this machine searching already: any port).
        let sock = match fixed {
            false => UdpSocket::bind(("0.0.0.0", GUEST_FIND_PORT)).or_else(|_| UdpSocket::bind(("0.0.0.0", 0)))?,
            true => UdpSocket::bind(("0.0.0.0", 0))?,
        };
        sock.set_nonblocking(true)?;
        let _ = sock.set_broadcast(true);
        Ok(Finder {
            sock,
            port,
            ours,
            started: Instant::now(),
            last_find: f64::NEG_INFINITY,
            last_adapters: f64::NEG_INFINITY,
            targets,
            fixed,
            direct: Vec::new(),
            found: Vec::new(),
            skip_own: false,
            log: false,
            heard: Vec::new(),
            called: Vec::new(),
            read_last: 0,
        })
    }

    fn broadcast_targets(&self) -> Vec<SocketAddr> {
        let mut v: Vec<Ipv4Addr> = crate::ipdrv::locals_broadcasts();
        v.truncate(TARGETS_MAX);
        v.push(Ipv4Addr::BROADCAST);
        // A host on this same computer (two games side by side).
        v.push(Ipv4Addr::LOCALHOST);
        v.into_iter().map(|a| SocketAddr::V4(SocketAddrV4::new(a, self.port))).collect()
    }

    /// The port its finds leave from (tests).
    #[cfg(test)]
    pub(crate) fn local_port(&self) -> u16 {
        self.sock.local_addr().map_or(0, |a| a.port())
    }

    /// Also asks these hosts directly, besides the broadcasts (see `direct`).
    pub fn set_direct(&mut self, direct: Vec<SocketAddr>) {
        if direct != self.direct {
            if self.log {
                for d in direct.iter().filter(|d| !self.direct.contains(d)) {
                    eprintln!("co-op search: asking {d} directly ({})", crate::ipdrv::route_text(*d));
                }
            }
            self.direct = direct;
            // Asked at once, not at the next find.
            self.last_find = f64::NEG_INFINITY;
        }
    }

    /// Sends what is due and reads the answers: the hosts heard from lately, in the order they
    /// first answered.
    pub fn poll(&mut self) -> &[Found] {
        let now = self.started.elapsed().as_secs_f64();
        if !self.fixed && now - self.last_adapters >= ADAPTERS_EVERY {
            self.last_adapters = now;
            let targets = self.broadcast_targets();
            if self.log && targets != self.targets {
                eprintln!("co-op search: broadcasts to {targets:?} (adapters: {})", crate::ipdrv::adapters_text());
            }
            self.targets = targets;
        }
        if now - self.last_find >= FIND_EVERY {
            self.last_find = now;
            let find = find_datagram();
            let direct = &self.direct[..];
            let mut sent: Vec<&SocketAddr> = Vec::new();
            for t in self.targets.iter().chain(direct.iter()).chain(self.called.iter()) {
                if !sent.contains(&t) {
                    sent.push(t);
                    let _ = self.sock.send_to(&find, t);
                }
            }
        }
        let mut buf = [0u8; 1024];
        let reads = READS_MAX;
        self.read_last = 0;
        for _ in 0..reads {
            self.read_last += 1;
            let (n, from) = match self.sock.recv_from(&mut buf) {
                Ok(x) => x,
                // Nothing more waiting.
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                // Windows: a find that reached no game comes back as a "port unreachable" error.
                Err(_) => continue,
            };
            let SocketAddr::V4(from) = from else { continue };
            let Some((call, proto, listing)) = read_listing(&buf[..n]) else { continue };
            let addr = SocketAddrV4::new(*from.ip(), listing.port);
            let own = self.skip_own && is_listed_here(listing.id);
            if self.log && self.heard.len() < FOUND_MAX * 2 && !self.heard.contains(&addr) {
                self.heard.push(addr);
                let what = if call { "call" } else { "answer" };
                eprintln!("co-op search: {what} from {from}, {n} bytes (game of {:?}, port {}{})", listing.name, listing.port, if own { ", this machine's own: left out" } else { "" });
            }
            if own {
                continue;
            }
            let host = SocketAddr::V4(addr);
            if call && !self.called.contains(&host) && self.called.len() < FOUND_MAX {
                // Asked back at once: its answers give the address's round trip.
                self.called.push(host);
                self.last_find = f64::NEG_INFINITY;
            }
            let rtt = if call { CALL_RTT } else { (self.started.elapsed().as_secs_f64() - self.last_find).max(0.0) };
            let same_game = proto == PROTOCOL && self.ours.as_ref().is_none_or(|(b, c)| *b == listing.build && *c == listing.checksum);
            let seen = Instant::now();
            merge_answer(&mut self.found, Found { addr, listing, same_game, seen, rtt }, self.log);
        }
        self.found.retain(|f| f.seen.elapsed() < FORGET);
        &self.found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lockstep::Agreement;
    use crate::lockstep_meet::Meeting;

    fn listing() -> Listing {
        Listing {
            id: 0x1234_5678_9abc_def0,
            name: "Jones".into(),
            map: "Plage01".into(),
            port: 7777,
            build: "c4206d279d1c|improved,mods|release|64-little|release".into(),
            checksum: 0xfeed_beef_0bad_cafe,
        }
    }

    #[test]
    fn here_round_trip() {
        let l = listing();
        assert_eq!(read_here(&here_datagram(&l)), Some((PROTOCOL, l.clone())));
        // Long or control characters are cut on both sides.
        let mut long = l.clone();
        long.name = format!("A\u{7}{}", "x".repeat(100));
        let (_, back) = read_here(&here_datagram(&long)).unwrap();
        assert_eq!(back.name.chars().count(), TEXT_MAX);
        assert!(!back.name.contains('\u{7}'));
    }

    #[test]
    fn other_datagrams_are_not_answers() {
        let here = here_datagram(&listing());
        assert!(read_here(&find_datagram()).is_none());
        assert!(read_here(&here[..here.len() - 3]).is_none(), "cut short");
        assert!(read_here(b"OXLX\x09").is_none());
        assert!(read_here(&[]).is_none());
        assert!(is_find(&find_datagram()));
        assert!(!is_find(&here));
        let mut old = find_datagram();
        old[5] ^= 0xff;
        assert!(!is_find(&old), "another protocol");
    }

    fn wait_found(f: &mut Finder, want: usize) -> Vec<Found> {
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end {
            if f.poll().len() >= want {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        f.poll().to_vec()
    }

    /// A host's meeting waiting for its guest answers the Join page's find with its name, map
    /// and port; this build sees it as its own game, another build as another version, and a
    /// host that was not listed does not answer.
    #[test]
    fn a_waiting_host_answers_finds() {
        let port = 48_100 + (std::process::id() % 40) as u16;
        let a = Agreement { checksum: 7, start: "Plage01|Start=NewGame".into(), map_sum: 9, build: "b1".into() };
        let mut host = Meeting::host(port, a, Box::new(|w: &str| w.to_string()), (1280, 720), Some(2), Vec::new(), Duration::from_secs(10)).unwrap();
        host.list_as("Jones", "Plage01");
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let s = stop.clone();
        let h = std::thread::spawn(move || {
            while !s.load(std::sync::atomic::Ordering::Relaxed) {
                let _ = host.poll();
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let mut same = Finder::at(port, Some(("b1".into(), 7)), vec![Ipv4Addr::LOCALHOST]).unwrap();
        let mut other = Finder::at(port, Some(("b2".into(), 7)), vec![Ipv4Addr::LOCALHOST]).unwrap();
        let found = wait_found(&mut same, 1);
        let found_other = wait_found(&mut other, 1);
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = h.join();
        assert_eq!(found.len(), 1, "the host answered");
        let f = &found[0];
        assert_eq!((f.listing.name.as_str(), f.listing.map.as_str(), f.addr), ("Jones", "Plage01", SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)));
        assert!(f.same_game);
        assert_eq!(found_other.len(), 1);
        assert!(!found_other[0].same_game, "another build is another version");

        // Not listed: silent.
        let port = port + 40;
        let a = Agreement { checksum: 7, start: "Plage01".into(), map_sum: 9, build: "b1".into() };
        let mut quiet = Meeting::host(port, a, Box::new(|w: &str| w.to_string()), (1280, 720), Some(2), Vec::new(), Duration::from_secs(10)).unwrap();
        let mut f = Finder::at(port, None, vec![Ipv4Addr::LOCALHOST]).unwrap();
        let end = Instant::now() + Duration::from_millis(800);
        while Instant::now() < end {
            let _ = quiet.poll();
            assert!(f.poll().is_empty(), "a host not listed does not answer");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    /// A host asked directly (the address typed or last joined on the Join page) is listed with
    /// no broadcast reaching it: here the finder's broadcasts go nowhere (no target) and only the
    /// direct find reaches the host.
    #[test]
    fn a_host_asked_directly_is_listed_without_broadcasts() {
        let port = 48_200 + (std::process::id() % 40) as u16;
        let a = Agreement { checksum: 7, start: "Banque01".into(), map_sum: 9, build: "b1".into() };
        let mut host = Meeting::host(port, a, Box::new(|w: &str| w.to_string()), (1280, 720), Some(2), Vec::new(), Duration::from_secs(10)).unwrap();
        host.list_as("Jones", "Banque01");
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let s = stop.clone();
        let h = std::thread::spawn(move || {
            while !s.load(std::sync::atomic::Ordering::Relaxed) {
                let _ = host.poll();
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let mut f = Finder::at(port, Some(("b1".into(), 7)), vec![]).unwrap();
        f.set_direct(vec![SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))]);
        let found = wait_found(&mut f, 1);
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = h.join();
        assert_eq!(found.len(), 1, "the host asked directly answered");
        assert_eq!((found[0].listing.map.as_str(), found[0].addr), ("Banque01", SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)));
        assert!(found[0].same_game);
    }

    /// A network that keeps answering (or a flood on the search's port) never holds a frame up:
    /// one poll reads at most READS_MAX datagrams, keeps at most FOUND_MAX games and returns at
    /// once; the rest waits for the next frames.
    #[test]
    fn a_flood_of_answers_is_read_a_little_each_frame() {
        let mut f = Finder::at(9, None, vec![]).unwrap();
        let to = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, f.sock.local_addr().unwrap().port()));
        let flood = UdpSocket::bind("127.0.0.1:0").unwrap();
        for i in 0..1500u64 {
            let mut l = listing();
            l.id = i;
            let _ = flood.send_to(&here_datagram(&l), to);
        }
        std::thread::sleep(Duration::from_millis(100));
        let t = Instant::now();
        let n = f.poll().len();
        let took = t.elapsed();
        assert!(n <= FOUND_MAX, "{n} games kept");
        assert!(f.read_last <= READS_MAX, "{} datagrams read in one poll", f.read_last);
        assert!(took < Duration::from_millis(50), "one poll took {took:?}");
        // The others are still waiting: read by the next polls, never all at once.
        let _ = f.poll();
        assert_eq!(f.read_last, READS_MAX, "more were waiting");
    }

    /// This program's own listing (its lobby or meeting, heard back through a VPN whose address
    /// the system does not list as its own) is not offered by a finder that skips it; the tests'
    /// finders, whose hosts run in-process, still see it.
    #[test]
    fn this_programs_own_listing_is_left_out() {
        let port = 48_300 + (std::process::id() % 40) as u16;
        let a = Agreement { checksum: 7, start: "Plage01".into(), map_sum: 9, build: "b1".into() };
        let mut host = Meeting::host(port, a, Box::new(|w: &str| w.to_string()), (1280, 720), Some(2), Vec::new(), Duration::from_secs(10)).unwrap();
        host.list_as("Jones", "Plage01");
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let s = stop.clone();
        let h = std::thread::spawn(move || {
            while !s.load(std::sync::atomic::Ordering::Relaxed) {
                let _ = host.poll();
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let mut seen = Finder::at(port, None, vec![Ipv4Addr::LOCALHOST]).unwrap();
        let mut skipping = Finder::at(port, None, vec![Ipv4Addr::LOCALHOST]).unwrap().skipping_own();
        let found = wait_found(&mut seen, 1);
        let end = Instant::now() + Duration::from_millis(800);
        let mut own = 0;
        while Instant::now() < end {
            own = own.max(skipping.poll().len());
            std::thread::sleep(Duration::from_millis(10));
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = h.join();
        assert_eq!(found.len(), 1, "heard by a finder that does not skip it");
        assert_eq!(own, 0, "never offered to this program's own Join page");
    }

    /// The same host heard at two addresses (the local network and a VPN) keeps one row, at the
    /// address that answers clearly faster; a slower one, or one barely faster, changes nothing.
    #[test]
    fn the_faster_address_of_a_host_is_kept() {
        let at = |a: [u8; 4], rtt: f64| Found { addr: SocketAddrV4::new(Ipv4Addr::from(a), 7777), listing: listing(), same_game: true, seen: Instant::now(), rtt };
        let mut found = Vec::new();
        merge_answer(&mut found, at([10, 55, 0, 2], 0.040), false);
        merge_answer(&mut found, at([10, 55, 0, 2], 0.045), false);
        assert_eq!(found.len(), 1);
        merge_answer(&mut found, at([192, 168, 1, 20], 0.040), false);
        assert_eq!(*found[0].addr.ip(), Ipv4Addr::new(10, 55, 0, 2), "barely faster: kept");
        merge_answer(&mut found, at([192, 168, 1, 20], 0.004), false);
        assert_eq!(found.len(), 1, "one row");
        assert_eq!(*found[0].addr.ip(), Ipv4Addr::new(192, 168, 1, 20), "the local network");
        merge_answer(&mut found, at([10, 55, 0, 2], 0.030), false);
        assert_eq!(*found[0].addr.ip(), Ipv4Addr::new(192, 168, 1, 20), "the VPN, slower, does not take it back");
        let mut other = listing();
        other.id += 1;
        merge_answer(&mut found, Found { listing: other, ..at([10, 55, 0, 9], 0.030) }, false);
        assert_eq!(found.len(), 2, "another host");
    }
}
