//! Co-op campaign: the body of a player who died. It stays where it fell until the end of the
//! map and is searched as a dead enemy is in solo (XIIIPlayerController.SearchPawn: the same
//! gesture, the same prompt of XIIIPlayerInteraction, the same automatic pickup when the player
//! looks at it or walks over it), by every player. It gives back everything it carried in the
//! state of the death: each weapon with its clip, every ammunition in full (no cap of
//! Weapon.Transfer and Ammunition.Transfer, which give a human player one clip of a dead
//! enemy's weapon), grenades, medkits, the helmet and the vest with what protection is left.
//! What a player already carries in full stays on the body. The fists and the progression items
//! never stay there: they follow the player (coop_combat.rs coop_respawn). The body has no
//! collision (coop_combat.rs coop_body_untouched: it must not touch the map's triggers as a
//! player would): the interaction's trace (XIIIPlayerController.ReturnTrace through
//! TraceActors) gets it from `coop_body_trace_hits`, and the pickup by walking over it
//! (XIIIPlayerPawn.Tick through Touching) from `coop_body_walk_pickup`.

use crate::{ObjId, Value, Vm};

/// Most inventory items a pawn can carry, against a broken chain.
const MOST_ITEMS: usize = 256;

impl Vm {
    /// The pawn's inventory chain, in order.
    pub(crate) fn coop_inventory_of(&self, pawn: ObjId) -> Vec<ObjId> {
        let mut out = Vec::new();
        let mut item = self.prop(pawn, "Inventory").as_object();
        while let Some(o) = item.filter(|&o| self.coop_object_alive(o) && out.len() < MOST_ITEMS) {
            if out.contains(&o) {
                break;
            }
            out.push(o);
            item = self.prop(o, "Inventory").as_object();
        }
        out
    }

    /// What a body gives back: weapons and ammunition (the fists aside), armour, medkits.
    pub(crate) fn coop_loot_item(&self, o: ObjId) -> bool {
        if self.is_a(o, "Weapon") {
            return !self.is_a(o, "Fists");
        }
        if self.is_a(o, "Ammunition") {
            return !self.is_a(o, "FistsAmmo");
        }
        self.is_a(o, "Armor") || self.is_a(o, "Med")
    }

    /// A player's body that can still be searched.
    pub(crate) fn coop_loot_body(&self, body: ObjId) -> bool {
        self.coop.loot_bodies.contains(&body) && self.coop_object_alive(body)
    }

    /// Takes `item` out of `pawn`'s inventory and destroys it.
    fn coop_item_gone(&mut self, pawn: ObjId, item: ObjId) {
        let _ = self.call_named(item, "DetachFromPawn", vec![Value::Object(Some(pawn))]);
        let _ = self.call_named(pawn, "DeleteInventory", vec![Value::Object(Some(item))]);
        if self.coop_object_alive(item) {
            let _ = self.call_named(item, "Destroy", vec![]);
        }
    }

    /// Moves `item` from `from` to `to` as it is (Inventory.Transfer without the subclasses'
    /// rules): its own state is kept (a stopwatch the map's script holds, a key's code).
    pub(crate) fn coop_item_moved(&mut self, from: ObjId, to: ObjId, item: ObjId) {
        let _ = self.call_named(item, "DetachFromPawn", vec![Value::Object(Some(from))]);
        let _ = self.call_named(from, "DeleteInventory", vec![Value::Object(Some(item))]);
        let _ = self.call_named(item, "GiveTo", vec![Value::Object(Some(to))]);
    }

    /// A player is down: their body becomes a body to search, as long as the map lasts.
    /// Nobody carries it away as a dead enemy (XIIIPawn.CanGrabCorpse).
    pub(crate) fn coop_body_left(&mut self, body: ObjId) {
        if !self.coop.loot_bodies.contains(&body) {
            self.coop.loot_bodies.push(body);
        }
        self.set_prop(body, "bCanBeGrabbed", Value::Bool(false));
    }

