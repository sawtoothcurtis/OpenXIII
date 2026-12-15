//! The lobby's protocol on a link that loses, repeats and reorders datagrams.

use super::*;

fn addr(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

fn game() -> Game {
    Game { build: "b1|improved".into(), checksum: 7, parts: "code=1;sounds=2;mods=3".into(), mods: String::new() }
}

/// The host at address 1, the guest at address 2.
struct Link {
    host: Lobby,
    guest: Lobby,
    now: f64,
    seed: u64,
    loss: f64,
    air: Vec<(bool, Vec<u8>)>,
    host_events: Vec<LobbyEvent>,
    guest_events: Vec<LobbyEvent>,
}

impl Link {
    fn new(loss: f64, guest_game: Game) -> Link {
        Link {
            host: Lobby::host(11, game(), "Jones", 7777),
            guest: Lobby::join(22, guest_game, "Kim", addr(1), 0.0),
            now: 0.0,
            seed: 0x9e37_79b9_7f4a_7c15,
            loss,
            air: Vec::new(),
            host_events: Vec::new(),
            guest_events: Vec::new(),
        }
    }

    fn random(&mut self) -> f64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 11) as f64 / (1u64 << 53) as f64
    }

    /// One frame of both machines, 1/60 s.
    fn frame(&mut self) {
        self.now += 1.0 / 60.0;
        let mut sent: Vec<(bool, Vec<u8>)> = self.host.due(self.now).into_iter().map(|(b, _)| (true, b)).collect();
        sent.extend(self.guest.due(self.now).into_iter().map(|(b, _)| (false, b)));
        for d in sent {
            if self.random() < self.loss {
                continue;
            }
            if self.random() < self.loss {
                self.air.push(d.clone());
            }
            self.air.push(d);
        }
        let mut late = Vec::new();
        for (to_guest, b) in std::mem::take(&mut self.air) {
            // Some datagrams arrive a frame later, behind newer ones.
            if self.loss > 0.0 && self.random() < 0.2 {
                late.push((to_guest, b));
            } else if to_guest {
                self.guest.receive(&b, addr(1), self.now);
            } else {
                self.host.receive(&b, addr(2), self.now);
            }
        }
        self.air = late;
        self.host_events.extend(self.host.events());
        self.guest_events.extend(self.guest.events());
    }

    fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds * 60.0) as usize {
            self.frame();
        }
    }

    fn chat(events: &[LobbyEvent]) -> Vec<&str> {
        events.iter().filter_map(|e| if let LobbyEvent::Chat(t) = e { Some(t.as_str()) } else { None }).collect()
    }
}

#[test]
fn the_two_machines_see_each_other() {
    for loss in [0.0, 0.3] {
        let mut l = Link::new(loss, game());
        l.run(3.0);
        assert!(l.host.connected() && l.guest.connected());
        assert_eq!(l.host_events, [LobbyEvent::Arrived], "said once");
        assert_eq!(l.guest_events, [LobbyEvent::Arrived]);
        assert_eq!((l.host.other.name.as_str(), l.guest.other.name.as_str()), ("Kim", "Jones"));
        l.host.local.phase = Phase::Characters;
        l.host.local.choice = Some((3, 1));
        l.guest.local.choice = Some((5, 0));
        l.guest.local.ready = true;
        l.run(2.0);
        assert_eq!((l.guest.other.phase, l.guest.other.choice, l.guest.other.ready), (Phase::Characters, Some((3, 1)), false));
        assert_eq!((l.host.other.choice, l.host.other.ready), (Some((5, 0)), true));
        // Taken back.
        l.guest.local.ready = false;
        l.run(2.0);
        assert!(!l.host.other.ready);
    }
}

