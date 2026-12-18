//! A one-off probe for the older key service: it asks the phone's own
//! keymaster what the settings of a key are and tries to open a GCM
//! decryption with it, printing what the service answers for each set of
//! settings tried. Nothing here is part of Skyward; it exists so a failing
//! decryption can be chased without flashing a phone every time.

mod in_the_open;

use anyhow::{bail, Context, Result};
use skyward_binder::driver::{Binder, Handle};
use skyward_binder::hidl::{self, Answer, Message};
use skyward_crypto::keystore2::key_blob;
use skyward_crypto::keymint::KeyMint;
use skyward_crypto::user;
use std::path::Path;

const SYNTHETIC: &[u8] = b"synthetic_password_";
/// Where an entry keeps its blob, and where the bytes past the shell of it
/// may begin.
const KEPT_AT: usize = 32;
const STARTS_AT: &[usize] = &[0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 16, 24, 28, 32, 33, 34, 36, 40];

const IFACE_40: &str = "android.hardware.keymaster@4.0::IKeymasterDevice";
const IFACE_41: &str = "android.hardware.keymaster@4.1::IKeymasterDevice";

const GENERATE_KEY: u32 = 6;
const GET_CHARACTERISTICS: u32 = 9;
const BEGIN: u32 = 16;
const UPDATE: u32 = 17;
const FINISH: u32 = 18;
const ABORT: u32 = 19;
const SM_UPGRADE: u32 = 12;
const DELETE_KEY: u32 = 13;

/// The top bits of a setting's tag say what kind of value it carries.
const KIND_ENUM: u32 = 1 << 28;
const KIND_ENUM_REP: u32 = 2 << 28;
const KIND_UINT: u32 = 3 << 28;
const KIND_BOOL: u32 = 7 << 28;
const KIND_BYTES: u32 = 9 << 28;

const TAG_PURPOSE: u32 = KIND_ENUM_REP | 1;
const TAG_ALGORITHM: u32 = KIND_ENUM | 2;
const TAG_KEY_SIZE: u32 = KIND_UINT | 3;
const TAG_BLOCK_MODE: u32 = KIND_ENUM_REP | 4;
const TAG_PADDING: u32 = KIND_ENUM_REP | 6;
const TAG_MIN_MAC_LENGTH: u32 = KIND_UINT | 8;
const TAG_APPLICATION_ID: u32 = KIND_BYTES | 601;
const TAG_NONCE: u32 = KIND_BYTES | 1001;
const TAG_MAC_LENGTH: u32 = KIND_UINT | 1003;

const ARM_PURPOSE: u32 = 8;

const PURPOSE_DECRYPT: u32 = 1;
const ALGORITHM_AES: u32 = 32;
const BLOCK_MODE_GCM: u32 = 32;
const PADDING_NONE: u32 = 1;

/// A key parameter as the older layout holds one: 32 bytes of tag, arm, value
/// and the pair naming the bytes that ride beside it.
const SETTING_BYTES: usize = 32;
const SETTING_BYTES_AT: usize = 16;
const TOKEN_BYTES: usize = 56;

#[derive(Clone)]
struct Setting {
    tag: u32,
    arm: u32,
    value: u64,
    blob: Vec<u8>,
}

impl Setting {
    fn scalar(tag: u32, arm: u32, value: u32) -> Setting {
        Setting { tag, arm, value: value as u64, blob: Vec::new() }
    }

    fn bytes(tag: u32, value: &[u8]) -> Setting {
        Setting { tag, arm: 0, value: 0, blob: value.to_vec() }
    }
}

fn write_settings(call: &mut Message, settings: &[Setting]) {
    let mut carried = Vec::with_capacity(settings.len());
    for s in settings {
        carried.push(call.hold(&s.blob));
    }
    let mut records = vec![0u8; settings.len() * SETTING_BYTES];
    for (i, s) in settings.iter().enumerate() {
        let at = i * SETTING_BYTES;
        records[at..at + 4].copy_from_slice(&s.tag.to_le_bytes());
        records[at + 4..at + 8].copy_from_slice(&s.arm.to_le_bytes());
        records[at + 8..at + SETTING_BYTES_AT].copy_from_slice(&s.value.to_le_bytes());
        records[at + SETTING_BYTES_AT..at + SETTING_BYTES_AT + 8].copy_from_slice(&carried[i].to_le_bytes());
        records[at + SETTING_BYTES_AT + 8..at + SETTING_BYTES].copy_from_slice(&(s.blob.len() as u64).to_le_bytes());
    }
    let run = call.raw(&records, settings.len(), settings.len() * SETTING_BYTES);
    for (i, s) in settings.iter().enumerate() {
        call.inside(run, i * SETTING_BYTES + SETTING_BYTES_AT, carried[i], s.blob.len());
    }
}

/// A token saying nothing: every value zero and no seal, which is what the
/// older key service takes for a call that needs none.
/// The settings of a GCM decryption for a storage-key secret: the algorithm,
/// the block mode, no padding and a mac of the whole of the tag. The nonce and
/// the application id, if there is one, are added by the caller.
fn secret_settings(arm_mac: u32, mac_bits: u32, app_id: Option<&[u8]>) -> Vec<Setting> {
    let mut settings = vec![
        Setting::scalar(TAG_ALGORITHM, 1, 32),
        Setting::scalar(TAG_BLOCK_MODE, 1, 32),
        Setting::scalar(TAG_PADDING, 1, 1),
        Setting::scalar(TAG_MAC_LENGTH, arm_mac, mac_bits),
    ];
    if let Some(id) = app_id {
        settings.insert(0, Setting::bytes(TAG_APPLICATION_ID, id));
    }
    settings
}

fn at_offset(blob: &[u8], start: usize) -> Vec<u8> {
    blob.get(start..).unwrap_or(&[]).to_vec()
}

fn write_empty_token(call: &mut Message) {
    let at = call.hold(&[0u8; TOKEN_BYTES]);
    let token = call.object(at, TOKEN_BYTES);
    call.inside(token, 40, 0, 0);
}

/// A verification token names two sets of bytes, so it carries two children.
fn write_empty_verification_token(call: &mut Message) {
    let at = call.hold(&[0u8; TOKEN_BYTES]);
    let token = call.object(at, TOKEN_BYTES);
    call.inside(token, 16, 0, 0);
    call.inside(token, 40, 0, 0);
}