    /// The player came back with a new pawn: everything on the body that is not given back
    /// goes (the left hand, the progression items already given to the new pawn).
    pub(crate) fn coop_body_keeps_loot_only(&mut self, body: ObjId) {
        for item in self.coop_inventory_of(body) {
            if self.coop_object_alive(item) && !self.coop_loot_item(item) {
                self.coop_item_gone(body, item);
            }
        }
    }

    /// A player who fell into the void comes back with the same pawn: what a body would have
    /// given back is lost with the body, as after a death.
    pub(crate) fn coop_loot_lost(&mut self, pawn: ObjId) {
        for item in self.coop_inventory_of(pawn) {
            if self.coop_object_alive(item) && self.coop_loot_item(item) {
                if self.prop(pawn, "Weapon").as_object() == Some(item) {
                    self.set_prop(pawn, "Weapon", Value::Object(None));
                }
                if self.prop(pawn, "PendingWeapon").as_object() == Some(item) {
                    self.set_prop(pawn, "PendingWeapon", Value::Object(None));
                }
                if self.prop(pawn, "SelectedItem").as_object() == Some(item) {
                    self.set_prop(pawn, "SelectedItem", Value::Object(None));
                }
                self.coop_item_gone(pawn, item);
            }
        }
    }

    /// The pickup sound and message of `item`'s pickup class (Weapon.Transfer's own for its
    /// ammunition, Armor.Transfer's).
    fn coop_pickup_notice(&mut self, pawn: ObjId, item: ObjId) {
        let Some(pickup) = self.prop(item, "PickupClass").as_class() else { return };
        let cdo = self.classes[pickup].cdo;
        let sound = self.prop(cdo, "PickupSound");
        if matches!(sound, Value::Asset(_) | Value::Object(Some(_))) {
            let mut a = [sound];
            let kept = std::mem::replace(&mut self.own_pickup_notice, true);
            let _ = crate::natives::call(self, "PlaySound", pawn, &mut a, &[true]);
            self.own_pickup_notice = kept;
        }
        let message = self.prop(cdo, "MessageClass");
        let _ = self.call_named(pawn, "ReceiveLocalizedMessage", vec![message, Value::Int(0), Value::Object(None), Value::Object(None), Value::Class(Some(pickup))]);
    }

    /// The ammunition of class `class` in `pawn`'s inventory.
    fn coop_ammo_of(&mut self, pawn: ObjId, class: crate::value::ClassId) -> Option<ObjId> {
        self.call_named(pawn, "FindInventoryType", vec![Value::Class(Some(class))]).ok().and_then(|v| v.as_object()).filter(|&o| self.coop_object_alive(o))
    }

    /// XIIIPlayerController.SearchPawn(body) for a player's body: `true` when co-op answered.
    pub(crate) fn coop_search_answers(&mut self, f: crate::FuncId, this: ObjId, args: &[Option<Value>]) -> bool {
        if self.coop.loot_bodies.is_empty() || !self.functions[f].name.eq_ignore_ascii_case("SearchPawn") || !self.is_a(this, "XIIIPlayerController") {
            return false;
        }
        let Some(body) = args.first().and_then(|a| a.as_ref()).and_then(Value::as_object).filter(|&b| self.coop_loot_body(b)) else { return false };
        let Some(searcher) = self.prop(this, "Pawn").as_object().filter(|&p| self.coop_object_alive(p) && p != body) else { return true };
        self.coop_search_body(this, searcher, body);
        true
    }

