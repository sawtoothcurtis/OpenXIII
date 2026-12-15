//! Lockstep co-op: the game's texts each machine simulates with.
//!
//! Every text of a language reaches the screen only, except what the scripts read as logic:
//! DialogueManager's speakers (PawnName names the voice files, which time the dialogue, picks
//! how the voice is played and names an event; their number spawns actors), the levels' Title
//! (part of the voice files' names, compared by Telepherique and GenFlash), the number of a
//! level's objectives and of any list, and whether a text is empty (MapInfo.DisplayGoal,
//! EventItemPick, XIIIItems, the triggers' messages). The "shape" of a language keeps exactly
//! that and drops the words: two copies whose texts of a language have the same shape simulate
//! the same game with them, whatever their sentences say or how long they are.
//!
//! The official languages do not share one shape (a speaker "hfJones" in English is "Jones" in
//! French, Hual02 has 7 objectives in English and 6 in French), so both machines of a session
//! simulate with one language: the host's when the guest has it with the same shape, else
//! English (the .int files every copy has); each machine still shows its own language
//! (`Vm::lockstep_local_text`).

use std::path::Path;

/// Text files of the menus and the platform only (no script of the game's logic reads them):
/// left out of the shape, so that a translation of the menus alone never stops a session.
const DISPLAY_ONLY: &[&str] = &["xidinterf", "gui", "windrv", "window", "editor", "setup", "startup", "manifest", "uweb", "ipdrv", "ubrowser", "d3ddrv", "d3d9drv", "openglrv", "galaxy"];

/// Fields of a structure whose texts are words (only their being empty counts).
const WORDS: &[&str] = &["sentences", "goaltext", "readablename"];

