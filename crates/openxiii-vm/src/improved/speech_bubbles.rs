//! Improved build, Enhancements' Speech bubbles line (not in the original game, off unless chosen):
//! a character's line is drawn over the speaker's head while the speaker is in sight.
//!
//! HudDialog.DrawDlg draws the line in a box at the HUD's top margin, with a comic arrow under it
//! at the speaker's projected x when the speaker stands in front of the player (MyMessage.Switch 0
//! or 3, OptionalObject the speaking pawn). With the option on, only the drawing changes:
//! - speaker in sight (its head on the screen, drawn by the renderer, nothing in between): the line
//!   is laid out narrower (ProcessMessage takes its width from the HUD's margins, narrowed for that
//!   call only), and once DrawDlg has drawn, its primitives (box, arrow, text) are moved so that
//!   the box stands over the speaker's head, its arrow pointing at the head; it is never moved
//!   to fit the screen: a bubble that would not be whole there at its place gives way to the
//!   original's line without its arrow, as for a speaker out of sight;
//! - speaker out of sight: DrawDlg runs as in the original game, box, width and arrow included.
//!   A line that goes from one case to the other is laid out again for it (its text given back
//!   with NumLines = 0, as SetUpLocalizedMessage leaves it).
//!
//! Radio, loudspeaker and earpiece lines (Switch 2), XIII's own lines (Switch 1, 4, 5) and lines
//! without a speaker stay as in the game. The game's state is never changed by the drawing: the
//! margins are put back after the call, and the line, its life and its sound are the script's.
use crate::call_hooks::{Arguments, CallResult};
use crate::canvas::HudDraw;
use crate::types::FuncId;
use crate::value::{ObjId, Value};
use crate::Vm;

#[derive(Default)]
pub(crate) struct State {
    /// DrawDlg is being called by `speech_bubble_call` (the hooks run again for that call).
    busy: bool,
    /// The last comic arrow DrawDlg drew, and its top below the box's bottom: drawn again when
    /// the speaker is on the screen but outside the cone in which the script draws it.
    arrow: Option<(HudDraw, f32)>,
    /// Lines seen: their HudDialog, text before any layout, whether laid out as a bubble, and
    /// the bubble's size once drawn.
    lines: Vec<Line>,
}

struct Line {
    dlg: ObjId,
    text: String,
    bubble: bool,
    size: Option<BubbleSize>,
}

/// A bubble's measures on the canvas: its box, the arrow's width and how far it reaches under
/// the box.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BubbleSize {
    pub(crate) size: [f32; 2],
    pub(crate) arrow_w: f32,
    pub(crate) below: f32,
}

/// Width of the bubble's text box, part of the canvas's width.
const WIDTH: f32 = 0.36;
/// Space kept between the bubble and the screen's edges (canvas units at 640 wide).
const EDGE: f32 = 6.0;
/// Air between the arrow's tip and the top of the speaker's head (canvas units at 640 wide).
const HEAD_AIR: f32 = 10.0;
/// The head's top over the pawn's location, in collision heights.
const HEAD_TOP: f32 = 1.25;
// HUDLocalizedMessage's fields: Message, Switch, OptionalObject, EndOfLife, LifeTime, numLines,
// StringMessage, DrawColor, fXSize.
const NUM_LINES: usize = 5;
const STRING_MESSAGE: usize = 6;
const X_SIZE: usize = 8;
/// The speaker counts as seen when the renderer drew it this recently (seconds).
const SEEN: f32 = 0.25;

fn bounds(d: &HudDraw) -> Option<[f32; 4]> {
    match d {
        HudDraw::Tile { x1, y1, x2, y2, .. } => Some([x1.min(*x2), y1.min(*y2), x1.max(*x2), y1.max(*y2)]),
        HudDraw::Triangle { p, .. } => {
            let xs = p.map(|v| v[0]);
            let ys = p.map(|v| v[1]);
            Some([xs.iter().copied().fold(f32::MAX, f32::min), ys.iter().copied().fold(f32::MAX, f32::min), xs.iter().copied().fold(f32::MIN, f32::max), ys.iter().copied().fold(f32::MIN, f32::max)])
        }
        HudDraw::Line { from, to, .. } => Some([from[0].min(to[0]), from[1].min(to[1]), from[0].max(to[0]), from[1].max(to[1])]),
        HudDraw::Portal { .. } => None,
    }
}

