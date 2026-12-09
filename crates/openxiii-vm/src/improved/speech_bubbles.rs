//! Improved build, Enhancements' Speech bubbles line (not in the original game, off unless chosen):
//! a character's line is drawn over the speaker's head while the speaker is in sight.
//!
//! HudDialog.DrawDlg draws the line in a box at the HUD's top margin, with a comic arrow under it
//! at the speaker's projected x when the speaker stands in front of the player (MyMessage.Switch 0
//! or 3, OptionalObject the speaking pawn). With the option on, only the drawing changes:
//! - speaker in sight (a point of its body on the screen, and either nothing in between or the
//!   speaker close to the camera): once DrawDlg has drawn, its primitives (box, arrow, text) are
//!   moved so that the box stands over the speaker's head, its arrow pointing at the speaker. The
//!   line keeps the original's layout (same width, same line breaks). Near the screen's edges the
//!   box is kept whole on the screen and the arrow, kept under the box, still points at the
//!   speaker's side; it follows the speaker until no part of the body is on the screen;
//! - speaker out of sight: DrawDlg runs as in the original game, without its arrow.
//!
//! Radio, loudspeaker and earpiece lines (Switch 2), XIII's own lines (Switch 1, 4, 5) and lines
//! without a speaker stay as in the game. The game's state is never changed by the drawing: the
//! line, its life and its sound are the script's.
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
}

/// A bubble's measures on the canvas: its box, the arrow's width and how far it reaches under
/// the box.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BubbleSize {
    pub(crate) size: [f32; 2],
    pub(crate) arrow_w: f32,
    pub(crate) below: f32,
}

/// Space kept between the bubble and the screen's edges (canvas units at 640 wide).
const EDGE: f32 = 6.0;
/// Air between the arrow's tip and the top of the speaker's head (canvas units at 640 wide).
const HEAD_AIR: f32 = 4.0;
/// The head's top over the pawn's location, in collision heights.
const HEAD_TOP: f32 = 1.12;
/// The head's radius, in collision heights.
const HEAD_RADIUS: f32 = 0.15;

