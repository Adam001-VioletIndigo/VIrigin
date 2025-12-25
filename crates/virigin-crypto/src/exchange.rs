//! Agreeing with the secure world on the key it signs its notes with.
//!
//! This is the Linux-key-exchange half of the agreement: the calls that draw
//! this program's own key and ask each part for theirs, and the arithmetic
//! that turns them into the key. Picked up by the module beside it.

use anyhow::{Context, Result};
use skyward_binder::parcel::{Parcel, Reader};
use skyward_binder::status;

/// The part of the secure world a phone whose services offer Linux key exchange
/// instead of the agreement registers as.
pub const KEY_EXCHANGE_INTERFACE: &str = "android.hardware.security.sharedsecret.IKeyExchange";

/// The key this program brings to the exchange, and the public key that
/// stands for it: 32 bytes each, as Curve25519 wants them.
pub struct Device {
    secret: [u8; 32],
    pub public: [u8; 32],
}

impl Device {
    /// A key drawn afresh from the operating system's own source of randomness.
    pub fn draw() -> Result<Device> {
        let secret = random_bytes::<32>().context("draw the key this program brings to the exchange")?;
        let public = x25519(&secret, &BASEPOINT);
        Ok(Device { secret, public })
    }
}

/// The label Android's key service works the agreed key under.
const LABEL: &[u8] = b"Keymaster shared secret v1";

/// Have every part of the secure world named agree on the key they sign their
/// notes with in the way a phone with the Linux key exchange does: each is told
/// this program's public key and answers with its own, and the key is then
/// worked out from them in a fixed order. Returns it.
#[cfg(target_os = "android")]
pub fn exchanged(binder: &skyward_binder::driver::Binder, names: &[String]) -> Result<[u8; 32]> {
    let device = Device::draw()?;
    let mut publics = Vec::with_capacity(names.len());
    for name in names {
        let at = skyward_binder::service::find(binder, name)?.with_context(|| {
            format!("{name} is not running; the phone's key service has to be started first")
        })?;
        let reply = at.transact(GET_KEY_EXCHANGE, &ask_public(&device.public))?;
        publics.push(theirs(&mut reply.read(), name)?);
    }
    let mut shared: Vec<[u8; 32]> = publics.iter().map(|p| x25519(&device.secret, p)).collect();
    shared.push(device.public);
    let ikm: Vec<u8> = shared.concat();
    Ok(hkdf_sha256(&ikm, LABEL, &[]))
}

const GET_KEY_EXCHANGE: u32 = 3;
fn ask_public(public: &[u8; 32]) -> Parcel {
    let mut call = Parcel::call(KEY_EXCHANGE_INTERFACE);
    call.blob(public);
    call
}

/// The public key one part of the secure world answered with, checked for a
/// length the arithmetic can use.
fn theirs(read: &mut Reader, name: &str) -> Result<[u8; 32]> {
    status::ok(read).with_context(|| format!("ask {name} for the key it brings to the exchange"))?;
    let got = read.blob().with_context(|| format!("read the key {name} answered with"))?;
    got.as_slice()
        .try_into()
        .map_err(|_| anyhow::anyhow!("{name} answered with {} bytes, not 32", got.len()))
}

