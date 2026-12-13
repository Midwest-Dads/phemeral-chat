//! Platform-encrypted mobile storage; never uses the headless filesystem adapter.
//! Callback success is a durability barrier. Privileged valid rollback is out of scope.
use crate::{Error, Result};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, aead::Aead};
use phemeral_crypto::{self as crypto, SLOT};
use phemeral_optical::{self as optical, Scan};
use phemeral_protocol::mail;
use phemeral_protocol::{self as wire, Header};
use phemeral_session::{Descriptor, LocalKeys, hash, random, valid_public};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex, OnceLock},
};
use zeroize::{Zeroize, ZeroizeOnDrop};

static AUTHORITIES: OnceLock<Mutex<HashSet<[u8; 32]>>> = OnceLock::new();
struct Authority([u8; 32]);
impl Authority {
    fn claim(store: &dyn SecureStorage) -> Result<Arc<Self>> {
        let id = store.identity()?;
        if id.is_empty() || id.len() > 4096 {
            return Err(Error::Storage);
        }
        let id = hash(&id);
        if !AUTHORITIES
            .get_or_init(Default::default)
            .lock()
            .map_err(|_| Error::Storage)?
            .insert(id)
        {
            return Err(Error::Storage);
        }
        Ok(Arc::new(Self(id)))
    }
}
impl Drop for Authority {
    fn drop(&mut self) {
        if let Ok(mut ids) = AUTHORITIES.get_or_init(Default::default).lock() {
            ids.remove(&self.0);
        }
    }
}

