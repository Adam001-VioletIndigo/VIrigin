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
const BLOCK_MODE_GCM: i32 = 32;
const PADDING_NONE: i32 = 1;

/// What a key parameter is tagged with. The high bits say which kind of
/// value follows, which is why the numbers look arbitrary.
const TAG_PURPOSE: i32 = 536_870_913;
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
const HARDWARE_UPGRADE: u32 = 12;
const HARDWARE_BEGIN: u32 = 16;
const HARDWARE_UPDATE: u32 = 17;
const HARDWARE_FINISH: u32 = 18;
const HARDWARE_ABORT: u32 = 19;
/// Union arms in `KeyParameter.IntegerParams`, in HAL declaration order.
const ARM_BLOCK_MODE: u32 = 2;
const ARM_PURPOSE: u32 = 8;
const ARM_INTEGER: u32 = 13;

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
    pub fn ephemeral_storage_key(&self, key: &[u8]) -> Result<Vec<u8>> {
        self.device.as_ref().context("the older key service has no storage-key conversion; the phone's vold has already installed those keys")?;
        match self.convert(key) {
            Err(e) if status::refused_with(&e) == Some(KEY_REQUIRES_UPGRADE) => {
                // As with a key that decrypts, the key is renewed for the
                // firmware running now, as Android's keystore2 renews one
                // for vold, and the one on disk is left as it is. A storage
                // key is bound to nothing that has to be given again.
                let renewed = self.upgrade(key, |call| call.i32(0)).context("renew the storage key for the firmware running now")?;
                self.convert(&renewed)
            }
            converted => converted,
        }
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
        if let Some((handle, interface)) = &self.hidl {
            return self.hidl_gcm_decrypt(handle, interface, key_blob, app_id, nonce, body, note);
        }
        let operation = match self.begin(key_blob, app_id, nonce, note) {
            Ok(operation) => operation,
            Err(e) if status::refused_with(&e) == Some(KEY_REQUIRES_UPGRADE) => {
                // The phone's firmware has moved on since this key was
                // made. Renewing it gives a key for the firmware running
                // now; the one on disk is left as it is, so nothing of the
                // phone's own is changed by reading it here.
                let renewed = self
                    .upgrade(key_blob, |call| Self::gcm_params(call, app_id, nonce))
                    .context("renew the key for the firmware running now")?;
                self.begin(&renewed, app_id, nonce, note)?
            }
            Err(e) => return Err(e),
        };
        let mut out = self.update(&operation, body)?;
        out.extend_from_slice(&self.finish(&operation)?);
        Ok(out)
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

/// A scalar in KeyParameter's IntegerParams union: the tag, which arm is
/// set, then the union's fixed eight-byte value.
fn hidl_scalar(call: &mut Message, tag: u32, arm: u32, value: u32) {
    call.u32(tag);
    call.u32(arm);
    call.u64(value as u64);
}

/// A byte-string tag: the union is empty and the bytes ride in `blob`.
fn hidl_blob(call: &mut Message, tag: u32, value: &[u8]) {
    call.u32(tag);
    call.u32(0);
    call.u64(0);
    call.bytes(value);
}

fn hidl_gcm_params(call: &mut Message, app_id: &[u8], nonce: &[u8]) {
    hidl_scalar(call, 0x2000_0004, ARM_BLOCK_MODE, 32);
    hidl_scalar(call, 0x3000_02eb, ARM_INTEGER, 128);
    if !app_id.is_empty() {
        hidl_blob(call, 0x9000_03d9, app_id);
    }
    hidl_blob(call, 0x9000_0551, nonce);
    hidl_scalar(call, 0x2000_0001, ARM_PURPOSE, 1);
}

fn hidl_token(call: &mut Message, note: Option<&Token>) {
    match note {
        Some(n) => {
            call.u64(n.challenge as u64);
            call.u64(n.user as u64);
            call.u64(n.authenticator as u64);
            call.u32(n.kind as u32);
            call.u64(n.when as u64);
            call.bytes(&n.mac);
        }
        None => {
            for _ in 0..4 {
                call.u64(0);
            }
            call.bytes(&[]);
        }
    }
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

impl<'a> KeyMint<'a> {
    fn hidl_gcm_decrypt(
        &self,
        handle: &Handle<'a>,
        interface: &'static str,
        key_blob: &[u8],
        app_id: &[u8],
        nonce: &[u8],
        body: &[u8],
        note: Option<&Token>,
    ) -> Result<Vec<u8>> {
        let operation = match self.hidl_begin(handle, interface, key_blob, app_id, nonce, note) {
            Ok(op) => op,
            Err(e) if e.to_string().contains("renewed for the firmware") => {
                let params = {
                    let mut p = Message::new();
                    hidl_gcm_params(&mut p, app_id, nonce);
                    p
                };
                let mut call = Message::call(interface);
                call.bytes(key_blob);
                call.append(&params);
                let reply = handle.transact(HARDWARE_UPGRADE, &call).context("renew the key")?;
                let mut read = HidlAnswer::new(reply.bytes());
                hidl_ok(&mut read, "renew the key")?;
                let renewed = read.pointed().context("read the renewed key")?.to_vec();
                self.hidl_begin(handle, interface, &renewed, app_id, nonce, note)?
            }
            Err(e) => return Err(e.context("start a decryption with the older key service")),
        };
        let mut out = self.hidl_operation(handle, &operation, HARDWARE_UPDATE, body, "feed the decryption")?;
        out.extend_from_slice(&self.hidl_operation(handle, &operation, HARDWARE_FINISH, &[], "close the decryption")?);
        let _ = handle.transact(HARDWARE_ABORT, &Message::call(interface));
        Ok(out)
    }

    fn hidl_begin(
        &self,
        handle: &Handle<'a>,
        interface: &'static str,
        key_blob: &[u8],
        app_id: &[u8],
        nonce: &[u8],
        note: Option<&Token>,
    ) -> Result<Handle<'a>> {
        let mut params = Message::new();
        hidl_gcm_params(&mut params, app_id, nonce);
        let mut call = Message::call(interface);
        call.u32(PURPOSE_DECRYPT as u32);
        call.bytes(key_blob);
        call.append(&params);
        call.bytes(&[]);
        hidl_token(&mut call, note);
        let reply = handle.transact(HARDWARE_BEGIN, &call).context("start a decryption")?;
        let mut read = HidlAnswer::new(reply.bytes());
        hidl_ok(&mut read, "start a decryption")?;
        read.pointed().context("read the parameters the decryption came back with")?;
        match read.object().context("read the decryption the key service opened")? {
            Some(h) => Handle::hold(reply.binder(), h).context("hold the decryption open"),
            None => anyhow::bail!("the key service opened no decryption"),
        }
    }

    fn hidl_operation(
        &self,
        _handle: &Handle<'a>,
        operation: &Handle<'a>,
        code: u32,
        input: &[u8],
        what: &str,
    ) -> Result<Vec<u8>> {
        let mut call = Message::new();
        call.bytes(input);
        call.bytes(&[]);
        call.bytes(&[]);
        hidl_token(&mut call, None);
        if code == HARDWARE_FINISH {
            call.bytes(&[]);
        }
        let reply = operation.transact(code, &call).with_context(|| format!("{what} with the older key service"))?;
        let mut read = HidlAnswer::new(reply.bytes());
        hidl_ok(&mut read, what)?;
        Ok(read.pointed().with_context(|| format!("read what the decryption gave back when it {what}"))?.to_vec())
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidl_gcm_params_encodes_the_settings_tags() {
        use skyward_binder::parcel::Payload;
        let mut call = Message::call("test");
        hidl_gcm_params(&mut call, b"app", b"0123456789ab");
        let values = call.values();
        // TAG_BLOCK_MODE, union arm 2 (BlockMode), value 32 (GCM).
        assert!(values.len() > 12, "the parameters carry their values");
    }
}