/// Walk the addresses a reply holds from a known start and show where each one
/// points, how many bytes it names and what the first bytes are, so the shape
/// of a reply can be read on the phone itself.
fn dump_reply(raw: &[u8], start: usize, label: &str) {
    let base = raw.as_ptr() as u64;
    println!("  {label}: {} bytes at {base:#x}", raw.len());
    let mut at = start;
    let mut index = 0usize;
    while at + 40 <= raw.len() {
        let object = &raw[at..at + 40];
        let kind = u32::from_le_bytes(object[0..4].try_into().expect("four"));
        let flags = u32::from_le_bytes(object[4..8].try_into().expect("four"));
        let buffer = u64::from_le_bytes(object[8..16].try_into().expect("eight"));
        let length = u64::from_le_bytes(object[16..24].try_into().expect("eight"));
        let parent = u64::from_le_bytes(object[24..32].try_into().expect("eight"));
        let offset = u64::from_le_bytes(object[32..40].try_into().expect("eight"));
        let shown = if kind == 0x70742a85 && buffer != 0 && length > 0 && length <= 512 {
            // The driver copied these bytes into this program's own room, so
            // they can be read where they lie.
            unsafe { hex(::core::slice::from_raw_parts(buffer as *const u8, length as usize)) }
        } else {
            String::new()
        };
        println!("    #{index} at {at} len={length} flags={flags} parent={parent} offset={offset} where={:#x} {shown}", buffer.wrapping_sub(base));
        at += 40;
        index += 1;
    }
}

/// Show the objects a call carries and where each one points, so a call the
/// driver refuses can be put beside one it takes.
fn show(call: &Message, what: &str) {
    use skyward_binder::parcel::Payload;
    let values = call.values();
    let base = values.as_ptr() as u64;
    println!("{what}: {} byte(s), {} object(s), {} to be pointed at", values.len(), call.addresses().len(), call.pointed());
    for (index, at) in call.addresses().iter().enumerate() {
        let at = *at as usize;
        if at + 40 > values.len() {
            println!("    #{index} at {at} past the end");
            continue;
        }
        let object = &values[at..at + 40];
        let flags = u32::from_le_bytes(object[4..8].try_into().expect("four"));
        let buffer = u64::from_le_bytes(object[8..16].try_into().expect("eight"));
        let length = u64::from_le_bytes(object[16..24].try_into().expect("eight"));
        let parent = u64::from_le_bytes(object[24..32].try_into().expect("eight"));
        let offset = u64::from_le_bytes(object[32..40].try_into().expect("eight"));
        println!(
            "    #{index} at {at} flags={flags} len={length} parent={parent} offset={offset} where={:#x}",
            buffer.wrapping_sub(base)
        );
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(text: &str) -> Result<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        bail!("{text} is not an even number of hex digits");
    }
    (0..text.len() / 2).map(|i| u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).with_context(|| format!("read {text} as hex"))).collect()
}

/// Read the settings a reply names, printing each one.
/// What a set of settings says a key is, as a short line.
fn stuffed(read: &mut Answer) -> Result<String> {
    let (pair_at, _) = read.run()?;
    let counted = if pair_at == 0 { 0 } else { u64::from_le_bytes(Answer::bytes_of(pair_at, 16)[8..16].try_into().expect("eight bytes")) };
    let (array_at, array_len) = read.run()?;
    let records = Answer::bytes_of(array_at, array_len);
    let count = if counted > 0 { counted / SETTING_BYTES as u64 } else { array_len as u64 / SETTING_BYTES as u64 };
    let mut said = Vec::new();
    for i in 0..count as usize {
        let at = i * SETTING_BYTES;
        if at + SETTING_BYTES > records.len() {
            break;
        }
        let record = &records[at..at + SETTING_BYTES];
        let tag = u32::from_le_bytes(record[0..4].try_into().expect("four bytes"));
        let value = u64::from_le_bytes(record[8..16].try_into().expect("eight bytes"));
        said.push(format!("{tag:#x}={value}"));
    }
    for _ in 0..count {
        read.skip()?;
    }
    Ok(said.join(" "))
}

fn read_settings(read: &mut Answer, what: &str) -> Result<()> {
    let (pair_at, _) = read.run()?;
    let counted = if pair_at == 0 { 0 } else { u64::from_le_bytes(Answer::bytes_of(pair_at, 16)[8..16].try_into().expect("eight bytes")) };
    let (array_at, array_len) = read.run()?;
    let records = Answer::bytes_of(array_at, array_len);
    let count = if counted > 0 { counted / SETTING_BYTES as u64 } else { array_len as u64 / SETTING_BYTES as u64 };
    println!("  {what}: {count} setting(s), {array_len} bytes");
    for i in 0..count as usize {
        let at = i * SETTING_BYTES;
        if at + SETTING_BYTES > records.len() {
            break;
        }
        let record = &records[at..at + SETTING_BYTES];
        let tag = u32::from_le_bytes(record[0..4].try_into().expect("four bytes"));
        let arm = u32::from_le_bytes(record[4..8].try_into().expect("four bytes"));
        let value = u64::from_le_bytes(record[8..16].try_into().expect("eight bytes"));
        let blob_at = u64::from_le_bytes(record[16..24].try_into().expect("eight bytes"));
        let blob_len = u64::from_le_bytes(record[24..32].try_into().expect("eight bytes"));
        let shown = if blob_len > 0 && blob_len <= 64 { hex(Answer::bytes_of(blob_at, blob_len)) } else { String::new() };
        println!("    tag={tag:#010x} arm={arm} value={value} bytes={blob_len} {shown}");
    }
    for _ in 0..count {
        read.skip()?;
    }
    Ok(())
}

fn characteristics(device: &Handle, iface: &str, blob: &[u8]) -> Result<()> {
    let mut call = Message::call(iface);
    call.bytes(blob);
    call.bytes(&[]);
    call.bytes(&[]);
    let reply = device.transact(GET_CHARACTERISTICS, &call).context("ask for the settings of the key")?;
    let raw = reply.bytes();
    let _ = std::fs::write("/data/local/tmp/chars_reply.bin", raw);
    println!("reply: {} bytes {}", raw.len(), hex(&raw[..raw.len().min(96)]));
    let mut read = Answer::new(raw);
    read.status().context("the service answered the question")?;
    let code = read.i32().context("read what the service made of the key")?;
    println!("error code {code}");
    if code == 0 {
        read_settings(&mut read, "software")?;
        read_settings(&mut read, "tee")?;
    }
    Ok(())
}

fn begin_with(device: &Handle, iface: &str, blob: &[u8], settings: &[Setting], what: &str) -> Result<Option<u64>> {
    begin_purpose(device, iface, blob, PURPOSE_DECRYPT, settings, what)
}

fn begin_purpose(device: &Handle, iface: &str, blob: &[u8], purpose: u32, settings: &[Setting], what: &str) -> Result<Option<u64>> {
    let mut call = Message::call(iface);
    call.u32(purpose);
    call.bytes(blob);
    write_settings(&mut call, settings);
    write_empty_token(&mut call);
    let reply = device.transact(BEGIN, &call).with_context(|| format!("open a decryption {what}"))?;
    let raw = reply.bytes();
    let mut read = Answer::new(raw);
    read.status().with_context(|| format!("the service took the call {what}"))?;
    let code = read.i32().with_context(|| format!("read the answer {what}"))?;
    if code != 0 {
        println!("{what}: error code {code}");
        return Ok(None);
    }
    println!("{what}: accepted");
    read_settings(&mut read, "out")?;
    let operation = read.u64().with_context(|| format!("read the operation {what}"))?;
    println!("{what}: operation {operation}");
    Ok(Some(operation))
}

