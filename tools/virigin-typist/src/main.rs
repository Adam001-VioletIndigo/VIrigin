//! Types touches and keys into the phone through a virtual device made
//! with /dev/uinput: the firmware of some phones turns away every touch the
//! real panel reports while the recovery runs, and the virtual device is
//! not under that filter.
//!
//! A line on the console says what to type: "t 540 1200" puts a finger at
//! (x, y) of the screen's 1080 by 2400 pixels, "p" presses the power key,
//! "u" the volume up key, "d" the volume down key, and "b" the back key.
//! One touch is typed right away: down, a moment later up.

use std::io::{BufRead, Write};

const UINPUT_PATH: &str = "/dev/uinput";

// The virtual device reports what the panel reports, in pixels.
const SCREEN_W: i32 = 1080;
const SCREEN_H: i32 = 2400;
const SLOTS: i32 = 10;

const EV_SYN: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const EV_ABS: u16 = 0x03;
const SYN_REPORT: u16 = 0x00;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_MT_SLOT: u16 = 0x2f;
const ABS_MT_TOUCH_MAJOR: u16 = 0x30;
const ABS_MT_POSITION_X: u16 = 0x35;
const ABS_MT_POSITION_Y: u16 = 0x36;
const ABS_MT_TRACKING_ID: u16 = 0x39;
const BTN_TOUCH: u16 = 0x14a;
const KEY_POWER: u16 = 0x74;
const KEY_VOLUMEDOWN: u16 = 0x72;
const KEY_VOLUMEUP: u16 = 0x73;
const KEY_BACK: u16 = 0x9e;

/// Bits of EV_SYN, EV_KEY and EV_ABS as uinput counts them.
const EV_SYN_BIT: (usize, usize) = (0, EV_SYN as usize);
const EV_KEY_BIT: (usize, usize) = (0, EV_KEY as usize);
const EV_ABS_BIT: (usize, usize) = (0, EV_ABS as usize);

const UI_DEV_CREATE: libc::c_ulong = 0x5501;
const UI_DEV_DESTROY: libc::c_ulong = 0x5502;
const UI_SET_EVBIT: libc::c_ulong = 0x40045564;
const UI_SET_KEYBIT: libc::c_ulong = 0x40045565;
const UI_SET_ABSBIT: libc::c_ulong = 0x40045567;
const UI_ABS_SETUP: libc::c_ulong = 0x40185504;
const UI_DEV_SETUP: libc::c_ulong = 0x405c5503;

#[repr(C)]
struct InputEvent {
    time: libc::timeval,
    kind: u16,
    code: u16,
    value: i32,
}

#[repr(C)]
struct AbsInfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

#[repr(C)]
struct AbsSetup {
    code: u16,
    pad: u16,
    absinfo: AbsInfo,
}

#[repr(C)]
struct DevSetup {
    bustype: u16,
    vendor: u16,
    product: u16,
    version: u16,
    name: [u8; 80],
    /// Room for an ID the kernel keeps for the device, and for the name
    /// than, which its ioctl reads in the size of.
    _id: [u8; 4],
    _room: [u8; 4],
}

fn ioctl(fd: i32, request: libc::c_ulong, arg: u64) -> bool {
    let ok = unsafe { libc::ioctl(fd, request as _, arg) >= 0 };
    if !ok {
        eprintln!("ioctl {request:#x} refused: {}", std::io::Error::last_os_error());
    }
    ok
}

fn abs(fd: i32, code: u16, minimum: i32, maximum: i32) -> bool {
    let setup = AbsSetup { code, pad: 0, absinfo: AbsInfo { value: (minimum + maximum) / 2, minimum, maximum, fuzz: 0, flat: 0, resolution: 0 } };
    ioctl(fd, UI_ABS_SETUP, &setup as *const AbsSetup as u64)
}

/// The writable end of the virtual device: what is typed is written there.
struct Device {
    fd: i32,
    /// The id of the last touch typed, which the next one moves past.
    touches: i32,
}

