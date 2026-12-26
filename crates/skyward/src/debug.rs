//! What a recovery that fails leaves behind for a later boot to read: the
//! lines it kept in /cache and /metadata, the stage it had reached, and the
//! kernel's own log as it stood when the run ended.
//!
//! The ramdisk the recovery runs from is gone when the phone reboots, so a
//! journal kept on it alone is lost with the failure it describes. /cache and
//! /metadata are the phone's own partitions: they stay as they were left until
//! something formats them, and a recovery a computer's adb can reach reads
//! them while the run still stands.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// The folder the journal is kept in, under each of the partitions it is kept
/// on: /cache/skyward and /metadata/skyward.
pub const FOLDER: &str = "skyward";

/// The partitions the journal is kept on, in the order they are tried.
pub const PARTITIONS: [&str; 2] = ["cache", "metadata"];

/// The folders the journal is kept in, as they could be opened this run.
static FOLDERS: std::sync::OnceLock<Vec<PathBuf>> = std::sync::OnceLock::new();

/// The folders the journal is kept in, for a line written after the journal
/// was opened.
pub fn folders() -> &'static [PathBuf] {
    FOLDERS.get().map(Vec::as_slice).unwrap_or(&[])
}

/// Open the journal: mount the phone's cache and metadata partitions, make
/// the folders the log is kept in, roll the earlier run's files over, and keep
/// every line from now on in them beside the ramdisk's own log.
///
/// Called once, early, before anything that can fail: a run that ends before
/// it is opened leaves only what the kernel log holds, and that is lost with
/// the reboot.
pub fn early() {
    if FOLDERS.get().is_some() {
        return;
    }
    let mut open = Vec::new();
    for partition in PARTITIONS {
        let Some(at) = mount(partition) else { continue };
        let folder = at.join(FOLDER);
        if let Err(e) = fs::create_dir_all(&folder) {
            raw_kmsg(&format!("{partition}: {} not made: {e}", folder.display()));
            continue;
        }
        // A computer's adb runs as the shell account, and a recovery's init
        // starts it with a umask that keeps what it makes to itself: the
        // folder and its files are opened to everyone, so that the log of a
        // run that went wrong can be pulled off the phone without root.
        let _ = fs::set_permissions(&folder, fs::Permissions::from_mode(0o755));
        save_pstore(&folder);
        // This run appends to its own journal; the last one is rolled over
        // first, so that what a failure left is still there to be read.
        roll(&folder, "recovery.log");
        roll(&folder, "meta.txt");
        roll(&folder, "panic.txt");
        open.push(folder);
    }
    for folder in &open {
        let log = folder.join("recovery.log");
        if let Err(e) = skyward_sys::keep_log_also(&log) {
            raw_kmsg(&format!("{} not kept: {e:#}", folder.display()));
        }
        let _ = fs::set_permissions(&log, fs::Permissions::from_mode(0o644));
    }
    let _ = FOLDERS.set(open);
    write_all("meta.txt", &meta());
    stage("the recovery starts");
}

/// Keep what the kernel's crash store held from an earlier run beside the
/// journal, so a boot that follows a panic can still be read after the
/// store has been overwritten or cleared.
fn save_pstore(folder: &Path) {
    let Ok(dir) = fs::read_dir("/sys/fs/pstore") else { return };
    let at = folder.join("pstore");
    let mut kept = 0;
    for entry in dir.flatten() {
        let src = entry.path();
        if !src.is_file() {
            continue;
        }
        if fs::create_dir_all(&at).is_err() {
            return;
        }
        let dst = at.join(entry.file_name());
        let fresh = match (fs::metadata(&src), fs::metadata(&dst)) {
            (Ok(a), Ok(b)) => a.len() != b.len() || a.modified().ok() != b.modified().ok(),
            _ => true,
        };
        if fresh && fs::copy(&src, &dst).is_ok() {
            kept += 1;
        }
    }
    if kept > 0 {
        raw_kmsg(&format!("pstore: kept {kept} file(s) beside the journal"));
    }
}

