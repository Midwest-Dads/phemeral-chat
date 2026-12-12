use crate::{Error, Id, Result, pairing::Offer, storage::Store};
use phemeral_crypto::{
    self as crypto, SLOT,
    ledger::{Direction, Ledger},
};
use phemeral_protocol::{self as wire, Header};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Deserialize)]
pub(crate) struct Epoch {
    pub offer: Offer,
    send: Ledger,
    seen: Vec<bool>,
}
impl Epoch {
    pub fn new(o: Offer, bob: bool) -> Self {
        Self {
            send: Ledger::new(o.generation, dir(bob), o.count(bob)),
            seen: vec![false; o.count(!bob) as usize],
            offer: o,
        }
    }
    fn slot(&self, to_alice: bool, index: u16) -> Result<&[u8; SLOT]> {
        if index >= self.offer.count(to_alice) {
            return Err(Error::Rejected);
        }
        let offset = (index as usize
            + if to_alice {
                self.offer.count(false) as usize
            } else {
                0
            })
            * SLOT;
        self.offer.material[offset..offset + SLOT]
            .try_into()
            .map_err(|_| Error::Storage)
    }
}
fn dir(bob: bool) -> Direction {
    if bob {
        Direction::ToAlice
    } else {
        Direction::ToBob
    }
}
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct State {
    pub bob: bool,
    pub name: Option<String>,
    pub epochs: Vec<Epoch>,
    pub pending: Option<Offer>,
}
impl State {
    pub fn valid(&self) -> bool {
        if self.epochs.len() > 32 || (self.epochs.is_empty() && self.name.is_some()) {
            return false;
        }
        let mut prev = None;
        for e in &self.epochs {
            let o = &e.offer;
            if o.challenge.is_none()
                || !o.valid_after(prev)
                || !e.send.valid(o.generation, dir(self.bob), o.count(self.bob))
                || e.seen.len() != o.count(!self.bob) as usize
            {
                return false;
            }
            prev = Some(o);
        }
        self.pending.as_ref().is_none_or(|p| {
            self.epochs.len() < 32 && p.challenge.is_some() == self.bob && p.valid_after(prev)
        })
    }
    pub fn last(&self) -> Option<&Offer> {
        self.epochs.last().map(|e| &e.offer)
    }
}
pub struct Conversation {
    pub(crate) store: Store,
    pub(crate) scanner: phemeral_optical::Scanner,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Status {
    pub id: Id,
    pub name: Option<String>,
    pub remaining: usize,
    pub can_send: bool,
}
impl Conversation {
    pub fn create(path: impl AsRef<Path>) -> Result<Self> {
        Ok(Self {
            store: Store::create(path.as_ref())?,
            scanner: Default::default(),
        })
    }
    pub fn resume(path: impl AsRef<Path>) -> Result<Self> {
        Ok(Self {
            store: Store::resume(path.as_ref())?,
            scanner: Default::default(),
        })
    }
    pub fn status(&self) -> Result<Status> {
        let s = self.store.read()?;
        let id = s.last().ok_or(Error::NotPaired)?.id;
        let remaining = s.epochs.iter().map(|e| e.send.remaining() as usize).sum();
        Ok(Status {
            id,
            name: s.name,
            remaining,
            can_send: remaining > 0,
        })
    }
    pub fn name_contact(&mut self, name: &str) -> Result<Id> {
        if name.trim().is_empty() || name.len() > 128 {
            return Err(Error::Invalid);
        }
        self.store.change(|s| {
            let id = s.last().ok_or(Error::NotPaired)?.id;
            s.name = Some(name.into());
            Ok(id)
        })
    }
    pub fn prepare(&mut self, text: &str) -> Result<Vec<u8>> {
        let frame = wire::encode(text).ok_or(Error::Invalid)?;
        self.store.change(|s| {
            let id = s.last().ok_or(Error::NotPaired)?.id;
            let e = s
                .epochs
                .iter_mut()
                .find(|e| e.send.remaining() > 0)
                .ok_or(Error::Exhausted)?;
            let slot = e.send.reserve().ok_or(Error::Exhausted)?;
            let h = Header {
                id,
                generation: slot.generation,
                to_alice: s.bob,
                index: slot.index,
            };
            Ok(crypto::seal(h, e.slot(s.bob, slot.index)?, frame))
        })
    }
    pub fn open(&mut self, w: &[u8]) -> Result<String> {
        let h = Header::parse(w).ok_or(Error::Rejected)?;
        self.store.change(|s| {
            if h.to_alice == s.bob {
                return Err(Error::Rejected);
            }
            let e = s
                .epochs
                .iter_mut()
                .find(|e| e.offer.generation == h.generation && e.offer.id == h.id)
                .ok_or(Error::Rejected)?;
            let i = h.index as usize;
            if e.seen.get(i) != Some(&false) {
                return Err(Error::Rejected);
            }
            let text = crypto::open(e.slot(h.to_alice, h.index)?, w).ok_or(Error::Rejected)?;
            e.seen[i] = true;
            Ok(text)
        })
    }
}
