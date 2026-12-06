//! Mods build only: the PlayStation 2 build's door locks (PS2 maps brought by a mod).
//!
//! In the May 2003 PS2 build, a locked door is opened through a DoorLock placed in front of it
//! (a MagneticPassTrigger whose `LinkedDoor` names the door): XIIIPlayerController's
//! CanUseLockPick, TryPickLock and CheckPickLock act on `MagneticPassTrigger(TargetActor).
//! LinkedDoor`, and CheckPickLock destroys the DoorLock once the door is unlocked. The final
//! game's controller acts on the targeted door itself and no longer knows LinkedDoor, so on a
//! PS2 map the key never reached the door. These calls are run here with the linked door as
//! the target, then the DoorLock goes as in the PS2 code.

use crate::call_hooks::CallResult;
use crate::types::FuncId;
use crate::value::{ObjId, Value};
use crate::Vm;

impl Vm {
    pub(crate) fn ps2_door_lock_call(&mut self, f: FuncId, this: ObjId, args: &[Option<Value>]) -> Option<CallResult> {
        self.ps2_door_lock_inner(f, this, args)
    }

    fn ps2_door_lock_inner(&mut self, f: FuncId, this: ObjId, args: &[Option<Value>]) -> Option<CallResult> {
        let name = &self.functions[f].name;
        if name.eq_ignore_ascii_case("Trigger") {
            return self.ps2_door_lock_key(f, this, args);
        }
        // PS2 XIIIPawn.Dying.Landed plays hBodyFallSound (BodyFallGen) as a body hits the floor;
        // the final XIIIPawn no longer has the sound (the call is commented out), so on a PS2 map
        // the final XIIIPawn.Dying.Landed gets it back. With the PS2 build's own XIIIPawn loaded
        // (it has hBodyFallSound), nothing is added.
        if self.ps2_map
            && name.eq_ignore_ascii_case("Landed")
            && self.classes[self.functions[f].owner].name.eq_ignore_ascii_case("XIIIPawn")
            && self.prop_slot(this, "hBodyFallSound").is_err()
            && self.state_chain_names(this).first().is_some_and(|s| s.eq_ignore_ascii_case("Dying"))
        {
            let mut sound = [Value::Asset("XIIIsound.SpecActions.BodyFallGen".to_string())];
            let _ = crate::natives::call(self, "PlaySound", this, &mut sound, &[true]);
            return Some(self.call_inner(f, this, args.to_vec()));
        }
        // The PS2 DialogueManager.Speak plays its line at once: it has no
        // WarnIfAVoiceIsAlreadyRunning wait, so a scene never waits for another one to finish.
        if self.ps2_map && name.eq_ignore_ascii_case("WarnIfAVoiceIsAlreadyRunning") && self.is_a(this, "DialogueManager") {
            return Some(Ok((Value::Bool(false), vec![None; args.len()])));
        }
        if !["CanUseLockPick", "TryPickLock", "CheckPickLock", "CancelPickLock"].iter().any(|n| name.eq_ignore_ascii_case(n)) {
            return None;
        }
        let interaction = self.prop(this, "MyInteraction").as_object()?;
        let target = self.prop(interaction, "TargetActor").as_object()?;
        if !self.is_a(target, "MagneticPassTrigger") {
            return None;
        }
        // The PS2 build's own scripts (its XIII.u loaded in place of the game's) keep LinkedDoor
        // and handle the lock themselves: nothing to redirect.
        if self.prop_slot(target, "LinkedDoor").is_ok() {
            return None;
        }
        let door = self.ps2_linked_door(target)?;
        self.set_prop(interaction, "TargetActor", Value::Object(Some(door)));
        let r = self.call_inner(f, this, args.to_vec());
        // The interaction may have moved on during the call: put back what it aimed at.
        if self.prop(interaction, "TargetActor").as_object() == Some(door) {
            self.set_prop(interaction, "TargetActor", Value::Object(Some(target)));
        }
        // PS2 CheckPickLock: an unlocked door's DoorLock is destroyed.
        if self.functions[f].name.eq_ignore_ascii_case("CheckPickLock") && self.state_chain_names(door).first().is_some_and(|s| s.eq_ignore_ascii_case("PlayerTriggerToggle")) {
            let _ = self.destroy_actor(target);
        }
        Some(r)
    }
}

impl Vm {
    /// A key used on a PS2 DoorLock (the final game's controller triggers the lock with the
    /// key): as the PS2 controller does, the key goes to the lock's LinkedDoor, then the lock's
    /// own Trigger runs (it destroys the lock).
    fn ps2_door_lock_key(&mut self, f: FuncId, this: ObjId, args: &[Option<Value>]) -> Option<CallResult> {
        if !self.is_a(this, "MagneticPassTrigger") || self.prop_slot(this, "LinkedDoor").is_ok() {
            return None;
        }
        let door = self.ps2_linked_door(this)?;
        let instigator = args.get(1).cloned().flatten().and_then(|v| v.as_object());
        let locked = self.state_chain_names(door).first().is_some_and(|s| s.eq_ignore_ascii_case("Locked"));
        if locked {
            let code = self.prop(door, "UnlockItemCode").to_string().to_uppercase();
            let mut key = args.first().cloned().flatten().and_then(|v| v.as_object()).filter(|&k| self.is_a(k, "Keys"));
            if key.is_none() {
                let mut inv = instigator.and_then(|p| self.prop(p, "Inventory").as_object());
                while let Some(i) = inv {
                    if self.is_a(i, "Keys") && self.prop(i, "KeyCodeName").to_string().to_uppercase() == code {
                        key = Some(i);
                        break;
                    }
                    inv = self.prop(i, "Inventory").as_object();
                }
            }
            if let (Some(k), Some(trig)) = (key, self.find_function(door, "Trigger", false)) {
                let _ = self.call(trig, door, vec![Some(Value::Object(Some(k))), Some(Value::Object(instigator))]);
            }
        }
        Some(self.call_inner(f, this, args.to_vec()))
    }

    /// The door a PS2 DoorLock opens: its `LinkedDoor` as the map's file sets it. The final
    /// game's MagneticPassTrigger, which the PS2 DoorLock class extends here, no longer has the
    /// property, so the value is read from the actor's export in the (PS2) map package.
    fn ps2_linked_door(&mut self, lock: ObjId) -> Option<ObjId> {
        let path = self.path_name(lock);
        let (map, name) = path.split_once('.')?;
        let door_name = {
            let lib = self.library.as_mut()?;
            let loaded = lib.get(map)?;
            if loaded.package.header.licensee != 52 {
                return None;
            }
            let p = &loaded.package;
            let index = (0..p.exports.len()).find(|&i| p.name(p.exports[i].object_name).eq_ignore_ascii_case(name))?;
            let object = p.object_data(&loaded.data, index).ok()?;
            match object.get(p, "LinkedDoor")? {
                openxiii_package::Value::Object(r) => p.object_name((*r).into()).to_string(),
                _ => return None,
            }
        };
        let wanted = format!("{map}.{door_name}");
        self.actors.clone().into_iter().find(|&a| self.path_name(a).eq_ignore_ascii_case(&wanted))
    }
}