#[test]
fn every_line_arrives_once_and_in_order() {
    let mut l = Link::new(0.35, game());
    l.run(3.0);
    let lines: Vec<String> = (0..20).map(|i| format!("line {i} \u{e9}")).collect();
    for t in &lines {
        l.host.say(t);
        l.guest.say(t);
        l.run(0.05);
    }
    l.run(10.0);
    assert_eq!(Link::chat(&l.guest_events), lines);
    assert_eq!(Link::chat(&l.host_events), lines);
    // Nothing for an empty line; a control character is left out.
    l.host.say("  ");
    l.host.say("a\u{7}b");
    l.run(3.0);
    assert_eq!(Link::chat(&l.guest_events).last(), Some(&"ab"));
    assert_eq!(Link::chat(&l.guest_events).len(), 21);
}

#[test]
fn screens_and_textures_arrive_whole() {
    let mut l = Link::new(0.2, game());
    l.run(3.0);
    let screen = |k: usize| -> Vec<u8> { (0..7_321 + k).map(|i| (i * 31 + k) as u8).collect() };
    let texture: Vec<u8> = (0..250_000u32).map(|i| (i * 17 % 251) as u8).collect();
    l.host.give_texture(texture.clone());
    for k in 0..60 {
        l.host.show_screen(screen(k));
        l.frame();
    }
    l.run(60.0);
    let screens: Vec<&Vec<u8>> = l.guest_events.iter().filter_map(|e| if let LobbyEvent::Screen(s) = e { Some(s) } else { None }).collect();
    // Some screens were passed over, the last one is there, none is damaged.
    assert!(screens.len() < 60 && screens.iter().all(|s| **s == screen(s.len() - 7_321)));
    assert_eq!(screens.last().map(|s| s.len()), Some(7_321 + 59));
    let textures: Vec<&Vec<u8>> = l.guest_events.iter().filter_map(|e| if let LobbyEvent::Texture(t) = e { Some(t) } else { None }).collect();
    assert_eq!(textures, [&texture]);
    assert!(l.host.screen_idle());
}

/// A link whose datagrams all arrive, `delay` seconds later each way: the bulk datagrams the host
/// sent while `screens` screens and a texture crossed, and how many were needed.
fn bulk_sent(delay: f64, screens: usize) -> (usize, usize) {
    let (mut host, mut guest) = (Lobby::host(11, game(), "Jones", 7777), Lobby::join(22, game(), "Kim", addr(1), 0.0));
    let mut air: VecDeque<(f64, bool, Vec<u8>)> = VecDeque::new();
    let (mut sent, mut arrived, mut given) = (0, 0, 0);
    for frame in 1..=(60 * 90) {
        let now = f64::from(frame) / 60.0;
        if host.connected() && given < screens && host.screen_idle() {
            if given == 0 {
                host.give_texture(vec![7; 30_000]);
            }
            host.show_screen(vec![given as u8; 4_400]);
            given += 1;
        }
        for (b, _) in host.due(now) {
            sent += usize::from(b[7] == SUB_BULK);
            air.push_back((now + delay, true, b));
        }
        air.extend(guest.due(now).into_iter().map(|(b, _)| (now + delay, false, b)));
        while air.front().is_some_and(|d| d.0 <= now) {
            let (_, to_guest, b) = air.pop_front().unwrap_or_default();
            if to_guest {
                guest.receive(&b, addr(1), now);
            } else {
                host.receive(&b, addr(2), now);
            }
        }
        arrived += guest.events().iter().filter(|e| matches!(e, LobbyEvent::Screen(_) | LobbyEvent::Texture(_))).count();
    }
    assert_eq!(arrived, screens + 1, "all arrived (delay {delay})");
    (sent, screens * 5 + 30)
}

/// On a slow link that loses nothing, nothing is sent twice: the wait before a datagram goes again
/// follows the round trip (a fixed 0.2 s sent each one 2 to 4 times on mobile data).
#[test]
fn nothing_is_sent_twice_on_a_slow_link() {
    for delay in [0.0, 0.02, 0.15, 0.3] {
        let (sent, needed) = bulk_sent(delay, 20);
        assert_eq!(sent, needed, "datagrams sent on a link of {delay} s each way");
    }
}

