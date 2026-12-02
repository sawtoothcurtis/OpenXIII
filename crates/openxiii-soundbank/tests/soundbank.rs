//! The bank and package writers against the game's own files (OXIII_GAME: a XIII folder; without
//! it the checks that need the game say so and pass) and against OpenXIII's HX engine.

use openxiii_assets::hx::{Codec, Cuuid, HxBank, Location};
use openxiii_soundbank::{hxc, kit, uax};
use std::path::{Path, PathBuf};

fn game() -> Option<PathBuf> {
    let g = PathBuf::from(std::env::var_os("OXIII_GAME")?);
    kit::is_game(&g).then_some(g)
}

fn read_compact(d: &[u8], p: &mut usize) -> i32 {
    let b = d[*p];
    *p += 1;
    let mut v = (b & 0x3F) as i32;
    if b & 0x40 != 0 {
        let mut shift = 6;
        loop {
            let c = d[*p];
            *p += 1;
            v |= ((c & 0x7F) as i32) << shift;
            shift += 7;
            if c & 0x80 == 0 {
                break;
            }
        }
    }
    if b & 0x80 != 0 {
        -v
    } else {
        v
    }
}

#[test]
fn compact_index_round_trip() {
    for v in [0, 1, -1, 63, 64, -64, 8191, 8192, 1 << 20, -(1 << 27), i32::MAX >> 1] {
        let mut out = Vec::new();
        uax::compact(&mut out, v);
        let mut p = 0;
        assert_eq!(read_compact(&out, &mut p), v);
        assert_eq!(p, out.len());
    }
}

#[test]
fn cuuid_text_reads_back() {
    for c in [Cuuid(0x5A21416E, 0x50A2535B), Cuuid(0xD0123456, 0x0000_FFFF), Cuuid(0, 0), Cuuid(u32::MAX, u32::MAX)] {
        let t = uax::cuuid_text(c);
        assert_eq!(t.len(), 18);
        assert_eq!(openxiii_assets::hx::uuid_to_qword(t.as_bytes()), c);
    }
}

/// The game's voice packages (Sounds\<Level>Voices.uax) written again from their names, GUID
/// and Sounds: byte for byte the game's files. A changed label is no longer identical.
#[test]
fn game_sound_packages_rewritten_byte_for_byte() {
    let Some(game) = game() else {
        eprintln!("OXIII_GAME not set: nothing to check");
        return;
    };
    let (mut same, mut checked) = (0, 0);
    let mut entries: Vec<_> = std::fs::read_dir(game.join("Sounds")).unwrap().flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries.iter().filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("uax"))) {
        let data = std::fs::read(path).unwrap();
        let p = openxiii_package::Package::parse(&data).unwrap();
        // Only packages laid out like the voice packages: Sounds at the top, two imports.
        if p.imports.len() != 2 || p.exports.iter().any(|e| e.package != 0 || e.class != -1) {
            continue;
        }
        checked += 1;
        let sounds: Vec<(usize, String)> = p
            .exports
            .iter()
            .map(|e| {
                let mut q = e.serial_offset as usize;
                read_compact(&data, &mut q);
                read_compact(&data, &mut q);
                q += 4;
                let n = read_compact(&data, &mut q) as usize;
                (e.object_name as usize, String::from_utf8(data[q..q + n].to_vec()).unwrap())
            })
            .collect();
        let mut spec = uax::SoundPackage { guid: p.header.guid, names: p.names.iter().map(|n| (n.name.clone(), n.flags)).collect(), sounds };
        let written = spec.write().unwrap();
        if written == data {
            same += 1;
        } else {
            eprintln!("{} differs", path.display());
        }
        let first = if spec.sounds[0].1.starts_with('0') { "1" } else { "0" };
        spec.sounds[0].1.replace_range(0..1, first);
        assert_ne!(spec.write().unwrap(), data, "negative check: a changed label must change the file");
    }
    eprintln!("{same} of {checked} sound packages written byte for byte");
    assert!(checked >= 30, "only {checked} packages checked");
    assert_eq!(same, checked);
}

fn tone(_rate: u32, channels: u16, frames: usize, seed: i32) -> Vec<i16> {
    (0..frames * channels as usize).map(|i| (((i as i32 * (37 + seed)) % 20000) - 10000) as i16).collect()
}