const MAX_STATE: usize = 12_000_000;
/// Single-writer platform callback. Empty load is legal only for explicit creation.
/// Must not reenter the owning client or return before encrypted durable commit.
pub trait SecureStorage: Send + Sync {
    /// Stable installation-local store identity. Never sent to the relay.
    fn identity(&self) -> Result<Vec<u8>>;
    fn load(&self) -> Result<Vec<u8>>;
    /// Atomically compare SHA256(current plaintext) and commit under the same exclusive lock.
    fn commit(&self, expected_hash: [u8; 32], plaintext: &[u8]) -> Result<()>;
}
#[derive(Clone, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(deny_unknown_fields)]
struct Offer {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    mailbox: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    id: [u8; 16],
    generation: u64,
    nonce: [u8; 32],
    counts: [u16; 2],
    control: [u8; 32],
    alice_relay: [u8; 32],
    alice_peer: [u8; 32],
    previous: [u8; 32],
    material: Vec<u8>,
    auth: [u8; 32],
}
fn material_size(counts: [u16; 2]) -> Result<usize> {
    let n = usize::from(counts[0]) + usize::from(counts[1]);
    if counts.contains(&0) || n > 400 {
        return Err(Error::Limit);
    }
    Ok(n * SLOT)
}
fn rnd<const N: usize>() -> Result<[u8; N]> {
    random().map_err(|_| Error::Random)
}
// None is PHO1. Some("") is an unnamed PHO2 participant, who can still
// receive a name. The packet length bounds the suffix before the fixed tags.
fn valid_name(name: &str) -> bool {
    name.len() <= 48 && name.trim() == name && !name.chars().any(|c| {
        c.is_control() || matches!(c, '\u{061c}' | '\u{200b}' | '\u{200e}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    })
}
fn optical_header(named: bool, kind: u8) -> [u8; 5] {
    [b'P', b'H', b'O', if named { b'2' } else { b'1' }, kind]
}
fn parse_name(version: u8, bytes: &[u8]) -> Result<Option<String>> {
    match version {
        b'1' if bytes.is_empty() => Ok(None),
        b'2' => {
            let name = std::str::from_utf8(bytes).map_err(|_| Error::Rejected)?;
            if !valid_name(name) {
                return Err(Error::Rejected);
            }
            Ok(Some(name.to_owned()))
        }
        _ => Err(Error::Rejected),
    }
}
impl Offer {
    fn valid_name(&self) -> bool {
        self.name
            .as_deref()
            .is_none_or(|n| self.generation == 1 && valid_name(n))
    }
    fn unsigned(&self) -> Vec<u8> {
        let mut b = optical_header(self.name.is_some(), 0).to_vec();
        if self.mailbox {
            b[3] = b'3';
        }
        b.extend(self.id);
        b.extend(self.generation.to_be_bytes());
        b.extend(self.nonce);
        b.extend(self.counts[0].to_be_bytes());
        b.extend(self.counts[1].to_be_bytes());
        b.extend(self.control);
        b.extend(self.alice_relay);
        b.extend(self.alice_peer);
        b.extend(self.previous);
        b.extend(&self.material);
        if let Some(name) = &self.name {
            b.extend(name.as_bytes());
        }
        b
    }
    fn encode(&self) -> Vec<u8> {
        let mut b = self.unsigned();
        b.extend(self.auth);
        b
    }
    fn parse(b: &[u8]) -> Result<Self> {
        if b.len() < 225 || &b[..3] != b"PHO" || b[4] != 0 {
            return Err(Error::Rejected);
        }
        let counts = [
            u16::from_be_bytes(b[61..63].try_into().unwrap()),
            u16::from_be_bytes(b[63..65].try_into().unwrap()),
        ];
        let end = 193 + material_size(counts)?;
        if b.len() < end + 32 {
            return Err(Error::Rejected);
        }
        let o = Self {
            mailbox: b[3] == b'3',
            id: b[5..21].try_into().unwrap(),
            generation: u64::from_be_bytes(b[21..29].try_into().unwrap()),
            nonce: b[29..61].try_into().unwrap(),
            counts,
            control: b[65..97].try_into().unwrap(),
            alice_relay: b[97..129].try_into().unwrap(),
            alice_peer: b[129..161].try_into().unwrap(),
            previous: b[161..193].try_into().unwrap(),
            material: b[193..end].to_vec(),
            name: parse_name(
                if b[3] == b'3' { b'2' } else { b[3] },
                &b[end..b.len() - 32],
            )?,
            auth: b[b.len() - 32..].try_into().unwrap(),
        };
        if !o.valid_fields() {
            return Err(Error::Rejected);
        }
        Ok(o)
    }
    fn valid_fields(&self) -> bool {
        self.valid_name()
            && (!self.mailbox || (self.generation == 1 && self.name.is_some()))
            && self.id != [0; 16]
            && self.nonce != [0; 32]
            && self.control != [0; 32]
            && material_size(self.counts) == Ok(self.material.len())
            && valid_public(&self.alice_relay)
            && valid_public(&self.alice_peer)
            && self.alice_relay != self.alice_peer
    }
    fn valid_after(&self, previous: Option<&Epoch>) -> bool {
        self.valid_fields()
            && match previous {
                None => self.generation == 1 && self.previous == [0; 32] && self.auth == [0; 32],
                Some(p) => {
                    self.generation == p.offer.generation + 1
                        && self.id == p.offer.id
                        && self.nonce != p.offer.nonce
                        && self.previous == p.commitment()
                        && crypto::verified(
                            &p.offer.control,
                            &domain(b"Phemeral/replenish/v1\0", &self.unsigned()),
                            &self.auth,
                        )
                }
            }
    }
}
fn domain(prefix: &[u8], bytes: &[u8]) -> Vec<u8> {
    let mut b = prefix.to_vec();
    b.extend(bytes);
    b
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    offer_hash: [u8; 32],
    challenge: [u8; 32],
    bob_relay: [u8; 32],
    bob_peer: [u8; 32],
    continuity: [u8; 32],
    auth: [u8; 32],
}
impl Reply {
    fn valid_name(&self, o: &Offer) -> bool {
        self.name.is_some() == o.name.is_some() && self.name.as_deref().is_none_or(valid_name)
    }
    fn unsigned(&self) -> Vec<u8> {
        let mut b = optical_header(self.name.is_some(), 1).to_vec();
        b.extend(self.offer_hash);
        b.extend(self.challenge);
        b.extend(self.bob_relay);
        b.extend(self.bob_peer);
        if let Some(name) = &self.name {
            b.extend(name.as_bytes());
        }
        b
    }
    fn encode(&self) -> Vec<u8> {
        let mut b = self.unsigned();
        b.extend(self.continuity);
        b.extend(self.auth);
        b
    }
    fn parse(b: &[u8]) -> Result<Self> {
        if b.len() < 197 || &b[..3] != b"PHO" || b[4] != 1 {
            return Err(Error::Rejected);
        }
        Ok(Self {
            offer_hash: b[5..37].try_into().unwrap(),
            challenge: b[37..69].try_into().unwrap(),
            bob_relay: b[69..101].try_into().unwrap(),
            bob_peer: b[101..133].try_into().unwrap(),
            name: parse_name(b[3], &b[133..b.len() - 64])?,
            continuity: b[b.len() - 64..b.len() - 32].try_into().unwrap(),
            auth: b[b.len() - 32..].try_into().unwrap(),
        })
    }
    fn transcript(&self, o: &Offer) -> Vec<u8> {
        let mut b = domain(b"Phemeral/optical-reply/v1\0", &o.encode());
        b.extend(self.unsigned());
        b.extend(self.continuity);
        b
    }
    fn continuity_transcript(&self, o: &Offer) -> Vec<u8> {
        let mut b = domain(b"Phemeral/previous-Bob/rotation/v1\0", &o.encode());
        b.extend(self.unsigned());
        b
    }
    fn valid(&self, o: &Offer, previous: Option<&Epoch>) -> bool {
        let keys = [o.alice_relay, o.alice_peer, self.bob_relay, self.bob_peer];
        self.valid_name(o)
            && self.challenge != [0; 32]
            && self.offer_hash == hash(&o.encode())
            && keys.iter().all(valid_public)
            && (0..4).all(|i| (0..i).all(|j| keys[i] != keys[j]))
            && crypto::verified(&o.control, &self.transcript(o), &self.auth)
            && match previous {
                None => o.generation == 1 && self.continuity == [0; 32],
                Some(p) => {
                    o.previous == p.commitment()
                        && crypto::verified(
                            &p.offer.control,
                            &self.continuity_transcript(o),
                            &self.continuity,
                        )
                }
            }
    }
    fn verify_final(&self, o: &Offer, packet: &[u8]) -> bool {
        if packet.len() != 101
            || packet[..5] != optical_header(self.name.is_some(), 2)
            || packet[5..37] != hash(&o.encode())
            || packet[37..69] != hash(&self.encode())
        {
            return false;
        }
        let mut transcript = domain(b"Phemeral/optical-final/v1\0", &o.encode());
        transcript.extend(self.encode());
        transcript.extend(&packet[..69]);
        crypto::verified(&o.control, &transcript, &packet[69..])
    }
    fn final_packet(&self, o: &Offer) -> Vec<u8> {
        let mut b = optical_header(self.name.is_some(), 2).to_vec();
        b.extend(hash(&o.encode()));
        b.extend(hash(&self.encode()));
        let mut transcript = domain(b"Phemeral/optical-final/v1\0", &o.encode());
        transcript.extend(self.encode());
        transcript.extend(&b);
        b.extend(crypto::tag(&o.control, &transcript));
        b
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Epoch {
    offer: Offer,
    reply: Reply,
    next: u16,
    seen: Vec<bool>,
    offer_hash: [u8; 32],
    final_packet: Vec<u8>,
}
impl Epoch {
    fn commitment(&self) -> [u8; 32] {
        let mut b = domain(b"Phemeral/confirmed-pair/v1\0", &self.offer_hash);
        b.extend(hash(&self.reply.encode()));
        hash(&b)
    }
    fn erased(&self, to_alice: bool, index: u16) -> bool {
        self.slot(to_alice, index).is_ok_and(|s| s == &[0; SLOT])
    }
    fn erase_slot(&mut self, to_alice: bool, index: u16) {
        let offset = (usize::from(index)
            + if to_alice {
                usize::from(self.offer.counts[0])
            } else {
                0
            })
            * SLOT;
        self.offer.material[offset..offset + SLOT].zeroize();
    }
    fn slot(&self, to_alice: bool, index: u16) -> Result<&[u8; SLOT]> {
        if index >= self.offer.counts[to_alice as usize] {
            return Err(Error::Rejected);
        }
        let offset = (usize::from(index)
            + if to_alice {
                usize::from(self.offer.counts[0])
            } else {
                0
            })
            * SLOT;
        self.offer
            .material
            .get(offset..offset + SLOT)
            .ok_or(Error::Storage)?
            .try_into()
            .map_err(|_| Error::Storage)
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pending {
    offer: Offer,
    keys: LocalKeys,
    reply: Option<Reply>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    unread: Vec<(Vec<u8>, String)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    outgoing: Vec<u8>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    nickname: String,
    format: u8,
    revision: u64,
    deleted: bool,
    role: Option<u8>,
    epochs: Vec<Epoch>,
    keys: Option<LocalKeys>,
    pending: Option<Pending>,
    awaiting_peer: bool,
}
impl Default for State {
    fn default() -> Self {
        Self {
            unread: vec![],
            outgoing: vec![],
            nickname: String::new(),
            format: 1,
            revision: 0,
            deleted: false,
            role: None,
            epochs: vec![],
            keys: None,
            pending: None,
            awaiting_peer: false,
        }
    }
}
impl State {
    fn mailbox(&self) -> bool {
        self.epochs.first().is_some_and(|e| e.offer.mailbox)
    }
    fn cipher(&self, sender: u8) -> Result<XChaCha20Poly1305> {
        let epoch = self.epochs.last().ok_or(Error::NotPaired)?;
        let mut context = domain(b"Phemeral/mailbox/v1\0", &epoch.commitment());
        context.push(sender);
        let key = zeroize::Zeroizing::new(crypto::tag(&epoch.offer.control, &context));
        Ok(XChaCha20Poly1305::new((&*key).into()))
    }
    fn valid(&self) -> bool {
        if (!self.mailbox() && (!self.outgoing.is_empty() || !self.unread.is_empty()))
            || (!self.outgoing.is_empty() && self.outgoing.len() != mail::SIZE)
            || self.unread.len() > 100
            || self
                .unread
                .iter()
                .any(|(id, t)| id.len() != mail::ID || wire::encode(t).is_none())
        {
            return false;
        }
        if !valid_name(&self.nickname) || (self.epochs.is_empty() && !self.nickname.is_empty()) {
            return false;
        }
        if self.format != 1 || self.epochs.len() > 32 || self.role.is_some_and(|r| r > 1) {
            return false;
        }
        if self.deleted {
            return self.role.is_none()
                && self.epochs.is_empty()
                && self.keys.is_none()
                && self.pending.is_none();
        }
        if self.role.is_none() {
            return self.epochs.is_empty() && self.keys.is_none() && self.pending.is_none();
        }
        let role = self.role.unwrap() as usize;
        let mut previous: Option<&Epoch> = None;
        // AEAD authenticates committed snapshots. Public ceremony commitments survive
        // pruning; never retain spent pads merely to re-MAC historical offers.
        for (position, e) in self.epochs.iter().enumerate() {
            let o = &e.offer;
            let keys = [
                o.alice_relay,
                o.alice_peer,
                e.reply.bob_relay,
                e.reply.bob_peer,
            ];
            let chain = match previous {
                None => o.generation == 1 && o.previous == [0; 32],
                Some(p) => {
                    o.generation == p.offer.generation + 1
                        && o.id == p.offer.id
                        && o.previous == p.commitment()
                        && o.nonce != p.offer.nonce
                }
            };
            if !chain
                || !o.valid_name()
                || !e.reply.valid_name(o)
                || o.id == [0; 16]
                || o.nonce == [0; 32]
                || material_size(o.counts) != Ok(o.material.len())
                || !keys.iter().all(valid_public)
                || !(0..4).all(|i| (0..i).all(|j| keys[i] != keys[j]))
                || e.reply.offer_hash != e.offer_hash
                || e.next > o.counts[role]
                || e.seen.len() != usize::from(o.counts[1 - role])
                || e.final_packet.len() != 101
                || e.final_packet[..5] != optical_header(e.reply.name.is_some(), 2)
                || e.final_packet[5..37] != e.offer_hash
                || e.final_packet[37..69] != hash(&e.reply.encode())
                || (position + 1 == self.epochs.len()) != (o.control != [0; 32])
            {
                return false;
            }
            for index in 0..e.next {
                if !e.erased(role == 1, index) {
                    return false;
                }
            }
            for (index, seen) in e.seen.iter().enumerate() {
                if *seen && !e.erased(role == 0, index as u16) {
                    return false;
                }
            }
            previous = Some(e);
        }
        match (self.epochs.last(), &self.keys) {
            (Some(e), Some(k))
                if k.valid()
                    && k.relay_public()
                        == if role == 0 {
                            e.offer.alice_relay
                        } else {
                            e.reply.bob_relay
                        }
                    && k.peer_public()
                        == if role == 0 {
                            e.offer.alice_peer
                        } else {
                            e.reply.bob_peer
                        } => {}
            (None, None) => {}
            _ => return false,
        }
        if let Some(p) = &self.pending {
            if self.epochs.len() >= 32 || !p.offer.valid_after(previous) || !p.keys.valid() {
                return false;
            }
            if role == 0 {
                if p.reply.is_some()
                    || p.keys.relay_public() != p.offer.alice_relay
                    || p.keys.peer_public() != p.offer.alice_peer
                {
                    return false;
                }
            } else if !p.reply.as_ref().is_some_and(|r| {
                r.valid(&p.offer, previous)
                    && r.bob_relay == p.keys.relay_public()
                    && r.bob_peer == p.keys.peer_public()
            }) {
                return false;
            }
        } else if self.epochs.is_empty() {
            return false;
        }
        true
    }
    fn append(&mut self, p: Pending, reply: Reply) {
        let role = self.role.unwrap() as usize;
        let seen = vec![false; usize::from(p.offer.counts[1 - role])];
        self.keys = Some(p.keys);
        let offer_hash = hash(&p.offer.encode());
        let final_packet = reply.final_packet(&p.offer);
        for e in &mut self.epochs {
            e.offer.control.zeroize();
        }
        self.outgoing.clear();
        self.awaiting_peer = true;
        self.epochs.push(Epoch {
            offer: p.offer,
            reply,
            next: 0,
            seen,
            offer_hash,
            final_packet,
        });
    }
}
pub struct MobileStatus {
    pub peer_name: String,
    pub phase: String,
    pub role: u8,
    pub remaining: u64,
    pub needs_peer_confirmation: bool,
}
pub struct PairingUpdate {
    pub received: u32,
    pub total: u32,
    pub frames: Vec<Vec<u8>>,
    pub complete: bool,
}
pub struct SessionMaterial {
    pub keys: LocalKeys,
    pub descriptor: Descriptor,
    pub role: u8,
    pub remote_peer: [u8; 32],
    pub commitment: [u8; 32],
}
pub struct MobileConversation {
    username: Option<String>,
    _authority: Arc<Authority>,
    store: Arc<dyn SecureStorage>,
    state: State,
    fingerprint: [u8; 32],
    poisoned: bool,
    scanner: optical::Scanner,
}
impl MobileConversation {
    pub fn create(store: Arc<dyn SecureStorage>) -> Result<Self> {
        let authority = Authority::claim(store.as_ref())?;
        if !store.load()?.is_empty() {
            return Err(Error::Storage);
        }
        let state = State::default();
        let bytes = serde_json::to_vec(&state).map_err(|_| Error::Storage)?;
        store.commit(hash(&[]), &bytes)?;
        Ok(Self {
            username: None,
            _authority: authority,
            store,
            state,
            fingerprint: hash(&bytes),
            poisoned: false,
            scanner: Default::default(),
        })
    }
    pub fn resume(store: Arc<dyn SecureStorage>) -> Result<Self> {
        let authority = Authority::claim(store.as_ref())?;
        let bytes = store.load()?;
        if bytes.is_empty() || bytes.len() > MAX_STATE {
            return Err(Error::Storage);
        }
        let state: State = serde_json::from_slice(&bytes).map_err(|_| Error::Storage)?;
        if !state.valid() {
            return Err(Error::Storage);
        }
        Ok(Self {
            username: None,
            _authority: authority,
            store,
            state,
            fingerprint: hash(&bytes),
            poisoned: false,
            scanner: Default::default(),
        })
    }
    fn transact<T>(&mut self, f: impl FnOnce(&mut State) -> Result<T>) -> Result<T> {
        if self.poisoned {
            return Err(Error::Storage);
        }
        let bytes = match self.store.load() {
            Ok(b) => b,
            Err(e) => {
                self.poisoned = true;
                return Err(e);
            }
        };
        if bytes.len() > MAX_STATE || hash(&bytes) != self.fingerprint {
            self.poisoned = true;
            return Err(Error::Storage);
        }
        let mut next = self.state.clone();
        let output = f(&mut next)?;
        next.revision = next.revision.checked_add(1).ok_or(Error::Limit)?;
        if !next.valid() {
            self.poisoned = true;
            return Err(Error::Storage);
        }
        let bytes = serde_json::to_vec(&next).map_err(|_| Error::Storage)?;
        if bytes.len() > MAX_STATE {
            return Err(Error::Limit);
        }
        if let Err(e) = self.store.commit(self.fingerprint, &bytes) {
            self.poisoned = true;
            return Err(e);
        }
        self.fingerprint = hash(&bytes);
        self.state = next;
        Ok(output)
    }
    fn ensure_current(&self) -> Result<()> {
        if self.poisoned {
            return Err(Error::Storage);
        }
        let bytes = self.store.load()?;
        if bytes.len() > MAX_STATE || hash(&bytes) != self.fingerprint {
            return Err(Error::Storage);
        }
        Ok(())
    }
    pub fn status(&self) -> Result<MobileStatus> {
        self.ensure_current()?;
        let phase = if self.state.deleted {
            "deleted"
        } else if let Some(p) = &self.state.pending {
            if p.reply.is_some() {
                "display_reply"
            } else {
                "display_offer"
            }
        } else if self.state.epochs.is_empty() {
            "unpaired"
        } else {
            "confirmed"
        };
        let role = self.state.role.unwrap_or(0);
        let remaining = self
            .state
            .epochs
            .iter()
            .map(|e| u64::from(e.offer.counts[role as usize] - e.next))
            .sum();
        let peer_name = if self.state.nickname.is_empty() {
            self.state
                .epochs
                .first()
                .and_then(|e| {
                    if role == 0 {
                        e.reply.name.clone()
                    } else {
                        e.offer.name.clone()
                    }
                })
                .unwrap_or_default()
        } else {
            self.state.nickname.clone()
        };
        Ok(MobileStatus {
            peer_name,
            phase: phase.into(),
            role,
            remaining,
            needs_peer_confirmation: self.state.awaiting_peer,
        })
    }
    /// Only used when creating a fresh offer or reply. Never edits a pending packet.
    pub fn set_username(&mut self, name: String) -> Result<()> {
        if !valid_name(&name) {
            return Err(Error::Invalid);
        }
        self.username = Some(name);
        Ok(())
    }
    pub fn rename_peer(&mut self, name: String) -> Result<()> {
        if !valid_name(&name) {
            return Err(Error::Invalid);
        }
        self.transact(|s| {
            if s.epochs.is_empty() || s.pending.is_some() {
                return Err(Error::NotPaired);
            }
            s.nickname = name;
            Ok(())
        })
    }
    pub fn begin_pairing(&mut self, alice: u16, bob: u16) -> Result<Vec<Vec<u8>>> {
        self.start_exchange(alice, bob, false)
    }
    pub fn start_exchange(&mut self, alice: u16, bob: u16, mailbox: bool) -> Result<Vec<Vec<u8>>> {
        let size = material_size([alice, bob])?;
        let name = if self.state.epochs.is_empty() {
            if mailbox {
                Some(self.username.clone().unwrap_or_default())
            } else {
                self.username.clone()
            }
        } else {
            None
        };
        self.transact(|s| {
            if s.deleted || s.pending.is_some() || s.role == Some(1) || s.awaiting_peer {
                return Err(Error::Pending);
            }
            if s.epochs.len() >= 32 {
                return Err(Error::Limit);
            }
            let keys = LocalKeys::generate().map_err(|_| Error::Random)?;
            let mut material = vec![0; size];
            getrandom::fill(&mut material).map_err(|_| Error::Random)?;
            let mut o = Offer {
                mailbox: mailbox && s.epochs.is_empty(),
                name,
                id: rnd()?,
                generation: 1,
                nonce: rnd()?,
                counts: [alice, bob],
                control: rnd()?,
                alice_relay: keys.relay_public(),
                alice_peer: keys.peer_public(),
                previous: [0; 32],
                material,
                auth: [0; 32],
            };
            if let Some(prev) = s.epochs.last() {
                o.id = prev.offer.id;
                o.generation = prev.offer.generation + 1;
                o.previous = prev.commitment();
                o.auth = crypto::tag(
                    &prev.offer.control,
                    &domain(b"Phemeral/replenish/v1\0", &o.unsigned()),
                );
            }
            s.role = Some(0);
            s.pending = Some(Pending {
                offer: o,
                keys,
                reply: None,
            });
            Ok(())
        })?;
        self.pairing_frames()
    }
    pub fn pairing_frames(&self) -> Result<Vec<Vec<u8>>> {
        self.ensure_current()?;
        if self.state.deleted {
            return Err(Error::Storage);
        }
        let bytes = if let Some(p) = &self.state.pending {
            if let Some(r) = &p.reply {
                r.encode()
            } else {
                p.offer.encode()
            }
        } else if self.state.role == Some(0) {
            let e = self.state.epochs.last().ok_or(Error::NotPaired)?;
            e.final_packet.clone()
        } else {
            return Ok(vec![]);
        };
        optical::split(&bytes).ok_or(Error::Limit)
    }
    pub fn reset_scanner(&mut self) {
        self.scanner = Default::default()
    }
    pub fn scan(&mut self, frame: &[u8]) -> Result<PairingUpdate> {
        if self.poisoned || self.state.deleted {
            return Err(Error::Storage);
        }
        match self.scanner.accept(frame).map_err(|_| Error::Rejected)? {
            Scan::Pending { received, total } => Ok(PairingUpdate {
                received: received as u32,
                total: total as u32,
                frames: vec![],
                complete: false,
            }),
            Scan::Complete(bytes) => {
                if bytes.len() < 5 || &bytes[..3] != b"PHO" {
                    return Err(Error::Rejected);
                }
                if !(matches!(bytes[3], b'1' | b'2') || bytes[3] == b'3' && bytes[4] == 0) {
                    return Err(Error::UnsupportedOpticalVersion);
                }
                let username = self.username.clone().unwrap_or_default();
                let complete = self.transact(|s| match bytes[4] {
                    0 => {
                        if s.role == Some(0) || s.epochs.len() >= 32 {
                            return Err(Error::Rejected);
                        }
                        if s.awaiting_peer {
                            return Err(Error::Pending);
                        }
                        let offer = Offer::parse(&bytes)?;
                        if !offer.valid_after(s.epochs.last()) {
                            return Err(Error::Rejected);
                        }
                        if let Some(p) = &s.pending {
                            if p.offer.encode() != bytes {
                                return Err(Error::Pending);
                            }
                            return Ok(false);
                        }
                        let keys = LocalKeys::generate().map_err(|_| Error::Random)?;
                        let mut reply = Reply {
                            name: offer.name.as_ref().map(|_| username),
                            offer_hash: hash(&bytes),
                            challenge: rnd()?,
                            bob_relay: keys.relay_public(),
                            bob_peer: keys.peer_public(),
                            auth: [0; 32],
                            continuity: [0; 32],
                        };
                        if let Some(previous) = s.epochs.last() {
                            reply.continuity = crypto::tag(
                                &previous.offer.control,
                                &reply.continuity_transcript(&offer),
                            );
                        }
                        reply.auth = crypto::tag(&offer.control, &reply.transcript(&offer));
                        s.role = Some(1);
                        s.pending = Some(Pending {
                            offer,
                            keys,
                            reply: Some(reply),
                        });
                        Ok(false)
                    }
                    1 => {
                        if s.role != Some(0) {
                            return Err(Error::Rejected);
                        }
                        let reply = Reply::parse(&bytes)?;
                        if s.pending.is_none() {
                            return if s.epochs.last().is_some_and(|e| e.reply.encode() == bytes) {
                                Ok(true)
                            } else {
                                Err(Error::Rejected)
                            };
                        }
                        let p = s.pending.take().ok_or(Error::Rejected)?;
                        if !reply.valid(&p.offer, s.epochs.last()) {
                            return Err(Error::Rejected);
                        }
                        s.append(p, reply);
                        Ok(true)
                    }
                    2 => {
                        if s.role != Some(1) {
                            return Err(Error::Rejected);
                        }
                        if s.pending.is_none() {
                            return if s
                                .epochs
                                .last()
                                .is_some_and(|e| hash(&e.final_packet) == hash(&bytes))
                            {
                                Ok(true)
                            } else {
                                Err(Error::Rejected)
                            };
                        }
                        let p = s.pending.take().ok_or(Error::Rejected)?;
                        let reply = p.reply.clone().ok_or(Error::Rejected)?;
                        if !reply.verify_final(&p.offer, &bytes) {
                            return Err(Error::Rejected);
                        }
                        s.append(p, reply);
                        Ok(true)
                    }
                    _ => Err(Error::Rejected),
                })?;
                Ok(PairingUpdate {
                    received: 0,
                    total: 0,
                    frames: self.pairing_frames()?,
                    complete,
                })
            }
        }
    }
    pub fn session_material(&self) -> Result<SessionMaterial> {
        self.ensure_current()?;
        if self.state.deleted || self.state.pending.is_some() {
            return Err(Error::Pending);
        }
        let e = self.state.epochs.last().ok_or(Error::NotPaired)?;
        let role = self.state.role.ok_or(Error::NotPaired)?;
        Ok(SessionMaterial {
            keys: self.state.keys.clone().ok_or(Error::Storage)?,
            descriptor: Descriptor {
                nonce: e.offer.nonce,
                epoch: e.offer.generation,
                keys: [e.offer.alice_relay, e.reply.bob_relay],
            },
            role,
            remote_peer: if role == 0 {
                e.reply.bob_peer
            } else {
                e.offer.alice_peer
            },
            commitment: e.commitment(),
        })
    }
    /// Only invoke after fresh peer READY/ACK proves the peer's confirmed epoch.
    pub fn mark_peer_confirmed(&mut self) -> Result<()> {
        if self.state.awaiting_peer {
            self.transact(|s| {
                if s.pending.is_some() || s.epochs.is_empty() {
                    return Err(Error::Pending);
                }
                s.awaiting_peer = false;
                Ok(())
            })?;
        }
        Ok(())
    }
    pub fn mailbox(&self) -> bool {
        self.state.mailbox()
    }
    pub fn unread(&self) -> Result<Vec<(Vec<u8>, String)>> {
        self.ensure_current()?;
        Ok(self.state.unread.clone())
    }
    pub fn read_mail(&mut self, ids: Vec<Vec<u8>>) -> Result<()> {
        if ids.len() > 100 {
            return Err(Error::Limit);
        }
        self.transact(|s| {
            s.unread.retain(|(id, _)| !ids.contains(id));
            Ok(())
        })
    }
    pub fn stored(&mut self, id: &[u8]) -> Result<()> {
        self.transact(|s| {
            if id.len() != mail::ID || !s.outgoing.starts_with(id) {
                return Err(Error::Rejected);
            }
            s.outgoing.clear();
            Ok(())
        })
    }
    /// Caller enforces peer readiness for legacy or authenticated relay for mail.
    pub fn prepare(&mut self, text: &str) -> Result<Vec<u8>> {
        let frame = wire::encode(text).ok_or(Error::Invalid)?;
        self.transact(|s| {
            if s.deleted || s.pending.is_some() || s.awaiting_peer {
                return Err(Error::Pending);
            }
            let role = s.role.ok_or(Error::NotPaired)? as usize;
            let e = s
                .epochs
                .iter_mut()
                .find(|e| e.next < e.offer.counts[role])
                .ok_or(Error::Exhausted)?;
            let index = e.next;
            e.next += 1;
            let header = Header {
                id: e.offer.id,
                generation: e.offer.generation,
                to_alice: role == 1,
                index,
            };
            let envelope = crypto::seal(header, e.slot(role == 1, index)?, frame);
            e.erase_slot(role == 1, index);
            if !s.mailbox() {
                return Ok(envelope);
            }
            let id = rnd::<{ mail::ID }>()?;
            let mut object = id.to_vec();
            object.extend(
                s.cipher(role as u8)?
                    .encrypt((&id).into(), envelope.as_slice())
                    .map_err(|_| Error::Rejected)?,
            );
            // No automatic retry. A subsequent explicit send abandons any uncertain object.
            s.outgoing = object.clone();
            Ok(object)
        })
    }
    pub fn open(&mut self, bytes: &[u8]) -> Result<String> {
        if self.mailbox() {
            return Err(Error::Rejected);
        }
        self.transact(|s| Self::consume(s, bytes)?.ok_or(Error::Rejected))
    }
    pub fn receive_page(&mut self, page: &[u8]) -> Result<Vec<String>> {
        if !self.mailbox()
            || self.state.awaiting_peer
            || page.is_empty()
            || page.len() > mail::SIZE * mail::BATCH
            || !page.len().is_multiple_of(mail::SIZE)
        {
            return Err(Error::Rejected);
        }
        self.transact(|s| {
            let cipher = s.cipher(1 - s.role.ok_or(Error::NotPaired)?)?;
            let mut received = vec![];
            for object in page.chunks_exact(mail::SIZE) {
                let (id, body) = object.split_at(mail::ID);
                let nonce: [u8; mail::ID] = id.try_into().map_err(|_| Error::Rejected)?;
                let inner = cipher
                    .decrypt((&nonce).into(), body)
                    .map_err(|_| Error::Rejected)?;
                if let Some(text) = Self::consume(s, &inner)? {
                    if s.unread.len() >= 100 {
                        return Err(Error::Limit);
                    }
                    s.unread.push((id.to_vec(), text.clone()));
                    received.push(text);
                }
            }
            Ok(received)
        })
    }
    fn consume(s: &mut State, bytes: &[u8]) -> Result<Option<String>> {
        let h = Header::parse(bytes).ok_or(Error::Rejected)?;
        if s.deleted || s.pending.is_some() {
            return Err(Error::Pending);
        }
        let role = s.role.ok_or(Error::NotPaired)?;
        if h.to_alice == (role == 1) {
            return Err(Error::Rejected);
        }
        let e = s
            .epochs
            .iter_mut()
            .find(|e| e.offer.id == h.id && e.offer.generation == h.generation)
            .ok_or(Error::Rejected)?;
        let index = usize::from(h.index);
        if e.seen.get(index) == Some(&true) {
            return Ok(None);
        }
        if e.seen.get(index) != Some(&false) {
            return Err(Error::Rejected);
        }
        let text = crypto::open(e.slot(h.to_alice, h.index)?, bytes).ok_or(Error::Rejected)?;
        e.seen[index] = true;
        e.erase_slot(h.to_alice, h.index);
        Ok(Some(text))
    }
    pub fn delete(&mut self) -> Result<()> {
        self.transact(|s| {
            let revision = s.revision;
            *s = State {
                deleted: true,
                revision,
                ..Default::default()
            };
            Ok(())
        })?;
        self.reset_scanner();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    #[derive(Default)]
    struct Memory {
        bytes: Mutex<Vec<u8>>,
        fault: Mutex<u8>,
    }
    impl SecureStorage for Memory {
        fn identity(&self) -> Result<Vec<u8>> {
            Ok(format!("memory:{:p}", self).into_bytes())
        }
        fn load(&self) -> Result<Vec<u8>> {
            Ok(self.bytes.lock().unwrap().clone())
        }
        fn commit(&self, expected_hash: [u8; 32], b: &[u8]) -> Result<()> {
            let mut current = self.bytes.lock().unwrap();
            if hash(&current) != expected_hash {
                return Err(Error::Storage);
            }
            let fault = *self.fault.lock().unwrap();
            if fault == 1 {
                return Err(Error::Storage);
            }
            *current = b.to_vec();
            if fault == 2 {
                return Err(Error::Storage);
            }
            Ok(())
        }
    }
    #[test]
    fn atomic_mail_crash_tamper_and_replay() {
        let sa = Arc::new(Memory::default());
        let sb = Arc::new(Memory::default());
        let mut a = MobileConversation::create(sa.clone()).unwrap();
        let mut b = MobileConversation::create(sb.clone()).unwrap();
        let reply = scan_all(&mut b, a.start_exchange(3, 2, true).unwrap()).frames;
        let proof = scan_all(&mut a, reply).frames;
        scan_all(&mut b, proof);
        assert!(a.prepare("test").is_err());
        a.mark_peer_confirmed().unwrap();
        b.mark_peer_confirmed().unwrap();
        let object = a.prepare("test").unwrap();
        assert!(a.state.outgoing == object);
        let mut invalid = object.clone();
        invalid[0] ^= 1;
        assert!(b.receive_page(&invalid).is_err());
        assert!(a.receive_page(&object).is_err());
        *sb.fault.lock().unwrap() = 2;
        assert!(b.receive_page(&object).is_err());
        drop(b);
        *sb.fault.lock().unwrap() = 0;
        let mut b = MobileConversation::resume(sb).unwrap();
        assert!(b.receive_page(&object).unwrap().is_empty());
        assert_eq!(b.unread().unwrap().len(), 1);
        b.read_mail(vec![object[..mail::ID].to_vec()]).unwrap();
        assert!(b.receive_page(&object).unwrap().is_empty());
        assert!(b.unread().unwrap().is_empty());
        *sa.fault.lock().unwrap() = 2;
        assert!(a.prepare("test").is_err());
        drop(a);
        let a = MobileConversation::resume(sa).unwrap();
        assert_eq!(a.status().unwrap().remaining, 1);
        assert_eq!(a.state.outgoing.len(), mail::SIZE);
    }
    #[test]
    fn names_are_confirmed_once_and_nicknames_stay_local() {
        let sa = Arc::new(Memory::default());
        let sb = Arc::new(Memory::default());
        let mut a = MobileConversation::create(sa.clone()).unwrap();
        let mut b = MobileConversation::create(sb.clone()).unwrap();
        a.set_username("andrew".into()).unwrap();
        b.set_username("sam".into()).unwrap();
        let frames = a.begin_pairing(2, 1).unwrap();
        drop(a);
        let mut a = MobileConversation::resume(sa).unwrap();
        a.set_username("future".into()).unwrap();
        assert_eq!(a.pairing_frames().unwrap(), frames);
        let reply = scan_all(&mut b, frames.clone()).frames;
        assert!(b.status().unwrap().peer_name.is_empty());
        assert!(b.rename_peer("early".into()).is_err());
        drop(b);
        let mut b = MobileConversation::resume(sb.clone()).unwrap();
        b.set_username("future".into()).unwrap();
        assert_eq!(scan_all(&mut b, frames).frames, reply);
        let mut altered = b.state.pending.as_ref().unwrap().reply.clone().unwrap();
        altered.name = Some("eve".into());
        let forged = optical::split(&altered.encode()).unwrap();
        assert!(forged.into_iter().any(|f| a.scan(&f).is_err()));
        assert!(a.status().unwrap().peer_name.is_empty());
        let proof = scan_all(&mut a, reply).frames;
        assert_eq!(a.status().unwrap().peer_name, "sam");
        scan_all(&mut b, proof.clone());
        assert_eq!(b.status().unwrap().peer_name, "andrew");
        let commitment = b.session_material().unwrap().commitment;
        b.rename_peer("Andy 🦊".into()).unwrap();
        scan_all(&mut b, proof);
        drop(b);
        let mut b = MobileConversation::resume(sb).unwrap();
        assert_eq!(b.status().unwrap().peer_name, "Andy 🦊");
        assert_eq!(b.session_material().unwrap().commitment, commitment);
        assert_eq!(a.status().unwrap().remaining, 2);
        assert_eq!(b.status().unwrap().remaining, 1);
        a.mark_peer_confirmed().unwrap();
        b.mark_peer_confirmed().unwrap();
        transfer(&mut a, &mut b);
        assert_eq!(a.status().unwrap().peer_name, "sam");
        assert_eq!(b.status().unwrap().peer_name, "Andy 🦊");
        b.rename_peer(String::new()).unwrap();
        assert_eq!(b.status().unwrap().peer_name, "andrew");
        b.rename_peer("Dad".into()).unwrap();
        b.delete().unwrap();
        assert!(b.status().unwrap().peer_name.is_empty());
        assert!(b.state.nickname.is_empty());
    }
    #[test]
    fn bounded_names_and_maximum_optical_payload() {
        for invalid in ["a\nb", "a\u{202e}", "\0", "a\u{2028}b", &"x".repeat(49)] {
            assert!(parse_name(b'2', invalid.as_bytes()).is_err());
        }
        assert!(parse_name(b'2', &[0xff]).is_err());
        assert!(parse_name(b'1', b"extra").is_err());
        let mut a = MobileConversation::create(Arc::new(Memory::default())).unwrap();
        let mut b = MobileConversation::create(Arc::new(Memory::default())).unwrap();
        let name = "🦊".repeat(12);
        a.set_username(name.clone()).unwrap();
        b.set_username(name.clone()).unwrap();
        let offer = a.begin_pairing(200, 200).unwrap();
        let reply = scan_all(&mut b, offer).frames;
        let proof = scan_all(&mut a, reply).frames;
        scan_all(&mut b, proof);
        assert_eq!(a.status().unwrap().peer_name, name);
        assert_eq!(b.status().unwrap().peer_name, name);
    }
    #[test]
    fn legacy_pending_and_blank_named_offers() {
        for legacy in [true, false] {
            let store = Arc::new(Memory::default());
            let mut a = MobileConversation::create(store.clone()).unwrap();
            let mut b = MobileConversation::create(Arc::new(Memory::default())).unwrap();
            if !legacy {
                a.set_username(String::new()).unwrap();
            }
            b.set_username("sam".into()).unwrap();
            let frames = a.begin_pairing(1, 1).unwrap();
            drop(a);
            let mut a = MobileConversation::resume(store).unwrap();
            a.set_username("new name".into()).unwrap();
            let reply = scan_all(&mut b, frames).frames;
            let proof = scan_all(&mut a, reply).frames;
            scan_all(&mut b, proof);
            assert_eq!(
                a.status().unwrap().peer_name,
                if legacy { "" } else { "sam" }
            );
            assert!(b.status().unwrap().peer_name.is_empty());
            b.rename_peer("friend".into()).unwrap();
            assert_eq!(b.status().unwrap().peer_name, "friend");
        }
    }
    fn pair() -> (
        MobileConversation,
        MobileConversation,
        Arc<Memory>,
        Arc<Memory>,
    ) {
        let sa = Arc::new(Memory::default());
        let sb = Arc::new(Memory::default());
        let mut a = MobileConversation::create(sa.clone()).unwrap();
        let mut b = MobileConversation::create(sb.clone()).unwrap();
        transfer(&mut a, &mut b);
        (a, b, sa, sb)
    }
    fn scan_all(target: &mut MobileConversation, frames: Vec<Vec<u8>>) -> PairingUpdate {
        let mut last = None;
        for f in frames {
            last = Some(target.scan(&f).unwrap())
        }
        last.unwrap()
    }
    fn transfer(a: &mut MobileConversation, b: &mut MobileConversation) {
        let frames = a.begin_pairing(2, 1).unwrap();
        let reply = scan_all(b, frames).frames;
        assert!(b.session_material().is_err());
        let final_frames = scan_all(a, reply).frames;
        assert!(b.session_material().is_err());
        assert!(scan_all(b, final_frames).complete);
        // Test fixture simulates the separately tested fresh READY/ACK exchange.
        a.mark_peer_confirmed().unwrap();
        b.mark_peer_confirmed().unwrap();
    }
    #[test]
    fn simultaneous_relationships_isolate_slots_rotation_and_retirement() {
        let (mut a, mut b, _, _) = pair();
        let (mut other, mut c, store, _) = pair();
        let packet = a.prepare("one").unwrap();
        assert!(c.open(&packet).is_err());
        assert!(b.open(&packet).is_ok());
        assert!(a.prepare("two").is_ok());
        assert!(a.prepare("three").is_err());
        assert_eq!(other.status().unwrap().remaining, 2);
        let independent = other.prepare("separate").unwrap();
        transfer(&mut a, &mut b);
        assert_eq!(a.status().unwrap().remaining, 2);
        a.delete().unwrap();
        assert!(c.open(&independent).is_ok());
        assert!(c.open(&independent).is_err());
        drop(other);
        let mut resumed = MobileConversation::resume(store).unwrap();
        assert_eq!(resumed.status().unwrap().remaining, 1);
        assert!(c.open(&resumed.prepare("last").unwrap()).is_ok());
    }
    #[test]
    fn message_accounting_survives_rotation_and_resume() {
        let (mut a, mut b, sa, sb) = pair();
        let first = a.prepare("first").unwrap();
        assert_eq!(b.open(&first).unwrap(), "first");
        assert_eq!(b.open(&first), Err(Error::Rejected));
        transfer(&mut a, &mut b);
        assert_eq!(a.status().unwrap().remaining, 3);
        let old = a.prepare("old unused slot").unwrap();
        assert_eq!(Header::parse(&old).unwrap().generation, 1);
        assert_eq!(b.open(&old).unwrap(), "old unused slot");
        drop(a);
        drop(b);
        let mut a = MobileConversation::resume(sa).unwrap();
        let mut b = MobileConversation::resume(sb).unwrap();
        assert_eq!(a.status().unwrap().remaining, 2);
        assert_eq!(
            b.open(&a.prepare("new generation").unwrap()).unwrap(),
            "new generation"
        );
    }
    #[test]
    fn durable_barriers_poison_ambiguous_instances_and_never_refund() {
        let (mut a, mut b, sa, sb) = pair();
        *sa.fault.lock().unwrap() = 1;
        assert_eq!(a.prepare("not released"), Err(Error::Storage));
        assert!(a.status().is_err());
        *sa.fault.lock().unwrap() = 0;
        drop(a);
        let mut a = MobileConversation::resume(sa.clone()).unwrap();
        assert_eq!(a.status().unwrap().remaining, 2);
        *sa.fault.lock().unwrap() = 2;
        assert_eq!(a.prepare("burned"), Err(Error::Storage));
        *sa.fault.lock().unwrap() = 0;
        drop(a);
        let mut a = MobileConversation::resume(sa).unwrap();
        assert_eq!(a.status().unwrap().remaining, 1);
        let frame = a.prepare("receive barrier").unwrap();
        *sb.fault.lock().unwrap() = 2;
        assert_eq!(b.open(&frame), Err(Error::Storage));
        *sb.fault.lock().unwrap() = 0;
        drop(b);
        let mut b = MobileConversation::resume(sb).unwrap();
        assert_eq!(b.open(&frame), Err(Error::Rejected));
    }
    #[test]
    fn stale_handles_tombstones_and_corruption_fail_closed() {
        let (mut a, _, sa, _) = pair();
        assert!(MobileConversation::resume(sa.clone()).is_err());
        a.prepare("spend").unwrap();
        a.delete().unwrap();
        drop(a);
        assert!(
            MobileConversation::resume(sa.clone())
                .unwrap()
                .session_material()
                .is_err()
        );
        assert!(MobileConversation::create(sa.clone()).is_err());
        sa.bytes.lock().unwrap().truncate(4);
        assert!(MobileConversation::resume(sa).is_err());
    }
    #[test]
    fn optical_retries_are_idempotent_and_pending_blocks_chat() {
        let (mut a, mut b, _, sb) = pair();
        let original = a.begin_pairing(1, 1).unwrap();
        let reply = scan_all(&mut b, original.clone()).frames;
        drop(b);
        let mut b = MobileConversation::resume(sb).unwrap();
        assert_eq!(reply, b.pairing_frames().unwrap());
        let final_frames = scan_all(&mut a, reply.clone()).frames;
        assert_eq!(final_frames, scan_all(&mut a, reply).frames);
        assert!(b.prepare("pending").is_err());
        scan_all(&mut b, final_frames.clone());
        scan_all(&mut b, final_frames);
        assert_eq!(b.status().unwrap().remaining, 2);
        assert!(scan_all_rejected(&mut b, original));
    }
    fn scan_all_rejected(target: &mut MobileConversation, frames: Vec<Vec<u8>>) -> bool {
        frames.iter().any(|f| target.scan(f).is_err())
    }
}

#[cfg(test)]
mod concurrency_tests {
    use super::*;
    use std::sync::{
        Barrier, Mutex,
        atomic::{AtomicBool, Ordering},
    };
    struct Store {
        bytes: Mutex<Vec<u8>>,
        race: AtomicBool,
        barrier: Barrier,
    }
    impl SecureStorage for Store {
        fn identity(&self) -> Result<Vec<u8>> {
            Ok(format!("race:{:p}", self).into_bytes())
        }
        fn load(&self) -> Result<Vec<u8>> {
            let b = self.bytes.lock().unwrap().clone();
            if self.race.load(Ordering::SeqCst) {
                self.barrier.wait();
            }
            Ok(b)
        }
        fn commit(&self, expected: [u8; 32], b: &[u8]) -> Result<()> {
            let mut current = self.bytes.lock().unwrap();
            if hash(&current) != expected {
                return Err(Error::Storage);
            }
            *current = b.to_vec();
            Ok(())
        }
    }
    fn frames(target: &mut MobileConversation, input: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
        let mut output = vec![];
        for f in input {
            let p = target.scan(&f).unwrap();
            if !p.frames.is_empty() {
                output = p.frames;
            }
        }
        output
    }
    #[test]
    fn truly_concurrent_handles_cannot_release_the_same_slot() {
        let make = || {
            Arc::new(Store {
                bytes: Mutex::new(vec![]),
                race: AtomicBool::new(false),
                barrier: Barrier::new(2),
            })
        };
        let sa = make();
        let sb = make();
        let mut a = MobileConversation::create(sa.clone()).unwrap();
        let mut b = MobileConversation::create(sb).unwrap();
        let reply = frames(&mut b, a.begin_pairing(2, 1).unwrap());
        let final_proof = frames(&mut a, reply);
        frames(&mut b, final_proof);
        // Bypass the production single-authority constructor solely to exercise
        // the backend CAS as a second independent line of defense.
        a.mark_peer_confirmed().unwrap();
        b.mark_peer_confirmed().unwrap();
        let mut second = MobileConversation {
            username: a.username.clone(),
            _authority: a._authority.clone(),
            store: sa.clone(),
            state: a.state.clone(),
            fingerprint: a.fingerprint,
            poisoned: false,
            scanner: Default::default(),
        };
        sa.race.store(true, Ordering::SeqCst);
        let first = std::thread::spawn(move || a.prepare("synthetic race one"));
        let second = std::thread::spawn(move || second.prepare("synthetic race two"));
        let results = [first.join().unwrap(), second.join().unwrap()];
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
        assert_eq!(
            results
                .iter()
                .filter(|r| **r == Err(Error::Storage))
                .count(),
            1
        );
        sa.race.store(false, Ordering::SeqCst);
        assert_eq!(
            MobileConversation::resume(sa)
                .unwrap()
                .status()
                .unwrap()
                .remaining,
            1
        );
    }
}

#[cfg(test)]
mod review_regressions {
    use super::*;
    #[derive(Default)]
    struct Memory(Mutex<Vec<u8>>);
    impl SecureStorage for Memory {
        fn identity(&self) -> Result<Vec<u8>> {
            Ok(format!("review-fixture:{:p}", self).into_bytes())
        }
        fn load(&self) -> Result<Vec<u8>> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn commit(&self, expected: [u8; 32], bytes: &[u8]) -> Result<()> {
            let mut current = self.0.lock().unwrap();
            if hash(&current) != expected {
                return Err(Error::Storage);
            }
            *current = bytes.to_vec();
            Ok(())
        }
    }
    fn scan(c: &mut MobileConversation, frames: Vec<Vec<u8>>) -> Result<Vec<Vec<u8>>> {
        let mut result = vec![];
        for f in frames {
            let p = c.scan(&f)?;
            if !p.frames.is_empty() {
                result = p.frames
            }
        }
        Ok(result)
    }
    #[test]
    fn previous_bob_continuity_unfinished_final_and_secret_pruning() {
        let sa = Arc::new(Memory::default());
        let sb = Arc::new(Memory::default());
        let mut a = MobileConversation::create(sa.clone()).unwrap();
        let mut b = MobileConversation::create(sb).unwrap();
        let reply = scan(&mut b, a.begin_pairing(2, 1).unwrap()).unwrap();
        let final_proof = scan(&mut a, reply).unwrap();
        assert_eq!(a.begin_pairing(1, 1).err(), Some(Error::Pending));
        scan(&mut b, final_proof).unwrap();
        a.mark_peer_confirmed().unwrap();
        b.mark_peer_confirmed().unwrap();
        let data = a.prepare("synthetic erase fixture").unwrap();
        b.open(&data).unwrap();
        assert!(a.state.epochs[0].erased(false, 0));
        assert!(b.state.epochs[0].erased(false, 0));
        let unspent = a.state.epochs[0].slot(false, 1).unwrap().to_vec();
        let offer_frames = a.begin_pairing(1, 1).unwrap();
        let offer = a.state.pending.as_ref().unwrap().offer.clone();
        let attacker = LocalKeys::generate().unwrap();
        let mut fake = Reply {
            name: None,
            offer_hash: hash(&offer.encode()),
            challenge: rnd().unwrap(),
            bob_relay: attacker.relay_public(),
            bob_peer: attacker.peer_public(),
            continuity: [0; 32],
            auth: [0; 32],
        };
        fake.auth = crypto::tag(&offer.control, &fake.transcript(&offer));
        assert!(scan(&mut a, optical::split(&fake.encode()).unwrap()).is_err());
        let reply = scan(&mut b, offer_frames).unwrap();
        let final_proof = scan(&mut a, reply).unwrap();
        assert!(a.status().unwrap().needs_peer_confirmation);
        assert!(a.begin_pairing(1, 1).is_err());
        drop(a);
        let mut a = MobileConversation::resume(sa.clone()).unwrap();
        assert!(a.begin_pairing(1, 1).is_err());
        assert!(a.pairing_frames().unwrap() == final_proof);
        scan(&mut b, final_proof).unwrap();
        assert!(a.state.epochs[0].offer.control == [0; 32]);
        assert!(b.state.epochs[0].offer.control == [0; 32]);
        assert!(a.state.epochs[0].slot(false, 1).unwrap().as_slice() == unspent);
        a.mark_peer_confirmed().unwrap();
        b.mark_peer_confirmed().unwrap();
        assert_eq!(
            b.open(&a.prepare("retained unspent").unwrap()).unwrap(),
            "retained unspent"
        );
        assert!(MobileConversation::resume(sa.clone()).is_err());
        *sa.0.lock().unwrap() = vec![];
        assert!(a.session_material().is_err());
        assert!(a.pairing_frames().is_err());
    }
}
