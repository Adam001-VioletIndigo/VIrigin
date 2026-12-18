//! The older layout, which the phone's hardware services still speak. A
//! call in it carries plain numbers the way the newer one does, but hands
//! anything longer over as an address: the driver copies what the address
//! points at into the far side's own room and rewrites the address to
//! match.
//!
//! What a run of bytes is named by is a pair of words: where the bytes lie
//! and how many there are. The bytes themselves follow as an address of
//! their own, saying they sit inside that pair. Records that hold bytes of
//! their own, such as a list of settings, are written the same way, and each
//! record's bytes say they sit inside the run of records at the record's own
//! offset.

use crate::parcel::Payload;
use anyhow::{bail, Context, Result};

/// An address a call hands over, as the driver carries it.
const ADDRESS: u32 = u32::from_be_bytes([b'p', b't', b'*', 0x85]);

/// An object in the sending process, as the driver carries it.
const OBJECT: u32 = u32::from_be_bytes([b's', b'h', b'*', 0x85]);

/// The bytes this address points at sit inside what another address of the
/// same call points at.
const INSIDE_ANOTHER: u32 = 1;

/// How much room an address takes among the values.
const ADDRESS_BYTES: usize = 40;

/// How much room an object takes among the values. The newer layout adds a
/// word saying how far the object's interface travels; this one does not.
const OBJECT_BYTES: usize = 24;

/// How much room the pair of words naming a run of bytes takes: where the
/// bytes lie, and how many there are.
const PAIR_BYTES: usize = 16;

/// What the driver copies for an address is rounded up to a whole word.
const WORD: u64 = 8;

/// A call being written. What the addresses point at is kept here too, so
/// it stays where it is until the driver has read it.
#[derive(Default)]
pub struct Message {
    data: Vec<u8>,
    addresses: Vec<u64>,
    held: Vec<Box<[u8]>>,
    pointed: u64,
}

impl Message {
    /// A message with no interface header, for values nested in another call.
    pub fn new() -> Message {
        Message::default()
    }

    /// A call to an interface, opened with the name the far side checks
    /// before it looks at anything the method itself takes.
    pub fn call(interface: &str) -> Message {
        let mut m = Message::default();
        m.data.extend_from_slice(interface.as_bytes());
        m.data.push(0);
        while !m.data.len().is_multiple_of(4) {
            m.data.push(0);
        }
        m
    }

    pub fn u32(&mut self, v: u32) {
        self.data.extend_from_slice(&v.to_le_bytes());
    }

    pub fn u64(&mut self, v: u64) {
        self.data.extend_from_slice(&v.to_le_bytes());
    }

    /// A run of bytes: the pair of words saying where they lie and how many
    /// there are, then the bytes themselves saying they sit inside it.
    pub fn bytes(&mut self, value: &[u8]) {
        self.raw(value, value.len(), value.len());
    }

    /// Text, which is a run of bytes with a terminator the count leaves out.
    pub fn text(&mut self, value: &str) {
        let mut raw = value.as_bytes().to_vec();
        raw.push(0);
        self.raw(&raw, value.len(), value.len() + 1);
    }

    /// A run of bytes the far side reads as one buffer, whatever it holds:
    /// the pair of words saying where the bytes lie and how many there are,
    /// then the bytes themselves. Answers which address of the call the bytes
    /// are, which is what bytes held in records inside the run name.
    pub fn raw(&mut self, value: &[u8], count: usize, length: usize) -> usize {
        if value.is_empty() || length == 0 {
            // An empty run of bytes is still a pair of words, told to name
            // nothing at all, with one address beside it for the nothing the
            // pair names: the far side steps over that address even when the
            // run is empty, and checks that it lies where it looked for it.
            let pair_at = self.keep(vec![0u8; PAIR_BYTES]);
            let which = self.address(pair_at, PAIR_BYTES, None);
            return self.address(0, 0, Some((which, 0)));
        }
        let at = self.hold(value);
        let mut pair = Vec::with_capacity(PAIR_BYTES);
        pair.extend_from_slice(&at.to_le_bytes());
        pair.extend_from_slice(&(count as u64).to_le_bytes());
        let pair_at = self.keep(pair);
        let which = self.address(pair_at, PAIR_BYTES, None);
        self.address(at, length, Some((which, 0)))
    }

    /// Hold on to bytes the driver will read, and say where they lie.
    pub fn hold(&mut self, bytes: &[u8]) -> u64 {
        self.keep(bytes.to_vec())
    }

    /// Write an address among the values for a run of bytes that stands on
    /// its own, and say which address of the call it is.
    pub fn object(&mut self, at: u64, length: usize) -> usize {
        self.address(at, length, None)
    }