fn new_sounds() -> Vec<hxc::NewSound> {
    let mk = |name: &str, rate, channels, frames, vol: f32, looped, positioned| {
        let (resource, wave) = kit::sound_ids(name);
        hxc::NewSound { name: name.into(), resource, wave, channels, rate, samples: tone(rate, channels, frames, name.len() as i32), volume_db: hxc::volume_db(vol), flags: hxc::flags(looped, positioned) }
    };
    vec![mk("MyAlarm", 22050, 1, 5000, 0.8, true, true), mk("MyRadio", 44100, 2, 7001, 1.0, false, false), mk("Beep_2", 11025, 1, 333, 0.5, false, true)]
}

fn base_bank(game: &Path) -> Vec<u8> {
    std::fs::read(game.join("Sounds").join("PC").join("Plage01.hxc")).unwrap()
}

/// Plage01 with three sounds added: every entry of the base keeps its record byte for byte and
/// reads the same; the new sounds read back with their samples, rate, channels, loop, placement
/// and volume. Corrupted copies are caught.
#[test]
fn bank_keeps_the_base_and_adds_the_sounds() {
    let Some(game) = game() else {
        eprintln!("OXIII_GAME not set: nothing to check");
        return;
    };
    let base = base_bank(&game);
    let sounds = new_sounds();
    let out = hxc::add_sounds(&base, &sounds).unwrap();
    let before = HxBank::parse(&base).unwrap();
    let after = HxBank::parse(&out).unwrap();
    assert_eq!(after.entries.len(), before.entries.len() + 2 * sounds.len());
    for (a, b) in before.entries.iter().zip(&after.entries) {
        assert_eq!((&a.class, a.cuuid, a.offset, a.size, &a.links, &a.languages), (&b.class, b.cuuid, b.offset, b.size, &b.links, &b.languages));
        let r = a.offset as usize..(a.offset + a.size) as usize;
        assert_eq!(base[r.clone()], out[r], "record {} changed", a.cuuid);
    }
    // Every resource of the base reads the same (OpenXIII's reader of CPCWavResData).
    for e in before.entries.iter().filter(|e| e.class == "CPCWavResData") {
        let x = openxiii_hx::engine::parse_wavres(&base, e.offset as usize).unwrap();
        let y = openxiii_hx::engine::parse_wavres(&out, e.offset as usize).unwrap();
        assert_eq!(format!("{x:?}"), format!("{y:?}"));
    }
    // The identifiers made here sort after all the game's (loading order kept).
    assert!(before.entries.iter().all(|e| e.cuuid.0 >> 24 < kit::ID_MARK));
    for s in &sounds {
        let w = after.waves.iter().find(|w| w.cuuid == s.wave).expect("new wave read");
        assert_eq!((w.codec, w.channels, w.sample_rate, w.bits, w.mode), (Codec::Pcm16, s.channels, s.rate, 16, 0));
        assert_eq!(w.name.as_deref(), Some(s.name.as_str()));
        assert_eq!(w.resource, Some(s.resource));
        let Location::Internal { offset, size } = w.location else { panic!("not internal") };
        let pcm: Vec<i16> = out[offset as usize..(offset + size) as usize].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(pcm, s.samples);
        let e = after.entries.iter().find(|e| e.cuuid == s.resource).unwrap();
        assert_eq!(e.links, vec![s.wave]);
        let r = openxiii_hx::engine::parse_wavres(&out, e.offset as usize).unwrap();
        assert_eq!((r.version, r.name.as_str(), r.flags, r.wave, r.pitch, r.x50, r.x18, r.x1c), (5, s.name.as_str(), s.flags, s.wave, 1.0, 0.5, 0, false));
        assert!((r.volume - s.volume_db).abs() < 1e-6);
    }
    // Negative checks: the same identifier twice is refused; a damaged new record or a damaged
    // base record is seen.
    assert!(hxc::add_sounds(&out, &sounds[..1]).is_err(), "identifier already in the base must be refused");
    let wave_entry = after.entries.iter().find(|e| e.cuuid == sounds[1].wave).unwrap();
    let mut damaged = out.clone();
    let riff = wave_entry.offset as usize + 4 + 16 + 8 + 4 + 4 + 1;
    assert_eq!(&damaged[riff..riff + 4], b"RIFF");
    damaged[riff] = b'X';
    let d = HxBank::parse(&damaged).unwrap();
    assert!(d.waves.iter().all(|w| w.cuuid != sounds[1].wave) && !d.failures.is_empty(), "damaged wave not seen");
    let mut damaged_base = out.clone();
    let first = &before.entries[1];
    damaged_base[first.offset as usize + first.size as usize - 1] ^= 0x55;
    let r = first.offset as usize..(first.offset + first.size) as usize;
    assert_ne!(base[r.clone()], damaged_base[r], "a damaged base record must differ");
}