/// The point on Curve25519 that every public key is worked out from.
const BASEPOINT: [u8; 32] = [9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// The result of a wide sum or difference, modulo 2^255 - 19, in 16 limbs of 16 bits.

/// Bytes drawn from the kernel's own source of randomness.
fn random_bytes<const N: usize>() -> Result<[u8; N]> {
    let mut out = [0u8; N];
    let mut filled = 0;
    while filled < N {
        let got = unsafe {
            libc::getrandom(out[filled..].as_mut_ptr().cast::<libc::c_void>(), N - filled, 0)
        };
        if got < 0 {
            let e = std::io::Error::last_os_error();
            anyhow::ensure!(e.kind() == std::io::ErrorKind::Interrupted, "getrandom: {e}");
            continue;
        }
        filled += got as usize;
    }
    Ok(out)
}

/// One limb of a wide number: 16 bits, held in 32 so that products can be summed
/// many deep without carrying.
type Limb = u32;
const LIMBS: usize = 16;

/// A point of Curve25519 in its Montgomery form, in limbs of 16 bits.
type Point = [Limb; LIMBS];

/// Bring a key's bytes to a point's limbs, little end of the number first.
fn point_of(bytes: &[u8; 32]) -> Point {
    let mut p = [0u32; LIMBS];
    for (i, limb) in p.iter_mut().enumerate() {
        *limb = u32::from(bytes[2 * i]) | (u32::from(bytes[2 * i + 1]) << 8);
    }
    p
}

/// A point's limbs back to bytes, the inverse of `point_of`.
fn bytes_of(p: &Point) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (i, limb) in p.iter().enumerate() {
        out[2 * i] = *limb as u8;
        out[2 * i + 1] = (*limb >> 8) as u8;
    }
    out
}

/// The prime the field holds, 2^255 - 19.
/// 2^255 - 19, in sixteen 16-bit parts, lowest first.
const PRIMAL: [u32; LIMBS] = [0xffed, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0x7fff];
/// 2 * PRIMAL, for subtracting without going below zero on the way.
const TWICE_PRIMAL: [u32; LIMBS] = [0xffda, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff];

/// The wide form taken down until no lane is above 2^16-1 and no carry is left in
/// the top four, so that folding it below 2^240 cannot overflow.
fn reduce(mut wide: [u32; 32]) -> [u32; 32] {
    for i in 0..31 {
        let up = wide[i] >> 16;
        wide[i] &= 0xffff;
        wide[i + 1] = wide[i + 1].wrapping_add(up);
    }
    wide
}

/// The wide value taken down modulo 2^255 - 19 into 16 limbs. Everything above
/// the sixteenth limb is worth 2^256 per unit there, which is 38 more than a
/// turn of the field, so the whole upper half is multiplied by 38 and added back
/// at the bottom. Nothing up there is dropped: a product's upper half is a
/// 256-bit number in its own right, not a handful of limbs.
fn fold(wide: [u32; 32]) -> Point {
    let wide = reduce(wide);
    let mut out = [0u32; LIMBS];
    let mut carry: u64 = 0;
    for i in 0..LIMBS {
        let v = wide[i] as u64 + (wide[LIMBS + i] as u64) * 38 + carry;
        out[i] = (v & 0xffff) as u32;
        carry = v >> 16;
    }
    // What is left over sits at 2^256 once more, and is worth 38 at the bottom.
    let mut lowered = carry * 38;
    let mut i = 0;
    while lowered > 0 && i < LIMBS {
        let v = lowered + out[i] as u64;
        out[i] = (v & 0xffff) as u32;
        lowered = v >> 16;
        i += 1;
    }
    if lowered > 0 {
        out[0] = out[0].wrapping_add((lowered * 38) as u32);
        let mut carry = 0u32;
        for limb in out.iter_mut() {
            let v = *limb + carry;
            *limb = v & 0xffff;
            carry = v >> 16;
        }
    }
    out
}
/// The field value brought below the prime: the one form that is written out.
/// What the arithmetic leaves behind can still be up to twice the field.
fn freeze(a: &Point) -> Point {
    let mut out = *a;
    while !below_prime(&out) {
        let mut borrow = 0i64;
        for i in 0..LIMBS {
            let v = out[i] as i64 - PRIMAL[i] as i64 - borrow;
            if v < 0 {
                out[i] = (v + 0x10000) as u32;
                borrow = 1;
            } else {
                out[i] = v as u32;
                borrow = 0;
            }
        }
    }
    out
}

/// Whether a field value, limbs lowest first, stands below the prime.
fn below_prime(a: &Point) -> bool {
    for i in (0..LIMBS).rev() {
        if a[i] < PRIMAL[i] {
            return true;
        }
        if a[i] > PRIMAL[i] {
            return false;
        }
    }
    false
}

