//! Local split screen: the Video page (and its Enhancements page) over the whole window, as in solo.
//!
//! The menus of a split-screen player are drawn in that player's view. The Video page is about the
//! whole screen, so while it is open its player's view takes the whole window and the others are
//! not drawn: what the engine's own EXTENDVIEWPORTBEFOREMENU does for the first player's menus
//! (client.rs). The others cannot see their game meanwhile, so it waits, as it does behind a solo
//! player's menu, and their keys and gamepads are not read.

use crate::value::{ObjId, Value};
use crate::Vm;

impl Vm {
    /// The viewport whose player has the Video page open and gets the whole window for it. None
    /// without local split screen, and where the game cannot wait for that player: a game with
    /// players on the network (the page then stays in its player's view).
    fn video_page_view(&self) -> Option<u8> {
        if !self.local_split() || self.lockstep.is_some() || self.engine.client.viewports.len() < 2 || self.character_screen_on() {
            return None;
        }
        const NM_STANDALONE: u8 = 0;
        if self.level.is_none_or(|l| self.propr(l, "NetMode").as_byte() != NM_STANDALONE) {
            return None;
        }
        let open = |m: &crate::video_menu::VideoMenu| {
            // Closed by Enter and about to be made again (VideoMenu::reopen): still open.
            let root = match m.reopen {
                Some((root, ..)) => root,
                None => {
                    let page = m.page.filter(|&p| self.alive(p))?;
                    let root = self.propr(page, "myRoot").as_object()?;
                    self.objects_of(root, "MenuStack").contains(&Some(page)).then_some(root)?
                }
            };
            self.video_page_slot(root)
        };
        let others = self.improved.video_pages_set_aside.iter().map(|(m, _)| m);
        let slots: Vec<u8> = std::iter::once(&self.improved.video_menu).chain(others).filter_map(open).collect();
        // Two pages open: the one already shown stays.
        self.engine.client.menu_view.filter(|s| slots.contains(s)).or_else(|| slots.first().copied())
    }

    /// The viewport of root window `root`, if its player can still close the page: the first one
    /// (keyboard and mouse) or one whose gamepad is connected.
    fn video_page_slot(&self, root: ObjId) -> Option<u8> {
        let viewport = self.propr(root, "ViewportOwner").as_object().filter(|&v| self.alive(v))?;
        let pc = self.propr(viewport, "Actor").as_object().filter(|&p| self.alive(p))?;
        let slot = self.viewport_slot_of(pc).filter(|s| self.engine.client.viewports.contains(s))?;
        (self.split_mouse_player(viewport) || self.slot_pad_handle(usize::from(slot)).is_some()).then_some(slot)
    }

    /// Before the views of a frame are drawn: the view of the open Video page, and the game
    /// stopped (Level.Pauser, GameInfo.SetPause) while it covers the others.
    pub(crate) fn video_page_view_update(&mut self) {
        let view = self.video_page_view();
        self.engine.client.menu_view = view;
        match (view, self.improved.video_page_pause) {
            (Some(slot), None) => {
                let Some(level) = self.level.filter(|&l| self.propr(l, "Pauser").as_object().is_none()) else { return };
                let owner = self.local_controller_of_slot(usize::from(slot)).and_then(|pc| self.propr(pc, "PlayerReplicationInfo").as_object());
                if let Some(pri) = owner {
                    self.set_prop(level, "Pauser", Value::Object(Some(pri)));
                    self.improved.video_page_pause = Some((level, pri));
                }
            }
            (None, Some((level, pri))) => {
                self.improved.video_page_pause = None;
                if self.level == Some(level) && self.propr(level, "Pauser").as_object() == Some(pri) {
                    self.set_prop(level, "Pauser", Value::Object(None));
                }
            }
            _ => {}
        }
    }

    /// Another player's Video page covers the view of `pc`: their keys and gamepad wait.
    pub(crate) fn video_page_covers(&self, pc: ObjId) -> bool {
        self.engine.client.menu_view.is_some_and(|shown| self.viewport_slot_of(pc).is_some_and(|s| s != shown))
    }
}
