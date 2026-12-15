//! Lockstep co-op: the HUD's objectives (HudObjectifMessage) shown in the language of this
//! machine's copy of the game, while the game runs them in the session's language.
//!
//! An objective types its text out (DrawHudCartoonSFXMsg: 50 characters a second, the spaces
//! where its lines break left out), draws the next objective only once its text is all typed, and
//! a message that is never drawn is never removed: the length of the text and its lines time the
//! game. So the script lays out, types and times the session's text on both machines alike, and
//! only the drawing changes: the canvas natives measure the session's text without drawing it, and
//! draw this machine's text instead, laid out as ProcessMessage lays out a text (same box width),
//! typed out to the same fraction of its length, its box as tall as its lines, and the objectives
//! below it moved by the lines it adds.

use std::collections::HashMap;

use crate::value::{ObjId, Value};
use crate::Vm;

/// The objectives being drawn and their texts in this machine's language.
#[derive(Debug, Default)]
pub(crate) struct ObjectiveTexts {
    /// By message: the session's text it was given and this machine's for it.
    local: HashMap<ObjId, (String, String)>,
    /// By message: its layout in this machine's language (`Layout`).
    layouts: HashMap<ObjId, Layout>,
    /// By message: its drawing's offset in Y (the lines added by the objectives above it), from
    /// the last frame that drew it.
    offs: HashMap<ObjId, f32>,
    /// The calls being made (innermost last): an objective's ProcessMessage or
    /// DrawHudCartoonSFXMsg, and its drawing when it has a text of this machine's.
    calls: Vec<(ObjId, crate::types::FuncId, Option<Drawing>)>,
    /// This machine's own text being drawn: the canvas natives draw as they are.
    raw: bool,
}

/// An objective's layout in this machine's language, for one canvas and one session layout.
#[derive(Debug, Clone)]
struct Layout {
    clip: (f32, f32),
    session: String,
    lines: Vec<String>,
}

/// An objective's DrawHudCartoonSFXMsg being made.
#[derive(Debug, Clone)]
struct Drawing {
    session_lines: Vec<String>,
    lines: Vec<String>,
    /// The session's lines given to DrawText so far, and their characters.
    line: usize,
    typed: usize,
    off: f32,
    yl: f32,
}

fn chars(s: &str) -> usize {
    s.chars().count()
}

fn prefix(s: &str, n: usize) -> &str {
    s.char_indices().nth(n).map_or(s, |(i, _)| &s[..i])
}

impl Vm {
    fn objective_texts(&mut self) -> Option<&mut ObjectiveTexts> {
        self.lockstep.as_mut().map(|l| &mut l.objectives)
    }

    /// An objective's ProcessMessage or DrawHudCartoonSFXMsg is being made: the texts given to the
    /// canvas then are the session's (`lockstep_local_text` maps none).
    pub(crate) fn lockstep_objective_in_call(&self) -> bool {
        self.lockstep.as_ref().is_some_and(|l| !l.objectives.calls.is_empty() && !l.objectives.raw)
    }

    /// Lockstep co-op, HudObjectifMessage's ProcessMessage and DrawHudCartoonSFXMsg: made in the
    /// session's language (see the module). Ok: the call made; Err: not such a call.
    pub(crate) fn lockstep_objective_call(&mut self, f: crate::types::FuncId, this: ObjId, args: crate::call_hooks::Arguments) -> Result<crate::call_hooks::CallResult, crate::call_hooks::Arguments> {
        let name = &self.functions[f].name;
        let process = name.eq_ignore_ascii_case("ProcessMessage");
        if !(process || name.eq_ignore_ascii_case("DrawHudCartoonSFXMsg")) || self.lockstep.is_none() || !self.is_a(this, "HudObjectifMessage") {
            return Err(args);
        }
        let entered = self.lockstep.as_ref().and_then(|l| l.objectives.calls.last()).is_some_and(|&(o, g, _)| o == this && g == f);
        if entered {
            return Err(args);
        }
        let canvas = args.first().and_then(|a| a.as_ref()).and_then(Value::as_object);
        let drawing = if process {
            // The text as given (SetUpLocalizedMessage), before ProcessMessage cuts it into lines.
            let given = self.objective_field(this, 9).map(|v| v.as_name().to_string()).unwrap_or_default();
            // (Asked as outside the calls: the next objective is laid out within the drawing of
            // the one before it.)
            let raw = self.objective_texts().map(|o| std::mem::replace(&mut o.raw, true));
            let local = self.lockstep_local_text(&given);
            if let (Some(o), Some(raw)) = (self.objective_texts(), raw) {
                o.raw = raw;
            }
            let live: Vec<ObjId> = self.lockstep.as_ref().map(|l| l.objectives.offs.keys().chain(l.objectives.local.keys()).copied().collect()).unwrap_or_default();
            let gone: Vec<ObjId> = live.into_iter().filter(|&m| self.objects.get(m).is_none_or(|x| x.is_none())).collect();
            if let Some(o) = self.objective_texts() {
                for m in gone {
                    o.offs.remove(&m);
                    o.local.remove(&m);
                    o.layouts.remove(&m);
                }
                match local {
                    Some(local) => {
                        o.local.insert(this, (given, local));
                    }
                    None => {
                        o.local.remove(&this);
                    }
                }
                o.layouts.remove(&this);
            }
            None
        } else {
            canvas.and_then(|c| self.objective_drawing(this, c))
        };
        if let Some(o) = self.objective_texts() {
            o.calls.push((this, f, drawing));
        }
        let r = self.call(f, this, args);
        if let Some(o) = self.objective_texts() {
            o.calls.pop();
        }
        Ok(r)
    }

