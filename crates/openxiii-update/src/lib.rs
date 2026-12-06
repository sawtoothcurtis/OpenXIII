//! New version notice of the released game: at launch, before the game window opens, OpenXIII asks
//! GitHub which release is the latest and, when it is newer than this build, says so in a small system
//! window. On Windows: "Download and install", "Later" or "Don't ask again"; installing closes
//! OpenXIII, downloads the release's package from GitHub, checks its published size and SHA-256,
//! puts the new files in place (or leaves the old version intact) and starts the game again
//! (windows_helper.rs). On Linux: "Open the download page", "Later" or "Don't ask again", and the
//! player updates by hand. Nothing here runs inside the game, which stays unchanged.
//!
//! One request per launch, to github.com only, with nothing sent about the player or the machine (no
//! telemetry); installing asks api.github.com for the release's details, then downloads it.
//! "Don't ask again" writes `Auto=false` in update.ini, next to OpenXIII.ini. Android has the
//! notice only, in its launcher (android/app/src/main/java/org/openxiii/UpdateNotice.java).

use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg_attr(not(windows), allow(dead_code))]
mod install;
#[cfg(windows)]
mod windows_helper;

/// The official repository.
pub const REPOSITORY: &str = "https://github.com/sawtoothcurtis/OpenXIII";

/// Version of this build.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// "0.2.0" -> [0, 2, 0] (one to four numbers).
pub fn parse_version(v: &str) -> Option<Vec<u32>> {
    let parts: Option<Vec<u32>> = v.split('.').map(|p| if p.is_empty() || p.len() > 9 { None } else { p.parse().ok() }).collect();
    parts.filter(|p| (1..=4).contains(&p.len()))
}

/// `candidate` is a later version than `current` (0.2 > 0.1.9, 0.2 == 0.2.0).
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let (Some(mut a), Some(mut b)) = (parse_version(candidate), parse_version(current)) else { return false };
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

/// Version of the release a ".../releases/latest" redirect points to (".../releases/tag/v0.2.0").
pub fn version_of_redirect(location: &str, repository: &str) -> Option<String> {
    let tag = location.trim().strip_prefix(repository)?.strip_prefix("/releases/tag/")?;
    let v = tag.strip_prefix('v').unwrap_or(tag);
    parse_version(v).map(|_| v.to_string())
}

/// The page of a release (built from the version, never taken from the answer as is).
pub fn release_page(version: &str) -> String {
    format!("{REPOSITORY}/releases/tag/v{version}")
}

/// The GitHub API's description of a release.
pub fn api_release_url(version: &str) -> String {
    let path = REPOSITORY.strip_prefix("https://github.com/").unwrap_or(REPOSITORY);
    format!("https://api.github.com/repos/{path}/releases/tags/v{version}")
}

/// Where a release's package is downloaded from (built here, never taken from GitHub's answer).
pub fn download_url(version: &str, asset: &str) -> String {
    format!("{REPOSITORY}/releases/download/v{version}/{asset}")
}

/// 64 hexadecimal digits.
pub fn is_sha256(hex: &str) -> bool {
    hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

/// What GitHub publishes about a package of a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub size: u64,
    /// Lowercase hexadecimal.
    pub sha256: String,
}

/// The package `name` in the API's description of a release: its size and SHA-256 (GitHub's
/// "digest": "sha256:<hex>"). None when it is missing or anything about it is not as expected.
pub fn asset_of_release(json: &str, name: &str) -> Option<Asset> {
    let release: serde_json::Value = serde_json::from_str(json).ok()?;
    let asset = release.get("assets")?.as_array()?.iter().find(|a| a.get("name").and_then(|n| n.as_str()) == Some(name))?;
    let size = asset.get("size")?.as_u64().filter(|&s| s > 0 && s < 1 << 32)?;
    let hex = asset.get("digest")?.as_str()?.strip_prefix("sha256:")?;
    is_sha256(hex).then(|| Asset { size, sha256: hex.to_ascii_lowercase() })
}

// ---------------------------------------------------------------------------------------------
// Settings

fn settings_file(data: &Path) -> PathBuf {
    data.join("update.ini")
}

/// update.ini in the settings folder: "Auto=false" never looks.
pub fn enabled(data: &Path) -> bool {
    let text = std::fs::read_to_string(settings_file(data)).unwrap_or_default();
    !text.lines().any(|l| l.trim().eq_ignore_ascii_case("Auto=false"))
}

pub fn set_enabled(data: &Path, on: bool) -> std::io::Result<()> {
    std::fs::create_dir_all(data)?;
    std::fs::write(settings_file(data), format!("; OpenXIII says at launch when a new version exists (true) or never (false).\r\nAuto={on}\r\n"))
}

// ---------------------------------------------------------------------------------------------
// The question to GitHub (the system's curl: built into Windows 10 and later, present on Linux)

