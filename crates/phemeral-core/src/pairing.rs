use crate::{Conversation, Error, Id, Result, conversation::Epoch};
use phemeral_crypto::{SLOT, tag, verified};
use phemeral_optical::{self as optical, Scan};
use serde::{Deserialize, Serialize};

pub enum Progress {
    Scanning { received: usize, total: usize },
    Confirm(Vec<u8>),
}
#[derive(Serialize, Deserialize)]
pub(crate) struct Offer {
    pub id: Id,
    pub generation: u64,
    counts: [u16; 2],
    control: [u8; 32],
    pub material: Vec<u8>,
    auth: [u8; 32],
    pub(crate) challenge: Option<Id>,
}
fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0; N];
    getrandom::fill(&mut b).map_err(|_| Error::Random)?;
    Ok(b)
}
fn size(counts: [u16; 2]) -> Result<usize> {
    let slots = counts[0] as usize + counts[1] as usize;
    if counts.contains(&0) || slots > 400 {
        return Err(Error::Limit);
    }
    Ok(slots * SLOT)
}
impl Offer {
    pub fn count(&self, to_alice: bool) -> u16 {
        self.counts[to_alice as usize]
    }
    fn unsigned(&self) -> Vec<u8> {
        let mut b = b"PHO0".to_vec();
        b.extend(self.id);
        b.extend(self.generation.to_be_bytes());
        for n in self.counts {
            b.extend(n.to_be_bytes())
        }
        b.extend(self.control);
        b.extend(&self.material);
        b
    }
    fn bytes(&self) -> Vec<u8> {
        let mut b = self.unsigned();
        b.extend(self.auth);
        b
    }
    fn parse(b: &[u8]) -> Result<Self> {
        if b.len() < 96 || &b[..4] != b"PHO0" {
            return Err(Error::Rejected);
        }
        let counts = [
            u16::from_be_bytes(b[28..30].try_into().unwrap()),
            u16::from_be_bytes(b[30..32].try_into().unwrap()),
        ];
        if b.len() != 96 + size(counts)? {
            return Err(Error::Rejected);
        }
        Ok(Self {
            id: b[4..20].try_into().unwrap(),
            generation: u64::from_be_bytes(b[20..28].try_into().unwrap()),
            counts,
            control: b[32..64].try_into().unwrap(),
            material: b[64..b.len() - 32].to_vec(),
            auth: b[b.len() - 32..].try_into().unwrap(),
            challenge: None,
        })
    }
    pub fn valid_after(&self, prev: Option<&Self>) -> bool {
        size(self.counts) == Ok(self.material.len())
            && match prev {
                None => self.generation == 1 && self.auth == [0; 32],
                Some(p) => {
                    self.id == p.id
                        && self.generation == p.generation + 1
                        && verified(&p.control, &self.unsigned(), &self.auth)
                }
            }
    }
    fn transcript(&self, role: u8, nonce: Id) -> Vec<u8> {
        let mut b = vec![role];
        b.extend(nonce);
        b.extend(self.bytes());
        b
    }
    fn proof(&self, role: u8) -> Result<Vec<u8>> {
        let nonce = self.challenge.ok_or(Error::Rejected)?;
        let mut b = nonce.to_vec();
        b.extend(tag(&self.control, &self.transcript(role, nonce)));
        Ok(b)
    }
    fn check(&self, role: u8, b: &[u8]) -> Result<Id> {
        if b.len() != 48 {
            return Err(Error::Rejected);
        }
        let nonce = b[..16].try_into().unwrap();
        if self.challenge.is_some_and(|n| n != nonce)
            || !verified(&self.control, &self.transcript(role, nonce), &b[16..])
        {
            return Err(Error::Rejected);
        }
        Ok(nonce)
    }
}
impl Conversation {
    /// Alice creates a fresh generation. Persist before displaying any bytes.
    pub fn start(&mut self, alice: u16, bob: u16) -> Result<Vec<Vec<u8>>> {
        let counts = [alice, bob];
        let len = size(counts)?;
        self.store.change(|s| {
            if s.bob || s.pending.is_some() {
                return Err(Error::Pending);
            }
            if s.epochs.len() >= 32 {
                return Err(Error::Limit);
            }
            let mut material = vec![0; len];
            getrandom::fill(&mut material).map_err(|_| Error::Random)?;
            let mut o = Offer {
                id: random()?,
                generation: 1,
                counts,
                control: random()?,
                material,
                auth: [0; 32],
                challenge: None,
            };
            if let Some(prev) = s.last() {
                o.id = prev.id;
                o.generation = prev.generation + 1;
                o.auth = tag(&prev.control, &o.unsigned());
            }
            s.pending = Some(o);
            Ok(())
        })?;
        self.redisplay()
    }
    pub fn redisplay(&self) -> Result<Vec<Vec<u8>>> {
        let s = self.store.read()?;
        if s.bob {
            return Err(Error::Rejected);
        }
        let o = s.pending.ok_or(Error::Invalid)?;
        optical::split(&o.bytes()).ok_or(Error::Limit)
    }
    /// Bob may discard partial camera input, never durable consumption state.
    pub fn reset_scanner(&mut self) {
        self.scanner = Default::default()
    }
    pub fn scan(&mut self, frame: &[u8]) -> Result<Progress> {
        match self.scanner.accept(frame).map_err(|_| Error::Rejected)? {
            Scan::Pending { received, total } => Ok(Progress::Scanning { received, total }),
            Scan::Complete(bytes) => {
                let mut o = Offer::parse(&bytes)?;
                self.store.change(|s| {
                    if (!s.bob && s.last().is_some())
                        || s.epochs.len() >= 32
                        || !o.valid_after(s.last())
                    {
                        return Err(Error::Rejected);
                    }
                    if let Some(p) = &s.pending {
                        if !s.bob || p.bytes() != bytes {
                            return Err(Error::Pending);
                        }
                        return Ok(Progress::Confirm(p.proof(b'B')?));
                    }
                    o.challenge = Some(random()?);
                    let reply = o.proof(b'B')?;
                    s.bob = true;
                    s.pending = Some(o);
                    Ok(Progress::Confirm(reply))
                })
            }
        }
    }
    /// Redisplay Bob's challenge after restart, without rescanning the offer.
    pub fn reply(&self) -> Result<Vec<u8>> {
        let s = self.store.read()?;
        if !s.bob {
            return Err(Error::Rejected);
        }
        s.pending.ok_or(Error::Invalid)?.proof(b'B')
    }
    /// Replaying the same reply recovers a lost final confirmation, not a new credit.
    pub fn confirm(&mut self, reply: &[u8]) -> Result<Vec<u8>> {
        self.store.change(|s| {
            if s.bob {
                return Err(Error::Rejected);
            }
            if let Some(prev) = s.last()
                && prev.check(b'B', reply).is_ok()
            {
                return prev.proof(b'A');
            }
            let mut o = s.pending.take().ok_or(Error::Rejected)?;
            o.challenge = Some(o.check(b'B', reply)?);
            let final_msg = o.proof(b'A')?;
            s.epochs.push(Epoch::new(o, false));
            Ok(final_msg)
        })
    }
    pub fn finish(&mut self, confirmation: &[u8]) -> Result<()> {
        self.store.change(|s| {
            if !s.bob {
                return Err(Error::Rejected);
            }
            let o = s.pending.take().ok_or(Error::Rejected)?;
            o.check(b'A', confirmation)?;
            s.epochs.push(Epoch::new(o, true));
            Ok(())
        })
    }
}
