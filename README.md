# VIrigin — VIrigin for the vivo PD2141

English | [简体中文](README.zh-CN.md)

<img src="docs/poster.png" alt="VIrigin — a Rust recovery for vivo / iQOO / Xiaomi phones" width="100%">

VIrigin is a recovery written in Rust, from scratch — not based on TWRP or the
AOSP stock recovery. The repository ships 23 device configs (`devices/*.toml`,
among them Xiaomi 14, Redmi 8 and vivo/iQOO phones), so it is not tied to one
device. This branch is the port to the **vivo PD2141** (iQOO 8 Pro, model
V2141A), with the **VIrigin** interface: vivo Sans, the iQOO wordmark, a light
and a dark theme, and an About page that names the phone it runs on.

The version line is this branch's own (v1.0.x), against the upstream
kirklin/skyward v0.6.1 baseline; see [VERSION.md](VERSION.md).

## About the artwork

The character in the background of the **About phone** page's artwork is
**© Adam001**. Using it, or changing it, needs his permission. It is not public
material, and neither the licence below nor anything else in this repository
grants a right to it.

## What VIrigin does

The pages, the drivers they talk to and the packages they write are VIrigin's
own. What is on the menu:

- **Dual boot.** A second system on the same phone, packaged and started from
  VIrigin. Switching between the two rewrites two partitions and leaves the rest
  alone.
- **Decryption.** `/data` opens with the screen lock, on phones whose keymaster
  VIrigin can reach.
- **Installing.** Install scripts get `7za`, `zstd`, an `unzip` whose `-p`
  streams the image as it reads it, `avbctl` to turn off verified boot's checks,
  and `resetprop` to read and set properties. A partition image is routed by
  what it holds: boot, init_boot, vendor_boot, recovery, dtbo, vbmeta and a
  whole super each go to their own partition; an erofs, ext4 or f2fs image goes
  to any logical partition in super, first made as large as the image, the way
  fastbootd makes it; an image that says nothing about itself goes to the
  partition its file is named after, so `modem.img` goes to modem. Sparse images
  are expanded as they are written. While a system update waits to be merged,
  super and the logical partitions in it are not touched.
- **Online updates.** The system and VIrigin itself, from the phone. Under
  Advanced, Official firmware opens vivo's own firmware page; download the
  full package there and install it from Install. Automatic official OTA
  lookup and install is not wired up yet.
- **System modules.** Advanced → System modules reads `/data/adb/modules` and
  lists KernelSU-style modules, with enable, disable, uninstall-on-reboot and
  undo controls. Safe mode makes KernelSU disable every module and skip its
  scripts on the next Android boot.
- **Backup and restore.** The system, apps, photos and the IMEI. A backup can
  be sealed with an AES-256-GCM password (the key derived by PBKDF2), and a
  sealed one asks for the password and opens itself when restored. VIrigin also
  reads TWRP's backups: the old nandroid folders (`backup.yml` plus tar images)
  and the newer gzip shard format (`<partition>.win000` on, with an `.info`
  index and a `.sha2` beside each shard) are converted and restored.
- **File manager and terminal.** The phone's files, and a root shell, on the
  phone.
- **Connecting a computer.** Files and partitions over USB.
- **Wiping data.** Every choice says what it wipes before it wipes it.
- **Replacing the stock recovery.** VIrigin answers the requests a system makes
  of a recovery, so the stock one can be flashed back and forth.
- **Search.** A few letters find a page.
- **Log packing.** One tap archives the recovery's logs to the storage, ready
  to be shared.
- **External themes.** `/data/media/0/VIrigin/theme.json` recolours every page.
- **Advanced.** The tools to reach for when something breaks.
- **About phone.** Battery health and charge cycles among the readings.
- Reboot to system, recovery, fastboot, bootloader or EDL, and switch slots.
- Light and dark themes.
- 15 languages: 简体中文, 繁體中文, English, Türkçe, Русский, Українська, Español,
  Português (Brasil), Bahasa Indonesia, Tiếng Việt, Deutsch, Français, Italiano,
  Polski and 日本語. VIrigin starts in the system's language where it speaks it,
  and in English otherwise.
- VIrigin starts on a phone with no system installed.

## On this phone

Working, checked on the unit:

- It starts from the recovery partition and draws its pages on the panel. Touch
  and both buttons, power and volume up, work the pages.
- A dark panel lights on a touch or on any button, and a panel nothing has
  touched stays lit.
- `/data` decrypts and mounts at cold boot, `/sdcard` is the owner's storage, and
  the battery, charging and storage readings come from the phone's own drivers.
- The Wi-Fi driver, its firmware and the vendor supplicant start, and the WLAN
  page is the client that talks to it.
- The vibration motor plays its one kept waveform for a click.

Not there yet:

