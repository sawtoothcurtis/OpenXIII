//! Windows: the question in a task dialog with three named buttons, and the update's progress in a
//! task dialog with a progress bar (the system's own windows). The program has no manifest asking for
//! the version 6 common controls, which hold the task dialog: they are taken for these windows only
//! (activation context), and when they cannot be, a plain message box asks instead.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{BOOL, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, WPARAM};
use windows_sys::Win32::System::ApplicationInstallationAndServicing::{ActivateActCtx, CreateActCtxW, DeactivateActCtx, ReleaseActCtx, ACTCTXW};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::Controls::{
    TASKDIALOGCONFIG, TASKDIALOG_BUTTON, TASKDIALOG_NOTIFICATIONS, TDCBF_CANCEL_BUTTON, TDE_CONTENT, TDF_ALLOW_DIALOG_CANCELLATION,
    TDF_CALLBACK_TIMER, TDF_POSITION_RELATIVE_TO_WINDOW, TDF_SHOW_PROGRESS_BAR, TDM_CLICK_BUTTON, TDM_SET_ELEMENT_TEXT,
    TDM_SET_PROGRESS_BAR_POS, TDM_SET_PROGRESS_BAR_RANGE, TDN_BUTTON_CLICKED, TDN_CREATED, TDN_TIMER, TD_INFORMATION_ICON,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, SendMessageW, IDCANCEL, IDYES, MB_DEFBUTTON2, MB_ICONINFORMATION, MB_ICONQUESTION, MB_SETFOREGROUND, MB_YESNO};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

// Asks for version 6 of the common controls (needed for the task dialog).
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
  </dependentAssembly></dependency>
</assembly>
"#;

type TaskDialogIndirect = unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut BOOL) -> i32;

/// Calls `show` with TaskDialogIndirect, the version 6 common controls active. None when the task
/// dialog is not available.
fn with_task_dialog<R>(show: impl FnOnce(TaskDialogIndirect) -> Option<R>) -> Option<R> {
    let manifest = std::env::temp_dir().join(format!("OpenXIII-dialog-{}.manifest", std::process::id()));
    std::fs::write(&manifest, MANIFEST).ok()?;
    let source = wide(&manifest.to_string_lossy());
    let ctx_info = ACTCTXW { cbSize: std::mem::size_of::<ACTCTXW>() as u32, lpSource: source.as_ptr(), ..unsafe { std::mem::zeroed() } };
    unsafe {
        let ctx: HANDLE = CreateActCtxW(&ctx_info);
        let _ = std::fs::remove_file(&manifest);
        if ctx == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut cookie = 0usize;
        let result = (|| {
            if ActivateActCtx(ctx, &mut cookie) == 0 {
                return None;
            }
            let lib = LoadLibraryW(wide("comctl32.dll").as_ptr());
            if lib.is_null() {
                return None;
            }
            let f = GetProcAddress(lib, c"TaskDialogIndirect".as_ptr().cast())?;
            show(std::mem::transmute::<_, TaskDialogIndirect>(f))
        })();
        if cookie != 0 {
            DeactivateActCtx(0, cookie);
        }
        ReleaseActCtx(ctx);
        result
    }
}

/// Shows a task dialog with `buttons` (id, label), the first one by default.
fn task_dialog(title: &str, heading: &str, text: &str, buttons: &[(i32, &str)]) -> Option<i32> {
    with_task_dialog(|f| unsafe {
        let labels: Vec<Vec<u16>> = buttons.iter().map(|(_, l)| wide(l)).collect();
        let list: Vec<TASKDIALOG_BUTTON> =
            buttons.iter().zip(&labels).map(|((id, _), l)| TASKDIALOG_BUTTON { nButtonID: *id, pszButtonText: l.as_ptr() }).collect();
        let (title, heading, text) = (wide(title), wide(heading), wide(text));
        let mut config: TASKDIALOGCONFIG = std::mem::zeroed();
        config.cbSize = std::mem::size_of::<TASKDIALOGCONFIG>() as u32;
        config.dwFlags = TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW;
        config.pszWindowTitle = title.as_ptr();
        config.Anonymous1.pszMainIcon = TD_INFORMATION_ICON;
        config.pszMainInstruction = heading.as_ptr();
        config.pszContent = text.as_ptr();
        config.cButtons = list.len() as u32;
        config.pButtons = list.as_ptr();
        config.nDefaultButton = buttons.first().map_or(0, |b| b.0);
        let mut pressed = 0;
        (f(&config, &mut pressed, std::ptr::null_mut(), std::ptr::null_mut()) >= 0).then_some(pressed)
    })
}

pub fn message_box(title: &str, text: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide(title).as_ptr(), flags | MB_SETFOREGROUND) }
}

