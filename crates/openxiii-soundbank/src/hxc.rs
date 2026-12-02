//! Writing sounds into an HX level bank (`.hxc`), the format read by HXAudio's bank loader
//! and by `openxiii_assets::hx`.
//!
//! A bank is a u32 index position, the records one after the other from byte 4, then the index:
//! "INDX", type 2, entry count, entries (class, CUUID, record position and size, a zero word,
//! links, languages). New sounds are added after the base bank's last record; the base bank's
//! records and index entries are copied byte for byte, so every sound already in it reads and
//! plays exactly as before.
//!
//! Each new sound is two records, written like the game's own internal PCM sounds:
//! - `CPCWaveFileIdObj` (CWaveFileIdObj::Read): version 3, gain 0 dB, mode 0
//!   (samples inside the bank), then a RIFF with a PCM "fmt " and the "data" chunk;
//! - `CPCWavResData`: version 5, name, volume in dB, the word at +0x50
//!   (0.5 in every game sound), pitch 1, option bits, the wave's CUUID, two zero words. Its index
//!   entry links to the wave.

use openxiii_assets::hx::Cuuid;

/// Option bits of a `CPCWavResData` (+0x54).
pub const FLAG_LOOP: u8 = 1;
pub const FLAG_STOPPABLE: u8 = 4;
pub const FLAG_POSITIONED: u8 = 8;
pub const FLAG_PAN: u8 = 0x10;

/// Option bits as the game's banks combine them: 0x1C (placed in the level) and 0x14 (not
/// placed), plus the loop bit (0x1D, 0x15): 6 571 of the 11 943 game sounds use one of these.
pub fn flags(looped: bool, positioned: bool) -> u8 {
    let mut f = FLAG_STOPPABLE | FLAG_PAN;
    if positioned {
        f |= FLAG_POSITIONED;
    }
    if looped {
        f |= FLAG_LOOP;
    }
    f
}

/// Volume of HXAudio in dB for a linear factor: the driver gain is e^(0.15 × dB).
pub fn volume_db(factor: f32) -> f32 {
    if factor <= 0.0 {
        -100.0
    } else {
        factor.ln() / 0.15
    }
}

/// A sound to add.
#[derive(Debug, Clone)]
pub struct NewSound {
    /// Name of the `CPCWavResData` (the game uses the Sound's name).
    pub name: String,
    /// CUUID of the `CPCWavResData`: the one a Sound object of a package points to.
    pub resource: Cuuid,
    /// CUUID of its `CPCWaveFileIdObj`.
    pub wave: Cuuid,
    pub channels: u16,
    pub rate: u32,
    /// 16-bit samples, channels interleaved.
    pub samples: Vec<i16>,
    pub volume_db: f32,
    pub flags: u8,
}

fn u32le(v: u32) -> [u8; 4] {
    v.to_le_bytes()
}

fn push_str(out: &mut Vec<u8>, s: &[u8]) {
    out.extend_from_slice(&u32le(s.len() as u32));
    out.extend_from_slice(s);
}

fn push_cuuid(out: &mut Vec<u8>, c: Cuuid) {
    out.extend_from_slice(&u32le(c.0));
    out.extend_from_slice(&u32le(c.1));
}

/// RIFF of 16-bit PCM samples as the game's internal waves carry it: "fmt " (16 bytes) then "data".
pub fn riff_pcm16(channels: u16, rate: u32, samples: &[i16]) -> Vec<u8> {
    let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    let mut body = Vec::with_capacity(36 + data.len());
    body.extend_from_slice(b"WAVEfmt ");
    body.extend_from_slice(&u32le(16));
    body.extend_from_slice(&1u16.to_le_bytes());
    body.extend_from_slice(&channels.to_le_bytes());
    body.extend_from_slice(&u32le(rate));
    body.extend_from_slice(&u32le(rate * channels as u32 * 2));
    body.extend_from_slice(&(channels * 2).to_le_bytes());
    body.extend_from_slice(&16u16.to_le_bytes());
    body.extend_from_slice(b"data");
    body.extend_from_slice(&u32le(data.len() as u32));
    body.extend_from_slice(&data);
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&u32le(body.len() as u32));
    out.extend_from_slice(&body);
    out
}