/// Mount a partition where the phone's own table mounts it, if it is not
/// mounted already.
fn mount(partition: &str) -> Option<PathBuf> {
    match skyward_block::fstab::mount(partition) {
        Ok(at) => Some(at),
        Err(e) => {
            raw_kmsg(&format!("{partition} not mounted for the log: {e:#}"));
            None
        }
    }
}

/// What the recovery says about the run it is starting, for the journal.
fn meta() -> String {
    let cmdline = fs::read_to_string("/proc/cmdline").unwrap_or_default();
    format!(
        "skyward {}\nstarted: {}\nkernel command line: {}\n",
        skyward_info::VERSION,
        stamp(),
        cmdline.trim()
    )
}

/// Say which stage the recovery reached: written where it outlives the run, so
/// that a failure says how far the run got, and to the kernel log as well.
pub fn stage(what: &str) {
    let line = format!("{} {what}\n", stamp());
    for folder in folders() {
        write_file(&folder.join("stage"), &line);
    }
    let _ = skyward_sys::kmsg(&format!("stage: {what}"));
    skyward_sys::sync_log();
}

/// Add a line to the journal without making a stage of it.
pub fn note(text: &str) {
    let _ = skyward_sys::kmsg(text);
    let line = format!("{} {text}\n", stamp());
    for folder in folders() {
        append(&folder.join("notes.txt"), &line);
    }
    skyward_sys::sync_log();
}

/// Whether this run was asked for a more talkative journal: a file named
/// verbose in the journal's folder, or the skyward.debug property set to 1. A
/// recovery whose own property service turned the writer away has the file's
/// way, which needs no policy.
pub fn verbose() -> bool {
    folders().iter().any(|folder| folder.join("verbose").exists())
        || skyward_sys::prop("skyward.debug").as_deref() == Some("1")
}

/// Whether this run was asked for a more talkative journal, read once: a
/// frame, a touch and an effect each ask for a line, and the answer does not
/// change while the run stands. (VIrigin)
pub fn talkative() -> bool {
    static TALKATIVE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *TALKATIVE.get_or_init(verbose)
}

