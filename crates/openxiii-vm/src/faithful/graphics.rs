//! Video preferences of the original renderer.

use crate::video_settings;

pub(crate) const VSYNC_DEFAULT: video_settings::VsyncMode = video_settings::VsyncMode::Classic;
pub(crate) fn vsync_ini(_: bool) -> (&'static str, &'static str) {
    (video_settings::ORIGINAL_VSYNC_SECTION, video_settings::KEY_ORIGINAL_VSYNC)
}
pub(crate) const ANISOTROPY_DEFAULT: u32 = 1;

pub(crate) fn local_enhancements() -> crate::enhancements::Enhancements {
    crate::enhancements::Enhancements::ORIGINAL
}

pub(crate) fn local() -> bool {
    false
}
pub(crate) fn effective(_: video_settings::SessionGraphics) -> bool {
    false
}
pub(crate) fn effective_enhancements(_: video_settings::SessionGraphics) -> crate::enhancements::Enhancements {
    crate::enhancements::Enhancements::ORIGINAL
}
pub(crate) fn refresh(_: bool, _: crate::enhancements::Enhancements) {}

impl crate::Vm {
    pub(crate) fn angle_effects_follow(&mut self) {}
    pub(crate) fn video_layout_hold(&mut self) -> Option<(bool, bool)> {
        None
    }
    pub(crate) fn video_held_page_foreign(&self) -> bool {
        false
    }
}
