//! Windows: "Download and install". The game checks what GitHub publishes for the new release (size
//! and SHA-256 of its package), copies itself to the temporary folder as a helper, starts it and ends.
//! The helper, with OpenXIII closed, downloads the package with a progress window, checks it, unpacks
//! it with the system's tar, puts the new files in place (all or nothing, install.rs) and starts the
//! game again: the new version, or the old one, intact, when anything failed or the player cancelled.

use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::install::{install_tree, rename_patiently, NEW_DIR, OLD_DIR};
use crate::windows_dialog::{message_box, show_progress, Progress};

/// First argument of the helper.
pub const ARG: &str = "--install-update";

const TITLE: &str = "OpenXIII";

/// The helper's folder: the helper itself and the download.
fn work_folder() -> PathBuf {
    std::env::temp_dir().join("OpenXIII-update")
}

/// At a normal launch: what an earlier update left in the temporary folder.
pub fn clean_leftovers() {
    let dir = work_folder();
    if dir.exists() {
        let _ = std::fs::remove_dir_all(dir);
    }
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(".openxiii-update-check");
    let ok = std::fs::OpenOptions::new().write(true).create_new(true).open(&probe).is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// The game's side: everything that can be checked before OpenXIII closes. Ok: the helper is started
/// and the game must end now. Err: why it cannot be done here (the release page opens instead).
pub fn start(version: &str, asset_name: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("this program's path: {e}"))?;
    let install = exe.parent().ok_or("no install folder")?.to_path_buf();
    if !writable(&install) {
        return Err(format!("the install folder cannot be written: {}", install.display()));
    }
    if install.join(OLD_DIR).exists() {
        return Err(format!("an earlier update did not finish ({} in the install folder)", OLD_DIR));
    }
    let out = crate::curl()
        .args(["--silent", "--show-error", "--fail", "--proto", "=https", "--connect-timeout", "5", "--max-time", "15"])
        .args(["--user-agent", "OpenXIII", "--header", "Accept: application/vnd.github+json"])
        .arg(crate::api_release_url(version))
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("curl could not be started: {e}"))?;
    if !out.status.success() {
        return Err(format!("release details: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let asset = crate::asset_of_release(&String::from_utf8_lossy(&out.stdout), asset_name)
        .ok_or_else(|| format!("the release has no {asset_name} with a size and SHA-256"))?;
    let work = work_folder();
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let helper = work.join("OpenXIII-updater.exe");
    std::fs::copy(&exe, &helper).map_err(|e| format!("{}: {e}", helper.display()))?;
    crate::command(&helper.to_string_lossy())
        .arg(ARG)
        .arg(&install)
        .arg(version)
        .arg(crate::download_url(version, asset_name))
        .arg(&asset.sha256)
        .arg(asset.size.to_string())
        .arg(std::process::id().to_string())
        .current_dir(&work)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("the update could not be started: {e}"))?;
    Ok(())
}

struct Job {
    install: PathBuf,
    version: String,
    url: String,
    sha256: String,
    size: u64,
    parent: u32,
}

fn parse(args: &[OsString]) -> Option<Job> {
    let [install, version, url, sha256, size, parent] = args else { return None };
    let text = |s: &OsString| s.to_str().map(str::to_string);
    let job = Job {
        install: PathBuf::from(install),
        version: text(version)?,
        url: text(url)?,
        sha256: text(sha256)?.to_ascii_lowercase(),
        size: text(size)?.parse().ok()?,
        parent: text(parent)?.parse().ok()?,
    };
    let ok = crate::parse_version(&job.version).is_some()
        && job.url.starts_with(&format!("{}/releases/download/v{}/", crate::REPOSITORY, job.version))
        && crate::is_sha256(&job.sha256)
        && job.size > 0
        && job.install.is_absolute()
        && job.install.join("XIII.exe").is_file();
    ok.then_some(job)
}

/// The helper: never returns.
pub fn run(args: &[OsString]) -> ! {
    let Some(job) = parse(args) else {
        message_box(TITLE, "The update could not start: its details are wrong.", 0x30);
        std::process::exit(1)
    };
    let progress = Mutex::new(Progress { text: "Waiting for OpenXIII to close".into(), ..Default::default() });
    let cancel = AtomicBool::new(false);
    let result = std::thread::scope(|s| {
        let worker = s.spawn(|| {
            let r = update(&job, &progress, &cancel);
            progress.lock().unwrap_or_else(|e| e.into_inner()).done = true;
            r
        });
        show_progress(TITLE, &format!("Updating OpenXIII to {}", job.version), &progress, &cancel);
        worker.join().unwrap_or_else(|_| Err("the update stopped unexpectedly".into()))
    });
    if let Err(reason) = &result {
        let text = if reason == CANCELLED {
            "The update was cancelled. The current version starts again.".to_string()
        } else {
            format!("The update could not be installed: {reason}.\n\nThe current version was kept and starts again.")
        };
        message_box(TITLE, &text, 0x30);
    }
    let _ = Command::new(job.install.join("XIII.exe")).current_dir(&job.install).spawn();
    std::process::exit(if result.is_ok() { 0 } else { 1 })
}

const CANCELLED: &str = "cancelled";

fn set(progress: &Mutex<Progress>, text: String, permille: u32) {
    let mut p = progress.lock().unwrap_or_else(|e| e.into_inner());
    p.text = text;
    p.permille = permille;
}

fn update(job: &Job, progress: &Mutex<Progress>, cancel: &AtomicBool) -> Result<(), String> {
    wait_for_exit(job.parent)?;
    let work = work_folder();
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let part = work.join("download.zip.part");
    download(job, &part, progress, cancel)?;
    set(progress, "Checking".into(), 1000);
    let size = std::fs::metadata(&part).map_err(|e| e.to_string())?.len();
    if size != job.size {
        return Err(format!("the download has {size} bytes instead of {}", job.size));
    }
    let digest = sha256_file(&part)?;
    if digest != job.sha256 {
        return Err("the download is not the published file (SHA-256 differs)".into());
    }
    if cancel.load(Ordering::SeqCst) {
        return Err(CANCELLED.into());
    }
    set(progress, "Installing".into(), 1000);
    let staging = job.install.join(NEW_DIR);
    let old = job.install.join(OLD_DIR);
    if old.exists() {
        return Err(format!("an earlier update did not finish ({OLD_DIR} in the install folder)"));
    }
    let result = unpack_and_install(job, &part, &staging, &old);
    // The staging folders and the download, best effort (the old files once the new ones are in).
    let _ = std::fs::remove_dir_all(&staging);
    if result.is_ok() {
        let _ = std::fs::remove_dir_all(&old);
    } else if old.exists() && crate::install::files_under(&old).map_or(false, |f| f.is_empty()) {
        let _ = std::fs::remove_dir_all(&old);
    }
    let _ = std::fs::remove_file(&part);
    result
}

fn unpack_and_install(job: &Job, zip: &Path, staging: &Path, old: &Path) -> Result<(), String> {
    if staging.exists() {
        std::fs::remove_dir_all(staging).map_err(|e| format!("{}: {e}", staging.display()))?;
    }
    std::fs::create_dir(staging).map_err(|e| format!("{}: {e}", staging.display()))?;
    // tar refuses absolute paths and ".." in the archive unless told otherwise (-P).
    let out = crate::command(&system32("tar.exe"))
        .arg("-xf")
        .arg(zip)
        .arg("-C")
        .arg(staging)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("tar could not be started: {e}"))?;
    if !out.status.success() {
        return Err(format!("the package could not be unpacked: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let root = staging.join("OpenXIII");
    if !root.join("XIII.exe").is_file() {
        return Err("the package has no OpenXIII\\XIII.exe".into());
    }
    // A file that was just written can be busy for a moment (antivirus, search indexer).
    install_tree(&root, &job.install, old, &mut |a, b| rename_patiently(a, b, Duration::from_secs(15))).map(|_| ())
}

fn system32(program: &str) -> String {
    match std::env::var_os("SystemRoot").or_else(|| std::env::var_os("windir")) {
        Some(root) => PathBuf::from(root).join("System32").join(program).to_string_lossy().into_owned(),
        None => program.to_string(),
    }
}

/// Waits (30 s at most) for the game that started the helper to be closed.
fn wait_for_exit(pid: u32) -> Result<(), String> {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() {
            // Already gone.
            return Ok(());
        }
        let r = WaitForSingleObject(h, 30_000);
        CloseHandle(h);
        if r == WAIT_OBJECT_0 {
            Ok(())
        } else {
            Err("OpenXIII did not close".into())
        }
    }
}

fn download(job: &Job, part: &Path, progress: &Mutex<Progress>, cancel: &AtomicBool) -> Result<(), String> {
    let _ = std::fs::remove_file(part);
    let mut child = crate::curl()
        .args(["--location", "--fail", "--silent", "--show-error", "--proto", "=https", "--proto-redir", "=https"])
        .args(["--connect-timeout", "15", "--speed-limit", "1024", "--speed-time", "60", "--user-agent", "OpenXIII", "--output"])
        .arg(part)
        .arg(&job.url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl could not be started: {e}"))?;
    let mb = |n: u64| n as f64 / 1_000_000.0;
    let mut last = Instant::now() - Duration::from_secs(1);
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if cancel.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(part);
            return Err(CANCELLED.into());
        }
        if last.elapsed() >= Duration::from_millis(100) {
            let got = std::fs::metadata(part).map_or(0, |m| m.len());
            let permille = (got.min(job.size) * 1000 / job.size) as u32;
            set(progress, format!("Downloading {:.1} / {:.1} MB", mb(got), mb(job.size)), permille);
            last = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    if !status.success() {
        let mut err = String::new();
        if let Some(mut e) = child.stderr.take() {
            let _ = e.read_to_string(&mut err);
        }
        let _ = std::fs::remove_file(part);
        return Err(format!("the download failed: {}", err.trim()));
    }
    Ok(())
}

/// SHA-256 of a file in lowercase hexadecimal (Windows' own CNG).
pub fn sha256_file(path: &Path) -> Result<String, String> {
    use windows_sys::Win32::Security::Cryptography::{
        BCryptCloseAlgorithmProvider, BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash, BCryptHashData, BCryptOpenAlgorithmProvider,
        BCRYPT_SHA256_ALGORITHM,
    };
    let mut file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    unsafe {
        let mut alg = std::ptr::null_mut();
        if BCryptOpenAlgorithmProvider(&mut alg, BCRYPT_SHA256_ALGORITHM, std::ptr::null(), 0) != 0 {
            return Err("SHA-256 is not available".into());
        }
        let mut hash = std::ptr::null_mut();
        let result = (|| {
            if BCryptCreateHash(alg, &mut hash, std::ptr::null_mut(), 0, std::ptr::null(), 0, 0) != 0 {
                return Err("SHA-256 is not available".to_string());
            }
            let mut buf = vec![0u8; 1 << 20];
            loop {
                let n = file.read(&mut buf).map_err(|e| format!("{}: {e}", path.display()))?;
                if n == 0 {
                    break;
                }
                if BCryptHashData(hash, buf.as_ptr(), n as u32, 0) != 0 {
                    return Err("SHA-256 failed".into());
                }
            }
            let mut out = [0u8; 32];
            if BCryptFinishHash(hash, out.as_mut_ptr(), 32, 0) != 0 {
                return Err("SHA-256 failed".into());
            }
            Ok(out.iter().map(|b| format!("{b:02x}")).collect())
        })();
        if !hash.is_null() {
            BCryptDestroyHash(hash);
        }
        BCryptCloseAlgorithmProvider(alg, 0);
        result
    }
}

/// The helper's arguments, when this program was started as the helper.
pub fn helper_args() -> Option<Vec<OsString>> {
    let mut args = std::env::args_os().skip(1);
    (args.next().as_deref() == Some(OsStr::new(ARG))).then(|| args.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_of_a_file() {
        let p = std::env::temp_dir().join(format!("openxiii-update-sha-{}", std::process::id()));
        std::fs::write(&p, b"abc").unwrap();
        assert_eq!(sha256_file(&p).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        std::fs::write(&p, b"").unwrap();
        assert_eq!(sha256_file(&p).unwrap(), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn helper_arguments() {
        let dir = std::env::temp_dir().join(format!("openxiii-update-args-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("XIII.exe"), b"x").unwrap();
        let sha = "AB".repeat(32);
        let url = crate::download_url("0.1.3", "OpenXIII-Enhanced-windows.zip");
        let args = |url: &str, sha: &str| -> Vec<OsString> {
            [dir.as_os_str(), "0.1.3".as_ref(), url.as_ref(), sha.as_ref(), "123".as_ref(), "42".as_ref()].iter().map(|s| s.to_os_string()).collect()
        };
        let job = parse(&args(&url, &sha)).unwrap();
        assert_eq!((job.sha256.as_str(), job.size, job.parent), ("ab".repeat(32).as_str(), 123, 42));
        assert!(parse(&args("https://example.com/releases/download/v0.1.3/x.zip", &sha)).is_none());
        assert!(parse(&args(&url, "12")).is_none());
        assert!(parse(&args(&url, &sha)[..5]).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
