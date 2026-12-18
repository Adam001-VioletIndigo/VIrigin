//! The ways a user's blob can be opened on a phone whose storage keys are
//! not sealed, worked out here rather than through the key service: the key the
//! storage layer kept beside its blobs, the hashes Android takes outside the
//! secure world, and the credos a blob may have been closed with.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use anyhow::{Context, Result};
use sha2::{Digest, Sha512};
use std::path::Path;

const PREFIX_BYTES: usize = 128;
const NONCE_BYTES: usize = 12;
const TAG_BYTES: usize = 16;
const KEY_BYTES: usize = 32;
/// The V1 layout stretches a credential to a fixed 32 bytes.
const STRETCHED_BYTES: usize = 32;
const SECDISCARDABLE_PREFIX: &[u8] = b"Android secdiscardable SHA512";
const KEYGEN_PREFIX: &[u8] = b"Android key wrapping key generation SHA512";

fn read(dir: &Path, name: &str) -> Result<Vec<u8>> {
    let path = dir.join(name);
    std::fs::read(&path).with_context(|| format!("read {}", path.display()))
}

/// SHA-512 of the parts behind a name padded out to one block.
pub fn personalized(name: &[u8], parts: &[&[u8]]) -> Vec<u8> {
    let mut padded = name.to_vec();
    padded.resize(PREFIX_BYTES, 0);
    let mut h = Sha512::new();
    h.update(&padded);
    for part in parts {
        h.update(part);
    }
    h.finalize().to_vec()
}

/// The stretcher's answer for a credential, cut to what the V1 layout keeps.
pub fn stretched(credential: &[u8]) -> Vec<u8> {
    let mut out = personalized(b"Android lock credential", &[credential]);
    out.truncate(STRETCHED_BYTES);
    out
}

/// The key the storage layer kept its blobs under, unwrapped out in the open
/// from what lies beside it: an AES-GCM decryption keyed by the hash of what
/// the key is bound to.
pub fn device_key(device_dir: &Path) -> Result<Vec<u8>> {
    let blob = read(device_dir, "keymaster_key_blob")?;
    let secdiscardable = read(device_dir, "secdiscardable")?;
    let encrypted = read(device_dir, "encrypted_key")?;
    println!(
        "the device key: {} byte(s) of seal, {} byte(s) of what it is bound to, {} byte(s) wrapped",
        blob.len(),
        secdiscardable.len(),
        encrypted.len()
    );
    let app_id = personalized(SECDISCARDABLE_PREFIX, &[&secdiscardable]);
    let opened = unwrap_with(&blob, &app_id, &encrypted)?;
    println!("the device key in the open: {} byte(s) {}", opened.len(), crate::hex(&opened));
    Ok(opened)
}

/// Undo the layer the secure world holds on `sealed`, given the key that does
/// it. Both the bare key and the doubly bound form are tried, since which one a
/// phone keeps depends on whether its keys are sealed.
pub fn unwrap_with(key_blob: &[u8], app_id: &[u8], sealed: &[u8]) -> Result<Vec<u8>> {
    if sealed.len() < NONCE_BYTES + TAG_BYTES {
        anyhow::bail!("what is to be unwrapped is {} bytes, too few", sealed.len());
    }
    let (nonce, body) = sealed.split_at(NONCE_BYTES);
    let mut bare = key_blob.to_vec();
    bare.truncate(KEY_BYTES);
    let mut bound = personalized(KEYGEN_PREFIX, &[app_id, &bare]);
    bound.truncate(KEY_BYTES);
    for (what, key) in [("bare", bare), ("bound", bound)] {
        let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key));
        match cipher.decrypt(Nonce::from_slice(nonce), body) {
            Ok(out) => {
                println!("it came apart with the {what} key");
                return Ok(out);
            }
            Err(_) => println!("the {what} key did not open it"),
        }
    }
    anyhow::bail!("neither the bare key nor the bound one opened it")
}

