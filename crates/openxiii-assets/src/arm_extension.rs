//! Improved build, wide display: first-person arms prolonged past their cut.
//!
//! The first-person meshes (hands, weapons, held props) end in an open cut on the forearm,
//! outside a 4:3 picture; a view wider than 4:3 can show that cut as an arm floating at its side.
//! This finds the open boundary loops of an arm cut and extrudes each one along the arm, away from
//! the hand, in rings that take the bone weights of the cut's points (they follow the arm), with
//! the texture of the last band before the cut mirrored back and forth.
//!
//! Each pose keeps the added shape outside the 4:3 picture the game draws these models in
//! (`keep_outside_picture`): inside it the models look exactly as without the extension, and a
//! 4:3 view shows none of it. The faithful build and Graphics: Original never ask for it.

use crate::skeletal::{Face, SkeletalMesh, Wedge};
use std::collections::HashMap;

/// How the extension is textured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureMode {
    /// The band between the cut and the ring before it, repeated along the extension.
    Repeat,
    /// That band mirrored back and forth (no jump in the texture).
    Mirror,
    /// The cut's own texture row stretched along the whole extension.
    Stretch,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Length added, in mesh units (the reference pose's, before the mesh's scale).
    pub length: f32,
    pub mode: TextureMode,
}

/// The game's prolongation: built 300 mesh units long, the band before the cut mirrored, then
/// drawn `SHOWN_LENGTH` long (`shorten`).
pub const GAME: Settings = Settings { length: 300.0, mode: TextureMode::Mirror };

/// Length the prolongation is drawn with on a view alone (mesh units), its points past it brought
/// onto the point at that length, before `keep_outside_picture`. Chosen by play test on a wide
/// display together with that posing rule (the 300-unit shape and its shading, shortened, then
/// kept out of the 4:3 picture): long enough to hide the forearm cuts, short enough not to pass in
/// front of the eye while a weapon is lowered or raised (300 did). Local split screen keeps every
/// extension folded (length 0), also chosen by that play test.
pub const SHOWN_LENGTH: f32 = 6.0;

static WANTED: std::sync::Mutex<Option<Settings>> = std::sync::Mutex::new(None);

/// The prolongation the first-person models are loaded with (None: the models as the game has
/// them). Returns whether it changed (the models already loaded must then be loaded again).
pub fn set_wanted(settings: Option<Settings>) -> bool {
    let mut w = WANTED.lock().unwrap();
    let changed = *w != settings;
    *w = settings;
    changed
}

pub fn wanted() -> Option<Settings> {
    *WANTED.lock().unwrap()
}

/// A first-person mesh (hands with a weapon or a held thing): its object name starts with "Fps",
/// as all the game's do ("XIIIArmes.FpsBerrettaM", a co-op character's "Mod.Jones.FpsBazookaM").
pub fn first_person_mesh(mesh_path: &str) -> bool {
    mesh_path.rsplit('.').next().is_some_and(|n| n.len() >= 3 && n[..3].eq_ignore_ascii_case("fps"))
}

