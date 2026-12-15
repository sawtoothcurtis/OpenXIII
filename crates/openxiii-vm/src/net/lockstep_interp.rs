//! Lockstep co-op, drawing only: the other actors (the other players, enemies, characters,
//! vehicles, projectiles) drawn between the last two steps' places at the time of the frame,
//! instead of jumping once a step. Each step's end keeps every moving actor's place; a frame
//! puts the actors at the place between the previous step's and the last one's for its share of
//! the step's time (`lockstep_interp_begin`), is drawn, and gets the step's places back exactly
//! (`lockstep_interp_end`): the game never sees them. An actor that appeared or came back into
//! view (DT_None at the previous step), jumped far (a teleport, a respawn) or belongs to this
//! machine's player (its camera, its first-person weapon) is drawn where the step left it.

use crate::value::{ObjId, Value};
use crate::NativeField as Field;
use crate::Vm;

/// A jump longer than this between two steps (Unreal units) is not interpolated.
pub const SNAP_DISTANCE: f32 = 256.0;

/// The places kept at the end of the last two steps.
#[derive(Default, Debug, Clone)]
pub struct Places {
    prev: std::collections::HashMap<ObjId, ([f32; 3], [i32; 3])>,
    last: std::collections::HashMap<ObjId, ([f32; 3], [i32; 3])>,
    prev_grapples: std::collections::HashMap<ObjId, Grapple>,
    last_grapples: std::collections::HashMap<ObjId, Grapple>,
}

/// A grapple in use (Hook) as a step left it: what HookLink.Tick lays out in front of its
/// player's camera.
#[derive(Default, Debug, Clone, Copy)]
struct Grapple {
    /// vStart, the rope's end at the winch. None: no rope (released, the hook gone).
    start: Option<[f32; 3]>,
    /// The winch (HookMec) and the harness (HookHarn) while they are shown: place and axes.
    fixtures: [Option<(ObjId, [f32; 3], [[f32; 3]; 3])>; 2],
}

impl Grapple {
    /// Laid out by HookLink.Tick: just thrown, the first link stands where it was made and the
    /// winch where it last was; nothing is drawn on the way from or to those places.
    fn laid(&self) -> bool {
        match (self.start, self.fixtures[0]) {
            (Some(s), Some((_, w, _))) => {
                let d = [0, 1, 2].map(|k| s[k] - w[k]);
                dot(d, d).sqrt() < 10.0
            }
            (Some(_), None) => false,
            (None, _) => true,
        }
    }
}

/// The cameras of a frame that draws this machine's player's grapple: the previous step's (None
/// when the frame is not between two steps), the last step's and the one the frame is drawn with.
#[derive(Debug, Clone, Copy)]
pub struct GrappleView {
    pub prev: Option<([f32; 3], [i32; 3])>,
    pub last: ([f32; 3], [i32; 3]),
    pub drawn: ([f32; 3], [i32; 3]),
}

/// The world's own frame, as a camera.
const WORLD: ([f32; 3], [i32; 3]) = ([0.0; 3], [0; 3]);

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A point of a camera's space (`camera_space`) back in the world.
fn from_camera_space(p: [f32; 3], camera: ([f32; 3], [i32; 3])) -> [f32; 3] {
    let a = camera_axes(camera.1);
    [0, 1, 2].map(|k| camera.0[k] + a[0][k] * p[0] + a[1][k] * p[1] + a[2][k] * p[2])
}

/// Axes `alpha` of the way from `a` to `b`, square to one another again. By the axes and not by
/// the three angles: a winch turning over passes straight up and down, where its yaw and roll
/// change by half a turn at once.
fn axes_between(a: [[f32; 3]; 3], b: [[f32; 3]; 3], alpha: f32) -> [[f32; 3]; 3] {
    let mix = |i: usize| [0, 1, 2].map(|k| a[i][k] + (b[i][k] - a[i][k]) * alpha);
    let unit = |v: [f32; 3]| {
        let n = dot(v, v).sqrt();
        (n > 1e-3).then(|| v.map(|x| x / n))
    };
    let Some(x) = unit(mix(0)) else { return b };
    let y = mix(1);
    let along = dot(x, y);
    let Some(y) = unit([0, 1, 2].map(|k| y[k] - x[k] * along)) else { return b };
    let z = [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
    [x, y, z]
}

/// What a frame changed, to be put back (actor, Location, Rotation as they were).
pub struct Interpolated(Vec<(ObjId, Value, Value)>);

impl Interpolated {
    /// Actors drawn between two places.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The actors drawn between two places.
    pub fn actors(&self) -> impl Iterator<Item = ObjId> + '_ {
        self.0.iter().map(|x| x.0)
    }
}

