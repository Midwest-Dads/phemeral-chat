//! Synthetic camera-decoder payloads, not images. No FEC.
use sha2::{Digest, Sha256};
const CHUNK: usize = 128;
const PREFIX: usize = 32 + 4 + 2;
pub const MAX: usize = 64 * 1024;
fn digest(b: &[u8]) -> [u8; 32] {
    Sha256::digest(b).into()
}
pub fn split(bytes: &[u8]) -> Option<Vec<Vec<u8>>> {
    if !(1..=MAX).contains(&bytes.len()) {
        return None;
    }
    let id = digest(bytes);
    Some(
        bytes
            .chunks(CHUNK)
            .enumerate()
            .map(|(i, c)| {
                let mut f = id.to_vec();
                f.extend((bytes.len() as u32).to_be_bytes());
                f.extend((i as u16).to_be_bytes());
                f.extend(c);
                f.extend(digest(&f));
                f
            })
            .collect(),
    )
}
#[derive(Default)]
pub struct Scanner {
    id: [u8; 32],
    len: usize,
    parts: Vec<Option<Vec<u8>>>,
    received: usize,
}
pub enum Scan {
    Pending { received: usize, total: usize },
    Complete(Vec<u8>),
}
#[derive(Debug)]
pub struct Invalid;
impl Scanner {
    pub fn accept(&mut self, f: &[u8]) -> Result<Scan, Invalid> {
        if !(PREFIX + 1 + 32..=PREFIX + CHUNK + 32).contains(&f.len()) {
            return Err(Invalid);
        }
        let (body, hash) = f.split_at(f.len() - 32);
        if digest(body) != hash {
            return Err(Invalid);
        }
        let id = f[..32].try_into().unwrap();
        let len = u32::from_be_bytes(f[32..36].try_into().unwrap()) as usize;
        let i = u16::from_be_bytes(f[36..38].try_into().unwrap()) as usize;
        let total = len.div_ceil(CHUNK);
        let data = &body[PREFIX..];
        if len > MAX || i >= total || data.len() != CHUNK.min(len - i * CHUNK) {
            return Err(Invalid);
        }
        if self.len == 0 {
            self.id = id;
            self.len = len;
            self.parts.resize(total, None)
        }
        if id != self.id || len != self.len {
            return Err(Invalid);
        }
        match &self.parts[i] {
            Some(p) if p != data => return Err(Invalid),
            Some(_) => {}
            None => {
                self.parts[i] = Some(data.to_vec());
                self.received += 1
            }
        }
        if self.received < total {
            return Ok(Scan::Pending {
                received: self.received,
                total,
            });
        }
        let bytes: Vec<u8> = self.parts.iter().flatten().flatten().copied().collect();
        *self = Self::default();
        if digest(&bytes) != id {
            return Err(Invalid);
        }
        Ok(Scan::Complete(bytes))
    }
}
#[test]
fn bounded_reassembly() {
    let bytes = vec![5; MAX];
    let mut frames = split(&bytes).unwrap();
    let mut s = Scanner::default();
    let last = frames.pop().unwrap();
    let mut bad = last.clone();
    bad[40] ^= 1;
    assert!(s.accept(&bad).is_err());
    for _ in 0..2 {
        assert!(matches!(
            s.accept(&last),
            Ok(Scan::Pending { received: 1, .. })
        ))
    }
    let first = frames.remove(0);
    for f in frames.iter().rev() {
        assert!(matches!(s.accept(f), Ok(Scan::Pending { .. })))
    }
    assert!(matches!(s.accept(&first),Ok(Scan::Complete(b)) if b==bytes));
    assert!(split(&vec![0; MAX + 1]).is_none());
}