fn shift(d: &mut HudDraw, by: [f32; 2]) {
    match d {
        HudDraw::Tile { x1, y1, x2, y2, .. } => {
            *x1 += by[0];
            *x2 += by[0];
            *y1 += by[1];
            *y2 += by[1];
        }
        HudDraw::Triangle { p, .. } => {
            for v in p.iter_mut() {
                v[0] += by[0];
                v[1] += by[1];
            }
        }
        HudDraw::Line { from, to, .. } => {
            from[0] += by[0];
            from[1] += by[1];
            to[0] += by[0];
            to[1] += by[1];
        }
        HudDraw::Portal { .. } => {}
    }
}

/// The bubble's top left corner on the canvas, at its own place: centred over the point `at`
/// with the arrow's left side there, the arrow ending `air` over it. None when the bubble would
/// not be whole on the canvas `clip`, `edge` from its sides: it is never moved to fit.
pub(crate) fn bubble_origin(at: [f32; 2], b: BubbleSize, air: f32, clip: [f32; 2], edge: f32) -> Option<[f32; 2]> {
    let x = at[0] - b.size[0] / 2.0 + b.arrow_w / 2.0;
    let y = at[1] - air - b.below - b.size[1];
    let fits = x >= edge && x + b.size[0] <= clip[0] - edge && y >= edge && y + b.size[1] + b.below <= clip[1] - edge;
    fits.then_some([x, y])
}

impl Vm {
    fn speech_bubbles_on(&self) -> bool {
        let forced = false;
        (forced || self.engine.client.session_graphics.enhancements().speech_bubbles) && self.lockstep.is_none()
    }

    /// HudDialog.DrawDlg with Speech bubbles on, for a line a pawn other than the player speaks:
    /// with the speaker in sight, laid out narrower, drawn, then moved over the speaker; out of
    /// sight, the original's drawing (see the module's notes). Err: the original's call, the
    /// arguments given back.
    pub(crate) fn speech_bubble_call(&mut self, f: FuncId, this: ObjId, args: Arguments) -> Result<CallResult, Arguments> {
        if self.improved.speech_bubbles.busy || !self.functions[f].name.eq_ignore_ascii_case("DrawDlg") || !self.speech_bubbles_on() || !self.is_a(this, "HudDialog") {
            return Err(args);
        }
        let Some(c) = args.first().and_then(|a| a.as_ref()).and_then(Value::as_object) else { return Err(args) };
        let Some(speaker) = self.speech_bubble_speaker(this) else { return Err(args) };
        let Some(hud) = self.prop(this, "Owner").as_object().filter(|&h| self.coop_object_alive(h)) else { return Err(args) };
        let Value::Struct(_, fields) = self.prop(this, "MyMessage") else { return Err(args) };
        if fields.len() <= X_SIZE {
            return Err(args);
        }
        // The line's own text, kept before its first layout (a line already laid out when the
        // option was turned on stays as it is).
        let mut lines = std::mem::take(&mut self.improved.speech_bubbles.lines);
        lines.retain(|l| self.coop_object_alive(l.dlg));
        if fields[NUM_LINES].as_int() == 0 && !lines.iter().any(|l| l.dlg == this) {
            lines.push(Line { dlg: this, text: fields[STRING_MESSAGE].as_name(), bubble: false, size: None });
        }
        let known = lines.iter().find(|l| l.dlg == this).map(|l| l.size);
        self.improved.speech_bubbles.lines = lines;
        let Some(known) = known else { return Err(args) };
        let at = self.speech_bubble_head(c, hud, speaker);
        let (clip, air, edge) = self.speech_bubble_measures(c);
        // A bubble that would not be whole on the screen at its place: the original's line, as
        // for a speaker out of sight.
        let bubble = at.filter(|&a| known.is_none_or(|k| bubble_origin(a, k, air, clip, edge).is_some()));
        self.speech_bubble_layout(this, bubble.is_some());
        // Out of sight, or the bubble out of the screen: the original's box without its arrow
        // (an arrow pointing at a speaker who is not there would mislead).
        let Some(at) = bubble else { return Ok(self.speech_bubble_original(f, this, hud, args)) };
        let margins = (self.prop(hud, "LeftMargin"), self.prop(hud, "RightMargin"));
        // ProcessMessage: fXSize = ClipX * (1 - RightMargin - LeftMargin) - 80 * ClipX / 640.
        let side = ((1.0 - 0.125 - WIDTH) / 2.0).max(0.0);
        self.set_prop(hud, "LeftMargin", Value::Float(side));
        self.set_prop(hud, "RightMargin", Value::Float(side));
        let start = self.hud.len();
        self.improved.speech_bubbles.busy = true;
        let r = self.call(f, this, args.clone());
        self.improved.speech_bubbles.busy = false;
        self.set_prop(hud, "LeftMargin", margins.0);
        self.set_prop(hud, "RightMargin", margins.1);
        if !self.coop_object_alive(c) || self.speech_bubble_place(c, hud, this, at, start) {
            return Ok(r);
        }
        // Its first drawing does not fit: drawn again as the original's line.
        self.hud.truncate(start);
        self.speech_bubble_layout(this, false);
        Ok(self.speech_bubble_original(f, this, hud, args))
    }

