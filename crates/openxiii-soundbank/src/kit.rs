//! The sound kit folder of a map maker: a settings file (`soundbank.txt`) and the sound files.
//! It is turned into the map's bank `Sounds\PC\<Title>.hxc` (a copy of a level bank of the game,
//! plus the sounds) and the sound package `Sounds\<Package>.uax` (one Sound per file, to pick in
//! XIIIEd's Sound browser), written in the kit folder's `Output` folder.

use crate::hxc::{self, NewSound};
use crate::uax::{self, SoundPackage};
use openxiii_assets::hx::Cuuid;
use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub const SETTINGS: &str = "soundbank.txt";
pub const OUTPUT: &str = "Output";

/// Upper byte of every identifier this tool makes (none of the game's 12 237 bank identifiers
/// starts with it; each new one is also checked against all the game's banks).
pub const ID_MARK: u32 = 0xD0;

/// One line of the sound list.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundLine {
    pub file: String,
    pub looped: bool,
    pub positioned: bool,
    /// Percent of the recorded level.
    pub volume: f32,
    pub line: usize,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings {
    pub title: String,
    pub base: String,
    pub package: String,
    pub game: Option<PathBuf>,
    pub sounds: Vec<SoundLine>,
}

/// Reads `soundbank.txt`: `Key = value` lines (Title, BaseBank, Package, Game), and one line per
/// sound: the file name (in quotes if it has spaces), then `loop`, `2d`, `volume=<percent>` in
/// any order. `#` starts a note.
pub fn parse_settings(text: &str) -> Result<Settings, String> {
    let mut s = Settings::default();
    for (n, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if let Some((k, v)) = line.split_once('=').filter(|(k, _)| !k.trim().contains(char::is_whitespace) && !k.trim().contains('.')) {
            let v = v.trim().trim_matches('"').to_string();
            match k.trim().to_ascii_lowercase().as_str() {
                "title" => s.title = v,
                "basebank" => s.base = v,
                "package" => s.package = v,
                "game" => s.game = Some(PathBuf::from(v)),
                other => return Err(format!("line {}: unknown setting \"{other}\" (use Title, BaseBank, Package or Game)", n + 1)),
            }
            continue;
        }
        let (file, rest) = if let Some(r) = line.strip_prefix('"') {
            let end = r.find('"').ok_or_else(|| format!("line {}: closing quote missing", n + 1))?;
            (r[..end].to_string(), &r[end + 1..])
        } else {
            let end = line.find(char::is_whitespace).unwrap_or(line.len());
            (line[..end].to_string(), &line[end..])
        };
        let mut sound = SoundLine { file, looped: false, positioned: true, volume: 100.0, line: n + 1 };
        for word in rest.split_whitespace() {
            let w = word.to_ascii_lowercase();
            if w == "loop" {
                sound.looped = true;
            } else if w == "2d" {
                sound.positioned = false;
            } else if w == "3d" {
                sound.positioned = true;
            } else if let Some(v) = w.strip_prefix("volume=") {
                let v: f32 = v.trim_end_matches('%').parse().map_err(|_| format!("line {}: volume must be a number (percent): {word}", n + 1))?;
                if !(0.0..=400.0).contains(&v) {
                    return Err(format!("line {}: volume must be between 0 and 400 (percent): {word}", n + 1));
                }
                sound.volume = v;
            } else {
                return Err(format!("line {}: unknown word \"{word}\" (use loop, 2d or volume=<percent>)", n + 1));
            }
        }
        s.sounds.push(sound);
    }
    for (what, v) in [("Title", &s.title), ("BaseBank", &s.base), ("Package", &s.package)] {
        if v.is_empty() {
            return Err(format!("the setting {what} is missing in {SETTINGS}"));
        }
    }
    check_name("Package", &s.package)?;
    if s.title.contains(|c: char| matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')) {
        return Err(format!("Title \"{}\" cannot be a file name", s.title));
    }
    for forbidden in ["fix", "defaultmulti"] {
        if s.title.eq_ignore_ascii_case(forbidden) {
            return Err(format!("Title cannot be \"{}\": the game uses that bank for every level", s.title));
        }
    }
    if s.sounds.is_empty() {
        return Err(format!("no sound listed in {SETTINGS}"));
    }
    Ok(s)
}

