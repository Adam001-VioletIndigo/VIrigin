//! Opening the data partition. A phone encrypts the whole of it with a key
//! its storage hardware holds, and encrypts each user's files again with a
//! key only that user's credential leads to. This is the first of the two:
//! what it opens holds every file, with the names and contents of the ones
//! that are a user's own still encrypted. A phone whose own table has the
//! partition encrypted in neither way keeps it as the plain filesystem it
//! is, which opens with no key and no key service.

use crate::encryption::{self, key_dir, target, Encryption};
use crate::gatekeeper::Gatekeeper;
use crate::keymint::KeyMint;
use crate::keystore::{StoredKey, Unwrap};
use crate::token::Token;
use crate::user::{Bound, Lock};
use crate::weaver::Weaver;
use anyhow::{Context, Result};
use skyward_binder::driver::Binder;
use skyward_block::fsck::Checked;
use skyward_block::fstab::Entry;
use skyward_block::{dm, mount};
use std::path::{Path, PathBuf};

/// Where the data partition is mounted, and the name its decrypted form is
/// given among the device-mapper's devices.
pub const MOUNT: &str = "/data";
pub const MAPPED: &str = "userdata";

/// How a phone keeps its user keys, and where it keeps what the key of the
/// files that belong to no one user is wrapped by.
///
/// Android has written one layout of these for years: each user's key of
/// the files readable before they sign in under the user's number itself,
/// the key store in the system mount, and no backup of the key of the
/// files that belong to no one user, which is kept in the key store with
/// it. A later Android keeps the user keys versioned instead, and when it
/// comes up as a recovery points the key store at a place of the
/// recovery's own, so that what the system wrote is only ever read and
/// nothing waits on a key store that is not this recovery. Which of the
/// two the phone keeps is read here rather than assumed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Whether user keys are kept under a version rather than under the
    /// user's number.
    pub versioned: bool,
    /// The key store's data, where this recovery reads it.
    pub keystore: PathBuf,
    /// Where the phone keeps a copy of the key its files that belong to no
    /// one user are wrapped by, where it keeps one at all.
    pub backup: PathBuf,
    /// The version the user keys are kept under, where they are versioned.
    pub version: String,
}

impl Layout {
    /// The layout Android has written for years, which the phone the system
    /// this recovery was made for keeps its data in, and which a phone that
    /// says nothing about being read by a recovery is taken to keep.
    pub fn android() -> Layout {
        Layout {
            versioned: false,
            keystore: PathBuf::from("/data/misc/keystore/persistent.sqlite"),
            backup: PathBuf::new(),
            version: String::new(),
        }
    }

    /// The layout `phone` keeps, read from what it says and from what its
    /// data partition holds: a user keys directory holding nothing but
    /// names that are no user numbers is a phone whose keys are versioned.
    /// Numeric user directories take precedence over backups such as `0bk`.
    pub fn of(phone: &Path) -> Layout {
        // These are set by the system's own build, in its properties file,
        // not in the property area a recovery reads from the kernel: read
        // them the way a boot parameter is read, which finds both.
        let said = |name: &str| skyward_block::boot_param(name).ok().flatten().unwrap_or_default();
        let names = dir_names(&phone.join("misc/vold/user_keys/de"));
        let version = match names.iter().any(|name| name.parse::<u32>().is_ok()) {
            true => String::new(),
            false => names.into_iter().find(|name| name.parse::<u32>().is_err()).unwrap_or_default(),
        };
        Layout {
            versioned: !version.is_empty(),
            keystore: match said("recovery.keystore_dir_bind").is_empty() {
                true => Layout::android().keystore,
                false => PathBuf::from("/data/misc/keystore").join(said("recovery.keystore_dir_bind")),
            },
            backup: match said("recovery.spblob_dir_bind").is_empty() {
                true => PathBuf::new(),
                false => PathBuf::from("/data/unencrypted").join(said("recovery.spblob_dir_bind")),
            },
            version,
        }
    }

    /// Where the key of `user`'s files that are readable before they sign
    /// in lies, under the directory of user keys `base`.
    pub fn de(&self, base: &Path, user: u32) -> PathBuf {
        match self.versioned {
            true => base.join("de").join(&self.version).join(user.to_string()),
            false => base.join("de").join(user.to_string()),
        }
    }

    /// Where the directory holding a user's own key lies, under the
    /// directory of user keys `base`.
    pub fn ce(&self, base: &Path, user: u32) -> PathBuf {
        match self.versioned {
            true => base.join("ce").join(&self.version).join(user.to_string()).join(CURRENT),
            false => base.join("ce").join(user.to_string()).join(CURRENT),
        }
    }
}