    fn speech_bubble_measures(&self, c: ObjId) -> ([f32; 2], f32, f32) {
        let clip = [self.cf(c, "ClipX"), self.cf(c, "ClipY")];
        (clip, HEAD_AIR * clip[0] / 640.0, EDGE * clip[0] / 640.0)
    }

    /// Lays the line of `dlg` out again when it goes from bubble to original or back (its text
    /// given back with NumLines = 0 and fXSize = 0, as SetUpLocalizedMessage leaves it).
    fn speech_bubble_layout(&mut self, dlg: ObjId, bubble: bool) {
        let Value::Struct(name, mut fields) = self.prop(dlg, "MyMessage") else { return };
        let mut lines = std::mem::take(&mut self.improved.speech_bubbles.lines);
        if let Some(line) = lines.iter_mut().find(|l| l.dlg == dlg) {
            if line.bubble != bubble && fields.len() > X_SIZE && fields[NUM_LINES].as_int() != 0 {
                fields[NUM_LINES] = Value::Int(0);
                fields[STRING_MESSAGE] = Value::Str(line.text.clone());
                fields[X_SIZE] = Value::Float(0.0);
                self.set_prop(dlg, "MyMessage", Value::Struct(name, fields));
            }
            line.bubble = bubble;
        }
        self.improved.speech_bubbles.lines = lines;
    }

    /// The original's DrawDlg, its comic arrow hidden (the original's line for a speaker out of
    /// sight).
    fn speech_bubble_original(&mut self, f: FuncId, this: ObjId, hud: ObjId, args: Arguments) -> CallResult {
        let start = self.hud.len();
        self.improved.speech_bubbles.busy = true;
        let r = self.call(f, this, args);
        self.improved.speech_bubbles.busy = false;
        let arrow_key = Vm::material_key(&self.prop(hud, "FlechDlg")).to_ascii_lowercase();
        for d in self.hud.iter_mut().skip(start) {
            if let HudDraw::Tile { material, glyph: false, color, .. } = d {
                if !arrow_key.is_empty() && material.to_ascii_lowercase().ends_with(&arrow_key) {
                    color[3] = 0;
                }
            }
        }
        r
    }