/// Ask the service what it makes of a name: the settings it hands back are
/// the ones the key was made with, or a code says it does not know the name.
fn known(device: &Handle, iface: &str, name: &[u8]) -> Result<()> {
    let mut call = Message::call(iface);
    call.bytes(name);
    call.bytes(&[]);
    call.bytes(&[]);
    let reply = device.transact(GET_CHARACTERISTICS, &call).context("ask the service what it makes of a name")?;
    let raw = reply.bytes();
    let mut read = Answer::new(raw);
    read.status().context("the service took the question")?;
    let code = read.i32().context("read the answer")?;
    println!("{}: code {code}", String::from_utf8_lossy(name));
    if code == 0 {
        println!("   settings: {}", stuffed(&mut read).unwrap_or_else(|e| format!("{e:#}")));
    }
    Ok(())
}

fn begin_variants(device: &Handle, iface: &str, blob: &[u8], nonce: &[u8]) -> Result<()> {
    let purpose = || Setting::scalar(TAG_PURPOSE, ARM_PURPOSE, PURPOSE_DECRYPT);
    let nonce_setting = || Setting::bytes(TAG_NONCE, nonce);
    let mode = || Setting::scalar(TAG_BLOCK_MODE, 2, BLOCK_MODE_GCM);
    let padding = || Setting::scalar(TAG_PADDING, 13, PADDING_NONE);
    let min_mac = || Setting::scalar(TAG_MIN_MAC_LENGTH, 13, 96);
    let mac_length = || Setting::scalar(TAG_MAC_LENGTH, 13, 96);
    let algorithm = || Setting::scalar(TAG_ALGORITHM, 1, ALGORITHM_AES);
    let key_size = || Setting::scalar(TAG_KEY_SIZE, 13, 256);

    let sets: Vec<(&str, Vec<Setting>)> = vec![
        ("purpose+nonce", vec![purpose(), nonce_setting()]),
        ("purpose only", vec![purpose()]),
        ("nonce only", vec![nonce_setting()]),
        ("purpose+nonce+mode", vec![purpose(), nonce_setting(), mode()]),
        ("purpose+nonce+mode+padding", vec![purpose(), nonce_setting(), mode(), padding()]),
        ("purpose+nonce+mode+padding+minmac", vec![purpose(), nonce_setting(), mode(), padding(), min_mac()]),
        ("purpose+nonce+mode+padding+maclen", vec![purpose(), nonce_setting(), mode(), padding(), mac_length()]),
        (
            "purpose+nonce+mode+padding+minmac+alg+size",
            vec![purpose(), nonce_setting(), mode(), padding(), min_mac(), algorithm(), key_size()],
        ),
        ("purpose+nonce+maclen128", vec![purpose(), nonce_setting(), Setting::scalar(TAG_MAC_LENGTH, 13, 128)]),
    ];

    let mut opened = None;
    for (what, settings) in &sets {
        match begin_with(device, iface, blob, settings, what) {
            Ok(Some(operation)) => {
                println!("  -> {what} works");
                opened = Some(operation);
                break;
            }
            Ok(None) => {}
            Err(e) => println!("{what}: {e:#}"),
        }
    }

    if let Some(operation) = opened {
        let input = vec![0u8; 16];
        for (code, what) in [(UPDATE, "feed"), (FINISH, "close")] {
            let mut call = Message::call(iface);
            call.u64(operation);
            write_settings(&mut call, &[]);
            call.bytes(if code == UPDATE { &input } else { &[] });
            if code == FINISH {
                call.bytes(&[]);
            }
            write_empty_token(&mut call);
            write_empty_verification_token(&mut call);
            match device.transact(code, &call) {
                Ok(reply) => {
                    let raw = reply.bytes();
                    let mut read = Answer::new(raw);
                    match read.status() {
                        Ok(()) => {
                            let result = read.i32();
                            println!("{what}: code {result:?}");
                        }
                        Err(e) => println!("{what}: {e:#}"),
                    }
                }
                Err(e) => println!("{what}: {e:#}"),
            }
        }
        let mut call = Message::call(iface);
        call.u64(operation);
        let _ = device.transact(ABORT, &call);
    }
    Ok(())
}

/// Make a fresh key with the given settings and print the blob the service
/// hands back, then ask that service what the settings of that blob are. If the
/// fresh blob cannot be read back either, the fault lies in how this program
/// asks rather than in the blobs made by the system.
fn generate(device: &Handle, iface: &str, settings: &[Setting]) -> Result<Option<Vec<u8>>> {
    let mut call = Message::call(iface);
    write_settings(&mut call, settings);
    let reply = device.transact(GENERATE_KEY, &call).context("ask the service for a new key")?;
    let raw = reply.bytes();
    let mut read = Answer::new(raw);
    read.status().context("the service took the call to make a key")?;
    let code = read.i32().context("read the answer")?;
    println!("make a key: error code {code}");
    let (desc_at, _) = read.run().context("read the new key")?;
    let counted = if desc_at == 0 { 0 } else { u64::from_le_bytes(Answer::bytes_of(desc_at, 16)[8..16].try_into().expect("eight bytes")) };
    let (blob_at, blob_len) = read.run().context("read the new key")?;
    let blob = Answer::bytes_of(blob_at, blob_len).to_vec();
    println!(
        "make a key: {blob_len} byte(s) (the pair says {counted}) {}{}",
        hex(&blob[..blob.len().min(48)]),
        if blob.len() > 48 { "..." } else { "" }
    );
    if code == 0 {
        println!("FRESH {}", hex(&blob));
        return Ok(Some(blob));
    }
    Ok(None)
}

/// Feed or close an operation, printing what the service answers and giving
/// back the bytes it made.
fn run_step(device: &Handle, iface: &str, operation: u64, code: u32, input: &[u8], what: &str) -> Result<(Vec<u8>, i32)> {
    let mut call = Message::call(iface);
    call.u64(operation);
    write_settings(&mut call, &[]);
    call.bytes(input);
    if code == FINISH {
        call.bytes(&[]);
    }
    write_empty_token(&mut call);
    write_empty_verification_token(&mut call);
    let reply = device.transact(code, &call).with_context(|| format!("{what}"))?;
    let raw = reply.bytes();
    let mut read = Answer::new(raw);
    read.status().with_context(|| format!("the service took {what}"))?;
    let answer = read.i32().with_context(|| format!("read the answer of {what}"))?;
    if code == UPDATE {
        let consumed = read.u32().with_context(|| format!("read how much {what} took"))?;
        println!("{what}: code {answer}, took {consumed}");
    } else {
        println!("{what}: code {answer}");
    }
    if answer != 0 {
        return Ok((Vec::new(), answer));
    }
    let (pair, _) = read.run().with_context(|| format!("read the settings of {what}"))?;
    let counted = if pair == 0 { 0 } else { u64::from_le_bytes(Answer::bytes_of(pair, 16)[8..16].try_into().expect("eight")) };
    let (array, array_len) = read.run()?;
    let _ = (array, array_len);
    let count = counted / SETTING_BYTES as u64;
    for _ in 0..count {
        read.skip()?;
    }
    let (pair, _) = read.run()?;
    let counted = if pair == 0 { 0 } else { u64::from_le_bytes(Answer::bytes_of(pair, 16)[8..16].try_into().expect("eight")) };
    let (data, len) = read.run()?;
    let out = Answer::bytes_of(data, len).to_vec();
    println!("{what}: {} byte(s) out", out.len());
    let _ = counted;
    Ok((out, answer))
}