/// What names the newest of the keys a user's own files may be wrapped by.
const CURRENT: &str = "current";

/// The names of what `dir` holds, where it holds anything: a phone whose
/// data partition is not open has none.
fn dir_names(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    entries.filter_map(|e| e.ok()).filter_map(|e| e.file_name().to_str().map(str::to_string)).collect()
}

/// Where the phone keeps the files its users share between apps, a folder
/// for each user, and where the recovery shows the owner's, the way the
/// phone shows them to apps.
pub const SHARED_STORAGE: &str = "/data/media";
pub const SDCARD: &str = "/sdcard";

/// The phone's owner, the first of its users.
const OWNER: u32 = 0;

/// Unwrap the key the phone keeps for its data partition and give the
/// storage hardware the form of it that lasts until the phone is started
/// again.
pub fn storage_key(service: &KeyMint, entry: &Entry, encryption: &Encryption) -> Result<Vec<u8>> {
    hardware_key(service, &key_dir(entry)?, encryption.wrapped)
}

/// The key a directory holds, in the form the storage hardware takes for
/// this start of the phone. A key the hardware holds never appears as
/// itself: what comes back is wrapped again, for this start only.
fn hardware_key(service: &KeyMint, dir: &Path, wrapped: bool) -> Result<Vec<u8>> {
    let stored = StoredKey::load(dir).with_context(|| format!("read the key in {}", dir.display()))?;
    let key = stored.unwrap(Unwrap::Hardware(service)).with_context(|| format!("unwrap the key in {}", dir.display()))?;
    match wrapped {
        true => service.ephemeral_storage_key(&key).with_context(|| format!("make the key in {} usable now", dir.display())),
        false => Ok(key),
    }
}

/// What the phone's own table says about its data partition: every entry
/// it has for it, the one the system tries first first.
fn table() -> Result<Vec<Entry>> {
    let entries = skyward_block::fstab::read(MOUNT)?;
    anyhow::ensure!(!entries.is_empty(), "the phone's own table says nothing about {MOUNT}");
    Ok(entries)
}

/// Whether opening the data partition takes the phone's key service: it
/// does where the phone's table has the partition encrypted whole or its
/// files encrypted one by one. A partition the table has in neither way
/// opens on a phone whose key service is not running.
pub fn keyed() -> Result<bool> {
    let entries = table()?;
    Ok(encryption::whole(&entries)?.is_some() || encryption::files(&entries))
}

/// The key service a partition the phone encrypts is opened with.
fn key_service<'a, 'b>(keys: Option<&'a KeyMint<'b>>) -> Result<&'a KeyMint<'b>> {
    keys.context("the phone's table has its data partition encrypted, and the key service was not reached for it")
}

/// The data partition as [`open`] leaves it.
pub struct Opened {
    /// The device the partition is read and written through: decrypted
    /// where the phone encrypts the partition whole, and the partition
    /// itself where it does not.
    pub mapped: PathBuf,
    pub filesystem: String,
    /// How the check before mounting ended, where the phone's table asks
    /// for one.
    pub checked: Option<Checked>,
}

/// Open the phone's data partition: where the phone encrypts it whole,
/// unwrap the key it is encrypted with and give that to the storage
/// hardware; check the filesystem where the phone's table asks for it,
/// and mount it writable, as the phone mounts it. The names and contents
/// of each user's own files stay encrypted until that user's key is let in
/// as well. A partition that does not mount leaves no device behind.
fn open(keys: Option<&KeyMint>, entries: &[Entry]) -> Result<Opened> {
    let reached = reach(keys, entries)?;
    let mounted = (|| -> Result<(Option<Checked>, String)> {
        // A phone that names the partition once per filesystem it might
        // hold mounts it with the entry of the one it holds.
        let holds = skyward_block::probe::filesystem(&reached.device)?;
        let entry = entries.iter().find(|e| holds.as_ref() == Some(&e.filesystem)).unwrap_or(&entries[0]);
        let checked = match entry.extras.iter().any(|e| e == "check") {
            true => Some(skyward_block::fsck::check(&reached.device, &entry.filesystem)?),
            false => None,
        };
        std::fs::create_dir_all(MOUNT).with_context(|| format!("make {MOUNT}"))?;
        mount::mount(&reached.device, Path::new(MOUNT), &entry.filesystem, &entry.options)?;
        Ok((checked, entry.filesystem.clone()))
    })();
    match mounted {
        Ok((checked, filesystem)) => Ok(Opened { mapped: reached.device, filesystem, checked }),
        Err(e) => match reached.close() {
            Ok(()) => Err(e),
            Err(r) => Err(e.context(format!("removing {MAPPED} afterwards failed too: {r:#}"))),
        },
    }
}

