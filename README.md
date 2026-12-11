# VIrigin — Skyward for the vivo PD2141

English | [简体中文](README.zh-CN.md)

<img src="crates/skyward-ui/resources/images/Main_About.png" alt="The About phone page's hero: the VIrigin wordmark over a blue sky" width="100%">

The picture above is the hero of the recovery's **About phone** page. **The
character shown in the background of that artwork is © Adam001.** Using it, or
modifying it, needs his permission: it is not public material, and neither the
licence below nor anything else in this repository grants a right to it.

Skyward is a recovery written in Rust, from scratch. This branch carries the
port to the **vivo PD2141** (iQOO 8 Pro, model V2141A), with the **VIrigin**
interface: vivo Sans, the iQOO wordmark, a light and a dark theme, and an About
page that names the phone it runs on.

## What it does on this phone

- It starts from the recovery partition and draws its pages on the panel; touch
  and both buttons (power, volume up) work the pages.
- A dark panel lights on a touch or on any button, and a panel nothing has
  touched stays lit, so a phone left in recovery does not look stopped.
- `/data` decrypts and mounts at cold boot, `/sdcard` is the owner's storage,
  and the battery, charging and storage readings come from the phone's own
  drivers.
- The Wi-Fi driver, its firmware and the vendor supplicant start, and the WLAN
  page is the client that can talk to it.
- The vibration motor plays its one kept waveform for a click.

## What it does not do yet

- **The screen lock cannot be entered.** `keymaster@4.0/4.1` registers no
  service in recovery, so `/data` opens only where vold can install the device
  and user keys without a password, as on a phone with no screen lock.
- Clearing the cache, MTP, package install, sideload and the browser are
  unverified on this model.
- Fastbootd is reachable from the menu only.

What was checked, and how, is in [docs/pd2141.md](docs/pd2141.md).

## Building

The About page's artwork is chosen when the interface is built: a build told the
phone it is for a PD2141 packs the per-model image, and a build that is not told
packs the default one. `SKYWARD_MODEL` is what tells it.

```sh
export SKYWARD_MODEL=PD2141
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward -p skyward-pack --features skyward/vi
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward-system-init --target-dir target/system-init
```

The image is packed on top of the phone's own stock recovery, which is not in
this repository:

```sh
target/aarch64-linux-android/release/skyward-pack recovery \
  --stock <stock recovery image> \
  --binary target/aarch64-linux-android/release/skyward \
  --system-init target/system-init/aarch64-linux-android/release/system-init \
  --config devices/pd2141.toml \
  --font <vivo Sans Bold> --font-license <its agreement> \
  --mono <vivo Sans Bold> --mono-license <its agreement> \
  --modules-dir <the vendor modules> --trim --out skyward-pd2141.img
```

The vivo Sans file and the vendor modules come from the phone's own firmware and
are not in this repository either.

## Flashing

Only the recovery partition, and only with the stock image kept to flash back:

```sh
adb reboot bootloader
fastboot -s <serial> flash recovery skyward-pd2141.img
fastboot reboot
# let the system start, then
adb reboot recovery
```

`fastboot reboot recovery` does not work on this phone: the bootloader stays
where it is. Skyward's adb is a root shell with no authorization on the phone;
unplug the cable when the phone is not yours.

## Licence

Skyward is [GPL-3.0-or-later](LICENSE). The VIrigin work in this branch is
[AGPL-3.0-or-later](LICENSE-AGPL-3.0), and both obligations apply to the
combined work. The vivo Sans font, the vendor modules and the artwork whose
character is named above keep their own terms.

## Credits

Skyward is by Kirk Lin — [kirklin/skyward](https://github.com/kirklin/skyward),
v0.5.2 is what this branch is based on. The PD2141 port and the VIrigin
interface are Adam001's. The interface text is set in vivo Sans Bold, vivo's own
font, under vivo's font agreement.