    /// MyMessage's field `i` (HUDLocalizedMessage: Message, Switch, RelatedPRI, OptionalObject,
    /// EndOfLife, StartOfLife, LifeTime, bDrawing, numLines, StringMessage, DrawColor, bCenter,
    /// fXSize).
    fn objective_field(&self, msg: ObjId, i: usize) -> Option<Value> {
        let Value::Struct(_, fields) = self.prop(msg, "MyMessage") else { return None };
        fields.get(i).cloned()
    }

    /// The objective `msg`'s layout in this machine's language on canvas `c`: (the session's
    /// lines, this machine's lines). None: it has no text of this machine's, or is not laid out.
    fn objective_layout(&mut self, msg: ObjId, c: ObjId) -> Option<(Vec<String>, Vec<String>)> {
        let (session_given, local) = self.lockstep.as_ref()?.objectives.local.get(&msg)?.clone();
        let lines = self.objective_field(msg, 8)?.as_int();
        let session = self.objective_field(msg, 9)?.as_name().to_string();
        if lines <= 0 || session_given.is_empty() {
            return None;
        }
        let clip = (self.cf(c, "ClipX"), self.cf(c, "ClipY"));
        let session_lines: Vec<String> = session.split("#N").map(str::to_string).collect();
        if let Some(l) = self.lockstep.as_ref()?.objectives.layouts.get(&msg).filter(|l| l.clip == clip && l.session == session) {
            return Some((session_lines, l.lines.clone()));
        }
        let width = self.objective_field(msg, 12)?.as_float();
        let laid = self.objective_wrap(c, &local, width);
        self.objective_texts()?.layouts.insert(msg, Layout { clip, session, lines: laid.clone() });
        Some((session_lines, laid))
    }

    /// HudObjectifMessage.ProcessMessage's cutting of `text` into lines on canvas `c` (the
    /// message's font), for a box `width` wide: a line breaks before the word that reaches the
    /// width (or adds nothing to it).
    fn objective_wrap(&mut self, c: ObjId, text: &str, width: f32) -> Vec<String> {
        let mut out = String::new();
        let mut current = String::new();
        let mut sub = text.to_string();
        let mut xt = 0.0f32;
        let mut not_first = false;
        while let Some(i) = sub.find(' ') {
            let left = sub[..i].to_string();
            current.push_str(&left);
            let xt2 = self.objective_measure(c, &current).0;
            if xt2 >= width || xt2 == xt {
                out = format!("{out}#N{left}");
                current = format!("{left} ");
            } else {
                out = if not_first { format!("{out} {left}") } else { left };
                current.push(' ');
            }
            not_first = true;
            xt = xt2;
            sub = sub[i + 1..].to_string();
        }
        current.push_str(&sub);
        let xt2 = self.objective_measure(c, &current).0;
        if xt2 >= width || xt == xt2 {
            out = format!("{out}#N{sub}");
        } else {
            out = if not_first { format!("{out} {sub}") } else { sub };
        }
        out.split("#N").map(str::to_string).collect()
    }

    /// Canvas.StrLen of `text` with the canvas's font.
    fn objective_measure(&mut self, c: ObjId, text: &str) -> (f32, f32) {
        let (sx, sy) = (self.cf(c, "CurX"), self.cf(c, "CurY"));
        self.set_cf(c, "CurX", 0.0);
        self.set_cf(c, "CurY", 0.0);
        let font = self.canvas_font(c);
        let (xl, yl) = self.wrapped_print(c, false, font.as_deref(), false, &crate::canvas::ansi(text));
        self.set_cf(c, "CurY", sy);
        self.set_cf(c, "CurX", sx);
        (xl as f32, yl as f32)
    }

    /// The drawing of objective `msg` about to be made on canvas `c`, when it has a text of this
    /// machine's: its lines and its offset in Y. DrawHudCartoonSFXMsg places the first objective
    /// above the middle of the screen by the next one's lines (YP = ClipY / 2 + 80 - its lines),
    /// and each other one under the one before it (its YP + its lines + 12 + 8).
    fn objective_drawing(&mut self, msg: ObjId, c: ObjId) -> Option<Drawing> {
        let yl = self.propr(msg, "YL").as_float();
        let added = |vm: &mut Vm, m: ObjId| -> f32 {
            match vm.objective_layout(m, c) {
                Some((s, l)) => (l.len() as f32 - s.len() as f32) * vm.propr(m, "YL").as_float(),
                None => 0.0,
            }
        };
        let prev = self.propr(msg, "PrevHudMsg").as_object();
        let off = match prev {
            None => match self.propr(msg, "NextHudMsg").as_object() {
                // (Its lines read with this objective's YL, as the script does.)
                Some(next) => -self.objective_layout(next, c).map_or(0.0, |(s, l)| (l.len() as f32 - s.len() as f32) * yl),
                None => 0.0,
            },
            Some(p) => {
                let before = self.lockstep.as_ref().and_then(|l| l.objectives.offs.get(&p).copied()).unwrap_or(0.0);
                before + added(self, p)
            }
        };
        if let Some(o) = self.objective_texts() {
            o.offs.insert(msg, off);
        }
        let (session_lines, lines) = self.objective_layout(msg, c)?;
        Some(Drawing { session_lines, lines, line: 0, typed: 0, off, yl })
    }

