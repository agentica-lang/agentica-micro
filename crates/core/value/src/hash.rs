//! The hash of a map key (`vm/map.c`): an Int, Ref or UInt64 goes through the
//! finalizer of MurmurHash3 after an XOR with the run's key, String and Bytes
//! through SipHash-1-3 with its tag as the domain. The C VM draws its key at
//! the start of a run; this one has a fixed key, so a run is the same on every
//! board. Every step is on `u64`, never on `usize`.

use crate::value::{Repr, Value};

const KEY: [u64; 2] = [0x0123_4567_89ab_cdef, 0xfedc_ba98_7654_3210];

/// The domain of a String key, the tag in the C VM.
const STRING_DOMAIN: u64 = 5;
const BYTES_DOMAIN: u64 = 27;

fn int_hash(n: u64) -> u64 {
    let mut x = n ^ KEY[0];
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    x ^ (x >> 33)
}

struct Sip {
    v: [u64; 4],
}

impl Sip {
    fn round(&mut self) {
        let [mut v0, mut v1, mut v2, mut v3] = self.v;
        v0 = v0.wrapping_add(v1);
        v1 = v1.rotate_left(13) ^ v0;
        v0 = v0.rotate_left(32);
        v2 = v2.wrapping_add(v3);
        v3 = v3.rotate_left(16) ^ v2;
        v0 = v0.wrapping_add(v3);
        v3 = v3.rotate_left(21) ^ v0;
        v2 = v2.wrapping_add(v1);
        v1 = v1.rotate_left(17) ^ v2;
        v2 = v2.rotate_left(32);
        self.v = [v0, v1, v2, v3];
    }

    /// One block: `v3 ^= m`, a round, `v0 ^= m`.
    fn block(&mut self, m: u64) {
        self.v[3] ^= m;
        self.round();
        self.v[0] ^= m;
    }
}

fn siphash13(domain: u64, bytes: &[u8]) -> u64 {
    let mut s = Sip {
        v: [
            0x736f_6d65_7073_6575 ^ KEY[0],
            0x646f_7261_6e64_6f6d ^ KEY[1],
            0x6c79_6765_6e65_7261 ^ KEY[0],
            0x7465_6462_7974_6573 ^ KEY[1],
        ],
    };
    s.block(domain);
    let (words, tail) = bytes.as_chunks::<8>();
    for word in words {
        s.block(u64::from_le_bytes(*word));
    }
    let last = tail
        .iter()
        .rev()
        .fold(0u64, |m, b| (m << 8) | u64::from(*b));
    s.block(last | (u64::try_from(bytes.len()).unwrap_or(u64::MAX) << 56));
    s.v[2] ^= 0xff;
    s.round();
    s.round();
    s.round();
    s.v[0] ^ s.v[1] ^ s.v[2] ^ s.v[3]
}

/// The hash of an Int, UInt64, String or Bytes key; `None` for any other kind,
/// which no key is.
pub fn key_hash(key: &Value) -> Option<u64> {
    match &key.0 {
        Repr::Int(n) => Some(int_hash(n.cast_unsigned())),
        Repr::UInt64(n) => Some(int_hash(*n)),
        Repr::String(s) => Some(siphash13(STRING_DOMAIN, s.as_bytes())),
        Repr::OwnedString(s, _) => Some(siphash13(STRING_DOMAIN, s.as_bytes())),
        Repr::Bytes(bytes) => Some(siphash13(BYTES_DOMAIN, bytes)),
        _ => None,
    }
}
