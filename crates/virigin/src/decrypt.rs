//! Opening the data partition and its users' own files on a thread of its
//! own, so the screen keeps up: the keys come from the secure world, and
//! what a user enters at their screen lock is checked slowly on purpose.

use anyhow::Result;
use skyward_binder::driver::Binder;
use skyward_crypto::data::{self, Closed, Layout, Opening};
use skyward_crypto::keymint::KeyMint;
use skyward_sys::worker::Worker;
use std::os::fd::RawFd;

pub enum Job {
    /// Open the partition as far as it opens with nothing a user knows.
    Open,
    /// Open the own files of `user` with what they entered at their screen
    /// lock; `closed` are the users whose own files are still closed.
    Unlock { closed: Vec<Closed>, user: u32, credential: Vec<u8>, layout: Layout },
}

/// How a job ended: what it opened, or why it did not.
pub enum Ended {
    Opened(Result<Opening, String>),
    Unlocked(Result<Vec<Closed>, String>),
}

/// A job done on a thread of its own, which the screen lets go once the
/// job has ended.
pub struct Decryptor {
    /// Tells how the job ended, once.
    worker: Worker<Ended>,
}

impl Decryptor {
    pub fn start(job: Job) -> Result<Decryptor> {
        let worker = Worker::start("decrypt", move |tell| {
            match job {
                // The phone's own init mounts /data a few seconds after this
                // program starts. Reading it before then reaches for a
                // metadata key the key service will not give out yet, and a
                // single attempt leaves every user's files closed for the
                // whole run. Wait briefly for the mount the phone is making,
                // then do the work once. (VIrigin)
                Job::Open => {
                    let mut last = String::new();
                    for _ in 0..20 {
                        match open_data() {
                            Ok(opening) => {
                                tell.tell(Ended::Opened(Ok(opening)));
                                return;
                            }
                            Err(why) => {
                                last = why;
                                std::thread::sleep(std::time::Duration::from_millis(500));
                            }
                        }
                    }
                    tell.tell(Ended::Opened(Err(last)));
                }
                Job::Unlock { closed, user, credential, layout } => {
                    tell.tell(Ended::Unlocked(with_key_service(|service| data::unlock(service, &layout, &closed, user, &credential))));
                }
            }
        })?;
        Ok(Decryptor { worker })
    }

    /// Readable once the job has ended.
    pub fn fd(&self) -> RawFd {
        self.worker.fd()
    }

    /// How the job ended, once it has.
    pub fn ended(&self) -> Option<Ended> {
        self.worker.events().pop()
    }
}

/// Do `work` with the phone's key service, reached afresh for it, and say
/// why it failed in words for the page.
pub fn with_key_service<T>(work: impl FnOnce(&KeyMint) -> Result<T>) -> Result<T, String> {
    let done = (|| {
        let binder = Binder::open()?;
        let hardware = Binder::hardware()?;
        let service = KeyMint::open(&binder, &hardware)?;
        work(&service)
    })();
    done.map_err(|e| format!("{e:#}"))
}

/// Do `work` with what reaching the data partition takes: the phone's key
/// service, reached afresh for it, where the phone's own table has the
/// partition encrypted, and nothing where it has not, so that a partition
/// kept as the plain filesystem it is opens on a phone whose key service
/// does not start. Says why it failed in words for the page.
pub fn with_data_keys<T>(work: impl FnOnce(Option<&KeyMint>) -> Result<T>) -> Result<T, String> {
    let done = (|| {
        if !data::keyed()? {
            return work(None);
        }
        let binder = Binder::open()?;
        let hardware = Binder::hardware()?;
        let service = KeyMint::open(&binder, &hardware)?;
        work(Some(&service))
    })();
    done.map_err(|e| format!("{e:#}"))
}

/// Use the opening the phone's vold has already made before reaching a key
/// service to open it ourselves. Kernel key status, not a property, decides.
pub fn open_data() -> Result<Opening, String> {
    if let Some(opening) = data::already_open().map_err(|e| format!("{e:#}"))? {
        // Vold may have mounted /data without putting the owner's own
        // keys in. On a phone with no screen lock nobody would be asked
        // to open them, and every user file would stay as encrypted
        // names. Finish that work here before the page says it is open.
        // (VIrigin)
        let silent = opening.closed.iter().any(|c| !c.needs_credential() && c.why.is_none());
        return match silent {
            true => with_data_keys(|keys| data::open_silent_users(keys, opening)),
            false => Ok(opening),
        };
    }
    with_data_keys(data::open_without_credential)
}