    /// Write an address among the values for a run of bytes that sits inside
    /// another address of the same call, the given number of bytes into what
    /// that one points at. Answers which address of the call this is.
    pub fn inside(&mut self, parent: usize, offset: usize, at: u64, length: usize) -> usize {
        self.address(at, length, Some((parent, offset)))
    }

    fn keep(&mut self, bytes: Vec<u8>) -> u64 {
        if bytes.is_empty() {
            return 0;
        }
        let bytes = bytes.into_boxed_slice();
        let at = bytes.as_ptr() as u64;
        self.held.push(bytes);
        at
    }

    /// Write an address among the values and say where it sits, which is how
    /// the driver finds it. The answer is which address this is, for the one
    /// pointing inside it to name.
    ///
    /// An address for nothing at all is still written, because the far side
    /// steps over one for every run of bytes the call carries, but the
    /// driver is not told of it: there is nothing there for it to carry. Its
    /// parent is named all the same, since the far side checks that an
    /// address left out sits where it was expected to.
    fn address(&mut self, at: u64, length: usize, inside: Option<(usize, usize)>) -> usize {
        let which = self.addresses.len();
        if at != 0 {
            self.addresses.push(self.data.len() as u64);
        }
        self.data.extend_from_slice(&ADDRESS.to_le_bytes());
        self.data.extend_from_slice(&inside.map_or(0, |_| INSIDE_ANOTHER).to_le_bytes());
        self.data.extend_from_slice(&at.to_le_bytes());
        self.data.extend_from_slice(&(length as u64).to_le_bytes());
        self.data.extend_from_slice(&(inside.map_or(0, |(parent, _)| parent) as u64).to_le_bytes());
        self.data.extend_from_slice(&(inside.map_or(0, |(_, offset)| offset) as u64).to_le_bytes());
        if at != 0 {
            self.pointed += (length as u64).next_multiple_of(WORD);
        }
        which
    }
}

impl Payload for Message {
    fn values(&self) -> &[u8] {
        &self.data
    }

    fn addresses(&self) -> &[u64] {
        &self.addresses
    }

    fn pointed(&self) -> u64 {
        self.pointed
    }
}

/// Reads back what a hardware service answered.
pub struct Answer<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Answer<'a> {
    pub fn new(data: &'a [u8]) -> Answer<'a> {
        Answer { data, at: 0 }
    }

    /// Whether the call went through. A service that refused says so first,
    /// and says why in the text that follows.
    pub fn status(&mut self) -> Result<()> {
        let code = self.i32().context("read whether the service took the call")?;
        if code == 0 {
            return Ok(());
        }
        match self.text() {
            Ok(why) if !why.is_empty() => bail!("the service refused the call: {why}"),
            _ => bail!("the service refused the call with its code {code}"),
        }
    }

    pub fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().expect("four bytes")))
    }

    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("four bytes")))
    }

    pub fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().expect("eight bytes")))
    }

    /// A truth value: a byte, padded to four as everything is.
    pub fn bool(&mut self) -> Result<bool> {
        Ok(self.take(4)?[0] != 0)
    }

    /// The run of bytes an address in the reply names: where they lie and
    /// how many there are. An address for nothing at all names nothing.
    pub fn run(&mut self) -> Result<(u64, u64)> {
        let raw = self.take(ADDRESS_BYTES)?;
        let kind = u32::from_le_bytes(raw[0..4].try_into().expect("four bytes"));
        if kind != ADDRESS {
            bail!("the reply holds {kind:#x} where an address was expected");
        }
        let at = u64::from_le_bytes(raw[8..16].try_into().expect("eight bytes"));
        let length = u64::from_le_bytes(raw[16..24].try_into().expect("eight bytes"));
        Ok((at, length))
    }

    /// Step over an address in the reply without looking at what it names.
    pub fn skip(&mut self) -> Result<()> {
        self.take(ADDRESS_BYTES)?;
        Ok(())
    }

    /// The bytes an address read out of a reply names. The driver has
    /// already moved them into this program's own room, so they are read
    /// where they lie, and they stay there for as long as this program runs.
    pub fn bytes_of(at: u64, length: u64) -> &'static [u8] {
        if at == 0 {
            return &[];
        }
        unsafe { std::slice::from_raw_parts(at as *const u8, length as usize) }
    }

    /// The bytes an address in the reply points at. The driver has already
    /// moved them into this program's own room and rewritten the address,
    /// so they are read where they lie.
    pub fn pointed(&mut self) -> Result<&'a [u8]> {
        let (at, length) = self.run()?;
        if at == 0 {
            bail!("the service left out something the call asked for");
        }
        Ok(unsafe { std::slice::from_raw_parts(at as *const u8, length as usize) })
    }

    /// Text the far side wrote as its own value rather than as a pair.
    fn text(&mut self) -> Result<String> {
        let units = self.i32()?;
        if units < 0 {
            bail!("text of length {units} was read where some was expected");
        }
        let raw = self.take((units as usize + 1) * 2)?;
        while !self.at.is_multiple_of(4) && self.at < self.data.len() {
            self.at += 1;
        }
        let utf16: Vec<u16> = raw[..units as usize * 2].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        Ok(String::from_utf16_lossy(&utf16))
    }

    /// The handle of an object in the answering process.
    pub fn object(&mut self) -> Result<Option<u32>> {
        let raw = self.take(OBJECT_BYTES)?;
        let kind = u32::from_le_bytes(raw[0..4].try_into().expect("four bytes"));
        let handle = u32::from_le_bytes(raw[8..12].try_into().expect("four bytes"));
        Ok((kind == OBJECT).then_some(handle))
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.at + n;
        if end > self.data.len() {
            bail!("the reply holds {} bytes, {n} more were read at {}", self.data.len(), self.at);
        }
        let out = &self.data[self.at..end];
        self.at = end;
        Ok(out)
    }
}

