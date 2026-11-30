//! Linux: the application id and the window's icon (the PC icon, as the Windows build's).

/// X11 class and Wayland application id; the desktop entry is openxiii.desktop.
pub const APP_ID: &str = "openxiii";

const PNG: &[u8] = include_bytes!("../icon/openxiii-pc-1024.png");
const SIZE: usize = 128;

/// The icon at 128 × 128 (the 1024 picture averaged by blocks of 8 × 8), or none if it cannot be decoded.
pub fn window_icon() -> Option<winit::window::Icon> {
    let rgba = shrink(&decode()?);
    winit::window::Icon::from_rgba(rgba, SIZE as u32, SIZE as u32).ok()
}

fn decode() -> Option<Vec<u8>> {
    let mut decoder = png::Decoder::new(PNG);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    (info.width == 1024 && info.height == 1024 && info.color_type == png::ColorType::Rgba && info.bit_depth == png::BitDepth::Eight)
        .then(|| buf[..info.buffer_size()].to_vec())
}

fn shrink(src: &[u8]) -> Vec<u8> {
    let k = 1024 / SIZE;
    let mut out = vec![0u8; SIZE * SIZE * 4];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let mut sum = [0u32; 4];
            for dy in 0..k {
                for dx in 0..k {
                    let i = ((y * k + dy) * 1024 + x * k + dx) * 4;
                    for c in 0..4 {
                        sum[c] += src[i + c] as u32;
                    }
                }
            }
            for c in 0..4 {
                out[(y * SIZE + x) * 4 + c] = (sum[c] / (k * k) as u32) as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    /// The embedded picture decodes, and the icon keeps its colours: the dark background in a
    /// corner's inside, the letters' yellow in the X's middle.
    #[test]
    fn icon_decodes() {
        let rgba = super::shrink(&super::decode().expect("icon decodes"));
        assert_eq!(rgba.len(), super::SIZE * super::SIZE * 4);
        let px = |x: usize, y: usize| &rgba[(y * super::SIZE + x) * 4..][..4];
        assert_eq!(px(10, 10)[3], 255);
        assert!(px(10, 10)[0] < 40, "background {:?}", px(10, 10));
        assert!(px(29, 64)[0] > 200 && px(29, 64)[2] < 160, "letter {:?}", px(29, 64));
    }
}

/// The desktop entry of the game the player started (`~/.local/share/applications/openxiii.desktop`)
/// and its icon (`<data folder>/openxiii.png`): the taskbar, the dock and the applications grid
/// show the XIII icon for the window (StartupWMClass = APP_ID), and the game can be started from
/// there. Written when missing or when the game was moved (another Exec path); nothing else is
/// touched. Errors are left aside: the game runs the same without them.
pub fn install_desktop_entry(data: &std::path::Path) {
    let (Ok(exe), Some(home)) = (std::env::current_exe(), std::env::var_os("HOME")) else { return };
    let applications = match std::env::var_os("XDG_DATA_HOME").map(std::path::PathBuf::from).filter(|p| p.is_absolute()) {
        Some(d) => d.join("applications"),
        None => std::path::PathBuf::from(home).join(".local").join("share").join("applications"),
    };
    let icon = data.join("openxiii.png");
    if std::fs::read(&icon).map_or(true, |b| b != PNG) {
        let _ = std::fs::create_dir_all(data);
        let _ = std::fs::write(&icon, PNG);
    }
    // The program's own file shows the icon in the file manager (GNOME's file metadata, `gio`).
    if let Ok(uri) = std::fs::canonicalize(&icon).map(|p| format!("file://{}", p.display()).replace(' ', "%20")) {
        let _ = std::process::Command::new("gio")
            .args(["set", &exe.to_string_lossy(), "metadata::custom-icon", &uri])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    let text = desktop_entry(&exe, &icon);
    // A second entry starts the game on native Wayland: the desktop's menus do not always show
    // an entry's actions (Ubuntu's dock lists only its own), the applications list always shows
    // an entry.
    let wayland = wayland_entry(&text);
    for (name, text) in [(format!("{APP_ID}.desktop"), text), (format!("{APP_ID}-wayland.desktop"), wayland)] {
        let file = applications.join(name);
        if std::fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
            let _ = std::fs::create_dir_all(&applications);
            let _ = std::fs::write(&file, text);
        }
    }
}

/// The Wayland entry: the main entry's first section, named "OpenXIII (Wayland)", its program
/// started with OXIII_WAYLAND=1.
fn wayland_entry(main: &str) -> String {
    let first = main.split("\n\n").next().unwrap_or(main);
    first
        .lines()
        .filter(|l| !l.starts_with("Actions="))
        .map(|l| {
            if l == "Name=OpenXIII" {
                "Name=OpenXIII (Wayland)".to_string()
            } else if let Some(cmd) = l.strip_prefix("Exec=") {
                format!("Exec=env OXIII_WAYLAND=1 {cmd}")
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

/// The entry's text: the program quoted for the Exec key (spaces and quotes in the path).
fn desktop_entry(exe: &std::path::Path, icon: &std::path::Path) -> String {
    let quoted = exe.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"").replace('`', "\\`").replace('$', "\\$");
    format!(
        "[Desktop Entry]\nType=Application\nName=OpenXIII\nComment=XIII (2003) on a new engine\nExec=\"{quoted}\"\nPath={}\nIcon={}\nTerminal=false\nCategories=Game;ActionGame;\nStartupWMClass={APP_ID}\nActions=wayland;\n\n[Desktop Action wayland]\nName=OpenXIII (Wayland)\nExec=env OXIII_WAYLAND=1 \"{quoted}\"\n",
        exe.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        icon.display()
    )
}

#[cfg(test)]
mod entry_tests {
    /// The entry names the program, quoted, the icon and the window's class.
    #[test]
    fn entry_names_the_program_and_the_class() {
        let t = super::desktop_entry(std::path::Path::new("/home/a b/Open XIII/OpenXIII"), std::path::Path::new("/home/a b/.local/share/OpenXIII/openxiii.png"));
        assert!(t.contains("Exec=\"/home/a b/Open XIII/OpenXIII\"\n"), "{t}");
        assert!(t.contains("Path=/home/a b/Open XIII\n"));
        assert!(t.contains("Icon=/home/a b/.local/share/OpenXIII/openxiii.png\n"));
        assert!(t.contains("StartupWMClass=openxiii\n") && t.contains("Terminal=false\n"));
        let w = super::wayland_entry(&t);
        assert!(w.contains("Name=OpenXIII (Wayland)\n") && w.contains("Exec=env OXIII_WAYLAND=1 \"/home/a b/Open XIII/OpenXIII\"\n") && !w.contains("Actions=") && w.contains("StartupWMClass=openxiii\n"), "{w}");
        assert!(t.contains("[Desktop Action wayland]\n") && t.contains("Exec=env OXIII_WAYLAND=1 \"/home/a b/Open XIII/OpenXIII\"\n"), "{t}");
    }
}