    /// Everything the body gives back goes to `searcher`, as far as they can carry it.
    pub(crate) fn coop_search_body(&mut self, pc: ObjId, searcher: ObjId, body: ObjId) {
        if !self.prop(body, "bIsDead").as_bool() {
            return;
        }
        let _ = self.call_named(searcher, "PlaySearchCorpse", vec![]);
        let items: Vec<ObjId> = self.coop_inventory_of(body).into_iter().filter(|&o| self.coop_loot_item(o)).collect();
        if items.is_empty() {
            if let Some(class) = self.class("XIIISoloMessage") {
                let _ = self.call_named(pc, "ReceiveLocalizedMessage", vec![Value::Class(Some(class)), Value::Int(4), Value::Object(None), Value::Object(None), Value::Object(None)]);
            }
            return;
        }
        // Weapons first: their ammunition stays on the body until the second pass, so that
        // the original's transfer gives no ammunition of its own (Weapon.GiveAmmo makes an
        // empty one when the searcher has none).
        // A weapon the searcher owns already: the ammunition is all the body gives (the clip
        // is part of it); the weapon stays on the body while some of its ammunition does.
        let mut doubles = Vec::new();
        for w in items.iter().copied().filter(|&o| self.is_a(o, "Weapon")).collect::<Vec<_>>() {
            if !self.coop_object_alive(w) {
                continue;
            }
            let class = self.objects[w].as_ref().map(|x| x.class);
            let owned = class.and_then(|c| self.call_named(searcher, "FindInventoryType", vec![Value::Class(Some(c))]).ok().and_then(|v| v.as_object())).filter(|&o| self.coop_object_alive(o));
            // A second handgun still becomes the dual one where the game allows it
            // (Weapon.Transfer).
            let dual = owned.is_some_and(|d| {
                self.prop(d, "bCanHaveSlave").as_bool()
                    && !self.prop(d, "bHaveSlave").as_bool()
                    && self.call_named(searcher, "CanHoldDualWeapons", vec![]).is_ok_and(|v| v.as_bool())
            });
            if owned.is_some() && !dual {
                doubles.push(w);
                continue;
            }
            let clip = self.prop(w, "ReloadCount");
            let alt_clip = self.prop(w, "AltReloadCount");
            self.set_prop(w, "AmmoType", Value::Object(None));
            self.set_prop(w, "AltAmmoType", Value::Object(None));
            // Shown again in the hands of the one who picks it up (hidden at the death).
            self.set_prop(w, "bOwnerNoSee", Value::Bool(false));
            if dual {
                self.set_prop(w, "ReloadCount", Value::Int(0));
                self.set_prop(w, "AltReloadCount", Value::Int(0));
            }
            // Weapon.GiveAmmo adds the pickup's own ammunition: the body's is all it gives.
            let ammo_classes = [self.prop(w, "AmmoName").as_class(), self.prop(w, "AltAmmoName").as_class()];
            let before: Vec<i32> = ammo_classes.iter().map(|c| c.and_then(|c| self.coop_ammo_of(searcher, c)).map_or(0, |a| self.prop(a, "AmmoAmount").as_int())).collect();
            let _ = self.call_named(w, "Transfer", vec![Value::Object(Some(searcher))]);
            for (c, had) in ammo_classes.into_iter().zip(before) {
                if let Some(a) = c.and_then(|c| self.coop_ammo_of(searcher, c)) {
                    self.set_prop(a, "AmmoAmount", Value::Int(had));
                }
            }
            if owned.is_none() && self.coop_object_alive(w) {
                // Weapon.GiveAmmo cut the clip to the pickup's amount.
                self.set_prop(w, "ReloadCount", clip);
                self.set_prop(w, "AltReloadCount", alt_clip);
            }
        }
        for a in items.iter().copied().filter(|&o| self.is_a(o, "Ammunition")).collect::<Vec<_>>() {
            if !self.coop_object_alive(a) {
                continue;
            }
            let amount = self.prop(a, "AmmoAmount").as_int();
            let class = self.objects[a].as_ref().map(|x| x.class);
            let own = class.and_then(|c| self.call_named(searcher, "FindInventoryType", vec![Value::Class(Some(c))]).ok().and_then(|v| v.as_object())).filter(|&o| self.coop_object_alive(o) && o != a);
            match own {
                Some(own) => {
                    let have = self.prop(own, "AmmoAmount").as_int();
                    let most = self.prop(own, "MaxAmmo").as_int();
                    let taken = amount.min((most - have).max(0));
                    if taken > 0 {
                        self.set_prop(own, "AmmoAmount", Value::Int(have + taken));
                        self.set_prop(a, "AmmoAmount", Value::Int(amount - taken));
                        if self.prop(a, "PickupClass").as_class().is_some_and(|p| self.class("Ammo").is_some_and(|k| self.is_child_of(p, k))) {
                            self.coop_pickup_notice(searcher, a);
                        }
                    }
                    if amount - taken <= 0 {
                        self.coop_item_gone(body, a);
                    }
                }
                None if amount > 0 => self.coop_item_moved(body, searcher, a),
                None => self.coop_item_gone(body, a),
            }
        }
        for w in doubles {
            let left = self.coop_inventory_of(body).into_iter().any(|o| {
                self.is_a(o, "Ammunition") && self.prop(o, "AmmoAmount").as_int() > 0 && [self.prop(w, "AmmoType").as_object(), self.prop(w, "AltAmmoType").as_object()].contains(&Some(o))
            });
            if !left {
                self.coop_item_gone(body, w);
            }
        }
        // Weapons moved without an ammunition of the searcher's: theirs now.
        for item in self.coop_inventory_of(searcher) {
            if !self.is_a(item, "Weapon") {
                continue;
            }
            for (slot, name) in [("AmmoType", "AmmoName"), ("AltAmmoType", "AltAmmoName")] {
                if self.prop(item, slot).as_object().is_some_and(|o| self.coop_object_alive(o)) {
                    continue;
                }
                let Some(c) = self.prop(item, name).as_class() else { continue };
                let found = self.call_named(searcher, "FindInventoryType", vec![Value::Class(Some(c))]).ok().and_then(|v| v.as_object());
                if found.is_some() {
                    self.set_prop(item, slot, Value::Object(found));
                }
            }
        }
        for r in items.iter().copied().filter(|&o| self.is_a(o, "Armor")).collect::<Vec<_>>() {
            if !self.coop_object_alive(r) {
                continue;
            }
            let charge = self.prop(r, "Charge").as_int();
            if charge <= 0 {
                self.coop_item_gone(body, r);
                continue;
            }
            let class = self.objects[r].as_ref().map(|x| x.class);
            let own = class.and_then(|c| self.call_named(searcher, "FindInventoryType", vec![Value::Class(Some(c))]).ok().and_then(|v| v.as_object())).filter(|&o| self.coop_object_alive(o) && o != r);
            match own {
                Some(own) => {
                    // Armor.GiveTo's own limit: the class's full charge.
                    let have = self.prop(own, "Charge").as_int();
                    let most = class.map_or(0, |c| self.prop(self.classes[c].cdo, "Charge").as_int());
                    let taken = charge.min((most - have).max(0));
                    if taken > 0 {
                        self.set_prop(own, "Charge", Value::Int(have + taken));
                        self.set_prop(r, "Charge", Value::Int(charge - taken));
                        self.coop_pickup_notice(searcher, r);
                    }
                    if charge - taken <= 0 {
                        self.coop_item_gone(body, r);
                    }
                }
                None => {
                    let _ = self.call_named(r, "Transfer", vec![Value::Object(Some(searcher))]);
                }
            }
        }
        for m in items.iter().copied().filter(|&o| self.is_a(o, "Med")).collect::<Vec<_>>() {
            if self.coop_object_alive(m) {
                let _ = self.call_named(m, "Transfer", vec![Value::Object(Some(searcher))]);
            }
        }
        self.log.push(format!("Log: Co-op: {} searched {}", self.path_name(searcher), self.path_name(body)));
    }

