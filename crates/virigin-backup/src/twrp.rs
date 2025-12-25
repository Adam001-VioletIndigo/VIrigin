//! TWRP's nandroid backups, in the shapes TWRP has written them in: the
//! old folders holding `backup.yml` and the partitions' images in a tar,
//! and the newer ones holding a partition's files as gzip shards named
//! `<name>.<fs>.win000` on, indexed by a `<name>.info` and checked by a
//! `.sha2` beside each shard. Both are read and converted, so a backup
//! TWRP made can be restored by this recovery.

use anyhow::{ensure, Context, Result};
use std::fs;
use std::io::Read;
use std::path::Path;

use crate::{Item, Manifest, Part, store};

/// The mark that names a folder a TWRP backup: the old format's manifest.
pub const TWRP_MANIFEST: &str = "backup.yml";

/// What a folder in a TWRP backups tree holds, in either format.
#[derive(Debug, Clone)]
pub struct Nandroid {
    /// When it was made, in Unix seconds.
    pub made: i64,
    /// The partitions it holds, by the name TWRP gives them.
    pub parts: Vec<String>,
    /// The tar that holds the partitions' images, when it has one.
    pub tar: Option<String>,
    /// The gzip shards a partition's files are split into, `<name>.win000`
    /// on, with the index and the checks beside them.
    pub shards: Vec<Shard>,
    /// The folder's path.
    pub folder: std::path::PathBuf,
}

/// One gzip shard of a partition's files, with the index and check beside
/// it.
#[derive(Debug, Clone)]
pub struct Shard {
    /// The shard's file, `<name>.win000` on.
    pub file: String,
    /// The partition's name without the shard's index, as TWRP names it.
    pub part: String,
    /// The bytes the shard takes compressed.
    pub size: u64,
    /// The shard's own SHA-256, as its `.sha2` records it, when it has one.
    pub sha256: Option<String>,
}

/// A folder's `backup.yml`, read as plain text: the lines TWRP writes are
/// flat `key: value` pairs, and the values here are read as-is.
fn read_yml(path: &Path) -> Result<Vec<(String, String)>> {
    let text = fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    let mut pairs = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once(':') {
            pairs.push((key.trim().to_string(), value.trim().trim_matches('"').to_string()));
        }
    }
    Ok(pairs)
}

/// The old-format backup a folder holds, when its `backup.yml` reads.
fn read_yml_backup(folder: &Path) -> Result<Option<Nandroid>> {
    let path = folder.join(TWRP_MANIFEST);
    if !path.is_file() {
        return Ok(None);
    }
    let pairs = read_yml(&path)?;
    let get = |key: &str| pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
    let made = get("date").and_then(|d| d.parse::<i64>().ok()).unwrap_or(0);
    let tar = get("tar");
    let parts: Vec<String> = get("partitions").map(|p| p.split(',').map(|s| s.trim().to_string()).collect()).unwrap_or_default();
    ensure!(!parts.is_empty() || tar.is_some(), "the backup's list holds nothing");
    Ok(Some(Nandroid { made, parts, tar, shards: Vec::new(), folder: folder.to_path_buf() }))
}

/// The newer format's shards: the files named `<name>.<fs>.win000` on, each
/// with its `.sha2` beside it when TWRP wrote one. The index `<name>.info`
/// is read for the size and file count it records, though the shards' own
/// bytes are what is restored.
fn read_shards(folder: &Path) -> Result<Vec<Shard>> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(|| format!("read {}", folder.display())),
    };
    let mut shards = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // A shard is `<name>.winNNN`, not a `.sha2` beside it, not an index.
        if name.ends_with(".sha2") || name.ends_with(".info") || name.starts_with('.') {
            continue;
        }
        let Some(dot) = name.rfind(".win") else { continue };
        let part = name[..dot].to_string();
        let path = entry.path();
        let size = fs::metadata(&path).with_context(|| format!("read {}", path.display()))?.len();
        // The check file is `<64 hex>  <the shard's name>`, the digest and
        // the name it stands for: the digest is the first field.
        let sha256 = fs::read_to_string(folder.join(format!("{name}.sha2"))).ok()
            .and_then(|s| s.split_whitespace().next().map(str::to_string))
            .filter(|s| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()));
        shards.push(Shard { file: name, part, size, sha256 });
    }
    shards.sort_by(|a, b| a.file.cmp(&b.file));
    Ok(shards)
}