/// The hardware service serving an interface as an instance, or nothing while
/// nothing has registered it.
#[cfg(target_os = "android")]
pub fn find<'a>(binder: &'a crate::driver::Binder, interface: &str, instance: &str) -> Result<Option<crate::driver::Handle<'a>>> {
    use crate::driver::Handle;
    // The directory the phone's hardware services register with, which is
    // a second one beside the directory the rest of the phone uses, and
    // the call that asks it for a service.
    const DIRECTORY: &str = "android.hidl.manager@1.0::IServiceManager";
    const GET: u32 = 1;
    let directory = binder.directory()?;
    let mut call = Message::call(DIRECTORY);
    call.text(interface);
    call.text(instance);
    let reply = directory.transact(GET, &call).with_context(|| format!("look up {interface}/{instance}"))?;
    let mut read = Answer::new(reply.bytes());
    read.status().with_context(|| format!("look up {interface}/{instance}"))?;
    match read.object().with_context(|| format!("read what the directory answered for {interface}"))? {
        Some(handle) => Ok(Some(Handle::hold(reply.binder(), handle)?)),
        None => Ok(None),
    }
}

/// The name a hardware service gives for the interface it was reached by,
/// which is what a call that changes nothing answers.
#[cfg(target_os = "android")]
pub fn describes(service: &crate::driver::Handle) -> Result<String> {
    // Every hardware service serves this interface besides its own, and a
    // call on it is named as being on it whatever else the service serves.
    const BASE: &str = "android.hidl.base@1.0::IBase";
    const DESCRIBE: u32 = 256_136_003;
    let reply = service.transact(DESCRIBE, &Message::call(BASE)).context("ask the service what it serves")?;
    let mut read = Answer::new(reply.bytes());
    read.status().context("ask the service what it serves")?;
    let pair = read.pointed().context("read the pair naming what the service serves")?;
    if pair.len() < PAIR_BYTES {
        bail!("the service answered a pair of {} bytes", pair.len());
    }
    let name = read.pointed().context("read the name of what the service serves")?;
    Ok(String::from_utf8_lossy(name.trim_suffix(&[0])).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a call's own values start, once its interface name is written.
    const OPENING: usize = 12;

    /// The address written at the given place, read the way the driver and
    /// the far side read one: its kind, its flags, what it points at, how
    /// much is there, which address it sits inside, and where in that one.
    fn address_at(m: &Message, at: usize) -> (u32, u32, u64, u64, u64, u64) {
        let raw = &m.data[at..at + ADDRESS_BYTES];
        (
            u32::from_le_bytes(raw[0..4].try_into().unwrap()),
            u32::from_le_bytes(raw[4..8].try_into().unwrap()),
            u64::from_le_bytes(raw[8..16].try_into().unwrap()),
            u64::from_le_bytes(raw[16..24].try_into().unwrap()),
            u64::from_le_bytes(raw[24..32].try_into().unwrap()),
            u64::from_le_bytes(raw[32..40].try_into().unwrap()),
        )
    }

    fn held(at: u64, length: usize) -> Vec<u8> {
        unsafe { std::slice::from_raw_parts(at as *const u8, length) }.to_vec()
    }

    #[test]
    fn a_call_opens_with_the_interface_name_and_a_terminator() {
        let m = Message::call("a.b@1.0::IC");
        assert_eq!(&m.data[..11], b"a.b@1.0::IC");
        assert_eq!(m.data.len(), 12, "the name, its terminator, and padding to four");
        assert_eq!(m.data[11], 0);
        assert!(m.addresses.is_empty());
    }

    #[test]
    fn numbers_are_written_where_they_fall() {
        let mut m = Message::call("a.b@1.0::IC");
        m.u32(7);
        m.u64(1 << 40);
        assert_eq!(m.data.len(), 12 + 4 + 8, "a word is not moved to a boundary of its own");
        assert_eq!(u32::from_le_bytes(m.data[12..16].try_into().unwrap()), 7);
        assert_eq!(u64::from_le_bytes(m.data[16..24].try_into().unwrap()), 1 << 40);
    }

    #[test]
    fn bytes_are_named_by_a_pair_and_then_pointed_at() {
        let mut m = Message::call("a.b@1.0::IC");
        m.bytes(&[1, 2, 3]);
        let pair = address_at(&m, OPENING);
        assert_eq!(pair.0, ADDRESS);
        assert_eq!(pair.1, 0, "the pair stands on its own");
        assert_eq!(pair.3, PAIR_BYTES as u64, "how much room the pair takes");
        let inner = address_at(&m, OPENING + ADDRESS_BYTES);
        assert_eq!(inner.1, INSIDE_ANOTHER, "the bytes sit inside the pair");
        assert_eq!(inner.2, pair.2, "and lie where the pair said they do");
        assert_eq!(inner.3, 3, "how many bytes there are");
        assert_eq!(inner.4, 0, "inside the first address of the call");
        assert_eq!(inner.5, 0);
        assert_eq!(held(inner.2, 3), vec![1, 2, 3]);
        assert_eq!(m.addresses, vec![OPENING as u64, (OPENING + ADDRESS_BYTES) as u64], "both are addresses the driver is told of");
        assert_eq!(m.pointed, PAIR_BYTES as u64 + WORD, "what it carries is rounded up to a word");
    }

    #[test]
    fn a_run_of_nothing_is_written_but_the_driver_is_not_told_of_it() {
        let mut m = Message::call("a.b@1.0::IC");
        m.bytes(&[]);
        assert_eq!(m.addresses, vec![OPENING as u64], "only the pair is one the driver carries");
        let pair = address_at(&m, OPENING);
        assert_eq!(pair.3, PAIR_BYTES as u64);
        let inner = address_at(&m, OPENING + ADDRESS_BYTES);
        assert_eq!(inner.1, INSIDE_ANOTHER, "the far side still steps over one");
        assert_eq!(inner.2, 0, "naming nothing");
        assert_eq!(inner.3, 0);
        assert_eq!(m.pointed, PAIR_BYTES as u64, "nothing is carried for what is not there");
    }

    #[test]
    fn text_counts_its_characters_and_carries_a_terminator() {
        let mut m = Message::call("a.b@1.0::IC");
        m.text("default");
        let pair = address_at(&m, OPENING);
        assert_eq!(pair.3, PAIR_BYTES as u64);
        let inner = address_at(&m, OPENING + ADDRESS_BYTES);
        assert_eq!(inner.3, 8, "the terminator is not counted");
        assert_eq!(held(inner.2, 8), b"default\0", "but it is carried");
    }

    #[test]
    fn bytes_in_a_run_of_records_name_the_run_where_it_lies() {
        let mut m = Message::call("a.b@1.0::IC");
        let run = m.raw(&[0; 64], 2, 64);
        m.inside(run, 48, 0, 0);
        let pair = address_at(&m, OPENING);
        assert_eq!(pair.3, PAIR_BYTES as u64, "the pair names where the records lie");
        let records = address_at(&m, OPENING + ADDRESS_BYTES);
        assert_eq!(records.3, 64, "the records themselves");
        assert_eq!(records.4, 0, "which stand inside the pair");
        let inner = address_at(&m, OPENING + 2 * ADDRESS_BYTES);
        assert_eq!(inner.1, INSIDE_ANOTHER);
        assert_eq!(inner.2, 0, "nothing at the second record's own place");
        assert_eq!(inner.4, 1, "inside the second address of the call, which is the records");
        assert_eq!(inner.5, 48, "48 bytes into them");
    }

    #[test]
    fn a_service_that_refused_the_call_is_an_error() {
        let mut reply = 3i32.to_le_bytes().to_vec();
        reply.extend_from_slice(&(-1i32).to_le_bytes());
        assert!(Answer::new(&reply).status().is_err());
        assert!(Answer::new(&0i32.to_le_bytes()).status().is_ok());
    }

    #[test]
    fn reading_past_the_end_of_a_reply_is_an_error() {
        assert!(Answer::new(&[]).i32().is_err());
        assert!(Answer::new(&[0; 8]).pointed().is_err());
    }

    #[test]
    fn a_truth_value_is_a_byte_padded_to_four() {
        let mut read = Answer::new(&[1, 0, 0, 0, 0, 0, 0, 0, 7, 0, 0, 0]);
        assert!(read.bool().unwrap());
        assert!(!read.bool().unwrap());
        assert_eq!(read.i32().unwrap(), 7, "what follows it starts four bytes on");
        assert!(Answer::new(&[1, 0]).bool().is_err());
    }
}