    /// The item of exactly this class in `pawn`'s inventory (Pawn.FindInventoryType).
    fn coop_item_of_class(&self, pawn: ObjId, class: crate::value::ClassId) -> Option<ObjId> {
        self.coop_inventory_of(pawn).into_iter().find(|&o| self.objects[o].as_ref().is_some_and(|x| x.class == class))
    }

    /// Whether a search of `body` by `searcher` would change anything (take an item, or clear
    /// one that is spent). What a player already carries in full stays on the body: without
    /// this, the pickup on touching or looking at it (every tick in XIIIPlayerPawn.Tick and
    /// XIIIPlayerInteraction) would search it again and again, the gesture each time.
    pub(crate) fn coop_body_has_for(&self, searcher: ObjId, body: ObjId) -> bool {
        let items: Vec<ObjId> = self.coop_inventory_of(body).into_iter().filter(|&o| self.coop_loot_item(o)).collect();
        let class_of = |o: ObjId| self.objects[o].as_ref().map(|x| x.class);
        let dual_skill = self.coop_inventory_of(searcher).into_iter().any(|o| self.is_a(o, "DualWeaponSkill"));
        items.iter().any(|&o| {
            let own = class_of(o).and_then(|c| self.coop_item_of_class(searcher, c));
            if self.is_a(o, "Weapon") {
                let Some(own) = own else { return true };
                if dual_skill && self.prop(own, "bCanHaveSlave").as_bool() && !self.prop(own, "bHaveSlave").as_bool() {
                    return true;
                }
                // A weapon the searcher has: it goes once none of its ammunition is left.
                let ammo = [self.prop(o, "AmmoType").as_object(), self.prop(o, "AltAmmoType").as_object()];
                return !items.iter().any(|&a| self.is_a(a, "Ammunition") && self.prop(a, "AmmoAmount").as_int() > 0 && ammo.contains(&Some(a)));
            }
            if self.is_a(o, "Ammunition") {
                let amount = self.prop(o, "AmmoAmount").as_int();
                return amount <= 0 || own.is_none_or(|own| self.prop(own, "AmmoAmount").as_int() < self.prop(own, "MaxAmmo").as_int());
            }
            if self.is_a(o, "Armor") {
                let most = class_of(o).map_or(0, |c| self.prop(self.classes[c].cdo, "Charge").as_int());
                return self.prop(o, "Charge").as_int() <= 0 || own.is_none_or(|own| self.prop(own, "Charge").as_int() < most);
            }
            true
        })
    }

