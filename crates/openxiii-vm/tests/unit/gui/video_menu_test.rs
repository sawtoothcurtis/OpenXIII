use super::*;

#[test]
fn layout_formula() {
    // The original page: 5 lines (Brightness, Gamma, Contrast, Resolution, Default).
    assert_eq!(line_layout(5), (66, 93));
    // With Graphics, Display, V-sync and Enhancements: 9 lines on PC, 8 on Android, roomier
    // than the 12 of the former Enhanced page.
    for n in [8, 9] {
        let (ls, y) = line_layout(n);
        assert!(y + (n - 1) * ls + 29 <= 425 && ls >= 38, "{n}: {ls} {y}");
    }
}

/// A Video page made by the game's own Created, in a player folder of its own, on a 1920 x 1200
/// monitor with the game in a 1280 x 720 window. None without OXIII_GAME.
fn page(name: &str) -> Option<(Vm, ObjId, std::path::PathBuf)> {
    page_in(name, false)
}

/// The same page, made by player 1 in local split screen (co-op): the window is still 1280 x 720,
/// the player's view (the viewport the menus are made in) its top half.
fn page_in(name: &str, split: bool) -> Option<(Vm, ObjId, std::path::PathBuf)> {
    let game = openxiii_package::env::var_os("OXIII_GAME").map(std::path::PathBuf::from).filter(|g| openxiii_package::system_dir(g).is_dir());
    let Some(game) = game else {
        eprintln!("OXIII_GAME not set: nothing to check");
        return None;
    };
    let system = openxiii_package::system_dir(&game);
    let player = std::env::temp_dir().join(format!("oxiii-video-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&player);
    let mut vm = Vm::new();
    vm.ipdrv.offline = true;
    vm.load_dir(&system).unwrap();
    vm.config = Some(crate::config::ConfigCache::with_user_dir(system.clone(), Some(player.clone())));
    let sizes = [(640, 480), (800, 600), (1024, 768), (1280, 720), (1280, 1024), (1440, 1080), (1600, 1200), (1680, 1050), (1920, 1080), (1920, 1200)];
    vm.display_modes = sizes.iter().map(|&(w, h)| (w, h, 32)).collect();
    vm.screen_native = Some((1920, 1200));
    vm.engine.client.window_open = true;
    vm.viewport = (1280, 720);
    vm.client_size = (1280, 720);
    if split {
        vm.coop.on = true;
        vm.viewport = (1280, 360);
    }
    vm.fullscreen = false;
    vm.set_fullscreen_mode_key(FullscreenMode::Windowed);
    let page = another_page(&mut vm);
    Some((vm, page, player))
}

/// A Video page in a root window of its own (one player's menus), made by its Created.
fn another_page(vm: &mut Vm) -> ObjId {
    let root_class = vm.class("XIIIRootWindow").expect("XIIIRootWindow");
    let root = vm.exec_new(None, None, 0, Some(root_class)).0.expect("new XIIIRootWindow");
    vm.set_prop(root, "fTextureScaleFactorForConsole", Value::Float(1.0));
    let class = vm.class("XIIIMenuVideoClientWindow").expect("XIIIMenuVideoClientWindow");
    let page = vm.exec_new(None, None, 0, Some(class)).0.expect("new XIIIMenuVideoClientWindow");
    vm.set_prop(page, "myRoot", Value::Object(Some(root)));
    let _ = vm.call_named(page, "Created", Vec::new());
    page
}

fn done(player: std::path::PathBuf) {
    crate::video_settings::set_graphics_enhanced(false);
    let _ = std::fs::remove_dir_all(&player);
}

fn shown(vm: &Vm, c: ObjId) -> String {
    vm.combo_items(c).get(vm.propr(c, "Index").as_int().max(0) as usize).cloned().unwrap_or_default()
}

fn pick(vm: &mut Vm, c: ObjId, item: &str) {
    let i = vm.combo_items(c).iter().position(|s| s == item).unwrap_or_else(|| panic!("{item} in {:?}", vm.combo_items(c)));
    vm.combo_select(c, i as i32);
    vm.video_menu_sync();
}

/// The lines in their order, every one shown and laid out with the page's formula; Graphics
/// offers Custom only once it has been made.
#[test]
fn lines_in_order() {
    let Some((mut vm, page, player)) = page("order") else { return };
    let m = vm.improved.video_menu.clone();
    let controls: Vec<ObjId> = vm.controls(page).into_iter().flatten().collect();
    let expected: Vec<ObjId> = m.before.iter().flatten().copied().chain([m.graphics, m.mode, m.res, m.vsync, m.enhancements].into_iter().flatten()).chain(m.after.iter().flatten().copied()).collect();
    assert_eq!(controls, expected);
    assert_eq!(controls.len(), if MODE_LINE { 9 } else { 8 });
    let s = vm.page_scale(page);
    let (ls, y) = line_layout(controls.len() as i32);
    let tops: Vec<i32> = controls.iter().map(|&c| (vm.propr(c, "WinTop").as_float() * 480.0 / s).round() as i32).collect();
    assert_eq!(tops, (0..controls.len() as i32).map(|i| y + ls * i).collect::<Vec<_>>());
    assert!(controls.iter().all(|&c| vm.propr(c, "bVisible").as_bool()));
    let graphics = m.graphics.unwrap();
    assert_eq!(vm.combo_items(graphics).len(), 2, "no Custom yet");
    // Every resolution in every mode.
    assert_eq!(vm.combo_items(m.res.unwrap()).len(), 10);
    done(player);
}

/// Original: a resolution or display the original game does not have makes the page Custom,
/// from Original's values; Enter writes it. Switching to Original shows the original's display and
/// resolution, and the way back gives them back. Negative control: the same choice with
/// Enhanced stays Enhanced.
#[test]
fn original_becomes_custom_with_a_setting_of_its_own() {
    let Some((mut vm, _page, player)) = page("custom") else { return };
    let m = vm.improved.video_menu.clone();
    let (graphics, res) = (m.graphics.unwrap(), m.res.unwrap());
    let original = vm.added_text(Text::VideoGraphicsOriginal).to_string();
    let enhanced = vm.added_text(Text::VideoGraphicsEnhanced).to_string();
    let custom = vm.added_text(Text::VideoGraphicsCustom).to_string();
    // Enhanced at 1920x1080: Original shows the nearest 4:3 size, Enhanced again gives it back.
    pick(&mut vm, graphics, &enhanced);
    pick(&mut vm, res, "1920x1080");
    assert_eq!(vm.improved.video_menu.graphics_mode, GraphicsMode::Enhanced, "control: Enhanced stays Enhanced");
    pick(&mut vm, graphics, &original);
    assert_eq!(shown(&vm, res), "1440x1080");
    pick(&mut vm, graphics, &enhanced);
    assert_eq!(shown(&vm, res), "1920x1080");
    // Original at 1024x768 stays Original; 1920x1080 makes it Custom from Original.
    pick(&mut vm, graphics, &original);
    pick(&mut vm, res, "1024x768");
    assert_eq!(vm.improved.video_menu.graphics_mode, GraphicsMode::Original);
    pick(&mut vm, res, "1920x1080");
    assert_eq!(vm.improved.video_menu.graphics_mode, GraphicsMode::Custom);
    assert_eq!(shown(&vm, graphics), custom);
    assert_eq!(vm.improved.video_menu.custom, Some(Enhancements::ORIGINAL));
    vm.video_menu_apply();
    assert_eq!((vm.graphics_mode(), vm.custom_enhancements()), (GraphicsMode::Custom, Some(Enhancements::ORIGINAL)));
    // Custom stays offered with Original, and comes back with its values.
    vm.video_menu_show();
    pick(&mut vm, graphics, &original);
    vm.video_menu_apply();
    assert_eq!((vm.graphics_mode(), vm.custom_enhancements()), (GraphicsMode::Original, Some(Enhancements::ORIGINAL)));
    vm.video_menu_show();
    assert_eq!(vm.combo_items(graphics).len(), 3);
    if MODE_LINE {
        // Borderless with Original: Custom too.
        let mode = m.mode.unwrap();
        let borderless = vm.added_text(mode_label(FullscreenMode::Borderless)).to_string();
        pick(&mut vm, mode, &borderless);
        assert_eq!(vm.improved.video_menu.graphics_mode, GraphicsMode::Custom);
    }
    done(player);
}

/// The Graphics line changed on the page changes nothing in the game before Enter: leaving the
/// page without it keeps the mode the game had.
#[test]
fn graphics_line_waits_for_enter() {
    let Some((mut vm, _page, player)) = page("waits") else { return };
    let graphics = vm.improved.video_menu.graphics.unwrap();
    let before = (vm.graphics_mode(), vm.custom_enhancements());
    let other = if before.0 == GraphicsMode::Enhanced { Text::VideoGraphicsOriginal } else { Text::VideoGraphicsEnhanced };
    let other = vm.added_text(other).to_string();
    pick(&mut vm, graphics, &other);
    assert_ne!(vm.improved.video_menu.graphics_mode, before.0, "control: the line changed");
    assert_eq!((vm.graphics_mode(), vm.custom_enhancements()), before, "not applied before Enter");
    vm.video_menu_apply();
    assert_ne!(vm.graphics_mode(), before.0, "applied by Enter");
    done(player);
}

/// The Enhancements page's values accepted: different from the mode's, the page is Custom with
/// them (from Enhanced: Enhanced's values but the one changed); the same, the mode stays. Default
/// gives Enhanced back without forgetting Custom.
#[test]
fn enhancements_accepted_and_default() {
    let Some((mut vm, page, player)) = page("accepted") else { return };
    let graphics = vm.improved.video_menu.graphics.unwrap();
    let enhanced = vm.added_text(Text::VideoGraphicsEnhanced).to_string();
    pick(&mut vm, graphics, &enhanced);
    vm.video_menu_enhancements_accepted(Enhancements::enhanced(), false);
    assert_eq!(vm.improved.video_menu.graphics_mode, GraphicsMode::Enhanced, "unchanged");
    let mut e = Enhancements::enhanced();
    e.rain_drops = false;
    vm.video_menu_enhancements_accepted(e, true);
    assert_eq!((vm.improved.video_menu.graphics_mode, vm.improved.video_menu.custom), (GraphicsMode::Custom, Some(e)));
    assert_eq!((vm.graphics_mode(), vm.custom_enhancements()), (GraphicsMode::Custom, Some(e)), "written at once");
    vm.video_menu_defaults();
    assert_eq!((vm.improved.video_menu.graphics_mode, vm.improved.video_menu.custom), (GraphicsMode::Enhanced, Some(e)));
    vm.video_menu_apply();
    assert_eq!((vm.graphics_mode(), vm.custom_enhancements()), (GraphicsMode::Enhanced, Some(e)));
    // The page itself: opened over the Video page, 14 lines, 8 shown.
    let opened = vm.open_enhancements_page(page, Enhancements::enhanced());
    if opened {
        let p = vm.improved.enhancements_page.clone();
        assert_eq!((p.rows.len(), p.top, p.focus), (crate::enhancements_page::ROWS, 0, 0));
        let sub = p.page.unwrap();
        assert_eq!(vm.controls(sub).into_iter().flatten().count(), crate::enhancements_page::ROWS);
        // Touch screens: a finger dragged over the rows scrolls the list (gui.rs, menu_control_at);
        // the page itself is no list.
        for &r in &p.rows {
            assert!(crate::improved::gui::is_list_row(&vm, r), "row {r:?} scrolls by touch");
        }
        assert!(!crate::improved::gui::is_list_row(&vm, sub));
    }
    done(player);
}

/// Enhanced with the Display line on Borderless: the Resolution line is greyed on the desktop's
/// size, live as the line changes; another mode gives its choice back. Enter in Borderless keeps
/// the saved sizes.
#[test]
fn borderless_greys_the_resolution_line() {
    if !MODE_LINE {
        return;
    }
    let Some((mut vm, _page, player)) = page("borderless") else { return };
    let c = vm.config.as_mut().unwrap();
    c.set_string("WinDrv.WindowsClient", "FullscreenViewportX", "1600", "System");
    c.set_string("WinDrv.WindowsClient", "FullscreenViewportY", "1200", "System");
    let m = vm.improved.video_menu.clone();
    let (graphics, mode, res) = (m.graphics.unwrap(), m.mode.unwrap(), m.res.unwrap());
    let enhanced = vm.added_text(Text::VideoGraphicsEnhanced).to_string();
    pick(&mut vm, graphics, &enhanced);
    let label = |vm: &Vm, f: FullscreenMode| vm.added_text(mode_label(f)).to_string();
    let greyed = |vm: &Vm| (vm.propr(res, "bNeverFocus").as_bool(), vm.propr(res, "bAcceptsInput").as_bool());
    assert_eq!((shown(&vm, res), greyed(&vm)), ("1280x720".to_string(), (false, true)));
    let b = label(&vm, FullscreenMode::Borderless);
    pick(&mut vm, mode, &b);
    assert_eq!((shown(&vm, res), greyed(&vm)), ("1920x1200".to_string(), (true, false)), "Borderless: greyed on the desktop's size");
    let f = label(&vm, FullscreenMode::Exclusive);
    pick(&mut vm, mode, &f);
    assert_eq!((shown(&vm, res), greyed(&vm)), ("1280x720".to_string(), (false, true)), "another mode: the choice back");
    pick(&mut vm, mode, &b);
    vm.video_menu_apply();
    let _ = vm.windows_viewport_exec(&format!("SETRES {}", shown(&vm, res)));
    let resized = vm.pending_resize.take();
    let asked = vm.pending_display_mode.take();
    vm.improved.video_menu.keep_sizes = false;
    let c = vm.config.as_mut().unwrap();
    let keys = ["FullscreenViewportX", "FullscreenViewportY"].map(|k| c.get_string("WinDrv.WindowsClient", k, "System").unwrap_or_default());
    done(player);
    assert_eq!(asked, Some(FullscreenMode::Borderless));
    assert_eq!(resized, None, "Enter in Borderless: no resize");
    assert_eq!(keys, ["1600".to_string(), "1200".to_string()], "the saved fullscreen size stays");
}

/// Original with a Borderless key (kept from Custom): the line shows full screen, the key stays
/// when Enter is pressed, and Custom again gives borderless back.
#[test]
fn original_keeps_a_borderless_key() {
    if !MODE_LINE {
        return;
    }
    let Some((mut vm, _page, player)) = page("borderless-key") else { return };
    vm.set_fullscreen_mode_key(FullscreenMode::Borderless);
    vm.fullscreen = true;
    vm.set_graphics_mode(GraphicsMode::Original, Some(Enhancements::ORIGINAL));
    vm.video_menu_show();
    let mode = vm.improved.video_menu.mode.unwrap();
    assert_eq!(shown(&vm, mode), vm.added_text(mode_label(FullscreenMode::Exclusive)));
    vm.video_menu_apply();
    assert_eq!(vm.video_settings().fullscreen_mode, Some(FullscreenMode::Borderless), "the key stays");
    assert_eq!(vm.current_fullscreen_mode(), FullscreenMode::Exclusive, "Original: exclusive");
    vm.set_graphics_mode(GraphicsMode::Custom, None);
    assert_eq!(vm.current_fullscreen_mode(), FullscreenMode::Borderless);
    done(player);
}

/// Local split screen (co-op): the page is the solo page. Its Resolution line lists the same
/// sizes and shows the window's, not the player's half (1280 x 360 in a 1280 x 720 window), and
/// with Original every size of the list does what it does alone.
#[test]
fn split_screen_page_is_the_solo_page() {
    let Some((mut solo, _, p1)) = page_in("solo-list", false) else { return };
    let Some((mut split, _, p2)) = page_in("split-list", true) else {
        done(p1);
        return;
    };
    let (rs, rp) = (solo.improved.video_menu.res.unwrap(), split.improved.video_menu.res.unwrap());
    assert_eq!(split.combo_items(rp), solo.combo_items(rs), "the same list");
    assert_eq!(shown(&split, rp), shown(&solo, rs), "the window's size shown");
    for vm in [&mut solo, &mut split] {
        vm.set_graphics_mode(GraphicsMode::Original, None);
        vm.video_menu_show();
    }
    assert_eq!(shown(&split, rp), shown(&solo, rs), "Original: the same size shown");
    let n = solo.combo_items(rs).len();
    for i in 0..n {
        for (vm, res) in [(&mut solo, rs), (&mut split, rp)] {
            vm.improved.video_menu.graphics_mode = GraphicsMode::Original;
            vm.improved.video_menu.custom = None;
            vm.combo_select(res, i as i32);
            vm.video_menu_sync();
        }
        assert_eq!(split.improved.video_menu.graphics_mode, solo.improved.video_menu.graphics_mode, "{}", shown(&solo, rs));
    }
    done(p1);
    done(p2);
}

/// Split screen, both players on the Video page: the second page does not take the first's
/// place. A line of the first player's page brings its pages back, with what was chosen on them.
#[test]
fn each_player_keeps_their_video_page() {
    let Some((mut vm, first, player)) = page_in("two-pages", true) else { return };
    let graphics = vm.improved.video_menu.graphics.unwrap();
    let original = vm.added_text(Text::VideoGraphicsOriginal).to_string();
    let enhanced = vm.added_text(Text::VideoGraphicsEnhanced).to_string();
    let chosen = if shown(&vm, graphics) == original { enhanced } else { original };
    pick(&mut vm, graphics, &chosen);
    let mode = vm.improved.video_menu.graphics_mode;
    let second = another_page(&mut vm);
    assert_eq!(vm.improved.video_menu.page, Some(second), "the second player's page in front");
    vm.video_pages_bring(graphics);
    assert_eq!(vm.improved.video_menu.page, Some(first), "the first player's page back");
    assert_eq!((vm.improved.video_menu.graphics, vm.improved.video_menu.graphics_mode), (Some(graphics), mode), "with its choice");
    vm.video_pages_bring(second);
    assert_eq!(vm.improved.video_menu.page, Some(second));
    done(player);
}

/// Split screen (co-op): the Video page of either player takes the whole window, the other view is
/// not drawn and its player's keys wait, and the game is paused; all of it is given back when the
/// page closes. A second player without a gamepad could not close it: their page stays in their
/// view, as in a game with players on the network.
#[test]
fn split_screen_page_takes_the_whole_window() {
    let Some((mut vm, first, player)) = page_in("whole-window", true) else { return };
    let second = another_page(&mut vm);
    let level = vm.spawn(vm.class("LevelInfo").expect("LevelInfo"));
    vm.level = Some(level);
    vm.engine.client.wanted = 2;
    vm.engine.client.active_viewports();
    vm.engine.client.viewport_pads = vec![None; 4];
    // The second player's viewport is the first one of the engine's reserve.
    let slots = [vm.engine.client.viewports[0], vm.engine.client.viewports[1]];
    let client = (1280, 720);
    let mut players = Vec::new();
    for (slot, page) in [(slots[0], first), (slots[1], second)] {
        let class = vm.class("XIIIPlayerController").expect("XIIIPlayerController");
        let pc = vm.exec_new(None, None, 0, Some(class)).0.expect("new XIIIPlayerController");
        let pri = vm.spawn(vm.class("PlayerReplicationInfo").expect("PlayerReplicationInfo"));
        vm.set_prop(pc, "PlayerReplicationInfo", Value::Object(Some(pri)));
        let viewport = vm.viewport_object(slot).expect("viewport");
        vm.set_prop(viewport, "Actor", Value::Object(Some(pc)));
        vm.set_prop(pc, "Player", Value::Object(Some(viewport)));
        let root = vm.propr(page, "myRoot").as_object().unwrap();
        vm.set_prop(root, "ViewportOwner", Value::Object(Some(viewport)));
        vm.coop.players.push(pc);
        players.push((pc, pri, root));
    }
    let halves = slots.map(|s| vm.slot_rect(s, client));
    let stack = |vm: &mut Vm, root: ObjId, page: Option<ObjId>| {
        vm.set_prop(root, "MenuStack", Value::Array(page.into_iter().map(|p| Value::Object(Some(p))).collect()));
        vm.video_page_view_update();
    };
    let pauser = |vm: &Vm| vm.propr(level, "Pauser").as_object();

    for (rank, page) in [(0usize, first), (1, second)] {
        let (_, pri, root) = players[rank];
        if rank == 1 {
            stack(&mut vm, root, Some(page));
            assert_eq!(vm.engine.client.menu_view, None, "player 2 without a gamepad");
            vm.engine.client.viewport_pads[usize::from(slots[1])] = Some(0);
        }
        stack(&mut vm, root, Some(page));
        assert_eq!(vm.slot_rect(slots[rank], client), [0, 0, 1280, 720], "player {}: the whole window", rank + 1);
        assert_eq!(vm.slot_rect(slots[1 - rank], client), [0; 4], "the other view not drawn");
        assert_eq!(pauser(&vm), Some(pri), "the game waits");
        assert!(vm.video_page_covers(players[1 - rank].0) && !vm.video_page_covers(players[rank].0));
        stack(&mut vm, root, None);
        assert_eq!(slots.map(|s| vm.slot_rect(s, client)), halves, "both views back");
        assert_eq!(pauser(&vm), None, "the game goes on");
        assert!(!vm.video_page_covers(players[1 - rank].0));
    }
    // A pause that is not the page's own is left alone.
    let other = players[1].1;
    vm.set_prop(level, "Pauser", Value::Object(Some(other)));
    stack(&mut vm, players[0].2, Some(first));
    stack(&mut vm, players[0].2, None);
    assert_eq!(pauser(&vm), Some(other));
    vm.set_prop(level, "Pauser", Value::Object(None));
    // Players on the network: the game cannot wait, the page stays in its player's view.
    vm.set_prop(level, "NetMode", Value::Byte(2));
    stack(&mut vm, players[0].2, Some(first));
    assert_eq!((vm.engine.client.menu_view, pauser(&vm)), (None, None));
    done(player);
}

/// Original, alone and in split screen: the Resolution line offers the original's sizes, from
/// 640 x 480 to 1600 x 1200 with nothing in between (no 1280 x 720), then the monitor's larger
/// sizes. Right from 640 x 480 stays Original up to 1600 x 1200; the next size makes the page
/// Custom, whose list is every mode.
#[test]
fn original_steps_through_the_original_sizes() {
    for split in [false, true] {
        let Some((mut vm, _page, player)) = page_in(if split { "steps-split" } else { "steps-solo" }, split) else { return };
        vm.set_graphics_mode(GraphicsMode::Original, None);
        vm.video_menu_show();
        let res = vm.improved.video_menu.res.unwrap();
        let original = ["640x480", "800x600", "1024x768", "1440x1080", "1600x1200"];
        let larger = ["1680x1050", "1920x1080", "1920x1200"];
        let expected: Vec<String> = original.iter().chain(larger.iter()).map(|s| s.to_string()).collect();
        assert_eq!(vm.combo_items(res), expected, "split {split}");
        pick(&mut vm, res, "640x480");
        for size in &original[1..] {
            let i = vm.propr(res, "Index").as_int();
            vm.combo_select(res, i + 1);
            vm.video_menu_sync();
            assert_eq!((shown(&vm, res), vm.improved.video_menu.graphics_mode), (size.to_string(), GraphicsMode::Original), "split {split}");
        }
        let i = vm.propr(res, "Index").as_int();
        vm.combo_select(res, i + 1);
        vm.video_menu_sync();
        assert_eq!((shown(&vm, res), vm.improved.video_menu.graphics_mode), ("1680x1050".to_string(), GraphicsMode::Custom), "split {split}");
        assert_eq!(vm.combo_items(res).len(), 10, "Custom: every mode");
        assert_eq!(shown(&vm, res), "1680x1050", "the size kept");
        done(player);
    }
}

/// Split screen, both players on their Video page, Graphics Enhanced: the first player turns
/// anisotropic filtering off on the Enhancements page and accepts (Custom). The second player's
/// page, shown before that, then gives what it shows when it comes back; its Enter (nothing
/// changed on it) writes nothing back: the filtering stays off.
#[test]
fn second_page_enter_keeps_the_first_players_change() {
    let Some((mut vm, _first, player)) = page_in("stale-video", true) else { return };
    vm.set_graphics_mode(GraphicsMode::Enhanced, None);
    vm.video_menu_show();
    let first_line = vm.improved.video_menu.graphics.unwrap();
    let second = another_page(&mut vm);
    let second_line = vm.improved.video_menu.graphics.unwrap();
    assert_eq!(vm.improved.video_menu.page, Some(second));
    // The first player: filtering off, accepted on the Enhancements page.
    vm.video_pages_bring(first_line);
    let mut off = Enhancements::enhanced();
    off.anisotropy = 1;
    vm.video_menu_enhancements_accepted(off, true);
    assert_eq!((vm.graphics_mode(), vm.graphics_enhancements().anisotropy), (GraphicsMode::Custom, 1));
    // The second player's page back in front, then its Enter.
    vm.video_pages_bring(second_line);
    assert_eq!(vm.improved.video_menu.page, Some(second));
    vm.video_menu_apply();
    let after = (vm.graphics_mode(), vm.graphics_enhancements().anisotropy);
    done(player);
    assert_eq!(after, (GraphicsMode::Custom, 1), "the first player's change stays");
}

/// As above, the second player's Enhancements page open since before the first player's change:
/// they change only the field of view and accept. Their page shows the filtering off once it is
/// back in front, and their Enter writes the field of view alone, over the settings as they are.
#[test]
fn second_enhancements_page_writes_only_its_change() {
    let Some((mut vm, _first, player)) = page_in("stale-enhancements", true) else { return };
    vm.set_graphics_mode(GraphicsMode::Enhanced, None);
    vm.video_menu_show();
    let first_line = vm.improved.video_menu.graphics.unwrap();
    let second = another_page(&mut vm);
    let second_line = vm.improved.video_menu.graphics.unwrap();
    let shown_values = vm.video_menu_enhancements_shown();
    if !vm.open_enhancements_page(second, shown_values) {
        done(player);
        return;
    }
    vm.video_pages_bring(first_line);
    let mut off = Enhancements::enhanced();
    off.anisotropy = 1;
    vm.video_menu_enhancements_accepted(off, true);
    vm.video_pages_bring(second_line);
    let mut p = vm.improved.enhancements_page.clone();
    let shown_now = p.values.anisotropy;
    p.values.fov = 90;
    p.changed = true;
    let values = vm.enhancements_page_merged(&p);
    vm.video_menu_enhancements_accepted(values, true);
    let after = vm.graphics_enhancements();
    done(player);
    assert_eq!(shown_now, 1, "the page shows the first player's change");
    assert_eq!((after.anisotropy, after.fov), (1, 90), "both players' changes kept");
}

#[test]
fn vsync_order() {
    assert_eq!(VsyncMode::ALL, [VsyncMode::Off, VsyncMode::Classic]);
    for m in VsyncMode::ALL {
        assert_eq!(VsyncMode::from_index(m.index() as i32), m);
    }
    assert_eq!(crate::added_text::text(crate::added_text::LANGUAGES[1], vsync_label(VsyncMode::Classic)), "Activée");
}

#[test]
fn labels() {
    assert_eq!(factor_label(1, "Off"), "Off");
    assert_eq!(factor_label(4, "Off"), "4x");
    for m in FullscreenMode::ALL {
        for l in crate::added_text::LANGUAGES {
            assert!(!crate::added_text::text(l, mode_label(m)).is_empty());
        }
    }
    for g in GraphicsMode::ALL {
        for l in crate::added_text::LANGUAGES {
            assert!(!crate::added_text::text(l, graphics_label(g)).is_empty());
        }
    }
    assert_eq!(crate::added_text::text("int", shadow_label(256)), "Original");
}

/// The Enhancements page open while the window changes size (Alt+Enter from a 640 x 448 window to
/// 1920 x 1200): each row's caption box keeps its share of the row (XIIIComboControl.Update sized
/// it once, in pixels, and the value box took the rest), and the captions are measured again for
/// the new boxes. Ratios as XIIIWindow.BeforePaint gives them (ClipX / 640, ClipY / 480); captions
/// measured with an 8-pixel font.
#[test]
fn enhancements_rows_follow_a_window_size_change() {
    let Some((mut vm, page, player)) = page("resize") else { return };
    if !vm.open_enhancements_page(page, Enhancements::enhanced()) {
        done(player);
        return;
    }
    use openxiii_assets::font::{Font, FontPage, Glyph};
    vm.fonts.insert(
        "resizefixture".into(),
        Some(std::rc::Rc::new(Font {
            characters_per_page: 256,
            pages: vec![FontPage { texture: "Fixture.Letters".into(), glyphs: (0..256).map(|k| Glyph { u: (k % 16) * 8, v: (k / 16) * 12, width: 8, height: 12 }).collect() }],
            ..Default::default()
        })),
    );
    let canvas_class = vm.class("Canvas").expect("Canvas");
    let c = vm.exec_new(None, None, 0, Some(canvas_class)).0.expect("new Canvas");
    for n in ["Font", "SmallFont"] {
        vm.set_prop(c, n, Value::Asset("resizefixture".into()));
    }
    let sub = vm.improved.enhancements_page.page.expect("Enhancements page");
    let rows = vm.improved.enhancements_page.rows.clone();
    let fit = |vm: &mut Vm, w: f32, h: f32| -> Vec<(f32, f32)> {
        let (rx, ry) = (w / 640.0, h / 480.0);
        vm.set_cf(c, "ClipX", w);
        vm.set_cf(c, "ClipY", h);
        for o in std::iter::once(sub).chain(rows.iter().copied()) {
            vm.set_prop(o, "fRatioX", Value::Float(rx));
            vm.set_prop(o, "fRatioY", Value::Float(ry));
        }
        for &r in &rows {
            vm.call_named(r, "Update", vec![]).expect("Update");
        }
        vm.enhancements_page_measure(c);
        rows.iter().map(|&r| (vm.propr(r, "FirstBoxWidth").as_float(), vm.propr(r, "SecondBoxWidth").as_float())).collect()
    };
    let small = fit(&mut vm, 597.0, 448.0);
    let short_small = vm.improved.enhancements_page.short.clone();
    let large = fit(&mut vm, 1600.0, 1200.0);
    let short_large = vm.improved.enhancements_page.short.clone();
    done(player);
    let width = |s: (f32, f32)| s.0 + s.1;
    for (k, (&a, &b)) in small.iter().zip(&large).enumerate() {
        // As a row first laid out at the new size: half and half (bCalculateSize).
        assert!((b.0 - width(b) / 2.0).abs() < 0.01 && (b.1 - width(b) / 2.0).abs() < 0.01, "row {k}: caption box {} value box {} at 1600 x 1200 (was {a:?})", b.0, b.1);
        assert!((b.0 / a.0 - 1600.0 / 597.0).abs() < 0.01, "row {k}: caption box follows the width");
    }
    assert_eq!(vm.improved.enhancements_page.measured_ratio, (2.5, 2.5));
    assert!(short_small.iter().any(|&s| s), "control: some captions are too wide for the small boxes {short_small:?}");
    assert!(short_large.iter().all(|&s| !s), "every caption fits the large boxes {short_large:?}");
}