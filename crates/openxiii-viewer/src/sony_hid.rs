//! PlayStation gamepads read straight from their HID reports (Windows). Windows.Gaming.Input,
//! which gilrs uses, may not list a DualSense connected over Bluetooth although Windows has it as
//! a game controller; pad.rs then takes it from here. Read only: nothing is sent to the gamepad.
//!
//! One thread looks for the gamepads every second and one thread per gamepad waits for its
//! reports. A gamepad counts once its first report has come: one that is paired but switched off
//! does not.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::pad_keys::{B_A, B_B, B_BACK, B_HIGH, B_LB, B_LEFT, B_LOW, B_RB, B_RIGHT, B_START, B_THUMB_L, B_THUMB_R, B_X, B_Y};

const SONY: u16 = 0x054C;
/// Stick dead zone, the one gilrs applies to the gamepads it reads.
const DEAD_ZONE: f32 = 0.1;
/// Time left to Windows.Gaming.Input to list a gamepad before it is taken from here.
const SETTLE: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Model {
    DualShock4,
    DualSense,
}

pub fn model(vendor: u16, product: u16) -> Option<Model> {
    match (vendor, product) {
        // DualShock 4 (two versions) and its wireless adapter.
        (SONY, 0x05C4 | 0x09CC | 0x0BA0) => Some(Model::DualShock4),
        // DualSense and DualSense Edge.
        (SONY, 0x0CE6 | 0x0DF2) => Some(Model::DualSense),
        _ => None,
    }
}

/// State of a gamepad: axes lx, ly, rx, ry (−1…1, Y down), lt, rt (0…1); buttons as pad_keys.rs's
/// bits.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Reading {
    pub axes: [f32; 6],
    pub buttons: u32,
}

fn stick(x: u8, y: u8) -> (f32, f32) {
    let f = |v: u8| ((f32::from(v) - 128.0) / 127.0).clamp(-1.0, 1.0);
    let (x, y) = (f(x), f(y));
    let magnitude = x.hypot(y).min(1.0);
    if magnitude <= DEAD_ZONE {
        return (0.0, 0.0);
    }
    let norm = (magnitude - DEAD_ZONE) / (1.0 - DEAD_ZONE) / magnitude;
    (x * norm, y * norm)
}

/// State in an input report (`report[0]` is its number), None for another report.
///
/// Full reports: DualSense 0x01 of 64 bytes (USB) and 0x31 (Bluetooth), DualShock 4 0x11
/// (Bluetooth). Both send the short 0x01 over Bluetooth until a program asks for the full one; the
/// DualShock 4's USB report begins like it.
pub fn parse(model: Model, report: &[u8]) -> Option<Reading> {
    let id = *report.first()?;
    // Start of the data, and place in it of the triggers and of the first button byte.
    let (start, triggers, buttons) = match (model, id) {
        (Model::DualSense, 0x31) => (2, 4, 7),
        (Model::DualSense, 0x01) if report.len() == 64 => (1, 4, 7),
        (Model::DualShock4, 0x11) => (3, 7, 4),
        (_, 0x01) => (1, 7, 4),
        _ => return None,
    };
    let d = report.get(start..start + 9)?;
    let (lx, ly) = stick(d[0], d[1]);
    let (rx, ry) = stick(d[2], d[3]);
    let trigger = |v: u8| f32::from(v) / 255.0;
    let (b0, b1) = (d[buttons], d[buttons + 1]);
    // Hat: 0 up, then clockwise by eighths; 8 at rest.
    let mut bits = match b0 & 0x0F {
        0 => B_HIGH,
        1 => B_HIGH | B_RIGHT,
        2 => B_RIGHT,
        3 => B_RIGHT | B_LOW,
        4 => B_LOW,
        5 => B_LOW | B_LEFT,
        6 => B_LEFT,
        7 => B_LEFT | B_HIGH,
        _ => 0,
    };
    for (byte, mask, bit) in [
        (b0, 0x10, B_X),
        (b0, 0x20, B_A),
        (b0, 0x40, B_B),
        (b0, 0x80, B_Y),
        (b1, 0x01, B_LB),
        (b1, 0x02, B_RB),
        (b1, 0x10, B_BACK),
        (b1, 0x20, B_START),
        (b1, 0x40, B_THUMB_L),
        (b1, 0x80, B_THUMB_R),
    ] {
        if byte & mask != 0 {
            bits |= bit;
        }
    }
    Some(Reading { axes: [lx, ly, rx, ry, trigger(d[triggers]), trigger(d[triggers + 1])], buttons: bits })
}