/// OpenXIII's HX engine loads the new bank as a level bank: the base's resources and waves are the
/// same objects as with the game's bank, the new ones are there, and the CUUID draws of the base's
/// entries come first, unchanged (the new ones only add theirs at the end).
#[test]
fn openxiii_engine_loads_the_bank() {
    let Some(game) = game() else {
        eprintln!("OXIII_GAME not set: nothing to check");
        return;
    };
    let dir = std::env::temp_dir().join(format!("oxiii-soundbank-{}", std::process::id()));
    let pc = dir.join("Sounds").join("PC");
    std::fs::create_dir_all(&pc).unwrap();
    let sounds = new_sounds();
    std::fs::write(pc.join("MyMap.hxc"), hxc::add_sounds(&base_bank(&game), &sounds).unwrap()).unwrap();
    // External wave files of the base are next to it in the game: give the test folder copies.
    for e in std::fs::read_dir(game.join("Sounds").join("PC")).unwrap().flatten() {
        let n = e.file_name().to_string_lossy().to_ascii_lowercase();
        if n.starts_with("plage01") && !n.ends_with(".hxc") {
            std::fs::copy(e.path(), pc.join(e.file_name())).unwrap();
        }
    }
    let mut a = openxiii_hx::engine::Engine::new();
    let mut b = openxiii_hx::engine::Engine::new();
    a.first_cuuid = false;
    b.first_cuuid = false;
    assert_eq!(a.load_banks(&game, &["Plage01"]), ["Plage01"]);
    let seed_a = a.rand_main.seed;
    assert_eq!(b.load_banks(&dir, &["MyMap"]), ["MyMap"]);
    // Draws: the game bank's, then one per new resource and one per new wave.
    let mut s = seed_a;
    for _ in 0..2 * sounds.len() {
        s = s.wrapping_mul(214013).wrapping_add(2531011);
    }
    assert_eq!(b.rand_main.seed, s);
    for (id, r) in &a.registry {
        assert_eq!(format!("{r:?}"), format!("{:?}", b.registry[id]), "resource {id}");
    }
    // Streamed waves name their file: the same file name, in the game's folder or the test's.
    let local = |w: &openxiii_hx::engine::WaveInfo| {
        let mut w = w.clone();
        if let Some(s) = w.source.as_mut() {
            s.path = s.path.file_name().unwrap().into();
        }
        format!("{w:?}")
    };
    for (id, w) in &a.waves {
        assert_eq!(local(w), local(&b.waves[id]), "wave {id}");
    }
    assert_eq!(b.registry.len(), a.registry.len() + sounds.len());
    for s in &sounds {
        let w = &b.waves[&s.wave];
        assert_eq!((w.frames, w.rate, w.channels, w.format_tag, w.streamed), ((s.samples.len() / s.channels as usize) as u64, s.rate, s.channels, 1, false));
        assert!(b.create_object(s.resource).is_some());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_file() {
    let s = kit::parse_settings("Title = MyMap\nBaseBank = Plage01 # music\nPackage = MyMapSounds\n\nalarm.wav loop volume=80\n\"my radio.ogg\" 2d\nbeep.wav\n").unwrap();
    assert_eq!((s.title.as_str(), s.base.as_str(), s.package.as_str()), ("MyMap", "Plage01", "MyMapSounds"));
    assert_eq!(s.sounds.len(), 3);
    assert_eq!((s.sounds[0].looped, s.sounds[0].positioned, s.sounds[0].volume), (true, true, 80.0));
    assert_eq!((s.sounds[1].file.as_str(), s.sounds[1].positioned), ("my radio.ogg", false));
    assert_eq!(kit::sound_name("my radio.ogg"), "my_radio");
    for bad in ["Title = A\nBaseBank = B\nPackage = C\nx.wav fast\n", "Title = A\nBaseBank = B\nx.wav\n", "Title = Fix\nBaseBank = B\nPackage = C\nx.wav\n", "Title = A\nBaseBank = B\nPackage = C D\nx.wav\n", "Title = A\nBaseBank = B\nPackage = C\nx.wav volume=abc\n", "Title = A\nBaseBank = B\nPackage = C\n"] {
        assert!(kit::parse_settings(bad).is_err(), "{bad:?}");
    }
    assert_eq!(kit::sound_ids("Alarm"), kit::sound_ids("alarm"));
    assert_ne!(kit::sound_ids("Alarm"), kit::sound_ids("Alarm2"));
    assert!((hxc::volume_db(0.5) - (0.5f32.ln() / 0.15)).abs() < 1e-6);
}
