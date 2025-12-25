use crate::token::Token;
use anyhow::{bail, Context, Result};
use skyward_binder::driver::{Binder, Handle};
use skyward_binder::hidl::{self, Answer as HidlAnswer, Message};
use skyward_binder::parcel::Parcel;
use skyward_binder::{service, status};

/// The phone's own key service, the only thing that can use a key the
/// hardware wrapped.
pub const SERVICE: &str = "android.hardware.security.keymint.IKeyMintDevice/default";

const DEVICE: &str = "android.hardware.security.keymint.IKeyMintDevice";
const OPERATION: &str = "android.hardware.security.keymint.IKeyMintOperation";

const GET_HARDWARE_INFO: u32 = 1;
const UPGRADE_KEY: u32 = 6;
const CONVERT_STORAGE_KEY: u32 = 13;
const GET_KEY_CHARACTERISTICS: u32 = 14;
const BEGIN: u32 = 10;

/// The top of a tag says what kind of value it carries.
const TAG_KIND: i32 = -268_435_456;
const KIND_ULONG: i32 = 1_342_177_280;
const KIND_ULONG_REP: i32 = -1_610_612_736;
const KIND_DATE: i32 = 1_610_612_736;
const KIND_BYTES: i32 = -1_879_048_192;
const KIND_BIGNUM: i32 = -2_147_483_648;
const UPDATE: u32 = 2;
const FINISH: u32 = 3;
const ABORT: u32 = 4;

/// How long the nonce of an AES-GCM key is here.
const NONCE_BYTES: usize = 12;

/// The key service's way of saying the key was made under an older build of
/// the phone's own firmware and has to be renewed before it will be used.
const KEY_REQUIRES_UPGRADE: i32 = -62;

const PURPOSE_DECRYPT: i32 = 1;
const ALGORITHM_AES: i32 = 32;
const BLOCK_MODE_GCM: i32 = 32;
const PADDING_NONE: i32 = 1;

/// How much of a GCM tag is asked for: the whole of it.
const MAC_BITS: u32 = 128;

/// What a key parameter is tagged with. The high bits say which kind of
/// value follows, which is why the numbers look arbitrary.
const TAG_PURPOSE: i32 = 536_870_913;
const TAG_ALGORITHM: i32 = 268_435_458;
const TAG_BLOCK_MODE: i32 = 536_870_916;
const TAG_PADDING: i32 = 536_870_918;
const TAG_MAC_LENGTH: i32 = 805_307_371;
const TAG_APPLICATION_ID: i32 = -1_879_047_591;
const TAG_NONCE: i32 = -1_879_047_191;

/// Which arm of a parameter's value is used.
const VALUE_PADDING_MODE: i32 = 3;
const VALUE_KEY_PURPOSE: i32 = 7;
const VALUE_INTEGER: i32 = 11;
const VALUE_BLOB: i32 = 14;
const VALUE_BLOCK_MODE: i32 = 2;

/// The tag's value and which arm it is written as.
enum Value<'a> {
    Enum(i32, i32),
    Integer(i32),
    Blob(&'a [u8]),
}

fn parameter(p: &mut Parcel, tag: i32, value: Value) {
    // Each parameter is a structure of its own: it says it is there, then
    // how long it is, so the far side can step over what it does not know.
    p.i32(1);
    let start = p.here();
    p.i32(0);
    p.i32(tag);
    // The value is a structure of its own too, and says so the same way,
    // though it carries no length because only one arm of it is ever set.
    p.i32(1);
    match value {
        Value::Enum(arm, v) => {
            p.i32(arm);
            p.i32(v);
        }
        Value::Integer(v) => {
            p.i32(VALUE_INTEGER);
            p.i32(v);
        }
        Value::Blob(v) => {
            p.i32(VALUE_BLOB);
            p.blob(v);
        }
    }
    let size = (p.here() - start) as i32;
    p.fill(start, size);
}

/// Hand over the note the secure world wrote when the user answered their
/// screen lock. A key guarded by the screen lock is refused without it.
fn vouched(p: &mut Parcel, note: &Token) {
    p.i32(1);
    let start = p.here();
    p.i32(0);
    p.i64(note.challenge);
    p.i64(note.user);
    p.i64(note.authenticator);
    p.i32(note.kind);
    // The time it was written is a structure of its own.
    p.i32(1);
    let when = p.here();
    p.i32(0);
    p.i64(note.when);
    let size = (p.here() - when) as i32;
    p.fill(when, size);
    p.blob(&note.mac);
    let size = (p.here() - start) as i32;
    p.fill(start, size);
}