fn check_name(what: &str, n: &str) -> Result<(), String> {
    if n.is_empty() || n.len() > 60 || !n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(format!("{what} \"{n}\": use only letters, digits and _ (at most 60)"));
    }
    Ok(())
}

/// Name of the Sound made from a file: the file name without extension, characters other than
/// letters, digits and _ replaced by _.
pub fn sound_name(file: &str) -> String {
    let stem = Path::new(file).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let n: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    n.chars().take(60).collect()
}

fn fnv64(b: &[u8]) -> u64 {
    b.iter().fold(0xCBF2_9CE4_8422_2325u64, |h, &c| (h ^ c as u64).wrapping_mul(0x100_0000_01B3))
}

/// Identifiers of a sound (its resource, its wave): from its name only, so a sound keeps the same
/// identifier when the list or the base bank changes (a map already using it stays right).
pub fn sound_ids(name: &str) -> (Cuuid, Cuuid) {
    let id = |salt: &str| {
        let h = fnv64(format!("{}{salt}", name.to_ascii_lowercase()).as_bytes());
        Cuuid((ID_MARK << 24) | ((h >> 32) as u32 & 0x00FF_FFFF), h as u32)
    };
    (id(""), id("/wave"))
}

/// Decoded sound file: rate, channels, 16-bit samples.
pub fn decode(path: &Path) -> Result<(u32, u16, Vec<i16>), String> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let shown = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let (rate, channels, samples) = match ext.as_str() {
        "wav" => {
            let mut r = hound::WavReader::open(path).map_err(|e| format!("{shown}: {e}"))?;
            let spec = r.spec();
            let samples: Result<Vec<i16>, _> = match (spec.sample_format, spec.bits_per_sample) {
                (hound::SampleFormat::Float, _) => r.samples::<f32>().map(|s| s.map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16)).collect(),
                (hound::SampleFormat::Int, 8) => r.samples::<i8>().map(|s| s.map(|v| (v as i16) << 8)).collect(),
                (hound::SampleFormat::Int, 16) => r.samples::<i16>().collect(),
                (hound::SampleFormat::Int, b) => r.samples::<i32>().map(|s| s.map(|v| if b > 16 { (v >> (b as u32 - 16)) as i16 } else { (v << (16 - b as u32)) as i16 })).collect(),
            };
            (spec.sample_rate, spec.channels, samples.map_err(|e| format!("{shown}: {e}"))?)
        }
        "ogg" => {
            let f = std::fs::File::open(path).map_err(|e| format!("{shown}: {e}"))?;
            let mut r = lewton::inside_ogg::OggStreamReader::new(f).map_err(|e| format!("{shown}: {e}"))?;
            let (rate, channels) = (r.ident_hdr.audio_sample_rate, r.ident_hdr.audio_channels as u16);
            let mut samples = Vec::new();
            while let Some(p) = r.read_dec_packet_itl().map_err(|e| format!("{shown}: {e}"))? {
                samples.extend(p);
                if samples.len() > 48_000 * 2 * 600 {
                    return Err(format!("{shown}: longer than 10 minutes"));
                }
            }
            (rate, channels, samples)
        }
        _ => return Err(format!("{shown}: only .wav and .ogg files can be used")),
    };
    if channels == 0 || channels > 2 {
        return Err(format!("{shown}: {channels} channels; only mono and stereo sounds can be used"));
    }
    if !(4_000..=96_000).contains(&rate) {
        return Err(format!("{shown}: sample rate {rate} Hz; use 8000 to 48000 Hz"));
    }
    if samples.len() < channels as usize {
        return Err(format!("{shown}: no sound in the file"));
    }
    Ok((rate, channels, samples))
}

/// Mono samples: the two channels averaged.
pub fn to_mono(samples: &[i16]) -> Vec<i16> {
    samples.chunks_exact(2).map(|c| ((c[0] as i32 + c[1] as i32) / 2) as i16).collect()
}