    /// Where the bubble points on the canvas `c` while the speaker is in sight: over its head
    /// (above the screen when only the body is seen, the bubble then does not fit). In
    /// sight: a point of its body (head, middle, feet) in front of the camera, on the screen and
    /// with nothing in between, and the pawn drawn by the renderer lately.
    fn speech_bubble_head(&mut self, c: ObjId, hud: ObjId, speaker: ObjId) -> Option<[f32; 2]> {
        let clip = [self.cf(c, "ClipX"), self.cf(c, "ClipY")];
        let console = self.prop(hud, "PlayerOwner").as_object().and_then(|pc| self.prop(pc, "Player").as_object()).and_then(|p| self.prop(p, "Console").as_object())?;
        let now = self.level.map_or(0.0, |l| self.pf(l, "TimeSeconds"));
        if self.native_prop(speaker, crate::NativeField::LastRenderTime).as_float() < now - SEEN {
            return None;
        }
        let loc = self.prop(speaker, "Location").as_vector();
        let height = self.pf(speaker, "CollisionHeight");
        // Over the hair: the collision cylinder's top is about the eyes' height.
        let points = [HEAD_TOP, 0.0, -1.0].map(|k| [loc[0], loc[1], loc[2] + height * k]);
        let v = |p: [f32; 3]| Value::vector(p[0], p[1], p[2]);
        let mut anchor = None;
        let mut seen = false;
        for (i, p) in points.into_iter().enumerate() {
            let Some((cam, _, s, w)) = self.console_projection(console, p) else { return None };
            if w <= 0.0 {
                continue;
            }
            if i == 0 || anchor.is_none() {
                anchor = Some(s);
            }
            // Behind a wall: drawn by the renderer (its zone is seen) but not in sight.
            if !seen && (0.0..=clip[0]).contains(&s[0]) && (0.0..=clip[1]).contains(&s[1]) {
                seen = self.call_named(speaker, "FastTrace", vec![v(p), v(cam)]).is_ok_and(|r| r.as_bool());
            }
        }
        anchor.filter(|_| seen)
    }

    /// The pawn that speaks the line of `dlg`, when it gets a bubble: a spoken line (Switch 0, or
    /// 3 for the guards' "?!!"), a live pawn other than the HUD's own player.
    fn speech_bubble_speaker(&self, dlg: ObjId) -> Option<ObjId> {
        // HUDLocalizedMessage: Message, Switch, OptionalObject, ...
        let Value::Struct(_, fields) = self.prop(dlg, "MyMessage") else { return None };
        if !matches!(fields.get(1).map(Value::as_int), Some(0 | 3)) {
            return None;
        }
        let speaker = fields.get(2).and_then(Value::as_object).filter(|&p| self.coop_object_alive(p) && self.is_a(p, "Pawn"))?;
        let hud = self.prop(dlg, "Owner").as_object()?;
        let player = self.prop(hud, "PlayerOwner").as_object().and_then(|pc| self.prop(pc, "Pawn").as_object());
        (player != Some(speaker)).then_some(speaker)
    }