/// What the phone says about its key hardware.
pub struct Hardware {
    pub version: i32,
    pub security_level: i32,
    pub name: String,
    pub author: String,
}

/// The phone's key service, as this program talks to it.
/// The newer service, or the older hardware service on phones that have no
/// AIDL KeyMint at all. The phone's own KeyMaster 4.0 is the latter here.
pub struct KeyMint<'a> {
    device: Option<Handle<'a>>,
    hidl: Option<(Handle<'a>, &'static str)>,
}

const HIDL_40: &str = "android.hardware.keymaster@4.0::IKeymasterDevice";
const HIDL_41: &str = "android.hardware.keymaster@4.1::IKeymasterDevice";
const HARDWARE_VERIFY: u32 = 1;
const HARDWARE_EXPORT: u32 = 10;
const HARDWARE_UPGRADE: u32 = 12;
const HARDWARE_BEGIN: u32 = 16;
const HARDWARE_UPDATE: u32 = 17;
const HARDWARE_FINISH: u32 = 18;
const HARDWARE_ABORT: u32 = 19;
/// Which arm of a parameter's value a setting of the older layout carries,
/// in the order the HAL declares them.
const ARM_ALGORITHM: u32 = 1;
const ARM_BLOCK_MODE: u32 = 2;
const ARM_PADDING: u32 = 13;
const ARM_MAC_LENGTH: u32 = 13;

/// What the older key service calls the raw form of a key, the form a
/// storage key is asked for in: `KeyFormat::RAW` in its own enum.
const KEY_FORMAT_RAW: u32 = 3;

/// What the system keeps in front of a key blob it stores on disk: a small
/// name that the key service itself neither needs nor understands.
const KEY_NAME: &[u8] = b"pKMblob\0";

/// Whether a refusal says the key was made under another build, on either of
/// the two ways of reading one: the older key service answers with the code
/// alone, the newer one keeps it inside the message status.
fn renaming_refusal(e: &anyhow::Error) -> bool {
    status::refused_with(e) == Some(KEY_REQUIRES_UPGRADE) || e.to_string().contains("renewed for the firmware")
}

/// What names a decryption the key service opened: a handle held on the newer
/// service, or a bare number the older one answers with.
enum Operation<'a> {
    Held(Handle<'a>),
    Numbered(u64),
}

impl<'a> Operation<'a> {
    fn into_handle(self) -> Result<Handle<'a>> {
        match self {
            Operation::Held(handle) => Ok(handle),
            Operation::Numbered(_) => bail!("the older key service does not hold its decryptions open here"),
        }
    }

    /// What names the decryption, for the calls that only pass it on.
    fn numbered(&self) -> u64 {
        match self {
            Operation::Held(_) => 0,
            Operation::Numbered(number) => *number,
        }
    }
}

/// Start a decryption on the older key service, answering the bare number it
/// names the decryption by: the last thing in the reply, after the settings the
/// decryption came back with.
fn hidl_begin<'a>(handle: &Handle<'a>, interface: &'static str, key_blob: &[u8], app_id: &[u8], nonce: &[u8], note: Option<&Token>) -> Result<Operation<'a>> {
    let call = hidl_begin_message(interface, key_blob, app_id, nonce, note);
    let reply = handle.transact(HARDWARE_BEGIN, &call).context("start a decryption with the older key service")?;
    let mut read = HidlAnswer::new(reply.bytes());
    hidl_ok(&mut read, "start a decryption")?;
    hidl_skip_settings(&mut read, "started")?;
    let number = read.u64().context("read the decryption the key service opened")?;
    Ok(Operation::Numbered(number))
}

/// The blob of a key without that name, which is what a call on the key
/// service carries.
fn bare_key(key_blob: &[u8]) -> &[u8] {
    match key_blob.strip_prefix(KEY_NAME) {
        Some(rest) => rest,
        None => key_blob,
    }
}