- **The screen lock cannot be entered.** `keymaster@4.0/4.1` registers no service
  in recovery, so `/data` opens only where vold can install the device and user
  keys without a password, as on a phone with no screen lock.
- Clearing the cache, MTP, package install, sideload and the browser are
  unverified on this model.
- Fastbootd is reachable from the menu only.

What was checked, and how, is in [docs/pd2141.md](docs/pd2141.md).

## Two Android versions

The same recovery program runs on the stock Android 14 phone and on the
Android 16 port. The two share the same vendor HAL files; what differs is the
stock recovery the image is packed on, so `-Android 14` or `-Android 16` picks
the matching ramdisk base. Whether the `/data` keys are versioned is read from
the phone itself, not assumed. A single-slot phone has no update to merge, and
opening the update page says so instead of ending the recovery.

## Updates

The VIrigin update page asks this repository's releases, not upstream's:
`https://api.github.com/repos/Adam001-VioletIndigo/VIrigin/releases/latest`.
Its layout follows the system's own update page: the version set large with a
New badge, a card with a colour chip, and one full-width button. A release for
this phone has to be named `skyward-<tag>-pd2141-<stock build>.zip`, which is
the name the release workflow gives it.

## Which About picture is built in

The hero is picked when the interface is compiled, not when the page is drawn.
`crates/skyward-ui/build.rs` copies the chosen PNG to `$OUT_DIR/about-hero.png`
and `pages.rs` embeds that file with `include_bytes!`. Two builds of the same
source can carry two different pictures, and the binary tells you which one it
has.

The default is `crates/skyward-ui/resources/images/Main_About.png`. Two
environment variables change it:

| Variable | What it does |
| --- | --- |
| `SKYWARD_ABOUT_IMAGE` | Names the picture outright, absolute or relative to `crates/skyward-ui/`. It wins over everything else, and a missing file or a PNG that is not 8-bit RGB/RGBA fails the build instead of falling back to the default. |
| `SKYWARD_ABOUT_ASSET_DIR` | Another place to look for the per-model picture, absolute or relative to `resources/images/`. Only read by a build that is for a PD2141. |

A build counts as a PD2141 build when `SKYWARD_MODEL`, `SKYWARD_DEVICE`,
`SKYWARD_TARGET`, `PRODUCT`, `DEVICE` or `TARGET_PRODUCT` names one: `pd2141`,
`pd2141a`, `2141`, `v2141a` or `iqoo8pro`, in any case and with any punctuation
around it. Such a build takes `resources/images/models/PD2141/2141_About.png`
when that file is there and is a valid PNG, and uses `Main_About.png` when it is
not, without an error. `SKYWARD_MODEL=PD2141` is what this port sets.

So this branch's own picture for this phone:

```sh
SKYWARD_MODEL=PD2141 cargo ndk -t arm64-v8a --platform 30 build --release \
  -p skyward -p skyward-pack
```

and somebody else's picture, on any phone:

```sh
SKYWARD_ABOUT_IMAGE=~/my-hero.png cargo ndk -t arm64-v8a --platform 30 build \
  --release -p skyward -p skyward-pack
```

Any 8-bit RGB or RGBA PNG will do. It is scaled to the hero card, so it does not
have to be a particular size. The picture is drawn by the VIrigin interface,
which every build has since v1.0.4.

## Building

```sh
export SKYWARD_MODEL=PD2141
cargo ndk -t arm64-v8a --platform 30 build --release -p skyward -p skyward-pack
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
  --font crates/skyward-ui/resources/fonts/vivoSans-Bold.ttf \
  --font-license crates/skyward-ui/resources/fonts/vivoSans-License.txt \
  --mono crates/skyward-ui/resources/fonts/vivoSans-Bold.ttf \
  --mono-license crates/skyward-ui/resources/fonts/vivoSans-License.txt \
  --modules-dir <the vendor modules> --trim --out skyward-pd2141.img
```

vivo Sans Bold and vivo's own agreement ship with the repository in
`crates/skyward-ui/resources/fonts/`, byte for byte as vivo distributed them;
see [PROVENANCE.md](crates/skyward-ui/resources/fonts/PROVENANCE.md). The vendor
modules still come from the phone's firmware and are not in this repository.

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
where it is. VIrigin's adb is a root shell with no authorization on the phone;
unplug the cable when the phone is not yours.

## Licence

VIrigin is [GPL-3.0-or-later](LICENSE). The VIrigin work in this branch is
[AGPL-3.0-or-later](LICENSE-AGPL-3.0), and both obligations apply to the
combined work. The vivo Sans font, the vendor modules and the artwork whose
character is named above keep their own terms.

## Credits

VIrigin is by Kirk Lin — [kirklin/skyward](https://github.com/kirklin/skyward),
v0.5.2 is what this branch is based on. The PD2141 port and the VIrigin
interface are Adam001's. The interface text is set in vivo Sans Bold, vivo's own
font, under vivo's font agreement.
