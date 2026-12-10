//! Improved build, Enhancements' Speech bubbles line (not in the original game, off unless chosen):
//! a character's line is drawn over the speaker's head while the speaker is in sight.
//!
//! HudDialog.DrawDlg draws the line in a box at the HUD's top margin, with a comic arrow under it
//! at the speaker's projected x when the speaker stands in front of the player (MyMessage.Switch 0
//! or 3, OptionalObject the speaking pawn). With the option on, only the drawing changes:
//! - speaker in sight (a point of its body on the screen, with nothing but see-through surfaces
//!   between it and the camera): once DrawDlg has drawn, its primitives (box, arrow, text) are
//!   moved so that the box stands over the speaker's head, its arrow pointing at the speaker. The
//!   line keeps the original's layout (same width, same line breaks). Near the screen's edges the
//!   box is kept whole on the screen and the arrow, kept under the box, still points at the
//!   speaker's side;
//! - speaker out of sight: DrawDlg runs as in the original game, without its arrow. A bubble
//!   already shown stays `GRACE` seconds more (a speaker passing behind a pillar), then does not
//!   come back for `HOLD` seconds.
//!
//! See-through: glass, curtains, grilles, fences. The trace gives the material of the triangle or
//! of the BSP surface it meets; the same translation as the renderer's tells whether that material
//! is blended with what is behind it or has holes (alpha test).
//!
//! Radio, loudspeaker and earpiece lines (Switch 2), XIII's own lines (Switch 1, 4, 5) and lines
//! without a speaker stay as in the game. The game's state is never changed by the drawing: the
//! line, its life and its sound are the script's.
use crate::call_hooks::{Arguments, CallResult};
use crate::canvas::HudDraw;
use crate::physics::{CheckResult, TRACE_LEVEL, TRACE_LEVEL_GEOMETRY, TRACE_MOVERS, TRACE_OTHERS, TRACE_SHADOW_CAST, V};
use crate::types::FuncId;
use crate::value::{ObjId, Value};
use crate::{NativeField as Field, Vm};
use openxiii_assets::material::{d3d, Pass};
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Default)]
pub(crate) struct State {
    /// DrawDlg is being called by `speech_bubble_call` (the hooks run again for that call).
    busy: bool,
    /// The last comic arrow DrawDlg drew, and its top below the box's bottom: drawn again when
    /// the speaker is on the screen but outside the cone in which the script draws it.
    arrow: Option<(HudDraw, f32)>,
    /// For each dialogue box (one per player's HUD), the line it shows.
    lines: Vec<ShownLine>,
    /// The points of each skeletal mesh that its head moves (None: no head bone).
    heads: HashMap<String, Option<Rc<HeadPoints>>>,
    /// Whether each material met by the traces can be seen through.
    see_through: HashMap<String, bool>,
    /// The materials read for `see_through` (never the drawing's, whose animations advance).
    materials: openxiii_assets::material::Materials,
}

/// A line on the screen: its speaker and the bits of its EndOfLife.
type Line = (ObjId, u32);

/// The line shown by a dialogue box: its bubble's timing, and where its speaker's head is.
struct ShownLine {
    dlg: ObjId,
    line: Line,
    sight: Sight,
    head: HeadFollow,
}

/// The points moved by the head's bones, alone in their mesh, and the reference pose's inverses.
struct HeadPoints {
    mesh: openxiii_assets::skeletal::SkeletalMesh,
    ref_bases: Vec<openxiii_assets::coords::Coords>,
}

/// The top of the speaker's head from the pawn's Location, followed smoothly: the head's nods
/// while it talks do not shake the text.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct HeadFollow(Option<(V, f32)>);

impl HeadFollow {
    /// The place to point at for the head's top `at` at `now`, at once for a line's first frame.
    pub(crate) fn step(&mut self, at: V, now: f32) -> V {
        let v = match self.0 {
            Some((old, then)) => {
                let k = 1.0 - (-(now - then).max(0.0) / HEAD_FOLLOW).exp();
                std::array::from_fn(|i| old[i] + (at[i] - old[i]) * k)
            }
            _ => at,
        };
        self.0 = Some((v, now));
        v
    }
}

