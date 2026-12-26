# VIrigin — a recovery for Android phones

English | [简体中文](README.zh-CN.md)

<img src="docs/poster.png" alt="The About phone page's hero: the VIrigin wordmark over a blue sky" width="100%">

The picture above is the hero of the **About phone** page. **The character in the
background of that artwork is © Adam001.** Using it, or changing it, needs his
permission. It is not public material, and neither the licence below nor
anything else in this repository grants a right to it.

VIrigin is a recovery written in Rust, from scratch. It is not built for one
phone: the `devices/` folder describes each model it is packed for, and the same
program is compiled against every one of them. The interface is **VIrigin**:
vivo Sans, a light and a dark theme, and an About page that names the phone it
runs on.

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
  Advanced, Official firmware opens the maker's own firmware page; download the
  full package there and install it from Install.
- **System modules.** Advanced → System modules reads `/data/adb/modules` and
  lists KernelSU-style modules, with enable, disable, uninstall-on-reboot and
  undo controls. Safe mode makes KernelSU disable every module and skip its
  scripts on the next Android boot.
- **Backup and restore.** The system, apps, photos and the IMEI. Incremental
  backups skip what the parent backup already holds, and a backup can land on a
  WebDAV server.
- **File manager and terminal.** The phone's files, and a root shell, on the
  phone.
- **Connecting a computer.** Files and partitions over USB.
- **Wiping data.** Every choice says what it wipes before it wipes it.
- **Replacing the stock recovery.** VIrigin answers the requests a system makes
  of a recovery, so the stock one can be flashed back and forth.
- **Search.** A few letters find a page.
- **Advanced.** The tools to reach for when something breaks.
- **About phone.** Battery health and charge cycles among the readings.
- Reboot to system, recovery, fastboot, bootloader or EDL, and switch slots.
- Light and dark themes.
- 15 languages: 简体中文, 繁體中文, English, Türkçe, Русский, Українська, Español,
  Português (Brasil), Bahasa Indonesia, Tiếng Việt, Deutsch, Français, Italiano,
  Polski and 日本語. VIrigin starts in the system's language where it speaks it,
  and in English otherwise.
- VIrigin starts on a phone with no system installed.

## Supported devices

| Brand | Model | Codename | Tested |
| --- | --- | --- | --- |
| vivo | V2141A (iQOO 8 Pro) | PD2141 | ✅ on hardware |
| Xiaomi | Xiaomi 13 | fuxi | build target |
| Xiaomi | Xiaomi 13 Pro | nuwa | build target |
| Xiaomi | Xiaomi 13 Ultra | ishtar | build target |
| Xiaomi | Xiaomi 14 | houji | build target |
| Xiaomi | Xiaomi 14 Pro | shennong | build target |
| Xiaomi | Xiaomi 14 Ultra | aurora | build target |
| Xiaomi | Xiaomi 15 | dada | build target |
| Xiaomi | Xiaomi 15 Pro | haotian | build target |
| Xiaomi | Xiaomi 15 Ultra | xuanyuan | build target |
| Xiaomi | Xiaomi 17 | pudding | build target |
| Xiaomi | Xiaomi 17 Pro | pandora | build target |
| Xiaomi | Xiaomi 17 Pro Max | popsicle | build target |
| Xiaomi | Xiaomi 17 Max | byron | build target |
| Xiaomi | Xiaomi 17 Ultra | nezha | build target |
| Redmi | REDMI K60 Pro | socrates | build target |
| Redmi | REDMI K80 | zorn | build target |
| Redmi | REDMI K80 Pro | miro | build target |
| Redmi | REDMI K90 | annibale | build target |
| Redmi | REDMI K90 Pro Max | myron | build target |
| Redmi | REDMI K90 Ultra | warsaw | build target |
| Redmi | REDMI K100 Pro | athens | build target |
| Redmi | REDMI K100 Pro Max | songyuan | build target |
| Lenovo | TB330FU | TB330FU | build target |

Tested means verified on the actual phone. Build target means the device has a
configuration in `devices/` and the workflow packs an image for it, but nobody
has checked it on the hardware — reports and fixes are welcome. A new phone is
one configuration file away: describe the stock recovery and the partitions in
a `devices/<device>.toml` of its own.

## Updates

The VIrigin update page asks this repository's releases, not upstream's:
`https://api.github.com/repos/Adam001-VioletIndigo/VIrigin/releases/latest`.
Its layout follows the system's own update page: the version set large with a
New badge, a card with a colour chip, and one full-width button. The release
workflow names every zip after its tag, device and stock build.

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
| `SKYWARD_ABOUT_ASSET_DIR` | Another place to look for the per-model picture, absolute or relative to `resources/images/`. |

A build counts as a model build when `SKYWARD_MODEL`, `SKYWARD_DEVICE`,
`SKYWARD_TARGET`, `PRODUCT`, `DEVICE` or `TARGET_PRODUCT` names the model the
way its configuration does. Such a build takes
`resources/images/models/<model>/<picture>.png` when that file is there and is a
valid PNG, and uses `Main_About.png` when it is not, without an error.

A model's own picture:

```sh
SKYWARD_MODEL=<model> cargo ndk -t arm64-v8a --platform 30 build --release \
  -p skyward -p skyward-pack --features skyward/vi
```

anybody's picture, on any phone:

```sh
SKYWARD_ABOUT_IMAGE=~/my-hero.png cargo ndk -t arm64-v8a --platform 30 build \
  --release -p skyward -p skyward-pack --features skyward/vi
```

Any 8-bit RGB or RGBA PNG will do. It is scaled to the hero card, so it does not
have to be a particular size. The picture is drawn by the VIrigin interface,
which is the `vi` feature; a build without it still embeds a hero but never shows
one.

## Building

```sh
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
  --config devices/<device>.toml \
  --font crates/skyward-ui/resources/fonts/vivoSans-Bold.ttf \
  --font-license crates/skyward-ui/resources/fonts/vivoSans-License.txt \
  --mono crates/skyward-ui/resources/fonts/vivoSans-Bold.ttf \
  --mono-license crates/skyward-ui/resources/fonts/vivoSans-License.txt \
  --modules-dir <the vendor modules> --trim --out skyward-<device>.img
```

vivo Sans Bold and vivo's own agreement ship with the repository in
`crates/skyward-ui/resources/fonts/`, byte for byte as vivo distributed them;
see [PROVENANCE.md](crates/skyward-ui/resources/fonts/PROVENANCE.md). The vendor
modules still come from the phone's firmware and are not in this repository.

## Flashing

Only the recovery partition, and only with the stock image kept to flash back:

```sh
adb reboot bootloader
fastboot -s <serial> flash recovery skyward-<device>.img
fastboot reboot
# let the system start, then
adb reboot recovery
```

VIrigin's adb is a root shell with no authorization on the phone; unplug the
cable when the phone is not yours.

## Licence

Skyward is [GPL-3.0-or-later](LICENSE). The VIrigin work in this branch is
[AGPL-3.0-or-later](LICENSE-AGPL-3.0), and both obligations apply to the
combined work. The vivo Sans font, the vendor modules and the artwork whose
character is named above keep their own terms.

## Credits

Skyward is by Kirk Lin — [kirklin/skyward](https://github.com/kirklin/skyward),
v0.5.2 is what this branch is based on. The port and the VIrigin interface are
Adam001's. The interface text is set in vivo Sans Bold, vivo's own font, under
vivo's font agreement.