/// The sum of two field values laid over 32 limbs.
fn wide_sum(a: &Point, b: &Point) -> [u32; 32] {
    let mut wide = [0u32; 32];
    for i in 0..LIMBS {
        wide[i] = a[i] + b[i];
    }
    wide
}

/// The difference of two field values laid over 32 limbs, with twice the prime
/// added to the first so that nothing goes below zero.
fn wide_lane_difference(a: &[u32; LIMBS], b: &[u32; LIMBS]) -> [u32; 32] {
    let mut wide = [0u32; 32];
    let mut carry = 0u32;
    for i in 0..LIMBS {
        let value = a[i] + TWICE_PRIMAL[i] - b[i] + carry;
        wide[i] = value & 0xffff;
        carry = value >> 16;
    }
    wide[LIMBS] = carry;
    wide
}

/// `a + b`, modulo the prime.
fn add(a: &Point, b: &Point) -> Point {
    fold(wide_sum(a, b))
}

/// `a - b`, modulo the prime.
fn sub(a: &Point, b: &Point) -> Point {
    fold(wide_lane_difference(a, b))
}

/// `a * b`, modulo the prime, laid over 32 limbs: quick, because the limbs are
/// small enough that the products and the carries fit with room to spare.
fn wide_product(a: &Point, b: &Point) -> [u32; 32] {
    let mut wide = [0u32; 32];
    for i in 0..LIMBS {
        let mut up: u32 = 0;
        for j in 0..LIMBS {
            let at = i + j;
            let sum = wide[at] as u64 + (a[i] as u64) * (b[j] as u64) + up as u64;
            wide[at] = (sum & 0xffff) as u32;
            up = (sum >> 16) as u32;
        }
        let mut at = i + LIMBS;
        while up > 0 && at < wide.len() {
            let sum = wide[at] as u64 + up as u64;
            wide[at] = (sum & 0xffff) as u32;
            up = (sum >> 16) as u32;
            at += 1;
        }
    }
    wide
}
/// `a * b`, modulo the prime.
fn mul(a: &Point, b: &Point) -> Point {
    fold(wide_product(a, b))
}

/// `a * a`, modulo the prime.
fn square(a: &Point) -> Point {
    mul(a, a)
}

/// `a` raised to the power `e`, modulo the prime, squaring and multiplying.
fn power(a: &Point, e: &[u8; 32]) -> Point {
    let mut result = point_of(&ONE);
    for bit in (0..255).rev() {
        result = square(&result);
        if (e[bit / 8] >> (bit % 8)) & 1 == 1 {
            result = mul(&result, a);
        }
    }
    result
}

/// `a` raised to the power the prime less two, its inverse where it has one.
fn invert(a: &Point) -> Point {
    power(a, &INVERT_POWER)
}
/// A public key with the top bit of its last byte cleared, as RFC 7748 asks.
fn clamped_public(bytes: &[u8; 32]) -> [u8; 32] {
    let mut p = *bytes;
    p[31] &= 0x7f;
    p
}

