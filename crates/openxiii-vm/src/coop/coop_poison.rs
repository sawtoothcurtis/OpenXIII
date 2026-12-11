//! Local co-op and lockstep network co-op: an effect a boss puts on the player it hit stays with
//! that player (see coop.rs). The game's scripts know one player only:
//!
//! - Doctor Johansson's syringe (Prock03_GenEffects.XIIIPoisoned, PRock03): the whole game at
//!   0.4 of its speed (GameInfo.SetGameSpeed), the green waving picture (LevelInfo.SetPoisonEffect)
//!   and the weapon thrown away, on MapInfo's player whoever was hit. Here the player hit by the
//!   syringe's trace is the one who throws the weapon, whose view waves and who is slowed: their
//!   controller, pawn and weapons tick with 0.4 of the frame's time, what the dilated level gave
//!   them, for as long as before on the clock; the rest of the level keeps its speed.
//! - The vapour of the missiles in the Mangouste's fight (MissileVaporEmitter, SSH1): the script
//!   already slows the pawn it touched only, its picture goes to that player's view only, and
//!   that walking speed is not one the story imposes on every player (coop_cine.rs,
//!   coop_imposed_frame).

use crate::types::FuncId;
use crate::value::{ObjId, Value};
use crate::Vm;

/// Scripts whose poison picture is for the player in their variable PC.
const POISONERS: [&str; 2] = ["Prock03_GenEffects", "MissileVaporEmitter"];

/// A player slowed alone: controller, part of the level's time they live.
pub(crate) type Slowed = (ObjId, f32);

impl Vm {
    /// Part of the level's time player `pc` lives (1: not slowed alone).
    pub(crate) fn coop_player_speed(&self, pc: ObjId) -> f32 {
        self.coop.slowed.iter().find(|s| s.0 == pc).map_or(1.0, |s| s.1)
    }

    /// Frame time of actor `a`: a slowed player's for their controller, pawn, and what the pawn
    /// carries (weapons and their attachments); `dt` for everything else.
    pub(crate) fn coop_actor_dt(&self, a: ObjId, dt: f32) -> f32 {
        if self.coop.slowed.is_empty() {
            return dt;
        }
        if !["Controller", "Pawn", "Inventory", "InventoryAttachment"].iter().any(|c| self.is_a(a, c)) {
            return dt;
        }
        for &(pc, speed) in &self.coop.slowed {
            let pawn = if self.coop_object_alive(pc) { self.prop(pc, "Pawn").as_object() } else { None };
            let mut at = Some(a);
            for _ in 0..8 {
                let Some(o) = at.filter(|&o| self.coop_object_alive(o)) else { break };
                if o == pc || Some(o) == pawn {
                    return dt * speed;
                }
                at = self.prop(o, "Owner").as_object();
            }
        }
        dt
    }

    /// The player whose view alone gets the poison picture the running script asks for.
    pub(crate) fn coop_poison_view(&mut self) -> Option<ObjId> {
        if !self.coop.on || self.coop.players.len() < 2 {
            return None;
        }
        let script = self
            .this_stack
            .iter()
            .rev()
            .copied()
            .chain(self.state_code_obj)
            .find(|&o| self.coop_object_alive(o) && POISONERS.iter().any(|c| self.is_a(o, c)))?;
        let pc = self.prop(script, "PC").as_object().filter(|pc| self.coop.players.contains(pc))?;
        if self.is_a(script, POISONERS[1]) && !self.coop.vapours.contains(&(script, pc)) {
            self.coop.vapours.push((script, pc));
        }
        Some(pc)
    }

    /// A vapour holds player `pc`'s walking speed, which stays theirs (coop_imposed_frame).
    pub(crate) fn coop_vapour_on(&self, pc: ObjId) -> bool {
        self.coop.vapours.iter().any(|v| v.1 == pc)
    }

    /// Once per tick, after the walking speeds were looked at: the vapours that are gone.
    pub(crate) fn coop_vapours_over(&mut self) {
        if !self.coop.vapours.is_empty() {
            let mut list = std::mem::take(&mut self.coop.vapours);
            list.retain(|v| self.coop_object_alive(v.0) && !self.prop(v.0, "bDeleteMe").as_bool());
            self.coop.vapours = list;
        }
    }

    /// A call of the syringe's effect, or the game speed it sets: None, the call goes on.
    pub(crate) fn coop_poison_call(&mut self, f: FuncId, this: ObjId, args: &[Option<Value>]) -> Option<crate::Result<(Value, Vec<Option<Value>>)>> {
        if self.coop.players.len() < 2 {
            return None;
        }
        if self.functions[f].name.eq_ignore_ascii_case("SetGameSpeed") {
            let caller = self.this_stack.last().copied().filter(|&o| self.coop_object_alive(o) && self.is_a(o, POISONERS[0]))?;
            let pc = self.prop(caller, "PC").as_object().filter(|pc| self.coop.players.contains(pc))?;
            let speed = args.first()?.as_ref()?.as_float();
            self.coop.slowed.retain(|s| s.0 != pc);
            if speed < 1.0 {
                self.coop.slowed.push((pc, speed.max(0.1)));
            }
            return Some(Ok((Value::Void, vec![None; args.len()])));
        }
        // XIIIPoisoned.
        if self.coop.poison_busy || !self.is_a(this, POISONERS[0]) {
            return None;
        }
        // Another player still under the effect: it ends for them first (the script keeps one
        // player, one timer).
        if self.prop(this, "Timer2Rate").as_float() > 0.0 {
            self.set_prop(this, "Timer2Rate", Value::Float(0.0));
            let _ = self.call_named(this, "Timer2", vec![]);
        }
        if let Some((pc, pawn)) = self.coop_syringe_victim() {
            self.set_prop(this, "PC", Value::Object(Some(pc)));
            self.set_prop(this, "XIII", Value::Object(Some(pawn)));
            self.log.push(format!("Log: Co-op: the syringe hit {}", self.path_name(pc)));
        }
        self.coop.poison_busy = true;
        let r = self.call(f, this, args.to_vec());
        self.coop.poison_busy = false;
        // The end's timer counted in the slowed level's time; the level is not slowed any more.
        let speed = self.prop(this, "PC").as_object().map_or(1.0, |pc| self.coop_player_speed(pc));
        let rate = self.prop(this, "Timer2Rate").as_float();
        self.set_prop(this, "Timer2Rate", Value::Float(rate / speed));
        Some(r)
    }

    /// The player (controller, pawn) the syringe's trace, the caller's last one, has just hit.
    fn coop_syringe_victim(&self) -> Option<(ObjId, ObjId)> {
        let (tracer, hit) = self.coop.last_trace?;
        let pawn = hit.filter(|_| self.this_stack.last() == Some(&tracer)).filter(|&p| self.coop_object_alive(p) && self.is_a(p, "Pawn"))?;
        let pc = self.prop(pawn, "Controller").as_object().filter(|pc| self.coop.players.contains(pc))?;
        Some((pc, pawn))
    }
}