/// The languages whose texts this copy has (Core.<ext> in `system`), lowercase.
pub fn installed_languages(system: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(system)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            n.strip_prefix("core.").filter(|x| !x.is_empty() && *x != "u" && x.chars().all(|c| c.is_ascii_alphanumeric())).map(str::to_string)
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

/// The shape of language `lang`'s texts in `system` (see the module): None when the copy has
/// no text of that language.
pub fn text_shape(system: &Path, lang: &str) -> Option<u64> {
    let lang = lang.to_ascii_lowercase();
    let mut entries: Vec<(String, String, String, String)> = Vec::new();
    let mut found = false;
    for e in std::fs::read_dir(system).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
        let Some(stem) = name.strip_suffix(&format!(".{lang}")) else { continue };
        if stem == "core" {
            found = true;
        }
        if DISPLAY_ONLY.contains(&stem) {
            continue;
        }
        let Ok(bytes) = std::fs::read(e.path()) else { continue };
        let file = crate::config::ConfigFile::parse(&crate::config::decode_file_text(&bytes));
        for (section, pairs) in file.sections() {
            let section = section.to_ascii_lowercase();
            // The last value of a key, as Localize reads it, cut as Localize cuts it.
            let mut last: Vec<(String, &String)> = Vec::new();
            for (k, v) in pairs {
                let k = k.to_ascii_lowercase();
                match last.iter_mut().find(|(x, _)| *x == k) {
                    Some(slot) => slot.1 = v,
                    None => last.push((k, v)),
                }
            }
            for (k, v) in last {
                let v: String = v.chars().take(0x3FF).collect();
                entries.push((stem.to_string(), section.clone(), k.clone(), value_shape(&k, &v)));
            }
        }
    }
    if !found {
        return None;
    }
    entries.sort();
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for (a, b, c, d) in &entries {
        for part in [a, b, c, d] {
            for byte in part.bytes().chain(std::iter::once(0)) {
                h ^= u64::from(byte);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    Some(h)
}

/// The shape of one value: a list or structure keeps its layout, its field names and every
/// value but the words (`WORDS`, and the items of a plain list of texts), which count only as
/// empty or not; a level's Title is kept; any other text counts only as empty or not.
fn value_shape(key: &str, v: &str) -> String {
    let inner = v.strip_prefix('"').and_then(|x| x.strip_suffix('"')).filter(|x| x.starts_with('(')).unwrap_or(v);
    if inner.starts_with('(') && (inner.contains('"') || inner.contains('=')) {
        let chars: Vec<char> = inner.chars().collect();
        return parse(&chars, 0, None).0;
    }
    if key == "title" {
        return format!("T:{v}");
    }
    if v.is_empty() { String::new() } else { "x".into() }
}

/// One value of a list at `i`: "(…)", a quoted text or a bare word, within field `field`.
/// Returns its shape and where it ends. Unbalanced lists end with the value.
fn parse(v: &[char], mut i: usize, field: Option<&str>) -> (String, usize) {
    let n = v.len();
    let word = |text: &str, field: Option<&str>| -> String {
        if field.is_none_or(|f| WORDS.contains(&f)) {
            if text.is_empty() { String::new() } else { "x".into() }
        } else {
            text.to_string()
        }
    };
    while i < n && v[i].is_whitespace() {
        i += 1;
    }
    if i < n && v[i] == '(' {
        i += 1;
        let mut items = Vec::new();
        loop {
            while i < n && (v[i] == ',' || v[i].is_whitespace()) {
                i += 1;
            }
            if i >= n {
                break;
            }
            if v[i] == ')' {
                i += 1;
                break;
            }
            // "Name=" starts a field.
            let mut j = i;
            while j < n && (v[j].is_ascii_alphanumeric() || v[j] == '_') {
                j += 1;
            }
            let mut k = j;
            while k < n && v[k].is_whitespace() {
                k += 1;
            }
            if j > i && !v[i].is_ascii_digit() && k < n && v[k] == '=' {
                let f: String = v[i..j].iter().collect::<String>().to_ascii_lowercase();
                let (s, next) = parse(v, k + 1, Some(&f));
                items.push(format!("{f}={s}"));
                i = next;
            } else {
                let (s, next) = parse(v, i, field);
                items.push(s);
                i = if next > i { next } else { i + 1 };
            }
        }
        return (format!("({})", items.join(",")), i);
    }
    if i < n && v[i] == '"' {
        let mut j = i + 1;
        let mut text = String::new();
        while j < n && v[j] != '"' {
            if v[j] == '\\' && j + 1 < n {
                j += 1;
            }
            text.push(v[j]);
            j += 1;
        }
        return (format!("\"{}\"", word(&text, field)), (j + 1).min(n));
    }
    let mut j = i;
    while j < n && v[j] != ',' && v[j] != ')' {
        j += 1;
    }
    let text: String = v[i..j].iter().collect::<String>().trim().to_string();
    (word(&text, field), j)
}

/// The start of the reason both machines are told when the texts differ.
pub const TEXTS_DIFFER: &str = "the game's texts are modified on one machine";

/// The language both machines simulate with, chosen by the host from its own text language
/// `host` and the shapes of both copies (`ours`, `theirs`: language and shape): the host's when
/// the guest has it with the same shape, else English with the same shape on both. Err: the
/// reason both machines are told.
pub fn session_language(host: &str, ours: &[(String, u64)], theirs: &[(String, u64)]) -> Result<(String, &'static str), String> {
    let host = host.to_ascii_lowercase();
    let shape = |list: &[(String, u64)], lang: &str| list.iter().find(|(l, _)| l.eq_ignore_ascii_case(lang)).map(|x| x.1);
    let ok = |lang: &str| shape(ours, lang).is_some() && shape(ours, lang) == shape(theirs, lang);
    if ok(&host) {
        return Ok((host, "host"));
    }
    if ok("int") {
        return Ok(("int".into(), "english"));
    }
    let english = match (shape(ours, "int"), shape(theirs, "int")) {
        (Some(_), None) => "the other player's copy has no English texts",
        (None, Some(_)) => "the host's copy has no English texts",
        (None, None) => "neither copy has English texts",
        _ => "the English texts differ in what the game reads (speakers, number of lines, empty texts)",
    };
    Err(format!("{TEXTS_DIFFER}: {english}"))
}

/// "lang:shape,lang:shape" of this copy's languages (the guest's wish `Texts=`).
pub fn shapes_wire(system: &Path) -> String {
    installed_languages(system).into_iter().filter_map(|l| text_shape(system, &l).map(|s| format!("{l}:{s:016x}"))).collect::<Vec<_>>().join(",")
}

/// The list `shapes_wire` wrote; a malformed item is left out (the wire is not trusted).
pub fn parse_shapes(wire: &str) -> Vec<(String, u64)> {
    wire.split(',')
        .filter_map(|item| {
            let (l, s) = item.split_once(':')?;
            let l = l.trim();
            (!l.is_empty() && l.len() <= 8 && l.chars().all(|c| c.is_ascii_alphanumeric())).then_some(())?;
            Some((l.to_ascii_lowercase(), u64::from_str_radix(s.trim(), 16).ok()?))
        })
        .take(64)
        .collect()
}
