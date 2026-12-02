//! XIIISoundBank: double-click it in a sound kit folder, or drop the folder on it. It reads
//! `soundbank.txt` and the sound files there and writes `Output\Sounds\PC\<Title>.hxc` and
//! `Output\Sounds\<Package>.uax`, plus `Output\report.txt`.

use openxiii_soundbank::kit;
use std::io::Write;
use std::path::PathBuf;

const EXAMPLE: &str = "# XIIISoundBank settings. Lines starting with # are notes.\r
#\r
# Title: the Title of your map (XIIIEd: LevelInfo > LevelInfo > Title). The game loads the\r
# sound bank named after it. It must not be the title of a level of the game.\r
Title = MyMap\r
# BaseBank: the game level whose sounds (music, voices, ambience...) your map keeps.\r
BaseBank = Plage01\r
# Package: the name of the sound package you open in XIIIEd's Sound browser.\r
Package = MyMapSounds\r
# Game: only if the tool does not find your XIII folder by itself.\r
# Game = C:\\Games\\XIII\r
#\r
# Then one line per sound file of this folder (.wav or .ogg), with any of these words:\r
#   loop        the sound repeats until it is stopped\r
#   2d          not heard from a place in the level (same volume everywhere)\r
#   volume=50   volume in percent (100 = as recorded)\r
# The name of the sound in XIIIEd is the file name without .wav or .ogg.\r
#\r
# alarm.wav  loop  volume=80\r
# radio.ogg  2d\r
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let quiet = args.iter().any(|a| a == "--no-pause");
    let exe = std::env::current_exe().ok();
    let kit_dir: PathBuf = match args.iter().find(|a| !a.starts_with("--")) {
        Some(a) => PathBuf::from(a),
        None => std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
    };
    let code = if !kit_dir.join(kit::SETTINGS).is_file() {
        let path = kit_dir.join(kit::SETTINGS);
        match std::fs::write(&path, EXAMPLE) {
            Ok(()) => println!("No {} here: an example was written in {}.\nOpen it with Notepad, list your sounds, save, then run XIIISoundBank again.", kit::SETTINGS, path.display()),
            Err(e) => println!("No {} in {} (and it could not be written: {e}).", kit::SETTINGS, kit_dir.display()),
        }
        1
    } else {
        match kit::run(&kit_dir, exe.as_deref().and_then(|p| p.parent())) {
            Ok(r) => {
                let mut text = r.lines.join("\r\n");
                text.push_str("\r\n\r\nDone. Copy the Sounds folder of Output into your XIII folder (it holds Sounds\\PC\\<Title>.hxc and Sounds\\<Package>.uax).\r\n");
                println!("{}", text.replace("\r\n", "\n"));
                let _ = std::fs::write(kit_dir.join(kit::OUTPUT).join("report.txt"), &text);
                0
            }
            Err(e) => {
                println!("Not done: {e}");
                2
            }
        }
    };
    if !quiet {
        print!("\nPress Enter to close.");
        let _ = std::io::stdout().flush();
        let _ = std::io::stdin().read_line(&mut String::new());
    }
    std::process::exit(code);
}
