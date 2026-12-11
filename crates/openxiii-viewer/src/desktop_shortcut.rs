//! Optional desktop shortcut offered by the launcher when the player points to the original game.
//!
//! It is named after the edition and shows the executable's own icon, OpenXIII's logo (build.rs).

#[cfg(windows)]
use std::path::Path;

/// Name of the shortcut made by versions up to 0.1.9.
#[cfg(windows)]
const OLD_SHORTCUT_NAME: &str = "XIII";
/// Description written in the shortcuts made here.
#[cfg(windows)]
const SHORTCUT_DESCRIPTION: &str = "OpenXIII";

/// Creates `<desktop>\<crate::SHORTCUT_NAME>.lnk` to this executable, in place of the one an earlier
/// version made under its old name. Failures are silent: the shortcut is only a convenience.
#[cfg(windows)]
pub fn create_on_desktop() {
    let (Some(desktop), Ok(exe)) = (win::desktop_dir(), std::env::current_exe()) else { return };
    if win::create_shortcut(&desktop.join(format!("{}.lnk", crate::SHORTCUT_NAME)), &exe).is_ok() {
        if let Some(folder) = exe.parent() {
            remove_old_shortcut(&desktop, folder);
        }
    }
}

/// Removes `<desktop>\XIII.lnk` if an earlier version made it for the executable's `folder`. The
/// original game's shortcut may have the same name: any other link is left alone.
#[cfg(windows)]
fn remove_old_shortcut(desktop: &Path, folder: &Path) {
    let old = desktop.join(format!("{OLD_SHORTCUT_NAME}.lnk"));
    let Some((description, start_in)) = std::fs::read(&old).ok().and_then(|bytes| link_strings(&bytes)) else { return };
    if description == SHORTCUT_DESCRIPTION && start_in.to_lowercase() == folder.to_string_lossy().to_lowercase() {
        let _ = std::fs::remove_file(&old);
    }
}

/// Description and working directory of a shell link (MS-SHLLINK: header, target identifiers,
/// link information, then the counted UTF-16 strings present by the header's flags).
#[cfg(any(windows, test))]
fn link_strings(bytes: &[u8]) -> Option<(String, String)> {
    const IDENTIFIERS: u32 = 1;
    const INFORMATION: u32 = 2;
    const NAME: u32 = 4;
    const RELATIVE_PATH: u32 = 8;
    const WORKING_DIR: u32 = 0x10;
    const UNICODE: u32 = 0x80;
    let word = |at: usize| Some(u16::from_le_bytes(bytes.get(at..at.checked_add(2)?)?.try_into().ok()?) as usize);
    let long = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?));
    let flags = long(0x14)?;
    if long(0)? != 0x4C || flags & UNICODE == 0 {
        return None;
    }
    let mut at = 0x4C;
    if flags & IDENTIFIERS != 0 {
        at += 2 + word(at)?;
    }
    if flags & INFORMATION != 0 {
        at += long(at)? as usize;
    }
    let mut string = |flag: u32| {
        if flags & flag == 0 {
            return Some(String::new());
        }
        let end = at + 2 + 2 * word(at)?;
        let units: Vec<u16> = bytes.get(at + 2..end)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        at = end;
        Some(String::from_utf16_lossy(&units))
    };
    let description = string(NAME)?;
    string(RELATIVE_PATH)?;
    Some((description, string(WORKING_DIR)?))
}

#[cfg(windows)]
pub use win::{ask_with_checkbox, create_shortcut, with_progress};