/// A guest that answers nothing is sent less and less, then everything once it answers again.
#[test]
fn a_silent_guest_is_sent_less_and_less() {
    let mut l = Link::new(0.0, game());
    l.run(1.0);
    l.host.show_screen(vec![5; 20_000]);
    l.guest_events.clear();
    let mut sent = Vec::new();
    for _ in 0..2 {
        let mut n = 0;
        for _ in 0..600 {
            l.now += 1.0 / 60.0;
            n += l.host.due(l.now).iter().filter(|(b, _)| b[7] == SUB_BULK).count();
        }
        sent.push(n);
    }
    assert!(sent[0] <= 20 && sent[1] <= 10, "datagrams sent in each 10 s of silence: {sent:?}");
    l.run(6.0);
    assert_eq!(l.guest_events, [LobbyEvent::Screen(vec![5; 20_000])]);
}

#[test]
fn another_game_is_refused_with_the_meetings_reason() {
    for (theirs, want) in [
        (Game { build: "b2|improved".into(), ..game() }, "other game version"),
        (Game { checksum: 8, parts: "code=1;sounds=9;mods=3".into(), ..game() }, "differ: sounds"),
    ] {
        let mut l = Link::new(0.0, theirs);
        l.run(1.0);
        assert!(!l.host.connected() && l.host_events.is_empty());
        assert!(matches!(&l.guest_events[..], [LobbyEvent::Refused(w)] if w.contains(want)), "{:?}", l.guest_events);
    }
}

#[test]
fn leaving_is_told_and_the_host_waits_for_another_guest() {
    let mut l = Link::new(0.0, game());
    l.run(1.0);
    l.guest.leave();
    l.run(0.5);
    assert_eq!(l.host_events, [LobbyEvent::Arrived, LobbyEvent::Left]);
    assert!(!l.host.connected());
    // The next guest.
    l.guest = Lobby::join(33, game(), "Pam", addr(1), l.now);
    l.run(1.0);
    assert_eq!(l.host.other.name, "Pam");
    // The host closes.
    l.guest_events.clear();
    l.host.leave();
    l.run(0.5);
    assert_eq!(l.guest_events, [LobbyEvent::Left]);
}

#[test]
fn a_silent_machine_is_gone_only_after_a_long_load() {
    let mut l = Link::new(0.0, game());
    l.run(1.0);
    for (after, here) in [(20.0, true), (15.0, false)] {
        l.now += after;
        let _ = l.host.due(l.now);
        assert_eq!(l.host.connected(), here);
    }
}

#[test]
fn the_host_is_listed_while_its_place_is_free() {
    let find = crate::lockstep_find::find_datagram();
    let mut l = Link::new(0.0, game());
    let listed = |h: &mut Lobby, now: f64| {
        h.receive(&find, addr(9), now);
        h.due(now).into_iter().find(|(_, to)| *to == addr(9)).and_then(|(b, _)| crate::lockstep_find::read_here(&b))
    };
    let (_, here) = listed(&mut l.host, 0.1).expect("listed before any choice");
    assert_eq!((here.name.as_str(), here.map.as_str(), here.port, here.checksum), ("Jones", "", 7777, 7));
    l.run(1.0);
    let now = l.now;
    assert!(listed(&mut l.host, now).is_none(), "a guest is here");
}

#[test]
fn strangers_and_damaged_datagrams_change_nothing() {
    let mut l = Link::new(0.0, game());
    l.run(1.0);
    let mut stranger = Lobby::join(44, game(), "X", addr(1), 0.0);
    for (b, _) in stranger.due(5.0) {
        l.host.receive(&b, addr(5), l.now);
        for cut in 0..b.len() {
            l.host.receive(&b[..cut], addr(5), l.now);
        }
    }
    assert_eq!(l.host.other.name, "Kim");
    let mut huge = l.host.head(SUB_BULK);
    huge.push(0);
    for v in [9u32, u32::MAX, 0] {
        huge.extend_from_slice(&v.to_le_bytes());
    }
    put_bytes(&mut huge, &[0; CHUNK]);
    l.guest.receive(&huge, addr(1), l.now);
    assert_eq!(l.guest.receiving[0].total, 0, "an announced size is not believed");
    assert_eq!(l.host_events, [LobbyEvent::Arrived]);
}

