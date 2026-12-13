//! All wire integers are big endian. Fixed length, canonical text frames.
pub const FRAME: usize = 128;
pub const HEADER: usize = 4 + 16 + 8 + 1 + 2;
pub const BODY: usize = HEADER + FRAME;
pub const WIRE: usize = BODY + 32;
pub type Id = [u8; 16];
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Header {
    pub id: Id,
    pub generation: u64,
    pub to_alice: bool,
    pub index: u16,
}
impl Header {
    pub fn encode(self) -> Vec<u8> {
        let mut v = b"PHM0".to_vec();
        v.extend(self.id);
        v.extend(self.generation.to_be_bytes());
        v.push(self.to_alice as u8);
        v.extend(self.index.to_be_bytes());
        v
    }
    pub fn parse(w: &[u8]) -> Option<Self> {
        if w.len() != WIRE || &w[..4] != b"PHM0" || w[28] > 1 {
            return None;
        }
        Some(Self {
            id: w[4..20].try_into().ok()?,
            generation: u64::from_be_bytes(w[20..28].try_into().ok()?),
            to_alice: w[28] == 1,
            index: u16::from_be_bytes(w[29..31].try_into().ok()?),
        })
    }
}
pub fn encode(s: &str) -> Option<[u8; FRAME]> {
    if s.is_empty() || s.len() > FRAME - 2 {
        return None;
    }
    let mut f = [0; FRAME];
    f[..2].copy_from_slice(&(s.len() as u16).to_be_bytes());
    f[2..2 + s.len()].copy_from_slice(s.as_bytes());
    Some(f)
}
pub fn decode(f: &[u8; FRAME]) -> Option<String> {
    let n = u16::from_be_bytes([f[0], f[1]]) as usize;
    if n == 0 || n > FRAME - 2 || f[2 + n..].iter().any(|&x| x != 0) {
        return None;
    }
    std::str::from_utf8(&f[2..2 + n]).ok().map(String::from)
}
#[test]
fn boundaries() {
    assert!(encode("").is_none());
    assert!(encode(&"é".repeat(64)).is_none());
    let s = "é".repeat(63);
    assert_eq!(decode(&encode(&s).unwrap()), Some(s));
    let mut f = encode("a").unwrap();
    f[2] = 255;
    assert!(decode(&f).is_none());
    assert!(decode(&[255; FRAME]).is_none());
    assert!(Header::parse(&[0; WIRE - 1]).is_none());
}

/// PHR1 transport plaintext types for PHO3 pairs. The random XChaCha nonce
/// doubles as the opaque message id. Relay never needs the PHM0 header.
pub mod mail {
    pub const PUT: u8 = 0xa0;
    pub const FETCH: u8 = 0xa1;
    pub const ACK_NEXT: u8 = 0xa2;
    pub const STORED: u8 = 0xa3;
    pub const PAGE: u8 = 0xa4;
    pub const CHANGED: u8 = 0xa5;
    pub const FREEZE: u8 = 0xa6;
    pub const FROZEN: u8 = 0xa7;
    pub const BLOCKED: u8 = 0xa8;
    pub const ID: usize = 24;
    pub const SIZE: usize = ID + super::WIRE + 16;
    pub const BATCH: usize = 4;
}
