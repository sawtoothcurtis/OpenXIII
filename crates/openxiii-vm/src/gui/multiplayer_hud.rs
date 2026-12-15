//! Which kind of game a player's HUD belongs to, for the touch controls that only make sense in
//! multiplayer (the scoreboard and chat buttons of the Android build).
//!
//! Only the multiplayer GameInfos (XIIIMP) give a HUD of the XIIIMPHud family and a scoreboard
//! class (GameInfo.ScoreBoardType, spawned by PlayerController.ClientSetHUD as HUD.Scoring); the
//! team games (team deathmatch, capture the flag, sabotage, team duck hunt) give a XIIITeamHud.

use crate::value::ObjId;
use crate::Vm;

/// Not a multiplayer game (solo, co-op, menus, or no HUD yet).
pub const NOT_MULTIPLAYER: u8 = 0;
/// A multiplayer game where every player plays for themselves.
pub const MULTIPLAYER: u8 = 1;
/// A multiplayer game played in teams.
pub const MULTIPLAYER_TEAMS: u8 = 2;

impl Vm {
    /// The kind of game `pc`'s HUD (myHUD) shows: [`NOT_MULTIPLAYER`], [`MULTIPLAYER`] or
    /// [`MULTIPLAYER_TEAMS`].
    pub fn multiplayer_hud(&self, pc: ObjId) -> u8 {
        if self.objects.get(pc).is_none_or(|o| o.is_none()) {
            return NOT_MULTIPLAYER;
        }
        let Some(hud) = self.propr(pc, "myHUD").as_object().filter(|&h| self.objects.get(h).is_some_and(|o| o.is_some())) else {
            return NOT_MULTIPLAYER;
        };
        let scoring = self.propr(hud, "Scoring").as_object().is_some_and(|s| self.objects.get(s).is_some_and(|o| o.is_some()));
        if !scoring && !self.is_a(hud, "XIIIMPHud") {
            return NOT_MULTIPLAYER;
        }
        if self.is_a(hud, "XIIITeamHud") {
            MULTIPLAYER_TEAMS
        } else {
            MULTIPLAYER
        }
    }
}