/// A gamepad whose reports arrive.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SonyPad {
    /// Stays the same when the gamepad is switched off and on again.
    pub id: u32,
    pub vendor: u16,
    pub product: u16,
    pub reading: Reading,
}

/// The gamepads of `sony` that gilrs does not have: for each product, as many as it lists
/// (`listed`) are left to it.
pub fn unlisted(sony: &[SonyPad], listed: &[(u16, u16)]) -> Vec<SonyPad> {
    let mut listed = listed.to_vec();
    sony.iter()
        .copied()
        .filter(|p| match listed.iter().position(|&l| l == (p.vendor, p.product)) {
            Some(i) => {
                listed.swap_remove(i);
                false
            }
            None => true,
        })
        .collect()
}

/// Gamepads Steam asks games not to open (it gives them as Xbox gamepads instead):
/// "0x054c/0x0ce6,...".
fn ignored(list: &str, vendor: u16, product: u16) -> bool {
    list.to_ascii_lowercase().contains(&format!("0x{vendor:04x}/0x{product:04x}"))
}

struct Device {
    id: u32,
    vendor: u16,
    product: u16,
    alive: AtomicBool,
    /// Time of the first report and last state.
    state: Mutex<Option<(Instant, Reading)>>,
}

type Devices = Arc<Mutex<Vec<Arc<Device>>>>;

pub struct SonyPads {
    stop: Arc<AtomicBool>,
    devices: Devices,
}

impl SonyPads {
    /// Starts looking for the gamepads; None where they are not read here.
    pub fn start() -> Option<Self> {
        let (stop, devices) = (Arc::new(AtomicBool::new(false)), Devices::default());
        platform::start(stop.clone(), devices.clone()).then_some(SonyPads { stop, devices })
    }

    /// The gamepads whose reports arrive, at rest while another program's window is in front (as
    /// Windows.Gaming.Input gives its own).
    pub fn read(&self) -> Vec<SonyPad> {
        let in_front = platform::in_front();
        let Ok(devices) = self.devices.lock() else { return Vec::new() };
        devices
            .iter()
            .filter(|d| d.alive.load(Ordering::Acquire))
            .filter_map(|d| {
                let (since, reading) = (*d.state.lock().ok()?)?;
                let reading = if in_front { reading } else { Reading::default() };
                (since.elapsed() >= SETTLE).then_some(SonyPad { id: d.id, vendor: d.vendor, product: d.product, reading })
            })
            .collect()
    }
}

impl Drop for SonyPads {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::ffi::c_void;

    const RIM_TYPEHID: u32 = 2;
    const RIDI_DEVICENAME: u32 = 0x2000_0007;
    const RIDI_DEVICEINFO: u32 = 0x2000_000B;
    const GENERIC_READ: u32 = 0x8000_0000;
    const FILE_SHARE_READ_WRITE: u32 = 3;
    const OPEN_EXISTING: u32 = 3;
    const INVALID_HANDLE: isize = -1;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct RawInputDevice {
        handle: isize,
        kind: u32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetRawInputDeviceList(list: *mut RawInputDevice, count: *mut u32, size: u32) -> u32;
        fn GetRawInputDeviceInfoW(device: isize, command: u32, data: *mut c_void, size: *mut u32) -> u32;
        fn GetForegroundWindow() -> *mut c_void;
        fn GetWindowThreadProcessId(window: *mut c_void, process: *mut u32) -> u32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateFileW(name: *const u16, access: u32, share: u32, security: *const c_void, creation: u32, flags: u32, template: isize) -> isize;
        fn ReadFile(file: isize, buffer: *mut u8, size: u32, read: *mut u32, overlapped: *mut c_void) -> i32;
        fn CloseHandle(handle: isize) -> i32;
        fn GetCurrentProcessId() -> u32;
    }

