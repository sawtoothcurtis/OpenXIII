//! The menus' side of the network co-op lobby (lobby_hooks.rs), without the game's files.

use super::*;

fn join() -> Join {
    ("192.168.1.5?Coop".to_string(), 0, false)
}

/// The guest's join waits while the host is in its menus, goes on once, and waits again when
/// the host goes back there.
#[test]
fn the_join_waits_for_the_host() {
    let mut vm = Vm::new();
    vm.url.map = "MapMenu".into();
    vm.lobby_set_role(Some(Role::Guest));
    // As the guest's Join button leaves it.
    vm.improved.lobby.join = Some(join());
    vm.improved.lobby.held = true;
    assert!(vm.lobby_watching());
    assert_eq!(vm.lobby_joining(), Some("192.168.1.5?Coop"));
    vm.lobby_go_on();
    assert!(!vm.lobby_watching());
    assert_eq!(vm.client_travel, Some(join()));
    assert_eq!(vm.local_play().coop.map(|c| c.mode), Some(CoopMode::LanJoin));
    // On its character screen: the host goes back, this machine leaves the screen and watches.
    vm.improved.character_screen.on = true;
    vm.lobby_watch_again();
    assert!(vm.lobby_watching() && vm.improved.character_screen.back);
    // Not before that screen is left.
    vm.client_travel = None;
    vm.lobby_go_on();
    assert_eq!(vm.client_travel, None);
    vm.improved.character_screen.on = false;
    assert_eq!(vm.lobby_character_screen_left(Some(CoopMode::LanJoin)), None, "no Co-op page: the host's menus");
    vm.lobby_go_on();
    assert_eq!(vm.client_travel, Some(join()));
}

/// The host leaves while the guest chooses its character: the guest's screen is left as by its
/// own "back", which closes its pages, then the Co-op page opens on its Join step.
#[test]
fn the_host_leaving_takes_the_guest_out_of_the_character_screen() {
    let mut vm = Vm::new();
    vm.change_local_play(|p| p.coop = Some(CoopSession { mode: CoopMode::LanJoin, start: None }));
    vm.improved.lobby.join = Some(join());
    assert!(!vm.lobby_guest_characters_back(), "in the menus");
    vm.improved.character_screen.on = true;
    vm.lobby_meeting_over(true);
    assert!(!vm.lobby_guest_characters_back(), "the host's menus are watched again");
    // The lobby is closed first.
    vm.lobby_meeting_over(false);
    vm.lobby_set_role(None);
    assert!(vm.lobby_guest_characters_back() && vm.improved.character_screen.back);
    assert_eq!(vm.lobby_character_screen_left(Some(CoopMode::LanJoin)), Some(CoopMode::LanJoin));
    vm.improved.character_screen.back = false;
    vm.change_local_play(|p| p.coop = Some(CoopSession { mode: CoopMode::LanHost, start: None }));
    assert!(!vm.lobby_guest_characters_back() && !vm.improved.character_screen.back, "the host's own screen stays");
}

/// Escape on the character screen leaves the lobby for the Co-op page; so does it in the menus.
#[test]
fn leaving_ends_the_join() {
    let mut vm = Vm::new();
    vm.improved.lobby.join = Some(join());
    assert_eq!(vm.lobby_character_screen_left(Some(CoopMode::LanJoin)), Some(CoopMode::LanJoin));
    assert_eq!(vm.lobby_joining(), None);
    vm.improved.lobby.join = Some(join());
    vm.improved.lobby.held = true;
    vm.lobby_leave();
    assert_eq!(vm.lobby_joining(), None);
    assert!(!vm.lobby_watching());
    assert_eq!(vm.improved.character_screen.reopen_coop, Some(CoopMode::LanJoin));
}

/// The second page is the other machine's player, the guest being player 2; without a lobby
/// the split screen's two pages are this machine's.
#[test]
fn pages_and_player_numbers() {
    let mut vm = Vm::new();
    assert!(!vm.lobby_remote_page(1));
    assert_eq!((vm.lobby_player_number(0), vm.lobby_player_number(1)), (0, 1));
    vm.lobby_set_role(Some(Role::Host));
    assert!(vm.lobby_remote_page(1) && !vm.lobby_remote_page(0));
    assert_eq!((vm.lobby_player_number(0), vm.lobby_player_number(1)), (0, 1));
    vm.lobby_set_role(Some(Role::Guest));
    assert_eq!((vm.lobby_player_number(0), vm.lobby_player_number(1)), (1, 0));
}

/// Long messages break between words.
#[test]
fn long_messages_are_broken_between_words() {
    let width = |t: &str| t.len() as f32;
    assert_eq!(wrap("Ana: hello", 20.0, width), vec!["Ana: hello"]);
    assert_eq!(wrap("Ana: one two three", 10.0, width), vec!["Ana: one", "two three"]);
    assert_eq!(wrap("averyveryverylongword x", 10.0, width), vec!["averyveryverylongword", "x"]);
}