/// A load stops this machine's frames: its lobby, kept by another thread, is still heard on real
/// sockets, and what it heard meanwhile comes back with it (a phone loading for a minute was
/// forgotten by its host, the two sides then each saying the other left).
#[test]
fn a_lobby_kept_during_a_load_stays_heard() {
    let mut host = LobbyLink::host(0, game(), "Jones").unwrap();
    let to = SocketAddr::from(([127, 0, 0, 1], host.port()));
    let mut guest = LobbyLink::join(to, game(), "Kim").unwrap();
    let until = |host: &mut LobbyLink, guest: &mut Option<&mut LobbyLink>, ok: &dyn Fn(&LobbyLink) -> bool| {
        let started = std::time::Instant::now();
        while !ok(host) && started.elapsed().as_secs() < 5 {
            host.poll();
            if let Some(g) = guest.as_mut() {
                g.poll();
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    until(&mut host, &mut Some(&mut guest), &|h| h.lobby.connected());
    assert!(host.lobby.connected(), "the guest arrived");
    let kept = guest.keep_alive();
    host.lobby.say("still there?");
    let started = std::time::Instant::now();
    while started.elapsed().as_millis() < 600 {
        host.poll();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let now = host.now();
    assert!(host.lobby.silence(now) < 0.3, "heard during the load ({:.2} s of silence)", host.lobby.silence(now));
    let mut guest = kept.end().expect("the lobby comes back");
    assert!(guest.lobby.connected());
    let heard = guest.poll();
    assert!(heard.iter().any(|e| matches!(e, LobbyEvent::Chat(l) if l == "still there?")), "the line sent during the load arrives: {heard:?}");
}

/// A host calls the guests it knows: a guest whose finds never reach the host (it sends none to
/// it here) still lists the game, then asks it back and gets its round trip.
#[test]
fn a_host_calls_the_guests_it_knows() {
    let mut finder = crate::lockstep_find::Finder::at(9, None, vec![]).unwrap();
    let mut host = LobbyLink::host(0, game(), "Jones").unwrap();
    host.calls.ports = vec![finder.local_port()];
    host.calls.sweep_off = true;
    host.call_guests(vec![std::net::Ipv4Addr::LOCALHOST]);
    let started = std::time::Instant::now();
    let mut found = Vec::new();
    while started.elapsed().as_secs() < 4 {
        host.poll();
        found = finder.poll().to_vec();
        if found.first().is_some_and(|f| f.rtt < 1.0) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(found.len(), 1, "the call listed the game");
    assert_eq!(found[0].addr, std::net::SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST, host.port()));
    assert_eq!(found[0].listing.name, "Jones");
    assert!(found[0].rtt < 1.0, "asked back: answered with a round trip ({} s)", found[0].rtt);
}

/// The small private VPN networks of this machine are called address by address, its own address
/// left out; a Wi-Fi (its games answer broadcasts), a network larger than a /24, a public or a
/// mobile one is not.
#[test]
fn the_small_local_networks_are_called() {
    let ip = |s: &str| s.parse::<std::net::Ipv4Addr>().unwrap();
    let locals = [
        (ip("10.55.20.124"), ip("255.255.255.0")),
        (ip("192.168.1.40"), ip("255.255.255.0")),
        (ip("26.10.20.30"), ip("255.0.0.0")),
        (ip("10.147.1.5"), ip("255.255.254.0")),
        (ip("203.0.113.7"), ip("255.255.255.0")),
        (ip("100.100.10.189"), ip("255.255.255.252")),
    ];
    // Every adapter but the Wi-Fi is a VPN here, to show the other rules.
    let vpn = [ip("10.55.20.124"), ip("26.10.20.30"), ip("10.147.1.5"), ip("203.0.113.7"), ip("100.100.10.189")];
    let (all, nets) = sweep_addresses(&locals, &vpn);
    assert_eq!(nets, ["10.55.20.0/24"]);
    assert_eq!(all.len(), 253);
    assert!(all.contains(&ip("10.55.20.73")) && all.contains(&ip("10.55.20.1")) && all.contains(&ip("10.55.20.254")));
    assert!(!all.contains(&ip("10.55.20.124")), "not this machine");
    assert!(!all.contains(&ip("10.55.20.255")) && !all.contains(&ip("10.55.20.0")));
    assert!(!all.iter().any(|a| a.octets()[..3] == [192, 168, 1]), "the Wi-Fi is not called");
    assert!(!all.contains(&ip("100.100.10.190")));
    assert!(crate::ipdrv::is_vpn_name("ZeroTier Virtual Port") && crate::ipdrv::is_vpn_name("tun0") && !crate::ipdrv::is_vpn_name("wlan0") && !crate::ipdrv::is_vpn_name("Intel(R) Wi-Fi"));
}

/// Two games on one machine (a host and a guest side by side, or two Join pages): the second
/// search and the second guest lobby take another port when the fixed ones are taken.
#[test]
fn two_games_on_one_machine_share_no_port() {
    let a = crate::lockstep_find::Finder::new(9, None).unwrap();
    let b = crate::lockstep_find::Finder::new(9, None).unwrap();
    assert_ne!(a.local_port(), b.local_port());
    let to = SocketAddr::from(([127, 0, 0, 1], 9));
    let g1 = LobbyLink::join(to, game(), "Kim").unwrap();
    let g2 = LobbyLink::join(to, game(), "Kim").unwrap();
    assert_ne!(g1.port(), g2.port());
    let host = LobbyLink::host(0, game(), "Jones").unwrap();
    assert!(![g1.port(), g2.port(), a.local_port(), b.local_port()].contains(&host.port()));
}

/// A game in progress whose guest is gone: the host's session hands over the searches and the
/// hellos that reach its socket, also from the address its guest had; the game is listed, a
/// guest with another game is refused with the reason, and the right one is welcomed without an
/// answer (the host's lobby, opened next on the same port, answers it).
#[test]
fn a_game_in_progress_is_listed_and_its_guest_welcomed_again() {
    use crate::lockstep::{Role, Session};
    let bind = || UdpSocket::bind("127.0.0.1:0").unwrap();
    let (host, guest) = (bind(), bind());
    let (at, guest_at) = (host.local_addr().unwrap(), guest.local_addr().unwrap());
    let mut session = Session::new(host, guest_at, Role::Host, 2);
    let mut over = LobbyLink::over(session.socket().unwrap(), game(), "Jones");
    assert_eq!(over.port(), at.port());
    guest.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
    let visitors = |s: &mut Session| {
        let end = Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let v = s.visitors();
            if !v.is_empty() || Instant::now() > end {
                return v;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    // The search, from the address the guest had.
    guest.send_to(&crate::lockstep_find::find_datagram(), at).unwrap();
    for (b, from) in visitors(&mut session) {
        assert!(!over.lobby.welcomes(&b));
        over.feed(&b, from);
    }
    over.poll();
    let mut buf = [0u8; 2048];
    let n = guest.recv(&mut buf).expect("the game in progress is listed");
    let (port, listing) = crate::lockstep_find::read_here(&buf[..n]).expect("a listing");
    assert_eq!((port, listing.checksum), (crate::lockstep::PROTOCOL, game().checksum));
    // Another game's guest is refused, the right one welcomed.
    for (mine, welcome) in [(Game { checksum: 8, parts: "code=1;sounds=9;mods=3".into(), ..game() }, false), (game(), true)] {
        let mut joining = Lobby::join(33, mine, "Kim", at, 0.0);
        for (b, to) in joining.due(0.1) {
            guest.send_to(&b, to).unwrap();
        }
        let came = visitors(&mut session);
        assert!(!came.is_empty(), "the hello reaches the host");
        assert_eq!(over.lobby.welcomes(&came[0].0), welcome);
        if !welcome {
            over.feed(&came[0].0, came[0].1);
            over.poll();
            let n = guest.recv(&mut buf).expect("told why");
            joining.receive(&buf[..n], at, 0.2);
            assert!(matches!(joining.events().as_slice(), [LobbyEvent::Refused(_)]));
        }
    }
}