    /// A window of this process is in front.
    pub fn in_front() -> bool {
        let mut pid = 0;
        // SAFETY: plain queries.
        unsafe {
            let w = GetForegroundWindow();
            !w.is_null() && GetWindowThreadProcessId(w, &mut pid) != 0 && pid == GetCurrentProcessId()
        }
    }

    /// Connected PlayStation gamepads: path (null-terminated), vendor, product.
    fn present() -> Vec<(Vec<u16>, u16, u16)> {
        let size = std::mem::size_of::<RawInputDevice>() as u32;
        let mut count = 0;
        // SAFETY: a null list only asks for the number of devices.
        if unsafe { GetRawInputDeviceList(std::ptr::null_mut(), &mut count, size) } == u32::MAX {
            return Vec::new();
        }
        // Room for devices plugged in between the two calls.
        count += 8;
        let mut list = vec![RawInputDevice { handle: 0, kind: 0 }; count as usize];
        // SAFETY: `list` has `count` entries.
        let n = unsafe { GetRawInputDeviceList(list.as_mut_ptr(), &mut count, size) };
        if n == u32::MAX {
            return Vec::new();
        }
        list.truncate(n as usize);
        list.iter().filter(|d| d.kind == RIM_TYPEHID).filter_map(|d| describe(d.handle)).collect()
    }

    fn describe(handle: isize) -> Option<(Vec<u16>, u16, u16)> {
        // RID_DEVICE_INFO: size, type, vendor, product, version, usage page and usage.
        let mut info = [0u32; 8];
        let mut size = std::mem::size_of_val(&info) as u32;
        info[0] = size;
        // SAFETY: `info` is `size` bytes long, the size of a RID_DEVICE_INFO.
        let got = unsafe { GetRawInputDeviceInfoW(handle, RIDI_DEVICEINFO, info.as_mut_ptr().cast(), &mut size) };
        // Generic desktop page, game pad: the gamepad itself, none of its other interfaces.
        if got == u32::MAX || info[5] != 0x0005_0001 {
            return None;
        }
        let (vendor, product) = (info[2] as u16, info[3] as u16);
        model(vendor, product)?;
        let mut length = 0;
        // SAFETY: a null buffer only asks for the length, in characters.
        unsafe { GetRawInputDeviceInfoW(handle, RIDI_DEVICENAME, std::ptr::null_mut(), &mut length) };
        let mut path = vec![0u16; length as usize + 1];
        length = path.len() as u32;
        // SAFETY: `path` has `length` characters.
        let got = unsafe { GetRawInputDeviceInfoW(handle, RIDI_DEVICENAME, path.as_mut_ptr().cast(), &mut length) };
        (got != u32::MAX && got > 0).then_some((path, vendor, product))
    }