/// A camera's forward, right and up axes (Unreal rotation units: pitch, yaw, roll; roll left out).
pub fn camera_axes(rot: [i32; 3]) -> [[f32; 3]; 3] {
    let rad = |u: i32| (u as f32) * std::f32::consts::PI / 32768.0;
    let (sp, cp) = rad(rot[0]).sin_cos();
    let (sy, cy) = rad(rot[1]).sin_cos();
    [[cp * cy, cp * sy, sp], [-sy, cy, 0.0], [-sp * cy, -sp * sy, cp]]
}

/// A point in a camera's space (forward, right, up from the camera).
pub fn camera_space(p: [f32; 3], camera: ([f32; 3], [i32; 3])) -> [f32; 3] {
    let d = [p[0] - camera.0[0], p[1] - camera.0[1], p[2] - camera.0[2]];
    camera_axes(camera.1).map(|a| a[0] * d[0] + a[1] * d[1] + a[2] * d[2])
}

/// The place `alpha` (0 to 1) of the way from `a` to `b`; rotations by the shortest way.
pub fn between(a: ([f32; 3], [i32; 3]), b: ([f32; 3], [i32; 3]), alpha: f32) -> ([f32; 3], [i32; 3]) {
    let l = [0, 1, 2].map(|i| a.0[i] + (b.0[i] - a.0[i]) * alpha);
    let r = [0, 1, 2].map(|i| {
        let d = (b.1[i].wrapping_sub(a.1[i])) as i16 as f32;
        a.1[i].wrapping_add((d * alpha).round() as i32)
    });
    (l, r)
}

impl Vm {
    /// End of a step (lockstep co-op): every dynamic actor's place kept for the frames.
    pub fn lockstep_interp_keep(&mut self) {
        if self.lockstep.is_none() {
            return;
        }
        let mut places = std::mem::take(&mut self.interp_places);
        places.prev = std::mem::take(&mut places.last);
        places.prev_grapples = std::mem::take(&mut places.last_grapples);
        let from = self.first_dynamic.min(self.actors.len());
        for &a in &self.actors[from..] {
            if self.objects.get(a).is_none_or(|o| o.is_none()) {
                continue;
            }
            // Not drawn at this step (DT_None: a muzzle flash between two shots, whose place an
            // attachment keeps only while it is drawn): no place to be drawn from. Shown again,
            // it is drawn where the step puts it, as an actor that appeared; drawn from where it
            // last was, the flash showed off the weapon, towards a corner of the screen.
            if self.native_prop(a, Field::DrawType).as_byte() == 0 {
                continue;
            }
            let loc = self.native_prop(a, Field::Location).as_vector();
            let rot = self.native_prop(a, Field::Rotation).as_rotator();
            places.last.insert(a, (loc, rot));
        }
        places.last_grapples = self.grapples();
        self.interp_places = places;
    }