/// The place the bubble points at, from the pawn's location, for a body of collision height
/// `height` whose hair's top is at `hair`: the same for every standing body, over its location,
/// whatever its size and its small moves; just over the hair for a body seated, crouched or
/// lying, or taller than that.
pub(crate) fn pointed_place(hair: V, height: f32) -> V {
    let height = height.max(1.0);
    let drop = HEAD_TOP - hair[2] / height;
    let low = ((drop - STANDING_HEAD) / (LOW_HEAD - STANDING_HEAD)).clamp(0.0, 1.0);
    let standing = drop.clamp(TALL_AIR, STANDING_HEAD);
    [hair[0] * low, hair[1] * low, hair[2] + height * (standing + (HAIR_AIR - standing) * low)]
}

/// The top of a head's points: the middle of the head seen from above, at its highest point.
pub(crate) fn head_top(points: &[V]) -> Option<V> {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in points {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (!points.is_empty()).then(|| [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, hi[2]])
}

/// When a line's bubble was last justified, and when it gave way to the original's box.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Sight {
    shown: bool,
    seen_at: f32,
    hidden_at: Option<f32>,
}

impl Sight {
    /// Whether the line has a bubble at `now` (Level.TimeSeconds), the speaker being seen or not.
    pub(crate) fn step(&mut self, seen: bool, now: f32) -> bool {
        if self.shown {
            if seen {
                self.seen_at = now;
            } else if now - self.seen_at >= GRACE {
                self.shown = false;
                self.hidden_at = Some(now);
            }
        } else if seen && self.hidden_at.is_none_or(|t| now - t >= HOLD) {
            self.shown = true;
            self.seen_at = now;
        }
        self.shown
    }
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
/// Where the bubble points over the pawn's location for a standing body, in collision heights.
const HEAD_TOP: f32 = 1.12;
/// Space between the hair and that place for a head that is not at a standing height, in
/// collision heights.
const HAIR_AIR: f32 = 0.06;
/// The least air over the hair of a standing body, taller than HEAD_TOP less it.
const TALL_AIR: f32 = 0.02;
/// A head whose hair is no lower than this under `HEAD_TOP` is a standing one; from
/// `LOW_HEAD` down, the bubble follows the hair at `HAIR_AIR` (collision heights).
const STANDING_HEAD: f32 = 0.2;
const LOW_HEAD: f32 = 0.35;
/// Time in which the bubble makes up most of the head's moves (seconds).
const HEAD_FOLLOW: f32 = 0.2;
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
/// A bubble stays this long once its speaker is no longer seen (seconds).
const GRACE: f32 = 0.5;
/// A bubble that gave way to the original's box does not come back before this long (seconds).
const HOLD: f32 = 0.5;
/// The trace starts again this far behind a see-through surface (Unreal units): more than the
/// distance by which a contact is pulled back from its surface (at most 1).
const PAST_SURFACE: f32 = 1.5;
/// See-through surfaces crossed by one trace before it gives up (the speaker is then hidden).
const MAX_SURFACES: usize = 32;

/// Whether what is behind a surface drawn with these passes shows through it: blended with the
/// picture, or holes cut by the alpha test. One opaque pass hides what is behind.
pub(crate) fn passes_see_through(passes: &[Pass]) -> bool {
    !passes.is_empty() && passes.iter().all(|p| (p.alpha_blending && p.dest_blend != d3d::BLEND_ZERO) || p.alpha_test)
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
        let Some(at) = self.speech_bubble_head(c, this, hud, speaker) else { return Ok(self.speech_bubble_original(f, this, hud, args)) };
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

    /// Where the bubble of the line shown by `dlg` points on the canvas `c`: over the speaker's
    /// head, or the highest point of its body in front of the camera. None: no bubble (see
    /// `Sight`), or the whole body behind the camera.
    fn speech_bubble_head(&mut self, c: ObjId, dlg: ObjId, hud: ObjId, speaker: ObjId) -> Option<[f32; 2]> {
        let clip = [self.cf(c, "ClipX"), self.cf(c, "ClipY")];
        let console = self.prop(hud, "PlayerOwner").as_object().and_then(|pc| self.prop(pc, "Player").as_object()).and_then(|p| self.prop(p, "Console").as_object())?;
        let now = self.level.map_or(0.0, |l| self.pf(l, "TimeSeconds"));
        // A speaker the scripts hide is only a voice; one behind a closed zone is not drawn.
        let drawn = !self.native_prop(speaker, Field::Hidden).as_bool() && self.native_prop(speaker, Field::LastRenderTime).as_float() >= now - SEEN;
        let loc = self.prop(speaker, "Location").as_vector();
        let height = self.pf(speaker, "CollisionHeight");
        // The hair's top as drawn: standing, seated, leaning. The head is taken as a ball under it;
        // the bubble points at the top of its outline as seen from the camera (seen from below,
        // the hair in front stands higher on the screen than the ball's top).
        let cam = self.console_projection(console, loc)?.0;
        let Value::Struct(_, fields) = self.prop(dlg, "MyMessage") else { return None };
        let line = (speaker, fields.get(3).map_or(0, |v| v.as_float().to_bits()));
        let top = self.speech_bubble_head_top(speaker);
        let shown = self.speech_bubble_line(dlg, line, now);
        let radius = height * HEAD_RADIUS;
        let top = shown.head.step(top.unwrap_or([0.0, 0.0, height * (HEAD_TOP - HAIR_AIR)]), now);
        let head = [loc[0] + top[0], loc[1] + top[1], loc[2] + top[2] - radius];
        let place = pointed_place(top, height);
        let over = head_outline_top([loc[0] + place[0], loc[1] + place[1], loc[2] + place[2] - radius], radius, cam);
        let points = [head, loc, [loc[0], loc[1], loc[2] - height]];
        let mut anchor = self.console_projection(console, over).filter(|p| p.3 > 0.0).map(|p| p.2);
        let mut seen = false;
        for p in points {
            let (cam, _, s, w) = self.console_projection(console, p)?;
            if w <= 0.0 {
                continue;
            }
            if anchor.is_none() {
                anchor = Some(s);
            }
            if drawn && !seen && (0.0..=clip[0]).contains(&s[0]) && (0.0..=clip[1]).contains(&s[1]) {
                seen = self.speech_bubble_view_clear(cam, p, speaker);
            }
        }
        let shown = self.speech_bubble_line(dlg, line, now).sight.step(seen, now);
        anchor.filter(|_| shown)
    }

    /// The line shown by `dlg`, new for another line or a clock gone back (a saved game loaded).
    fn speech_bubble_line(&mut self, dlg: ObjId, line: Line, now: f32) -> &mut ShownLine {
        let mut lines = std::mem::take(&mut self.improved.speech_bubbles.lines);
        lines.retain(|l| self.coop_object_alive(l.dlg) && (l.dlg != dlg || l.line == line) && l.sight.seen_at <= now);
        let i = lines.iter().position(|l| l.dlg == dlg).unwrap_or_else(|| {
            lines.push(ShownLine { dlg, line, sight: Sight::default(), head: HeadFollow::default() });
            lines.len() - 1
        });
        self.improved.speech_bubbles.lines = lines;
        &mut self.improved.speech_bubbles.lines[i]
    }

    /// The top of the head of `pawn` from its Location, in its current pose, hair included. The
    /// pose is read without advancing it. None without a head bone.
    fn speech_bubble_head_top(&mut self, pawn: ObjId) -> Option<V> {
        let Value::Asset(mesh) = self.prop(pawn, "Mesh") else { return None };
        let points = self.speech_bubble_head_points(&mesh)?;
        let info = self.mesh_info(&mesh)?;
        let bases = self.peek_frame(pawn)?;
        let to_world = self.mesh_to_world(pawn, &info);
        let loc = self.prop(pawn, "Location").as_vector();
        let world: Vec<V> = points.mesh.skin(&bases, &points.ref_bases).into_iter().map(|p| {
            let w = openxiii_assets::coords::transform_fvector(&to_world, p);
            std::array::from_fn(|k| w[k] - loc[k])
        }).collect();
        head_top(&world).filter(|t| t.iter().all(|v| v.is_finite()))
    }

    /// The points of `path`'s mesh mostly moved by the head's bone or by those under it.
    fn speech_bubble_head_points(&mut self, path: &str) -> Option<Rc<HeadPoints>> {
        if let Some(h) = self.improved.speech_bubbles.heads.get(path) {
            return h.clone();
        }
        let read = |vm: &mut Vm| {
            let info = vm.mesh_info(path)?;
            let head = usize::try_from(crate::skel::match_ref_bone(&info, "X Head")).ok()?;
            #[cfg(feature = "mods")]
            let own = openxiii_assets::mod_skeletal::get(path).map(|m| m.mesh.clone());
            #[cfg(not(feature = "mods"))]
            let own = None;
            let mut mesh = match own {
                Some(m) => m,
                None => {
                    let (loaded, index) = vm.library.as_mut()?.resolve(path)?;
                    openxiii_assets::skeletal::SkeletalMesh::read(&loaded.package, &loaded.data, index).ok()?
                }
            };
            // A bone comes after its parent.
            let mut under = vec![false; mesh.bones.len()];
            for i in 0..under.len() {
                let parent = usize::try_from(mesh.bones[i].parent).ok().filter(|&p| p < i);
                under[i] = i == head || parent.is_some_and(|p| under[p]);
            }
            let keep: Vec<usize> = (0..mesh.points.len()).filter(|&i| {
                let main = mesh.influences.get(i).and_then(|f| f.iter().max_by(|a, b| a.1.total_cmp(&b.1)));
                main.is_some_and(|m| under.get(m.0 as usize).copied().unwrap_or(false))
            }).collect();
            mesh.points = keep.iter().map(|&i| mesh.points[i]).collect();
            mesh.influences = keep.iter().map(|&i| mesh.influences[i].clone()).collect();
            mesh.faces = Vec::new();
            mesh.wedges = Vec::new();
            let ref_bases = mesh.ref_bases();
            (!mesh.points.is_empty()).then(|| Rc::new(HeadPoints { mesh, ref_bases }))
        };
        let h = read(self);
        self.improved.speech_bubbles.heads.insert(path.to_string(), h.clone());
        h
    }

    /// Nothing but see-through surfaces between the camera and a point of the speaker's body:
    /// the map's geometry (BSP, terrain), then the scenery and the movers, each on its drawn
    /// triangles. Pawns, invisible actors and those without a StaticMesh do not count.
    fn speech_bubble_view_clear(&mut self, cam: V, to: V, speaker: ObjId) -> bool {
        let clear = self.speech_bubble_crosses(cam, to, |vm, from| {
            let mut h = CheckResult::new(1.0);
            (!vm.single_line_check(&mut h, Some(speaker), to, from, TRACE_LEVEL, [0.0; 3])).then_some(h)
        });
        if !clear {
            return false;
        }
        let met = self.multi_line_check(to, cam, [0.0; 3], false, TRACE_MOVERS | TRACE_LEVEL_GEOMETRY | TRACE_OTHERS, Some(speaker));
        for a in met.into_iter().filter_map(|h| h.actor) {
            if self.native_prop(a, Field::Hidden).as_bool() || self.prim_static_mesh(a).is_none() {
                continue;
            }
            // TRACE_ShadowCast: the drawn triangles, not the simplified collision.
            if !self.speech_bubble_crosses(cam, to, |vm, from| vm.prim_line_check(a, to, from, [0.0; 3], TRACE_SHADOW_CAST)) {
                return false;
            }
        }
        true
    }

    /// Goes from `cam` to `to` through the contacts given by `next` (the first one from a point)
    /// as long as they are see-through; false at the first one that is not.
    fn speech_bubble_crosses(&mut self, cam: V, to: V, next: impl Fn(&Vm, V) -> Option<CheckResult>) -> bool {
        let d: V = std::array::from_fn(|k| to[k] - cam[k]);
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let mut at = 0.0;
        for _ in 0..MAX_SURFACES {
            if at >= len {
                return true;
            }
            let from: V = std::array::from_fn(|k| cam[k] + d[k] * (at / len));
            let Some(h) = next(self, from) else { return true };
            if !self.speech_bubble_contact_see_through(&h) {
                return false;
            }
            at += (len - at) * h.time.max(0.0) + PAST_SURFACE;
        }
        false
    }

    /// Whether the surface of a contact lets what is behind it show: a surface that is not drawn
    /// (PF_Invisible), or a see-through material.
    fn speech_bubble_contact_see_through(&mut self, h: &CheckResult) -> bool {
        if h.actor == self.level {
            let surf = self.level_bsp.as_ref().and_then(|b| b.surfs.get(b.nodes.get(usize::try_from(h.item).ok()?)?.surf as usize));
            if surf.is_some_and(|s| s.poly_flags & 1 != 0) {
                return true;
            }
        }
        let Some(name) = h.material.and_then(|t| self.collision_materials.get(t as usize)).filter(|m| !m.is_empty()).cloned() else { return false };
        self.speech_bubble_material_see_through(name)
    }

    fn speech_bubble_material_see_through(&mut self, name: String) -> bool {
        if let Some(&v) = self.improved.speech_bubbles.see_through.get(&name) {
            return v;
        }
        let Some(library) = self.library.as_mut() else { return false };
        let frame = openxiii_assets::material::FrameTime { count: 0, delta: 0.0 };
        let passes = self.improved.speech_bubbles.materials.set_material(library, Some(&name), Default::default(), frame, openxiii_assets::material::IDENTITY);
        let v = passes_see_through(&passes.passes);
        self.improved.speech_bubbles.see_through.insert(name, v);
        v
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
    use super::{bubble_origin, head_outline_top, head_top, passes_see_through, pointed_place, BubbleSize, HeadFollow, Sight, GRACE, HAIR_AIR, HEAD_FOLLOW, HEAD_TOP, HOLD, TALL_AIR};
    use openxiii_assets::material::{d3d, Pass};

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

    /// Plays `seen` (until this time, the speaker seen or not) at 60 images a second; the times at
    /// which the bubble comes and goes.
    fn changes(seen: &[(f32, bool)]) -> Vec<(f32, bool)> {
        let (mut sight, mut was, mut out) = (Sight::default(), false, Vec::new());
        for i in 0..(seen.last().unwrap().0 * 60.0) as usize {
            let now = i as f32 / 60.0;
            let v = seen.iter().find(|s| now < s.0).is_some_and(|s| s.1);
            let shown = sight.step(v, 100.0 + now);
            if shown != was {
                out.push((now, shown));
                was = shown;
            }
        }
        out
    }

    fn at(changes: &[(f32, bool)], wanted: &[(f32, bool)]) {
        assert_eq!(changes.len(), wanted.len(), "{changes:?} / {wanted:?}");
        for (c, w) in changes.iter().zip(wanted) {
            assert!(c.1 == w.1 && (c.0 - w.0).abs() < 0.04, "{changes:?} / {wanted:?}");
        }
    }

    /// A speaker never seen has no bubble, one seen has it at once.
    #[test]
    fn speech_bubble_only_for_a_speaker_seen() {
        at(&changes(&[(5.0, false)]), &[]);
        at(&changes(&[(5.0, true)]), &[(0.0, true)]);
        at(&changes(&[(1.0, false), (5.0, true)]), &[(1.0, true)]);
    }

    /// Hidden for less than GRACE (a pillar): the bubble stays. Longer: it goes after GRACE.
    #[test]
    fn speech_bubble_stays_behind_a_pillar() {
        at(&changes(&[(1.0, true), (1.0 + GRACE - 0.1, false), (4.0, true)]), &[(0.0, true)]);
        at(&changes(&[(1.0, true), (4.0, false)]), &[(0.0, true), (1.0 + GRACE, false)]);
    }

    /// Once gone, the bubble does not come back before HOLD, however the speaker flickers.
    #[test]
    fn speech_bubble_does_not_flicker() {
        let gone = 1.0 + GRACE;
        at(&changes(&[(1.0, true), (gone + 0.1, false), (4.0, true)]), &[(0.0, true), (gone, false), (gone + HOLD, true)]);
        at(&changes(&[(1.0, true), (gone + HOLD + 1.0, false), (4.0, true)]), &[(0.0, true), (gone, false), (gone + HOLD + 1.0, true)]);
    }

    /// Glass and curtains (blended), grilles (alpha test): see-through; an opaque pass, alone or
    /// with others, and a surface without a pass: not.
    #[test]
    fn speech_bubble_see_through_passes() {
        let opaque = Pass::default();
        let glass = Pass { alpha_blending: true, src_blend: d3d::BLEND_SRCALPHA, dest_blend: d3d::BLEND_INVSRCALPHA, ..Default::default() };
        let grille = Pass { alpha_test: true, alpha_ref: 0x7F, ..Default::default() };
        assert!(passes_see_through(&[glass.clone()]));
        assert!(passes_see_through(&[grille.clone()]));
        assert!(passes_see_through(&[grille, glass.clone()]));
        assert!(!passes_see_through(&[opaque.clone()]));
        assert!(!passes_see_through(&[opaque, glass]));
        assert!(!passes_see_through(&[]));
    }

    /// A standing body, whatever its head's small moves: the bubble points at the same place, over
    /// the body's location.
    #[test]
    fn speech_bubble_unmoved_for_a_standing_head() {
        for height in [60.0, 75.0, 78.0] {
            for hair in [0.93, 0.96, 1.0, 1.04, 1.07, 1.09] {
                let p = pointed_place([9.0, -7.0, hair * height], height);
                assert!(p[0] == 0.0 && p[1] == 0.0, "{hair}: {p:?}");
                assert!((p[2] - HEAD_TOP * height).abs() < 0.01, "{hair}: {p:?}");
            }
        }
    }

    /// Seated, crouched, lying: just over the hair, over the head itself. Taller than the usual:
    /// still over the hair.
    #[test]
    fn speech_bubble_follows_a_low_head() {
        let height = 78.0;
        for hair in [-0.14, 0.2, 0.36, 0.59, 0.7] {
            let p = pointed_place([20.0, -12.0, hair * height], height);
            assert!((p[0] - 20.0).abs() < 0.01 && (p[1] + 12.0).abs() < 0.01, "{hair}: {p:?}");
            assert!((p[2] - (hair + HAIR_AIR) * height).abs() < 0.01, "{hair}: {p:?}");
        }
        let p = pointed_place([0.0, 0.0, 1.3 * height], height);
        assert!((p[2] - (1.3 + TALL_AIR) * height).abs() < 0.01, "{p:?}");
    }

    /// Sitting down or getting up, the place moves without a jump, never under the hair.
    #[test]
    fn speech_bubble_place_has_no_jump() {
        let mut last: Option<[f32; 3]> = None;
        for i in -200..=1300 {
            let hair = i as f32 / 1000.0;
            let p = pointed_place([0.2, 0.0, hair], 1.0);
            assert!(p[2] > hair, "{hair}: {p:?}");
            if let Some(l) = last {
                assert!((0..3).all(|k| (p[k] - l[k]).abs() < 0.004), "{hair}: {l:?} {p:?}");
            }
            last = Some(p);
        }
        assert!(last.is_some_and(|p| p[2] > 1.3));
    }

    /// The head's top: its highest point, over the middle of the head.
    #[test]
    fn speech_bubble_head_top_is_the_hair() {
        let head = [[2.0, -4.0, 60.0], [10.0, 4.0, 64.0], [3.0, 1.0, 78.0], [4.0, 0.0, 70.0]];
        assert_eq!(head_top(&head), Some([6.0, 0.0, 78.0]));
        assert_eq!(head_top(&[]), None);
    }

    /// At the head at once for a line's first frame, then following it smoothly, as far after the
    /// same time whatever the frame rate.
    #[test]
    fn speech_bubble_follows_the_head_smoothly() {
        let moved = |rate: usize| {
            let mut f = HeadFollow::default();
            assert_eq!(f.step([0.0, 0.0, 78.0], 5.0), [0.0, 0.0, 78.0]);
            let first = f.step([0.0, 0.0, 28.0], 5.0 + 1.0 / rate as f32);
            assert!(first[2] > 60.0, "jump to {first:?}");
            (2..=(rate as f32 * HEAD_FOLLOW).round() as usize).map(|i| f.step([0.0, 0.0, 28.0], 5.0 + i as f32 / rate as f32)[2]).last().unwrap()
        };
        let (slow, fast) = (moved(30), moved(240));
        assert!((slow - fast).abs() < 0.1, "{slow} {fast}");
        assert!((slow - (28.0 + 50.0 / std::f32::consts::E)).abs() < 0.1, "{slow}");
    }
}
