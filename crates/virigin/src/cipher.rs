//! Password encryption for backup files: each file is cut into blocks, and
//! every block is sealed with AES-256-GCM under a key the password and a
//! random salt stretch through PBKDF2. A file starts with the format's own
//! mark, so a restore can tell an encrypted file from a plain one.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use anyhow::{Context, Result, ensure};
use ring::pbkdf2;
use std::fs;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

/// The mark an encrypted file starts with, and the salt that stretches the
/// password: a fresh salt per file, so two backups of the same part under
/// the same password still read differently.
const MAGIC: &[u8; 8] = b"VIRENC01";
const SALT_BYTES: usize = 16;
/// How many times the password and salt are hashed into the key: enough
/// that a short password is not a free guess, small enough that the phone
/// stretches it in well under a second.
const ITERATIONS: core::num::NonZeroU32 = match core::num::NonZeroU32::new(100_000) {
    Some(v) => v,
    None => unreachable!(),
};
/// The bytes of one sealed block. Each block carries its own counter as
/// the second half of its nonce, so blocks may be sealed in any order.
const CHUNK: usize = 64 * 1024;

/// Stretches `password` and `salt` into the 32-byte key the blocks are
/// sealed under.
fn stretch(password: &str, salt: &[u8]) -> [u8; 32] {
    let mut key = [0u8; 32];
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, ITERATIONS, salt, password.as_bytes(), &mut key);
    key
}

/// The nonce of the block at `index`: a zero prefix and the index wide, so
/// no two blocks of a file share one.
fn nonce(index: u64) -> [u8; 12] {
    let mut n = [0u8; 12];
    n[4..12].copy_from_slice(&index.to_be_bytes());
    n
}

/// Whether the file starts with the mark of an encrypted one.
pub fn is_encrypted(path: &Path) -> bool {
    File::open(path)
        .and_then(|mut f| {
            let mut magic = [0u8; 8];
            f.read_exact(&mut magic)?;
            Ok(magic == *MAGIC)
        })
        .unwrap_or(false)
}

/// Reads the file at `src` whole, seals it under `password` block by block,
/// and writes the result to `dst`.
pub fn encrypt_file(src: &Path, dst: &Path, password: &str) -> Result<()> {
    let mut plain = File::open(src).with_context(|| format!("open {}", src.display()))?;
    let mut salt = [0u8; SALT_BYTES];
    File::open("/dev/urandom")?.read_exact(&mut salt).context("read /dev/urandom")?;
    let key = stretch(password, &salt);
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key));
    let mut out = File::create(dst).with_context(|| format!("create {}", dst.display()))?;
    out.write_all(MAGIC)?;
    out.write_all(&salt)?;
    let mut index: u64 = 0;
    loop {
        let mut chunk = vec![0u8; CHUNK];
        let read = plain.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        chunk.truncate(read);
        let sealed = cipher.encrypt(Nonce::from_slice(&nonce(index)), chunk.as_slice()).map_err(|_| anyhow::anyhow!("seal the block"))?;
        out.write_all(&(sealed.len() as u64).to_be_bytes())?;
        out.write_all(&sealed)?;
        index += 1;
    }
    out.sync_all()?;
    Ok(())
}

/// Reads the encrypted file at `src` back under `password` and writes the
/// plain words to `dst`.
pub fn decrypt_file(src: &Path, dst: &Path, password: &str) -> Result<()> {
    let mut sealed = File::open(src).with_context(|| format!("open {}", src.display()))?;
    let mut head = [0u8; 8 + SALT_BYTES];
    sealed.read_exact(&mut head)?;
    ensure_magic(&head)?;
    let key = stretch(password, &head[8..]);
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key));
    let mut out = File::create(dst).with_context(|| format!("create {}", dst.display()))?;
    let mut index: u64 = 0;
    loop {
        let mut size = [0u8; 8];
        if sealed.read_exact(&mut size).is_err() {
            break;
        }
        let mut block = vec![0u8; u64::from_be_bytes(size) as usize];
        sealed.read_exact(&mut block).context("read the sealed block")?;
        let plain = cipher
            .decrypt(Nonce::from_slice(&nonce(index)), block.as_slice())
            .map_err(|_| anyhow::anyhow!("the password does not open the block"))?;
        out.write_all(&plain)?;
        index += 1;
    }
    out.sync_all()?;
    Ok(())
}

/// Whether the mark at the head of `head` is the encrypted file's own.
fn ensure_magic(head: &[u8]) -> Result<()> {
    ensure!(
        &head[..8] == MAGIC,
        "the file is not an encrypted backup, or the mark does not read"
    );
    Ok(())
}

/// Seals every file of the backup's `folder` under `password`, in place:
/// each file becomes `<its name>.enc`, and the plain file goes away.
pub fn encrypt_backup(folder: &Path, password: &str) -> Result<()> {
    for entry in std::fs::read_dir(folder).with_context(|| format!("read {}", folder.display()))? {
        let entry = entry.with_context(|| format!("read {}", folder.display()))?;
        let path = entry.path();
        if path.is_dir() || path.extension().map(|e| e == "enc").unwrap_or(false) {
            continue;
        }
        let to = path.with_extension(format!(
            "{}.enc",
            path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default()
        ));
        encrypt_file(&path, &to, password).with_context(|| format!("seal {}", path.display()))?;
        fs::remove_file(&path).with_context(|| format!("take away {}", path.display()))?;
    }
    Ok(())
}

/// Opens every `.enc` file of the backup's `folder` under `password`,
/// writing the plain files back under their own names.
pub fn decrypt_backup(folder: &Path, password: &str) -> Result<()> {
    for entry in std::fs::read_dir(folder).with_context(|| format!("read {}", folder.display()))? {
        let entry = entry.with_context(|| format!("read {}", folder.display()))?;
        let path = entry.path();
        if path.extension().map(|e| e == "enc").unwrap_or(false) {
            let to = path.with_extension("");
            decrypt_file(&path, &to, password).with_context(|| format!("open {}", path.display()))?;
            fs::remove_file(&path).with_context(|| format!("take away {}", path.display()))?;
        }
    }
    Ok(())
}
