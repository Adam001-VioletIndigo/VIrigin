//! The functions the USB port offers, which init sets up as
//! `sys.usb.config` asks: adb while the recovery waits, with files over MTP
//! beside it while file transfer is on.

use crate::{prop, set_prop, wait_prop};
use anyhow::{anyhow, ensure, Result};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

static MTP: AtomicBool = AtomicBool::new(false);

/// What the port offers while nothing else has it.
pub fn resting() -> &'static str {
    if MTP.load(Ordering::Relaxed) {
        "mtp,adb"
    } else {
        "adb"
    }
}

/// Whether MTP goes beside adb while the port rests: from when its function
/// has its descriptors until it goes.
pub fn set_mtp(on: bool) {
    MTP.store(on, Ordering::Relaxed);
}

/// Ask init for `config` and wait until it is in place. Going to "none"
/// also waits for adbd to be gone, so its function is free.
pub fn set(config: &str, timeout: Duration) -> Result<()> {
    set_prop("sys.usb.config", config)?;
    wait_prop("sys.usb.state", config, timeout)?;
    if config == "none" {
        let start = Instant::now();
        while !matches!(prop("init.svc.adbd").as_deref(), None | Some("stopped")) {
            ensure!(start.elapsed() < timeout, "adbd still runs {} ms after the port went to none", timeout.as_millis());
            thread::sleep(Duration::from_millis(10));
        }
    }
    Ok(())
}

/// Have init bring the port up as adb alone, whatever it came here as. A
/// recovery that ended with a function of its own in the port took the port
/// with it: going through "none" takes that function off and stops the
/// programs serving it, and asking for adb then starts adbd again, whose
/// rule binds the port once adbd holds the adapters. A port already resting
/// on adb is left as it is, and one whose state is not to be had is asked
/// for all the same.
pub fn ask_for_adb(timeout: Duration) -> Result<()> {
    if prop("sys.usb.state").as_deref() == Some("adb") {
        return Ok(());
    }
    set("none", timeout)?;
    set("adb", timeout)
}

/// Hand the port to `config` through "none", which stops the programs
/// serving it and takes every function off; init then sets the port up
/// once the programs behind the new configuration are ready. A port that
/// does not take `config` is asked for adb alone: one left unbound is a
/// phone whose recovery cannot be reached at all, and the configuration
/// that did not come up can be tried again from a port that still works.
pub fn switch(config: &str, timeout: Duration) -> Result<()> {
    match set("none", timeout).and_then(|()| set(config, timeout)) {
        Ok(()) => Ok(()),
        Err(e) => match ask_for_adb(timeout) {
            Ok(()) => Err(anyhow!("{e:#}; the port went back to adb alone")),
            Err(back) => Err(anyhow!("{e:#}; and adb did not come back: {back:#}")),
        },
    }
}
