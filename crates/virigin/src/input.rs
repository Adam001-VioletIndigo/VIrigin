use anyhow::{anyhow, Context, Result};
use evdev::raw_stream::RawDevice;
use evdev::{AbsoluteAxisCode, EventSummary, InputEvent, KeyCode, PropType, SynchronizationCode};
use skyward_config::Write;
use skyward_sys::sleep::Wakeful;
use skyward_ui::app::{Key, Touch};
use std::collections::HashSet;
use std::ffi::CString;
use std::fs;
use std::io::{self, ErrorKind};
use std::io::Write as IoWrite;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::path::PathBuf;

pub enum Event {
    /// A touch and when the panel reported it, on [`monotonic_ms`]'s clock.
    Touch(Touch, u64),
    /// A button going down, or coming back up.
    Key(Key, bool),
}

/// Milliseconds on the monotonic clock, which the touch panel stamps its
/// events with.
pub fn monotonic_ms() -> u64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    let rc = unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    assert_eq!(rc, 0, "read the monotonic clock");
    ts.tv_sec as u64 * 1000 + ts.tv_nsec as u64 / 1_000_000
}

fn set_nonblocking(fd: RawFd) -> io::Result<()> {
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

const KEYS: [KeyCode; 4] = [KeyCode::KEY_POWER, KeyCode::KEY_VOLUMEUP, KeyCode::KEY_VOLUMEDOWN, KeyCode::KEY_BACK];

fn key_of(code: KeyCode) -> Option<Key> {
    match code {
        KeyCode::KEY_POWER => Some(Key::Power),
        KeyCode::KEY_VOLUMEUP => Some(Key::VolumeUp),
        KeyCode::KEY_VOLUMEDOWN => Some(Key::VolumeDown),
        KeyCode::KEY_BACK => Some(Key::Back),
        _ => None,
    }
}

/// A device read failed because it was unplugged.
fn gone(e: &io::Error) -> bool {
    e.raw_os_error() == Some(libc::ENODEV)
}

/// One value of a multitouch axis for every slot. The kernel keeps
/// multitouch values per slot, apart from the axis state the ABS queries
/// return, and hands them out through EVIOCGMTSLOTS: the axis code, then
/// one value per slot.
fn slot_values(dev: &RawDevice, axis: AbsoluteAxisCode, slots: usize) -> io::Result<Vec<i32>> {
    let mut buf = vec![0i32; 1 + slots];
    buf[0] = i32::from(axis.0);
    // _IOC(_IOC_READ, 'E', 0x0a, size)
    let request = (2u32 << 30) | (((buf.len() * 4) as u32) << 16) | (u32::from(b'E') << 8) | 0x0a;
    if unsafe { libc::ioctl(dev.as_raw_fd(), request as _, buf.as_mut_ptr()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(buf[1..].to_vec())
}

/// Where what the touch panel says, and what was made of it, is written,
/// so a touch that does nothing can be read back over adb. Each boot
/// starts it anew.
const TOUCH_LOG: &str = "/cache/virigin/touch.log";

/// Most the touch log is let grow to; after that the panel is only read.
const TOUCH_LOG_MOST: u64 = 2 * 1024 * 1024;

/// How often the panel's state is written to the touch log while no event
/// comes, so a state that the events no longer change can still be seen.
const HEARTBEAT_MS: u64 = 5000;

/// The direct-touch panel. Multitouch protocol B: any slot may hold a
/// finger, and the finger that went down last is the one the pages are
/// told about. The kernel only says which slot a contact is in when the
/// slot it speaks for changes, so the slot is kept from the events and
/// read back from the kernel when events were dropped.
struct Panel {
    dev: RawDevice,
    path: PathBuf,
    x_range: (i32, i32),
    y_range: (i32, i32),
    slots: usize,
    /// The slot later events speak for, until the panel says otherwise.
    slot: usize,
    /// Per slot: whether a finger rests there, and where it last was.
    downs: Vec<bool>,
    raws: Vec<(i32, i32)>,
    /// The finger the pages are being told about, while one is down.
    tracked: Option<usize>,
    /// The slots that went down since the last report, in order.
    fresh: Vec<usize>,
    /// The tracked finger's position changed since the last report.
    moved: bool,
    /// The kernel dropped events that were not read in time; what arrives
    /// up to the next report is incomplete.
    dropped: bool,
    /// The touch log and how much of it has been written, while it is kept.
    log: Option<(fs::File, u64)>,
    /// When the panel's state was last written to the touch log.
    last_hb: u64,
}

impl Panel {
    fn new(path: PathBuf, dev: RawDevice) -> Result<Self> {
        let mut x_range = None;
        let mut y_range = None;
        let mut slots = 1usize;
        for (axis, info) in dev.get_absinfo().context("read touch axis ranges")? {
            match axis {
                AbsoluteAxisCode::ABS_MT_POSITION_X => x_range = Some((info.minimum(), info.maximum())),
                AbsoluteAxisCode::ABS_MT_POSITION_Y => y_range = Some((info.minimum(), info.maximum())),
                AbsoluteAxisCode::ABS_MT_SLOT => slots = (info.maximum().max(0) as usize + 1).clamp(1, 64),
                _ => {}
            }
        }
        let x_range = x_range.ok_or_else(|| anyhow!("touch panel reports no X range"))?;
        let y_range = y_range.ok_or_else(|| anyhow!("touch panel reports no Y range"))?;
        // Stamp events with the clock the UI keeps time by: how fast a
        // finger moved when it lifted is measured from these stamps.
        // EVIOCSCLOCKID: _IOW('E', 0xa0, int)
        let request = (1u32 << 30) | (4u32 << 16) | (u32::from(b'E') << 8) | 0xa0;
        let clock: libc::c_int = libc::CLOCK_MONOTONIC;
        if unsafe { libc::ioctl(dev.as_raw_fd(), request as _, &clock) } < 0 {
            return Err(io::Error::last_os_error()).context("stamp touch events with the monotonic clock");
        }
        set_nonblocking(dev.as_raw_fd()).context("make touch non-blocking")?;
        let mut panel = Panel {
            dev,
            path,
            x_range,
            y_range,
            slots,
            slot: 0,
            downs: vec![false; slots],
            raws: vec![(0, 0); slots],
            tracked: None,
            fresh: Vec::new(),
            moved: false,
            dropped: false,
            log: None,
            last_hb: monotonic_ms(),
        };
        // The kernel drops a position equal to the one a slot already holds,
        // so a touch landing where the last one lifted carries no position;
        // start from what the panel holds now.
        panel.resync().context("read the touch state")?;
        match fs::File::create(TOUCH_LOG) {
            Ok(mut file) => {
                let _ = writeln!(
                    file,
                    "touch {:?} on {}: x {:?} y {:?}, {slots} slot(s), slot {} at {:?}, down {:?}",
                    panel.dev.name().unwrap_or("?"),
                    panel.path.display(),
                    x_range,
                    y_range,
                    panel.slot,
                    panel.raws.get(panel.slot).copied().unwrap_or((0, 0)),
                    panel.downs,
                );
                panel.log = Some((file, 0));
                panel.last_hb = monotonic_ms();
            }
            Err(_) => {}
        }
        crate::debug::note(&format!(
            "touch {:?}: x {:?} y {:?}, {slots} slots, slot {} at {:?}",
            panel.dev.name().unwrap_or("?"),
            x_range,
            y_range,
            panel.slot,
            panel.raws.get(panel.slot).copied().unwrap_or((0, 0))
        ));
        Ok(panel)
    }

    /// Write a line to the touch log, while one is kept and has room.
    fn log(&mut self, text: &str) {
        let Some((file, written)) = &mut self.log else { return };
        let line = format!("{:.3} {text}\n", monotonic_ms() as f64 / 1000.0);
        if file.write_all(line.as_bytes()).is_err() {
            self.log = None;
            return;
        }
        *written += line.len() as u64;
        if *written > TOUCH_LOG_MOST {
            let _ = file.write_all(b"the touch log is full; nothing more is kept\n");
            self.log = None;
        }
    }

    /// Where a slot's finger is, on the screen.
    fn point(&self, slot: usize, w: f32, h: f32) -> (f32, f32) {
        let (rx, ry) = self.raws.get(slot).copied().unwrap_or((0, 0));
        let span = |r: (i32, i32)| (r.1 - r.0).max(1) as f32;
        (
            (rx - self.x_range.0) as f32 / span(self.x_range) * w,
            (ry - self.y_range.0) as f32 / span(self.y_range) * h,
        )
    }

    /// Read the current slot and every slot's finger back from the panel.
    fn resync(&mut self) -> io::Result<()> {
        let core = self.dev.get_abs_state()?[usize::from(AbsoluteAxisCode::ABS_MT_SLOT.0)].value;
        self.slot = (core.max(0) as usize) % self.slots;
        let trk = slot_values(&self.dev, AbsoluteAxisCode::ABS_MT_TRACKING_ID, self.slots)?;
        let xs = slot_values(&self.dev, AbsoluteAxisCode::ABS_MT_POSITION_X, self.slots)?;
        let ys = slot_values(&self.dev, AbsoluteAxisCode::ABS_MT_POSITION_Y, self.slots)?;
        let mut now_down = Vec::with_capacity(self.slots);
        for s in 0..self.slots {
            let down = trk.get(s).copied().unwrap_or(-1) >= 0;
            self.downs[s] = down;
            self.raws[s] = (xs.get(s).copied().unwrap_or(0), ys.get(s).copied().unwrap_or(0));
            if down {
                now_down.push(s);
            }
        }
        if let Some(t) = self.tracked {
            if !self.downs.get(t).copied().unwrap_or(false) {
                self.tracked = None;
            }
        }
        // A finger the pages are not being told about (one that was down
        // before the events were dropped, or a contact no report ever
        // followed) goes down for them now.
        if self.tracked.is_none() {
            for s in now_down {
                if !self.fresh.contains(&s) {
                    self.fresh.push(s);
                }
            }
        }
        self.moved = true;
        self.log(&format!(
            "resync slot={} core_slot={} downs={:?} tracked={:?} fresh={:?}",
            self.slot, core, self.downs, self.tracked, self.fresh
        ));
        Ok(())
    }

    /// Write the panel's state to the log now and then, so a state that no
    /// event changes any more can still be told from one that does.
    fn heartbeat(&mut self) {
        let now = monotonic_ms();
        if now.saturating_sub(self.last_hb) < HEARTBEAT_MS || self.log.is_none() {
            return;
        }
        self.last_hb = now;
        let core = self.dev.get_abs_state().ok().and_then(|a| a.get(usize::from(AbsoluteAxisCode::ABS_MT_SLOT.0)).map(|i| i.value));
        let trk = slot_values(&self.dev, AbsoluteAxisCode::ABS_MT_TRACKING_ID, self.slots).ok();
        self.log(&format!(
            "heartbeat slot={} core_slot={:?} downs={:?} tracked={:?} fresh={:?} trk={:?}",
            self.slot, core, self.downs, self.tracked, self.fresh, trk
        ));
    }

    /// A short picture of which slots hold a finger, for the log.
    fn downs_text(&self) -> String {
        let bits: String = self.downs.iter().map(|&d| if d { '1' } else { '0' }).collect();
        format!("{bits}")
    }

    fn read(&mut self, w: f32, h: f32, out: &mut Vec<Event>) -> io::Result<()> {
        let fetched = self.dev.fetch_events().map(|events| events.collect::<Vec<InputEvent>>());
        let events = match fetched {
            Ok(events) => events,
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                self.heartbeat();
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        for e in events {
            match e.destructure() {
                // Skip to the next report and read the state back there.
                EventSummary::Synchronization(_, SynchronizationCode::SYN_DROPPED, _) => {
                    self.dropped = true;
                    self.log("dropped: events were lost");
                }
                EventSummary::Synchronization(_, SynchronizationCode::SYN_REPORT, _) => {
                    if std::mem::take(&mut self.dropped) {
                        self.resync()?;
                    }
                    let time = e.as_ref().time;
                    let at = time.tv_sec as u64 * 1000 + time.tv_usec as u64 / 1000;
                    let moved = std::mem::take(&mut self.moved);
                    let mut fresh = std::mem::take(&mut self.fresh);
                    fresh.retain(|&s| self.downs.get(s).copied().unwrap_or(false));
                    let mut said = String::from("none");
                    // A tracked finger lifted.
                    if let Some(t) = self.tracked {
                        if !self.downs.get(t).copied().unwrap_or(false) {
                            self.tracked = None;
                            if fresh.is_empty() {
                                out.push(Event::Touch(Touch::Up, at));
                                said = format!("Up (was s{t})");
                            }
                        }
                    }
                    // The tracked finger moved, and no finger landed after it.
                    if let (Some(t), true, true) = (self.tracked, moved, fresh.is_empty()) {
                        let (x, y) = self.point(t, w, h);
                        out.push(Event::Touch(Touch::Move(x, y), at));
                        said = format!("Move({x:.0},{y:.0}) s{t}");
                    }
                    // A finger landed: the newest one is followed. The pages
                    // are told it went down even while another finger is
                    // still down, so a contact the panel keeps in some other
                    // slot (or one stuck down) never hides every touch after
                    // it.
                    if let Some(&s) = fresh.last() {
                        self.tracked = Some(s);
                        let (x, y) = self.point(s, w, h);
                        out.push(Event::Touch(Touch::Down(x, y), at));
                        said = format!("Down({x:.0},{y:.0}) s{s}");
                    }
                    self.log(&format!(
                        "report at={at} slot={} downs={} tracked={:?} fresh={fresh:?} moved={moved} -> {said}",
                        self.slot,
                        self.downs_text(),
                        self.tracked
                    ));
                }
                _ if self.dropped => {}
                EventSummary::AbsoluteAxis(_, AbsoluteAxisCode::ABS_MT_SLOT, v) => {
                    let s = (v.max(0) as usize) % self.slots;
                    if s != self.slot {
                        self.slot = s;
                        self.log(&format!("slot -> {s}"));
                    }
                }
                EventSummary::AbsoluteAxis(_, AbsoluteAxisCode::ABS_MT_TRACKING_ID, v) if self.slot < self.slots => {
                    let s = self.slot;
                    let down = v >= 0;
                    if self.downs[s] != down {
                        self.downs[s] = down;
                        if down {
                            self.fresh.push(s);
                        }
                        self.log(&format!("trk s{s} {} id={v}", if down { "down" } else { "up" }));
                    }
                }
                EventSummary::AbsoluteAxis(_, AbsoluteAxisCode::ABS_MT_POSITION_X, v) if self.slot < self.slots => {
                    let s = self.slot;
                    self.raws[s].0 = v;
                    if self.tracked == Some(s) && !self.fresh.contains(&s) {
                        self.moved = true;
                    }
                }
                EventSummary::AbsoluteAxis(_, AbsoluteAxisCode::ABS_MT_POSITION_Y, v) if self.slot < self.slots => {
                    let s = self.slot;
                    self.raws[s].1 = v;
                    if self.tracked == Some(s) && !self.fresh.contains(&s) {
                        self.moved = true;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// The touchscreen and the hardware buttons. /dev/input is watched, so a
/// device that shows up later, such as a touch panel whose driver module
/// loads after the UI starts, is picked up when it appears.
pub struct Inputs {
    watch: OwnedFd,
    /// The watch and every device taken in: a touch or a key press keeps
    /// the phone awake until it is read.
    wakeful: Wakeful,
    panel: Option<Panel>,
    buttons: Vec<(PathBuf, RawDevice)>,
    seen: HashSet<PathBuf>,
    /// What the touchscreen is told each time its panel is taken in.
    touch_writes: Vec<Write>,
    w: f32,
    h: f32,
    /// The program that types touches and keys into the virtual device
    /// under /dev/uinput, if one has one.
    typist: Option<Typist>,
}

impl Inputs {
    pub fn open(w: u32, h: u32, touch_writes: Vec<Write>) -> Result<Self> {
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error()).context("create inotify instance");
        }
        let watch = unsafe { OwnedFd::from_raw_fd(fd) };
        let dir = CString::new("/dev/input")?;
        // IN_ATTRIB too: ueventd sets a node's owner and mode right after
        // creating it, and the node may only open once that is done.
        if unsafe { libc::inotify_add_watch(fd, dir.as_ptr(), libc::IN_CREATE | libc::IN_ATTRIB) } < 0 {
            return Err(io::Error::last_os_error()).context("watch /dev/input");
        }
        let wakeful = Wakeful::new()?;
        wakeful.add(fd)?;
        let mut inputs = Inputs {
            watch,
            wakeful,
            panel: None,
            buttons: Vec::new(),
            seen: HashSet::new(),
            touch_writes,
            w: w as f32,
            h: h as f32,
            typist: None,
        };
        // The firmware's own filter may turn away every touch the panel
        // reports, so a program this one starts types touches in instead.
        inputs.typist = Typist::start()?;
        inputs.scan()?;
        if inputs.panel.is_none() {
            crate::debug::note("no touch panel yet; waiting for one to appear under /dev/input");
        }
        Ok(inputs)
    }

    /// Take in the devices under /dev/input not seen before: the first
    /// direct multitouch device as the panel, and every device with a
    /// power, volume or back key as buttons. A panel taken in is told what
    /// the device description writes to the touchscreen.
    fn scan(&mut self) -> Result<()> {
        for (path, dev) in evdev::raw_stream::enumerate() {
            if !self.seen.insert(path.clone()) {
                continue;
            }
            let direct = dev.properties().contains(PropType::DIRECT);
            let mt = dev
                .supported_absolute_axes()
                .is_some_and(|a| a.contains(AbsoluteAxisCode::ABS_MT_POSITION_X) && a.contains(AbsoluteAxisCode::ABS_MT_POSITION_Y));
            let keys = dev.supported_keys().is_some_and(|k| KEYS.iter().any(|c| k.contains(*c)));
            crate::debug::note(&format!("input {}: {:?} direct={direct} multitouch={mt} keys={keys}", path.display(), dev.name().unwrap_or("?")));
            if direct && mt && self.panel.is_none() {
                self.wakeful.add(dev.as_raw_fd())?;
                self.panel = Some(Panel::new(path, dev)?);
                for w in &self.touch_writes {
                    fs::write(&w.path, &w.value).with_context(|| format!("write {} to {}", w.value, w.path))?;
                    skyward_sys::kmsg(&format!("wrote {} to {} for the touchscreen", w.value, w.path))?;
                }
            } else if keys {
                set_nonblocking(dev.as_raw_fd()).context("make buttons non-blocking")?;
                self.wakeful.add(dev.as_raw_fd())?;
                self.buttons.push((path, dev));
            }
        }
        Ok(())
    }

    /// Empty the watch's queue; true when /dev/input changed.
    fn changed(&self) -> Result<bool> {
        let mut buf = [0u8; 4096];
        let mut any = false;
        loop {
            let n = unsafe { libc::read(self.watch.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if n >= 0 {
                any = true;
                continue;
            }
            let err = io::Error::last_os_error();
            match err.kind() {
                ErrorKind::WouldBlock => return Ok(any),
                ErrorKind::Interrupted => continue,
                _ => return Err(err).context("read /dev/input changes"),
            }
        }
    }

    /// Whether a touch panel has come up.
    pub fn has_panel(&self) -> bool {
        self.panel.is_some()
    }

    /// Readable while a device has something queued, or /dev/input changed.
    pub fn fd(&self) -> RawFd {
        self.wakeful.fd()
    }

    /// Everything the devices have queued, as touches and key presses.
    pub fn read(&mut self) -> Result<Vec<Event>> {
        if self.changed()? {
            self.scan()?;
        }
        let mut out = Vec::new();
        if let Some(panel) = &mut self.panel {
            match panel.read(self.w, self.h, &mut out) {
                Ok(()) => {}
                Err(e) if gone(&e) => {
                    panel.log("panel removed (ENODEV)");
                    crate::debug::note(&format!("input {}: removed", panel.path.display()));
                    self.seen.remove(&panel.path);
                    self.panel = None;
                }
                Err(e) => return Err(e).context("read touch events"),
            }
        }
        let mut removed = Vec::new();
        for (i, (path, b)) in self.buttons.iter_mut().enumerate() {
            match b.fetch_events() {
                Ok(events) => {
                    // The kernel's own repeats of a key held are left out;
                    // the UI times its own.
                    for e in events {
                        if let EventSummary::Key(_, code, value @ (0 | 1)) = e.destructure()
                            && let Some(k) = key_of(code)
                        {
                            out.push(Event::Key(k, value == 1));
                        }
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(e) if gone(&e) => {
                    crate::debug::note(&format!("input {}: removed", path.display()));
                    removed.push(i);
                }
                Err(e) => return Err(e).context("read button events"),
            }
        }
        for i in removed.into_iter().rev() {
            let (path, _) = self.buttons.remove(i);
            self.seen.remove(&path);
        }
        if let Some(typist) = &mut self.typist {
            // A key the virtual device types comes back through the kernel
            // like any other, so here is where one is noticed.
            match typist.read() {
                Ok(mut typed) => out.append(&mut typed),
                Err(e) if e.chain().any(|e| e.downcast_ref::<io::Error>().is_some_and(gone)) => {
                    crate::debug::note("the typist's device is gone");
                    self.typist = None;
                }
                Err(e) => crate::debug::note(&format!("a typed key was lost: {e:#}")),
            }
        }
        Ok(out)
    }
}


/// A program the UI starts that types keys and touches into a virtual
/// device: the firmware of some phones turns away every touch the real
/// panel reports while this recovery runs, and the virtual device is not
/// under that filter.
///
/// The keyboard it types with is a device of its own, made non-blocking
/// here; a touch typed passes the same way a real one does, through the
/// panel taken in above, which the kernel serves from the virtual panel
/// too.
struct Typist {
    /// The program itself, until it stops.
    child: std::process::Child,
    /// The keys typed, as a device of their own.
    keys: Option<RawDevice>,
}

impl Typist {
    /// The program that types, or nothing when the phone has no such one.
    const PROGRAM: &'static str = "/vendor/bin/virigin-typist";

    fn start() -> Result<Option<Self>> {
        // Off unless asked for: a virtual device beside a panel that works is
        // a second way to type the same touches, and starting one was what
        // put a program and a device into the image that the working build
        // did not have. SKYWARD_TYPIST=1 asks for it.
        if std::env::var_os("SKYWARD_TYPIST").is_none() {
            return Ok(None);
        }
        if !std::path::Path::new(Self::PROGRAM).exists() {
            return Ok(None);
        }
        let child = std::process::Command::new(Self::PROGRAM)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .with_context(|| format!("start {}", Self::PROGRAM))?;
        // The program makes its virtual device, and the nodes for it under
        // /dev/input, after it starts; they are looked for for a while.
        let mut typist = Typist { child, keys: None };
        for _ in 0..50 {
            if typist.find() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        Ok(Some(typist))
    }

    /// Take in the keyboard the program made, if it is there.
    fn find(&mut self) -> bool {
        if self.keys.is_some() {
            return true;
        }
        for (_, dev) in evdev::raw_stream::enumerate() {
            if !dev.supported_keys().is_some_and(|k| k.contains(KeyCode::KEY_A)) {
                continue;
            }
            if set_nonblocking(dev.as_raw_fd()).is_err() {
                continue;
            }
            self.keys = Some(dev);
            return true;
        }
        false
    }

    fn read(&mut self) -> Result<Vec<Event>> {
        if self.keys.is_none() && !self.find() {
            return Ok(Vec::new());
        }
        let Some(keys) = &mut self.keys else { return Ok(Vec::new()) };

        let mut out = Vec::new();
        match keys.fetch_events() {
            Ok(events) => {
                for e in events {
                    if let EventSummary::Key(_, code, value @ (0 | 1)) = e.destructure()
                        && let Some(k) = key_of(code)
                    {
                        out.push(Event::Key(k, value == 1));
                    }
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {}
            Err(e) => return Err(anyhow!(e)).context("read the keys typed"),
        }
        Ok(out)
    }
}

impl Drop for Typist {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