fn command(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window.
        c.creation_flags(0x0800_0000);
    }
    c
}

fn curl() -> Command {
    #[cfg(windows)]
    {
        // The system's own curl (Windows 10 1803 and later); plain "curl.exe" from the search path
        // when neither SystemRoot nor windir is set.
        match std::env::var_os("SystemRoot").or_else(|| std::env::var_os("windir")) {
            Some(root) => command(&PathBuf::from(root).join("System32").join("curl.exe").to_string_lossy()),
            None => command("curl.exe"),
        }
    }
    #[cfg(not(windows))]
    {
        command(if Path::new("/usr/bin/curl").is_file() { "/usr/bin/curl" } else { "curl" })
    }
}

/// Version of the latest release of `repository`: where ".../releases/latest" redirects to (no
/// download, nothing but the address is read).
#[doc(hidden)]
pub fn latest_in(repository: &str) -> Result<String, String> {
    let out = curl()
        .args(["--silent", "--show-error", "--head", "--proto", "=https", "--connect-timeout", "4", "--max-time", "8", "--output"])
        .arg(if cfg!(windows) { "NUL" } else { "/dev/null" })
        .args(["--write-out", "%{redirect_url}"])
        .arg(format!("{repository}/releases/latest"))
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("curl could not be started: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let location = String::from_utf8_lossy(&out.stdout);
    version_of_redirect(&location, repository).ok_or_else(|| "no release yet".into())
}

/// The latest release's version, if it is newer than this build.
pub fn newer() -> Result<Option<String>, String> {
    let v = latest_in(REPOSITORY)?;
    Ok(is_newer(&v, VERSION).then_some(v))
}

/// Opens `url` in the player's browser.
fn open_page(url: &str) {
    #[cfg(windows)]
    let started = command("explorer.exe").arg(url).spawn();
    #[cfg(not(windows))]
    let started = command("xdg-open").arg(url).spawn();
    if started.is_err() {
        eprintln!("The new version is at {url}");
    }
}

// ---------------------------------------------------------------------------------------------
// The window at launch

/// What the player answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Windows: download and install; Linux: open the download page.
    Install,
    Later,
    Never,
}

#[cfg(windows)]
const INSTALL: &str = "Download and install";
#[cfg(not(windows))]
const OPEN: &str = "Open the download page";
const LATER: &str = "Later";
const NEVER: &str = "Don't ask again";

#[cfg(windows)]
mod windows_dialog;

#[cfg(windows)]
fn ask(title: &str, heading: &str, text: &str) -> Answer {
    windows_dialog::ask(title, heading, text, INSTALL, LATER, NEVER)
}

/// Linux: zenity's window when it is installed, otherwise a line in the terminal.
#[cfg(not(windows))]
fn ask(title: &str, heading: &str, text: &str) -> Answer {
    let text = format!("{heading}\n\n{text}");
    let zenity = Command::new("zenity")
        .args([
            "--question",
            "--no-wrap",
            &format!("--title={title}"),
            &format!("--text={text}"),
            &format!("--ok-label={OPEN}"),
            &format!("--cancel-label={LATER}"),
        ])
        .arg(format!("--extra-button={NEVER}"))
        .output();
    match zenity {
        Ok(out) => match out.status.code() {
            Some(0) => Answer::Install,
            _ if String::from_utf8_lossy(&out.stdout).trim() == NEVER => Answer::Never,
            _ => Answer::Later,
        },
        Err(_) => {
            eprintln!("{title}: {text}");
            Answer::Later
        }
    }
}

/// At the very start of the program: when it was started as the update's helper (Windows), does
/// the update and ends; otherwise returns at once.
pub fn run_helper_if_asked() {
    #[cfg(windows)]
    if let Some(args) = windows_helper::helper_args() {
        windows_helper::run(&args)
    }
}

