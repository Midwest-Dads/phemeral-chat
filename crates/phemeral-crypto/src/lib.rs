pub mod ledger;
use hmac::{Hmac, Mac};
use phemeral_protocol::{self as wire, BODY, FRAME, HEADER, Header};
use sha2::Sha256;
pub const SLOT: usize = FRAME + 32;
fn mac(key: &[u8], data: &[u8]) -> Hmac<Sha256> {
    let mut m = Hmac::new_from_slice(key).expect("HMAC supports any key length");
    m.update(data);
    m
}
pub fn tag(key: &[u8], data: &[u8]) -> [u8; 32] {
    mac(key, data).finalize().into_bytes().into()
}
pub fn verified(key: &[u8], data: &[u8], tag: &[u8]) -> bool {
    mac(key, data).verify_slice(tag).is_ok()
}
pub fn seal(h: Header, slot: &[u8; SLOT], text: [u8; FRAME]) -> Vec<u8> {
    let mut w = h.encode();
    w.extend(text.iter().zip(slot).map(|(a, b)| a ^ b));
    w.extend(tag(&slot[FRAME..], &w));
    w
}
pub fn open(slot: &[u8; SLOT], w: &[u8]) -> Option<String> {
    Header::parse(w)?;
    if !verified(&slot[FRAME..], &w[..BODY], &w[BODY..]) {
        return None;
    }
    let f = std::array::from_fn(|i| w[HEADER + i] ^ slot[i]);
    wire::decode(&f)
}
#[test]
fn authenticate_every_byte() {
    let slot = [42; SLOT];
    let h = Header {
        id: [3; 16],
        generation: 1,
        to_alice: false,
        index: 0,
    };
    let mut w = seal(h, &slot, wire::encode("Hi").unwrap());
    for i in 0..w.len() {
        w[i] ^= 1;
        assert!(open(&slot, &w).is_none());
        w[i] ^= 1;
    }
    assert_eq!(open(&slot, &w).as_deref(), Some("Hi"));
}