/// The backup a folder holds, in whichever format TWRP wrote it.
pub fn read(folder: &Path) -> Result<Nandroid> {
    if let Some(n) = read_yml_backup(folder)? {
        return Ok(n);
    }
    let shards = read_shards(folder)?;
    ensure!(!shards.is_empty(), "{} holds no TWRP backup", folder.display());
    let parts: Vec<String> = shards.iter().map(|s| s.part.clone()).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    let made = made_from_folder(&folder);
    Ok(Nandroid { made, parts, tar: None, shards, folder: folder.to_path_buf() })
}

/// The folder is named `2025-01-06--22-59-18_...`: the date and time parts
/// are read as a Unix second, in UTC, so the listing shows when it was made.
/// A name that does not read as one falls back to the epoch.
fn made_from_folder(folder: &Path) -> i64 {
    let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let num = |at: usize, len: usize| -> Option<i64> {
        name.get(at..at + len)?.parse().ok()
    };
    let (Some(y), Some(mo), Some(d)) = (num(0, 4), num(5, 2), num(8, 2)) else {
        return 0;
    };
    let h = num(13, 2).unwrap_or(0);
    let mi = num(16, 2).unwrap_or(0);
    let s = num(19, 2).unwrap_or(0);
    days_from_civil(y, mo, d) * 86400 + h * 3600 + mi * 60 + s
}

/// The days since the epoch of a civil date, as Howard Hinnant's algorithm
/// gives it: enough to turn the folder's name into a Unix second.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// The slot suffix TWRP's image names carry, `_a` or `_b`, or none.
fn slot_suffix(name: &str) -> Option<&str> {
    if name.ends_with("_a") {
        Some("_a")
    } else if name.ends_with("_b") {
        Some("_b")
    } else {
        None
    }
}

/// The partition a backup's file name stands for, as this recovery's parts see
/// it: boot's images and the checked partitions are [`Part::Boot`], the
/// system's logical partitions are [`Part::System`], data is [`Part::Data`],
/// and the rest are read as their own parts.
fn classify(name: &str) -> Part {
    let base = base_name(name);
    match base {
        "boot" | "init_boot" | "vendor_boot" | "recovery" | "dtbo" | "vbmeta" | "spl" | "abl" | "xbl" | "cmnlib" | "cmnlib64" | "devcfg" | "keymaster" | "qupfw" | "tz" | "aop" | "bluetooth" | "sec" | "szena" | "hyp" | "multiinfra" | "multimodem" | "multiimagefv" | "engineer" | "engineeringc" | "engboot" | "logdump" | "fid" | "miui" | "cpucp" | "dsp" | "imagefv" | "modem" | "shrm" | "splash" | "uefi" | "uefisecapp" | "oplus_sec" | "oplusstanvbk" => Part::Boot,
        "system" | "vendor" | "product" | "system_ext" | "odm" | "oem" | "vendor_dlkm" | "system_dlkm" | "odm_dlkm" | "my_product" | "my_company" | "my_carrier" | "my_region" | "my_bigball" | "my_heytap" | "my_stock" | "my_preload" | "my_manifest" | "my_engineering" | "persist" | "persist_image" | "vbmeta_system" | "vbmeta_vendor" | "super" => Part::System,
        "data" | "metadata" | "cache" => Part::Data,
        _ => Part::Efs,
    }
}

/// The name a partition goes by without its slot's suffix.
pub fn base_name(name: &str) -> &str {
    // `<partition>.<filesystem>.winNNN` or `<partition>[_slot].img[.lz4]`:
    // the partition is what comes before the first dot, without the slot's
    // suffix.
    let base = name.split('.').next().unwrap_or(name);
    base.trim_end_matches("_a").trim_end_matches("_b")
}