    pub fn start(stop: Arc<AtomicBool>, devices: Devices) -> bool {
        let steam = std::env::var("SDL_GAMECONTROLLER_IGNORE_DEVICES").unwrap_or_default();
        let look = move || {
            // Paths met since the start: a gamepad's place is its identity.
            let mut known: Vec<Vec<u16>> = Vec::new();
            while !stop.load(Ordering::Acquire) {
                let found = present();
                if let Ok(mut list) = devices.lock() {
                    list.retain(|d| d.alive.load(Ordering::Acquire));
                    for (path, vendor, product) in found {
                        if ignored(&steam, vendor, product) {
                            continue;
                        }
                        let id = known.iter().position(|k| *k == path).unwrap_or_else(|| {
                            known.push(path.clone());
                            known.len() - 1
                        }) as u32;
                        if !list.iter().any(|d| d.id == id) {
                            list.extend(open(&path, id, vendor, product));
                        }
                    }
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        };
        std::thread::Builder::new().name("sony gamepads".into()).spawn(look).is_ok()
    }

    /// Opens a gamepad and starts the thread that waits for its reports.
    fn open(path: &[u16], id: u32, vendor: u16, product: u16) -> Option<Arc<Device>> {
        let model = model(vendor, product)?;
        // SAFETY: `path` is null-terminated.
        let file = unsafe { CreateFileW(path.as_ptr(), GENERIC_READ, FILE_SHARE_READ_WRITE, std::ptr::null(), OPEN_EXISTING, 0, 0) };
        if file == INVALID_HANDLE {
            return None;
        }
        let device = Arc::new(Device { id, vendor, product, alive: AtomicBool::new(true), state: Mutex::new(None) });
        let shared = device.clone();
        let read = move || {
            // Larger than any report of these gamepads (547 bytes).
            let mut buffer = [0u8; 1024];
            let mut got = 0;
            // SAFETY: the buffer's own length is given; the file is open until the loop ends.
            while unsafe { ReadFile(file, buffer.as_mut_ptr(), buffer.len() as u32, &mut got, std::ptr::null_mut()) } != 0 {
                if let Some(reading) = parse(model, &buffer[..got as usize]) {
                    if let Ok(mut s) = shared.state.lock() {
                        let since = s.map_or_else(Instant::now, |(t, _)| t);
                        *s = Some((since, reading));
                    }
                }
            }
            // Switched off or unplugged.
            shared.alive.store(false, Ordering::Release);
            // SAFETY: closed once, by the thread that reads it.
            unsafe { CloseHandle(file) };
        };
        match std::thread::Builder::new().name("sony gamepad".into()).spawn(read) {
            Ok(_) => Some(device),
            Err(_) => {
                // SAFETY: the thread that would have closed it did not start.
                unsafe { CloseHandle(file) };
                None
            }
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;

    /// gilrs reads these gamepads itself on the other systems.
    pub fn start(_stop: Arc<AtomicBool>, _devices: Devices) -> bool {
        false
    }

    pub fn in_front() -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same state as each report carries it: sticks, triggers, then the two button bytes.
    fn reports(sticks: [u8; 4], triggers: [u8; 2], b: [u8; 2]) -> Vec<(&'static str, Model, Vec<u8>)> {
        let full = |id: &[u8], len: usize| {
            let mut r = id.to_vec();
            r.extend(sticks);
            r.extend(triggers);
            r.push(0x5A);
            r.extend(b);
            r.resize(len, 0);
            r
        };
        let short = |id: &[u8], len: usize| {
            let mut r = id.to_vec();
            r.extend(sticks);
            r.extend(b);
            r.push(0xFC);
            r.extend(triggers);
            r.resize(len, 0);
            r
        };
        vec![
            ("DualSense USB", Model::DualSense, full(&[0x01], 64)),
            ("DualSense Bluetooth, full", Model::DualSense, full(&[0x31, 0x70], 78)),
            ("DualSense Bluetooth, short", Model::DualSense, short(&[0x01], 78)),
            ("DualSense Bluetooth, short, unpadded", Model::DualSense, short(&[0x01], 10)),
            ("DualShock 4 USB", Model::DualShock4, short(&[0x01], 64)),
            ("DualShock 4 Bluetooth, full", Model::DualShock4, short(&[0x11, 0xC0, 0x00], 78)),
            ("DualShock 4 Bluetooth, short", Model::DualShock4, short(&[0x01], 10)),
        ]
    }

    #[test]
    fn every_button_in_every_report() {
        let rest = [128, 128, 128, 128];
        for (name, model, r) in reports(rest, [0, 0], [8, 0]) {
            assert_eq!(parse(model, &r), Some(Reading::default()), "{name} at rest");
        }
        for (b, want) in [
            ([0x18, 0], B_X),
            ([0x28, 0], B_A),
            ([0x48, 0], B_B),
            ([0x88, 0], B_Y),
            ([8, 0x01], B_LB),
            ([8, 0x02], B_RB),
            ([8, 0x10], B_BACK),
            ([8, 0x20], B_START),
            ([8, 0x40], B_THUMB_L),
            ([8, 0x80], B_THUMB_R),
            ([0, 0], B_HIGH),
            ([1, 0], B_HIGH | B_RIGHT),
            ([2, 0], B_RIGHT),
            ([3, 0], B_RIGHT | B_LOW),
            ([4, 0], B_LOW),
            ([5, 0], B_LOW | B_LEFT),
            ([6, 0], B_LEFT),
            ([7, 0], B_LEFT | B_HIGH),
        ] {
            for (name, model, r) in reports(rest, [0, 0], b) {
                assert_eq!(parse(model, &r).map(|s| s.buttons), Some(want), "{name} {b:?}");
            }
        }
    }

    #[test]
    fn sticks_triggers_and_dead_zone() {
        for (name, model, r) in reports([0, 255, 255, 0], [255, 51], [8, 0]) {
            let a = parse(model, &r).unwrap().axes;
            // Diagonals; Y down; triggers 0 to 1.
            assert!(a[0] < -0.9 && a[1] > 0.9 && a[2] > 0.9 && a[3] < -0.9, "{name} {a:?}");
            assert_eq!((a[4], a[5]), (1.0, 0.2), "{name}");
        }
        for v in 0..=255u8 {
            let (x, y) = stick(v, 128);
            assert_eq!(y, 0.0);
            assert!((-1.0..=1.0).contains(&x));
            assert_eq!(x == 0.0, (116..=140).contains(&v), "{v}");
        }
        assert_eq!((stick(0, 128).0, stick(255, 128).0), (-1.0, 1.0));
    }

    #[test]
    fn other_or_cut_reports_are_left() {
        assert_eq!(parse(Model::DualSense, &[]), None);
        assert_eq!(parse(Model::DualSense, &[0x31, 0, 1, 2]), None);
        assert_eq!(parse(Model::DualSense, &[0x05; 64]), None);
        assert_eq!(parse(Model::DualShock4, &[0x31; 78]), None);
        assert_eq!(model(0x045E, 0x028E), None);
        assert_eq!(model(0x2DC8, 0x310A), None);
        assert_eq!(model(SONY, 0x0CE6), Some(Model::DualSense));
    }

    /// A gamepad that gilrs lists is never given twice.
    #[test]
    fn listed_gamepads_are_left_to_gilrs() {
        let pad = |id, product| SonyPad { id, vendor: SONY, product, reading: Reading::default() };
        let ids = |sony: &[SonyPad], listed: &[(u16, u16)]| unlisted(sony, listed).iter().map(|p| p.id).collect::<Vec<_>>();
        let (a, b, c) = (pad(0, 0x0CE6), pad(1, 0x0CE6), pad(2, 0x09CC));
        assert_eq!(ids(&[a, b, c], &[]), [0, 1, 2]);
        assert_eq!(ids(&[a], &[(0x2DC8, 0x310A)]), [0]);
        assert_eq!(ids(&[a, c], &[(SONY, 0x0CE6)]), [2]);
        assert_eq!(ids(&[a, b], &[(SONY, 0x0CE6)]), [1]);
        assert_eq!(ids(&[a, b], &[(SONY, 0x0CE6), (SONY, 0x0CE6)]), Vec::<u32>::new());
    }

    #[test]
    fn gamepads_steam_keeps_are_left() {
        assert!(ignored("0x28de/0x11ff,0x054C/0x0CE6", SONY, 0x0CE6));
        assert!(!ignored("0x28de/0x11ff", SONY, 0x0CE6));
        assert!(!ignored("", SONY, 0x0CE6));
    }
}