    /// Canvas.DrawText while an objective with a text of this machine's is drawn: true, the
    /// session's text is measured and not drawn; at its last line typed so far, this machine's
    /// text is drawn, typed out to the same fraction of its length. False: drawn as it is.
    pub(crate) fn lockstep_objective_text(&mut self, c: ObjId, text: &str) -> bool {
        let Some(o) = self.lockstep.as_mut().map(|l| &mut l.objectives) else { return false };
        if o.raw {
            return false;
        }
        let Some((msg, _, Some(d))) = o.calls.last_mut() else { return false };
        let msg = *msg;
        let Some(line) = d.session_lines.get(d.line) else { return true };
        let n = chars(text);
        let last = n < chars(line) || d.line + 1 >= d.session_lines.len();
        d.typed += n;
        d.line += 1;
        if !last {
            return true;
        }
        let d = d.clone();
        let total: usize = d.session_lines.iter().map(|s| chars(s)).sum();
        let local_total: usize = d.lines.iter().map(|s| chars(s)).sum();
        let mut left = if d.typed >= total { local_total } else { d.typed * local_total / total.max(1) };
        let clip_x = self.cf(c, "ClipX");
        let width = self.objective_field(msg, 12).map_or(0.0, |v| v.as_float());
        let strike = self.objective_field(msg, 1).is_some_and(|v| v.as_int() == 1);
        let yp = self.propr(msg, "YP").as_float();
        let xp = (clip_x - width) / 2.0 - 4.0;
        let saved = (self.cf(c, "CurX"), self.cf(c, "CurY"), self.cf(c, "CurYL"));
        if let Some(o) = self.objective_texts() {
            o.raw = true;
        }
        for (k, full) in d.lines.iter().enumerate() {
            let shown = prefix(full, left);
            let (xt, yt) = self.objective_measure(c, full);
            let x = xp + (width + 8.0 - xt) / 2.0 + 2.0;
            let y = yp + 4.0 + k as f32 * yt + d.off;
            if !shown.is_empty() {
                self.objective_canvas_call(c, "DrawText", vec![Some(Value::Str(shown.to_string()))], x, y);
                if strike {
                    let (sxt, _) = self.objective_measure(c, shown);
                    let white = self.propr(msg, "WhiteTex").clone();
                    self.objective_canvas_call(c, "DrawRect", vec![Some(white), Some(Value::Float(sxt)), Some(Value::Float(2.0))], x, y + yt * 0.52);
                }
            }
            if chars(full) > left {
                break;
            }
            left -= chars(full);
        }
        if let Some(o) = self.objective_texts() {
            o.raw = false;
        }
        self.set_cf(c, "CurX", saved.0);
        self.set_cf(c, "CurY", saved.1);
        self.set_cf(c, "CurYL", saved.2);
        true
    }

    /// The canvas function `name` called with `args` at (x, y).
    fn objective_canvas_call(&mut self, c: ObjId, name: &str, args: Vec<Option<Value>>, x: f32, y: f32) {
        self.set_cf(c, "CurX", x);
        self.set_cf(c, "CurY", y);
        if let Some(f) = self.find_function(c, name, false) {
            let _ = self.call(f, c, args);
        }
    }

    /// Canvas.DrawTile while an objective with a text of this machine's is drawn: (offset in Y,
    /// height to draw, drawn at all) for a tile `height` high. Its box is as tall as this
    /// machine's lines, the line through the session's text (a done objective) is not drawn
    /// (this machine's text gets its own), and all of it moves by the lines added above it.
    pub(crate) fn lockstep_objective_tile(&self, height: f32) -> (f32, f32, bool) {
        let Some(o) = self.lockstep.as_ref().map(|l| &l.objectives) else { return (0.0, height, true) };
        if o.raw {
            return (0.0, height, true);
        }
        let Some((_, _, Some(d))) = o.calls.last() else { return (0.0, height, true) };
        if height == 2.0 {
            return (d.off, height, false);
        }
        let ns = d.session_lines.len() as f32 * d.yl;
        let add = (d.lines.len() as f32 - d.session_lines.len() as f32) * d.yl;
        let boxed = (height - (ns + 8.0)).abs() < 0.01 || (height - (ns + 20.0)).abs() < 0.01;
        (d.off, if boxed { height + add } else { height }, true)
    }
}