    /// The grapples in use (those with a rope link), as HookLink.Tick left them.
    fn grapples(&self) -> std::collections::HashMap<ObjId, Grapple> {
        let alive = |a: ObjId| self.objects.get(a).is_some_and(|o| o.is_some());
        let from = self.first_dynamic.min(self.actors.len());
        let mut grapples = std::collections::HashMap::new();
        for &link in &self.actors[from..] {
            if !alive(link) || !self.is_a(link, "HookLink") || self.propr(link, "NextLink").as_object().is_some() {
                continue;
            }
            let Some(hook) = self.propr(link, "HStart").as_object().filter(|&h| alive(h)) else { continue };
            // The last link stands half a link from vStart, along the way it is turned (and not
            // towards where the hook is now: thrown, it moved on since the link was laid).
            let start = self.propr(link, "HEnd").as_object().filter(|&e| alive(e)).map(|_| {
                let l = self.native_prop(link, Field::Location).as_vector();
                let along = camera_axes(self.native_prop(link, Field::Rotation).as_rotator())[0];
                [0, 1, 2].map(|k| l[k] - along[k] * 50.0)
            });
            let fixtures = ["HookMec", "HookHarn"].map(|name| {
                let a = self.propr(hook, name).as_object().filter(|&a| alive(a) && !self.native_prop(a, Field::Hidden).as_bool())?;
                let axes = crate::ai_natives::axes(self.native_prop(a, Field::Rotation).as_rotator());
                Some((a, self.native_prop(a, Field::Location).as_vector(), axes))
            });
            grapples.insert(hook, Grapple { start, fixtures });
        }
        grapples
    }

    /// Before drawing, after the other places: every grapple in use as HookLink.Tick lays it out,
    /// for this frame. The winch and the harness stand in front of their player's camera; nobody
    /// owns them, so they were drawn between their two places in the world while the frame's
    /// camera was this machine's own (`view`, the player `pawn`'s: turned by the mouse at once,
    /// moved ahead of the step), and the winch jumped about the screen. They are drawn at their
    /// place between the two steps' in the camera's space, in front of the drawn camera. Another
    /// player's: between the two steps' in the world. The rope is laid again as one straight line
    /// from its hook to the winch (HookLink.Tick: links LinkLength 100 apart from the hook, the
    /// last one half a link from the winch, all turned along the line).
    pub fn lockstep_grapples_lay(&mut self, moved: &mut Option<Interpolated>, alpha: f32, pawn: Option<ObjId>, view: Option<GrappleView>) {
        if self.lockstep.is_none() {
            return;
        }
        let alpha = alpha.clamp(0.0, 1.0);
        let places = std::mem::take(&mut self.interp_places);
        for (&hook, last) in &places.last_grapples {
            if self.objects.get(hook).is_none_or(|o| o.is_none()) {
                continue;
            }
            let own = pawn.is_some() && self.native_prop(hook, Field::Owner).as_object() == pawn;
            let view = view.filter(|_| own).unwrap_or(GrappleView { prev: Some(WORLD), last: WORLD, drawn: WORLD });
            let prev = view.prev.zip(places.prev_grapples.get(&hook)).filter(|(_, g)| g.laid() && last.laid());
            let between_places = |before: Option<[f32; 3]>, now: [f32; 3]| {
                let b = camera_space(now, view.last);
                let a = prev.zip(before).map_or(b, |((camera, _), p)| camera_space(p, camera));
                let d = [0, 1, 2].map(|k| b[k] - a[k]);
                let a = if dot(d, d).sqrt() > SNAP_DISTANCE { b } else { a };
                from_camera_space([0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * alpha), view.drawn)
            };
            for (i, now) in last.fixtures.iter().enumerate() {
                let Some((a, place, axes)) = *now else { continue };
                if self.objects.get(a).is_none_or(|o| o.is_none()) {
                    continue;
                }
                let before = prev.and_then(|(_, g)| g.fixtures[i]).filter(|f| f.0 == a);
                let in_camera = |axes: [[f32; 3]; 3], camera: ([f32; 3], [i32; 3])| {
                    let c = camera_axes(camera.1);
                    axes.map(|v| c.map(|e| dot(v, e)))
                };
                let b = in_camera(axes, view.last);
                let from = prev.zip(before).map_or(b, |((camera, _), f)| in_camera(f.2, camera));
                let drawn = camera_axes(view.drawn.1);
                let turned = axes_between(from, b, alpha).map(|v| [0, 1, 2].map(|k| drawn[0][k] * v[0] + drawn[1][k] * v[1] + drawn[2][k] * v[2]));
                self.interp_put(moved, a, between_places(before.map(|f| f.1), place), crate::world::ortho_rotation(turned));
            }
            if let Some(start) = last.start {
                let start = between_places(prev.and_then(|(_, g)| g.start), start);
                self.lay_rope(moved, hook, start);
            }
        }
        self.interp_places = places;
    }