/// Identifiers of the index of a bank file (read without loading the whole file).
pub fn bank_ids(path: &Path) -> Result<Vec<Cuuid>, String> {
    let mut f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut w = [0u8; 4];
    f.read_exact(&mut w).map_err(|e| format!("{}: {e}", path.display()))?;
    let index = u32::from_le_bytes(w) as u64;
    f.seek(SeekFrom::Start(index)).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut rest = Vec::new();
    f.read_to_end(&mut rest).map_err(|e| format!("{}: {e}", path.display()))?;
    let bad = || format!("{}: not a sound bank", path.display());
    let u = |b: &[u8], p: usize| -> Option<u32> { b.get(p..p + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap())) };
    if rest.get(0..4) != Some(b"INDX") {
        return Err(bad());
    }
    let count = u(&rest, 8).ok_or_else(bad)?;
    let mut p = 12;
    let mut out = Vec::new();
    for _ in 0..count {
        let n = u(&rest, p).ok_or_else(bad)? as usize;
        p += 4 + n;
        out.push(Cuuid(u(&rest, p).ok_or_else(bad)?, u(&rest, p + 4).ok_or_else(bad)?));
        p += 20;
        p += 4 + 8 * u(&rest, p).ok_or_else(bad)? as usize;
        p += 4 + 16 * u(&rest, p).ok_or_else(bad)? as usize;
    }
    Ok(out)
}

/// A XIII folder: System\Engine.u and Sounds\PC.
pub fn is_game(dir: &Path) -> bool {
    dir.join("System").join("Engine.u").is_file() && dir.join("Sounds").join("PC").is_dir()
}

/// The XIII folder: the Game setting, else a folder above the kit folder or the tool, else the
/// one OpenXIII was given (%APPDATA%\OpenXIII\OpenXIII.ini, GameDir=).
pub fn find_game(settings: &Settings, kit: &Path, exe: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(g) = &settings.game {
        let g = if g.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("System")) { g.parent().unwrap_or(g).to_path_buf() } else { g.clone() };
        return if is_game(&g) { Ok(g) } else { Err(format!("Game = {}: this is not a XIII folder (no System\\Engine.u or Sounds\\PC)", g.display())) };
    }
    for start in [Some(kit), exe] {
        if let Some(d) = start.and_then(|s| s.ancestors().find(|d| is_game(d))) {
            return Ok(d.to_path_buf());
        }
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        if let Ok(t) = std::fs::read_to_string(Path::new(&appdata).join("OpenXIII").join("OpenXIII.ini")) {
            if let Some(d) = t.lines().find_map(|l| l.trim().strip_prefix("GameDir=")).map(|d| PathBuf::from(d.trim())) {
                if is_game(&d) {
                    return Ok(d);
                }
            }
        }
    }
    Err(format!("XIII folder not found: add a line Game = <your XIII folder> to {SETTINGS}"))
}

/// What a run made.
#[derive(Debug, Default)]
pub struct Report {
    pub bank: PathBuf,
    pub package: PathBuf,
    pub lines: Vec<String>,
}

