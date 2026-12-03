//! Name/id rendering and the docs/book.md "Book identifiers" formulas.
//! Seeds are random bytes drawn by the CLI (or anything the pins
//! supply verbatim); this crate only renders them.

/// Base32 alphabet for counter names (no I/L/O/Q). Not a published
/// variant (docs/book.md "Names and ids").
const BASE32_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPRSTUVWXYZ";

/// Crockford base32 alphabet (no I/L/O/U), used for container ids.
/// Not the name alphabet above (docs/book.md "Book identifiers").
const CROCKFORD_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// base64url alphabet (RFC 4648 §5), used unpadded for book ids.
const BASE64URL_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Positional base32 rendering of a counter value ("0" for zero).
pub fn base32(mut v: u64) -> String {
    let mut digits = Vec::new();
    loop {
        digits.push(BASE32_ALPHABET[(v % 32) as usize]);
        v /= 32;
        if v == 0 {
            break;
        }
    }
    digits.reverse();
    String::from_utf8(digits).expect("alphabet is ASCII")
}

/// `container id` = `CR!` + 28 chars, where char *i* is
/// `crockford[bits]` for the *i*-th 5-bit group of the seed read as a
/// big-endian bit stream (bits `5i .. 5i+5`).
pub fn container_id(seed: &[u8; 32]) -> String {
    let mut s = String::from("CR!");
    for i in 0..28 {
        let bit = 5 * i;
        let byte = bit / 8;
        let shift = bit % 8;
        // take 5 bits starting at `bit` from the big-endian bit stream
        let window = ((seed[byte] as u16) << 8) | seed[byte + 1] as u16;
        let val = (window >> (16 - 5 - shift)) & 0x1F;
        s.push(CROCKFORD_ALPHABET[val as usize] as char);
    }
    s
}

/// `book_id` = unpadded base64url of a random (version 4) UUID — 22
/// chars, the last of which carries only 2 bits (`A`/`Q`/`g`/`w`) —
/// followed by a literal `0`. The seed is the UUID's 16 random bytes;
/// the RFC 4122 version (byte 6 high nibble = 4) and variant (byte 8
/// top bits = `10`) are forced as `uuid::Builder::from_random_bytes`
/// would.
pub fn book_id(seed: &[u8; 16]) -> String {
    let mut s = base64url_nopad(&uuid_v4(seed));
    s.push('0');
    s
}

/// The 16 seed bytes with the RFC 4122 version-4 and variant bits forced
/// (byte 6 high nibble = `0100`, byte 8 top bits = `10`), as
/// `uuid::Builder::from_random_bytes` would.
fn uuid_v4(seed: &[u8; 16]) -> [u8; 16] {
    let mut u = *seed;
    u[6] = (u[6] & 0x0F) | 0x40;
    u[8] = (u[8] & 0x3F) | 0x80;
    u
}

/// Unpadded base64url (RFC 4648 §5) of `bytes`.
fn base64url_nopad(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.len();
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let v = (b0 << 16) | (b1 << 8) | b2;
        for k in 0..=n {
            let idx = (v >> (18 - 6 * k)) & 0x3F;
            out.push(BASE64URL_ALPHABET[idx as usize] as char);
        }
    }
    out
}

/// `ASIN` = a version-4 UUID built from the 16-byte seed (same forcing
/// as `book_id`), rendered as 32 uppercase hex digits with no dashes
/// (docs/book.md "Book identifiers"). The same value is emitted as
/// both `ASIN` and `content_id`.
pub fn asin(seed: &[u8; 16]) -> String {
    uuid_v4(seed).iter().map(|b| format!("{b:02X}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base32_values() {
        assert_eq!(base32(0), "0");
        assert_eq!(base32(10), "A");
        assert_eq!(base32(31), "Z");
        assert_eq!(base32(32), "10");
        assert_eq!(base32(37), "15");
        // every digit, in order: no I, L, O or Q
        let digits: String = (0..32).map(base32).collect();
        assert_eq!(digits.as_bytes(), BASE32_ALPHABET);
    }

    #[test]
    fn container_id_reads_five_bit_groups_as_crockford() {
        // a seed whose first 28 five-bit groups are 0, 1, 2, … 27
        let mut seed = [0u8; 32];
        for v in 0..28u32 {
            for k in 0..5 {
                if v >> (4 - k) & 1 == 1 {
                    let bit = 5 * v + k;
                    seed[(bit / 8) as usize] |= 0x80 >> (bit % 8);
                }
            }
        }
        // Crockford, not the name alphabet: Q is a digit, U is not
        assert_eq!(container_id(&seed), "CR!0123456789ABCDEFGHJKMNPQRSTV");
    }

    // Made-up UUIDs that already carry version 4 / variant 10, so
    // rendering them changes no bit.
    const UUID_1: [u8; 16] = [
        0xab, 0xc2, 0x4a, 0x54, 0xca, 0x88, 0x45, 0x9a, 0xa9, 0x34, 0x10, 0x6a, 0x2d, 0x11, 0x15,
        0xa5,
    ];
    const UUID_2: [u8; 16] = [
        0xb9, 0x3a, 0x81, 0x2a, 0x2b, 0xc0, 0x47, 0xcf, 0xbb, 0x81, 0x9e, 0x0c, 0xc7, 0xf5, 0x16,
        0x17,
    ];

    #[test]
    fn book_id_is_base64url_uuid_v4_then_zero() {
        assert_eq!(book_id(&UUID_1), "q8JKVMqIRZqpNBBqLREVpQ0");
        // base64url: both '-' and '_'
        assert_eq!(book_id(&UUID_2), "uTqBKivAR8-7gZ4Mx_UWFw0");
        assert_eq!(base64url_nopad(&[]), "");
        assert_eq!(base64url_nopad(b"f"), "Zg");
        assert_eq!(base64url_nopad(b"fo"), "Zm8");
        assert_eq!(base64url_nopad(b"foo"), "Zm9v");
    }

    #[test]
    fn asin_is_uppercase_hex_uuid_v4() {
        assert_eq!(asin(&UUID_1), "ABC24A54CA88459AA934106A2D1115A5");
        // the version and variant bits are forced on any seed
        assert_eq!(asin(&[0x00; 16]), "00000000000040008000000000000000");
        assert_eq!(asin(&[0xFF; 16]), "FFFFFFFFFFFF4FFFBFFFFFFFFFFFFFFF");
    }
}
