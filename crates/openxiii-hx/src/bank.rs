//! Loading a map's `.hxc` banks into the engine.

use crate::engine::Engine;
use openxiii_assets::hx::HxBank;
use std::path::Path;

impl Engine {
    /// Loads `<game>/Sounds/PC/<name>.hxc` for each name; returns the names loaded.
    pub fn load_banks(&mut self, game: &Path, names: &[&str]) -> Vec<String> {
        self.load_banks_direct(game, names).0
    }

    /// Same loading; distinguishes direct creations from dependencies for
    /// LoadMapSounds' line tables.
    pub(crate) fn load_banks_direct(&mut self, game: &Path, names: &[&str]) -> (Vec<String>, std::collections::HashSet<openxiii_assets::hx::Cuuid>) {
        self.load_banks_with(game, names, None)
    }

    /// Improved build: only resources `wanted` of bank `name` and what they use (their waves,
    /// a program's sounds), not the whole bank (a sound of another map for a mod, a co-op
    /// voice, a Select level weapon: a whole bank for one sound cost a phone tens of MB of
    /// decoded samples). Another call for the same bank adds to what it brought. True if the
    /// bank was read.
    pub fn load_bank_part(&mut self, game: &Path, name: &str, wanted: &[openxiii_assets::hx::Cuuid]) -> bool {
        if !self.partial_banks.iter().any(|b| b.eq_ignore_ascii_case(name)) {
            self.partial_banks.push(name.to_string());
        }
        !self.load_banks_with(game, &[name], Some(wanted)).0.is_empty()
    }

    /// Lets go of the bank file kept for `load_bank_part` (the VM, once a frame).
    pub fn drop_part_file(&mut self) {
        self.part_file = None;
    }

    fn load_banks_with(
        &mut self,
        game: &Path,
        names: &[&str],
        only: Option<&[openxiii_assets::hx::Cuuid]>,
    ) -> (Vec<String>, std::collections::HashSet<openxiii_assets::hx::Cuuid>) {
        let dir = openxiii_package::sounds_dir(game);
        let mut loaded = Vec::new();
        let mut direct = std::collections::HashSet::new();
        for name in names {
            // The maps name their banks in any case ("plage01" for Plage01.hxc).
            let path = openxiii_package::bank_file(game, name);
            let _ = &dir;
            // Parts of one bank asked one after the other (a weapon's sounds, a character's
            // voices) read and parse its file once: it is kept until `drop_part_file`.
            let cached = self.part_file.as_ref().filter(|c| only.is_some() && c.0 == path).map(|c| (c.1.clone(), c.2.clone()));
            let (data, whole) = match cached {
                Some(c) => c,
                None => {
                    let Ok(data) = std::fs::read(&path) else {
                        continue;
                    };
                    openxiii_package::events::file_read(&path, data.len());
                    let Ok(bank) = HxBank::parse_with_path(&data, &path) else {
                        continue;
                    };
                    let c = (std::rc::Rc::new(data), std::rc::Rc::new(bank));
                    if only.is_some() {
                        self.part_file = Some((path.clone(), c.0.clone(), c.1.clone()));
                    }
                    c
                }
            };
            let data: &[u8] = &data;
            let bank = match only {
                Some(wanted) => bank_part(data, &whole, wanted),
                None => std::rc::Rc::try_unwrap(whole).unwrap_or_else(|r| (*r).clone()),
            };
            let len = |w: &openxiii_assets::hx::Wave| openxiii_assets::audio::wave_length(&path, data, w);
            let (res0, waves0): (std::collections::HashSet<_>, std::collections::HashSet<_>) =
                (self.registry.keys().copied().collect(), self.waves.keys().copied().collect());
            self.add_bank(data, &bank, &len, Some(&path));
            // Objects created by the loader (LoadMapSounds: each entry that is not
            // a CPCWaveFileIdObj and not yet loaded, then its dependencies):
            // Object registry by CUUID (self.registry): singleton, add, lookup; references (bank objects stay until unloading);
            // CIdObj constructor.
            // Each CIdObj constructed draws a CUUID (one rand() of the game
            // thread) before receiving the one from the file. An entry that is not a
            // CPCWaveFileIdObj and not yet loaded is created (one draw), then its dependencies
            // without an object (counted references whose object is null) are created in
            // turn, up to ten passes: the wave of a CPCWavResData (direct link, or language
            // variant) is only created if neither an already loaded bank nor a previous entry
            // brought it. E.g. Hual02: 2 × 240 + 39 = 519 draws; Fix: 2 × 377 + 80 = 834; Toits01 and
            // Hual01b: one wave already in Fix (4b152152-45d3ee31), 517 draws for Toits01.
            // The chosen wave is the one used when playing the sound (WavRes::wave_for: the object's variants,
            // not those of the index); a dependency missing from the bank's index is not
            // created (loader returns null, no draw): defaultmulti cites 469
            // missing "fr" variants and keeps its "en" waves.
            let in_index: std::collections::HashSet<_> = bank.entries.iter().map(|e| e.cuuid).collect();
            let mut present: std::collections::HashSet<_> = res0.iter().chain(waves0.iter()).copied().collect();
            let mut order: Vec<_> = bank.entries.iter().filter(|e| e.class != "CPCWaveFileIdObj").map(|e| e.cuuid).collect();
            order.sort();
            for id in order {
                if !present.insert(id) {
                    continue;
                }
                direct.insert(id);
                let _ = self.cuuid_rand();
                // Global snapshot of the unresolved references, then
                // loading of that frontier only, at most ten times.
                // A wave revealed by the tenth pass waits for a later
                // direct load: the index skips CPCWaveFileIdObj entries.
                for _ in 0..10 {
                    let dependencies: std::collections::BTreeSet<_> = self.registry.iter()
                        .filter(|(id, _)| present.contains(id))
                        .flat_map(|(_, r)| match r {
                            crate::engine::ResData::Wav(w) => vec![w.wave_for(self.language)],
                            crate::engine::ResData::Program(p) => p.links.clone(),
                            crate::engine::ResData::Actor(_) => Vec::new(),
                        })
                        .filter(|dependency| !present.contains(dependency))
                        .collect();
                    if dependencies.is_empty() {
                        break;
                    }
                    for dependency in dependencies {
                        if in_index.contains(&dependency) && present.insert(dependency) {
                            let _ = self.cuuid_rand();
                        }
                    }
                }
            }
            // Only waves created as dependencies exist (variants in other languages
            // and waves nothing cites stay in the file).
            self.waves.retain(|k, _| waves0.contains(k) || present.contains(k));
            let mut res: Vec<_> = self.registry.keys().filter(|k| !res0.contains(k)).copied().collect();
            let mut waves: Vec<_> = self.waves.keys().filter(|k| !waves0.contains(k)).copied().collect();
            res.sort();
            waves.sort();
            match self.banks.iter_mut().find(|b| only.is_some() && b.0.eq_ignore_ascii_case(name)) {
                Some(b) => {
                    b.1.extend(res);
                    b.2.extend(waves);
                }
                None => self.banks.push((name.to_string(), res, waves)),
            }
            loaded.push(name.to_string());
        }
        (loaded, direct)
    }