/// At launch of the released game, before its window: unless the player turned it off, says when a
/// newer version exists. Returns when the game should start; installing (Windows) or opening the
/// download page (Linux) ends the program instead.
/// `data`: the folder of OpenXIII's settings; `title`: the window title; `asset`: this build's
/// package in a release (Windows).
pub fn at_launch(data: &Path, title: &str, asset: &str) {
    #[cfg(windows)]
    windows_helper::clean_leftovers();
    #[cfg(not(windows))]
    let _ = asset;
    if !enabled(data) {
        return;
    }
    let version = match newer() {
        Ok(Some(v)) => v,
        Ok(None) => return eprintln!("update: this is the latest version ({VERSION})"),
        Err(e) => return eprintln!("update: could not look for a new version: {e}"),
    };
    let heading = format!("OpenXIII {version} is available");
    #[cfg(windows)]
    let text = format!(
        "This is version {VERSION}. OpenXIII will close, download the new version from the official OpenXIII page on GitHub, install it and start again. Saves and settings are kept."
    );
    #[cfg(not(windows))]
    let text = format!("This is version {VERSION}. The new version can be downloaded from the official OpenXIII page on GitHub.");
    match ask(title, &heading, &text) {
        Answer::Install => {
            #[cfg(windows)]
            match windows_helper::start(&version, asset) {
                Ok(()) => std::process::exit(0),
                Err(e) => eprintln!("update: cannot install here ({e}); the download page opens instead"),
            }
            open_page(&release_page(&version));
            std::process::exit(0)
        }
        Answer::Later => {}
        Answer::Never => {
            let _ = set_enabled(data, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("0.10", "0.9.9"));
        assert!(is_newer("1", "0.99"));
        assert!(!is_newer("0.2", "0.2.0"));
        assert!(!is_newer("0.1.0", "0.2.0"));
        assert!(!is_newer("0.2.0-beta", "0.1.0"));
        assert!(!is_newer("", "0.1.0"));
        assert!(parse_version("1.2.3.4.5").is_none());
    }

    #[test]
    fn redirects() {
        let r = REPOSITORY;
        assert_eq!(version_of_redirect(&format!("{r}/releases/tag/v0.2.0"), r).as_deref(), Some("0.2.0"));
        assert_eq!(version_of_redirect(&format!("{r}/releases/tag/0.3\r\n"), r).as_deref(), Some("0.3"));
        // No release yet: GitHub sends back to the releases list.
        assert_eq!(version_of_redirect(&format!("{r}/releases"), r), None);
        assert_eq!(version_of_redirect("https://example.com/x/releases/tag/v9.0", r), None);
        assert_eq!(version_of_redirect(&format!("{r}/releases/tag/v1.0/../../evil"), r), None);
        assert_eq!(version_of_redirect("", r), None);
        assert_eq!(release_page("0.2.0"), format!("{r}/releases/tag/v0.2.0"));
    }

    #[test]
    fn release_details() {
        let name = "OpenXIII-Enhanced-windows.zip";
        let hex = "fd1c726d650d51daa363a3d28da6882bb6729c00ae856512b33521ce57a43df0";
        let release = |assets: &str| format!(r#"{{"tag_name":"v0.1.3","assets":[{{"name":"XIIIModels-windows.zip","size":5,"digest":"sha256:{hex}"}},{assets}]}}"#);
        let good = release(&format!(r#"{{"name":"{name}","size":12190891,"digest":"sha256:{}"}}"#, hex.to_uppercase()));
        assert_eq!(asset_of_release(&good, name), Some(Asset { size: 12190891, sha256: hex.into() }));
        // Missing digest (older releases), wrong name, bad or short hex, wrong algorithm, no size.
        assert_eq!(asset_of_release(&release(&format!(r#"{{"name":"{name}","size":12190891}}"#)), name), None);
        assert_eq!(asset_of_release(&release(&format!(r#"{{"name":"{name}","size":1,"digest":null}}"#)), name), None);
        assert_eq!(asset_of_release(&good, "OpenXIII-Classic-windows.zip"), None);
        assert_eq!(asset_of_release(&release(&format!(r#"{{"name":"{name}","size":1,"digest":"sha256:{}"}}"#, "g".repeat(64))), name), None);
        assert_eq!(asset_of_release(&release(&format!(r#"{{"name":"{name}","size":1,"digest":"sha256:{}"}}"#, &hex[..63])), name), None);
        assert_eq!(asset_of_release(&release(&format!(r#"{{"name":"{name}","size":1,"digest":"sha512:{hex}"}}"#)), name), None);
        assert_eq!(asset_of_release(&release(&format!(r#"{{"name":"{name}","size":0,"digest":"sha256:{hex}"}}"#)), name), None);
        assert_eq!(asset_of_release(&release(&format!(r#"{{"name":"{name}","digest":"sha256:{hex}"}}"#)), name), None);
        assert_eq!(asset_of_release("not json", name), None);
        assert_eq!(asset_of_release(r#"{"message":"Not Found"}"#, name), None);
    }

    #[test]
    fn addresses() {
        assert_eq!(api_release_url("0.1.3"), "https://api.github.com/repos/sawtoothcurtis/OpenXIII/releases/tags/v0.1.3");
        assert_eq!(
            download_url("0.1.3", "OpenXIII-Classic-windows.zip"),
            "https://github.com/sawtoothcurtis/OpenXIII/releases/download/v0.1.3/OpenXIII-Classic-windows.zip"
        );
    }

    #[test]
    fn settings() {
        let dir = std::env::temp_dir().join(format!("openxiii-update-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(enabled(&dir));
        set_enabled(&dir, false).unwrap();
        assert!(!enabled(&dir));
        set_enabled(&dir, true).unwrap();
        assert!(enabled(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