/// The X25519 function: the u-coordinate that `scalar` moves the base point to,
/// worked from the public key `theirs` alone. RFC 7748, section 5.
pub fn x25519(scalar: &[u8; 32], theirs: &[u8; 32]) -> [u8; 32] {
    let mut k = *scalar;
    k[0] &= 248;
    k[31] &= 127;
    k[31] |= 64;
    let x1 = point_of(&clamped_public(theirs));
    let mut x2 = point_of(&ONE);
    let mut z2 = point_of(&ZERO);
    let mut x3 = x1;
    let mut z3 = point_of(&ONE);
    let mut swap = false;
    for t in (0..255).rev() {
        let bit = (k[t / 8] >> (t % 8)) & 1 == 1;
        swap ^= bit;
        if swap {
            std::mem::swap(&mut x2, &mut x3);
            std::mem::swap(&mut z2, &mut z3);
        }
        swap = bit;
        let a = add(&x2, &z2);
        let aa = square(&a);
        let b = sub(&x2, &z2);
        let bb = square(&b);
        let e = sub(&aa, &bb);
        let c = add(&x3, &z3);
        let d = sub(&x3, &z3);
        let da = mul(&d, &a);
        let cb = mul(&c, &b);
        x3 = square(&add(&da, &cb));
        z3 = mul(&x1, &square(&sub(&da, &cb)));
        x2 = mul(&aa, &bb);
        z2 = mul(&e, &add(&aa, &mul(&point_of(&MUL_121665), &e)));
    }
    if swap {
        std::mem::swap(&mut x2, &mut x3);
        std::mem::swap(&mut z2, &mut z3);
    }
    bytes_of(&freeze(&mul(&x2, &invert(&z2))))
}