/// The device the data partition's filesystem is read and written through,
/// with nothing mounted from it.
pub struct Reached {
    pub device: PathBuf,
    /// Whether the device was made for this, to read the partition
    /// decrypted, and goes again once it is done with.
    mapped: bool,
}

impl Reached {
    /// Take the device away again where it was made for this; the
    /// partition itself stays as it is.
    pub fn close(self) -> Result<()> {
        match self.mapped {
            true => dm::remove(MAPPED),
            false => Ok(()),
        }
    }
}

/// Reach the device the data partition's filesystem is read and written
/// through: the partition mapped decrypted, under the key the phone keeps
/// for it, where an entry of its table has it encrypted whole, and the
/// partition itself where none has.
fn reach(keys: Option<&KeyMint>, entries: &[Entry]) -> Result<Reached> {
    let device = skyward_block::fstab::device(&entries[0])?;
    let Some((entry, encryption)) = encryption::whole(entries)? else {
        return Ok(Reached { device: PathBuf::from(device), mapped: false });
    };
    let key = storage_key(key_service(keys)?, entry, &encryption)?;
    let sectors = skyward_block::size_bytes(&device)? / 512;
    let mapped = dm::create(MAPPED, &[target(&device, sectors, &key, &encryption)], false)?;
    Ok(Reached { device: mapped, mapped: true })
}

/// Reach the data partition's filesystem without mounting it, for it to be
/// repaired. The partition is to be closed, and what this gives is to be
/// closed again once done with.
pub fn reach_unmounted(keys: Option<&KeyMint>) -> Result<Reached> {
    anyhow::ensure!(!mount::is_mount_point(Path::new(MOUNT))? && dm::status(MAPPED)?.is_none(), "the data partition is open");
    reach(keys, &table()?)
}

/// Show the owner's shared storage at /sdcard; shown already, it stays.
fn show_owner_storage() -> Result<()> {
    let at = Path::new(SDCARD);
    if mount::is_mount_point(at)? {
        return Ok(());
    }
    mount::bind(&Path::new(SHARED_STORAGE).join(OWNER.to_string()), at)
}

/// Close what opening the partition opened, where the recovery opened it:
/// /sdcard, the partition's mount, and the device it is read through.
pub fn close() -> Result<()> {
    for at in [SDCARD, MOUNT] {
        if mount::is_mount_point(Path::new(at))? {
            mount::umount(Path::new(at))?;
        }
    }
    if dm::status(MAPPED)?.is_some() {
        dm::remove(MAPPED)?;
    }
    Ok(())
}

/// A user whose own files are still closed: who, the kind of screen lock
/// they set in the phone's numbering, and whether the phone made their
/// credential up, in which case they open behind the owner and nobody is
/// asked for it. `why` says why such a user did not open behind the owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Closed {
    pub user: u32,
    pub lock: i32,
    pub made_up: bool,
    pub why: Option<String>,
}

impl Closed {
    /// Whether this user's files wait on a credential the user knows. A
    /// phone keeps a protector blob for every profile, but only a real
    /// screen lock leaves a `.pwd` beside it. A vendor profile whose
    /// credential the system makes up has no password for anyone to type.
    pub fn needs_credential(&self) -> bool {
        !self.made_up && matches!(self.lock, Lock::PATTERN | Lock::PIN | Lock::PASSWORD)
    }
}

/// The first user whose own files wait on a credential the user knows.
pub fn waiting_for_credential(closed: &[Closed]) -> Option<&Closed> {
    closed.iter().find(|c| c.needs_credential())
}

/// The data partition as far as it opens with nothing a user knows.
pub struct Opening {
    /// How it was mounted, where this mounted it rather than an earlier
    /// run of the recovery.
    pub mounted: Option<Opened>,
    /// The users whose own files are still closed, the owner first.
    pub closed: Vec<Closed>,
    /// How the phone keeps what opening it read.
    pub layout: Layout,
}