    /// The players' bodies a TraceActors of `this` crosses from `start` to `end`: (time along
    /// the line, body, place, normal). Only for a co-op player's controller
    /// (XIIIPlayerController.ReturnTrace), only bodies with something left to take.
    pub(crate) fn coop_body_trace_hits(&self, this: ObjId, end: [f32; 3], start: [f32; 3]) -> Vec<(f32, ObjId, [f32; 3], [f32; 3])> {
        let mut out = Vec::new();
        if self.coop.loot_bodies.is_empty() || !self.coop.players.contains(&this) {
            return out;
        }
        let own = self.prop(this, "Pawn").as_object();
        for &body in &self.coop.loot_bodies {
            if !self.coop_object_alive(body) || Some(body) == own || !self.prop(body, "bSearchable").as_bool() || self.prop(body, "Inventory").as_object().is_none() {
                continue;
            }
            if own.is_some_and(|p| !self.coop_body_has_for(p, body)) {
                continue;
            }
            let at =self.prop(body, "Location").as_vector();
            let radius = self.prop(body, "CollisionRadius").as_float();
            let height = self.prop(body, "CollisionHeight").as_float();
            if let Some((t, place, normal)) = cylinder_hit(start, end, [at[0], at[1], at[2]], radius, height) {
                out.push((t, body, place, normal));
            }
        }
        out
    }

