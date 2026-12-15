//! Game sounds ready to play: a map's HX banks (and the shared Fix bank), PCM samples
//! decoded on demand, package Sound objects resolved to their HX resource.

use crate::hx::{Codec, Cuuid, HxBank, Location};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Interleaved 16-bit PCM samples.
#[derive(Debug, Clone)]
pub struct Pcm {
    pub rate: u32,
    pub channels: u16,
    pub samples: Vec<i16>,
}

struct BankFile {
    path: PathBuf,
    data: Vec<u8>,
    bank: HxBank,
}

pub struct SoundSet {
    banks: Vec<BankFile>,
    /// Resource (CPCWavResData) -> (bank, waves: (index, language)).
    resources: HashMap<Cuuid, (usize, Vec<(usize, Option<String>)>)>,
    /// Sound program (CProgramResData) -> resources it uses.
    programs: HashMap<Cuuid, Vec<Cuuid>>,
    cache: HashMap<(Cuuid, usize), Option<std::sync::Arc<Pcm>>>,
    /// Wave (`CPCWaveFileIdObj`) → (bank, wave index).
    wave_index: HashMap<Cuuid, (usize, usize)>,
    /// Preferred voice language ("fr", "en"…).
    pub language: String,
}

impl SoundSet {
    /// Loads banks `names` (without extension) from `<game>/Sounds/PC`.
    pub fn load(game: &Path, names: &[&str]) -> SoundSet {
        let parts: Vec<(&str, Option<&std::collections::HashSet<Cuuid>>)> = names.iter().map(|n| (*n, None)).collect();
        Self::load_parts(game, &parts)
    }

    /// `load`, where a bank given with a set keeps only those waves (the engine loaded only some
    /// of its sounds): their bytes are copied out and the rest of the file is let go.
    pub fn load_parts(game: &Path, names: &[(&str, Option<&std::collections::HashSet<Cuuid>>)]) -> SoundSet {
        let dir = openxiii_package::sounds_dir(game);
        let mut set = SoundSet {
            banks: Vec::new(),
            resources: HashMap::new(),
            programs: HashMap::new(),
            cache: HashMap::new(),
            wave_index: HashMap::new(),
            language: "fr".into(),
        };
        for &(name, keep) in names {
            let path = openxiii_package::bank_file(game, name);
            let _ = &dir;
            let Ok(mut data) = std::fs::read(&path) else {
                continue;
            };
            let Ok(mut bank) = HxBank::parse_with_path(&data, &path) else {
                continue;
            };
            if let Some(keep) = keep {
                bank.waves.retain(|w| keep.contains(&w.cuuid));
                let mut part = Vec::new();
                for w in &mut bank.waves {
                    if let Location::Internal { offset, size } = &mut w.location {
                        let Some(bytes) = data.get(*offset as usize..(*offset + *size) as usize) else { continue };
                        *offset = part.len() as u32;
                        part.extend_from_slice(bytes);
                    }
                }
                data = part;
            }
            let b = set.banks.len();
            for (i, w) in bank.waves.iter().enumerate() {
                set.wave_index.entry(w.cuuid).or_insert((b, i));
                if let Some(r) = w.resource {
                    let entry = set.resources.entry(r).or_insert((b, Vec::new()));
                    if entry.0 == b {
                        entry.1.push((i, w.language.clone()));
                    }
                }
            }
            for e in bank.entries.iter().filter(|e| e.class == "CProgramResData") {
                set.programs.entry(e.cuuid).or_insert_with(|| e.links.clone());
            }
            set.banks.push(BankFile { path, data, bank });
        }
        set
    }

