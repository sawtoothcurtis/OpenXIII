/// The faithful build has no network co-op lobby (see the improved build's lobby.rs).
impl crate::App {
    pub(crate) fn lobby_frame(&mut self) {}
    pub(crate) fn rejoin_frame(&mut self, _waiting: bool) {}
    fn lockstep_lost_guest(&mut self, _why: &str) -> bool {
        false
    }

    pub(crate) fn lobby_open(&self) -> bool {
        false
    }

    pub(crate) fn lobby_close(&mut self) {}

    pub(crate) fn lobby_load_start(&mut self) {}

    pub(crate) fn lobby_load_end(&mut self) {}

    pub(crate) fn lobby_guest_characters_back(&mut self) -> bool {
        false
    }

    pub(crate) fn lobby_watching(&self) -> bool {
        false
    }

    pub(crate) fn lobby_has_pads(&self) -> bool {
        false
    }

    #[cfg(target_os = "android")]
    pub(crate) fn lobby_chat_ready(&self) -> bool {
        false
    }

    pub(crate) fn lobby_chat_line(&self) -> Option<&openxiii_vm::lockstep_chat::ChatLine> {
        None
    }

    #[cfg(target_os = "android")]
    pub(crate) fn lobby_chat_from_panel(&mut self) {}

    #[cfg(target_os = "android")]
    pub(crate) fn lobby_chat_drop(&mut self) -> bool {
        false
    }

    pub(crate) fn lobby_key(&mut self, _vk: u8, _pressed: bool, _repeat: bool, _text: Option<&str>) -> bool {
        false
    }

    pub(crate) fn lobby_overlay(&mut self, _w: f32, _h: f32) -> Vec<openxiii_vm::canvas::HudDraw> {
        Vec::new()
    }

    fn lobby_stopped(&mut self) {}

    fn lobby_socket(&mut self, _guest: bool) -> Option<std::net::UdpSocket> {
        None
    }

    fn lobby_feed(&mut self) {}

    fn lobby_host_gave_up(&mut self, _why: &str) -> bool {
        false
    }
}

impl crate::ViewerState {
    pub(crate) fn lobby_screen(&mut self, _g: &mut game::Game, _size: (u32, u32), _quads: &mut Vec<openxiii_vm::canvas::HudDraw>) {}
}