impl<'a> KeyMint<'a> {
    /// Reach the running key service, or say that none is.
    pub fn open(binder: &'a Binder, hardware: &'a Binder) -> Result<KeyMint<'a>> {
        // A phone with no AIDL key service answers the lookup with an error
        // rather than with an empty answer; that is not a reason to stop
        // before asking the older hardware directory.
        if let Ok(Some(device)) = service::find(binder, SERVICE) {
            return Ok(KeyMint { device: Some(device), hidl: None });
        }
        for interface in [HIDL_40, HIDL_41] {
            if let Some(handle) = hidl::find(hardware, interface, "default")? {
                return Ok(KeyMint { device: None, hidl: Some((handle, interface)) });
            }
        }
        bail!("neither {SERVICE} nor {HIDL_40}/{HIDL_41} is running; the phone's key service has to be started first")
    }

    pub fn hardware(&self) -> Result<Hardware> {
        let device = self.device.as_ref().context("the AIDL key service is not the one this phone runs")?;
        let reply = device.transact(GET_HARDWARE_INFO, &Parcel::call(DEVICE)).context("ask the key service about itself")?;
        let mut read = reply.read();
        status::ok(&mut read).context("ask the key service about itself")?;
        let end = read.structure()?;
        let info = Hardware {
            version: read.i32()?,
            security_level: read.i32()?,
            name: read.string()?,
            author: read.string()?,
        };
        read.go(end)?;
        Ok(info)
    }

    /// Turn a key that only the storage hardware can use into the form it
    /// takes for this start of the phone. The key itself never leaves the
    /// secure world: what comes back is wrapped again, for the hardware to
    /// unwrap as it reads and writes.
    ///
    /// The newer key service converts it with a call of its own. The older
    /// one has no such call, and what Android's keystore2 does there is ask
    /// the same service for the key in its raw form — `exportKey`, which
    /// gives back the key wrapped for this start of the phone in exactly the
    /// shape the kernel takes for a hardware-wrapped key.
    pub fn ephemeral_storage_key(&self, key: &[u8]) -> Result<Vec<u8>> {
        let first = match &self.hidl {
            Some(_) => self.hidl_export_storage_key(key),
            None => self.convert(key),
        };
        match first {
            Err(e) if renaming_refusal(&e) => {
                // As with a key that decrypts, the key is renewed for the
                // firmware running now, as Android's keystore2 renews one
                // for vold, and the one on disk is left as it is. A storage
                // key is bound to nothing that has to be given again, so the
                // older service is told no settings at all.
                let renewed = match &self.hidl {
                    Some((handle, interface)) => hidl_renew_storage_key(handle, interface, key),
                    None => self.upgrade(key, |call| call.i32(0)).context("renew the storage key for the firmware running now"),
                }?;
                match &self.hidl {
                    Some(_) => self.hidl_export_storage_key(&renewed),
                    None => self.convert(&renewed),
                }
            }
            converted => converted,
        }
    }

    /// Ask the older key service for a storage key in its raw form, which is
    /// the conversion the newer service is asked for: the same call Android's
    /// keystore2 makes when it stands in for it.
    fn hidl_export_storage_key(&self, key: &[u8]) -> Result<Vec<u8>> {
        let (handle, interface) = self.hidl.as_ref().context("the newer key service is the one this phone runs")?;
        let call = hidl_export_message(interface, bare_key(key));
        let reply = handle.transact(HARDWARE_EXPORT, &call).context("make a storage key for this start with the older key service")?;
        let mut read = HidlAnswer::new(reply.bytes());
        hidl_ok(&mut read, "make a storage key for this start")?;
        read.run().context("step over the pair naming the storage key")?;
        let (at, length) = read.run().context("read where the storage key lies")?;
        Ok(HidlAnswer::bytes_of(at, length).to_vec())
    }

    fn convert(&self, key: &[u8]) -> Result<Vec<u8>> {
        let device = self.device.as_ref().context("the older key service cannot convert a storage key")?;
        let mut call = Parcel::call(DEVICE);
        call.blob(key);
        let reply = device.transact(CONVERT_STORAGE_KEY, &call).context("make a storage key for this start")?;
        let mut read = reply.read();
        status::ok(&mut read).context("make a storage key for this start")?;
        read.blob().context("read the storage key")
    }

    /// What the key service says a key may be used for: each entry is a tag
    /// and the number or length that came with it.
    pub fn authorizations(&self, key_blob: &[u8], app_id: &[u8]) -> Result<Vec<(i32, i64)>> {
        let device = self.device.as_ref().context("the AIDL key service is not the one this phone runs")?;
        let mut call = Parcel::call(DEVICE);
        call.blob(key_blob);
        call.blob(app_id);
        call.blob(&[]);
        let reply = device.transact(GET_KEY_CHARACTERISTICS, &call).context("ask what the key may be used for")?;
        let mut read = reply.read();
        status::ok(&mut read).context("ask what the key may be used for")?;
        let mut out = Vec::new();
        for _ in 0..read.i32()?.max(0) {
            let end = read.structure()?;
            read.i32().context("read which part of the phone holds the key")?;
            for _ in 0..read.i32()?.max(0) {
                let next = read.structure()?;
                let tag = read.i32()?;
                read.i32().context("read whether the tag has a value")?;
                read.i32().context("read which arm of the value is set")?;
                let value = match tag & TAG_KIND {
                    KIND_ULONG | KIND_ULONG_REP | KIND_DATE => read.i64()?,
                    KIND_BYTES | KIND_BIGNUM => read.blob()?.len() as i64,
                    _ => read.i32()? as i64,
                };
                out.push((tag, value));
                read.go(next)?;
            }
            read.go(end)?;
        }
        Ok(out)
    }

    /// Undo an AES-GCM encryption the key service did with `key_blob`. The
    /// service only hands back the plaintext when `app_id` is the one the
    /// key was made for, so a wrong secret fails here rather than yielding
    /// something that looks like a key. A key guarded by a screen lock
    /// takes the note the secure world wrote when it was answered.
    pub fn gcm_decrypt(&self, key_blob: &[u8], app_id: &[u8], nonce: &[u8], body: &[u8], note: Option<&Token>) -> Result<Vec<u8>> {
        let operation = match self.open_decryption(key_blob, app_id, nonce, note) {
            Ok(operation) => operation,
            Err(e) if renaming_refusal(&e) => {
                // The phone's firmware has moved on since this key was
                // made. Renewing it gives a key for the firmware running
                // now; the one on disk is left as it is, so nothing of the
                // phone's own is changed by reading it here.
                let renewed = self.renew(key_blob, app_id, nonce).context("renew the key for the firmware running now")?;
                self.open_decryption(&renewed, app_id, nonce, note)?
            }
            Err(e) => return Err(e),
        };
        if let Some((handle, interface)) = &self.hidl {
            let number = operation.numbered();
            let mut out = self.hidl_operation(handle, number, interface, HARDWARE_UPDATE, body, "feed the decryption")?;
            out.extend_from_slice(&self.hidl_operation(handle, number, interface, HARDWARE_FINISH, &[], "close the decryption")?);
            let mut abort = Message::call(interface);
            abort.u64(number);
            let _ = handle.transact(HARDWARE_ABORT, &abort);
            return Ok(out);
        }
        let operation = operation.into_handle()?;
        let mut out = self.update(&operation, body)?;
        out.extend_from_slice(&self.finish(&operation)?);
        Ok(out)
    }

    /// Start a decryption on whichever key service this phone runs, answering
    /// what names the decryption: a handle on the newer service, a bare number
    /// in a reply of its own on the older one.
    fn open_decryption(&self, key_blob: &[u8], app_id: &[u8], nonce: &[u8], note: Option<&Token>) -> Result<Operation<'a>> {
        match &self.hidl {
            Some((handle, interface)) => {
                // What the system keeps on disk carries a name in front of the
                // blob the key service takes, and this is the one place that
                // hands it over.
                hidl_begin(handle, interface, bare_key(key_blob), app_id, nonce, note)
            }
            None => self.begin(key_blob, app_id, nonce, note).map(Operation::Held),
        }
    }

    /// A key for the firmware running now, from one made under an older
    /// build, on whichever key service this phone runs.
    fn renew(&self, key_blob: &[u8], app_id: &[u8], nonce: &[u8]) -> Result<Vec<u8>> {
        let key_blob = bare_key(key_blob);
        match &self.hidl {
            Some((handle, interface)) => {
                let mut call = Message::call(interface);
                call.bytes(key_blob);
                hidl_settings(&mut call, &hidl_gcm_settings(app_id, nonce));
                let reply = handle.transact(HARDWARE_UPGRADE, &call).context("renew the key")?;
                let mut read = HidlAnswer::new(reply.bytes());
                hidl_ok(&mut read, "renew the key")?;
                read.run().context("step over the pair naming the renewed key")?;
                let (at, length) = read.run().context("read where the renewed key lies")?;
                Ok(HidlAnswer::bytes_of(at, length).to_vec())
            }
            None => self.upgrade(key_blob, |call| Self::gcm_params(call, app_id, nonce)),
        }
    }

    /// What the key service has to be told to use an AES-GCM key: how it is
    /// used, how long its tag is, what it is bound to, and the nonce it was
    /// encrypted under.
    ///
    /// What a key is bound to is named only where there is something: the
    /// secure world folds the binding into the key it unwraps the key blob
    /// with, and a binding to nothing named is not the same to it as none
    /// named at all, so naming an empty one leaves it unable to unwrap a
    /// key that was made bound to nothing.
    fn gcm_params(call: &mut Parcel, app_id: &[u8], nonce: &[u8]) {
        call.i32(if app_id.is_empty() { 5 } else { 6 });
        parameter(call, TAG_BLOCK_MODE, Value::Enum(VALUE_BLOCK_MODE, BLOCK_MODE_GCM));
        parameter(call, TAG_PADDING, Value::Enum(VALUE_PADDING_MODE, PADDING_NONE));
        parameter(call, TAG_MAC_LENGTH, Value::Integer(128));
        if !app_id.is_empty() {
            parameter(call, TAG_APPLICATION_ID, Value::Blob(app_id));
        }
        parameter(call, TAG_NONCE, Value::Blob(nonce));
        parameter(call, TAG_PURPOSE, Value::Enum(VALUE_KEY_PURPOSE, PURPOSE_DECRYPT));
    }

    /// Open a decryption with the key service and keep hold of it.
    fn begin(&self, key_blob: &[u8], app_id: &[u8], nonce: &[u8], note: Option<&Token>) -> Result<Handle<'a>> {
        let device = self.device.as_ref().context("the older key service opens operations through its own call")?;
        let mut call = Parcel::call(DEVICE);
        call.i32(PURPOSE_DECRYPT);
        call.blob(key_blob);
        Self::gcm_params(&mut call, app_id, nonce);
        // A key guarded by the screen lock takes the note the secure world
        // wrote when the user answered it; one that is not guarded takes
        // nothing, and is refused nothing for carrying a note either.
        match note {
            Some(note) => vouched(&mut call, note),
            None => call.none(),
        }

        // The decryption the service opens outlives the reply that named
        // it, so take a share of it before the reply's room goes back.
        let reply = device.transact(BEGIN, &call).context("start a decryption")?;
        let mut read = reply.read();
        status::ok(&mut read).context("start a decryption")?;
        read.structure().context("read what the key service answered")?;
        read.i64().context("read the decryption's challenge")?;
        let params = read.i32().context("read how many parameters the decryption came back with")?;
        for _ in 0..params.max(0) {
            let end = read.structure().context("read a parameter the decryption came back with")?;
            read.go(end)?;
        }
        match read.object().context("read the decryption the key service opened")? {
            Some(h) => Handle::hold(reply.binder(), h),
            None => anyhow::bail!("the key service opened no decryption"),
        }
    }

    /// A key for the firmware running now, from one made under an older
    /// build. What it is bound to has to be given again, as `params` write
    /// it, or the service cannot tell it is the right key.
    fn upgrade(&self, key_blob: &[u8], params: impl FnOnce(&mut Parcel)) -> Result<Vec<u8>> {
        let device = self.device.as_ref().context("the older key service renews keys through its own call")?;
        let mut call = Parcel::call(DEVICE);
        call.blob(key_blob);
        params(&mut call);
        let reply = device.transact(UPGRADE_KEY, &call).context("renew the key")?;
        let mut read = reply.read();
        status::ok(&mut read).context("renew the key")?;
        read.blob().context("read the renewed key")
    }

    fn update(&self, operation: &Handle, input: &[u8]) -> Result<Vec<u8>> {
        let _ = self.device.as_ref().context("the older key service feeds operations through its own call")?;
        let mut call = Parcel::call(OPERATION);
        call.blob(input);
        call.none();
        call.none();
        let reply = operation.transact(UPDATE, &call).context("feed the decryption")?;
        let mut read = reply.read();
        status::ok(&mut read).context("feed the decryption")?;
        read.blob().context("read what the decryption gave back")
    }

    fn finish(&self, operation: &Handle) -> Result<Vec<u8>> {
        let _ = self.device.as_ref().context("the older key service closes operations through its own call")?;
        let mut call = Parcel::call(OPERATION);
        call.opt_blob(None);
        call.opt_blob(None);
        call.none();
        call.none();
        call.opt_blob(None);
        let reply = operation.transact(FINISH, &call).context("close the decryption")?;
        let mut read = reply.read();
        status::ok(&mut read).context("close the decryption, which is where a wrong key is refused")?;
        read.blob().context("read what the decryption ended with")
    }

    fn abort(&self, operation: &Handle) -> Result<()> {
        let _ = self.device.as_ref().context("the older key service drops operations through its own call")?;
        let reply = operation.transact(ABORT, &Parcel::call(OPERATION)).context("drop the decryption")?;
        status::ok(&mut reply.read()).context("drop the decryption")
    }

    /// Whether the secure world will unwrap the key at all: a decryption is
    /// opened on it under a nonce of nothing and dropped again, which reads
    /// nothing and changes nothing. It tells a key the secure world cannot
    /// unwrap, as one made under another build or bound to something not
    /// given back to it is, apart from one that merely decrypts to nothing.
    pub fn usable(&self, key_blob: &[u8], app_id: &[u8]) -> Result<()> {
        let _ = (key_blob, app_id);
        let operation = self.begin(key_blob, app_id, &[0; NONCE_BYTES], None)?;
        self.abort(&operation)
    }
}