    /// Unloads bank `name`: its resources and waves leave the engine
    /// (UnLoadMapSounds, the bank's objects destroyed).
    pub fn unload_bank(&mut self, name: &str) {
        self.partial_banks.retain(|b| !b.eq_ignore_ascii_case(name));
        let Some(i) = self.banks.iter().position(|(n, _, _)| n.eq_ignore_ascii_case(name)) else {
            return;
        };
        let (_, res, waves) = self.banks.remove(i);
        for id in res {
            self.registry.remove(&id);
        }
        for id in waves {
            self.waves.remove(&id);
        }
    }

    /// Program containing handler `name` (searched in every bank).
    pub fn find_handler_program(&self, name: &str) -> Option<openxiii_assets::hx::Cuuid> {
        let mut ids: Vec<_> = self
            .registry
            .iter()
            .filter_map(|(id, r)| match r {
                crate::engine::ResData::Program(p) if p.handler_index(name.as_bytes()).is_some() => Some(*id),
                _ => None,
            })
            .collect();
        ids.sort();
        ids.first().copied()
    }
}

/// The part of `bank` that resources `wanted` need: those entries and what they use (a
/// program's sounds, a sound's waves in every language), as the objects read from the file
/// name them, and the index's links; only those waves are read (their lengths and headers).
fn bank_part(data: &[u8], bank: &HxBank, wanted: &[openxiii_assets::hx::Cuuid]) -> HxBank {
    let by_id: std::collections::HashMap<_, _> = bank.entries.iter().map(|e| (e.cuuid, e)).collect();
    let mut keep = std::collections::HashSet::new();
    let mut todo: Vec<_> = wanted.to_vec();
    while let Some(id) = todo.pop() {
        if !keep.insert(id) {
            continue;
        }
        if let Some(e) = by_id.get(&id) {
            todo.extend(e.links.iter().copied());
            match e.class.as_str() {
                "CPCWavResData" => {
                    if let Some(w) = crate::engine::parse_wavres(data, e.offset as usize) {
                        todo.push(w.wave);
                        todo.extend(w.languages.iter().map(|l| l.1));
                    }
                }
                "CProgramResData" => {
                    let parsed = if bank.ps2 { crate::program::Program::parse_ps2(data, e.offset as usize) } else { crate::program::Program::parse(data, e.offset as usize) };
                    if let Ok(p) = parsed {
                        todo.extend(p.links.iter().copied());
                    }
                }
                _ => {}
            }
        }
    }
    HxBank {
        index_type: bank.index_type,
        entries: bank.entries.iter().filter(|e| keep.contains(&e.cuuid)).cloned().collect(),
        waves: bank.waves.iter().filter(|w| keep.contains(&w.cuuid)).cloned().collect(),
        failures: Vec::new(),
        ps2: bank.ps2,
    }
}