/// Read an opening already performed by the phone's own vold. Properties
/// alone are not proof: the filesystem and its shared and per-user DE keys
/// must be present. Each user's CE keys are checked separately, so an open
/// owner never makes a locked profile look unlocked. No keys are rewritten.
pub fn already_open() -> Result<Option<Opening>> {
    if !mount::is_mount_point(Path::new(MOUNT))? {
        return Ok(None);
    }
    let layout = Layout::of(Path::new(MOUNT));
    let mut closed = Vec::new();
    if encryption::files(&table()?) {
        if !crate::fscrypt::unlocked(Path::new("/data/system"))? {
            return Ok(None);
        }
        let users = users(&layout)?;
        if users.is_empty() {
            return Ok(None);
        }
        for user in users {
            for base in ["system_de", "misc_de", "user_de"] {
                let at = Path::new(MOUNT).join(base).join(user.to_string());
                if !at.is_dir() || !crate::fscrypt::unlocked(&at)? {
                    return Ok(None);
                }
            }
            let mut unlocked = true;
            for base in ["system_ce", "misc_ce", "user", "media"] {
                let at = Path::new(MOUNT).join(base).join(user.to_string());
                unlocked &= at.is_dir() && crate::fscrypt::unlocked(&at)?;
            }
            if !unlocked {
                let (lock, made_up, why) = match protector(user) {
                    Ok(p) => (p.lock.as_ref().map_or(0, |lock| lock.kind), made_up(user, &p.id), None),
                    Err(e) => (0, false, Some(format!("the user's key is not installed; {e:#}"))),
                };
                closed.push(Closed { user, lock, made_up, why });
            }
        }
    }
    if !closed.iter().any(|c| c.user == OWNER) {
        show_owner_storage()?;
    }
    Ok(Some(Opening { mounted: None, closed, layout }))
}

/// Let in the keys of users the phone's vold left out, who have no
/// credential for anyone to type. A phone that mounts /data before this
/// recovery starts, as the Android 14 phone does, can have every shared
/// key in the kernel and still have none of the owner's own files: the
/// decrypt page then says everything is open while the file manager shows
/// encrypted names. Asking for a code would not help where the phone set
/// none, so try the credential the phone uses in place of one and keep
/// only those that still fail. (VIrigin)
pub fn open_silent_users(keys: Option<&KeyMint>, opening: Opening) -> Result<Opening> {
    let service = key_service(keys)?;
    let Opening { mounted, closed, layout } = opening;
    let mut still = Vec::new();
    let mut owner = Note::default();
    for c in closed {
        if c.needs_credential() || c.why.is_some() {
            still.push(c);
            continue;
        }
        let at = Path::new(MOUNT).join("system_ce").join(c.user.to_string());
        if at.is_dir() && crate::fscrypt::unlocked(&at)? {
            // Another part of the phone let this key in while we were
            // reading; there is nothing left to do for this user.
            continue;
        }
        match open_user_files(service, &layout, c.user, None, None) {
            Ok(note) => {
                if c.user == OWNER {
                    owner = note;
                }
            }
            Err(e) => still.push(Closed { why: Some(format!("{e:#}")), ..c }),
        }
    }
    Ok(Opening { mounted, closed: open_made_up(service, &layout, still, &owner), layout })
}

/// Open the data partition as far as it opens with nothing a user knows:
/// mount it where it is not mounted, let in the keys of the files that
/// belong to no one user and of each user's files readable before they
/// sign in, and open the own files of every user who set no screen lock
/// and, behind the owner's, of those whose credential the phone made up.
/// `keys` is the phone's key service, which a partition the phone's table
/// has encrypted in neither way is opened without.
pub fn open_without_credential(keys: Option<&KeyMint>) -> Result<Opening> {
    let entries = table()?;
    let mounted = match mount::is_mount_point(Path::new(MOUNT))? {
        true => None,
        false => Some(open(keys, &entries)?),
    };
    let layout = Layout::of(Path::new(MOUNT));
    // A phone whose table has no file of the partition encrypted reads
    // every name and every file as it is: there is no key to let in, and
    // nobody's own files stay closed. The owner's shared storage shows
    // once the system has made it, which it has not on a partition made
    // afresh that the phone has not started from yet.
    if !encryption::files(&entries) {
        if Path::new(SHARED_STORAGE).join(OWNER.to_string()).is_dir() {
            show_owner_storage()?;
        }
        return Ok(Opening { mounted, closed: Vec::new(), layout });
    }
    let service = key_service(keys)?;
    open_shared(service, &layout)?;
    let mut closed = Vec::new();
    let mut owner = Note::default();
    for user in open_users(service, &layout)? {
        // One user the phone keeps nothing of says why they stay closed and
        // does not keep the others from opening: what the recovery can read
        // is worth more than the whole of it failing.
        let read = (|| -> Result<Option<Note>> {
            let protector = protector(user)?;
            match protector.lock {
                None => Ok(Some(open_user_files(service, &layout, user, None, None)?)),
                Some(lock) => {
                    closed.push(Closed { user, lock: lock.kind, made_up: made_up(user, &protector.id), why: None });
                    Ok(None)
                }
            }
        })();
        match read {
            Ok(Some(note)) if user == OWNER => owner = note,
            Ok(Some(_)) => {}
            Ok(None) => {}
            Err(e) => closed.push(Closed { user, lock: 0, made_up: false, why: Some(format!("{e:#}")) }),
        }
    }
    Ok(Opening { mounted, closed: open_made_up(service, &layout, closed, &owner), layout })
}