impl Device {
    fn make() -> Option<Self> {
        let path = std::ffi::CString::new(UINPUT_PATH).ok()?;
        let fd = unsafe { libc::open(path.as_ptr(), libc::O_WRONLY | libc::O_CLOEXEC) };
        if fd < 0 {
            eprintln!("open {UINPUT_PATH}: {}", std::io::Error::last_os_error());
            return None;
        }
        let mut ok = ioctl(fd, UI_SET_EVBIT, EV_SYN as u64) && ioctl(fd, UI_SET_EVBIT, EV_KEY as u64) && ioctl(fd, UI_SET_EVBIT, EV_ABS as u64);
        for key in [BTN_TOUCH, KEY_POWER, KEY_VOLUMEUP, KEY_VOLUMEDOWN, KEY_BACK, 0x14b /* BTN_TOOL_FINGER */, 0x145 /* BTN_TOOL_QUINTTAP */] {
            ok = ok && ioctl(fd, UI_SET_KEYBIT, key as u64);
        }
        for axis in [ABS_X, ABS_Y, ABS_MT_SLOT, ABS_MT_TOUCH_MAJOR, ABS_MT_POSITION_X, ABS_MT_POSITION_Y, ABS_MT_TRACKING_ID] {
            ok = ok && ioctl(fd, UI_SET_ABSBIT, axis as u64);
        }
        ok = ok
            && abs(fd, ABS_X, 0, SCREEN_W)
            && abs(fd, ABS_Y, 0, SCREEN_H)
            && abs(fd, ABS_MT_SLOT, 0, SLOTS - 1)
            && abs(fd, ABS_MT_TOUCH_MAJOR, 0, 100)
            && abs(fd, ABS_MT_POSITION_X, 0, SCREEN_W)
            && abs(fd, ABS_MT_POSITION_Y, 0, SCREEN_H)
            && abs(fd, ABS_MT_TRACKING_ID, 0, 65535);
        let mut setup = DevSetup { bustype: 0, vendor: 0, product: 0, version: 258, name: [0u8; 80], _id: [0u8; 4], _room: [0u8; 4] };
        let name = b"skyward touch";
        setup.name[..name.len()].copy_from_slice(name);
        ok = ok && ioctl(fd, UI_DEV_SETUP, &setup as *const DevSetup as u64) && ioctl(fd, UI_DEV_CREATE, 0);
        if !ok {
            eprintln!("the virtual device was refused: {}", std::io::Error::last_os_error());
            unsafe { libc::close(fd) };
            return None;
        }
        Some(Device { fd, touches: 0 })
    }

    fn emit(&mut self, kind: u16, code: u16, value: i32) {
        let ev = InputEvent { time: libc::timeval { tv_sec: 0, tv_usec: 0 }, kind, code, value };
        let bytes = unsafe { std::slice::from_raw_parts((&ev as *const InputEvent).cast::<u8>(), std::mem::size_of::<InputEvent>()) };
        let mut done = 0;
        while done < bytes.len() {
            let n = unsafe { libc::write(self.fd, bytes[done..].as_ptr().cast(), bytes.len() - done) };
            if n <= 0 {
                eprintln!("the virtual device took no event: {}", std::io::Error::last_os_error());
                return;
            }
            done += n as usize;
        }
    }

    fn sync(&mut self) {
        self.emit(EV_SYN, SYN_REPORT, 0);
    }

    fn key(&mut self, code: u16) {
        self.emit(EV_KEY, code, 1);
        self.sync();
        std::thread::sleep(std::time::Duration::from_millis(40));
        self.emit(EV_KEY, code, 0);
        self.sync();
    }

    fn touch(&mut self, x: i32, y: i32) {
        let x = x.clamp(0, SCREEN_W);
        let y = y.clamp(0, SCREEN_H);
        // The id tells one finger from the next, and a lifted one from a
        // new: it moves on with every touch typed.
        let id = (self.touches.wrapping_add(1) % 60_000) + 1;
        self.touches = id;
        self.emit(EV_ABS, ABS_MT_SLOT, 0);
        self.emit(EV_ABS, ABS_MT_TRACKING_ID, id);
        self.emit(EV_ABS, ABS_MT_POSITION_X, x);
        self.emit(EV_ABS, ABS_MT_POSITION_Y, y);
        self.emit(EV_ABS, ABS_MT_TOUCH_MAJOR, 5);
        self.emit(EV_ABS, ABS_X, x);
        self.emit(EV_ABS, ABS_Y, y);
        self.emit(EV_KEY, BTN_TOUCH, 1);
        self.sync();
        std::thread::sleep(std::time::Duration::from_millis(80));
        self.emit(EV_ABS, ABS_MT_SLOT, 0);
        self.emit(EV_ABS, ABS_MT_TRACKING_ID, -1);
        self.emit(EV_KEY, BTN_TOUCH, 0);
        self.sync();
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = ioctl(self.fd, UI_DEV_DESTROY, 0);
        unsafe { libc::close(self.fd) };
    }
}

fn main() {
    let device = match Device::make() {
        Some(d) => d,
        None => std::process::exit(1),
    };
    let mut device = device;
    eprintln!("typing into {UINPUT_PATH}");
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some(what) = words.first() else { continue };
        match *what {
            "t" => {
                let x = words.get(1).and_then(|w| w.parse::<i32>().ok()).unwrap_or(SCREEN_W / 2);
                let y = words.get(2).and_then(|w| w.parse::<i32>().ok()).unwrap_or(SCREEN_H / 2);
                device.touch(x, y);
            }
            "p" => device.key(KEY_POWER),
            "u" => device.key(KEY_VOLUMEUP),
            "d" => device.key(KEY_VOLUMEDOWN),
            "b" => device.key(KEY_BACK),
            "q" => break,
            other => eprintln!("no such thing to type: {other}"),
        }
    }
    let _ = std::io::stdout().flush();
}