/// How much room one setting takes: its tag, which arm of the union is set,
/// the union's eight-byte value, and the pair of words naming any bytes the
/// arm carries.
const SETTING_BYTES: usize = 32;

/// Where in a setting the pair naming the bytes it carries lies.
const SETTING_BYTES_AT: usize = 16;

/// How much room an authentication token takes: the challenge, the user, the
/// authenticator, the kind, the time, and the pair naming its seal.
const TOKEN_BYTES: usize = 56;

/// Where in a token the pair naming its seal lies.
const TOKEN_SEAL_AT: usize = 40;

/// One setting: a tag, which arm of the union is set, the union's value, and
/// any bytes the arm carries.
struct Setting {
    tag: u32,
    arm: u32,
    value: u64,
    blob: Vec<u8>,
}

impl Setting {
    /// A scalar arm: the tag, which arm is set, and the union's value.
    fn scalar(tag: u32, arm: u32, value: u32) -> Setting {
        Setting { tag, arm, value: value as u64, blob: Vec::new() }
    }

    /// A byte-string arm: the union is empty and the bytes ride beside it.
    fn bytes(tag: u32, value: &[u8]) -> Setting {
        Setting { tag, arm: 0, value: 0, blob: value.to_vec() }
    }
}

/// Write settings the way the older layout wants them: a run of records of
/// 32 bytes each holding the tag, which arm is set, the union's value and the
/// pair naming the record's bytes, with the bytes of each record named as
/// sitting inside that record.
fn hidl_settings(call: &mut Message, settings: &[Setting]) {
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

/// The settings a GCM decryption opens with: the nonce and what the operation
/// runs on. The purpose is not among them — the call that starts a decryption
/// already names it, and this layout refuses a key parameter that repeats it.
/// Everything else the operation needs the blob of the key itself already
/// says, which is also all the phone's own volume manager hands the key
/// service for the same kind of decryption.
fn hidl_gcm_settings(app_id: &[u8], nonce: &[u8]) -> Vec<Setting> {
    let mut settings = vec![
        Setting::bytes(TAG_NONCE as u32, nonce),
        Setting::scalar(TAG_ALGORITHM as u32, ARM_ALGORITHM, ALGORITHM_AES as u32),
        Setting::scalar(TAG_BLOCK_MODE as u32, ARM_BLOCK_MODE, BLOCK_MODE_GCM as u32),
        Setting::scalar(TAG_PADDING as u32, ARM_PADDING, PADDING_NONE as u32),
        Setting::scalar(TAG_MAC_LENGTH as u32, ARM_MAC_LENGTH, MAC_BITS),
    ];
    if !app_id.is_empty() {
        settings.push(Setting::bytes(TAG_APPLICATION_ID as u32, app_id));
    }
    settings
}

/// An authentication token the way the older layout wants one: 56 bytes of
/// challenge, user, authenticator, kind, time and the pair naming the seal.
fn hidl_token(call: &mut Message, note: Option<&Token>) {
    let mut fields = [0u8; TOKEN_BYTES];
    let seal = match note {
        Some(n) => {
            fields[0..8].copy_from_slice(&(n.challenge as u64).to_le_bytes());
            fields[8..16].copy_from_slice(&(n.user as u64).to_le_bytes());
            fields[16..24].copy_from_slice(&(n.authenticator as u64).to_le_bytes());
            fields[24..28].copy_from_slice(&(n.kind as u32).to_le_bytes());
            fields[32..40].copy_from_slice(&(n.when as u64).to_le_bytes());
            n.mac.clone()
        }
        None => Vec::new(),
    };
    let seal_at = call.hold(&seal);
    fields[TOKEN_SEAL_AT..TOKEN_SEAL_AT + 8].copy_from_slice(&seal_at.to_le_bytes());
    fields[TOKEN_SEAL_AT + 8..TOKEN_BYTES].copy_from_slice(&(seal.len() as u64).to_le_bytes());
    let at = call.hold(&fields);
    let token = call.object(at, TOKEN_BYTES);
    call.inside(token, TOKEN_SEAL_AT, seal_at, seal.len());
}

/// A verification token the older layout wants: 56 bytes of nothing, saying
/// that nothing was verified.
fn hidl_verification_token(call: &mut Message) {
    let at = call.hold(&[0u8; TOKEN_BYTES]);
    let token = call.object(at, TOKEN_BYTES);
    call.inside(token, 16, 0, 0);
    call.inside(token, TOKEN_SEAL_AT, 0, 0);
}

/// Step over the run of settings a reply carries: the pair naming them, the
/// records themselves, and the bytes each record names.
fn hidl_skip_settings(read: &mut HidlAnswer, what: &str) -> Result<()> {
    let (pair, _) = read.run().with_context(|| format!("step over the pair naming the settings the key service {what}"))?;
    let count = match pair {
        0 => 0,
        _ => u64::from_le_bytes(HidlAnswer::bytes_of(pair, 16)[8..16].try_into().expect("eight bytes")),
    };
    read.skip().with_context(|| format!("step over the settings the key service {what}"))?;
    for _ in 0..count {
        read.skip().with_context(|| format!("step over the bytes a setting names {what}"))?;
    }
    Ok(())
}

/// The message that starts a decryption.
fn hidl_begin_message(interface: &str, key_blob: &[u8], app_id: &[u8], nonce: &[u8], note: Option<&Token>) -> Message {
    let mut call = Message::call(interface);
    call.u32(PURPOSE_DECRYPT as u32);
    call.bytes(key_blob);
    hidl_settings(&mut call, &hidl_gcm_settings(app_id, nonce));
    hidl_token(&mut call, note);
    call
}

/// The message that asks for a key in its raw form. Nothing is bound to a
/// storage key, so neither a client nor any data of its own is named.
fn hidl_export_message(interface: &str, key_blob: &[u8]) -> Message {
    let mut call = Message::call(interface);
    call.u32(KEY_FORMAT_RAW);
    call.bytes(key_blob);
    call.bytes(&[]);
    call.bytes(&[]);
    call
}

/// The message that feeds a decryption, carries it on or closes it.
fn hidl_operation_message(interface: &str, code: u32, operation: u64, input: &[u8]) -> Message {
    let mut call = Message::call(interface);
    call.u64(operation);
    hidl_settings(&mut call, &[]);
    call.bytes(input);
    if code == HARDWARE_FINISH {
        call.bytes(&[]);
    }
    hidl_token(&mut call, None);
    hidl_verification_token(&mut call);
    call
}

fn hidl_ok(read: &mut HidlAnswer, what: &str) -> Result<()> {
    read.status().with_context(|| format!("have the key service {what}"))?;
    let code = read.i32().with_context(|| format!("read the key service's answer when it {what}"))?;
    match code {
        0 => Ok(()),
        KEY_REQUIRES_UPGRADE => bail!("the key needs to be renewed for the firmware running now"),
        _ => bail!("the key service refused to {what}, error code {code}"),
    }
}

/// Renew a storage key on the older key service: it is bound to nothing, so
/// no setting is given. Answers the renewed key, still in its wrapped form.
fn hidl_renew_storage_key(handle: &Handle<'_>, interface: &'static str, key_blob: &[u8]) -> Result<Vec<u8>> {
    let mut call = Message::call(interface);
    call.bytes(bare_key(key_blob));
    hidl_settings(&mut call, &[]);
    let reply = handle.transact(HARDWARE_UPGRADE, &call).context("renew the storage key")?;
    let mut read = HidlAnswer::new(reply.bytes());
    hidl_ok(&mut read, "renew the storage key")?;
    read.run().context("step over the pair naming the renewed storage key")?;
    let (at, length) = read.run().context("read where the renewed storage key lies")?;
    Ok(HidlAnswer::bytes_of(at, length).to_vec())
}

impl<'a> KeyMint<'a> {
    /// Feed a decryption, carry it on, or close it, answering whatever bytes it
    /// gave back. Each of these is a call on the key service itself, opened
    /// with the handle of the decryption.
    fn hidl_operation(
        &self,
        device: &Handle<'a>,
        operation: u64,
        interface: &'static str,
        code: u32,
        input: &[u8],
        what: &str,
    ) -> Result<Vec<u8>> {
        let call = hidl_operation_message(interface, code, operation, input);
        let reply = device.transact(code, &call).with_context(|| format!("{what} with the older key service"))?;
        let mut read = HidlAnswer::new(reply.bytes());
        hidl_ok(&mut read, what)?;
        if code == HARDWARE_UPDATE {
            read.u32().with_context(|| format!("read how much the decryption took when it could {what}"))?;
        }
        hidl_skip_settings(&mut read, what)?;
        read.run().with_context(|| format!("step over the pair naming what came back when the decryption could {what}"))?;
        let (at, length) = read.run().with_context(|| format!("read where what came back lies after the decryption could {what}"))?;
        Ok(HidlAnswer::bytes_of(at, length).to_vec())
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_are_written_as_records_with_their_bytes_beside_them() {
        use skyward_binder::parcel::Payload;
        let mut call = Message::call("test");
        let settings = hidl_gcm_settings(b"app", b"0123456789ab");
        hidl_settings(&mut call, &settings);
        let values = call.values();
        // The name and its padding, the pair naming the records, the records
        // themselves, then one address for the bytes of each record.
        assert_eq!(values.len(), 12 + 2 * 40 + settings.len() * SETTING_BYTES + settings.len() * 40);
        // The pair and the records are always there; a setting only names
        // bytes when it carries some.
        let carrying = settings.iter().filter(|s| !s.blob.is_empty()).count();
        assert_eq!(call.addresses().len(), 2 + carrying);
        // The nonce, and the name of the application, are carried.
        assert_eq!(carrying, 2);
    }

    /// Walk every address of a message in the order the driver reads them and
    /// check the only order it takes: an address names another one that came
    /// before it, and two addresses inside the same one are named in
    /// increasing order, far enough apart for a word each.
    fn the_driver_can_follow(m: &Message) {
        use skyward_binder::parcel::Payload;
        let values = m.values();
        let mut last: std::collections::HashMap<u64, u64> = std::collections::HashMap::new();
        for (index, at) in m.addresses().iter().enumerate() {
            let raw = &values[*at as usize..*at as usize + 40];
            let flags = u32::from_le_bytes(raw[4..8].try_into().unwrap());
            let parent = u64::from_le_bytes(raw[24..32].try_into().unwrap());
            let offset = u64::from_le_bytes(raw[32..40].try_into().unwrap());
            if flags == 0 {
                assert_eq!(parent, 0, "address {index} stands on its own but names a parent");
                continue;
            }
            assert!(parent < index as u64, "address {index} names address {parent}, which does not come before it");
            if let Some(before) = last.insert(parent, offset) {
                assert!(offset >= before + 8, "address {index} names bytes at {offset} inside address {parent}, after another at {before}");
            }
        }
    }

    #[test]
    fn the_driver_can_follow_a_decryption_being_started() {
        the_driver_can_follow(&hidl_begin_message("a.b@1.0::IC", b"key", b"app", b"0123456789ab", None));
        the_driver_can_follow(&hidl_begin_message("a.b@1.0::IC", b"key", b"", b"0123456789ab", None));
    }

    #[test]
    fn the_driver_can_follow_a_decryption_being_fed_and_closed() {
        let note = Token { challenge: 1, user: 0, authenticator: 2, kind: 1, when: 3, mac: vec![9; 32] };
        the_driver_can_follow(&hidl_begin_message("a.b@1.0::IC", b"key", b"app", b"0123456789ab", Some(&note)));
        the_driver_can_follow(&hidl_operation_message("a.b@1.0::IC", HARDWARE_UPDATE, 7, b"body"));
        the_driver_can_follow(&hidl_operation_message("a.b@1.0::IC", HARDWARE_FINISH, 7, b""));
        the_driver_can_follow(&hidl_operation_message("a.b@1.0::IC", HARDWARE_ABORT, 7, b""));
    }

    #[test]
    fn the_driver_can_follow_a_storage_key_being_exported_and_renewed() {
        the_driver_can_follow(&hidl_export_message("a.b@1.0::IC", b"key"));
        let mut renew = Message::call("a.b@1.0::IC");
        renew.bytes(b"key");
        hidl_settings(&mut renew, &[]);
        the_driver_can_follow(&renew);
    }
}