    /// Moves the primitives DrawDlg drew from `start` over the head seen at `at` (canvas units).
    /// False when the bubble is not whole on the screen there (nothing moved).
    fn speech_bubble_place(&mut self, c: ObjId, hud: ObjId, dlg: ObjId, at: [f32; 2], start: usize) -> bool {
        let end = self.hud.len();
        if end <= start {
            return true;
        }
        let arrow_key = Vm::material_key(&self.prop(hud, "FlechDlg")).to_ascii_lowercase();
        let is_arrow = |d: &HudDraw| matches!(d, HudDraw::Tile { material, glyph: false, .. } if !arrow_key.is_empty() && material.to_ascii_lowercase().ends_with(&arrow_key));
        let arrow = (start..end).find(|&i| is_arrow(&self.hud[i]));
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for (i, d) in self.hud[start..end].iter().enumerate() {
            if Some(start + i) == arrow {
                continue;
            }
            if let Some(r) = bounds(d) {
                b = [b[0].min(r[0]), b[1].min(r[1]), b[2].max(r[2]), b[3].max(r[3])];
            }
        }
        if b[0] > b[2] {
            return true;
        }
        if let Some(i) = arrow {
            if let Some(r) = bounds(&self.hud[i]) {
                self.improved.speech_bubbles.arrow = Some((self.hud[i].clone(), r[1] - b[3]));
            }
        }
        let size = [b[2] - b[0], b[3] - b[1]];
        let (clip, air, edge) = self.speech_bubble_measures(c);
        let org = [self.cf(c, "OrgX"), self.cf(c, "OrgY")];
        let template = self.improved.speech_bubbles.arrow.clone();
        let (aw, ah, gap) = template.as_ref().and_then(|(d, gap)| bounds(d).map(|r| (r[2] - r[0], r[3] - r[1], *gap))).unwrap_or((0.0, 0.0, 0.0));
        let measures = BubbleSize { size, arrow_w: aw, below: (gap + ah).max(0.0) };
        if let Some(line) = self.improved.speech_bubbles.lines.iter_mut().find(|l| l.dlg == dlg) {
            line.size = Some(measures);
        }
        let Some(origin) = bubble_origin(at, measures, air, clip, edge) else { return false };
        let by = [org[0] + origin[0] - b[0], org[1] + origin[1] - b[1]];
        for i in start..end {
            if Some(i) != arrow {
                shift(&mut self.hud[i], by);
            }
        }
        let bx = [b[0] + by[0], b[2] + by[0]];
        let bottom = b[3] + by[1];
        // The arrow's left side at the speaker's x, inside the box (HudDialog.DrawDlg's rule),
        // mirrored at the box's right end.
        let lo = bx[0] + 3.0;
        let hi = (bx[1] - 3.0 - aw).max(lo);
        let ax = org[0] + at[0];
        let (x, mirrored) = if ax > hi { (hi, true) } else { (ax.max(lo), false) };
        let mut tile = match arrow {
            Some(i) => self.hud[i].clone(),
            None => match template {
                Some((d, _)) => d,
                None => return true,
            },
        };
        if let HudDraw::Tile { x1, y1, x2, y2, uv, .. } = &mut tile {
            let w = *x2 - *x1;
            let h = *y2 - *y1;
            *x1 = x;
            *x2 = x + w;
            *y1 = bottom + gap;
            *y2 = *y1 + h;
            // The script draws the arrow with a negative width, and a positive one mirrored.
            if (uv[2] < uv[0]) == mirrored {
                uv[2] = 2.0 * uv[0] - uv[2];
            }
        }
        match arrow {
            Some(i) => self.hud[i] = tile,
            None => self.hud.push(tile),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{bubble_origin, BubbleSize};

    /// The bubble stands at its own place or not at all: never partly off the screen, never
    /// moved to fit.
    #[test]
    fn bubble_at_its_place_or_not_at_all() {
        let clip = [1280.0, 720.0];
        let b = BubbleSize { size: [460.0, 70.0], arrow_w: 16.0, below: 18.0 };
        let (air, edge) = (20.0, 12.0);
        let (mut shown, mut hidden) = (0, 0);
        for x in (0..=1280).step_by(40) {
            for y in (0..=720).step_by(40) {
                let at = [x as f32, y as f32];
                match bubble_origin(at, b, air, clip, edge) {
                    Some(o) => {
                        shown += 1;
                        assert!(o[0] >= edge && o[0] + b.size[0] <= clip[0] - edge && o[1] >= edge && o[1] + b.size[1] + b.below <= clip[1] - edge, "{at:?}: {o:?}");
                        assert_eq!(o, [at[0] - b.size[0] / 2.0 + b.arrow_w / 2.0, at[1] - air - b.below - b.size[1]], "moved at {at:?}");
                    }
                    None => hidden += 1,
                }
            }
        }
        assert!(shown > 0 && hidden > 0);
        // Head near the top (looking down at the speaker): no bubble.
        assert!(bubble_origin([640.0, 60.0], b, air, clip, edge).is_none());
        assert!(bubble_origin([640.0, 400.0], b, air, clip, edge).is_some());
    }
}