/// An open boundary loop found on a mesh.
#[derive(Clone, Debug)]
pub struct Loop {
    /// Points in order; consecutive points (and last, first) are a boundary edge.
    pub points: Vec<u16>,
    /// For each boundary edge (points[i], points[i+1]): the face that holds it.
    pub faces: Vec<usize>,
    pub centre: [f32; 3],
    /// Unit direction of the extension (away from the mesh, along the arm).
    pub direction: [f32; 3],
    /// Mean axial length of the band before the cut.
    pub band: f32,
    /// Bone with the most weight on the loop's points.
    pub bone: u16,
    /// The loop is an arm cut (see `classify`).
    pub arm: bool,
    /// Why it is (or is not) an arm cut.
    pub reason: String,
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn length(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}
fn unit(a: [f32; 3]) -> [f32; 3] {
    let l = length(a);
    if l > 1e-9 { scale(a, 1.0 / l) } else { [0.0; 3] }
}

/// Is this bone part of an arm, between the shoulder and the wrist (not the hand or fingers)?
fn arm_bone(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    (n.contains("forearm") || n.contains("upperarm") || n.contains("avantbras") || n.contains("avant-bras") || n.contains("bras") || n.contains("clavicle"))
        && !n.contains("hand")
        && !n.contains("main")
        && !n.contains("finger")
        && !n.contains("doigt")
}

/// Lowercase text before the arm word of a bone name ("fpsg_" for "FPSg_bras"), "" when the
/// name has none.
fn arm_prefix(name: &str) -> String {
    let n = name.to_ascii_lowercase();
    ["forearm", "upperarm", "avantbras", "avant-bras", "bras"].iter().find_map(|w| n.find(w).map(|i| n[..i].to_string())).unwrap_or_default()
}

/// Is this bone a hand or a finger?
fn hand_bone(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("hand") || n.contains("finger") || n.contains("main") || n.contains("doigt")
}

/// Open boundary loops of a mesh (edges between points used by one face only), with what
/// tells an arm cut from another opening.
pub fn loops(mesh: &SkeletalMesh, bone_names: &dyn Fn(usize) -> String) -> Vec<Loop> {
    let point_of = |w: u16| mesh.wedges.get(w as usize).map_or(0, |x| x.point);
    // Directed edges of each face (in the face's order), counted undirected.
    let mut count: HashMap<(u16, u16), u32> = HashMap::new();
    for f in &mesh.faces {
        let p = f.wedges.map(point_of);
        if p[0] == p[1] || p[1] == p[2] || p[0] == p[2] {
            continue;
        }
        for k in 0..3 {
            let (a, b) = (p[k], p[(k + 1) % 3]);
            *count.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    // Boundary edges, kept in their face's direction a -> b.
    let mut next: HashMap<u16, Vec<(u16, usize)>> = HashMap::new();
    for (fi, f) in mesh.faces.iter().enumerate() {
        let p = f.wedges.map(point_of);
        if p[0] == p[1] || p[1] == p[2] || p[0] == p[2] {
            continue;
        }
        for k in 0..3 {
            let (a, b) = (p[k], p[(k + 1) % 3]);
            if count.get(&(a.min(b), a.max(b))) == Some(&1) {
                next.entry(a).or_default().push((b, fi));
            }
        }
    }
    let mut used: std::collections::HashSet<(u16, u16)> = std::collections::HashSet::new();
    let mut out = Vec::new();
    let mut starts: Vec<u16> = next.keys().copied().collect();
    starts.sort_unstable();
    for start in starts {
        for &(first, _) in next.get(&start).cloned().unwrap_or_default().iter() {
            if used.contains(&(start, first)) {
                continue;
            }
            // Walk a -> b -> … back to start.
            let mut points = vec![start];
            let mut faces = Vec::new();
            let mut a = start;
            let mut closed = false;
            loop {
                let Some(&(b, fi)) = next.get(&a).and_then(|v| v.iter().find(|(b, _)| !used.contains(&(a, *b)))) else { break };
                used.insert((a, b));
                faces.push(fi);
                if b == start {
                    closed = true;
                    break;
                }
                points.push(b);
                a = b;
                if points.len() > mesh.points.len() {
                    break;
                }
            }
            if closed && points.len() >= 3 {
                out.push(describe(mesh, points, faces, bone_names));
            }
        }
    }
    out
}

fn describe(mesh: &SkeletalMesh, points: Vec<u16>, faces: Vec<usize>, bone_names: &dyn Fn(usize) -> String) -> Loop {
    let at = |p: u16| mesh.points[p as usize];
    let n = points.len() as f32;
    let centre = scale(points.iter().fold([0.0; 3], |s, &p| add(s, at(p))), 1.0 / n);
    // Plane normal (Newell).
    let mut normal = [0.0f32; 3];
    for i in 0..points.len() {
        let (a, b) = (at(points[i]), at(points[(i + 1) % points.len()]));
        normal = add(normal, cross(a, b));
    }
    let normal = unit(normal);
    // The points of the faces along the cut that are not on it: the ring before the cut.
    let on_loop: std::collections::HashSet<u16> = points.iter().copied().collect();
    let point_of = |w: u16| mesh.wedges.get(w as usize).map_or(0, |x| x.point);
    let mut inner = Vec::new();
    for &fi in &faces {
        for w in mesh.faces[fi].wedges {
            let p = point_of(w);
            if !on_loop.contains(&p) {
                inner.push(at(p));
            }
        }
    }
    let inner_centre = if inner.is_empty() { centre } else { scale(inner.iter().fold([0.0; 3], |s, &p| add(s, p)), 1.0 / inner.len() as f32) };
    let outward = sub(centre, inner_centre);
    let direction = if length(normal) > 0.5 {
        if dot(normal, outward) < 0.0 { scale(normal, -1.0) } else { normal }
    } else {
        unit(outward)
    };
    let band = if inner.is_empty() { 0.0 } else { inner.iter().map(|&q| dot(sub(centre, q), direction)).sum::<f32>() / inner.len() as f32 };
    // Weight of each bone on the loop's points.
    let mut weights: HashMap<u16, f32> = HashMap::new();
    for &p in &points {
        for &(b, w) in mesh.influences.get(p as usize).map(|v| v.as_slice()).unwrap_or(&[]) {
            *weights.entry(b).or_default() += w;
        }
    }
    let bone = weights.iter().max_by(|a, b| a.1.total_cmp(b.1)).map_or(0, |(&b, _)| b);
    let mut l = Loop { points, faces, centre, direction, band, bone, arm: false, reason: String::new() };
    classify(mesh, &mut l, bone_names);
    l
}

/// An arm cut: its points are held mostly by an arm bone (not the hand), and it opens away
/// from the hand (its extension goes towards the elbow or the shoulder).
fn classify(mesh: &SkeletalMesh, l: &mut Loop, bone_names: &dyn Fn(usize) -> String) {
    let name = bone_names(l.bone as usize);
    if !arm_bone(&name) {
        l.reason = format!("bone {name} is not an arm bone");
        return;
    }
    // The hand bone of this arm: a hand bone under it in the skeleton, or (flat skeletons, all
    // bones under the root) one whose name has the same prefix ("FPSg_bras" and "FPSg_main01");
    // the nearest to the arm bone.
    let bases = mesh.ref_space_bases();
    let prefix = arm_prefix(&name);
    let descends = |b: usize| {
        let mut p = mesh.bones[b].parent as usize;
        for _ in 0..16 {
            if p == l.bone as usize {
                return true;
            }
            if p == 0 || p >= mesh.bones.len() {
                break;
            }
            p = mesh.bones[p].parent as usize;
        }
        false
    };
    let arm_origin = bases[l.bone as usize].origin;
    // The same prefix first: a skeleton may hang the other arm under this hand.
    let named = |b: usize| {
        let n = bone_names(b);
        hand_bone(&n) && !prefix.is_empty() && n.to_ascii_lowercase().starts_with(&prefix) && arm_prefix(&n).is_empty()
    };
    let nearest = |pick: &dyn Fn(usize) -> bool| {
        (0..mesh.bones.len()).filter(|&b| pick(b)).min_by(|&a, &b| length(sub(bases[a].origin, arm_origin)).total_cmp(&length(sub(bases[b].origin, arm_origin))))
    };
    let hand = nearest(&named).or_else(|| nearest(&|b| hand_bone(&bone_names(b)) && descends(b)));
    let Some(hand) = hand else {
        l.reason = format!("no hand under bone {name}");
        return;
    };
    let to_loop = sub(l.centre, bases[hand].origin);
    let away = dot(l.direction, unit(to_loop));
    if away < 0.5 {
        l.reason = format!("opens towards the hand ({away:.2}, bone {name}, {:.1} from {} at {:?}, arm bone at {:?})", length(to_loop), bone_names(hand), bases[hand].origin, arm_origin);
        return;
    }
    if l.band <= 1e-3 {
        l.reason = format!("no band before the cut (bone {name})");
        return;
    }
    l.arm = true;
    l.reason = format!("arm cut on {name}, {:.1} from {} ({away:.2})", length(to_loop), bone_names(hand));
}

/// The mesh with each arm cut extruded by `settings`. Returns the number of cuts prolonged and,
/// for each point added (in order, after the mesh's own), the point of the cut it continues and
/// its distance past it.
pub fn extend(mesh: &mut SkeletalMesh, bone_names: &dyn Fn(usize) -> String, settings: Settings) -> (usize, Vec<u16>, Vec<f32>) {
    let cuts: Vec<Loop> = loops(mesh, bone_names).into_iter().filter(|l| l.arm).collect();
    let (mut from, mut past) = (Vec::new(), Vec::new());
    for l in &cuts {
        extend_loop(mesh, l, settings, &mut from, &mut past);
    }
    (cuts.len(), from, past)
}

/// Points of each arm cut of the mesh (the loops `extend` prolongs), in loop order.
pub fn arm_cuts(mesh: &SkeletalMesh, bone_names: &dyn Fn(usize) -> String) -> Vec<Vec<u16>> {
    loops(mesh, bone_names).into_iter().filter(|l| l.arm).map(|l| l.points).collect()
}

/// Nearest an added point may come to the eye, along the view (world units; the first-person
/// models are cut by a near plane at 5 inside the 4:3 picture, 0.5 beside it).
pub const MIN_DEPTH: f32 = 1.0;

/// How the first-person models are drawn: the renderer's projection of their list (world to
/// clip space, column-major, world Y flipped as the renderer's vertices) and where the 4:3
/// picture the game draws them in lies across the view (normalized x, from left to right).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub projection: [[f32; 4]; 4],
    pub picture_x: [f32; 2],
}

/// Margin around the 4:3 picture (normalized device units) that the added shapes keep out of,
/// for their outline.
pub const PICTURE_MARGIN: f32 = 0.03;

/// The renderer's projections of the last view drawn: the first-person list's and the
/// bSpecialDelayFov list's, and the 4:3 picture's normalized x range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picture {
    pub projections: [[[f32; 4]; 4]; 2],
    pub picture_x: [f32; 2],
}

thread_local! {
    /// View of the first-person model being posed (`set_view`).
    static VIEW: std::cell::Cell<Option<View>> = const { std::cell::Cell::new(None) };
    /// The last picture drawn by each view of the screen (`set_picture`).
    static PICTURE: std::cell::Cell<[Option<Picture>; VIEWS]> = const { std::cell::Cell::new([None; VIEWS]) };
    /// The view of the screen being posed and drawn (`set_screen_view`).
    static SCREEN_VIEW: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Views of a split screen.
const VIEWS: usize = 4;

/// The view of the screen (0 alone, the split screen's slot) whose models are posed and drawn
/// next: each keeps its own picture.
pub fn set_screen_view(slot: usize) {
    SCREEN_VIEW.with(|v| v.set(slot.min(VIEWS - 1)));
}

/// The renderer drew a view: its first-person projections and 4:3 picture, kept for the next poses.
pub fn set_picture(picture: Picture) {
    let slot = SCREEN_VIEW.with(|v| v.get());
    PICTURE.with(|c| {
        let mut all = c.get();
        all[slot] = Some(picture);
        c.set(all);
    });
}

/// The picture given by `set_picture` for the current view of the screen.
pub fn picture() -> Option<Picture> {
    let slot = SCREEN_VIEW.with(|v| v.get());
    PICTURE.with(|c| c.get()[slot])
}

/// The view of the first-person model posed next (None: unknown, before a view was drawn or
/// without a player: the added shapes stay folded onto their cuts, `fold`).
pub fn set_view(view: Option<View>) {
    VIEW.with(|e| e.set(view));
}

/// The view given by `set_view`.
pub fn view() -> Option<View> {
    VIEW.with(|e| e.get())
}

thread_local! {
    /// Length of the prolongation of the model posed next (`set_shown_length`).
    static SHOWN: std::cell::Cell<f32> = const { std::cell::Cell::new(SHOWN_LENGTH) };
}

/// The length the prolongation of the first-person model posed next is drawn with on a view
/// alone (`SHOWN_LENGTH`, or 0 on the frames a model keeps folded: character::FOLDED_ARM_FRAMES).
pub fn set_shown_length(length: f32) {
    SHOWN.with(|s| s.set(length));
}

/// The length given by `set_shown_length`.
pub fn shown_length() -> f32 {
    SHOWN.with(|s| s.get())
}

/// Nearest an added point may come to the eye inside the 4:3 picture of a wider view, where the
/// first-person models are cut by the usual near plane (5) rather than the eye's.
pub const MIN_DEPTH_IN_PICTURE: f32 = 5.5;

/// Extended points brought back towards their cut so that none comes nearer the eye than
/// `min_depth`, nor than `MIN_DEPTH_IN_PICTURE` inside the 4:3 picture the game draws the
/// first-person models in (with `PICTURE_MARGIN`), where nearer points would be cut open by the
/// near plane. A view that is that picture alone (a 4:3 screen) keeps every extension folded onto
/// its cut: all it shows is the original's picture, which shows nothing past the cut. Each point
/// stops where the straight way from its cut first breaks the rule; a cut that breaks it keeps
/// its extension folded onto it.
pub fn keep_outside_picture(positions: &mut [[f32; 3]], first: usize, from: &[u16], view: &View, min_depth: f32) {
    let m = &view.projection;
    let [x0, x1] = view.picture_x;
    if x0 <= -1.0 && x1 >= 1.0 {
        fold(positions, first, from);
        return;
    }
    let allowed = |q: [f32; 3]| {
        let v = [q[0], -q[1], q[2], 1.0];
        let c = |i: usize| (0..4).map(|j| m[j][i] * v[j]).sum::<f32>();
        let w = c(3);
        if w < min_depth {
            return false;
        }
        let (x, y) = (c(0) / w, c(1) / w);
        w >= MIN_DEPTH_IN_PICTURE || x < x0 - PICTURE_MARGIN || x > x1 + PICTURE_MARGIN || y.abs() > 1.0 + PICTURE_MARGIN
    };
    const STEPS: usize = 64;
    for (k, &c) in from.iter().enumerate() {
        let (Some(&cut), Some(&p)) = (positions.get(c as usize), positions.get(first + k)) else { continue };
        let mut t = 0.0;
        for i in 1..=STEPS {
            let u = i as f32 / STEPS as f32;
            if !allowed(add(cut, scale(sub(p, cut), u))) {
                break;
            }
            t = u;
        }
        if t < 1.0 {
            positions[first + k] = add(cut, scale(sub(p, cut), t));
        }
    }
}

/// Added points (`past`: each one's distance past its cut, as built) farther than `length` from
/// their cut brought onto the point at `length` along the same way.
pub fn shorten(positions: &mut [[f32; 3]], first: usize, from: &[u16], past: &[f32], length: f32) {
    for (k, (&c, &s)) in from.iter().zip(past).enumerate() {
        if s <= length {
            continue;
        }
        if let (Some(&cut), true) = (positions.get(c as usize), first + k < positions.len()) {
            positions[first + k] = add(cut, scale(sub(positions[first + k], cut), length / s));
        }
    }
}

/// Every added point folded onto its cut (`from[k]`: the cut point of point `first + k`): the
/// model drawn as the game has it.
pub fn fold(positions: &mut [[f32; 3]], first: usize, from: &[u16]) {
    for (k, &c) in from.iter().enumerate() {
        if let Some(&cut) = positions.get(c as usize) {
            if let Some(p) = positions.get_mut(first + k) {
                *p = cut;
            }
        }
    }
}

/// Texture coordinates at the start and the end of segment `r` past the cut (segments start
/// one band apart; `fraction` is this one's length in bands, 1 except for the last), for a band
/// whose cut row is `cut` and whose row before is `before`.
fn segment_uv(mode: TextureMode, cut: [f32; 2], before: [f32; 2], r: usize, fraction: f32) -> ([f32; 2], [f32; 2]) {
    // t = 0: the cut row; t = 1: the row one band before it.
    let lerp = |t: f32| [cut[0] + (before[0] - cut[0]) * t, cut[1] + (before[1] - cut[1]) * t];
    match mode {
        TextureMode::Stretch => (cut, cut),
        // The band again, from the row before to the cut row.
        TextureMode::Repeat => (lerp(1.0), lerp(1.0 - fraction)),
        // Back from the cut row to the row before, then forward again.
        TextureMode::Mirror if r % 2 == 0 => (lerp(0.0), lerp(fraction)),
        TextureMode::Mirror => (lerp(1.0), lerp(1.0 - fraction)),
    }
}

fn extend_loop(mesh: &mut SkeletalMesh, l: &Loop, settings: Settings, from: &mut Vec<u16>, past: &mut Vec<f32>) {
    let n = l.points.len();
    let band = l.band.max(0.5);
    // Ring positions past the cut: one per band, the last at the length.
    let mut rings = Vec::new();
    let mut s = 0.0;
    while s + band < settings.length - 1e-3 {
        s += band;
        rings.push(s);
    }
    if settings.length > 1e-3 {
        rings.push(settings.length);
    }
    if rings.is_empty() || mesh.points.len() + n * rings.len() > u16::MAX as usize || mesh.wedges.len() + 4 * n * rings.len() > u16::MAX as usize {
        return;
    }
    let point_of = |mesh: &SkeletalMesh, w: u16| mesh.wedges[w as usize].point;
    // For each boundary edge (a, b) of face f: the wedges of a and b in f, and their UVs one band
    // before the cut (the face's third wedge when it lies inside, else the cut's own row).
    struct Edge {
        a: usize,
        b: usize,
        uv_a: [f32; 2],
        uv_b: [f32; 2],
        before_a: [f32; 2],
        before_b: [f32; 2],
        material: u16,
    }
    let mut edges = Vec::new();
    for i in 0..n {
        let (pa, pb) = (l.points[i], l.points[(i + 1) % n]);
        let f = &mesh.faces[l.faces[i]];
        let wa = f.wedges.iter().copied().find(|&w| point_of(mesh, w) == pa).unwrap();
        let wb = f.wedges.iter().copied().find(|&w| point_of(mesh, w) == pb).unwrap();
        let uv_a = mesh.wedges[wa as usize].uv;
        let uv_b = mesh.wedges[wb as usize].uv;
        edges.push(Edge { a: i, b: (i + 1) % n, uv_a, uv_b, before_a: uv_a, before_b: uv_b, material: f.material });
    }
    // UV one band before the cut, per wedge: from a face holding this wedge, its texture gradient
    // along the direction (a face's UVs are linear over it).
    let gradient_before = |mesh: &SkeletalMesh, w: u16| -> Option<[f32; 2]> {
        let mut best: Option<([f32; 2], f32)> = None;
        for f in &mesh.faces {
            if !f.wedges.contains(&w) {
                continue;
            }
            let [w0, w1, w2] = f.wedges;
            let q = [w0, w1, w2].map(|x| mesh.points[mesh.wedges[x as usize].point as usize]);
            let t = [w0, w1, w2].map(|x| mesh.wedges[x as usize].uv);
            // Solve the UV gradient in the face's plane.
            let e1 = sub(q[1], q[0]);
            let e2 = sub(q[2], q[0]);
            let (a, b, c) = (dot(e1, e1), dot(e1, e2), dot(e2, e2));
            let det = a * c - b * b;
            if det.abs() < 1e-9 {
                continue;
            }
            let du = [t[1][0] - t[0][0], t[2][0] - t[0][0]];
            let dv = [t[1][1] - t[0][1], t[2][1] - t[0][1]];
            // Gradient g such that g.e1 = d1, g.e2 = d2, g in span(e1, e2).
            let solve = |d: [f32; 2]| {
                let x = (d[0] * c - d[1] * b) / det;
                let y = (d[1] * a - d[0] * b) / det;
                add(scale(e1, x), scale(e2, y))
            };
            let (gu, gv) = (solve(du), solve(dv));
            // How well this face follows the direction (a face across the band, not along the cut).
            let fn_ = unit(cross(e1, e2));
            let along = 1.0 - dot(fn_, l.direction).abs();
            let back = scale(l.direction, -band);
            let uv = mesh.wedges[w as usize].uv;
            let before = [uv[0] + dot(gu, back), uv[1] + dot(gv, back)];
            if best.is_none_or(|(_, s)| along > s) {
                best = Some((before, along));
            }
        }
        best.map(|(b, _)| b)
    };
    for i in 0..n {
        let f = &mesh.faces[l.faces[i]];
        let (pa, pb) = (l.points[edges[i].a], l.points[edges[i].b]);
        let wa = f.wedges.iter().copied().find(|&w| point_of(mesh, w) == pa).unwrap();
        let wb = f.wedges.iter().copied().find(|&w| point_of(mesh, w) == pb).unwrap();
        if let Some(b) = gradient_before(mesh, wa) {
            edges[i].before_a = b;
        }
        if let Some(b) = gradient_before(mesh, wb) {
            edges[i].before_b = b;
        }
    }
    // New points: one per loop point and ring, with the loop point's weights.
    let first_new = mesh.points.len();
    for &s in &rings {
        for &p in &l.points {
            let q = add(mesh.points[p as usize], scale(l.direction, s));
            mesh.points.push(q);
            let inf = mesh.influences.get(p as usize).cloned().unwrap_or_default();
            mesh.influences.push(inf);
            from.push(p);
            past.push(s);
        }
    }
    let ring_point = |r: usize, k: usize| -> u16 {
        if r == 0 { l.points[k] } else { (first_new + (r - 1) * n + k) as u16 }
    };
    let positions: Vec<f32> = std::iter::once(0.0).chain(rings.iter().copied()).collect();
    for e in &edges {
        for r in 0..rings.len() {
            let fraction = ((positions[r + 1] - positions[r]) / band).clamp(0.0, 1.0);
            let (ua0, ua1) = segment_uv(settings.mode, e.uv_a, e.before_a, r, fraction);
            let (ub0, ub1) = segment_uv(settings.mode, e.uv_b, e.before_b, r, fraction);
            let wedge = |mesh: &mut SkeletalMesh, point: u16, uv: [f32; 2]| -> u16 {
                mesh.wedges.push(Wedge { point, uv });
                (mesh.wedges.len() - 1) as u16
            };
            let a0 = wedge(mesh, ring_point(r, e.a), ua0);
            let b0 = wedge(mesh, ring_point(r, e.b), ub0);
            let a1 = wedge(mesh, ring_point(r + 1, e.a), ua1);
            let b1 = wedge(mesh, ring_point(r + 1, e.b), ub1);
            // The face holds a -> b; the new quad holds b -> a.
            mesh.faces.push(Face { wedges: [b0, a0, a1], material: e.material });
            mesh.faces.push(Face { wedges: [b0, a1, b1], material: e.material });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An open tube along +y (8 sides, 3 rings), its far end (y = 20) a cut held by bone 1
    /// ("FPS_bras"), the hand bone 2 ("FPS_main01") at y = 0; the near end (y = 0) held by the
    /// hand.
    fn tube() -> SkeletalMesh {
        let sides = 8;
        let mut points = Vec::new();
        let mut influences = Vec::new();
        let mut wedges = Vec::new();
        for ring in 0..3 {
            for k in 0..sides {
                let a = k as f32 / sides as f32 * std::f32::consts::TAU;
                points.push([a.cos() * 3.0, ring as f32 * 10.0, a.sin() * 3.0]);
                influences.push(vec![(if ring == 0 { 2u16 } else { 1u16 }, 1.0)]);
                wedges.push(Wedge { point: (ring * sides + k) as u16, uv: [k as f32 / sides as f32, ring as f32 * 0.25] });
            }
        }
        let mut faces = Vec::new();
        for ring in 0..2 {
            for k in 0..sides {
                let i = |r: usize, k: usize| (r * sides + k % sides) as u16;
                faces.push(Face { wedges: [i(ring, k), i(ring + 1, k), i(ring + 1, k + 1)], material: 0 });
                faces.push(Face { wedges: [i(ring, k), i(ring + 1, k + 1), i(ring, k + 1)], material: 0 });
            }
        }
        let bone = |p: [f32; 3]| crate::skeletal::Bone { name: 0, flags: 0, orientation: [0.0, 0.0, 0.0, 1.0], position: p, parent: 0 };
        SkeletalMesh {
            version: 0, legacy_vertices: Vec::new(), legacy_triangles: Vec::new(), textures: vec![0], scale: [1.0; 3], origin: [0.0; 3], rot_origin: [0; 3],
            faces, wedges, materials: vec![(0, 0)], points, bones: vec![bone([0.0; 3]), bone([0.0, 20.0, 0.0]), bone([0.0, 0.0, 0.0])], animation: 0, influences,
        }
    }

    fn names(b: usize) -> String {
        ["Root", "FPS_bras", "FPS_main01"][b].to_string()
    }

    #[test]
    fn the_cut_away_from_the_hand_is_found_and_prolonged() {
        let mut mesh = tube();
        let ls = loops(&mesh, &names);
        assert_eq!(ls.len(), 2);
        let cut: Vec<&Loop> = ls.iter().filter(|l| l.arm).collect();
        assert_eq!(cut.len(), 1, "{ls:?}");
        assert!((cut[0].centre[1] - 20.0).abs() < 1e-4 && cut[0].direction[1] > 0.99 && (cut[0].band - 10.0).abs() < 1e-3);
        let (points, faces) = (mesh.points.len(), mesh.faces.len());
        let (n, from, _) = extend(&mut mesh, &names, Settings { length: 25.0, mode: TextureMode::Repeat });
        assert_eq!(n, 1);
        assert_eq!(from.len(), 24);
        assert!(from.iter().all(|&p| (mesh.points[p as usize][1] - 20.0).abs() < 1e-4));
        // The open end is now the last ring, at 20 + 25.
        let ends = arm_cuts(&mesh, &names);
        assert_eq!(ends.len(), 1);
        assert!(ends[0].iter().all(|&p| (mesh.points[p as usize][1] - 45.0).abs() < 1e-4), "{ends:?}");
        // Folded: every added point back on its cut.
        let mut posed = mesh.points.clone();
        fold(&mut posed, points, &from);
        assert!(posed[points..].iter().all(|p| (p[1] - 20.0).abs() < 1e-4));
        // Rings at 10, 20, 25 past the cut: 3 × 8 points, 3 × 16 faces, with the cut's weights.
        assert_eq!(mesh.points.len(), points + 24);
        assert_eq!(mesh.faces.len(), faces + 48);
        assert!(mesh.points[points..].iter().all(|p| [30.0, 40.0, 45.0].iter().any(|y| (p[1] - y).abs() < 1e-4)));
        assert!(mesh.influences[points..].iter().all(|i| i == &vec![(1u16, 1.0)]));
        // Now only the far end and the hand's end are open, and the faces keep one orientation:
        // each inner edge is used once in each direction.
        let after = loops(&mesh, &names);
        assert_eq!(after.len(), 2);
        assert!(after.iter().any(|l| (l.centre[1] - 45.0).abs() < 1e-3));
        let mut directed = std::collections::HashSet::new();
        for f in &mesh.faces {
            let p = f.wedges.map(|w| mesh.wedges[w as usize].point);
            for k in 0..3 {
                assert!(directed.insert((p[k], p[(k + 1) % 3])), "edge used twice in one direction");
            }
        }
        // Repeat: each full segment goes from the row one band before the cut (v = 0.25) to the
        // cut row (v = 0.5); the last half segment ends half way.
        let v_at = |y: f32| -> Vec<f32> {
            mesh.wedges[mesh.wedges.len() - 8 * 3 * 4..].iter().filter(|w| (mesh.points[w.point as usize][1] - y).abs() < 1e-4).map(|w| w.uv[1]).collect()
        };
        let near = |vs: Vec<f32>, wanted: &[f32]| vs.iter().all(|v| wanted.iter().any(|w| (v - w).abs() < 1e-4));
        assert!(near(v_at(20.0), &[0.25]));
        assert!(near(v_at(30.0), &[0.5, 0.25]));
        assert!(near(v_at(45.0), &[0.375]));
    }

    #[test]
    fn mirror_and_stretch_have_no_jump() {
        for mode in [TextureMode::Mirror, TextureMode::Stretch] {
            let mut mesh = tube();
            let before = mesh.wedges.len();
            extend(&mut mesh, &names, Settings { length: 30.0, mode });
            // Every new wedge at a ring has the same v as the others at that ring.
            for y in [20.0f32, 30.0, 40.0, 50.0] {
                let vs: Vec<f32> = mesh.wedges[before..].iter().filter(|w| (mesh.points[w.point as usize][1] - y).abs() < 1e-4).map(|w| w.uv[1]).collect();
                assert!(vs.iter().all(|v| (v - vs[0]).abs() < 1e-4), "{mode:?} at {y}: {vs:?}");
                let wanted = match (mode, y as i32) {
                    (TextureMode::Stretch, _) => 0.5,
                    (_, 20) | (_, 40) => 0.5,
                    _ => 0.25,
                };
                assert!((vs[0] - wanted).abs() < 1e-4, "{mode:?} at {y}: {vs:?}");
            }
        }
    }

    /// A view looking along +z (w = z), its 4:3 picture the middle half of the width.
    fn view(picture_x: [f32; 2]) -> View {
        let mut projection = [[0.0f32; 4]; 4];
        projection[0][0] = 1.0;
        projection[1][1] = 1.0;
        projection[2][3] = 1.0;
        View { projection, picture_x }
    }

    #[test]
    fn added_shapes_stay_outside_the_4_3_picture() {
        // Point 0 a cut at depth 10 in the picture's middle; 1 and 2 continue it.
        let cut = [0.0, 0.0, 10.0];
        let from = [0u16, 0];
        // Towards the eye inside the picture: stopped near MIN_DEPTH_IN_PICTURE.
        let mut posed = [cut, [0.0, 0.0, 2.0], [0.0, 0.0, 20.0]];
        keep_outside_picture(&mut posed, 1, &from, &view([-0.5, 0.5]), MIN_DEPTH);
        assert!(posed[1][2] >= MIN_DEPTH_IN_PICTURE && posed[1][2] < MIN_DEPTH_IN_PICTURE + 0.2, "{posed:?}");
        // Away from the eye: kept whole.
        assert_eq!(posed[2], [0.0, 0.0, 20.0]);
        // Out to the side of the picture, near the eye: kept whole.
        let side = [3.0, 0.0, 3.0];
        let mut posed = [[3.0, 0.0, 4.0], side, side];
        keep_outside_picture(&mut posed, 1, &from, &view([-0.5, 0.5]), MIN_DEPTH);
        assert_eq!(posed[1], side);
        // A 4:3 view, the picture alone: everything folded onto its cut.
        let mut posed = [cut, [3.0, 0.0, 3.0], [0.0, 0.0, 20.0]];
        keep_outside_picture(&mut posed, 1, &from, &view([-1.0, 1.0]), MIN_DEPTH);
        assert!(posed[1..].iter().all(|p| *p == cut));
    }
}