    pub fn len(&self) -> usize {
        self.resources.len() + self.programs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Number of samples (frames × channels) of a wave, from its header, without decoding it.
    pub fn wave_samples(&self, wave: Cuuid) -> Option<u64> {
        let &(b, i) = self.wave_index.get(&wave)?;
        let bank = &self.banks[b];
        let w = &bank.bank.waves[i];
        Some(wave_length(&bank.path, &bank.data, w).0 * w.channels.max(1) as u64)
    }

    /// Wave decoded elsewhere (prewarming): stored in the `pcm_wave` cache if not already there.
    pub fn insert_wave(&mut self, wave: Cuuid, pcm: Option<std::sync::Arc<Pcm>>) {
        self.cache.entry((wave, usize::MAX)).or_insert(pcm);
    }

    /// Wave already in the `pcm_wave` cache (decoded or missing).
    pub fn has_wave(&self, wave: Cuuid) -> bool {
        self.cache.contains_key(&(wave, usize::MAX))
    }

    /// Waves of the loaded banks (CUUID of `CPCWaveFileIdObj`), in a stable order.
    pub fn waves(&self) -> Vec<Cuuid> {
        let mut v: Vec<(usize, usize, Cuuid)> = self.wave_index.iter().map(|(c, &(b, i))| (b, i, *c)).collect();
        v.sort_unstable_by_key(|e| (e.0, e.1));
        v.into_iter().map(|e| e.2).collect()
    }

    /// Samples of sound `id` (resource or program). For a program, `choice` picks among
    /// the sounds it uses (approximation: the HX program interpreter is not written yet).
    pub fn pcm(&mut self, id: Cuuid, choice: usize) -> Option<std::sync::Arc<Pcm>> {
        let resource = match self.programs.get(&id) {
            Some(links) => {
                let usable: Vec<Cuuid> = links.iter().copied().filter(|l| self.resources.contains_key(l)).collect();
                if usable.is_empty() {
                    return None;
                }
                usable[choice % usable.len()]
            }
            None => id,
        };
        if let Some(p) = self.cache.get(&(resource, 0)) {
            return p.clone();
        }
        let pcm = self.decode(resource).map(std::sync::Arc::new);
        self.cache.insert((resource, 0), pcm.clone());
        pcm
    }

    /// Samples of a wave (`CPCWaveFileIdObj`) by its CUUID.
    pub fn pcm_wave(&mut self, wave: Cuuid) -> Option<std::sync::Arc<Pcm>> {
        let key = (wave, usize::MAX);
        if let Some(p) = self.cache.get(&key) {
            return p.clone();
        }
        let pcm = self.wave_index.get(&wave).copied().and_then(|(b, i)| self.decode_wave(b, i)).map(std::sync::Arc::new);
        self.cache.insert(key, pcm.clone());
        pcm
    }

    fn decode(&self, resource: Cuuid) -> Option<Pcm> {
        let (b, waves) = self.resources.get(&resource)?;
        // Variant in the desired language, otherwise without language, otherwise the first.
        let pick =
            waves.iter().find(|(_, l)| l.as_deref() == Some(self.language.as_str())).or_else(|| waves.iter().find(|(_, l)| l.is_none())).or(waves.first())?;
        self.decode_wave(*b, pick.0)
    }

    fn decode_wave(&self, b: usize, index: usize) -> Option<Pcm> {
        let bank = &self.banks[b];
        let mut ch = openxiii_package::loadings::start_value(openxiii_package::loadings::SOUND);
        ch.name_value(|| format!("{}#{index}", bank.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
        let w = &bank.bank.waves[index];
        let bytes: Vec<u8> = match &w.location {
            Location::Internal { offset, size } => bank.data.get(*offset as usize..(*offset + *size) as usize)?.to_vec(),
            Location::External { resource, offset, size } => {
                use std::io::{Read, Seek, SeekFrom};
                let mut f = open_external(&bank.path, resource)?;
                f.seek(SeekFrom::Start(*offset as u64)).ok()?;
                let mut buf = vec![0u8; *size as usize];
                f.read_exact(&mut buf).ok()?;
                buf
            }
        };
        match w.codec {
            Codec::Pcm16 => Some(Pcm {
                rate: w.sample_rate,
                channels: w.channels.max(1),
                samples: bytes.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect(),
            }),
            Codec::UbiAdpcm => {
                // Fills the wave through HX's stream reader: ump3 block duration,
                // 512-frame chunks and the first-read adjustments.
                let h = crate::ubi_adpcm::read_header(&bytes).ok()?;
                let ch = w.channels.max(1) as usize;
                let frames = w.ump3.map_or(h.sample_count as usize / h.channels.max(1) as usize, |u| u.1 as usize);
                let mut decoder = crate::ubi_stream::StreamDecoder::new(Box::new(std::io::Cursor::new(bytes)), ch);
                // Decoded for the sound output, cached, at a time of its own: not one of the
                // logic's decoders, so freeing it leaves nothing for them (`left_header`).
                decoder.leaves_header = false;
                let mut samples = vec![0; frames * ch];
                let mut got = 0;
                while got < frames {
                    let chunk = (frames - got).min(0x200);
                    let (r, k) = decoder.read(&mut samples[got * ch..(got + chunk) * ch], chunk);
                    got += k;
                    if r == 4 || k == 0 {
                        break;
                    }
                }
                crate::ubi_adpcm::tweaks_first_read(&mut samples, ch, got);
                Some(Pcm { rate: w.sample_rate, channels: ch as u16, samples })
            }
            Codec::Psx => {
                let ch = w.channels.max(1);
                Some(Pcm { rate: w.sample_rate, channels: ch, samples: decode_psx(&bytes, ch as usize) })
            }
            _ => None,
        }
    }
}

/// PlayStation ADPCM (VAG): 16-byte frames (shift and filter, flags, 28 four-bit samples, low
/// nibble first); several channels alternate frame by frame (the PS2 banks' streams).
pub fn decode_psx(data: &[u8], channels: usize) -> Vec<i16> {
    let channels = channels.max(1);
    let frames = data.len() / 16 / channels;
    let mut out = vec![0i16; frames * 28 * channels];
    for c in 0..channels {
        let mut state = (0i32, 0i32);
        for f in 0..frames {
            let p = (f * channels + c) * 16;
            for (i, s) in decode_psx_frame(&data[p..p + 16], &mut state).into_iter().enumerate() {
                out[(f * 28 + i) * channels + c] = s;
            }
        }
    }
    out
}

/// One 16-byte PS ADPCM frame: 28 samples, with the channel's filter state (s1, s2).
pub fn decode_psx_frame(frame: &[u8], state: &mut (i32, i32)) -> Vec<i16> {
    const F: [(i32, i32); 5] = [(0, 0), (60, 0), (115, -52), (98, -55), (122, -60)];
    let shift = (frame[0] & 15) as i32;
    let filter = ((frame[0] >> 4) as usize).min(4);
    let (mut s1, mut s2) = *state;
    let mut out = Vec::with_capacity(28);
    for i in 0..28 {
        let byte = frame[2 + i / 2];
        let mut n = ((byte >> (4 * (i & 1))) & 15) as i32;
        if n >= 8 {
            n -= 16;
        }
        let s = (((n << 12) >> shift) + ((s1 * F[filter].0 + s2 * F[filter].1) >> 6)).clamp(-32768, 32767);
        s2 = s1;
        s1 = s;
        out.push(s as i16);
    }
    *state = (s1, s2);
    out
}

/// The external file of a wave (a bank's stream, ".\plage01.hsc"), next to the bank: the name after
/// its last `\` or `/` (the banks write Windows paths), looked up without regard to case, as
/// Windows opens it (the files are "Plage01.hsc").
fn open_external(bank_path: &Path, resource: &str) -> Option<std::fs::File> {
    let name = resource.rsplit(['\\', '/']).next()?;
    let dir = bank_path.parent()?;
    // Mods build: a classic mod's stream read instead of the game's.
    if let Some(file) = openxiii_package::overlay::get().and_then(|o| o.replacement(&dir.join(name))) {
        return std::fs::File::open(file).ok();
    }
    std::fs::File::open(dir.join(name)).ok().or_else(|| {
        let found = std::fs::read_dir(dir).ok()?.flatten().find(|e| e.file_name().to_str().is_some_and(|f| f.eq_ignore_ascii_case(name)))?;
        std::fs::File::open(found.path()).ok()
    })
}

/// Duration of a wave in frames and its sample rate, without decoding it (Ubi ADPCM header read if needed
/// from the external file next to bank `bank_path`).
pub fn wave_length(bank_path: &Path, data: &[u8], w: &crate::hx::Wave) -> (u64, u32) {
    let channels = w.channels.max(1) as u64;
    let size = match &w.location {
        Location::Internal { size, .. } | Location::External { size, .. } => *size as u64,
    };
    match w.codec {
        Codec::Pcm16 => (size / (2 * channels), w.sample_rate),
        Codec::Psx => (size / (16 * channels) * 28, w.sample_rate),
        Codec::UbiAdpcm => {
            let head: Option<Vec<u8>> = match &w.location {
                Location::Internal { offset, .. } => data.get(*offset as usize..*offset as usize + 0x30).map(|b| b.to_vec()),
                Location::External { resource, offset, .. } => (|| {
                    use std::io::{Read, Seek, SeekFrom};
                    let mut f = open_external(bank_path, resource)?;
                    f.seek(SeekFrom::Start(*offset as u64)).ok()?;
                    let mut buf = vec![0u8; 0x30];
                    f.read_exact(&mut buf).ok()?;
                    Some(buf)
                })(),
            };
            match head.and_then(|h| crate::ubi_adpcm::read_header(&h).ok()) {
                Some(h) => (h.sample_count as u64 / h.channels.max(1) as u64, w.sample_rate),
                None => (0, w.sample_rate),
            }
        }
        _ => (0, w.sample_rate),
    }
}

/// CUUID of the HX resource of a Sound object ("Package.Group.Sound").
pub fn sound_id(library: &mut openxiii_package::library::Library, path: &str) -> Option<Cuuid> {
    let (loaded, index) = library.resolve(path)?;
    if loaded.package.export_class(index) != "Sound" {
        return None;
    }
    crate::hx::sound_reference(&loaded.package, &loaded.data, index).ok()?.1
}