/// Write what the phone's own files say of it into the journal, in more
/// detail than a stage line: the command line it was started with, the
/// filesystems and partitions it has, the modules the kernel holds, and the
/// input devices it made. Written only when the run was asked for more, since
/// it is more than a stage line takes.
pub fn snapshot(label: &str) {
    if !verbose() {
        return;
    }
    let mut text = format!("--- {label} at {} ---\n", stamp());
    for file in ["/proc/cmdline", "/proc/mounts", "/proc/partitions", "/proc/modules"] {
        text.push_str(&format!("{file}:\n"));
        match fs::read_to_string(file) {
            Ok(content) => {
                text.push_str(&content);
                text.push('\n');
            }
            Err(e) => text.push_str(&format!("(not read: {e})\n")),
        }
    }
    let mut inputs = Vec::new();
    if let Ok(dir) = fs::read_dir("/dev/input") {
        for entry in dir.flatten() {
            inputs.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    text.push_str(&format!("/dev/input: {}\n\n", inputs.join(" ")));
    for folder in folders() {
        append(&folder.join("snapshot.txt"), &text);
    }
    skyward_sys::sync_log();
}

/// Call `body` with the journal's folders bound to their names: a worker
/// thread keeps the names but not the bindings of the thread that made it, so
/// a line written there would have no folder to go into.
pub fn in_journal<T>(body: impl FnOnce() -> T) -> T {
    let places: Vec<(PathBuf, PathBuf)> = folders()
        .iter()
        .filter_map(|folder| fs::canonicalize(folder).ok().map(|bound| (bound, folder.clone())))
        .collect();
    let _bound = skyward_sys::bind_mounts(&places);
    body()
}

/// Write what a failure left: the stage it reached, the error, and the
/// kernel's own log, into the journal's folders and the kernel log this run
/// still writes.
pub fn fail(e: &anyhow::Error) {
    let stage = stage_text();
    let kernel = kernel_log();
    let report = format!(
        "skyward {}\nstage: {}\nerror: {e:#}\n\nwhen: {}\n\n--- kernel log ---\n{kernel}\n",
        skyward_info::VERSION,
        stage,
        stamp()
    );
    for folder in folders() {
        roll(folder, "last_kmsg");
        write_file(&folder.join("last_kmsg"), &kernel);
        write_file(&folder.join("failure.txt"), &report);
    }
    raw_kmsg(&format!("failed at {stage}: {e:#}"));
    skyward_sys::sync_log();
}

/// Write what a panic left, from the panic hook: the message the panicking
/// thread gave, where it was, and the kernel's own log.
pub fn panic_report(info: &std::panic::PanicHookInfo<'_>) {
    let message = if let Some(text) = info.payload().downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = info.payload().downcast_ref::<String>() {
        text.clone()
    } else {
        "a panic without a message".to_string()
    };
    let where_at = info
        .location()
        .map(|place| format!("{}:{}:{}", place.file(), place.line(), place.column()))
        .unwrap_or_else(|| "an unknown place".to_string());
    let kernel = kernel_log();
    let report = format!(
        "skyward {}\nstage: {}\npanicked at {where_at}: {message}\n\nwhen: {}\n\n--- kernel log ---\n{kernel}\n",
        skyward_info::VERSION,
        stage_text(),
        stamp()
    );
    for folder in folders() {
        write_file(&folder.join("panic.txt"), &report);
    }
    raw_kmsg(&format!("panicked at {where_at}: {message}"));
}

/// The stage the run had reached, as the journal holds it.
fn stage_text() -> String {
    for folder in folders() {
        if let Ok(text) = fs::read_to_string(folder.join("stage")) {
            if !text.trim().is_empty() {
                return text.trim().to_string();
            }
        }
    }
    "before the journal was opened".to_string()
}

/// The kernel's own log, as dmesg prints it, or why it could not be read.
fn kernel_log() -> String {
    match skyward_sys::kernel_log() {
        Ok(log) => log,
        Err(e) => format!("(the kernel log could not be read: {e:#})"),
    }
}

/// Seconds since the phone started, as /proc/uptime tells them, which no clock
/// set from the RTC changes.
fn stamp() -> String {
    fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|text| text.split_whitespace().next().map(str::to_string))
        .unwrap_or_else(|| "?".to_string())
}

/// Roll one file of the journal over to the name with .1 after it, replacing
/// an earlier roll.
fn roll(folder: &Path, name: &str) {
    let from = folder.join(name);
    if from.exists() {
        let _ = fs::rename(&from, folder.join(format!("{name}.1")));
    }
}

/// Write a file of the journal into every folder it is kept in.
fn write_all(name: &str, text: &str) {
    for folder in folders() {
        write_file(&folder.join(name), text);
    }
}

fn write_file(path: &Path, text: &str) {
    if let Ok(mut file) = File::create(path) {
        let _ = file.write_all(text.as_bytes());
        let _ = file.sync_data();
        // Readable by a computer's adb, which runs as the shell account.
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o644));
    }
}

fn append(path: &Path, text: &str) {
    let made = !path.exists();
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(text.as_bytes());
        let _ = file.sync_data();
        if made {
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o644));
        }
    }
}

/// Write a line to the kernel log without the journal's lock, for the hook
/// that runs when the recovery panics, since a panic may hold it.
fn raw_kmsg(text: &str) {
    let line: String = text.replace('\n', " ").chars().take(800).collect();
    let record = format!("<6>skyward: {line}\n");
    let _ = OpenOptions::new()
        .write(true)
        .open("/dev/kmsg")
        .and_then(|mut file| file.write_all(record.as_bytes()));
}

/// Whether the journal could be opened at all: a run whose cache and metadata
/// both stayed unmounted keeps its log on the ramdisk only.
pub fn opened() -> bool {
    !folders().is_empty()
}