/// Where the layers of a blob may start, outermost in: as many header bytes as
/// the layout puts in front of what the secure world sealed.
pub fn layers(sealed: &[u8], key: &[u8]) -> Vec<(usize, Vec<u8>)> {
    let mut out = Vec::new();
    println!(
        "the blob starts {:#04x} {:#04x}; {} byte(s)",
        sealed.first().copied().unwrap_or(0),
        sealed.get(1).copied().unwrap_or(0),
        sealed.len()
    );
    for start in 0..4usize {
        let Some(inner) = sealed.get(start..) else { continue };
        if inner.len() < NONCE_BYTES + TAG_BYTES {
            continue;
        }
        match unwrap_with(key, &[], inner) {
            Ok(opened) => out.push((start, opened)),
            Err(_) => println!("  with {start} header byte(s) it stays closed"),
        }
    }
    out
}
/// Undo the layer the secure world holds on a blob when that layer is the
/// very cipher the key service would have run: :code:`Android key wrapping key
/// generation SHA512` of the application id and the device key, cut to 32
/// bytes, and AES-GCM over the bytes past the nonce.
pub fn unwrap_bound(device_key: &[u8], app_id: &[u8], sealed: &[u8]) -> Result<Vec<u8>> {
    if sealed.len() < NONCE_BYTES + TAG_BYTES {
        anyhow::bail!("what is to be unwrapped is {} bytes, too few", sealed.len());
    }
    let (nonce, body) = sealed.split_at(NONCE_BYTES);
    for (what, extra) in [("the id as it stands", app_id.to_vec()), ("the id and an empty secret", [app_id, &[][..]].concat())] {
        let mut key = personalized(KEYGEN_PREFIX, &[&extra, device_key]);
        key.truncate(KEY_BYTES);
        let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key));
        match cipher.decrypt(Nonce::from_slice(nonce), body) {
            Ok(out) => {
                println!("it came apart with {what}");
                return Ok(out);
            }
            Err(_) => println!("{what} did not open it"),
        }
    }
    anyhow::bail!("the blob is not wrapped under this device key")
}

/// The device key as the closer of blobs outside the secure world: every way the
/// binding between it and a blob may have been folded, since an Android that
/// keeps its keys unsealed may still hash them the way it says it does.
pub fn in_the_open(device_dir: &Path) -> Result<Vec<u8>> {
    let blob = read(device_dir, "keymaster_key_blob")?;
    let secdiscardable = read(device_dir, "secdiscardable")?;
    let encrypted = read(device_dir, "encrypted_key")?;
    let hash = personalized(SECDISCARDABLE_PREFIX, &[&secdiscardable]);
    println!("the storage layer: {} byte(s) of seal, {} byte(s) wrapped", blob.len(), encrypted.len());
    if encrypted.len() < NONCE_BYTES + TAG_BYTES {
        anyhow::bail!("the storage layer key is too short to be wrapped");
    }
    let (nonce, body) = encrypted.split_at(NONCE_BYTES);
    let forms: Vec<(&str, Vec<u8>)> = vec![
        ("the hash alone", hash.clone()),
        ("the hash and the seal", [&hash[..], &blob[..]].concat()),
        ("the key generation hash of hash and seal", personalized(KEYGEN_PREFIX, &[&hash, &blob])),
        ("the key generation hash of seal and hash", personalized(KEYGEN_PREFIX, &[&blob, &hash])),
        ("the seal alone", blob.clone()),
    ];
    for (what, form) in forms {
        let mut key = form.clone();
        key.truncate(KEY_BYTES);
        let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key));
        match cipher.decrypt(Nonce::from_slice(nonce), body) {
            Ok(out) => {
                println!("the storage layer key came apart with {what}: {} byte(s) {}", out.len(), crate::hex(&out));
                return Ok(out);
            }
            Err(_) => println!("{what} did not open the storage layer key"),
        }
    }
    anyhow::bail!("the storage layer key is not wrapped in the open")
}
/// The same order the file layer uses on a key it keeps for a user: the key
/// generation hash of what the key is bound to and the secret behind it.
pub fn unwrap_with_secret(secret: &[u8], app_id: &[u8], nonce: &[u8], body: &[u8]) -> Result<Vec<u8>> {
    let mut bound = app_id.to_vec();
    bound.extend_from_slice(secret);
    let mut key = personalized(KEYGEN_PREFIX, &[&bound]);
    key.truncate(KEY_BYTES);
    for (what, form) in [("the file layer's own", key), ("the secret cut down", secret.iter().copied().chain(std::iter::repeat(0)).take(KEY_BYTES).collect())] {
        let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&form));
        match cipher.decrypt(Nonce::from_slice(nonce), body) {
            Ok(out) => {
                println!("the file key came apart with {what}");
                return Ok(out);
            }
            Err(_) => {}
        }
    }
    anyhow::bail!("the file key is not wrapped by this secret")
}