fn new_key_settings() -> Vec<Setting> {
    vec![
        Setting::scalar(TAG_PURPOSE, ARM_PURPOSE, 0),
        Setting::scalar(TAG_ALGORITHM, 1, ALGORITHM_AES),
        Setting::scalar(TAG_KEY_SIZE, 13, 256),
        Setting::scalar(TAG_BLOCK_MODE, 2, BLOCK_MODE_GCM),
        Setting::scalar(TAG_PADDING, 13, PADDING_NONE),
        Setting::scalar(TAG_MIN_MAC_LENGTH, 13, 128),
    ]
}

fn kn_known(device: &Handle, iface: &str, dir: &Path) -> Result<()> {
    // What names the service knows: a name it does not know answers with a
    // code, and one it knows answers with the settings of its key.
    let names = keystore_names(dir)?;
    if std::env::var("KN_LIST").is_ok() {
        for name in &names {
            println!("name: {}", String::from_utf8_lossy(name));
        }
        return Ok(());
    }
    println!("the keystore at {}: {} name(s)", dir.display(), names.len());
    let (mut known, mut misses) = (0, 0);
    for name in &names {
        let mut call = Message::call(iface);
        call.bytes(name);
        call.bytes(&[]);
        call.bytes(&[]);
        let Ok(reply) = device.transact(GET_CHARACTERISTICS, &call) else {
            misses += 1;
            continue;
        };
        let raw = reply.bytes();
        let mut read = Answer::new(raw);
        if read.status().is_err() {
            misses += 1;
            continue;
        }
        match read.i32().unwrap_or(-9999) {
            0 => {
                known += 1;
                println!("known: {} {}", String::from_utf8_lossy(name), stuffed(&mut read).unwrap_or_else(|e| format!("{e:#}")));
            }
            _ => misses += 1,
        }
    }
    println!("names the service knows: {known}, misses: {misses}");
    Ok(())
}

fn keystore_names(dir: &Path) -> Result<Vec<Vec<u8>>> {
    // What a row keeps of its name is the name, sometimes behind a letter
    // that says what kind of name it is.
    let db = if dir.is_file() { dir.to_path_buf() } else { dir.join("persistent.sqlite") };
    let raw = std::fs::read(&db).with_context(|| format!("read {}", db.display()))?;
    let named = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/' | b':' | b' ');
    let mut names = Vec::new();
    let mut at = 0usize;
    while at < raw.len() {
        if !named(raw[at]) {
            at += 1;
            continue;
        }
        let run = at;
        while at < raw.len() && named(raw[at]) {
            at += 1;
        }
        let run = &raw[run..at];
        if run.len() < SYNTHETIC.len() + 16 {
            continue;
        }
        if run.windows(SYNTHETIC.len()).any(|w| w == SYNTHETIC) {
            let from = run.windows(SYNTHETIC.len()).position(|w| w == SYNTHETIC).expect("a match");
            let name = &run[from..];
            if name.len() == SYNTHETIC.len() + 16 && name[SYNTHETIC.len()..].iter().all(u8::is_ascii_hexdigit) {
                names.push(name.to_vec());
            }
        }
    }
    names.sort();
    names.dedup();
    println!("names seen: {}", names.len());
    for name in &names {
        println!("  a name: {}", String::from_utf8_lossy(name));
    }
    Ok(names)
}