/// `CPCWaveFileIdObj` record of a sound.
pub fn wave_record(s: &NewSound) -> Vec<u8> {
    let mut out = Vec::new();
    push_str(&mut out, b"CPCWaveFileIdObj");
    push_cuuid(&mut out, s.wave);
    out.extend_from_slice(&u32le(3));
    out.extend_from_slice(&0f32.to_le_bytes());
    out.push(0);
    out.extend_from_slice(&riff_pcm16(s.channels, s.rate, &s.samples));
    out
}

/// `CPCWavResData` record of a sound.
pub fn wavres_record(s: &NewSound) -> Vec<u8> {
    let mut out = Vec::new();
    push_str(&mut out, b"CPCWavResData");
    push_cuuid(&mut out, s.resource);
    out.extend_from_slice(&u32le(5));
    push_str(&mut out, s.name.as_bytes());
    out.extend_from_slice(&s.volume_db.to_le_bytes());
    out.extend_from_slice(&0.5f32.to_le_bytes());
    out.extend_from_slice(&1f32.to_le_bytes());
    out.push(s.flags);
    push_cuuid(&mut out, s.wave);
    out.extend_from_slice(&u32le(0));
    out.extend_from_slice(&u32le(0));
    out
}

fn index_entry(out: &mut Vec<u8>, class: &[u8], id: Cuuid, offset: usize, size: usize, links: &[Cuuid]) {
    push_str(out, class);
    push_cuuid(out, id);
    out.extend_from_slice(&u32le(offset as u32));
    out.extend_from_slice(&u32le(size as u32));
    out.extend_from_slice(&u32le(0));
    out.extend_from_slice(&u32le(links.len() as u32));
    for l in links {
        push_cuuid(out, *l);
    }
    out.extend_from_slice(&u32le(0));
}

/// The base bank with the sounds added after its records. Refuses a base that is not a type 2
/// bank whose index ends the file, and a CUUID the base already uses.
pub fn add_sounds(base: &[u8], sounds: &[NewSound]) -> Result<Vec<u8>, String> {
    let bank = openxiii_assets::hx::HxBank::parse(base).map_err(|e| format!("the base bank cannot be read: {e}"))?;
    let index = u32::from_le_bytes(base.get(0..4).ok_or("the base bank is empty")?.try_into().unwrap()) as usize;
    if base.get(index..index + 4) != Some(b"INDX") || bank.index_type != 2 {
        return Err("the base bank's index is not a type 2 \"INDX\" index".into());
    }
    let records_end = bank.entries.iter().map(|e| e.offset as usize + e.size as usize).max().unwrap_or(4);
    if records_end != index {
        return Err(format!("the base bank has {} bytes between its records and its index", index as i64 - records_end as i64));
    }
    for s in sounds {
        for id in [s.resource, s.wave] {
            if bank.entries.iter().any(|e| e.cuuid == id) {
                return Err(format!("identifier {id} of sound {} is already used in the base bank", s.name));
            }
        }
    }
    let mut out = base[..index].to_vec();
    let mut entries = Vec::new();
    for s in sounds {
        let w = wave_record(s);
        index_entry(&mut entries, b"CPCWaveFileIdObj", s.wave, out.len(), w.len(), &[]);
        out.extend_from_slice(&w);
        let r = wavres_record(s);
        index_entry(&mut entries, b"CPCWavResData", s.resource, out.len(), r.len(), &[s.wave]);
        out.extend_from_slice(&r);
    }
    let new_index = out.len();
    out.extend_from_slice(b"INDX");
    out.extend_from_slice(&u32le(2));
    out.extend_from_slice(&u32le((bank.entries.len() + 2 * sounds.len()) as u32));
    out.extend_from_slice(&base[index + 12..]);
    out.extend_from_slice(&entries);
    out[0..4].copy_from_slice(&u32le(new_index as u32));
    Ok(out)
}