/// Makes the bank and the package from a kit folder. Writes only in `<kit>\Output`, and refuses
/// an Output folder inside the game folder.
pub fn run(kit: &Path, exe: Option<&Path>) -> Result<Report, String> {
    let text = std::fs::read_to_string(kit.join(SETTINGS)).map_err(|e| format!("{}: {e}", kit.join(SETTINGS).display()))?;
    let settings = parse_settings(&text)?;
    let game = find_game(&settings, kit, exe)?;
    let output = kit.join(OUTPUT);
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    if canon(kit).starts_with(canon(&game)) {
        return Err(format!("the kit folder is inside the XIII folder ({}): move it elsewhere (for example in Documents), so the tool never writes in the game", game.display()));
    }
    let banks = game.join("Sounds").join("PC");
    let mut report = Report::default();
    report.lines.push(format!("XIII folder: {}", game.display()));

    // Base bank: a level bank of the game (by name), or a .hxc file given by its path.
    let base_path = if settings.base.to_ascii_lowercase().ends_with(".hxc") { kit.join(&settings.base) } else { banks.join(format!("{}.hxc", settings.base)) };
    let base = std::fs::read(&base_path).map_err(|e| format!("base bank {}: {e}", base_path.display()))?;
    let base_ids = bank_ids(&base_path)?;
    if base_ids.iter().any(|c| c.0 >> 24 == ID_MARK) {
        return Err(format!("the base bank {} already holds sounds made by this tool: choose a bank of a game level (for example Plage01)", base_path.display()));
    }
    report.lines.push(format!("Base bank: {} ({} entries)", base_path.display(), base_ids.len()));

    // The title's bank: a game level's own bank is never replaced (only a bank made by this tool).
    let existing = banks.join(format!("{}.hxc", settings.title));
    if existing.is_file() {
        let ours = bank_ids(&existing).map(|ids| ids.iter().any(|c| c.0 >> 24 == ID_MARK)).unwrap_or(false);
        if !ours {
            return Err(format!("Title \"{}\": the game already has a bank of that name. Give your map its own Title (LevelInfo > Title in XIIIEd) and use it here", settings.title));
        }
    }

    // Identifiers already used by the game's banks (base excepted: checked by hxc::add_sounds).
    let mut used: HashSet<Cuuid> = HashSet::new();
    if let Ok(entries) = std::fs::read_dir(&banks) {
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("hxc")) && !p.file_stem().is_some_and(|s| s.to_string_lossy().eq_ignore_ascii_case(&settings.title)) {
                used.extend(bank_ids(&p).unwrap_or_default());
            }
        }
    }

    let mut sounds = Vec::new();
    let mut names: HashSet<String> = HashSet::new();
    for line in &settings.sounds {
        let name = sound_name(&line.file);
        if name.is_empty() {
            return Err(format!("line {}: no usable name in \"{}\"", line.line, line.file));
        }
        if !names.insert(name.to_ascii_lowercase()) {
            return Err(format!("line {}: two sounds would be called {name}; rename one of the files", line.line));
        }
        let (rate, mut channels, mut samples) = decode(&kit.join(&line.file)).map_err(|e| format!("line {}: {e}", line.line))?;
        let mut notes = Vec::new();
        if line.positioned && channels == 2 {
            samples = to_mono(&samples);
            channels = 1;
            notes.push("made mono (a sound placed in the level must be mono)");
        }
        let (resource, wave) = sound_ids(&name);
        for id in [resource, wave] {
            if used.contains(&id) {
                return Err(format!("line {}: the identifier of {name} is already used by a game bank; rename the file", line.line));
            }
        }
        let seconds = samples.len() as f32 / channels as f32 / rate as f32;
        report.lines.push(format!(
            "{name}: {} Hz, {}, {:.2} s, {}{}, volume {}%{}  -> label {}",
            rate,
            if channels == 1 { "mono" } else { "stereo" },
            seconds,
            if line.positioned { "3D" } else { "2D" },
            if line.looped { ", loop" } else { "" },
            line.volume,
            if notes.is_empty() { String::new() } else { format!(" ({})", notes.join(", ")) },
            uax::cuuid_text(resource),
        ));
        sounds.push(NewSound { name, resource, wave, channels, rate, samples, volume_db: hxc::volume_db(line.volume / 100.0), flags: hxc::flags(line.looped, line.positioned) });
    }

    let bank = hxc::add_sounds(&base, &sounds)?;
    let list: Vec<(String, Cuuid)> = sounds.iter().map(|s| (s.name.clone(), s.resource)).collect();
    let mut guid = [0u8; 16];
    let h1 = fnv64(format!("{}|{:?}", settings.package, list).as_bytes());
    let h2 = fnv64(format!("{:?}|{}", list, settings.package).as_bytes());
    guid[..8].copy_from_slice(&h1.to_le_bytes());
    guid[8..].copy_from_slice(&h2.to_le_bytes());
    let package = SoundPackage::new(&settings.package, &list, guid).write()?;

    let out_banks = output.join("Sounds").join("PC");
    std::fs::create_dir_all(&out_banks).map_err(|e| format!("{}: {e}", out_banks.display()))?;
    report.bank = out_banks.join(format!("{}.hxc", settings.title));
    report.package = output.join("Sounds").join(format!("{}.uax", settings.package));
    std::fs::write(&report.bank, &bank).map_err(|e| format!("{}: {e}", report.bank.display()))?;
    std::fs::write(&report.package, &package).map_err(|e| format!("{}: {e}", report.package.display()))?;
    report.lines.push(format!("Written: {} ({} bytes)", report.bank.display(), bank.len()));
    report.lines.push(format!("Written: {} ({} bytes)", report.package.display(), package.len()));
    Ok(report)
}