    /// Actor `a` put somewhere for the frame; its step's place kept once in `moved`.
    fn interp_put(&mut self, moved: &mut Option<Interpolated>, a: ObjId, l: [f32; 3], r: [i32; 3]) {
        if moved.as_ref().is_none_or(|m| m.0.iter().all(|e| e.0 != a)) {
            let now = (a, self.native_prop(a, Field::Location).clone(), self.native_prop(a, Field::Rotation).clone());
            moved.get_or_insert_with(|| Interpolated(Vec::new())).0.push(now);
        }
        self.set_native_prop(a, Field::Location, Value::Vector(l));
        self.set_native_prop(a, Field::Rotation, Value::Rotator(r));
    }

    /// The links of `hook`'s rope on the straight line from its hook, as drawn, to `s`.
    fn lay_rope(&mut self, moved: &mut Option<Interpolated>, hook: ObjId, s: [f32; 3]) {
        let links: Vec<ObjId> = self
            .actors
            .iter()
            .copied()
            .filter(|&a| self.objects.get(a).is_some_and(|o| o.is_some()) && self.is_a(a, "HookLink") && self.propr(a, "HStart").as_object() == Some(hook))
            .collect();
        let Some(end) = links.first().and_then(|&l| self.propr(l, "HEnd").as_object()).filter(|&e| self.objects.get(e).is_some_and(|o| o.is_some())) else { return };
        let h = self.native_prop(end, Field::Location).as_vector();
        let d = [0, 1, 2].map(|k| h[k] - s[k]);
        let dist = dot(d, d).sqrt();
        if dist < 1.0 {
            return;
        }
        let n = d.map(|x| x / dist);
        let units = 32768.0 / std::f32::consts::PI;
        let yaw = (n[1].atan2(n[0]) * units) as i32;
        let pitch = (n[2].atan2((n[0] * n[0] + n[1] * n[1]).sqrt()) * units) as i32;
        for link in links {
            let place = if self.propr(link, "NextLink").as_object().is_none() {
                [0, 1, 2].map(|k| s[k] + n[k] * 50.0)
            } else {
                let i = self.propr(link, "LinkIndex").as_int() as f32;
                [0, 1, 2].map(|k| h[k] - n[k] * 100.0 * (i + 0.5))
            };
            let roll = self.native_prop(link, Field::Rotation).as_rotator()[2];
            self.interp_put(moved, link, place, [pitch & 0xffff, yaw & 0xffff, roll]);
        }
    }

    /// Actor `a`'s places (location, rotation) at the end of the previous step and of the last one.
    pub fn lockstep_interp_places(&self, a: ObjId) -> Option<(([f32; 3], [i32; 3]), ([f32; 3], [i32; 3]))> {
        Some((*self.interp_places.prev.get(&a)?, *self.interp_places.last.get(&a)?))
    }

    /// A map change: nothing to interpolate from.
    pub fn lockstep_interp_clear(&mut self) {
        self.interp_places = Places::default();
    }