/// Open the own files of `user` with what they typed at their screen lock
/// and, where `user` is the owner, of each of `closed` whose credential
/// the phone made up behind theirs; give those still closed.
pub fn unlock(service: &KeyMint, layout: &Layout, closed: &[Closed], user: u32, credential: &[u8]) -> Result<Vec<Closed>> {
    let note = open_user_files(service, layout, user, Some(credential), None)?;
    let rest = closed.iter().filter(|c| c.user != user).cloned().collect();
    Ok(match user == OWNER {
        true => open_made_up(service, layout, rest, &note),
        false => rest,
    })
}

/// Open the own files of each of `closed` whose credential the phone made
/// up, behind `owner`, the note the owner's own secret gave; give those
/// still closed, a made-up one with why it did not open. Where the secure
/// world wrote no note, none of them is tried and each is left with why.
fn open_made_up(service: &KeyMint, layout: &Layout, closed: Vec<Closed>, owner: &Note) -> Vec<Closed> {
    let Some(token) = &owner.token else {
        return closed
            .into_iter()
            .map(|c| match c.made_up {
                true => Closed { why: owner.refused.clone(), ..c },
                false => c,
            })
            .collect();
    };
    closed
        .into_iter()
        .filter_map(|c| match c.made_up {
            false => Some(c),
            true => match open_user_files(service, layout, c.user, None, Some(token)) {
                Ok(_) => None,
                Err(e) => Some(Closed { why: Some(format!("{e:#}")), ..c }),
            },
        })
        .collect()
}

/// Whether the phone made up the credential of `user`, whose protector is
/// `id`, keeping it behind the owner's.
fn made_up(user: u32, id: &str) -> bool {
    made_up_record(user, id).is_some()
}

/// Where Android has kept the key for the files that are readable before
/// anyone signs in, and what the phone says about how those files are
/// encrypted, which is the same in every layout.
const SHARED_KEY: &str = "/data/unencrypted/key";
const SHARED_NAME: &str = "/data/unencrypted/ref";
const FILE_MODE: &str = "/data/unencrypted/mode";

/// Where the phone keeps each user's own keys.
const USER_KEYS: &str = "/data/misc/vold/user_keys";

/// Let in the key for the files that belong to no one user. Until it is
/// in, most of what the data partition holds reads as scrambled names.
fn open_shared(service: &KeyMint, layout: &Layout) -> Result<[u8; crate::fscrypt::NAME_BYTES]> {
    let mode = std::fs::read_to_string(FILE_MODE).with_context(|| format!("read {FILE_MODE}"))?;
    let wrapped = crate::fscrypt::hardware_wrapped(mode.trim());
    // A phone that came up as a recovery points its key store at a place of
    // the recovery's own, and keeps a plain copy of the key of the files
    // that belong to no one user for it to read there; only a phone that
    // kept none is read the way Android keeps it.
    let backup = match layout.backup.is_dir() {
        true => Some(layout.backup.clone()),
        false => None,
    };
    let raw = match backup {
        Some(dir) => {
            let stored = StoredKey::load(&dir).with_context(|| format!("read the key in {}", dir.display()))?;
            let key = stored.unwrap(Unwrap::Hardware(service)).with_context(|| format!("unwrap the key in {}", dir.display()))?;
            match wrapped {
                true => service.ephemeral_storage_key(&key).with_context(|| format!("make the key in {} usable now", dir.display()))?,
                false => key,
            }
        }
        None => hardware_key(service, Path::new(SHARED_KEY), wrapped)?,
    };
    let name = crate::fscrypt::add_key(Path::new(MOUNT), &raw, wrapped)?;
    let recorded = crate::fscrypt::recorded_name(Path::new(SHARED_NAME))?;
    if name != recorded {
        anyhow::bail!("the key in {SHARED_KEY} is not the one {SHARED_NAME} names");
    }
    Ok(name)
}

/// Which users the phone keeps keys for, in order.
fn users(layout: &Layout) -> Result<Vec<u32>> {
    let dir = match layout.versioned {
        true => Path::new(USER_KEYS).join("de").join(&layout.version),
        false => Path::new(USER_KEYS).join("de"),
    };
    let mut users = Vec::new();
    for entry in std::fs::read_dir(&dir).with_context(|| format!("read {}", dir.display()))? {
        let path = entry.with_context(|| format!("read {}", dir.display()))?.path();
        let Some(user) = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.parse::<u32>().ok()) else { continue };
        users.push(user);
    }
    users.sort_unstable();
    Ok(users)
}