/// The top of the outline of a ball (`centre`, `radius`) seen from `cam`: the point of the ball
/// highest on the screen, the ball's top tilted towards the camera by the view's slope.
pub(crate) fn head_outline_top(centre: [f32; 3], radius: f32, cam: [f32; 3]) -> [f32; 3] {
    let d = [centre[0] - cam[0], centre[1] - cam[1], centre[2] - cam[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if len <= radius || crate::mutant("speech_bubble_head_top") {
        return [centre[0], centre[1], centre[2] + radius];
    }
    let d = d.map(|v| v / len);
    // Up, without its part along the view.
    let u = [-d[2] * d[0], -d[2] * d[1], 1.0 - d[2] * d[2]];
    let n = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt();
    if n <= 1e-6 {
        return [centre[0], centre[1], centre[2] + radius];
    }
    // The tangent point of the view's cone, a little towards the camera.
    let s = radius / len;
    let c = (1.0 - s * s).sqrt();
    std::array::from_fn(|k| centre[k] + radius * (c * u[k] / n - s * d[k]))
}

/// The speaker counts as seen when the renderer drew it this recently (seconds).
const SEEN: f32 = 0.25;
/// A speaker closer than this to the camera (Unreal units) keeps its bubble behind a wall, a
/// window or a curtain.
const NEAR: f32 = 1200.0;

/// Whether the speaker gets a bubble: a point of its body on the screen and either nothing in
/// between (the pawn drawn by the renderer lately, a clear trace) or the speaker close to the
/// camera (`distance`, Unreal units).
pub(crate) fn speaker_in_sight(on_screen: bool, rendered: bool, clear: bool, distance: f32) -> bool {
    let near = distance < NEAR && !crate::mutant("speech_bubble_near_ignored");
    on_screen && (near || (rendered && clear))
}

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

/// The bubble's top left corner on the canvas: centred over the point `at` with the arrow's
/// left side there, the arrow ending `air` over it, then kept whole on the canvas `clip`, `edge`
/// from its sides (a bubble wider or taller than that stays at the left or top edge).
pub(crate) fn bubble_origin(at: [f32; 2], b: BubbleSize, air: f32, clip: [f32; 2], edge: f32) -> [f32; 2] {
    let x = at[0] - b.size[0] / 2.0 + b.arrow_w / 2.0;
    let y = at[1] - air - b.below - b.size[1];
    if crate::mutant("speech_bubble_unclamped") {
        return [x, y];
    }
    [x.min(clip[0] - edge - b.size[0]).max(edge), y.min(clip[1] - edge - b.size[1] - b.below).max(edge)]
}

impl Vm {
    fn speech_bubbles_on(&self) -> bool {
        let forced = false;
        (forced || self.engine.client.session_graphics.enhancements().speech_bubbles) && self.lockstep.is_none()
    }

    /// HudDialog.DrawDlg with Speech bubbles on, for a line a pawn other than the player speaks:
    /// with the speaker in sight, drawn then moved over the speaker; out of sight, the original's
    /// drawing without its arrow (see the module's notes). Err: the original's call, the
    /// arguments given back.
    pub(crate) fn speech_bubble_call(&mut self, f: FuncId, this: ObjId, args: Arguments) -> Result<CallResult, Arguments> {
        if self.improved.speech_bubbles.busy || !self.functions[f].name.eq_ignore_ascii_case("DrawDlg") || !self.speech_bubbles_on() || !self.is_a(this, "HudDialog") {
            return Err(args);
        }
        let Some(c) = args.first().and_then(|a| a.as_ref()).and_then(Value::as_object) else { return Err(args) };
        let Some(speaker) = self.speech_bubble_speaker(this) else { return Err(args) };
        let Some(hud) = self.prop(this, "Owner").as_object().filter(|&h| self.coop_object_alive(h)) else { return Err(args) };
        // Out of sight: the original's box without its arrow (an arrow pointing at a speaker who
        // is not there would mislead).
        let Some(at) = self.speech_bubble_head(c, hud, speaker) else { return Ok(self.speech_bubble_original(f, this, hud, args)) };
        let start = self.hud.len();
        self.improved.speech_bubbles.busy = true;
        let r = self.call(f, this, args);
        self.improved.speech_bubbles.busy = false;
        if self.coop_object_alive(c) {
            self.speech_bubble_place(c, hud, at, start);
        }
        Ok(r)
    }

    fn speech_bubble_measures(&self, c: ObjId) -> ([f32; 2], f32, f32) {
        let clip = [self.cf(c, "ClipX"), self.cf(c, "ClipY")];
        (clip, HEAD_AIR * clip[0] / 640.0, EDGE * clip[0] / 640.0)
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

    /// Where the bubble points on the canvas `c` while the speaker is in sight
    /// (`speaker_in_sight`): over its head, or the highest point of its body in front of the
    /// camera.
    fn speech_bubble_head(&mut self, c: ObjId, hud: ObjId, speaker: ObjId) -> Option<[f32; 2]> {
        let clip = [self.cf(c, "ClipX"), self.cf(c, "ClipY")];
        let console = self.prop(hud, "PlayerOwner").as_object().and_then(|pc| self.prop(pc, "Player").as_object()).and_then(|p| self.prop(p, "Console").as_object())?;
        let now = self.level.map_or(0.0, |l| self.pf(l, "TimeSeconds"));
        let rendered = self.native_prop(speaker, crate::NativeField::LastRenderTime).as_float() >= now - SEEN;
        let loc = self.prop(speaker, "Location").as_vector();
        let height = self.pf(speaker, "CollisionHeight");
        // Over the hair: the collision cylinder's top is about the eyes' height. The head is taken
        // as a ball; the bubble points at the top of its outline as seen from the camera (seen
        // from below, the hair in front stands higher on the screen than the ball's top).
        let cam = self.console_projection(console, loc)?.0;
        let head = head_outline_top([loc[0], loc[1], loc[2] + height * (HEAD_TOP - HEAD_RADIUS)], height * HEAD_RADIUS, cam);
        let points = [head, loc, [loc[0], loc[1], loc[2] - height]];
        let v = |p: [f32; 3]| Value::vector(p[0], p[1], p[2]);
        let mut anchor = None;
        let (mut on_screen, mut clear, mut distance) = (false, false, f32::MAX);
        for (i, p) in points.into_iter().enumerate() {
            let (cam, _, s, w) = self.console_projection(console, p)?;
            if i == 0 {
                distance = (0..3).map(|k| (loc[k] - cam[k]).powi(2)).sum::<f32>().sqrt();
            }
            if w <= 0.0 {
                continue;
            }
            if anchor.is_none() {
                anchor = Some(s);
            }
            if (0.0..=clip[0]).contains(&s[0]) && (0.0..=clip[1]).contains(&s[1]) {
                on_screen = true;
                // Behind a wall: drawn by the renderer (its zone is seen) but not in sight.
                if rendered && !clear {
                    clear = self.call_named(speaker, "FastTrace", vec![v(p), v(cam)]).is_ok_and(|r| r.as_bool());
                }
            }
        }
        anchor.filter(|_| speaker_in_sight(on_screen, rendered, clear, distance))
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

    /// Moves the primitives DrawDlg drew from `start` over the head seen at `at` (canvas units),
    /// the box kept whole on the screen.
    fn speech_bubble_place(&mut self, c: ObjId, hud: ObjId, at: [f32; 2], start: usize) {
        let end = self.hud.len();
        if end <= start {
            return;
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
            return;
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
        let origin = bubble_origin(at, measures, air, clip, edge);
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
                None => return,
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
    }
}

#[cfg(test)]
mod tests {
    use super::{bubble_origin, head_outline_top, speaker_in_sight, BubbleSize, NEAR};

    /// The point the bubble points at is the head's outline top: on the ball, the view's ray
    /// tangent to it there, and seen at least as high as the ball's top from any camera.
    #[test]
    fn bubble_points_at_the_head_outline_top() {
        let (centre, r) = ([100.0f32, -40.0, 80.0], 12.0f32);
        let elevation = |cam: [f32; 3], p: [f32; 3]| (p[2] - cam[2]).atan2(((p[0] - cam[0]).powi(2) + (p[1] - cam[1]).powi(2)).sqrt());
        let mut below = 0;
        for (i, dist) in [60.0f32, 150.0, 400.0, 1500.0].into_iter().enumerate() {
            for dz in [-300.0f32, -120.0, -40.0, 0.0, 40.0, 200.0] {
                let a = i as f32 * 1.3 + dz * 0.01;
                let cam = [centre[0] + dist * a.cos(), centre[1] + dist * a.sin(), centre[2] + dz];
                let p = head_outline_top(centre, r, cam);
                let on: f32 = (0..3).map(|k| (p[k] - centre[k]).powi(2)).sum::<f32>().sqrt();
                assert!((on - r).abs() < 1e-3 * r, "off the ball: {on}");
                let tangent: f32 = (0..3).map(|k| (p[k] - centre[k]) * (p[k] - cam[k])).sum();
                assert!(tangent.abs() < 1e-2 * r * dist, "not on the outline from {cam:?}: {tangent}");
                let top = [centre[0], centre[1], centre[2] + r];
                assert!(elevation(cam, p) >= elevation(cam, top) - 1e-5, "under the ball's top from {cam:?}");
                if dz <= -120.0 && dist <= 400.0 {
                    below += 1;
                    assert!(elevation(cam, p) > elevation(cam, top) + 1e-4, "seen from below, not over the ball's top from {cam:?}");
                }
            }
        }
        assert!(below > 0);
    }

    const CLIP: [f32; 2] = [1280.0, 720.0];
    const AIR: f32 = 8.0;
    const EDGE: f32 = 12.0;
    const B: BubbleSize = BubbleSize { size: [460.0, 70.0], arrow_w: 16.0, below: 18.0 };

    fn whole(o: [f32; 2], b: BubbleSize) -> bool {
        o[0] >= EDGE && o[0] + b.size[0] <= CLIP[0] - EDGE && o[1] >= EDGE && o[1] + b.size[1] + b.below <= CLIP[1] - EDGE
    }

    /// Wherever the speaker's head is projected (on the screen or past its edges), the bubble is
    /// whole on the screen.
    #[test]
    fn bubble_always_whole_on_screen() {
        for x in (-400..=1680).step_by(40) {
            for y in (-400..=1120).step_by(40) {
                let at = [x as f32, y as f32];
                let o = bubble_origin(at, B, AIR, CLIP, EDGE);
                assert!(whole(o, B), "{at:?}: {o:?}");
            }
        }
        // As wide as the screen: at the left edge, never past it.
        let wide = BubbleSize { size: [CLIP[0] - 2.0 * EDGE, 70.0], ..B };
        for x in (0..=1280).step_by(80) {
            assert!(whole(bubble_origin([x as f32, 400.0], wide, AIR, CLIP, EDGE), wide));
        }
    }

    /// A bubble that fits at its place stays there, centred over the head, its arrow ending `AIR`
    /// over it.
    #[test]
    fn bubble_unmoved_when_it_fits() {
        let mut checked = 0;
        for x in (0..=1280).step_by(20) {
            for y in (0..=720).step_by(20) {
                let at = [x as f32, y as f32];
                let own = [at[0] - B.size[0] / 2.0 + B.arrow_w / 2.0, at[1] - AIR - B.below - B.size[1]];
                if whole(own, B) {
                    assert_eq!(bubble_origin(at, B, AIR, CLIP, EDGE), own, "moved at {at:?}");
                    checked += 1;
                }
            }
        }
        assert!(checked > 100);
    }

    /// Near the edges the bubble is pushed in just enough: against the edge, the other
    /// coordinate unchanged.
    #[test]
    fn bubble_clamped_at_edges() {
        let y = 400.0;
        let top = y - AIR - B.below - B.size[1];
        for x in [-300.0, 0.0, 30.0, 100.0] {
            assert_eq!(bubble_origin([x, y], B, AIR, CLIP, EDGE), [EDGE, top], "left {x}");
        }
        for x in [1180.0, 1250.0, 1280.0, 1600.0] {
            assert_eq!(bubble_origin([x, y], B, AIR, CLIP, EDGE), [CLIP[0] - EDGE - B.size[0], top], "right {x}");
        }
        // Head near or above the top (looking down at the speaker, or only its body seen).
        for hy in [-200.0, 0.0, 60.0] {
            assert_eq!(bubble_origin([640.0, hy], B, AIR, CLIP, EDGE)[1], EDGE, "top {hy}");
        }
        assert_eq!(bubble_origin([640.0, 2000.0], B, AIR, CLIP, EDGE)[1], CLIP[1] - EDGE - B.size[1] - B.below);
    }

    /// No bubble while no part of the speaker's body is on the screen; on it, a bubble when
    /// nothing is in between or the speaker is close, behind a wall or not.
    #[test]
    fn bubble_only_for_a_speaker_on_screen_in_sight_or_near() {
        let distances = [0.0, 300.0, 800.0, NEAR - 1.0, NEAR, 2000.0, 8000.0];
        for &d in &distances {
            for rendered in [false, true] {
                for clear in [false, true] {
                    assert!(!speaker_in_sight(false, rendered, clear, d), "off screen at {d}");
                    assert_eq!(speaker_in_sight(true, rendered, clear, d), d < NEAR || (rendered && clear), "{d} {rendered} {clear}");
                }
            }
        }
        // Close behind a wall, a window or a curtain, not drawn: still a bubble.
        assert!(speaker_in_sight(true, false, false, 600.0));
        // Far and hidden: the original's box.
        assert!(!speaker_in_sight(true, true, false, 3000.0));
    }
}
