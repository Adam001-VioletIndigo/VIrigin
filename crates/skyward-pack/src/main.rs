use anyhow::{ensure, Context, Result};
use clap::{Parser, Subcommand};
use sha2::{Digest, Sha256};
use skyward_config::ramdisk as paths;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

mod avb;
mod described;

use skyward_bootimg::{BootImage, Ramdisk, RamdiskCompression};

/// Builds Skyward recovery images from a device's own stock images.
#[derive(Parser)]
#[command(name = "skyward-pack")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Print an image's header and the files in its ramdisk.
    List { image: PathBuf },
    /// Write one ramdisk file to stdout.
    Cat { image: PathBuf, path: String },
    /// Unpack and pack an image's ramdisk unchanged, to check that a rebuilt
    /// archive keeps every entry.
    Repack { image: PathBuf, out: PathBuf },
    /// Join a kernel and another image's ramdisk into one boot image.
    Boot {
        /// Image holding the kernel (the device's boot partition).
        #[arg(long)]
        kernel: PathBuf,
        /// Image holding the ramdisk.
        #[arg(long)]
        ramdisk: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Build a Skyward recovery image on top of the device's stock recovery:
    /// its init, adbd, SELinux policy and libraries stay, the recovery
    /// service becomes Skyward. The image fills the whole partition and ends
    /// in an unsigned AVB footer of its own.
    Recovery {
        /// The device's stock recovery image: the whole partition, as the
        /// phone or a full update package holds it, ending in its AVB footer.
        #[arg(long)]
        stock: PathBuf,
        /// Skyward built for the device (aarch64-linux-android).
        #[arg(long)]
        binary: PathBuf,
        /// The first program of a system installed beside the installed
        /// one, skyward-system-init built for the device and linked
        /// statically.
        #[arg(long)]
        system_init: PathBuf,
        /// The device configuration, devices/<codename>.toml.
        #[arg(long)]
        config: PathBuf,
        /// The UI typeface.
        #[arg(long)]
        font: PathBuf,
        /// The UI typeface agreement, which goes with every copy of it.
        #[arg(long)]
        font_license: PathBuf,
        /// The VI image's About hero background. Absent from the Skyward image.
        #[arg(long)]
        ocean: Option<PathBuf>,
        /// The terminal's monospaced typeface.
        #[arg(long)]
        mono: PathBuf,
        /// The monospaced typeface's licence, which goes with it.
        #[arg(long)]
        mono_license: PathBuf,
        /// Take the recovery ramdisk out of the image a partition of this
        /// size cannot hold, in the order that keeps the phone usable: the
        /// vendor tree (Wi-Fi, sound, touch calibration) first, then the
        /// vendor kernel modules no init script loads, then the resources a
        /// stock recovery's own interface draws with. A stock recovery of
        /// some vendors (vivo's PD2141, for one) packs its ramdisk with gzip
        /// at 0.38 of the archive, where the LZ4 the kernel reads from an
        /// AOSP boot image packs the same tree at about 0.6, so the rebuilt
        /// image can outgrow a 96 MiB partition that a stock one fills to 88
        /// MiB. Nothing is dropped that the recovery needs to show its own
        /// interface, take input and reach the data partition.
        #[arg(long)]
        trim: bool,
        /// A folder of kernel modules the stock ramdisk does not carry, each
        /// named as the config names it (name.ko), which the packer puts at
        /// vendor/lib/modules/name.ko: a driver that depends on one of them
        /// loads only once it is there, and a stock recovery may keep such a
        /// dependency in a partition a recovery never mounts.
        #[arg(long)]
        modules_dir: Option<PathBuf>,
        /// A tree of vendor files an Android build carries but a stock recovery
        /// ramdisk omits, laid out at the paths they take in the ramdisk (for
        /// example vendor/bin/keymasterd). They are added before trimming so
        /// the size they take is part of the trim budget.
        #[arg(long)]
        vendor_dir: Option<PathBuf>,
        /// The files under the folder above that this run staged, relative to
        /// it with a forward slash, comma-separated. Given, the packer reads
        /// these and nothing else: a folder at the device end may hold more or
        /// less than the host tree after a run, and what this run pushed is
        /// the whole of what belongs in the image.
        #[arg(long, value_delimiter = ',')]
        vendor_files: Vec<String>,
        #[arg(long)]
        out: PathBuf,
    },
    /// Print the stock build a device's recovery is made on, as lines of
    /// name=value: its version, where its full update package is, and the
    /// SHA-256 of the recovery partition in that package. Given somewhere
    /// to write it, also take that partition out of the package on its
    /// server, reading only what the partition takes, and write it there
    /// once its SHA-256 is that one.
    Stock {
        /// The device configuration, devices/<codename>.toml.
        #[arg(long)]
        config: PathBuf,
        /// Where to write the stock recovery image.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Take what a device's own partitions say of the programs they carry
    /// out of its stock build's full update package on its server: the
    /// init scripts, the service descriptions, the accounts and the build
    /// properties of each partition that carries such programs, written
    /// under `out` as the partition and then the path in it. Only the
    /// parts of the package that hold these files are downloaded, each
    /// checked against the package's own sum of it.
    Described {
        /// The device configuration, devices/<codename>.toml.
        #[arg(long)]
        config: PathBuf,
        /// A partition to take them out of; vendor, odm and system_ext
        /// when none is named.
        #[arg(long = "partition")]
        partitions: Vec<String>,
        /// The folder to write the files under, which is not there yet.
        #[arg(long)]
        out: PathBuf,
    },
}

/// Collect the vendor files an Android build carries but this recovery's
/// stock ramdisk omits. Names are relative to `dir` and are the paths they
/// take in the recovery ramdisk, so a staged tree whose files sit at
/// vendor/bin/... and vendor/lib64/... installs them at those paths.
/// The vendor files named by a comma-separated list, each read from the tree
/// staged for this run. A name the tree does not hold is an error: the run
/// pushed it, so an absent file means the two ends disagree.
fn named_vendor_files(dir: &Path, names: &[String]) -> Result<Vec<(String, Vec<u8>)>> {
    let mut out = Vec::new();
    for name in names {
        let name = name.replace('\\', "/");
        let name = name.trim_start_matches('/');
        if name.is_empty() {
            continue;
        }
        let path = dir.join(name);
        let data = std::fs::read(&path).with_context(|| format!("read {}", path.display()))?;
        println!("brings {name} in from {}", path.display());
        out.push((name.to_string(), data));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn vendor_files(dir: &Path) -> Result<Vec<(String, Vec<u8>)>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(folder) = stack.pop() {
        for entry in std::fs::read_dir(&folder).with_context(|| format!("read {}", folder.display()))? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() {
                let name = path.strip_prefix(dir).expect("a child of the vendor tree").to_string_lossy();
            // A tree staged on Windows carries folder names joined with
                // a backslash below its root; the ramdisk takes neither a
                // backslash nor a leading separator in a path.
                let name = name.replace('\\', "/").trim_start_matches('/').to_string();
                let data = std::fs::read(&path).with_context(|| format!("read {}", path.display()))?;
                println!("brings {name} in from {}", path.display());
                out.push((name, data));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// The init rules that bring up the phone's key service the way its Android
/// build does: mount the SPU's NVM partition, start its daemon, and define the
/// KeyMaster 4.0 service that `keystore2`, and vold through it, waits for.
const KEYMASTER_RC_PATH: &str = "init.recovery.skyward.rc";
const KEYMASTER_IMPORT: &[u8] = b"import /init.recovery.skyward.rc\n";
const KEYMASTER_RC: &str = "\
on fs
    mkdir /mnt/vendor/spunvm 0770 system system
    mount vfat /dev/block/by-name/spunvm /mnt/vendor/spunvm ro
    start qseecom-service
    start secureprocessor-1-0
    start vendor.keymasterd
    start keymaster-4-0

on property:recovery.service=1
    start vendor.keymasterd

service qseecom-service /vendor/bin/hw/vendor.qti.hardware.qseecom@1.0-service
    class core
    user system
    group system drmrpc
    seclabel u:r:init:s0
    interface vendor.qti.hardware.qseecom@1.0::IQSEECom default

service secureprocessor-1-0 /vendor/bin/hw/vendor.qti.hardware.secureprocessor@1.0
    class core
    user system
    group system
    seclabel u:r:init:s0

service vendor.keymasterd /vendor/bin/keymasterd
    class core
    user system
    group system drmrpc
    seclabel u:r:init:s0

service keymaster-4-0 /vendor/bin/android.hardware.keymaster@4.0-service-qti
    class core
    user system
    group system drmrpc
    seclabel u:r:init:s0
    interface android.hardware.keymaster@4.0::IKeymasterDevice default
";

/// The two vendor HALs whose services the staged tree brings in, so the
/// hardware service manager can find their passthrough implementations.
const VINTF_ENTRIES: &str = "\
    <hal format=\"hidl\">
        <name>vendor.qti.hardware.qseecom</name>
        <transport>hwbinder</transport>
        <version>1.0</version>
        <interface>
            <name>IQSEECom</name>
            <instance>default</instance>
        </interface>
        <fqname>@1.0::IQSEECom/default</fqname>
    </hal>
    <hal format=\"hidl\">
        <name>vendor.qti.hardware.secureprocessor.device</name>
        <transport>hwbinder</transport>
        <version>1.0</version>
        <interface>
            <name>ISecureProcessor</name>
            <instance>qti-tee</instance>
        </interface>
        <fqname>@1.0::ISecureProcessor/qti-tee</fqname>
    </hal>
    <hal format=\"hidl\">
        <name>vendor.qti.hardware.secureprocessor.config</name>
        <transport>hwbinder</transport>
        <version>1.0</version>
        <interface>
            <name>IConfig</name>
            <instance>qti-tee</instance>
        </interface>
        <fqname>@1.0::IConfig/qti-tee</fqname>
    </hal>
    <hal format=\"hidl\">
        <name>vendor.vivo.hardware.sectee</name>
        <transport>hwbinder</transport>
        <version>1.0</version>
        <interface>
            <name>ISecTee</name>
            <instance>default</instance>
        </interface>
        <fqname>@1.0::ISecTee/default</fqname>
    </hal>
";

fn main() -> Result<()> {
    match Cli::parse().cmd {
        Cmd::List { image } => list(&image),
        Cmd::Cat { image, path } => {
            let rd = Ramdisk::decode(&BootImage::read(&image)?.ramdisk)?;
            let e = rd.find(&path).with_context(|| format!("{path} is not in the ramdisk"))?;
            std::io::stdout().write_all(&e.data)?;
            Ok(())
        }
        Cmd::Repack { image, out } => {
            let mut img = BootImage::read(&image)?;
            let compression = RamdiskCompression::detect(&img.ramdisk);
            img.ramdisk = Ramdisk::decode(&img.ramdisk)?.encode_as(compression)?;
            write(&out, &img, &img.to_bytes()?)
        }
        Cmd::Boot { kernel, ramdisk, out } => {
            let mut img = BootImage::read(&ramdisk)?;
            img.kernel = BootImage::read(&kernel)?.kernel;
            write(&out, &img, &img.to_bytes()?)
        }
        Cmd::Recovery { stock, binary, system_init, config, font, font_license, ocean, mono: _, mono_license: _, trim, modules_dir, vendor_dir, vendor_files: vendor_only, out } => {
            let size = partition_size(&stock)?;
            let mut img = BootImage::read(&stock)?;
            let compression = RamdiskCompression::detect(&img.ramdisk);
            let mut rd = Ramdisk::decode(&img.ramdisk)?;
            // A stock recovery ramdisk has no third-party tree; refuse to build
            // on top of another custom recovery.
            if let Some(e) = rd.entries.iter().find(|e| e.name == "FFiles" || e.name.starts_with("twres")) {
                anyhow::bail!("{} holds {}, which is not a stock recovery", stock.display(), e.name);
            }
            let read = |p: &PathBuf| std::fs::read(p).with_context(|| format!("read {}", p.display()));
            let device = skyward_config::DeviceConfig::load(&config)?;
            // Read before the trimming, so that the trimming can count what
            // the packer adds to the ramdisk it measures.
            let binary = read(&binary)?;
            let system_init = read(&system_init)?;
            let config = read(&config)?;
            let font = read(&font)?;
            let font_license = read(&font_license)?;
            let ocean = match &ocean { Some(p) => Some(read(p)?), None => None };
            // A module the stock ramdisk does not carry, such as the platform
            // driver the Wi-Fi driver depends on: taken from the folder named
            // on the command line, which holds each as the config names it,
            // and put where the recovery's module sources look for it.
            let mut extra: Vec<(String, Vec<u8>)> = Vec::new();
            if let Some(dir) = &modules_dir {
                let mut named: Vec<&String> = device.modules.load.iter().collect();
                if let Some(wlan) = &device.wlan {
                    named.extend(wlan.modules.iter());
                }
                for name in named {
                    let file = dir.join(format!("{name}.ko"));
                    if !file.is_file() {
                        continue;
                    }
                    let at = format!("vendor/lib/modules/{name}.ko");
                    if rd.find(&at).is_some() {
                        continue;
                    }
                    let data = std::fs::read(&file).with_context(|| format!("read {}", file.display()))?;
                    println!("brings {} in from {}", at, file.display());
                    extra.push((at, data));
                }
            }
            let vendor = match &vendor_dir {
                Some(dir) if vendor_only.is_empty() => vendor_files(dir)?,
                Some(dir) => named_vendor_files(dir, &vendor_only)?,
                None => Vec::new(),
            };
            if trim {
                // The archive paths of the links below take a header each,
                // which the trimming cannot know of otherwise.
                let added = binary.len()
                    + system_init.len()
                    + config.len()
                    + font.len()
                    + font_license.len()
                    + ocean.as_ref().map_or(0, Vec::len)
                    + TASK_PROFILES.len()
                    + MTP_RC.len()
                    + KEYMASTER_RC.len()
                    + KEYMASTER_IMPORT.len()
                    + VINTF_ENTRIES.len()
                    + paths::COMMANDS.len() * 128
                    + extra.iter().map(|(_, d)| d.len() + 128).sum::<usize>()
                    + vendor.iter().map(|(_, d)| d.len() + 128).sum::<usize>();
                trim_ramdisk(&mut rd, img.kernel.len(), size, added, compression, device.wlan.is_some(), &extra)?;
            }
            rd.replace(paths::RECOVERY, binary)?;
            // Install scripts look for the commands a stock recovery lacks
            // among its programs, and its unzip there too, a link to ziptool
            // until it points here; the recovery binary is each of them.
            let (program_folder, recovery) = paths::RECOVERY.rsplit_once('/').expect("the recovery binary is in a folder");
            // The stock recovery keeps bin as a link into system/bin, but
            // it leaves system/bin without a folder of its own: the folder
            // comes first, then the links the commands are.
            if rd.find(program_folder).is_none() {
                rd.add(program_folder, 0o755, Vec::new())?;
            }
            for command in paths::COMMANDS {
                rd.link(command, recovery)?;
            }
            rd.add(paths::SYSTEM_INIT, 0o755, system_init)?;
            rd.add(paths::CONFIG, 0o644, config)?;
            rd.add(paths::FONT, 0o644, font)?;
            rd.add(paths::FONT_LICENSE, 0o644, font_license)?;
            // `MONO` and `MONO_LICENSE` alias `FONT` and `FONT_LICENSE`;
            // terminal shares the already-packed vivo Sans Bold + agreement.
            if let Some(ocean) = ocean {
                rd.add(paths::OCEAN, 0o644, ocean)?;
            }
            // A stock ramdisk may run logd without any scheduling profiles,
            // and logd stops as soon as it cannot find the one it asks for.
            if rd.find(paths::TASK_PROFILES).is_none() {
                rd.add(paths::TASK_PROFILES, 0o644, TASK_PROFILES.to_vec())?;
            }
            rd.add(paths::MTP_RC, 0o644, MTP_RC.to_vec())?;
            for (at, data) in extra {
                rd.add(&at, 0o644, data)?;
            }
            // The staged vendor tree and the init rules that start it. init.rc
            // imports only the phone's own recovery scripts, so the new rules
            // must be named in it before they can run at all.
            for (at, data) in vendor {
                let mode = if at.starts_with("vendor/bin/") { 0o755 } else { 0o644 };
                rd.add(&at, mode, data)?;
            }
            let init = "system/etc/init/hw/init.rc";
            let stock_init = rd.find(init).map(|e| e.data.clone()).unwrap_or_default();
            if !stock_init.windows(KEYMASTER_IMPORT.len()).any(|w| w == KEYMASTER_IMPORT) {
                let mut patched = Vec::with_capacity(stock_init.len() + KEYMASTER_IMPORT.len());
                let marker = b"import /init.recovery.platform.rc\n";
                if let Some(at) = stock_init.windows(marker.len()).position(|w| w == marker) {
                    patched.extend_from_slice(&stock_init[..at]);
                    patched.extend_from_slice(KEYMASTER_IMPORT);
                    patched.extend_from_slice(&stock_init[at..]);
                } else {
                    patched.extend_from_slice(KEYMASTER_IMPORT);
                    patched.extend_from_slice(&stock_init);
                }
                rd.replace(init, patched)?;
            }
            rd.add(KEYMASTER_RC_PATH, 0o644, KEYMASTER_RC.as_bytes().to_vec())?;
            let manifest = "vendor/etc/vintf/manifest.xml";
            if let Some(entry) = rd.find(manifest) {
                let stock = &entry.data;
                if !stock.windows(VINTF_ENTRIES.len()).any(|w| w == VINTF_ENTRIES.as_bytes()) {
                    let mut patched = Vec::with_capacity(stock.len() + VINTF_ENTRIES.len());
                    if let Some(at) = stock.windows(b"</manifest>".len()).position(|w| w == b"</manifest>") {
                        patched.extend_from_slice(&stock[..at]);
                        patched.extend_from_slice(VINTF_ENTRIES.as_bytes());
                        patched.extend_from_slice(&stock[at..]);
                    }
                    rd.replace(manifest, patched)?;
                }
            }
            // On an unlocked device adbd keeps root when ro.secure is 0 and
            // lets any computer in without authorization when ro.adb.secure is
            // 0; init lets a later line of a property file override an earlier
            // one. update_engine refuses a package built before the recovery
            // itself unless both of the last two are set; the recovery checks
            // packages against the installed system instead.
            let stock_props = &rd
                .find(paths::PROP_DEFAULT)
                .with_context(|| format!("{} is not in the ramdisk", paths::PROP_DEFAULT))?
                .data;
            let mut props = without(stock_props, &BUILD_VERSION);
            props.extend_from_slice(b"\nro.secure=0\nro.adb.secure=0\nro.debuggable=1\nro.ota.allow_downgrade=true\n");
            // The keymaster TEE checks its environment: without a security
            // patch level its hardware keymaster reaches the TEE and then never
            // registers with hwservicemanager. Restore what this phone's Android
            // reports; the packer had been stripping these with BUILD_VERSION.
            //
            // The platform level must be the *installed system's* 2026-05, which
            // the system itself reports: a key blob records the level it was
            // made under and the TEE demands an upgrade whenever the booted
            // level is newer, and that upgrade rewrites the blob into one the
            // installed system could no longer open. Reading the level live on
            // the system (2026-05-01) rather than from the stock recovery's
            // vbmeta (which says 2026-02) keeps the two equal. The boot patch
            // level the TEE compares the blob's against comes from the vbmeta
            // image's properties, not a property here; see VBMETA_PROPERTIES.
            props.extend_from_slice(b"ro.build.version.security_patch=2026-05-01\nro.vendor.build.security_patch=2025-09-05\nro.build.version.release=16\n");
            rd.replace(paths::PROP_DEFAULT, props)?;
            // A ramdisk the kernel's unpacker stops inside is a phone that
            // boots to nothing: every file's folders are checked here.
            rd.check_folders()?;
            img.ramdisk = rd.encode_as(compression)?;
            // The trimming measures the archive as the stock image packs it;
            // the image finally built is larger by what the packer adds. A
            // ramdisk the partition has no room for would be cut short by the
            // phone's bootloader instead, so it is said here.
            ensure!(
                room(img.kernel.len(), img.ramdisk.len(), size) >= 0,
                "the image does not fit the {size}-byte recovery partition: a {} byte kernel beside a {} byte ramdisk",
                img.kernel.len(),
                img.ramdisk.len()
            );
            let bytes = img.to_bytes()?;
            // The bootloader holds the rollback index of each partition
            // against the one stored on the phone: the stock recovery set
            // the bar the built recovery has to keep up with, as an index
            // below it is refused as a rollback even unlocked.
            let rollback_index = avb::stock_rollback_index(&std::fs::read(&stock).with_context(|| format!("read {}", stock.display()))?)
                .with_context(|| format!("{} has no vbmeta image the rollback index is read of", stock.display()))?;
            write(&out, &img, &avb::footed(&bytes, "recovery", size, &Sha256::digest(&bytes), VBMETA_PROPERTIES, rollback_index)?)
        }
        Cmd::Stock { config, out } => {
            let stock = skyward_config::DeviceConfig::load(&config)?.stock.with_context(|| format!("{} names no stock build", config.display()))?;
            println!("version={}\npackage={}\nrecovery={}", stock.version, stock.package, stock.recovery);
            match out {
                Some(out) => take_stock_recovery(&stock, &out),
                None => Ok(()),
            }
        }
        Cmd::Described { config, partitions, out } => {
            let stock = skyward_config::DeviceConfig::load(&config)?.stock.with_context(|| format!("{} names no stock build", config.display()))?;
            let partitions = if partitions.is_empty() { skyward_programs::phone::PARTITIONS.map(str::to_string).to_vec() } else { partitions };
            described::take(&stock.package, &partitions, &out)
        }
    }
}

/// The partition a recovery is made on, as a full update package names it.
const RECOVERY: &str = "recovery";

/// Take the recovery partition out of the stock build's full update package
/// on its server, reading only what that partition takes of it, and write it
/// to `out` once its SHA-256 is the one the configuration names.
fn take_stock_recovery(stock: &skyward_config::Stock, out: &Path) -> Result<()> {
    let parent = out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).with_context(|| format!("make {}", parent.display()))?;
    // Taken out beside where it goes, so it is moved there whole.
    let work = tempfile::Builder::new().prefix(".stock").tempdir_in(parent).with_context(|| format!("make a folder in {}", parent.display()))?;
    let payload = unpayload::Payload::open_url(&stock.package).with_context(|| format!("open {}", stock.package))?;
    let options = unpayload::ExtractOptions { output_dir: work.path().to_path_buf(), partitions: vec![RECOVERY.into()], ..Default::default() };
    let report = |event: unpayload::Event<'_>| match event {
        unpayload::Event::Started { partitions } => {
            for (name, bytes) in partitions {
                println!("taking {name} out of the package: {bytes} bytes");
            }
        }
        unpayload::Event::Extracted(image) => println!("took {} out: {} bytes", image.partition, image.size),
        unpayload::Event::Progress { .. } => {}
    };
    let taken = payload.extract(&options, &report).with_context(|| format!("take {RECOVERY} out of {}", stock.package))?;
    let image = taken.iter().find(|i| i.partition == RECOVERY).with_context(|| format!("{} holds no {RECOVERY} partition", stock.package))?;
    let sum = hex::encode(image.sha256.as_deref().context("the package's own sum of the image was not checked")?);
    ensure!(sum == stock.recovery, "the {RECOVERY} partition in {} has the SHA-256 {sum}, where the configuration names {}", stock.package, stock.recovery);
    std::fs::rename(&image.path, out).with_context(|| format!("move {} to {}", image.path.display(), out.display()))?;
    println!("wrote {} ({} bytes), its SHA-256 the one the configuration names", out.display(), image.size);
    Ok(())
}

/// The size of the partition `stock` fills: all of it, as the phone and a
/// full update package hold it, which its AVB footer ends.
fn partition_size(stock: &Path) -> Result<usize> {
    let mut file = File::open(stock).with_context(|| format!("open {}", stock.display()))?;
    let size = file.metadata().with_context(|| format!("stat {}", stock.display()))?.len();
    let mut magic = [0u8; 4];
    if size >= 64 {
        file.seek(SeekFrom::Start(size - 64)).with_context(|| format!("seek in {}", stock.display()))?;
        file.read_exact(&mut magic).with_context(|| format!("read {}", stock.display()))?;
    }
    ensure!(
        &magic == b"AVBf",
        "{} does not end in an AVB footer; give the whole recovery partition, as the phone or a full update package holds it",
        stock.display()
    );
    Ok(usize::try_from(size)?)
}

/// What a recovery image says about the build it is: the version and patch
/// levels of its own ramdisk's system and vendor partition, which are older
/// than those installed beside it whenever the phone has taken an update.
/// The phone's secure services read these to tell the secure world which
/// build is running, and keys the installed system made are refused when
/// they say the wrong one, so they are left out here for the recovery to
/// fill in from the installed system once it has that mounted.
const BUILD_VERSION: [&str; 3] = ["ro.build.version.release", "ro.build.version.security_patch", "ro.vendor.build.security_patch"];

/// The properties the stock recovery's vbmeta image carries. The bootloader
/// publishes them as `androidboot.vb.<partition>.<property>` kernel parameters,
/// and the secure world reads `boot.security_patch` as the boot patch level a
/// key blob has to have been made at; without it the TEE falls back to a
/// build-time date that refuses every installed key. The values are the
/// installed system's own, so the recovery opens its keys and the upgrade it
/// makes writes a level the installed system still accepts.
///
/// ponytail: PD2141's values, hardcoded; a second phone would take them from
/// its DeviceConfig.
const VBMETA_PROPERTIES: &[(&str, &str)] = &[
    ("com.android.build.recovery.fingerprint", "vivo/PD2141/PD2141:11/RP1A.200720.012/compiler0302114048:user/release-keys"),
    ("com.android.build.boot.os_version", "11"),
    ("com.android.build.boot.security_patch", "2025-09-05"),
    // The installed system's version, not the recovery's: the keymaster TA is
    // configured from this descriptor (the TEE log prints it as osVersion
    // 140000/160000), and a key blob made by a newer system refuses to be
    // opened or upgraded by an older one (KM_ERROR_INVALID_ARGUMENT, -38).
    ("com.android.build.system.os_version", "16"),
    ("com.android.build.system.security_patch", "2026-05-01"),
    ("com.android.build.vendor.os_version", "11"),
    ("com.android.build.vendor.security_patch", "2025-09-05"),
];

/// The scheduling profiles a recovery's programs look up by name. A
/// recovery's cgroup setup mounts no controllers, so of all a system's
/// profiles do, only the timer slack applies here.
const TASK_PROFILES: &[u8] = include_bytes!("task_profiles.json");

/// The init rules that give the USB port file transfer beside adb, which a
/// stock recovery does not offer.
const MTP_RC: &[u8] = include_bytes!("mtp.rc");

/// A property file without the lines that set any of `names`.
fn without(props: &[u8], names: &[&str]) -> Vec<u8> {
    let mut out = Vec::with_capacity(props.len());
    for line in props.split_inclusive(|b| *b == b'\n') {
        let key = line.split(|b| *b == b'=').next().unwrap_or_default();
        if !names.iter().any(|n| n.as_bytes() == key) {
            out.extend_from_slice(line);
        }
    }
    out
}

/// The Wi-Fi driver of the vendor tree, which a phone whose config brings
/// the WLAN up keeps.
const WIFI_DRIVER: &str = "vendor/lib/modules/qca_cld3_wlan.ko";

/// Vendor userspace and firmware are part of this recovery's runtime contract:
/// KeyMaster/GateKeeper/qseecomd, the Wi-Fi supplicant, and the touch/health
/// services are launched by the stock recovery rc files. Keep these trees while
/// trimming unrelated vendor payloads; the configured kernel modules are also
/// a runtime contract because the recovery loads them from vendor/lib/modules.
const REQUIRED_VENDOR_PREFIXES: &[&str] = &[
    "vendor/bin/",
    "vendor/etc/",
    "vendor/lib64/",
    "vendor/firmware/",
    "vendor/lib/modules/",
];

/// The trees the trim never takes, whatever else it has taken: the recovery's
/// own system folder and the vendor folders its init scripts run from.
const NEVER_TRIMMED: [&str; 3] = ["system/", "vendor/bin", "vendor/lib64"];

/// Whether the trim keeps this entry because the recovery runs on it: a file
/// below one of the prefixes that matter, or a folder such files live under.
///
/// The folder half is the part the trim once got wrong: the stock ramdisk
/// names a folder `vendor/etc`, which carries no trailing separator, so it
/// matched no prefix and was dropped as part of the vendor trim while every
/// file below it stayed. The kernel's initramfs unpacker stops inside such an
/// archive, and a recovery it refuses is a phone that boots to nothing at all.
fn keeps_tree(name: &str) -> bool {
    let path = format!("{name}/");
    let under = |prefix: &str| name.starts_with(prefix);
    let above = |prefix: &str| prefix.starts_with(&path);
    REQUIRED_VENDOR_PREFIXES.iter().any(|p| under(*p) || above(*p))
        || NEVER_TRIMMED.iter().any(|p| under(*p) || above(*p))
}

/// What each step of [`trim_ramdisk`] takes out, in the order the phone
/// most keeps working without it.
const TRIM: [(&str, &[&str]); 6] = [
    // The typefaces of the stock recovery's interface: the recovery draws its
    // own, and a typeface is no driver the phone needs.
    ("the stock interface's typefaces", &["recovery_resources/fonts/"]),
    // The stock recovery's download programs, whose jobs Skyward does itself.
    ("the stock recovery's download programs", &["system/bin/aria2c", "system/bin/wget"]),
    // The Wi-Fi driver: on a phone whose config keeps the WLAN off it is dead
    // weight, and the largest module of the vendor tree by a wide margin.
    ("the Wi-Fi driver", &[WIFI_DRIVER]),
    // The pictures and languages the stock interface draws with, which the
    // recovery's own interface does not.
    (
        "the stock interface's pictures and languages",
        &["recovery_resources/images/", "recovery_resources/languages/"],
    ),
    (
        "system files that only the stock recovery's programs read",
        &["system/lib64/librecovery_ui", "system/lib64/librecovery_ui_ext"],
    ),
    // The vendor tree carries the phone's drivers; it goes only if the image
    // fits no other way, since the recovery's kernel modules are kept under
    // it and the touchscreen and charging drivers are among them.
    ("the vendor tree, drivers and all, as the last step", &["vendor/"]),
];

/// Space a `partition`-byte recovery partition has left for a ramdisk of
/// `ramdisk` bytes beside a `kernel`-byte kernel: the boot image's header
/// block, the kernel block-aligned, the ramdisk block-aligned, then its vbmeta
/// image block-aligned, the footer in the last 64 bytes, and one block to
/// spare, as [`avb::footed`] lays it out.
fn room(kernel: usize, ramdisk: usize, partition: usize) -> i128 {
    const VBEMETA: usize = 4096;
    let image = 4096 + kernel.next_multiple_of(4096) + ramdisk;
    partition as i128 - (image.next_multiple_of(4096) + VBEMETA + 4096 + 64) as i128
}

/// Drop what [`TRIM`] names, one step at a time, while the ramdisk packed as
/// [`Ramdisk::encode_as`] packs it, beside `added` bytes the packer puts in
/// after the trimming, does not leave `partition` room for the image beside
/// its footer.
fn trim_ramdisk(
    rd: &mut Ramdisk,
    kernel: usize,
    partition: usize,
    added: usize,
    compression: RamdiskCompression,
    wlan: bool,
    extra: &[(String, Vec<u8>)],
) -> Result<()> {
    // The image that matters is the one built after this, which is larger by
    // what the packer adds; the kernel is what the stock image has.
    // Nothing here may fall behind the packer's own additions: the links
    // under a folder leave it a folder even where it had none, so a trim of
    // "vendor/" would take its folder out and leave bin/ a link into a folder
    // that is not there. `keeps_tree` is where that rule is kept, folder
    // entries included.
    for (what, prefixes) in TRIM {
        let packed = rd.encode_as(compression)?;
        let room_now = room(kernel, packed.len() + added, partition);
        println!("after {what}: packed {} bytes, room {room_now}", packed.len());
        if room_now >= 0 {
            return Ok(());
        }
        // The Wi-Fi driver is the phone's only where the config brings the
        // WLAN up, and the module it depends on comes with it; on any other
        // phone both are dead weight, and the driver is the largest file of
        // the vendor tree, so it is the first to go.
        let mut kept = 0usize;
        rd.entries.retain(|e| {
            let module = e.name == WIFI_DRIVER || extra.iter().any(|(at, _)| at == &e.name);
            if wlan && module {
                kept += 1;
                return true;
            }
            // The stock recovery rc files launch secure services, vold, and
            // Wi-Fi from these trees. They must survive the final vendor trim.
            if keeps_tree(&e.name) {
                kept += 1;
                return true;
            }
            !prefixes.iter().any(|p| e.name.starts_with(p))
        });
        if kept > 0 {
            println!("kept {kept} entries of {what}: the recovery runs on them");
        }
        println!("trimmed {what}: {} entries left", rd.entries.len());
    }
    Ok(())
}

/// Write `bytes`, the image `img` makes, to `out`.
fn write(out: &Path, img: &BootImage, bytes: &[u8]) -> Result<()> {
    std::fs::write(out, bytes).with_context(|| format!("write {}", out.display()))?;
    println!(
        "wrote {} ({} bytes kernel, {} bytes ramdisk, {} bytes in all)",
        out.display(),
        img.kernel.len(),
        img.ramdisk.len(),
        bytes.len()
    );
    Ok(())
}

fn list(image: &Path) -> Result<()> {
    let img = BootImage::read(image)?;
    let h = &img.header;
    println!(
        "header v{}  kernel {} bytes  ramdisk {} bytes  {:?}",
        h.header_version(),
        img.kernel.len(),
        img.ramdisk.len(),
        h.osversionpatch
    );
    if img.ramdisk.is_empty() {
        return Ok(());
    }
    let rd = Ramdisk::decode(&img.ramdisk)?;
    for e in &rd.entries {
        println!("{:06o} {:>5}:{:<5} {:>10}  {}", e.mode, e.uid, e.gid, e.data.len(), e.name);
    }
    println!("{} entries", rd.entries.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_font_and_its_license_have_distinct_ramdisk_paths() {
        assert_eq!(paths::FONT, "skyward/vivoSans-Bold.ttf");
        assert_eq!(paths::FONT_LICENSE, "skyward/vivoSans-License.txt");
        assert_ne!(paths::FONT, paths::FONT_LICENSE);
    }

    #[test]
    fn vendor_runtime_contract_survives_the_final_trim() {
        for path in [
            "vendor/bin/qseecomd",
            "vendor/etc/vintf/manifest.xml",
            "vendor/lib64/libQSEEComAPI.so",
            "vendor/firmware/wlan/qca_cld/WCNSS_qcom_cfg.ini",
            "vendor/lib/modules/qca_cld3_wlan.ko",
        ] {
            assert!(keeps_tree(path), "{path} must survive the vendor trim");
        }
        // This PD2141 stock inventory has no proven-safe module removal set;
        // preserve every vendor/lib/modules entry conservatively.
        assert!(keeps_tree("vendor/lib/modules/unneeded.ko"));
        assert!(!keeps_tree("vendor/lib/libunused.so"));
        // The folders themselves are entries of their own in the stock archive,
        // and a file whose folder entry is missing stops the kernel's unpacker.
        for folder in [
            "vendor",
            "vendor/bin",
            "vendor/etc",
            "vendor/firmware",
            "vendor/lib",
            "vendor/lib/modules",
            "vendor/lib64",
        ] {
            assert!(keeps_tree(folder), "the folder {folder} must survive the vendor trim");
        }
    }

    #[test]
    fn the_lines_that_set_a_name_are_the_only_ones_left_out() {
        let props = b"ro.build.id=TQ\nro.build.version.release=13\nro.build.version.release_or_codename=13\nro.product.name=ishtar\n\
ro.vendor.build.security_patch=2026-10-01\nro.vendor.build.security_patch_level=1\n";
        let out = without(props, &BUILD_VERSION);
        let text = String::from_utf8(out).expect("property files are text");
        assert!(!text.contains("ro.build.version.release=13"));
        assert!(!text.contains("ro.vendor.build.security_patch=2026-10-01"), "the vendor partition's patch level is left out too");
        assert!(text.contains("ro.build.version.release_or_codename=13"), "a longer name is left alone");
        assert!(text.contains("ro.vendor.build.security_patch_level=1"), "a longer name is left alone");
        assert!(text.contains("ro.build.id=TQ") && text.contains("ro.product.name=ishtar"));
    }

    #[test]
    fn the_profiles_name_all_the_recovery_asks_for() {
        let profiles: serde_json::Value = serde_json::from_slice(TASK_PROFILES).expect("the profiles are JSON");
        let names = |key: &str| -> Vec<String> {
            profiles[key].as_array().expect("a list").iter().map(|p| p["Name"].as_str().expect("a name").to_string()).collect()
        };
        let (plain, aggregate) = (names("Profiles"), names("AggregateProfiles"));
        // What libprocessgroup asks for when a program sets its scheduling
        // policy, and what the recovery's own init scripts give logd.
        let asked = [
            "SCHED_SP_DEFAULT",
            "SCHED_SP_BACKGROUND",
            "SCHED_SP_FOREGROUND",
            "SCHED_SP_TOP_APP",
            "SCHED_SP_SYSTEM",
            "SCHED_SP_RT_APP",
            "CPUSET_SP_DEFAULT",
            "CPUSET_SP_BACKGROUND",
            "CPUSET_SP_FOREGROUND",
            "CPUSET_SP_TOP_APP",
            "CPUSET_SP_SYSTEM",
            "CPUSET_SP_RESTRICTED",
            "BlkIOBackground",
            "BlkIOForeground",
            "ServiceCapacityLow",
        ];
        for name in asked {
            assert!(plain.iter().chain(&aggregate).any(|n| n == name), "{name} is missing");
        }
        for a in profiles["AggregateProfiles"].as_array().expect("a list") {
            for part in a["Profiles"].as_array().expect("a list") {
                let part = part.as_str().expect("a name");
                assert!(plain.iter().any(|n| n == part), "{} is made of {part}, which is not a profile", a["Name"]);
            }
        }
    }

    #[test]
    fn the_partition_is_as_large_as_a_stock_image_ending_in_its_footer() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("recovery.img");
        let mut whole = vec![0u8; 8192];
        whole[8192 - 64..8192 - 60].copy_from_slice(b"AVBf");
        std::fs::write(&path, &whole).unwrap();
        assert_eq!(partition_size(&path).unwrap(), 8192);
        std::fs::write(&path, &whole[..8000]).unwrap();
        assert!(partition_size(&path).is_err(), "an image cut short of its partition's end");
        std::fs::write(&path, b"AVBf").unwrap();
        assert!(partition_size(&path).is_err(), "too short to end in a footer");
    }

    #[test]
    fn a_file_without_a_last_newline_keeps_its_last_line() {
        let out = without(b"a=1\nro.build.version.release=13", &BUILD_VERSION);
        assert_eq!(out, b"a=1\n");
        let kept = without(b"a=1\nb=2", &BUILD_VERSION);
        assert_eq!(kept, b"a=1\nb=2");
    }
}