/// Let in the keys for the files of each user that are readable before
/// that user signs in, and give the users they belong to.
fn open_users(service: &KeyMint, layout: &Layout) -> Result<Vec<u32>> {
    let mode = std::fs::read_to_string(FILE_MODE).with_context(|| format!("read {FILE_MODE}"))?;
    let wrapped = crate::fscrypt::hardware_wrapped(mode.trim());
    let users = users(layout)?;
    for user in &users {
        let dir = layout.de(Path::new(USER_KEYS), *user);
        let raw = hardware_key(service, &dir, wrapped)?;
        crate::fscrypt::add_key(Path::new(MOUNT), &raw, wrapped)?;
    }
    Ok(users)
}

/// Where a phone keeps what it needs to recover a user's own secret.
const PROTECTORS: &str = "/data/system_de";

/// Read what a user's own credential keeps their secret behind. A phone
/// may keep more than one blob for a user: Android keeps one for each
/// token some part of the phone was given to reach the secret with, and
/// HyperOS, once the owner changes one screen lock for another with a
/// fingerprint enrolled, keeps a second one for a while, so that the
/// credential before can still be used. Which of them the user's current
/// credential opens is the phone's own business, and it writes that down,
/// so this reads it rather than guess.
fn protector(user: u32) -> Result<crate::user::Protector> {
    let dir = blobs(user);
    let mut ids = Vec::new();
    for entry in std::fs::read_dir(&dir).with_context(|| format!("read {}", dir.display()))? {
        let path = entry.with_context(|| format!("read {}", dir.display()))?.path();
        if path.extension().is_some_and(|e| e == "spblob")
            && let Some(id) = path.file_stem().and_then(|s| s.to_str())
        {
            ids.push(id.to_string());
        }
    }
    let id = match crate::locksettings::current_protector(Path::new(crate::locksettings::DATABASE), user)? {
        Some(recorded) => {
            anyhow::ensure!(
                ids.contains(&recorded),
                "the phone keeps user {user}'s secret behind the blob {recorded}, which is not among the {} in {}",
                ids.len(),
                dir.display()
            );
            recorded
        }
        // Where the phone records none, only a blob that is alone is
        // beyond doubt the user's.
        None => match &ids[..] {
            [only] => only.clone(),
            _ => anyhow::bail!(
                "{} holds {} of the user's blobs, and the phone records none of them as the one the user's own credential opens",
                dir.display(),
                ids.len()
            ),
        },
    };
    // A user who has set a screen lock has what the phone recorded about
    // it beside the blob; a user who has set none has nothing there.
    let recorded = dir.join(format!("{id}.pwd"));
    let lock = match recorded.exists() {
        true => Some(crate::user::Lock::of(
            &std::fs::read(&recorded).with_context(|| format!("read {}", recorded.display()))?,
        )?),
        false => None,
    };
    // A phone with a weaver records the slot it keeps for the blob; any
    // other keeps the bytes the blob is bound to beside it.
    let slot = dir.join(format!("{id}.weaver"));
    let bound = match slot.exists() {
        true => Bound::Weaver(crate::user::weaver_slot(&std::fs::read(&slot).with_context(|| format!("read {}", slot.display()))?)?),
        false => Bound::Secdiscardable(
            std::fs::read(dir.join(format!("{id}.secdis"))).with_context(|| format!("read what the blob in {} is bound to", dir.display()))?,
        ),
    };
    Ok(crate::user::Protector {
        blob: std::fs::read(dir.join(format!("{id}.spblob"))).with_context(|| format!("read the blob in {}", dir.display()))?,
        bound,
        id,
        lock,
    })
}

/// Which of the secure world's slots a user's enrolments sit in. What the
/// user types is enrolled a hundred thousand above their own number,
/// keeping it apart from the enrolments made before phones kept
/// credentials this way; the secret behind it is enrolled under the
/// number itself.
const TYPED_SLOT: u32 = 100_000;

/// What the phone calls the enrolment of a user's own secret, among the
/// blobs it keeps for that user.
const BLOBS: &str = "spblob";
const SECRET_HANDLE: &str = "0000000000000000.handle";

/// Where a user's blobs are.
fn blobs(user: u32) -> PathBuf {
    Path::new(PROTECTORS).join(user.to_string()).join(BLOBS)
}

/// Where a phone keeps the credential it made up itself for a user whose
/// screen lock is the owner's. The file holds a nonce and then the
/// credential, encrypted under a key the owner's own secret guards.
const MADE_UP: &str = "/data/system/users";
const MADE_UP_FILE: &str = "gatekeeper.profile.key";

