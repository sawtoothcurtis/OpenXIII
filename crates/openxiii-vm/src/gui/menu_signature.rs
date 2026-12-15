//! "OpenXIII v<version>" under the menu, small and grey: an addition of both builds, on two of the
//! original's pages only: the profile page shown at launch (XIIIMenuSelectProfile) and the main
//! menu (XIIIMenu, without its New game video), and under the "really quit?" question these two
//! pages open (XIIIMsgBoxQuitGame), so that the text stays until the game is left.
//!
//! It hangs from the menu's help bar, the same on both pages, aligned with its left edge, in the
//! units of the menu's page: it keeps the same size and place beside the menu on every resolution
//! and shape of screen, and stays away from the screen's corners (a phone's rounded corners and
//! camera).

use crate::gui::{place_scaled_in, MenuFrame};
use crate::value::{ObjId, Value};
use crate::Vm;

/// The package's version, the one of the window's title (launcher::MARK).
const TEXT: &str = concat!("OpenXIII v", env!("CARGO_PKG_VERSION"));
/// A mid grey, partly transparent.
const RGBA: [u8; 4] = [110, 110, 110, 190];
/// The help bar of XIIIWindow.DisplayHelpBar on the 800 x 600 page the menus are made for: its
/// left edge and its bottom, from the page's centre.
const BAR_LEFT: f32 = -371.0;
const BAR_BOTTOM: f32 = 295.0;
/// Gap between the bar and the text, on that page.
const GAP: f32 = 5.0;

/// Top left corner and scale of the text on a `w` x `h` menu page, its size being `tw` x `th` in
/// the canvas's font. None when the page ends too soon under the bar (800 x 600 and smaller).
fn place(w: f32, h: f32, tw: f32, th: f32) -> Option<([f32; 2], f32)> {
    // XIIIWindow.BeforePaint: fRatioX / fRatioY capped at 800 x 600, the page centred.
    let (sx, sy) = ((w / 800.0).min(1.0), (h / 600.0).min(1.0));
    let s = sx.min(sy);
    let (x, y) = (w / 2.0 + BAR_LEFT * sx, h / 2.0 + (BAR_BOTTOM + GAP) * sy);
    (tw > 0.0 && x >= 0.0 && y + th * s <= h).then_some(([x.round(), y.round()], s))
}

impl Vm {
    /// One of the signed pages is in front, or their question before quitting the game (any other
    /// box opened over them takes their place).
    fn signed_page_in_front(&self) -> bool {
        let page = self.gui_local().and_then(|c| self.propr(c, "ActivePage").as_object());
        let live = page.filter(|&p| self.objects.get(p).is_some_and(|x| x.is_some()));
        self.menu_main().is_some() || live.is_some_and(|p| self.is_a(p, "XIIIMenuSelectProfile") || self.is_a(p, "XIIIMsgBoxQuitGame"))
    }

    /// After the menus of the whole window are drawn. `frame`: their frame, None when they are
    /// laid out on the canvas itself.
    pub(crate) fn menu_signature(&mut self, ctrl: ObjId, c: ObjId, frame: Option<MenuFrame>) {
        if self.gui_local() != Some(ctrl) || !self.signed_page_in_front() {
            return;
        }
        let font = self.prop(c, "SmallFont");
        if matches!(font, Value::Object(None) | Value::Void) {
            return;
        }
        let names = ["Font", "Style", "DrawColor", "OrgX", "OrgY", "CurX", "CurY"];
        let kept = names.map(|n| self.prop(c, n));
        self.set_prop(c, "Font", font);
        self.set_prop(c, "Style", Value::Byte(5));
        // Drawn from the canvas's own origin (the last page drawn leaves its own), then placed.
        self.set_prop(c, "OrgX", Value::Float(0.0));
        self.set_prop(c, "OrgY", Value::Float(0.0));
        let mut size = [Value::Str(TEXT.to_string()), Value::Float(0.0), Value::Float(0.0)];
        self.canvas_native("TextSize", c, &mut size, &[true; 3]);
        let (w, h) = match frame {
            Some(f) => (f.virtual_size.0 as f32, f.virtual_size.1 as f32),
            None => (self.propr(c, "ClipX").as_float(), self.propr(c, "ClipY").as_float()),
        };
        if let Some((origin, s)) = place(w, h, size[1].as_float(), size[2].as_float()) {
            let start = self.hud.len();
            self.canvas_native("SetDrawColor", c, &mut RGBA.map(Value::Byte), &[true; 4]);
            self.canvas_native("SetPos", c, &mut [Value::Float(0.0), Value::Float(0.0)], &[true; 2]);
            self.canvas_native("DrawText", c, &mut [Value::Str(TEXT.to_string()), Value::Bool(false)], &[true; 2]);
            for d in self.hud.iter_mut().skip(start) {
                place_scaled_in(d, [s; 2], origin, false);
                if let Some(f) = &frame {
                    f.place(d);
                }
            }
        }
        for (n, v) in names.into_iter().zip(kept) {
            self.set_prop(c, n, v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::place;

    #[test]
    fn under_the_help_bar_at_its_left_edge() {
        // The 4:3 pages of 1024 x 768, 1280 x 720 and 1280 x 1024 windows: the same place from the
        // centre of the page, at full size.
        for (w, h) in [(1024.0, 768.0), (960.0, 720.0), (1280.0, 960.0)] {
            assert_eq!(place(w, h, 60.0, 14.0), Some(([w / 2.0 - 371.0, h / 2.0 + 300.0], 1.0)), "{w} x {h}");
        }
    }

    #[test]
    fn left_out_when_there_is_no_room_under_the_bar() {
        assert_eq!(place(800.0, 600.0, 60.0, 14.0), None);
        assert_eq!(place(640.0, 480.0, 60.0, 14.0), None);
    }
}