/// One of the field.
const ONE: [u8; 32] = [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// The prime less two: the power that inverts a field value.
const INVERT_POWER: [u8; 32] = [
    0xeb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f,
];
/// Zero of the field.
const ZERO: [u8; 32] = [0u8; 32];

/// (A - 2) / 4 for Curve25519, the constant the ladder multiplies by.
const MUL_121665: [u8; 32] = [
    0x41, 0xdb, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

/// SHA-256's starting state: the first 32 bits of the fractional parts of the
/// square roots of the first eight primes.
const SHA256_START: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

/// The sixty-four round constants of SHA-256, likewise from the cube roots.
const SHA256_ROUNDS: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// SHA-256 of `data`.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut state = SHA256_START;
    let mut blocks = data.chunks_exact(64);
    for block in blocks.by_ref() {
        compress(block, &mut state);
    }
    let mut tail = [0u8; 64];
    let last = blocks.remainder();
    tail[..last.len()].copy_from_slice(last);
    tail[last.len()] = 0x80;
    if last.len() + 1 > 56 {
        compress(&tail, &mut state);
        tail = [0u8; 64];
    }
    let bits = (data.len() as u64).wrapping_mul(8);
    tail[56..].copy_from_slice(&bits.to_be_bytes());
    compress(&tail, &mut state);
    let mut out = [0u8; 32];
    for (i, word) in state.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// One block of sixty-four bytes mixed into the state.
fn compress(block: &[u8], state: &mut [u32; 8]) {
    let mut w = [0u32; 64];
    for i in 0..16 {
        w[i] = u32::from_be_bytes([block[4 * i], block[4 * i + 1], block[4 * i + 2], block[4 * i + 3]]);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ (!e & g);
        let t1 = h.wrapping_add(s1).wrapping_add(ch).wrapping_add(SHA256_ROUNDS[i]).wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let t2 = s0.wrapping_add(maj);
        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(t1);
        d = c;
        c = b;
        b = a;
        a = t1.wrapping_add(t2);
    }
    for (slot, add) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
        *slot = slot.wrapping_add(add);
    }
}

/// A block of the output of HKDF's expanding step, SHA-256's width.
const HASH_LEN: usize = 32;

/// HKDF with SHA-256, RFC 5869: the key material dried out under `salt`, then
/// The key the parts agree on, worked under the label the phone's key service
/// gives it: HKDF-SHA256, its salt empty, over every public key in order.
pub fn hkdf_sha256(secret: &[u8], salt: &[u8], info: &[u8]) -> [u8; 32] {
    // Extract: HMAC-SHA256 keyed by the salt, over the secret. The salt is the
    // key and is padded with zeroes to a whole block; an empty one is zeroes.
    let mut key = [0u8; 64];
    for (slot, byte) in key.iter_mut().zip(salt.iter()) {
        *slot = *byte;
    }
    let prk = hmac(&key, secret);
    // Expand: HMAC-SHA256 keyed by the intermediate key, over the label and the
    // block number one, which is the whole of the output asked for.
    let mut key = [0u8; 64];
    for (slot, byte) in key.iter_mut().zip(prk.iter()) {
        *slot = *byte;
    }
    let mut expand = Vec::with_capacity(info.len() + 1);
    expand.extend_from_slice(info);
    expand.push(1);
    hmac(&key, &expand)
}

/// HMAC-SHA256 of `message`, the key padded with zeroes to a secret block and
/// hashed first when it does not fit one.
fn hmac(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut block = [0u8; 64];
    if key.len() > block.len() {
        block[..32].copy_from_slice(&sha256(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Vec::with_capacity(64 + message.len());
    for byte in block {
        inner.push(byte ^ 0x36);
    }
    inner.extend_from_slice(message);
    let digest = sha256(&inner);
    let mut outer = [0u8; 96];
    for (i, byte) in block.iter().enumerate() {
        outer[i] = byte ^ 0x5c;
    }
    outer[64..].copy_from_slice(&digest);
    sha256(&outer)
}

/// HMAC-SHA256 of `message` under `key`, the key already a whole secret block.
fn hmac_over(key: &[u8; 64], message: &[u8]) -> [u8; 32] {
    let mut inner = Vec::with_capacity(64 + message.len());
    for byte in key {
        inner.push(byte ^ 0x36);
    }
    inner.extend_from_slice(message);
    let digest = sha256(&inner);
    let mut outer = [0u8; 96];
    for (i, byte) in key.iter().enumerate() {
        outer[i] = byte ^ 0x5c;
    }
    outer[64..].copy_from_slice(&digest);
    sha256(&outer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn array(bytes: &[u8]) -> [u8; 32] {
        let mut out = [0u8; 32];
        out.copy_from_slice(bytes);
        out
    }

    #[test]
    fn sha256_answers_with_the_published_values() {
        assert_eq!(hex(&sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(hex(&sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(
            hex(&sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_eq!(hex(&sha256(&[0x61; 1_000_000])), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    }

    #[test]
    fn x25519_answers_with_the_published_values() {
        // RFC 7748, section 5.2.
        let a = array(&unhex("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a"));
        let b = array(&unhex("5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb"));
        let a_public = x25519(&a, &BASEPOINT);
        let b_public = x25519(&b, &BASEPOINT);
        assert_eq!(hex(&a_public), "8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a");
        assert_eq!(hex(&b_public), "de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f");
        let shared = "4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742";
        assert_eq!(hex(&x25519(&a, &b_public)), shared);
        assert_eq!(hex(&x25519(&b, &a_public)), shared);
        // RFC 7748, section 6.1: one iteration, and a thousand.
        let mut k = array(&unhex("0900000000000000000000000000000000000000000000000000000000000000"));
        let mut u = k;
        for round in 1..=1_000 {
            let out = x25519(&k, &u);
            u = k;
            k = out;
            if round == 1 {
                assert_eq!(hex(&k), "422c8e7a6227d7bca1350b3e2bb7279f7897b87bb6854b783c60e80311ae3079");
            }
        }
        assert_eq!(hex(&k), "684cf59ba83309552800ef566f2f4d3c1c3887c49360e3875f2eb94d99532c51");
    }

    #[test]
    fn a_key_drawn_is_a_key_agreed() {
        let one = Device::draw().unwrap();
        let other = Device::draw().unwrap();
        assert_ne!(one.public, other.public);
        assert_eq!(x25519(&one.secret, &other.public), x25519(&other.secret, &one.public));
    }

    #[test]
    fn hkdf_answers_with_the_published_values() {
        // RFC 5869, test case 1, first block of output.
        let ikm = unhex("0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b");
        let salt = unhex("000102030405060708090a0b0c");
        let info = unhex("f0f1f2f3f4f5f6f7f8f9");
        assert_eq!(hex(&hkdf_sha256(&ikm, &salt, &info)), "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf");
    }
}