/// The name the key service keeps that key under, the user's number after
/// it.
const MADE_UP_KEY: &str = "profile_key_name_decrypt_";

/// HyperOS keeps the file beside the blob of the user's protector instead,
/// named after the protector with this ending, and puts the protector's
/// name after the user's number in the key's name too.
const MADE_UP_BESIDE_BLOB: &str = "profile_pwd";

/// The file holding the credential the phone made up for `user`, whose
/// protector is `id`, and the name of the key it is encrypted under: where
/// Android keeps them, or where HyperOS does. `None` where it made none up.
fn made_up_record(user: u32, id: &str) -> Option<(PathBuf, String)> {
    let android = Path::new(MADE_UP).join(user.to_string()).join(MADE_UP_FILE);
    if android.is_file() {
        return Some((android, format!("{MADE_UP_KEY}{user}")));
    }
    let hyperos = blobs(user).join(format!("{id}.{MADE_UP_BESIDE_BLOB}"));
    hyperos.is_file().then(|| (hyperos, format!("{MADE_UP_KEY}{user}.{id}")))
}

/// The credential a phone made up for `user`, whose protector is `id`,
/// where it made one up. A phone does this for the users it keeps beside
/// the owner's own, such as the one that holds a second copy of an app:
/// nobody ever types their credential, so the phone writes one down for
/// itself and keeps it behind the owner's. `owner` is the note the owner's
/// credential gave.
fn made_up_credential(service: &KeyMint, layout: &Layout, user: u32, id: &str, owner: Option<&Token>) -> Result<Option<Vec<u8>>> {
    let Some((file, alias)) = made_up_record(user, id) else { return Ok(None) };
    let stored = std::fs::read(&file).with_context(|| format!("read {}", file.display()))?;
    if stored.len() < NONCE_BYTES + TAG_BYTES {
        anyhow::bail!("{} is {} bytes, too few to hold a credential", file.display(), stored.len());
    }
    let (nonce, body) = stored.split_at(NONCE_BYTES);
    let held = crate::keystore2::key_blob(&layout.keystore, &alias)?;
    let credential = service.gcm_decrypt(&held, &[], nonce, body, owner).with_context(|| {
        format!("open the credential the phone made up for user {user}, which is kept behind the owner's own")
    })?;
    Ok(Some(credential))
}

/// How long the nonce and the check are on everything the key service
/// encrypts.
const NONCE_BYTES: usize = 12;
const TAG_BYTES: usize = 16;

/// Let in the key for a user's own files, and give the note the secure
/// world wrote for the secret behind their credential, which is what the
/// keys the phone keeps for them are guarded by. `credential` is what the
/// user would type at their screen lock; a user who has set none needs
/// none, and a user the phone made one up for needs `owner`, the note the
/// owner's own secret gave. The owner's files open, their shared storage
/// shows at /sdcard.
fn open_user_files(service: &KeyMint, layout: &Layout, user: u32, credential: Option<&[u8]>, owner: Option<&Token>) -> Result<Note> {
    let protector = protector(user)?;
    let stretched = match &protector.lock {
        Some(lock) => {
            let typed = match made_up_credential(service, layout, user, &protector.id, owner)? {
                Some(made_up) => made_up,
                None => credential
                    .with_context(|| format!("user {user} has set a screen lock, and their files do not open without it"))?
                    .to_vec(),
            };
            lock.stretched(&typed).context("stretch the credential")?
        }
        None => crate::user::stretched_without_credential(),
    };
    let (secret, note) = match (&protector.bound, &protector.lock) {
        // The weaver checks the credential itself, and gives back the value
        // the secret is bound to only for the right one. The key holding
        // the secret is then guarded by nothing else.
        (Bound::Weaver(slot), _) => {
            let binder = Binder::open()?;
            let weaver = Weaver::open(&binder)?;
            let key = crate::user::weaver_key(&stretched, weaver.config()?.key_bytes)?;
            let value = weaver.read(*slot, &key)?;
            (crate::user::weaver_protector_secret(&stretched, &value), None)
        }
        // The key holding this user's secret is guarded by the screen lock,
        // so the secure world has to be shown the credential itself before
        // it will use that key.
        (Bound::Secdiscardable(secdiscardable), Some(lock)) => {
            let (binder, hardware) = (Binder::open()?, Binder::hardware()?);
            let note = Gatekeeper::open(&binder, &hardware)?.verify(
                TYPED_SLOT + user,
                &lock.enrolled,
                &crate::user::gatekeeper_password(&stretched),
            )?;
            (crate::user::protector_secret(&stretched, secdiscardable), Some(note))
        }
        (Bound::Secdiscardable(secdiscardable), None) => (crate::user::protector_secret(&stretched, secdiscardable), None),
    };
    let held = crate::keystore2::key_blob(&layout.keystore, &protector.key_alias())?;
    let content = crate::user::content(&protector.blob)?;
    if content.len() < NONCE_BYTES + TAG_BYTES {
        anyhow::bail!("the user's blob is too short to hold anything");
    }
    let (nonce, body) = content.split_at(NONCE_BYTES);
    let inner = service
        .gcm_decrypt(&held, &[], nonce, body, note.as_ref())
        .context("open what the secure world holds the user's blob closed with")?;
    let synthetic_password = crate::user::open_inner(&secret, &inner)?;
    let file_secret = crate::user::file_secret(&synthetic_password);

    let mode = std::fs::read_to_string(FILE_MODE).with_context(|| format!("read {FILE_MODE}"))?;
    let wrapped = crate::fscrypt::hardware_wrapped(mode.trim());
    let dir = layout.ce(Path::new(USER_KEYS), user);
    let stored = StoredKey::load(&dir).with_context(|| format!("read the key in {}", dir.display()))?;
    let raw = stored.unwrap(Unwrap::<KeyMint>::Secret(&file_secret)).with_context(|| format!("unwrap the key in {}", dir.display()))?;
    let raw = match wrapped {
        true => service.ephemeral_storage_key(&raw).with_context(|| format!("make the key in {} usable now", dir.display()))?,
        false => raw,
    };
    crate::fscrypt::add_key(Path::new(MOUNT), &raw, wrapped)?;
    if user == OWNER {
        show_owner_storage()?;
    }
    secret_note(user, &synthetic_password)
}

