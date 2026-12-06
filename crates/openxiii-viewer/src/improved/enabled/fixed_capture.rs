fn start_capture_level(g: &mut game::Game) {
    if let Some(url) = g.vm.take_select_level_start() {
        println!("select level page {url}: {}", g.vm.from_menu_main(&url));
    }
}

fn scale_menu_art(r: &mut Renderer, vm: &openxiii_vm::Vm) {
    let (w, h) = r.screen_size();
    r.set_onomatopoeia_scale(vm.window_menu_frame(w as i32, h as i32).map_or(1.0, |f| f.scale));
}

fn draw_capture_mods_menu(g: &mut game::Game, w: u32, h: u32, quads: &mut Vec<openxiii_vm::canvas::HudDraw>) {
    match g.vm.take_menu_action() {
        Some(openxiii_vm::menu_boxes::MenuAction::Mods) => {
            let mut page = mods_page::ModsPage::default();
            page.open();
            // Laid out on the menus' page and placed like them, as in the window.
            let menus = g.vm.menu_screen(w.max(1), h.max(1));
            let (screen, origin) = g.vm.added_page_screen(w.max(1), h.max(1));
            page.place_on(origin, menus.size.0);
            let start = quads.len();
            page.draw(&mut g.vm, screen.size.0, screen.size.1, false, quads);
            screen.place(&mut quads[start..]);
        }
        None => {}
    }
}

fn use_menu_master_textures() -> bool {
    openxiii_vm::enhancements::local().sharp_menus && onomatopoeias::enabled()
}

/// The render quality of this machine's Graphics (Original: the original's; Enhanced: its
/// values; Custom: the Enhancements page's).
fn apply_configured_render_quality(r: &mut Renderer, _config: &mut openxiii_vm::config::ConfigCache) {
    let e = openxiii_vm::enhancements::local();
    let quality = render_quality::RenderQuality { render_scale: e.render_scale, msaa: e.msaa, anisotropy: e.anisotropy.min(u32::from(u16::MAX)) as u16 }.sanitized();
    r.set_render_quality(quality);
}
