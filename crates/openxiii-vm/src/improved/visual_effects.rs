//! Visual fixes governed by the effective graphics setting.
pub fn wide_display(graphics: crate::video_settings::SessionGraphics) -> bool {
    if cfg!(test) || !graphics.enhanced() {
        return false;
    }
    true
}

pub fn side_by_side(width: i32, height: i32, graphics: crate::video_settings::SessionGraphics) -> bool {
    !cfg!(test) && graphics.enhanced() && crate::split_layout::split_layout().side_by_side(width, height)
}

/// First-person models (hands, weapons, held bodies) on a view wider than 4:3: drawn as on a 4:3
/// screen of the same height, that picture centred on the crosshair (display_format.rs,
/// `first_person_4_3`). With Original and the improved graphics alike: the original only knows 4:3
/// modes. Off in this crate's unit tests (compared with the original's 4:3).
pub fn first_person_frame_4_3(_graphics: crate::video_settings::SessionGraphics) -> bool {
    !cfg!(test)
}

/// The fix of the hints left on a box already broken (Hual01b): for everyone in the improved build.
pub(crate) fn repair_focus_hints(_graphics: crate::video_settings::SessionGraphics) -> bool {
    true
}

/// The Enhancements page's Effects at all angles.
pub(crate) fn angle_effects(graphics: crate::video_settings::SessionGraphics) -> bool {
    let on = !cfg!(test) && graphics.enhancements().angle_effects;
    on
}

/// The Enhancements page's Flashback line on Xbox: the grey zone flash's halo layers blurred as
/// the Xbox version draws them (screen_fx.rs, `xbox_flash_layers`).
pub(crate) fn xbox_flashback(graphics: crate::video_settings::SessionGraphics) -> bool {
    graphics.enhancements().flashback_xbox
}

/// Water seen from its surface (Plage01's sea): the water look follows the camera instead of the
/// pawn's eyes, and translucent actors beyond a flat translucent sheet are drawn before it.
pub(crate) fn water_surface(graphics: crate::video_settings::SessionGraphics) -> bool {
    graphics.enhanced()
}