/// What the secure world wrote for a user's own secret, which is what the
/// credentials the phone made up for other users are kept behind. A user
/// whose secret the secure world knows nothing about has none, and so has
/// one whose secure world would write none; the user's own files are open
/// either way, and only the users kept behind this one stay closed.
#[derive(Debug, Default)]
struct Note {
    token: Option<Token>,
    /// Why the secure world wrote none, where it was asked and would not.
    refused: Option<String>,
}

/// Have the secure world check the user's own secret, so the keys the
/// phone keeps for that user can be used.
fn secret_note(user: u32, synthetic_password: &[u8]) -> Result<Note> {
    let handle = blobs(user).join(SECRET_HANDLE);
    if !handle.is_file() {
        return Ok(Note::default());
    }
    let enrolled = std::fs::read(&handle).with_context(|| format!("read {}", handle.display()))?;
    let (binder, hardware) = (Binder::open()?, Binder::hardware()?);
    let password = crate::user::secret_gatekeeper_password(synthetic_password);
    let asked = Gatekeeper::open(&binder, &hardware)
        .and_then(|gatekeeper| gatekeeper.verify(user, &enrolled, &password))
        .with_context(|| format!("have the secure world check the secret behind user {user}'s credential"));
    Ok(match asked {
        Ok(token) => Note { token: Some(token), refused: None },
        Err(e) => Note { token: None, refused: Some(format!("{e:#}")) },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_user_keys_ignore_backup_directory() {
        let root = PathBuf::from(format!("/tmp/skyward-layout-check-{}", std::process::id()));
        for user in ["0", "0bk", "666"] {
            std::fs::create_dir_all(root.join("misc/vold/user_keys/de").join(user)).unwrap();
        }
        let layout = Layout::of(&root);
        std::fs::remove_dir_all(&root).unwrap();
        assert!(!layout.versioned, "0bk is a backup beside actual numeric users, not a key version");
        assert_eq!(layout.de(Path::new(USER_KEYS), 666), Path::new(USER_KEYS).join("de/666"));
    }

    #[test]
    fn a_vendor_profile_without_a_lock_is_not_asked_for_a_password() {
        let no_lock = Closed { user: 666, lock: 0, made_up: false, why: None };
        let owner = Closed { user: 0, lock: crate::user::Lock::PASSWORD, made_up: false, why: None };
        assert!(!no_lock.needs_credential(), "a profile with no lock file has no password to ask for");
        assert!(owner.needs_credential(), "an owner who set a password is still asked");
        assert_eq!(waiting_for_credential(&[no_lock, owner]).map(|c| c.user), Some(0));
    }

    #[test]
    fn a_made_up_credential_is_not_asked_for() {
        let profile = Closed { user: 999, lock: crate::user::Lock::PIN, made_up: true, why: None };
        assert!(!profile.needs_credential());
        assert_eq!(waiting_for_credential(&[profile]).map(|c| c.user), None);
    }

}
