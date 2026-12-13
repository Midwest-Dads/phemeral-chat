//! Native serialized authority. Foreign UI never implements cryptography/readiness.
use phemeral_core::mobile::{MobileConversation, SecureStorage};
use phemeral_session::mail;
use phemeral_session::{AuthClient, FORWARD, OFFLINE, PRESENCE, PeerSession, REGISTERED};
use std::{
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
#[derive(Debug, uniffi::Error)]
pub enum MobileError {
    Storage,
    Invalid,
    Unavailable,
    Busy,
    Stale,
    UnsupportedOpticalVersion,
}
impl std::fmt::Display for MobileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Storage => "Protected state unavailable; do not reset",
            Self::Invalid => "Operation rejected",
            Self::Unavailable => "Session unavailable",
            Self::Busy => "Operation busy; serialize callbacks",
            Self::UnsupportedOpticalVersion => "Unsupported optical version",
            Self::Stale => "Stale callback ignored",
        })
    }
}
impl std::error::Error for MobileError {}
impl From<phemeral_core::Error> for MobileError {
    fn from(e: phemeral_core::Error) -> Self {
        if e == phemeral_core::Error::Storage {
            Self::Storage
        } else if e == phemeral_core::Error::UnsupportedOpticalVersion {
            Self::UnsupportedOpticalVersion
        } else {
            Self::Invalid
        }
    }
}
impl From<phemeral_session::Invalid> for MobileError {
    fn from(_: phemeral_session::Invalid) -> Self {
        Self::Invalid
    }
}
type Result<T> = std::result::Result<T, MobileError>;
#[uniffi::export(with_foreign)]
pub trait MobileStorage: Send + Sync {
    fn identity(&self) -> Result<Vec<u8>>;
    fn load(&self) -> Result<Vec<u8>>;
    fn commit(&self, expected_hash: Vec<u8>, bytes: Vec<u8>) -> Result<()>;
}
struct Storage(Arc<dyn MobileStorage>);
impl SecureStorage for Storage {
    fn identity(&self) -> phemeral_core::Result<Vec<u8>> {
        self.0.identity().map_err(|_| phemeral_core::Error::Storage)
    }
    fn load(&self) -> phemeral_core::Result<Vec<u8>> {
        self.0.load().map_err(|_| phemeral_core::Error::Storage)
    }
    fn commit(&self, expected_hash: [u8; 32], b: &[u8]) -> phemeral_core::Result<()> {
        self.0
            .commit(expected_hash.to_vec(), b.to_vec())
            .map_err(|_| phemeral_core::Error::Storage)
    }
}
#[derive(uniffi::Record)]
pub struct UnreadMail {
    pub id: Vec<u8>,
    pub text: String,
}
#[derive(uniffi::Record)]
pub struct MobileStatus {
    pub mailbox: bool,
    pub mail_ready: bool,
    pub can_deposit: bool,
    pub peer_name: String,
    pub phase: String,
    pub role: u8,
    pub remaining: u64,
    pub peer_ready: bool,
    pub network_generation: u64,
    pub needs_peer_confirmation: bool,
}
#[derive(uniffi::Record)]
pub struct PairingUpdate {
    pub received: u32,
    pub total: u32,
    pub frames: Vec<Vec<u8>>,
    pub complete: bool,
}
#[derive(uniffi::Record)]
pub struct NetworkStart {
    pub generation: u64,
    pub packet: Vec<u8>,
}
#[derive(uniffi::Record)]
pub struct NetworkUpdate {
    pub mail_event: String,
    pub outbound: Vec<Vec<u8>>,
    pub received: Vec<String>,
    pub peer_ready: bool,
}
struct Network {
    syncing: bool,
    uploading: bool,
    freezing: bool,
    frozen: bool,
    generation: u64,
    auth: AuthClient,
    peer: Option<PeerSession>,
    registered: bool,
    online: bool,
    started: Instant,
    peer_started: Instant,
}
struct Inner {
    conversation: MobileConversation,
    network: Option<Network>,
    generation: u64,
    scan_generation: u64,
}
static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);
fn fresh_generation() -> Result<u64> {
    NEXT_GENERATION
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_add(1))
        .map_err(|_| MobileError::Unavailable)
}
#[derive(uniffi::Object)]
pub struct MobileClient {
    inner: Mutex<Inner>,
    active_generation: AtomicU64,
}
impl MobileClient {
    fn lock(&self) -> Result<MutexGuard<'_, Inner>> {
        let mut inner = self.inner.try_lock().map_err(|_| MobileError::Busy)?;
        if inner
            .network
            .as_ref()
            .is_some_and(|n| n.generation != self.active_generation.load(Ordering::SeqCst))
        {
            inner.network = None;
        }
        Ok(inner)
    }
    fn from_conversation(conversation: MobileConversation) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Inner {
                conversation,
                network: None,
                generation: 0,
                scan_generation: 0,
            }),
            active_generation: AtomicU64::new(0),
        })
    }
}
#[uniffi::export]
impl MobileClient {
    #[uniffi::constructor]
    pub fn create(storage: Arc<dyn MobileStorage>) -> Result<Arc<Self>> {
        Ok(Self::from_conversation(MobileConversation::create(
            Arc::new(Storage(storage)),
        )?))
    }
    #[uniffi::constructor]
    pub fn resume(storage: Arc<dyn MobileStorage>) -> Result<Arc<Self>> {
        Ok(Self::from_conversation(MobileConversation::resume(
            Arc::new(Storage(storage)),
        )?))
    }
    pub fn status(&self) -> Result<MobileStatus> {
        let i = self.lock()?;
        let s = i.conversation.status()?;
        let mail_ready = i.conversation.mailbox()
            && !s.needs_peer_confirmation
            && i.network
                .as_ref()
                .is_some_and(|n| n.registered && !n.frozen && !n.freezing);
        Ok(MobileStatus {
            mailbox: i.conversation.mailbox(),
            mail_ready,
            can_deposit: mail_ready && i.network.as_ref().is_some_and(|n| !n.uploading),
            peer_name: s.peer_name,
            phase: s.phase,
            role: s.role,
            remaining: s.remaining,
            peer_ready: i
                .network
                .as_ref()
                .and_then(|n| n.peer.as_ref())
                .is_some_and(PeerSession::ready),
            network_generation: i.generation,
            needs_peer_confirmation: s.needs_peer_confirmation,
        })
    }
    pub fn unread_mail(&self) -> Result<Vec<UnreadMail>> {
        Ok(self
            .lock()?
            .conversation
            .unread()?
            .into_iter()
            .map(|(id, text)| UnreadMail { id, text })
            .collect())
    }
    pub fn read_mail(&self, ids: Vec<Vec<u8>>) -> Result<()> {
        Ok(self.lock()?.conversation.read_mail(ids)?)
    }
    pub fn fetch_mail(&self, generation: u64, freeze: bool) -> Result<Option<Vec<u8>>> {
        let mut i = self.lock()?;
        if !i.conversation.mailbox() || i.conversation.status()?.needs_peer_confirmation {
            return Err(MobileError::Unavailable);
        }
        let n = i
            .network
            .as_mut()
            .filter(|n| n.generation == generation && n.registered && !n.frozen && !n.freezing)
            .ok_or(MobileError::Stale)?;
        if freeze {
            if n.syncing || n.uploading {
                return Err(MobileError::Busy);
            }
            n.freezing = true;
            return Ok(Some(n.auth.seal(&[mail::FREEZE])?));
        }
        if n.syncing {
            return Ok(None);
        }
        n.syncing = true;
        Ok(Some(n.auth.seal(&[mail::FETCH])?))
    }
    pub fn set_username(&self, name: String) -> Result<()> {
        Ok(self.lock()?.conversation.set_username(name)?)
    }
    pub fn rename_peer(&self, name: String) -> Result<()> {
        Ok(self.lock()?.conversation.rename_peer(name)?)
    }
    pub fn begin_pairing(&self, alice: u16, bob: u16) -> Result<Vec<Vec<u8>>> {
        self.begin_exchange(alice, bob, false)
    }
    pub fn begin_exchange(&self, alice: u16, bob: u16, mailbox: bool) -> Result<Vec<Vec<u8>>> {
        let mut i = self.lock()?;
        if i.conversation.mailbox() && !i.network.as_ref().is_some_and(|n| n.frozen) {
            return Err(MobileError::Unavailable);
        }
        i.network = None;
        self.active_generation.store(0, Ordering::SeqCst);
        i.scan_generation = fresh_generation()?;
        i.conversation.reset_scanner();
        Ok(i.conversation.start_exchange(alice, bob, mailbox)?)
    }
    pub fn pairing_frames(&self) -> Result<Vec<Vec<u8>>> {
        Ok(self.lock()?.conversation.pairing_frames()?)
    }
    pub fn scan(&self, generation: u64, frame: Vec<u8>) -> Result<PairingUpdate> {
        let mut i = self.lock()?;
        if generation == 0 || generation != i.scan_generation {
            return Err(MobileError::Stale);
        }
        let p = i.conversation.scan(&frame)?;
        if p.received == 0 {
            i.scan_generation = fresh_generation()?;
        }
        Ok(PairingUpdate {
            received: p.received,
            total: p.total,
            frames: p.frames,
            complete: p.complete,
        })
    }
    pub fn reset_scanner(&self) -> Result<u64> {
        let mut i = self.lock()?;
        i.network = None;
        self.active_generation.store(0, Ordering::SeqCst);
        i.conversation.reset_scanner();
        i.scan_generation = fresh_generation()?;
        Ok(i.scan_generation)
    }
    pub fn delete_relationship(&self) -> Result<()> {
        let mut i = self.lock()?;
        i.network = None;
        self.active_generation.store(0, Ordering::SeqCst);
        i.scan_generation = fresh_generation()?;
        i.conversation.delete()?;
        Ok(())
    }
    /// Call only after opening the intended WSS endpoint. Capture generation in every callback.
    pub fn connect_relay(&self, origin: String) -> Result<NetworkStart> {
        let mut i = self.lock()?;
        i.network = None;
        self.active_generation.store(0, Ordering::SeqCst);
        i.scan_generation = fresh_generation()?;
        i.conversation.reset_scanner();
        let m = i.conversation.session_material()?;
        let (auth, packet) = AuthClient::start(&m.keys, &m.descriptor, m.role, &origin)?;
        i.generation = fresh_generation()?;
        let generation = i.generation;
        self.active_generation.store(generation, Ordering::SeqCst);
        i.network = Some(Network {
            syncing: false,
            uploading: false,
            freezing: false,
            frozen: false,
            generation,
            auth,
            peer: None,
            registered: false,
            online: false,
            started: Instant::now(),
            peer_started: Instant::now(),
        });
        Ok(NetworkStart { generation, packet })
    }
    pub fn network_closed(&self, generation: u64) -> Result<()> {
        let _ = self.active_generation.compare_exchange(
            generation,
            0,
            Ordering::SeqCst,
            Ordering::SeqCst,
        );
        Ok(())
    }
    pub fn relay_message(&self, generation: u64, packet: Vec<u8>) -> Result<NetworkUpdate> {
        let mut i = self.lock()?;
        if i.network
            .as_ref()
            .is_none_or(|n| n.generation != generation)
        {
            return Err(MobileError::Stale);
        }
        let mut n = i.network.take().ok_or(MobileError::Unavailable)?;
        let output = process(&mut i.conversation, &mut n, &packet)?;
        if generation != self.active_generation.load(Ordering::SeqCst) {
            return Err(MobileError::Unavailable);
        }
        i.network = Some(n);
        Ok(output)
    }
    pub fn prepare_message(&self, generation: u64, text: String) -> Result<Vec<u8>> {
        let mut i = self.lock()?;
        if i.network
            .as_ref()
            .is_some_and(|n| n.generation != generation)
        {
            return Err(MobileError::Stale);
        }
        let mailbox = i.conversation.mailbox();
        if !i.network.as_ref().is_some_and(|n| {
            n.generation == generation
                && n.registered
                && if mailbox {
                    !n.uploading && !n.freezing && !n.frozen
                } else {
                    n.peer.as_ref().is_some_and(PeerSession::ready)
                }
        }) {
            return Err(MobileError::Unavailable);
        }
        let mut n = i.network.take().ok_or(MobileError::Unavailable)?;
        // A failed encryption/network step after this commit burns the slot, never refunds it.
        let envelope = match i.conversation.prepare(&text) {
            Ok(envelope) => envelope,
            Err(e) => {
                if e != phemeral_core::Error::Storage {
                    i.network = Some(n);
                }
                return Err(e.into());
            }
        };
        if generation != self.active_generation.load(Ordering::SeqCst) {
            return Err(MobileError::Unavailable);
        }
        if mailbox {
            let mut put = vec![mail::PUT];
            put.extend(envelope);
            let packet = n.auth.seal(&put)?;
            n.uploading = true;
            i.network = Some(n);
            return Ok(packet);
        }
        let p = n
            .peer
            .as_mut()
            .ok_or(MobileError::Unavailable)?
            .send(&envelope)?;
        let packet = wrap(&mut n, p)?;
        i.network = Some(n);
        Ok(packet)
    }
    pub fn tick(&self, generation: u64) -> Result<NetworkUpdate> {
        let mut i = self.lock()?;
        if i.network
            .as_ref()
            .is_none_or(|n| n.generation != generation)
        {
            return Err(MobileError::Stale);
        }
        let mut n = i.network.take().ok_or(MobileError::Unavailable)?;
        if (!n.registered && n.started.elapsed() > Duration::from_secs(5))
            || (n.online
                && !n.peer.as_ref().is_some_and(PeerSession::ready)
                && n.peer_started.elapsed() > Duration::from_secs(20))
        {
            return Err(MobileError::Unavailable);
        }
        let mut outbound = Vec::new();
        if let Some(p) = n
            .peer
            .as_mut()
            .map(PeerSession::tick)
            .transpose()?
            .flatten()
        {
            outbound.push(wrap(&mut n, p)?)
        }
        let peer_ready = n.peer.as_ref().is_some_and(PeerSession::ready);
        if generation != self.active_generation.load(Ordering::SeqCst) {
            return Err(MobileError::Unavailable);
        }
        i.network = Some(n);
        Ok(NetworkUpdate {
            mail_event: String::new(),
            outbound,
            received: vec![],
            peer_ready,
        })
    }
}
fn check_deadline(n: &Network) -> Result<()> {
    if (!n.registered && n.started.elapsed() > Duration::from_secs(5))
        || (n.online
            && !n.peer.as_ref().is_some_and(PeerSession::ready)
            && n.peer_started.elapsed() > Duration::from_secs(20))
    {
        return Err(MobileError::Unavailable);
    }
    Ok(())
}
fn wrap(n: &mut Network, p: Vec<u8>) -> Result<Vec<u8>> {
    let mut b = vec![FORWARD];
    b.extend(p);
    Ok(n.auth.seal(&b)?)
}
fn process(c: &mut MobileConversation, n: &mut Network, packet: &[u8]) -> Result<NetworkUpdate> {
    let mut outbound = Vec::new();
    let mut received = Vec::new();
    check_deadline(n)?;
    if !n.auth.authenticated() {
        outbound.push(n.auth.respond(packet)?);
        return Ok(NetworkUpdate {
            mail_event: String::new(),
            outbound,
            received,
            peer_ready: false,
        });
    }
    let mut mail_event = String::new();
    let plain = n.auth.open(packet)?;
    match plain.as_slice() {
        [mail::STORED, id @ ..] if n.uploading => {
            c.stored(id)?;
            n.uploading = false;
            mail_event = "queued".into();
        }
        [mail::BLOCKED] if n.uploading || n.freezing => {
            n.uploading = false;
            n.freezing = false;
            mail_event = "blocked".into();
        }
        [mail::FROZEN] if n.freezing => {
            n.freezing = false;
            n.frozen = true;
            mail_event = "frozen".into();
        }
        [mail::CHANGED] if n.registered && c.mailbox() => {
            if !n.syncing && !n.freezing && !n.frozen && !c.status()?.needs_peer_confirmation {
                n.syncing = true;
                outbound.push(n.auth.seal(&[mail::FETCH])?);
                mail_event = "fetch".into();
            }
        }
        [mail::PAGE] if n.syncing => {
            n.syncing = false;
            mail_event = "done".into();
        }
        [mail::PAGE, page @ ..] if n.syncing => {
            received = c.receive_page(page)?;
            let mut ack = vec![mail::ACK_NEXT];
            for object in page.chunks_exact(mail::SIZE) {
                ack.extend(&object[..mail::ID]);
            }
            outbound.push(n.auth.seal(&ack)?);
        }
        [kind, online]
            if (*kind == REGISTERED && !n.registered) || (*kind == PRESENCE && n.registered) =>
        {
            if *online > 1 || (*kind == PRESENCE && n.online == (*online == 1)) {
                return Err(MobileError::Invalid);
            }
            n.registered = true;
            n.online = *online == 1;
            n.peer = None;
            if n.online {
                let m = c.session_material()?;
                let mut peer =
                    PeerSession::new(&m.keys, &m.descriptor, m.role, m.remote_peer, m.commitment)?;
                if m.role == 0 {
                    outbound.push(wrap(n, peer.start()?)?)
                }
                n.peer = Some(peer);
                n.peer_started = Instant::now();
            }
        }
        [OFFLINE] if n.registered => {
            n.online = false;
            n.peer = None;
        }
        [FORWARD, bytes @ ..] if n.registered && n.online => {
            let update = n
                .peer
                .as_mut()
                .ok_or(MobileError::Unavailable)?
                .receive(bytes)?;
            if update.ready {
                c.mark_peer_confirmed()?;
            }
            for p in update.outbound {
                outbound.push(wrap(n, p)?)
            }
            if let Some(data) = update.data {
                received.push(c.open(&data)?)
            }
        }
        _ => return Err(MobileError::Invalid),
    }
    Ok(NetworkUpdate {
        mail_event,
        outbound,
        received,
        peer_ready: n.peer.as_ref().is_some_and(PeerSession::ready),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Memory(Mutex<Vec<u8>>);
    impl MobileStorage for Memory {
        fn identity(&self) -> Result<Vec<u8>> {
            Ok(format!("ffi-fixture:{:p}", self).into_bytes())
        }
        fn load(&self) -> Result<Vec<u8>> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn commit(&self, expected: Vec<u8>, b: Vec<u8>) -> Result<()> {
            let mut current = self.0.lock().unwrap();
            if phemeral_session::hash(&current).as_slice() != expected {
                return Err(MobileError::Storage);
            }
            *current = b;
            Ok(())
        }
    }
    fn scan(c: &MobileClient, frames: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
        let generation = c.reset_scanner().unwrap();
        let mut output = vec![];
        for f in frames {
            let p = c.scan(generation, f).unwrap();
            if !p.frames.is_empty() {
                output = p.frames
            }
        }
        output
    }
    fn pair() -> (Arc<MobileClient>, Arc<MobileClient>) {
        let a = MobileClient::create(Arc::new(Memory::default())).unwrap();
        let b = MobileClient::create(Arc::new(Memory::default())).unwrap();
        a.set_username("andrew".into()).unwrap();
        b.set_username("sam".into()).unwrap();
        let reply = scan(&b, a.begin_pairing(2, 1).unwrap());
        let final_proof = scan(&a, reply);
        scan(&b, final_proof);
        (a, b)
    }
    #[test]
    fn confirmed_names_and_local_rename_cross_mobile_bindings() {
        let (a, b) = pair();
        assert_eq!(b.status().unwrap().peer_name, "andrew");
        b.rename_peer("Andy".into()).unwrap();
        assert_eq!(b.status().unwrap().peer_name, "Andy");
        assert_eq!(a.status().unwrap().peer_name, "sam");
    }
    #[test]
    fn late_handshake_fails_without_polling_and_stale_camera_does_not_close_new_network() {
        let (a, _) = pair();
        let old_scan = a.reset_scanner().unwrap();
        let start = a.connect_relay("wss://test.invalid".into()).unwrap();
        assert!(matches!(a.scan(old_scan, vec![0]), Err(MobileError::Stale)));
        assert_eq!(
            a.inner.lock().unwrap().network.as_ref().unwrap().generation,
            start.generation
        );
        let (_, response) =
            phemeral_session::AuthServer::begin(&start.packet, "wss://test.invalid").unwrap();
        a.inner.lock().unwrap().network.as_mut().unwrap().started =
            Instant::now() - Duration::from_secs(6);
        assert!(a.relay_message(start.generation, response).is_err());
        assert!(a.inner.lock().unwrap().network.is_none());
    }
    #[test]
    fn terminal_disconnect_is_not_lost_to_native_mutex_contention() {
        let (a, _) = pair();
        let first = a.connect_relay("wss://test.invalid".into()).unwrap();
        let guard = a.inner.lock().unwrap();
        a.network_closed(first.generation).unwrap();
        drop(guard);
        assert!(a.lock().unwrap().network.is_none());
        let second = a.connect_relay("wss://test.invalid".into()).unwrap();
        assert_ne!(first.generation, second.generation);
        a.network_closed(first.generation).unwrap();
        assert_eq!(
            a.lock().unwrap().network.as_ref().unwrap().generation,
            second.generation
        );
    }
    #[test]
    fn client_instances_do_not_reuse_network_or_scanner_generations() {
        let (a, b) = pair();
        let a_scan = a.reset_scanner().unwrap();
        let b_scan = b.reset_scanner().unwrap();
        assert_ne!(a_scan, b_scan);
        assert!(matches!(b.scan(a_scan, vec![0]), Err(MobileError::Stale)));
        let a_start = a.connect_relay("wss://test.invalid".into()).unwrap();
        let b_start = b.connect_relay("wss://test.invalid".into()).unwrap();
        assert_ne!(a_start.generation, b_start.generation);
    }
}
