//! Writing a sound package (`.uax`) whose Sound objects point to sounds of an HX bank, laid out
//! like the game's own voice packages (Sounds\<Level>Voices.uax): Unreal package version 100,
//! licensee 58, one generation; names, then the objects' data, then the imports
//! (Core.Class Sound in package Engine) and the exports (one Sound per sound, flags 0xF0004).
//!
//! A Sound object's data (USound::Serialize): an empty property list
//! ("None"), the file type name "UHX", the file position of the end of the object's data, then
//! the HX resource's CUUID as 18 characters "XXXXXXXX-XXXX-XXXX" (read back by
//! USound::UuidToQword).

use openxiii_assets::hx::Cuuid;

pub const TAG: u32 = 0x9E2A_83C1;
pub const VERSION: u16 = 100;
pub const LICENSEE: u16 = 58;
pub const PACKAGE_FLAGS: u32 = 1;
pub const EXPORT_FLAGS: u32 = 0xF_0004;
/// Name flags of the game's sound packages: the sounds' and the package's own names, the
/// engine's names used as classes and packages, and "None", "Package", "Class".
pub const NAME_FLAGS_OBJECT: u32 = 0x7_0010;
pub const NAME_FLAGS_ENGINE: u32 = 0x407_0010;
pub const NAME_FLAGS_CORE: u32 = 0x407_0410;

/// Text of a CUUID as the Sound objects carry it.
pub fn cuuid_text(c: Cuuid) -> String {
    format!("{:08X}-{:04X}-{:04X}", c.0, c.1 >> 16, c.1 & 0xFFFF)
}

/// Contents of a sound package: its name table in file order, and its Sounds in export order
/// (name index, CUUID text).
#[derive(Debug, Clone)]
pub struct SoundPackage {
    pub guid: [u8; 16],
    pub names: Vec<(String, u32)>,
    pub sounds: Vec<(usize, String)>,
}

impl SoundPackage {
    /// A package named `package` with these sounds (name, resource CUUID), names in the order
    /// UHX, None, Package, Class, Sound, Core, Engine, the sounds, the package.
    pub fn new(package: &str, sounds: &[(String, Cuuid)], guid: [u8; 16]) -> Self {
        let mut names: Vec<(String, u32)> = vec![
            ("UHX".into(), NAME_FLAGS_OBJECT),
            ("None".into(), NAME_FLAGS_CORE),
            ("Package".into(), NAME_FLAGS_CORE),
            ("Class".into(), NAME_FLAGS_CORE),
            ("Sound".into(), NAME_FLAGS_ENGINE),
            ("Core".into(), NAME_FLAGS_ENGINE),
            ("Engine".into(), NAME_FLAGS_ENGINE),
        ];
        let mut list = Vec::new();
        for (name, id) in sounds {
            names.push((name.clone(), NAME_FLAGS_OBJECT));
            list.push((names.len() - 1, cuuid_text(*id)));
        }
        names.push((package.to_string(), NAME_FLAGS_OBJECT));
        SoundPackage { guid, names, sounds: list }
    }

    fn name(&self, n: &str) -> Result<i32, String> {
        self.names.iter().position(|(x, _)| x == n).map(|i| i as i32).ok_or_else(|| format!("name {n} missing"))
    }

    /// The package file.
    pub fn write(&self) -> Result<Vec<u8>, String> {
        let (none, uhx, core, class, sound, package, engine) =
            (self.name("None")?, self.name("UHX")?, self.name("Core")?, self.name("Class")?, self.name("Sound")?, self.name("Package")?, self.name("Engine")?);
        let mut out = Vec::new();
        out.extend_from_slice(&TAG.to_le_bytes());
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&LICENSEE.to_le_bytes());
        out.extend_from_slice(&PACKAGE_FLAGS.to_le_bytes());
        let table = out.len();
        out.extend_from_slice(&[0; 24]);
        out.extend_from_slice(&self.guid);
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&(self.sounds.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.names.len() as u32).to_le_bytes());
        let names_at = out.len();
        for (n, flags) in &self.names {
            if n.is_empty() || n.len() > 63 || !n.is_ascii() || n.contains('\0') {
                return Err(format!("name not usable in a package: {n:?}"));
            }
            compact(&mut out, n.len() as i32 + 1);
            out.extend_from_slice(n.as_bytes());
            out.push(0);
            out.extend_from_slice(&flags.to_le_bytes());
        }
        let mut serial = Vec::new();
        for (_, text) in &self.sounds {
            let start = out.len();
            compact(&mut out, none);
            compact(&mut out, uhx);
            let skip = out.len();
            out.extend_from_slice(&[0; 4]);
            compact(&mut out, text.len() as i32);
            out.extend_from_slice(text.as_bytes());
            let end = out.len() as u32;
            out[skip..skip + 4].copy_from_slice(&end.to_le_bytes());
            serial.push((start, out.len() - start));
        }
        let imports_at = out.len();
        compact(&mut out, core);
        compact(&mut out, class);
        out.extend_from_slice(&(-2i32).to_le_bytes());
        compact(&mut out, sound);
        compact(&mut out, core);
        compact(&mut out, package);
        out.extend_from_slice(&0i32.to_le_bytes());
        compact(&mut out, engine);
        let exports_at = out.len();
        for ((name, _), (offset, size)) in self.sounds.iter().zip(&serial) {
            compact(&mut out, -1);
            compact(&mut out, 0);
            out.extend_from_slice(&0i32.to_le_bytes());
            compact(&mut out, *name as i32);
            out.extend_from_slice(&EXPORT_FLAGS.to_le_bytes());
            compact(&mut out, *size as i32);
            compact(&mut out, *offset as i32);
        }
        for (i, v) in [self.names.len(), names_at, self.sounds.len(), exports_at, 2, imports_at].iter().enumerate() {
            out[table + 4 * i..table + 4 * i + 4].copy_from_slice(&(*v as u32).to_le_bytes());
        }
        Ok(out)
    }
}

/// Unreal compact index.
pub fn compact(out: &mut Vec<u8>, v: i32) {
    let mut a = v.unsigned_abs();
    let mut b = (a & 0x3F) as u8;
    if v < 0 {
        b |= 0x80;
    }
    a >>= 6;
    if a != 0 {
        b |= 0x40;
    }
    out.push(b);
    while a != 0 {
        let mut c = (a & 0x7F) as u8;
        a >>= 7;
        if a != 0 {
            c |= 0x80;
        }
        out.push(c);
    }
}
