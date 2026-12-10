//! Packages received from a server (Cache\GUID.uxx, net_file.rs) and used by its level: their
//! files in the library, their classes in the VM. The original finds them by the GUID the server
//! announced (appFindPackageFile) and loads them with the level; once it is left, nothing
//! refers to them any more and the game's own packages of the same names are found again.

use crate::load::LoadedPackage;
use crate::Vm;
use openxiii_package::Package;
use std::path::PathBuf;

/// A package received from a server and in use.
#[derive(Debug)]
pub(crate) struct ReceivedPackage {
    pub name: String,
    pub path: PathBuf,
    /// The game's file of that name, found again once the package is left.
    previous: Option<PathBuf>,
    /// Its index in `Vm::packages` when it brings classes.
    package: Option<usize>,
}

impl Vm {
    /// Packages of the server being joined that come from the cache: name and file.
    pub fn received_packages(&self) -> Vec<(String, PathBuf)> {
        self.ipdrv.pending.as_ref().map(|p| p.received.clone()).unwrap_or_default()
    }

    /// Whether package `pi` was received from a server.
    pub(crate) fn is_received_package(&self, pi: usize) -> bool {
        self.received.iter().any(|r| r.package == Some(pi))
    }

    /// Makes `list` the received packages in use: those of another server are left, the new ones
    /// get their files in the library and their classes in the VM.
    pub fn use_received_packages(&mut self, list: &[(String, PathBuf)]) {
        let same = |r: &ReceivedPackage, (name, path): &(String, PathBuf)| r.name.eq_ignore_ascii_case(name) && r.path == *path;
        let (kept, left): (Vec<_>, Vec<_>) = std::mem::take(&mut self.received).into_iter().partition(|r| list.iter().any(|l| same(r, l)));
        self.received = kept;
        for r in left {
            self.leave_received_package(r);
        }
        let first = self.classes.len();
        let mut added = Vec::new();
        for (name, path) in list {
            if self.received.iter().any(|r| r.name.eq_ignore_ascii_case(name)) {
                continue;
            }
            let previous = self.library.as_ref().and_then(|l| l.file_of(name).cloned());
            if let Some(l) = self.library.as_mut() {
                l.set_file(name, path.clone());
            }
            let package = self.read_received_classes(name, path);
            added.extend(package);
            self.received.push(ReceivedPackage { name: name.clone(), path: path.clone(), previous, package });
        }
        if !added.is_empty() {
            self.register_classes(&added, first);
        }
    }

    /// The package is kept in `packages` when it brings classes. A map is read by `load_map`.
    fn read_received_classes(&mut self, name: &str, path: &std::path::Path) -> Option<usize> {
        let data = std::fs::read(path).ok()?;
        let package = Package::parse(&data).ok()?;
        let has = |class: &str| (0..package.exports.len()).any(|i| package.export_class(i).eq_ignore_ascii_case(class));
        if !has("Class") || has("Level") {
            return None;
        }
        if self.packages.iter().any(|p| p.name.eq_ignore_ascii_case(name)) {
            self.log.push(format!("Warning: package '{name}' of the server differs from the game's: its classes are not used"));
            return None;
        }
        self.packages.push(LoadedPackage { name: name.to_string(), package, data });
        Some(self.packages.len() - 1)
    }

    fn leave_received_package(&mut self, r: ReceivedPackage) {
        if let Some(l) = self.library.as_mut() {
            match r.previous {
                Some(path) => l.set_file(&r.name, path),
                None => l.forget(&r.name),
            }
        }
        let Some(pi) = r.package else { return };
        // The classes stay for the objects that still have one, but no name leads to them.
        let classes = &self.classes;
        self.class_index.retain(|_, c| classes[*c].package != pi);
        self.class_qualified.retain(|_, c| classes[*c].package != pi);
        self.struct_exports.retain(|_, e| e.0 != pi);
        self.script_exports.retain(|_, e| e.0 != pi);
        let functions = &self.functions;
        self.native_index.retain(|_, f| classes[functions[*f].owner].package != pi);
        let prefix = format!("{}.", r.name.to_lowercase());
        self.subobjects.retain(|path, _| !path.starts_with(&prefix));
        self.packages[pi].name = format!("{} (left {pi})", r.name);
        self.clear_slot_cache();
        self.bind_native_fields();
    }
}