/// The three answers, Yes/No message box when the task dialog is not available (No is "later").
pub fn ask(title: &str, heading: &str, text: &str, install: &str, later: &str, never: &str) -> super::Answer {
    use super::Answer;
    const INSTALL: i32 = 1001;
    const LATER: i32 = 1002;
    const NEVER: i32 = 1003;
    match task_dialog(title, heading, text, &[(INSTALL, install), (LATER, later), (NEVER, never)]) {
        Some(INSTALL) => Answer::Install,
        Some(NEVER) => Answer::Never,
        Some(_) => Answer::Later,
        None => {
            if message_box(title, &format!("{heading}\n\n{text}\n\n{install}?"), MB_YESNO | MB_ICONINFORMATION) == IDYES {
                Answer::Install
            } else {
                Answer::Later
            }
        }
    }
}

/// Where a long task is, shared between the thread doing it and its progress window.
#[derive(Default)]
pub struct Progress {
    pub text: String,
    /// 0 to 1000.
    pub permille: u32,
    /// The task is over: the window closes.
    pub done: bool,
}

struct Watch<'a> {
    progress: &'a Mutex<Progress>,
    cancel: &'a AtomicBool,
    shown: String,
    /// When the window opened: clicks of the first second are not taken (a key still held from
    /// the question before, for example).
    opened: Instant,
    /// The "stop the update?" question is open.
    confirming: bool,
}

const S_OK: i32 = 0;
const S_FALSE: i32 = 1;

unsafe extern "system" fn progress_callback(hwnd: HWND, msg: TASKDIALOG_NOTIFICATIONS, _w: WPARAM, _l: LPARAM, data: isize) -> i32 {
    let watch = &mut *(data as *mut Watch);
    let (text, permille, done) = {
        let p = watch.progress.lock().unwrap_or_else(|e| e.into_inner());
        (p.text.clone(), p.permille.min(1000), p.done)
    };
    match msg {
        TDN_CREATED | TDN_TIMER => {
            if msg == TDN_CREATED {
                SendMessageW(hwnd, TDM_SET_PROGRESS_BAR_RANGE as u32, 0, (1000 << 16) as LPARAM);
            }
            SendMessageW(hwnd, TDM_SET_PROGRESS_BAR_POS as u32, permille as WPARAM, 0);
            if text != watch.shown {
                let w = wide(&text);
                SendMessageW(hwnd, TDM_SET_ELEMENT_TEXT as u32, TDE_CONTENT as WPARAM, w.as_ptr() as LPARAM);
                watch.shown = text;
            }
            if done && !watch.confirming {
                SendMessageW(hwnd, TDM_CLICK_BUTTON as u32, IDCANCEL as WPARAM, 0);
            }
            S_OK
        }
        // Cancel, Escape or the close box: after a "stop the update?" question (No by default), the
        // task is told; the window stays until the task is over.
        TDN_BUTTON_CLICKED if !done => {
            if watch.opened.elapsed() >= Duration::from_secs(1) && !watch.confirming && !watch.cancel.load(Ordering::SeqCst) {
                watch.confirming = true;
                let (q, t) = (wide("Stop the update? The current version is kept."), wide("OpenXIII"));
                let answer = MessageBoxW(hwnd, q.as_ptr(), t.as_ptr(), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2);
                watch.confirming = false;
                if answer == IDYES {
                    watch.cancel.store(true, Ordering::SeqCst);
                }
            }
            S_FALSE
        }
        _ => S_OK,
    }
}

/// A window with a progress bar and a Cancel button while another thread does a task described by
/// `progress`; Cancel sets `cancel`. Returns when `progress.done` is set, false at once when the
/// window cannot be shown.
pub fn show_progress(title: &str, heading: &str, progress: &Mutex<Progress>, cancel: &AtomicBool) -> bool {
    with_task_dialog(|f| unsafe {
        let first = progress.lock().unwrap_or_else(|e| e.into_inner()).text.clone();
        let mut watch = Watch { progress, cancel, shown: first.clone(), opened: Instant::now(), confirming: false };
        let (title, heading, text) = (wide(title), wide(heading), wide(&first));
        let mut config: TASKDIALOGCONFIG = std::mem::zeroed();
        config.cbSize = std::mem::size_of::<TASKDIALOGCONFIG>() as u32;
        config.dwFlags = TDF_ALLOW_DIALOG_CANCELLATION | TDF_SHOW_PROGRESS_BAR | TDF_CALLBACK_TIMER;
        config.dwCommonButtons = TDCBF_CANCEL_BUTTON;
        config.pszWindowTitle = title.as_ptr();
        config.Anonymous1.pszMainIcon = TD_INFORMATION_ICON;
        config.pszMainInstruction = heading.as_ptr();
        config.pszContent = text.as_ptr();
        config.pfCallback = Some(progress_callback);
        config.lpCallbackData = &mut watch as *mut Watch as isize;
        config.cxWidth = 260;
        (f(&config, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) >= 0).then_some(())
    })
    .is_some()
}