/// Runs `work` (which calls its argument once per step done, with the next step's text) while a
/// window shows its progress over `steps` steps; returns when it is finished. Without that
/// window (another system), `work` simply runs.
#[cfg(not(windows))]
pub fn with_progress(_title: &str, _text: &str, _steps: u32, work: impl FnOnce(&(dyn Fn(&str) + Sync)) + Send) {
    work(&|_: &str| {});
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};

    type HRESULT = i32;

    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);

    const CLSID_SHELL_LINK: Guid = Guid(0x00021401, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    const IID_ISHELL_LINK_W: Guid = Guid(0x000214F9, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    const IID_IPERSIST_FILE: Guid = Guid(0x0000010B, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    const FOLDERID_DESKTOP: Guid = Guid(0xB4BFCC3A, 0xDB2C, 0x424C, [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41]);
    const CLSCTX_INPROC_SERVER: u32 = 1;
    const COINIT_APARTMENTTHREADED: u32 = 2;

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> HRESULT;
        fn CoUninitialize();
        fn CoCreateInstance(clsid: *const Guid, outer: *mut c_void, ctx: u32, iid: *const Guid, out: *mut *mut c_void) -> HRESULT;
        fn CoTaskMemFree(p: *mut c_void);
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: *mut c_void, out: *mut *mut u16) -> HRESULT;
    }

    /// The first methods of IShellLinkW, up to SetPath (vtable order of ShObjIdl.h).
    #[repr(C)]
    struct ShellLinkVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> HRESULT,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_path: usize,
        get_id_list: usize,
        set_id_list: usize,
        get_description: usize,
        set_description: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
        get_working_directory: usize,
        set_working_directory: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
        get_arguments: usize,
        set_arguments: usize,
        get_hotkey: usize,
        set_hotkey: usize,
        get_show_cmd: usize,
        set_show_cmd: usize,
        get_icon_location: usize,
        set_icon_location: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> HRESULT,
        set_relative_path: usize,
        resolve: usize,
        set_path: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
    }

    /// IPersistFile up to Save.
    #[repr(C)]
    struct PersistFileVtbl {
        query_interface: usize,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_class_id: usize,
        is_dirty: usize,
        load: usize,
        save: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> HRESULT,
    }

    fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
        s.as_ref().encode_wide().chain([0]).collect()
    }

    fn check(hr: HRESULT) -> Result<(), HRESULT> {
        if hr < 0 { Err(hr) } else { Ok(()) }
    }

    /// The user's desktop folder (follows redirection, e.g. to a synced folder).
    pub fn desktop_dir() -> Option<PathBuf> {
        let mut p: *mut u16 = std::ptr::null_mut();
        let hr = unsafe { SHGetKnownFolderPath(&FOLDERID_DESKTOP, 0, std::ptr::null_mut(), &mut p) };
        if p.is_null() {
            return None;
        }
        let path = (hr >= 0).then(|| {
            let len = (0..).take_while(|&i| unsafe { *p.add(i) } != 0).count();
            PathBuf::from(String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, len) }))
        });
        unsafe { CoTaskMemFree(p.cast()) };
        path
    }

    /// Shell link `lnk` to `target` (working directory: its folder), with the
    /// target's own icon.
    pub fn create_shortcut(lnk: &Path, target: &Path) -> Result<(), HRESULT> {
        let init = unsafe { CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED) };
        let result = unsafe { write_link(lnk, target) };
        if init >= 0 {
            unsafe { CoUninitialize() };
        }
        result
    }

    unsafe fn write_link(lnk: &Path, target: &Path) -> Result<(), HRESULT> {
        let mut link: *mut c_void = std::ptr::null_mut();
        check(CoCreateInstance(&CLSID_SHELL_LINK, std::ptr::null_mut(), CLSCTX_INPROC_SERVER, &IID_ISHELL_LINK_W, &mut link))?;
        let vt = &**(link as *mut *const ShellLinkVtbl);
        let result = (|| {
            check((vt.set_path)(link, wide(target).as_ptr()))?;
            if let Some(dir) = target.parent() {
                check((vt.set_working_directory)(link, wide(dir).as_ptr()))?;
            }
            check((vt.set_description)(link, wide(super::SHORTCUT_DESCRIPTION).as_ptr()))?;
            // The executable's first icon.
            check((vt.set_icon_location)(link, wide(target).as_ptr(), 0))?;
            let mut file: *mut c_void = std::ptr::null_mut();
            check((vt.query_interface)(link, &IID_IPERSIST_FILE, &mut file))?;
            let pf = &**(file as *mut *const PersistFileVtbl);
            let saved = check((pf.save)(file, wide(lnk).as_ptr(), 1));
            (pf.release)(file);
            saved
        })();
        (vt.release)(link);
        result
    }

    // Task dialog with a check box (comctl32 version 6, reached through an activation context
    // built from the manifest resource 2 embedded by build.rs; the process itself keeps no manifest).

    #[repr(C)]
    struct ActCtxW {
        size: u32,
        flags: u32,
        source: *const u16,
        processor_architecture: u16,
        lang_id: u16,
        assembly_directory: *const u16,
        resource_name: *const u16,
        application_name: *const u16,
        module: *mut c_void,
    }

    const ACTCTX_FLAG_RESOURCE_NAME_VALID: u32 = 0x8;
    const ACTCTX_FLAG_HMODULE_VALID: u32 = 0x80;
    const INVALID_HANDLE_VALUE: isize = -1;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
        fn CreateActCtxW(ctx: *const ActCtxW) -> isize;
        fn ActivateActCtx(ctx: isize, cookie: *mut usize) -> i32;
        fn DeactivateActCtx(flags: u32, cookie: usize) -> i32;
        fn ReleaseActCtx(ctx: isize);
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    }

    #[repr(C, packed(1))]
    struct TaskDialogButton {
        id: i32,
        text: *const u16,
    }

    #[repr(C, packed(1))]
    struct TaskDialogConfig {
        size: u32,
        parent: *mut c_void,
        instance: *mut c_void,
        flags: u32,
        common_buttons: u32,
        window_title: *const u16,
        main_icon: *const u16,
        main_instruction: *const u16,
        content: *const u16,
        button_count: u32,
        buttons: *const TaskDialogButton,
        default_button: i32,
        radio_button_count: u32,
        radio_buttons: *const TaskDialogButton,
        default_radio_button: i32,
        verification_text: *const u16,
        expanded_information: *const u16,
        expanded_control_text: *const u16,
        collapsed_control_text: *const u16,
        footer_icon: *const u16,
        footer: *const u16,
        callback: *const c_void,
        callback_data: isize,
        width: u32,
    }

    type TaskDialogIndirectFn = unsafe extern "system" fn(*const TaskDialogConfig, *mut i32, *mut i32, *mut i32) -> HRESULT;

    const TDCBF_OK_BUTTON: u32 = 0x1;
    const TDCBF_CANCEL_BUTTON: u32 = 0x8;
    const IDOK: i32 = 1;
    const TD_INFORMATION_ICON: usize = 0xFFFD;

    /// OK/Cancel dialog with a check box (unchecked at first): Some((ok, checked)), or None when the
    /// task dialog is not available.
    pub fn ask_with_checkbox(title: &str, text: &str, checkbox: &str) -> Option<(bool, bool)> {
        with_comctl6(|| unsafe { show(title, text, checkbox) })
    }

    /// `f` with comctl32 version 6 active (None when it cannot be).
    fn with_comctl6<T>(f: impl FnOnce() -> Option<T>) -> Option<T> {
        unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            let ctx = ActCtxW {
                size: std::mem::size_of::<ActCtxW>() as u32,
                flags: ACTCTX_FLAG_RESOURCE_NAME_VALID | ACTCTX_FLAG_HMODULE_VALID,
                source: std::ptr::null(),
                processor_architecture: 0,
                lang_id: 0,
                assembly_directory: std::ptr::null(),
                resource_name: 2 as *const u16,
                application_name: std::ptr::null(),
                module,
            };
            let handle = CreateActCtxW(&ctx);
            if handle == INVALID_HANDLE_VALUE {
                return None;
            }
            let mut cookie = 0usize;
            let answer = if ActivateActCtx(handle, &mut cookie) != 0 {
                let answer = f();
                DeactivateActCtx(0, cookie);
                answer
            } else {
                None
            };
            ReleaseActCtx(handle);
            answer
        }
    }

    fn task_dialog_fn() -> Option<TaskDialogIndirectFn> {
        unsafe {
            let comctl = LoadLibraryW(wide("comctl32.dll").as_ptr());
            if comctl.is_null() {
                return None;
            }
            let proc = GetProcAddress(comctl, b"TaskDialogIndirect\0".as_ptr());
            (!proc.is_null()).then(|| std::mem::transmute::<*mut c_void, TaskDialogIndirectFn>(proc))
        }
    }

    #[link(name = "user32")]
    extern "system" {
        fn SendMessageW(window: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
    }

    const TDF_SHOW_PROGRESS_BAR: u32 = 0x0200;
    const TDF_CALLBACK_TIMER: u32 = 0x0800;
    const TDN_CREATED: u32 = 0;
    const TDN_BUTTON_CLICKED: u32 = 2;
    const TDN_TIMER: u32 = 4;
    const TDM_CLICK_BUTTON: u32 = 0x0400 + 102;
    const TDM_SET_PROGRESS_BAR_POS: u32 = 0x0400 + 106;
    const TDM_SET_ELEMENT_TEXT: u32 = 0x0400 + 108;
    const TDM_ENABLE_BUTTON: u32 = 0x0400 + 111;
    const TDE_CONTENT: usize = 0;
    const S_FALSE: HRESULT = 1;

    /// What the work thread tells the window.
    struct Progress {
        steps: u32,
        done: std::sync::atomic::AtomicU32,
        finished: std::sync::atomic::AtomicBool,
        /// The current step's text (shown when `shown` differs from `version`).
        text: std::sync::Mutex<(u32, Vec<u16>)>,
        shown: std::sync::atomic::AtomicU32,
        /// The text being shown (kept alive while the window shows it).
        showing: std::sync::Mutex<Vec<u16>>,
    }

    unsafe extern "system" fn progress_callback(window: *mut c_void, msg: u32, _wparam: usize, _lparam: isize, data: isize) -> HRESULT {
        use std::sync::atomic::Ordering::{Acquire, Relaxed};
        let p = &*(data as *const Progress);
        match msg {
            TDN_CREATED => {
                SendMessageW(window, TDM_ENABLE_BUTTON, IDOK as usize, 0);
            }
            TDN_TIMER => {
                let done = p.done.load(Acquire).min(p.steps);
                SendMessageW(window, TDM_SET_PROGRESS_BAR_POS, (done * 100 / p.steps.max(1)) as usize, 0);
                if let (Ok(text), Ok(mut showing)) = (p.text.lock(), p.showing.lock()) {
                    if text.0 != p.shown.load(Relaxed) {
                        p.shown.store(text.0, Relaxed);
                        *showing = text.1.clone();
                        SendMessageW(window, TDM_SET_ELEMENT_TEXT, TDE_CONTENT, showing.as_ptr() as isize);
                    }
                }
                if p.finished.load(Acquire) {
                    SendMessageW(window, TDM_CLICK_BUTTON, IDOK as usize, 0);
                }
            }
            TDN_BUTTON_CLICKED if !p.finished.load(Acquire) => return S_FALSE,
            _ => {}
        }
        0
    }

    /// See the version for other systems.
    pub fn with_progress(title: &str, text: &str, steps: u32, work: impl FnOnce(&(dyn Fn(&str) + Sync)) + Send) {
        use std::sync::atomic::Ordering::{AcqRel, Release};
        let progress = Progress {
            steps,
            done: 0.into(),
            finished: false.into(),
            text: std::sync::Mutex::new((0, wide(text))),
            shown: 0.into(),
            showing: std::sync::Mutex::new(Vec::new()),
        };
        let p = &progress;
        std::thread::scope(|scope| {
            let worker = scope.spawn(move || {
                work(&|next: &str| {
                    p.done.fetch_add(1, AcqRel);
                    if next.is_empty() {
                        return;
                    }
                    if let Ok(mut t) = p.text.lock() {
                        *t = (t.0 + 1, wide(format!("{}\n\n{next}", text_of(&t.1))));
                    }
                });
                p.finished.store(true, Release);
            });
            let shown = with_comctl6(|| unsafe {
                let task_dialog = task_dialog_fn()?;
                let title = wide(title);
                let first = wide(text);
                let mut config: TaskDialogConfig = std::mem::zeroed();
                config.size = std::mem::size_of::<TaskDialogConfig>() as u32;
                config.flags = TDF_SHOW_PROGRESS_BAR | TDF_CALLBACK_TIMER;
                config.common_buttons = TDCBF_OK_BUTTON;
                config.window_title = title.as_ptr();
                config.main_icon = TD_INFORMATION_ICON as *const u16;
                config.content = first.as_ptr();
                config.callback = progress_callback as *const c_void;
                config.callback_data = p as *const Progress as isize;
                check(task_dialog(&config, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut())).ok()
            });
            if shown.is_none() {
                // No window: the work goes on alone.
            }
            let _ = worker.join();
        });
    }

    /// The first paragraph of a wide text (the text given at the start).
    fn text_of(w: &[u16]) -> String {
        let s = String::from_utf16_lossy(w.strip_suffix(&[0]).unwrap_or(w));
        s.split("\n\n").next().unwrap_or("").to_string()
    }

    unsafe fn show(title: &str, text: &str, checkbox: &str) -> Option<(bool, bool)> {
        let task_dialog = task_dialog_fn()?;
        let (title, text, checkbox) = (wide(title), wide(text), wide(checkbox));
        let mut config: TaskDialogConfig = std::mem::zeroed();
        config.size = std::mem::size_of::<TaskDialogConfig>() as u32;
        // No flag: the check box starts unchecked (the player opts in).
        config.flags = 0;
        config.common_buttons = TDCBF_OK_BUTTON | TDCBF_CANCEL_BUTTON;
        config.window_title = title.as_ptr();
        config.main_icon = TD_INFORMATION_ICON as *const u16;
        config.content = text.as_ptr();
        config.default_button = IDOK;
        config.verification_text = checkbox.as_ptr();
        let (mut button, mut checked) = (0i32, 0i32);
        check(task_dialog(&config, &mut button, std::ptr::null_mut(), &mut checked)).ok()?;
        Some((button == IDOK, checked != 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn shortcut_is_written() {
        let dir = std::env::temp_dir().join(format!("oxiii-shortcut-lnk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let lnk = dir.join("OpenXIII.lnk");
        let exe = std::env::current_exe().unwrap();
        create_shortcut(&lnk, &exe).unwrap();
        let bytes = std::fs::read(&lnk).unwrap();
        assert_eq!(&bytes[0..4], &[0x4C, 0, 0, 0]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The shortcut of an earlier version goes away; the original game's own, with the same name,
    /// and one made for another folder stay.
    #[cfg(windows)]
    #[test]
    fn only_our_old_shortcut_is_removed() {
        let dir = std::env::temp_dir().join(format!("oxiii-shortcut-old-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let lnk = dir.join("XIII.lnk");
        let exe = std::env::current_exe().unwrap();
        let folder = exe.parent().unwrap();
        create_shortcut(&lnk, &exe).unwrap();
        let ours = std::fs::read(&lnk).unwrap();
        assert_eq!(link_strings(&ours), Some(("OpenXIII".to_string(), folder.to_string_lossy().into_owned())));
        remove_old_shortcut(&dir, &dir);
        assert!(lnk.exists(), "made for another folder");
        // The same link with another description, as another program's.
        let wide: Vec<u8> = "OpenXIII".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut other = ours.clone();
        let at = other.windows(wide.len() + 2).position(|w| w[..2] == [8, 0] && w[2..] == wide[..]).unwrap() + 2;
        other[at] = b'X';
        std::fs::write(&lnk, &other).unwrap();
        remove_old_shortcut(&dir, folder);
        assert!(lnk.exists(), "not made by OpenXIII");
        std::fs::write(&lnk, &ours).unwrap();
        remove_old_shortcut(&dir, folder);
        assert!(!lnk.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_link_is_not_read() {
        assert_eq!(link_strings(b""), None);
        let mut cut = vec![0u8; 0x4C];
        cut[0] = 0x4C;
        cut[0x14] = 0x84;
        assert_eq!(link_strings(&cut), None);
    }
}
