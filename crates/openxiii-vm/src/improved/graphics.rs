//! Video preferences used by the improved edition.

use crate::{video_settings, Vm};
use crate::enhancements::Enhancements;
use std::sync::atomic::Ordering;

/// V-sync of Graphics: Enhanced when its VSync key is absent (first launch included).
pub(crate) const VSYNC_DEFAULT: video_settings::VsyncMode = video_settings::VsyncMode::Classic;
pub(crate) fn vsync_ini(enhanced: bool) -> (&'static str, &'static str) {
    if enhanced {
        (video_settings::SECTION, video_settings::KEY_VSYNC)
    } else {
        (video_settings::ORIGINAL_VSYNC_SECTION, video_settings::KEY_ORIGINAL_VSYNC)
    }
}
pub(crate) const ANISOTROPY_DEFAULT: u32 = if cfg!(target_os = "android") { 4 } else { 16 };

pub(crate) fn local_enhancements() -> Enhancements {
    if let Some(on) = video_settings::graphics_override() {
        return if on { Enhancements::enhanced() } else { Enhancements::ORIGINAL };
    }
    crate::enhancements::stored_local().unwrap_or_else(|| if video_settings::ENHANCED.load(Ordering::Relaxed) { Enhancements::enhanced() } else { Enhancements::ORIGINAL })
}

pub(crate) fn local() -> bool {
    video_settings::graphics_override().unwrap_or_else(|| video_settings::ENHANCED.load(Ordering::Relaxed))
}

pub(crate) fn effective(session: video_settings::SessionGraphics) -> bool {
    if let Some(on) = video_settings::graphics_override() {
        return on;
    }
    if session.in_step {
        return true;
    }
    video_settings::ENHANCED.load(Ordering::Relaxed)
}

/// Only the story recaps (whether the game shows them, a choice of how the game goes) stay the
/// host's. Between steps (drawing, shadows, the HUD's and menus' pictures) and out of a session,
/// this machine's own.
pub(crate) fn effective_enhancements(session: video_settings::SessionGraphics) -> Enhancements {
    if let Some(on) = video_settings::graphics_override() {
        return if on { Enhancements::enhanced() } else { Enhancements::ORIGINAL };
    }
    let host = match (session.host_enhancements, session.host) {
        (Some(v), _) => Some(Enhancements::unpack(v)),
        (None, Some(on)) => Some(if on { Enhancements::enhanced() } else { Enhancements::ORIGINAL }),
        (None, None) => None,
    };
    if session.in_step {
        let recaps = host.map_or_else(|| crate::enhancements::local().story_recaps, |h| h.story_recaps);
        return Enhancements { story_recaps: recaps, ..Enhancements::enhanced() };
    }
    crate::enhancements::local()
}

pub(crate) fn refresh(on: bool, values: Enhancements) {
    video_settings::ENHANCED.store(on, Ordering::Relaxed);
    crate::enhancements::store_local(values);
}

impl Vm {
    /// The Video page whose menus' layout is held is the other machine's player's: that layout
    /// is theirs, not this machine's (`refresh_graphics`).
    pub(crate) fn video_held_page_foreign(&self) -> bool {
        if self.lockstep.is_none() {
            return false;
        }
        let page = self.improved.video_menu.page.or(self.improved.enhancements_page.page);
        page.and_then(|p| self.page_owner(p)).is_some_and(|pc| self.lockstep_foreign(pc))
    }

    /// The menus' layout held while the Video page or its Enhancements page is in front (wide
    /// display, menus scaled: as when the page was shown); None, and forgotten, otherwise: the
    /// menus take their new size once the page is closed.
    pub(crate) fn video_layout_hold(&mut self) -> Option<(bool, bool)> {
        let held = self.improved.video_menu.layout_hold?;
        let active = self.gui_local().and_then(|c| self.propr(c, "ActivePage").as_object());
        let alive = |vm: &Vm, p: Option<crate::ObjId>| p.filter(|&p| vm.objects.get(p).is_some_and(|o| o.is_some()));
        let pages = [alive(self, self.improved.video_menu.page), alive(self, self.improved.enhancements_page.page)];
        if active.is_some() && pages.contains(&active) {
            return Some(held);
        }
        self.improved.video_menu.layout_hold = None;
        None
    }

    /// The Video page is shown: the layout to hold while it is open (kept if already held).
    pub(crate) fn video_layout_hold_begin(&mut self) {
        if self.improved.video_menu.layout_hold.is_none() {
            // Lockstep co-op: a page of the other machine's player holds that player's layout.
            if let Some(m) = self.video_page_machine() {
                let mode = m.graphics_mode();
                let scaled = Enhancements::of_mode(mode, m.custom_values()).menus_scaled;
                self.improved.video_menu.layout_hold = Some((mode.improved(), scaled));
                return;
            }
            let on = video_settings::ENHANCED.load(Ordering::Relaxed);
            self.improved.video_menu.layout_hold = Some((on, crate::enhancements::local().menus_scaled));
        }
    }

    /// Effects at all angles turned on or off during a level: the emitters and sprites change
    /// lists at once (they are stored with the movable actors only while the fix is on,
    /// visibility.rs static_display), not at the next level only.
    /// Lockstep co-op: never, the steps' value is fixed for the session (`effective_enhancements`)
    /// and the lists are the game's; a player's own setting changed in their menu, on one
    /// machine only, must not change them there.
    pub(crate) fn angle_effects_follow(&mut self) {
        if self.lockstep.is_some() {
            return;
        }
        let on = crate::effects_angle::active_value(self.engine.client.session_graphics);
        if self.improved.angle_effects_applied.replace(on).is_none_or(|was| was == on) {
            return;
        }
        // Only when the level lists effects that change lists: an emitter or a sprite the level
        // never listed (the menu map's) must not appear because the setting changed.
        let moved = self.display.entries.iter().filter_map(|e| e.actor).any(|a| self.objects.get(a).is_some_and(|o| o.is_some()) && self.effect_angle(a) && self.displayable(a));
        if !moved {
            return;
        }
        // The whole list made again, in the order a level started with the setting has: an
        // effect moved alone to the first free fixed slot was drawn before the scenery, and
        // translucent ones (Hual01a's mist) vanished behind it.
        let listed: std::collections::HashSet<crate::ObjId> = self.display.entries.iter().filter_map(|e| e.actor).collect();
        let actors: Vec<crate::ObjId> = self.actors.iter().copied().filter(|&a| listed.contains(&a) && self.objects.get(a).is_some_and(|o| o.is_some()) && self.displayable(a)).collect();
        self.refresh_displayable_with(actors);
        self.display.changes += 1;
    }

    /// The edge of the menus' characters (select_level_art::smooth_edge): None the game's own
    /// pictures (Sharp menus off), otherwise Some(false), the slopes found again from the steps
    /// (heads keep the simple variant, menu_figures.rs). No setting: a CharacterEdges key left in
    /// XIII.ini by an older build is ignored.
    pub(crate) fn character_edge(&self) -> Option<bool> {
        self.engine.client.session_graphics.enhancements().sharp_menus.then_some(false)
    }
}