    /// XIIIPlayerPawn.Tick's pickup on touching a searchable body, for the players' bodies
    /// (no collision, so never in Touching): each living player with the automatic pickup,
    /// in the players' order, who stands on a body that has something left.
    pub(crate) fn coop_body_walk_pickup(&mut self) {
        if self.coop.loot_bodies.is_empty() || !self.level.is_some_and(|l| self.prop(l, "bLonePlayer").as_bool()) {
            return;
        }
        for i in 0..self.coop.players.len() {
            let pc = self.coop.players[i];
            let Some(pawn) = self.coop_living_pawn(i) else { continue };
            if !self.coop_object_alive(pc) || !self.prop(pc, "bAutoPickup").as_bool() {
                continue;
            }
            let p = self.prop(pawn, "Location").as_vector();
            let (pr, ph) = (self.prop(pawn, "CollisionRadius").as_float(), self.prop(pawn, "CollisionHeight").as_float());
            for body in self.coop.loot_bodies.clone() {
                if !self.coop_object_alive(body) || body == pawn || !self.prop(body, "bSearchable").as_bool() || self.prop(body, "Inventory").as_object().is_none() {
                    continue;
                }
                let b = self.prop(body, "Location").as_vector();
                let (br, bh) = (self.prop(body, "CollisionRadius").as_float(), self.prop(body, "CollisionHeight").as_float());
                let (dx, dy, dz) = (p[0] - b[0], p[1] - b[1], p[2] - b[2]);
                if dx * dx + dy * dy <= (pr + br) * (pr + br) && dz.abs() <= ph + bh && self.coop_body_has_for(pawn, body) {
                    let _ = self.call_named(pc, "SearchPawn", vec![Value::Object(Some(body))]);
                }
            }
        }
    }
}

/// Where the line from `start` to `end` enters the upright cylinder of the given radius and
/// half height around `at`: (time along the line, place, normal).
fn cylinder_hit(start: [f32; 3], end: [f32; 3], at: [f32; 3], radius: f32, height: f32) -> Option<(f32, [f32; 3], [f32; 3])> {
    let d = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
    let o = [start[0] - at[0], start[1] - at[1], start[2] - at[2]];
    let mut best: Option<(f32, [f32; 3])> = None;
    // Side.
    let a = d[0] * d[0] + d[1] * d[1];
    if a > 0.0 {
        let b = 2.0 * (o[0] * d[0] + o[1] * d[1]);
        let c = o[0] * o[0] + o[1] * o[1] - radius * radius;
        let disc = b * b - 4.0 * a * c;
        if disc >= 0.0 {
            let t = (-b - disc.sqrt()) / (2.0 * a);
            if (0.0..=1.0).contains(&t) && (o[2] + t * d[2]).abs() <= height {
                let n = [o[0] + t * d[0], o[1] + t * d[1], 0.0];
                let len = (n[0] * n[0] + n[1] * n[1]).sqrt().max(1e-6);
                best = Some((t, [n[0] / len, n[1] / len, 0.0]));
            }
        }
    }
    // Caps.
    if d[2] != 0.0 {
        for (z, nz) in [(height, 1.0), (-height, -1.0)] {
            let t = (z - o[2]) / d[2];
            let (x, y) = (o[0] + t * d[0], o[1] + t * d[1]);
            if (0.0..=1.0).contains(&t) && x * x + y * y <= radius * radius && best.is_none_or(|(b, _)| t < b) {
                best = Some((t, [0.0, 0.0, nz]));
            }
        }
    }
    // A line that starts inside the body hits it at once.
    if best.is_none() && o[0] * o[0] + o[1] * o[1] <= radius * radius && o[2].abs() <= height {
        best = Some((0.0, [0.0, 0.0, 1.0]));
    }
    best.map(|(t, n)| (t, [start[0] + t * d[0], start[1] + t * d[1], start[2] + t * d[2]], n))
}
