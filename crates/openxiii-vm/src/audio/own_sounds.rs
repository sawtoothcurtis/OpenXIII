//! Network co-op: which sounds are a player's own, heard by that player alone (output only:
//! `HxAudio::note_own_sound`). What a player hears as feedback of their own screen: picking
//! something up (from the ground or from a body), healing, the item in their hand (medkit,
//! lockpick, key, microphone...), a scope's zoom, a surveillance camera they look through. The
//! other sounds of a player (shots, steps, reloads, shouts) stay in the world for the other one,
//! from where that player is.

use crate::canvas::AudioCall;
use crate::value::{ObjId, Value};
use crate::Vm;

/// Script functions whose PlaySound on the pawn is its player's feedback: XIIIPlayerPawn.Heal and
/// HandlePickup, and the Transfer of the weapons, ammunition, armours, items and documents taken
/// from a body.
const FEEDBACK: [&str; 3] = ["Heal", "HandlePickup", "Transfer"];

impl Vm {
    /// The player (rank) whose own sound `call` is; None: everyone's.
    pub(crate) fn own_sound_of(&self, call: &AudioCall) -> Option<usize> {
        let AudioCall::Play { actor: Some(actor), rolloff, sound, .. } = call else { return None };
        let pawn_of = |o: ObjId| self.propr(o, "Owner").as_object().unwrap_or(o);
        // An item in hand: its holder's, whoever its Instigator is (the pawn the script plays it
        // on; a second player's item may have the first player's pawn there).
        let item = rolloff.filter(|&r| r != *actor && self.is_a(r, "Powerups")).and_then(|r| {
            let holder = self.propr(r, "Owner").as_object()?;
            self.coop.players.iter().position(|&pc| self.propr(pc, "Pawn").as_object() == Some(holder))
        });
        if item.is_some() {
            return item;
        }
        let rank = self.coop.players.iter().position(|&pc| {
            let pawn = self.propr(pc, "Pawn").as_object();
            // The grapple plays its sounds on itself: its holder is its owner.
            *actor == pc || pawn == Some(*actor) || pawn.is_some() && self.is_a(*actor, "Powerups") && pawn == Some(pawn_of(*actor))
        })?;
        let is = |o: ObjId, prop: &str| matches!(self.prop(o, prop), Value::Asset(p) if p.eq_ignore_ascii_case(sound));
        let own = if self.is_a(*actor, "Powerups") {
            // The grapple: taking it in hand; its shot and its reel are heard by everyone.
            is(*actor, "hSelectItemSound")
        } else if let Some(source) = rolloff.filter(|&r| r != *actor) {
            is(source, "hZoomSound")
        } else {
            let pc = self.coop.players[rank];
            self.own_sound_caller() || is(pc, "hCamViewBeginUseSound") || is(pc, "hCamViewInUseSound")
        };
        own.then_some(rank)
    }

    /// The script function playing the sound gives its player feedback (natives skipped), or the
    /// directional microphone plays what it hears.
    fn own_sound_caller(&self) -> bool {
        if self.own_pickup_notice {
            return true;
        }
        let native = |f: usize| self.functions[f].native != 0 || self.functions[f].flags & openxiii_script::objects::func::NATIVE != 0;
        self.stack.iter().rev().find(|&&f| !native(f)).is_some_and(|&f| {
            let f = &self.functions[f];
            FEEDBACK.iter().any(|n| f.name.eq_ignore_ascii_case(n)) || self.classes[f.owner].name.eq_ignore_ascii_case("Micro")
        })
    }
}