fn main() -> Result<()> {
    std::panic::set_hook(Box::new(|info| eprintln!("panic: {info}")));
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(String::as_str).unwrap_or("begin");
    let leaf = Path::new(args.get(2).map(String::as_str).unwrap_or("/data/local/tmp/kb"));
    let dir = if leaf.is_dir() { leaf.to_path_buf() } else { leaf.parent().unwrap_or(Path::new("/")).to_path_buf() };
    let base = leaf.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut blob = if leaf.is_dir() { Vec::new() } else { std::fs::read(leaf).unwrap_or_default() };
    if blob.is_empty() && leaf.is_file() {
        // The key a user's secret is kept behind lives in the keystore as a
        // row of its own; an empty file names that store instead.
        if let Some(name) = keystore_names(leaf)?.into_iter().next() {
            blob = key_blob(leaf, std::str::from_utf8(&name).unwrap_or_default()).unwrap_or_default();
        }
    }
    let nonce = from_hex(args.get(3).map(String::as_str).unwrap_or("0102030405060708090a0b0c")).unwrap_or_default();
    println!("the files at {} take their name at {}", dir.display(), leaf.display());


    let through = if args.iter().any(|a| a == "41") { IFACE_41 } else { IFACE_40 };
    // Every method asked for here is declared by 4.0, so the name it is asked
    // under is 4.0's even when the service reached is 4.1's.
    let iface = IFACE_40;
    let binder = Binder::hardware().context("open the driver the hardware services are reached on")?;
    let device = hidl::find(&binder, through, "default")?.context("no keymaster service is registered")?;
    println!("reached the key service {through}");
    println!("mode {mode}, there are {} argument(s)", args.len());

    match mode {
        "chars" => characteristics(&device, iface, &blob)?,
        "begin" => begin_variants(&device, iface, &blob, &nonce)?,
        "both" => {
            characteristics(&device, iface, &blob)?;
            begin_variants(&device, iface, &blob, &nonce)?;
        }
        "gen" => {
            if let Some(blob) = generate(&device, iface, &new_key_settings())? {
                match std::fs::write("/data/local/tmp/fresh_blob", &blob) {
                    Ok(()) => println!("wrote /data/local/tmp/fresh_blob"),
                    Err(e) => println!("could not write /data/local/tmp/fresh_blob: {e}"),
                }
                characteristics(&device, iface, &blob)?;
                begin_variants(&device, iface, &blob, &nonce)?;
            }
        }
        "ab" => {
            let mut call = Message::call(iface);
            call.u64(0);
            let reply = device.transact(ABORT, &call).context("stop")?;
            let raw = reply.bytes();
            let mut read = Answer::new(raw);
            println!("status ok: {:?}, code {:?}", read.status().is_ok(), read.i32());
        }
        "del" => {
            let mut call = Message::call(iface);
            write_settings(&mut call, &[]);
            write_empty_token(&mut call);
            let reply = device.transact(DELETE_KEY, &call).context("drop")?;
            let raw = reply.bytes();
            println!("reply {}: {}", raw.len(), hex(&raw[..raw.len().min(40)]));
            let mut read = Answer::new(raw);
            println!("status ok: {:?}, code {:?}", read.status().is_ok(), read.i32());
        }
        "u" => {
            // Only whether the service can read an update at all: the handle is
            // knowingly wrong, so a keymaster error code means it read us fine.
            let which: u32 = args.get(4).map(String::as_str).unwrap_or("1").parse().unwrap_or(1);
            let mut call = Message::call(iface);
            call.u64(0);
            let settings = if which == 2 { vec![Setting::bytes(TAG_NONCE, &nonce)] } else { Vec::new() };
            write_settings(&mut call, &settings);
            call.bytes(b"abc");
            write_empty_token(&mut call);
            write_empty_verification_token(&mut call);
            println!("asked: {} value(s), {} name(s)", skyward_binder::parcel::Payload::values(&call).len(), skyward_binder::parcel::Payload::addresses(&call).len());
            let reply = device.transact(UPDATE, &call).context("feed")?;
            let raw = reply.bytes();
            println!("reply {}: {}", raw.len(), hex(&raw[..raw.len().min(80)]));
            let mut read = Answer::new(raw);
            println!("status ok: {:?}", read.status().is_ok());
            println!("code: {:?}", read.i32());
        }
        "rt" => {
            let mut keys = new_key_settings();
            keys[0] = Setting::scalar(TAG_PURPOSE, ARM_PURPOSE, 0);
            keys.insert(1, Setting::scalar(TAG_PURPOSE, ARM_PURPOSE, 1));
            keys.push(Setting::scalar(KIND_BOOL | 503, 12, 1));
            keys.push(Setting::scalar(KIND_BOOL | 502, 12, 1));
            let key = generate(&device, iface, &keys)?.context("the service would not make a key")?;
            let ops = [
                Setting::bytes(TAG_NONCE, &nonce),
                Setting::scalar(TAG_ALGORITHM, 1, ALGORITHM_AES),
                Setting::scalar(TAG_BLOCK_MODE, 2, BLOCK_MODE_GCM),
                Setting::scalar(TAG_PADDING, 13, PADDING_NONE),
                Setting::scalar(TAG_MAC_LENGTH, 13, 128),
            ];
            let plain = b"skyward round trip";
            // Let the service pick the nonce for the making side, as it will not
            // take one from us unless the key was made to allow that.
            let mut call = Message::call(iface);
            call.u32(0);
            call.bytes(&key);
            write_settings(&mut call, &ops[1..]);
            write_empty_token(&mut call);
            let reply = device.transact(BEGIN, &call).context("open an encrypt")?;
            let raw = reply.bytes();
            let mut read = Answer::new(raw);
            read.status().context("the service took the encrypt call")?;
            let code = read.i32().context("read the encrypt answer")?;
            println!("encrypt: error code {code}");
            if code != 0 {
                return Ok(());
            }
            let (pair, _) = read.run()?;
            let counted = if pair == 0 { 0 } else { u64::from_le_bytes(Answer::bytes_of(pair, 16)[8..16].try_into().expect("eight")) };
            let (array, array_len) = read.run()?;
            let records = Answer::bytes_of(array, array_len).to_vec();
            let mut made_nonce = None;
            println!("out: pair says {counted}, array {array_len} byte(s) {}", hex(&records[..records.len().min(64)]));
            let count = ((counted as usize) / SETTING_BYTES).min(records.len() / SETTING_BYTES);
            for i in 0..count {
                let record = &records[i * SETTING_BYTES..(i + 1) * SETTING_BYTES];
                let tag = u32::from_le_bytes(record[0..4].try_into().expect("four"));
                let blob_at = u64::from_le_bytes(record[16..24].try_into().expect("eight"));
                let blob_len = u64::from_le_bytes(record[24..32].try_into().expect("eight"));
                if tag == TAG_NONCE && blob_len > 0 {
                    made_nonce = Some(Answer::bytes_of(blob_at, blob_len).to_vec());
                }
            }
            for _ in 0..count {
                read.skip()?;
            }
            let operation = read.u64().context("read the encrypt operation")?;
            let made_nonce = made_nonce.context("the service named no nonce")?;
            println!("encrypt: nonce {} operation {operation}", hex(&made_nonce));
            let mut ops = ops.to_vec();
            ops[0] = Setting::bytes(TAG_NONCE, &made_nonce);
            let mut made = Vec::new();
            for (code, input, what) in [(UPDATE, &plain[..], "encrypt feed"), (FINISH, &[][..], "encrypt close")] {
                let (bytes, _) = run_step(&device, iface, operation, code, input, &what)?;
                made.extend_from_slice(&bytes);
            }
            println!("made {} byte(s) {}", made.len(), hex(&made));
            if made.len() < 16 {
                return Ok(());
            }
            let split = made.len() - 16;
            let operation = begin_purpose(&device, iface, &key, 1, &ops, "decrypt")?.context("no decrypt operation")?;
            let (first, _) = run_step(&device, iface, operation, UPDATE, &made[..split], "decrypt feed")?;
            let _ = &ops;
            let (last, code) = run_step(&device, iface, operation, FINISH, &made[split..], "decrypt close")?;
            let mut back = first;
            back.extend_from_slice(&last);
            println!("back: {} (code {code}) {}", hex(&back), String::from_utf8_lossy(&back));
            println!("round trip: {}", back == plain);
        }
        "gdec" => {
            let mut settings = new_key_settings();
            settings[0] = Setting::scalar(TAG_PURPOSE, ARM_PURPOSE, 1);
            settings.push(Setting::scalar(KIND_BOOL | 503, 12, 1));
            if let Some(blob) = generate(&device, iface, &settings)? {
                match std::fs::write("/data/local/tmp/dec_blob", &blob) {
                    Ok(()) => println!("wrote /data/local/tmp/dec_blob ({} bytes)", blob.len()),
                    Err(e) => println!("could not write /data/local/tmp/dec_blob: {e}"),
                }
                characteristics(&device, iface, &blob)?;
            }
        }
        "sp" => {
            let path = args.get(5).map(String::as_str).unwrap_or("/data/local/tmp/spblob");
            let sealed = std::fs::read(path).with_context(|| format!("read {path}"))?;
            println!("sealed: {} byte(s)", sealed.len());
            if sealed.len() < 28 {
                bail!("what was read is too short to be a blob");
            }
            // The shape of the blob is a guess: the fourth argument says how
            // wide the tag is, whether it rides at the end of the feed or at
            // the close, and how many bytes the nonce takes.
            let spec = args.get(4).map(String::as_str).unwrap_or("128:body:12");
            let mut parts = spec.split(':');
            let mac_len: u32 = parts.next().unwrap_or("128").parse().unwrap_or(128);
            let tag_place = parts.next().unwrap_or("body");
            let nonce_len: usize = parts.next().unwrap_or("12").parse().unwrap_or(12);
            let skip: usize = parts.next().unwrap_or("0").parse().unwrap_or(0);
            let tag_bytes = (mac_len / 8) as usize;
            println!("variant: mac {mac_len} bit, tag at {tag_place}, nonce {nonce_len} byte(s), skipping {skip}");
            let sealed = &sealed[skip.min(sealed.len())..];
            if sealed.len() < nonce_len + tag_bytes {
                bail!("what was read is too short to hold a {nonce_len} byte nonce and a {tag_bytes} byte tag");
            }
            let sealed_nonce = sealed[..nonce_len].to_vec();
            let (body, mac) = if tag_place == "finish" {
                let cut = sealed.len() - tag_bytes;
                (sealed[nonce_len..cut].to_vec(), sealed[cut..].to_vec())
            } else {
                (sealed[nonce_len..].to_vec(), Vec::new())
            };
            let ops = [
                Setting::bytes(TAG_NONCE, &sealed_nonce),
                Setting::scalar(TAG_ALGORITHM, 1, ALGORITHM_AES),
                Setting::scalar(TAG_BLOCK_MODE, 2, BLOCK_MODE_GCM),
                Setting::scalar(TAG_PADDING, 13, PADDING_NONE),
                Setting::scalar(TAG_MAC_LENGTH, 13, mac_len),
            ];
            let operation = begin_purpose(&device, iface, &blob, PURPOSE_DECRYPT, &ops, "open the user's blob")?
                .context("no operation was opened")?;
            let (first, _) = run_step(&device, iface, operation, UPDATE, &body, "blob feed")?;
            let (last, _) = run_step(&device, iface, operation, FINISH, &mac, "blob close")?;
            let mut back = first;
            back.extend_from_slice(&last);
            println!("opened: {} byte(s) {}", back.len(), hex(&back));
        }
        "full" => {
            // The whole way the phone's own vold opens a user's secret: unseal
            // the blob, then feed what the seal gives straight back in a GCM
            // decryption, starting where the name the service gave it ends.
            let sealed = Path::new(args.get(4).map(String::as_str).unwrap_or("/data/local/tmp/spblob"));
            let secret = Path::new(args.get(5).map(String::as_str).unwrap_or("/data/local/tmp/spsecdis"));
            let kept = std::fs::read(sealed).with_context(|| format!("read {}", sealed.display()))?;
            println!("the user's blob: {} byte(s) {}", kept.len(), hex(&kept[..kept.len().min(48)]));
            let from = args.get(6).map(String::as_str).and_then(|t| t.parse().ok()).unwrap_or(18);
            if from != 18 {
                println!("the blob is taken from {from}, as asked");
            } else {
                println!("the blob is taken from 18, where the name the key service gave it ends");
            }
            let past = at_offset(&kept, from);
            println!("what is left of the blob: {} byte(s)", past.len());
            let nonce = past[..past.len().min(24)].to_vec();
            let mut ops = secret_settings(13, 96, None);
            ops.insert(0, Setting::bytes(TAG_NONCE, &nonce));
            let operation = match begin_purpose(&device, iface, &blob, PURPOSE_DECRYPT, &ops, "open the user's blob")? {
                Some(operation) => operation,
                None => bail!("the service would not open the user's blob"),
            };
            let (first, code) = run_step(&device, iface, operation, UPDATE, &past, "blob feed")?;
            println!("feed: code {code}, {} byte(s) {}", first.len(), hex(&first[..first.len().min(48)]));
            let (last, code) = run_step(&device, iface, operation, FINISH, &[], "blob close")?;
            println!("close: code {code}, {} byte(s)", last.len());
            if code == 0 && !first.is_empty() {
                let mut opened = last;
                opened.extend_from_slice(&first);
                let _ = &secret;
                println!("the rendered secret: {} byte(s) {}", opened.len(), hex(&opened[..opened.len().min(64)]));
                let _ = std::fs::write("/data/local/tmp/opened", &opened);
                let _ = skyward_crypto::user::content(&opened).map(|inner| println!("inner: {} byte(s)", inner.len()));
            }
        }
        "secret" => {
            // Open the secret kept behind one key: the blob, where its
            // sealed part begins, where the tag is and how wide. A blob that
            // opens gives the bytes the user's own files are keyed with.
            let sealed = if Path::new("/data/local/tmp/spblob").is_file() {
                std::fs::read("/data/local/tmp/spblob").context("read /data/local/tmp/spblob")?
            } else {
                let db = &leaf;
                let held = keystore_names(db)?.into_iter().find_map(|name| key_blob(db, std::str::from_utf8(&name).ok()?).ok()).filter(|key| !key.is_empty()).context("the keystore holds no secret's key")?;
                println!("the key the keystore keeps for a user's secret: {} byte(s)", held.len());
                held
            };
            println!("blob: {} byte(s) {}", sealed.len(), hex(&sealed[..sealed.len().min(64)]));
            let app = std::env::var("APP_HEX").ok().and_then(|t| from_hex(&t).ok()).unwrap_or_default();
            let mut tried = 0;
            let mut opened = false;
            for start in STARTS_AT.iter().copied() {
                let past = at_offset(&sealed, start);
                if past.len() < 29 {
                    continue;
                }
                for (arm, bits) in [(13u32, 128u32), (13, 96), (1, 128), (1, 96)] {
                    let ops = secret_settings(arm, bits, Some(&[]));
                    let Ok(Some(operation)) = begin_purpose(&device, iface, &blob, PURPOSE_DECRYPT, &ops, "slow") else { continue };
                    tried += 1;
                    for tag_at in [Some(past.len()), None] {
                        let body_end = tag_at.unwrap_or(past.len());
                        let body = past[..body_end].to_vec();
                        let (first, code) = run_step(&device, iface, operation, UPDATE, &body, "slow feed")?;
                        let out = first.clone();
                        println!("  start {start} mac {bits}/{arm} body {}: UPDATE code {code}, {} byte(s)", body.len(), out.len());
                        if code != 0 {
                            break;
                        }
                        let (last, code) = run_step(&device, iface, operation, FINISH, &[], "slow close")?;
                        println!("  start {start} mac {bits}/{arm}: FINISH code {code}, {} byte(s)", last.len());
                        if code == 0 {
                            let mut back = first.clone();
                            back.extend_from_slice(&last);
                            println!("OPENED: {} byte(s) {}", back.len(), hex(&back));
                            let _ = std::fs::write("/data/local/tmp/opened", &back);
                            opened = true;
                            break;
                        }
                        let _ = run_step(&device, iface, operation, ABORT, &[], "slow stop");
                    }
                    if opened {
                        break;
                    }
                }
                if opened {
                    break;
                }
            }
            println!("tried {tried} decryption(s), open: {opened}");
        }
        "conv" => {
            // Ask named transaction numbers to convert one key blob, and
            // print what each answers. Only numbers known to be harmless are
            // ever passed here: a number that turns out to delete the key
            // would take the phone's files with it.
            for arg in args.iter().skip(4) {
                let Ok(code) = arg.parse::<u32>() else { continue };
                let mut call = Message::call(iface);
                call.bytes(&blob);
                match device.transact(code, &call) {
                    Ok(reply) => {
                        let raw = reply.bytes();
                        println!("code {code}: {} byte(s) {}", raw.len(), hex(raw));
                    }
                    Err(e) => println!("code {code}: {}", format!("{e:#}").replace('\n', " | ")),
                }
            }
        }
        "codes" => {
            // Which transaction number each method of the interface answers
            // on: ask every number in turn with one blob and report what came
            // back. Only a number that names nothing is a dead end.
            for code in 1u32..40 {
                let mut call = Message::call(iface);
                call.bytes(&blob);
                match device.transact(code, &call) {
                    Ok(reply) => {
                        let raw = reply.bytes();
                        let shown: String = raw.iter().take(40).map(|b| format!("{b:02x}")).collect();
                        println!("code {code}: {} byte(s) {shown}", raw.len());
                    }
                    Err(e) => println!("code {code}: {}", format!("{e:#}").replace('\n', " | ")),
                }
            }
        }
        "arms" => {
            for arm in 0u32..16 {
                let settings = [
                    Setting::scalar(TAG_PURPOSE, ARM_PURPOSE, 0),
                    Setting { tag: TAG_NONCE, arm, value: 0, blob: nonce.clone() },
                ];
                let what = format!("encrypt with arm {arm}");
                if let Ok(Some(operation)) = begin_purpose(&device, iface, &blob, 0, &settings, &what) {
                    let mut call = Message::call(iface);
                    call.u64(operation);
                    let _ = device.transact(ABORT, &call);
                }
            }
        }
        "enc" => {
            let settings = [Setting::scalar(TAG_PURPOSE, ARM_PURPOSE, 0), Setting::bytes(TAG_NONCE, &nonce)];
            let _ = begin_purpose(&device, iface, &blob, 0, &settings, "encrypt")?;
        }
        "dump" => {
            let mut call = Message::call(iface);
            call.bytes(&blob);
            call.bytes(&[]);
            call.bytes(&[]);
            let reply = device.transact(GET_CHARACTERISTICS, &call)?;
            let raw = reply.bytes();
            dump_reply(raw, 8, "settings");
        }
        "app" => {
            let mut settings = new_key_settings();
            settings.push(Setting::bytes(TAG_APPLICATION_ID, b"0123456789abcdef"));
            match generate(&device, iface, &settings)? {
                Some(fresh) => {
                    let mut call = Message::call(iface);
                    call.bytes(&fresh);
                    write_settings(&mut call, &[Setting::bytes(TAG_APPLICATION_ID, b"0123456789abcdef")]);
                    call.bytes(&[]);
                    let reply = device.transact(GET_CHARACTERISTICS, &call)?;
                    let raw = reply.bytes();
                    let mut read = Answer::new(raw);
                    println!("settings of the new key: status {:?} code {:?}", read.status().is_ok(), read.i32());
                    dump_reply(raw, 8, "new key");
                }
                None => println!("no key was made"),
            }
        }
        "charsapp" => {
            let app = from_hex(args.get(3).map(String::as_str).unwrap_or(""))?;
            let mut call = Message::call(iface);
            call.bytes(&blob);
            write_settings(&mut call, &[Setting::bytes(TAG_APPLICATION_ID, &app)]);
            call.bytes(&[]);
            show(&call, "the call");
            let reply = device.transact(GET_CHARACTERISTICS, &call).context("ask for the settings with an app id")?;
            let raw = reply.bytes();
            let mut read = Answer::new(raw);
            println!("taken: {:?} code {:?}", read.status().is_ok(), read.i32());
            dump_reply(raw, 8, "with an app id");
        }
        "vb" => {
            let which: u32 = args.get(4).map(String::as_str).unwrap_or("1").parse().unwrap_or(1);
            let mut settings = Vec::new();
            let purpose = PURPOSE_DECRYPT;
            let algorithm = Setting::scalar(TAG_ALGORITHM, 1, ALGORITHM_AES);
            let mode = Setting::scalar(TAG_BLOCK_MODE, 2, BLOCK_MODE_GCM);
            let padding = Setting::scalar(TAG_PADDING, 13, PADDING_NONE);
            let mac = Setting::scalar(TAG_MAC_LENGTH, 13, 128);
            let min_mac = Setting::scalar(TAG_MIN_MAC_LENGTH, 13, 96);
            match which {
                1 => {}
                2 => settings.push(Setting::bytes(TAG_NONCE, &nonce)),
                3 => {
                    settings.push(Setting::scalar(TAG_PURPOSE, ARM_PURPOSE, purpose));
                    settings.push(Setting::bytes(TAG_NONCE, &nonce));
                }
                8 => settings.push(Setting::scalar(TAG_PURPOSE, ARM_PURPOSE, purpose)),
                10 => {}
                11 => settings.push(Setting::bytes(TAG_NONCE, &nonce)),
                12 => {
                    settings.push(Setting::bytes(TAG_NONCE, &nonce));
                    settings.push(algorithm);
                }
                13 => {
                    settings.push(Setting::bytes(TAG_NONCE, &nonce));
                    settings.push(mode);
                }
                14 => {
                    settings.push(Setting::bytes(TAG_NONCE, &nonce));
                    settings.push(algorithm);
                    settings.push(mode);
                }
                15 => {
                    settings.push(Setting::bytes(TAG_NONCE, &nonce));
                    settings.push(algorithm);
                    settings.push(mode);
                    settings.push(padding);
                }
                16 => {
                    settings.push(Setting::bytes(TAG_NONCE, &nonce));
                    settings.push(mac);
                }
                17 => {
                    settings.push(Setting::bytes(TAG_NONCE, &nonce));
                    settings.push(min_mac);
                }
                18 => {
                    settings.push(Setting::bytes(TAG_NONCE, &nonce));
                    settings.push(algorithm);
                    settings.push(mode);
                    settings.push(padding);
                    settings.push(mac);
                }
                _ => {
                    settings.push(Setting::bytes(TAG_NONCE, &nonce));
                    settings.push(algorithm);
                    settings.push(mode);
                    settings.push(padding);
                    settings.push(min_mac);
                    settings.push(mac);
                }
            }
            println!("variant {which}: {} setting(s), purpose {purpose}", settings.len());
            let mut call = Message::call(iface);
            call.u32(purpose);
            call.bytes(&blob);
            write_settings(&mut call, &settings);
            write_empty_token(&mut call);
            let reply = device.transact(BEGIN, &call).context("open a decryption")?;
            let raw = reply.bytes();
            let mut read = Answer::new(raw);
            println!("taken: {:?} code {:?} rest {}", read.status().is_ok(), read.i32(), hex(&raw[..raw.len().min(64)]));
        }
        "cid" => {
            let app = from_hex(args.get(3).map(String::as_str).unwrap_or(""))?;
            let mut call = Message::call(iface);
            call.bytes(&blob);
            call.bytes(&app);
            call.bytes(&[]);
            let reply = device.transact(GET_CHARACTERISTICS, &call).context("ask for the settings with a client id")?;
            let raw = reply.bytes();
            let mut read = Answer::new(raw);
            println!("taken: {:?} code {:?}", read.status().is_ok(), read.i32());
        }
        "inopen" => {
            let dir = args.get(2).map(String::as_str).unwrap_or("/data/misc/vold/user_keys/de/0");
            match in_the_open::in_the_open(Path::new(dir)) {
                Ok(key) => println!("the key in {}: {} byte(s) {}", dir, key.len(), hex(&key)),
                Err(e) => println!("{}: {e:#}", dir),
            }
        }
        "kn" => {
            // Ask the key service about every entry in the keystore, to learn
            // which names it still knows.
            let dir = args.get(3).map(String::as_str).unwrap_or("/data/misc/keystore");
            kn_known(&device, iface, Path::new(dir))?;
        }
        "spd" => {
            // Open the blob a user's secret is kept behind: what the entry in
            // the keystore holds, tried at every place a layout may begin it.
            let keystore = args.get(2).map(String::as_str).unwrap_or("/data/misc/keystore");
            let mut asked = 0;
            let db = if Path::new(keystore).is_dir() { Path::new(keystore).join("persistent.sqlite") } else { Path::new(keystore).to_path_buf() };
            for name in keystore_names(&db)? {
                let Ok(held) = key_blob(&db, std::str::from_utf8(&name).expect("a name")) else {
                    println!("no key named {}", String::from_utf8_lossy(&name));
                    continue;
                };
                asked += 1;
                println!("{}: {} byte(s)", String::from_utf8_lossy(&name), held.len());
                for start in STARTS_AT {
                    let Some(past) = held.get(*start..) else { continue };
                    if past.len() < 28 {
                        continue;
                    }
                    let mut sets = vec![Setting::scalar(TAG_PURPOSE, ARM_PURPOSE, PURPOSE_DECRYPT)];
                    sets.extend(secret_settings(13, 96, Some(&[])));
                    match begin_with(&device, iface, past, &sets, "open") {
                        Ok(Some(operation)) => println!("{} from {start}: opened as {operation}", String::from_utf8_lossy(&name)),
                        Ok(None) => {}
                        Err(e) => println!("{} from {start}: {e:#}", String::from_utf8_lossy(&name)),
                    }
                }
            }
            println!("asked about {asked} entry(ies)");
        }
        "rkey" => {
            // Does the key a fresh storage key is made from ride inside the
            // settings as a plain name? Make one key with names A and B, then
            // ask the service, for both, what names the blob it made holds.
            let names: Vec<Vec<u8>> = if args.len() > 2 { args.iter().skip(2).map(|a| a.as_bytes().to_vec()).collect() } else { vec![b"storage_binding".to_vec(), b"synthetic_password".to_vec()] };
            let invited: Vec<&[u8]> = names.iter().map(Vec::as_slice).collect();
            let mut keys = new_key_settings();
            keys[0] = Setting::scalar(TAG_PURPOSE, ARM_PURPOSE, 0);
            let made = generate(&device, iface, &keys)?.context("the service made no key")?;
            let fresh = &made;
            for name in &invited {
                let mut called = Message::call(iface);
                called.bytes(fresh);
                called.bytes(name);
                called.bytes(&[]);
                if let Ok(reply) = device.transact(GET_CHARACTERISTICS, &called) {
                    let raw = reply.bytes();
                    let mut read = Answer::new(raw);
                    let _ = read.status();
                    println!("settings for the blob under {}: code {:?}", String::from_utf8_lossy(name), read.i32());
                }
                for start in (&[0usize, 8, 16, 24, 32, 40, 48, 56, 64, 72, 80, 88]).into_iter() {
                    let Some(past) = fresh.get(*start..) else { continue };
                    if past.len() < 28 { continue; }
                    let mut sets = vec![Setting::scalar(TAG_PURPOSE, ARM_PURPOSE, PURPOSE_DECRYPT)];
                    sets.push(Setting::bytes(TAG_APPLICATION_ID, name));
                    let what = format!("{} from {start}", String::from_utf8_lossy(name));
                    match begin_with(&device, iface, past, &sets, &what) {
                        Ok(Some(operation)) => {
                            println!("  -> the blob holds a key made for {}", String::from_utf8_lossy(name));
                            let mut stop = Message::call(iface);
                            stop.u64(operation);
                            let _ = device.transact(ABORT, &stop);
                        }
                        Ok(None) => {}
                        Err(e) => println!("{what}: {e:#}"),
                    }
                }
            }
        }
        "ssh" => {
            // Does the service make a key of the shape the store holds for a
                // user's secret, and can that shape be opened again with the
                // same settings the store keeps beside it?
            let mut keys = {
                let mut k = new_key_settings();
                k[0] = Setting::scalar(TAG_PURPOSE, ARM_PURPOSE, PURPOSE_DECRYPT);
                k
            };
            keys.retain(|s| s.tag != TAG_MIN_MAC_LENGTH);
            let Some(made) = generate(&device, iface, &keys)? else { bail!("the service made no key") };
            println!("made: {} byte(s) {}", made.len(), hex(&made[..made.len().min(96)]));
            let nonce_try = [0u8; 12];
            let mut sets = vec![Setting::bytes(TAG_NONCE, &nonce_try)];
            sets.extend(secret_settings(13, 96, None));
            for start in [0usize, 8, 16] {
                let past = at_offset(&made, start);
                if past.len() < 29 { continue; }
                match begin_purpose(&device, iface, &past, PURPOSE_DECRYPT, &sets, "open what was made") {
                    Ok(Some(operation)) => {
                        println!("  from {start}: the service opened it");
                        let mut stop = Message::call(iface);
                        stop.u64(operation);
                        let _ = device.transact(ABORT, &stop);
                    }
                    Ok(None) => {}
                    Err(e) => println!("  from {start}: {e:#}"),
                }
            }
        }
        "gkey" => {
            // Make a key bound to one given name and print the blob, so the
            // layout of a bound key can be looked at beside an unbound one.
            let name = args.get(2).map(|a| a.as_bytes().to_vec()).unwrap_or_else(|| b"storage_binding".to_vec());
            let mut keys = new_key_settings();
            keys[0] = Setting::scalar(TAG_PURPOSE, ARM_PURPOSE, 0);
            keys.insert(1, Setting::scalar(TAG_PURPOSE, ARM_PURPOSE, 1));
            keys.push(Setting::bytes(TAG_APPLICATION_ID, &name));
            if let Some(blob) = generate(&device, iface, &keys)? {
                println!("bound to {}: {} byte(s) {}", String::from_utf8_lossy(&name), blob.len(), hex(&blob));
            }
        }
        "known" => {
            // What the service makes of a bare name, asked one at a time.
            for name in keystore_names(Path::new(args.get(5).map(String::as_str).unwrap_or("/data/local/tmp/p/ks/persistent.sqlite")))? {
                known(&device, iface, &name)?;
            }
        }
        other => bail!("unknown mode {other}"),
    }
    Ok(())
}