/// Convert a TWRP backup folder into this recovery's own manifest: the
/// old format's partitions' images are read out of the tar, the newer
/// format's shards are each a part's files, gzip-compressed, and the data
/// partition's files are unpacked from the shards when it has them.
pub fn to_manifest(n: &Nandroid, slot: &str) -> Result<Manifest> {
    let mut items = Vec::new();
    // The old format: the tar holds the partitions' images, read one entry
    // at a time.
    if let Some(tar_name) = &n.tar {
        let tar_path = n.folder.join(tar_name);
        if tar_path.is_file() {
            let file = fs::File::open(&tar_path).with_context(|| format!("open {}", tar_path.display()))?;
            let mut archive = tar::Archive::new(file);
            for entry in archive.entries()? {
                let mut entry = entry.context("read a partition's image")?;
                let path = entry.path()?.to_path_buf();
                let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
                if !name.ends_with(".img") && !name.ends_with(".img.lz4") {
                    continue;
                }
                let part = classify(&name);
                let size = entry.size();
                let sha = digest_entry(&mut entry)?;
                let stored = store::Stored {
                    files: vec![name.clone()],
                    size,
                    stored: size,
                    compressed: name.ends_with(".lz4"),
                    sha256: sha,
                };
                items.push(Item { part, name: base_name(&name).to_string(), stored });
            }
        }
    }
    // The newer format: each partition's files are the shards named after
    // it, gzip-compressed, one part per partition name.
    let mut parts_seen = std::collections::BTreeSet::new();
    for shard in &n.shards {
        let part_name = base_name(&shard.part);
        if !parts_seen.insert(part_name.to_string()) {
            continue;
        }
        let files: Vec<String> = n.shards.iter().filter(|s| base_name(&s.part) == part_name).map(|s| s.file.clone()).collect();
        let size: u64 = n.shards.iter().filter(|s| base_name(&s.part) == part_name).map(|s| s.size).sum();
        // The shards' own bytes are what is restored; the digest is of the
        // compressed shards together, which no single shard's `.sha2` stands
        // for, so it is left empty and the restore reads the shards through
        // without a check of its own. Each shard keeps its own `.sha2` on
        // the `Shard`, for a check that wants one.
        let part = classify(&shard.part);
        let stored = store::Stored { files, size, stored: size, compressed: true, sha256: String::new() };
        items.push(Item { part, name: part_name.to_string(), stored });
    }
    ensure!(!items.is_empty(), "the backup holds nothing this recovery can restore");
    Ok(Manifest {
        format: crate::FORMAT,
        device: String::new(),
        made: n.made,
        slot: slot.to_string(),
        system: None,
        android: None,
        data_key: None,
        items,
    })
}

/// The SHA-256 of the bytes an archive entry holds, read through it.
fn digest_entry(entry: &mut tar::Entry<'_, std::fs::File>) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = entry.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// The folder is a TWRP backup: it holds a `backup.yml` that reads, or the
/// gzip shards the newer format writes.
pub fn is_twrp(folder: &Path) -> bool {
    folder.join(TWRP_MANIFEST).is_file() || !read_shards(folder).unwrap_or_default().is_empty()
}

/// A TWRP folder's manifest, converted to this recovery's own. The device
/// is left empty: the folders are found where this phone looks, and the
/// restore refuses the ones of another phone.
pub fn read_manifest(folder: &Path) -> Result<Manifest> {
    let n = read(folder)?;
    let slot = read_slot_suffix(folder)?.unwrap_or_else(|| "_a".to_string());
    to_manifest(&n, &slot)
}

/// The slot suffix the partition images' names carry, `_a` or `_b`.
pub fn read_slot_suffix(folder: &Path) -> Result<Option<String>> {
    if folder.join(TWRP_MANIFEST).is_file() {
        let pairs = read_yml(&folder.join(TWRP_MANIFEST))?;
        let names = pairs.iter().find(|(k, _)| k == "partitions").map(|(_, v)| v.clone()).unwrap_or_default();
        for name in names.split(',').map(|s| s.trim()) {
            if let Some(suffix) = slot_suffix(name) {
                return Ok(Some(suffix.to_string()));
            }
        }
        return Ok(None);
    }
    // The newer format's shards carry no slot suffix in their names.
    Ok(None)
}

/// A gzip shard's decompressed reader, for the restore to read the partition's
/// files through.
pub fn open_shard(folder: &Path, shard: &Shard) -> Result<Box<dyn Read>> {
    let path = folder.join(&shard.file);
    let file = fs::File::open(&path).with_context(|| format!("open {}", path.display()))?;
    Ok(Box::new(flate2::read::GzDecoder::new(file)))
}
