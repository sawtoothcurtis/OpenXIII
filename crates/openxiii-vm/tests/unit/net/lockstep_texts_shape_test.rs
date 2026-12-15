//! The shape of a language's texts (lockstep_texts.rs): what the game reads of them.

use crate::lockstep_texts::{parse_shapes, session_language, text_shape};

fn folder(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("oxiii-texts-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (n, text) in files {
        std::fs::write(dir.join(n), text).unwrap();
    }
    dir
}

const LEVEL: &str = "[LevelInfo0]\r\nTitle=Plage01\r\n[DialogueManager1]\r\nSpeakers=((PawnName=\"Pam\",Sentences=(\"Hello there.\",\"Bye.\")),(PawnName=\"hfJones\",Sentences=(\"\",\"Yes\")))\r\n[MapInfo0]\r\nObjectif=((GoalText=\"Go\"),(GoalText=\"Run\"))\r\nMessageGameOver=(\"Dead\",\"\")\r\n[Pickup3]\r\nInvItemName=Key\r\n";

/// Other words, however long and in whatever letters, give the same shape; a speaker's name,
/// the number of speakers, sentences or objectives, an emptied text or another title do not.
#[test]
fn words_do_not_count_and_what_the_game_reads_does() {
    let base = text_shape(&folder("base", &[("Core.int", "[Public]\r\n"), ("plage01.int", LEVEL)]), "int").unwrap();
    let same = LEVEL
        .replace("Hello there.", "\u{150}\u{170} hossz\u{fa} mondat \u{fc}nnep\u{e9}lyes, nagyon hossz\u{fa}, nagyon nagyon hossz\u{fa}")
        .replace("\"Go\"", "\"Menj el innen most azonnal\"")
        .replace("=Key", "=Kulcs")
        .replace("\"Dead\"", "\"Meghalt\"");
    assert_eq!(text_shape(&folder("same", &[("Core.int", "[Public]\r\n"), ("plage01.int", &same)]), "int"), Some(base), "only words changed");
    for (name, changed) in [
        ("pawn", LEVEL.replace("hfJones", "Jones")),
        ("speaker", LEVEL.replace(",(PawnName=\"hfJones\",Sentences=(\"\",\"Yes\"))", "")),
        ("sentence", LEVEL.replace("\"Hello there.\",", "")),
        ("goal", LEVEL.replace("GoalText=\"Go\"", "GoalText=\"\"")),
        ("goals", LEVEL.replace(",(GoalText=\"Run\")", "")),
        ("empty", LEVEL.replace("=Key", "=")),
        ("title", LEVEL.replace("Title=Plage01", "Title=Plage")),
    ] {
        let dir = folder(name, &[("Core.int", "[Public]\r\n"), ("plage01.int", &changed)]);
        assert_ne!(text_shape(&dir, "int"), Some(base), "{name}: the game reads it");
    }
    // Menus only: never part of the shape.
    let menus = folder("menus", &[("Core.int", "[Public]\r\n"), ("plage01.int", LEVEL), ("XIDInterf.int", "[XIIIMenu]\r\nItems=(\"A\",\"B\")\r\n")]);
    assert_eq!(text_shape(&menus, "int"), Some(base), "menu texts left out");
    assert_eq!(text_shape(&menus, "frt"), None, "no text of a language the copy lacks");
}

/// The host's language when the guest has it the same, else English, else a refusal.
#[test]
fn the_session_language() {
    let l = |v: &[(&str, u64)]| v.iter().map(|(a, b)| (a.to_string(), *b)).collect::<Vec<_>>();
    let host = l(&[("int", 1), ("frt", 2), ("hun", 3)]);
    assert_eq!(session_language("frt", &host, &l(&[("int", 1), ("frt", 2)])), Ok(("frt".into(), "host")));
    assert_eq!(session_language("hun", &host, &l(&[("int", 1), ("frt", 2)])), Ok(("int".into(), "english")));
    assert_eq!(session_language("frt", &host, &l(&[("int", 1), ("frt", 9)])), Ok(("int".into(), "english")));
    assert!(session_language("hun", &host, &l(&[("int", 7), ("frt", 2)])).is_err(), "English differs");
    assert!(session_language("hun", &host, &l(&[("frt", 2)])).is_err(), "no English on the guest");
    // The guest's list comes from the network: anything malformed is left out.
    assert_eq!(parse_shapes("int:0000000000000001,../x:2,frt:zz,itt:00000000000000ff"), l(&[("int", 1), ("itt", 255)]));
}