    /// Before drawing a frame: the actors put `alpha` of the way from the previous step's place
    /// to the last one's. None when nothing was moved.
    /// `whole` (the frame's camera between the same two steps' cameras): every actor but `mine`
    /// (this machine's player's controller) and the first-person models (bDelayDisplay, drawn in
    /// front of the step's camera, `lockstep_interp_first_person`). Otherwise (the step's camera):
    /// all but `mine`, the controller and pawn, and what they own.
    pub fn lockstep_interp_begin(&mut self, alpha: f32, mine: &[ObjId], whole: bool) -> Option<Interpolated> {
        if self.lockstep.is_none() {
            return None;
        }
        let alpha = alpha.clamp(0.0, 1.0);
        let mut changed = Vec::new();
        let places = std::mem::take(&mut self.interp_places);
        for (&a, &last) in &places.last {
            let Some(&prev) = places.prev.get(&a) else { continue };
            if prev == last || self.objects.get(a).is_none_or(|o| o.is_none()) || if whole { mine.contains(&a) || self.draw_list(a).0 != 0 } else { self.interp_mine(a, mine) } {
                continue;
            }
            let d = [0, 1, 2].map(|i| last.0[i] - prev.0[i]);
            if (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() > SNAP_DISTANCE {
                continue;
            }
            // Where the step left it (a frame after another drawing-only change: as kept).
            let now_l = self.native_prop(a, Field::Location).clone();
            let now_r = self.native_prop(a, Field::Rotation).clone();
            if now_l.as_vector() != last.0 || now_r.as_rotator() != last.1 {
                continue;
            }
            let (l, r) = between(prev, last, alpha);
            self.set_native_prop(a, Field::Location, Value::Vector(l));
            self.set_native_prop(a, Field::Rotation, Value::Rotator(r));
            changed.push((a, now_l, now_r));
        }
        self.interp_places = places;
        (!changed.is_empty()).then_some(Interpolated(changed))
    }

    /// Before drawing, after `lockstep_interp_begin`: this machine's first-person actors (what
    /// the local pawn owns: weapon, hands) drawn at their place in the camera's space between
    /// the last two steps (`offsets`: actor, previous step's and last step's place in the space
    /// of that step's camera), in front of the last step's camera (`camera`), which draws them;
    /// so the weapon's sway and bob move every frame instead of once a step. Added to `moved`,
    /// put back by `lockstep_interp_end`.
    pub fn lockstep_interp_first_person(&mut self, moved: &mut Option<Interpolated>, offsets: &[(ObjId, [f32; 3], [f32; 3])], camera: ([f32; 3], [i32; 3]), alpha: f32) {
        if self.lockstep.is_none() {
            return;
        }
        let alpha = alpha.clamp(0.0, 1.0);
        let axes = camera_axes(camera.1);
        for &(a, prev, last) in offsets {
            if self.objects.get(a).is_none_or(|o| o.is_none()) {
                continue;
            }
            // The step's own place, as the step left it, must be the last offset's.
            let now_l = self.native_prop(a, Field::Location).clone();
            if (0..3).any(|i| (camera_space(now_l.as_vector(), camera)[i] - last[i]).abs() > 0.01) {
                continue;
            }
            let d = [0, 1, 2].map(|i| last[i] - prev[i]);
            if (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() > SNAP_DISTANCE / 8.0 {
                continue;
            }
            let off = [0, 1, 2].map(|i| prev[i] + d[i] * alpha);
            let l = [0, 1, 2].map(|k| camera.0[k] + axes[0][k] * off[0] + axes[1][k] * off[1] + axes[2][k] * off[2]);
            let now_r = self.native_prop(a, Field::Rotation).clone();
            self.set_native_prop(a, Field::Location, Value::Vector(l));
            moved.get_or_insert_with(|| Interpolated(Vec::new())).0.push((a, now_l, now_r));
        }
    }

    /// Before drawing, after the other places: this machine's player's pawn and what it owns in
    /// the world (its grapple's rope, a projectile it just threw...; not the first-person models,
    /// drawn in front of the step's camera, nor what follows a bone of its base) moved by
    /// `offset`, as its view is drawn ahead (lockstep_predict.rs): what it fires and draws
    /// leaves from where it is seen.
    pub fn lockstep_interp_shift(&mut self, moved: &mut Option<Interpolated>, pawn: ObjId, offset: [f32; 3]) {
        if self.lockstep.is_none() || offset == [0.0; 3] {
            return;
        }
        let done: std::collections::HashSet<ObjId> = moved.as_ref().map(|m| m.0.iter().map(|e| e.0).collect()).unwrap_or_default();
        let actors = self.actors.clone();
        for a in actors {
            if self.objects.get(a).is_none_or(|o| o.is_none()) || !self.interp_mine(a, &[pawn]) || self.draw_list(a).0 != 0 {
                continue;
            }
            if a != pawn && self.native_prop(a, Field::Base).as_object().is_some() && !self.propr(a, "AttachmentBone").as_name().is_empty() {
                continue;
            }
            // The grapple's hook stays in its hook point; its rope is laid again from it
            // (`lockstep_grapples_lay`).
            if self.is_a(a, "HookProjectile") {
                continue;
            }
            let now_l = self.native_prop(a, Field::Location).clone();
            let l = now_l.as_vector();
            if !done.contains(&a) {
                let now_r = self.native_prop(a, Field::Rotation).clone();
                moved.get_or_insert_with(|| Interpolated(Vec::new())).0.push((a, now_l, now_r));
            }
            self.set_native_prop(a, Field::Location, Value::Vector([l[0] + offset[0], l[1] + offset[1], l[2] + offset[2]]));
        }
    }

    /// This machine's first-person models (bDelayDisplay, owned by `pawn`: weapon, hands, muzzle
    /// flash) with their place in the space of the previous step's camera (`prev_camera`) and of
    /// the last step's (`camera`), for `lockstep_interp_first_person`.
    pub fn lockstep_first_person_offsets(&self, pawn: ObjId, prev_camera: ([f32; 3], [i32; 3]), camera: ([f32; 3], [i32; 3])) -> Vec<(ObjId, [f32; 3], [f32; 3])> {
        let places = &self.interp_places;
        places
            .last
            .iter()
            .filter_map(|(&a, &last)| {
                let prev = places.prev.get(&a)?;
                if self.objects.get(a).is_none_or(|o| o.is_none()) || self.draw_list(a).0 == 0 || !self.interp_mine(a, &[pawn]) {
                    return None;
                }
                Some((a, camera_space(prev.0, prev_camera), camera_space(last.0, camera)))
            })
            .collect()
    }

    /// After drawing: every actor back exactly where the step left it.
    pub fn lockstep_interp_end(&mut self, moved: Option<Interpolated>) {
        let Some(Interpolated(moved)) = moved else { return };
        for (a, l, r) in moved {
            if self.objects.get(a).is_some_and(|o| o.is_some()) {
                self.set_native_prop(a, Field::Location, l);
                self.set_native_prop(a, Field::Rotation, r);
            }
        }
    }

    /// Actor `a` is this machine's player's own (its controller, its pawn, or owned by them:
    /// the first-person weapon and hands), drawn with the instant look's camera as it is.
    fn interp_mine(&self, a: ObjId, mine: &[ObjId]) -> bool {
        let mut o = Some(a);
        for _ in 0..4 {
            let Some(x) = o else { return false };
            if mine.contains(&x) {
                return true;
            }
            o = self.native_prop(x, Field::Owner).as_object();
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A point and back through a camera's space (turned and pitched): the same point.
    #[test]
    fn camera_space_round_trip() {
        let cam = ([100.0, -20.0, 50.0], [3000, 12000, 0]);
        let p = [130.0, 10.0, 45.0];
        let off = camera_space(p, cam);
        let a = camera_axes(cam.1);
        let back = [0, 1, 2].map(|k| cam.0[k] + a[0][k] * off[0] + a[1][k] * off[1] + a[2][k] * off[2]);
        for k in 0..3 {
            assert!((back[k] - p[k]).abs() < 1e-3, "{back:?} {p:?}");
        }
    }

    /// Halfway between two places: the middle point and the middle rotation by the shortest way
    /// (across 0 as well); the ends at 0 and 1.
    #[test]
    fn between_places() {
        let a = ([0.0, 0.0, 0.0], [0, 65000, 0]);
        let b = ([100.0, -50.0, 10.0], [100, 1000, 0]);
        assert_eq!(between(a, b, 0.0), a);
        assert_eq!(between(a, b, 1.0).0, b.0);
        let (l, r) = between(a, b, 0.5);
        assert_eq!(l, [50.0, -25.0, 5.0]);
        assert_eq!(r[0], 50);
        // 65000 to 1000 is 1536 units forward through 0, not 64000 back.
        assert_eq!(r[1], 65000 + 768);
    }

}
