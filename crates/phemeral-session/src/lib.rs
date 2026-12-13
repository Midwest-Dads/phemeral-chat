//! Versioned authorization and peer control. Review candidate, not an audit claim.
use curve25519_dalek::montgomery::MontgomeryPoint;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use snow::{Builder, HandshakeState, TransportState};
use std::time::{Duration, Instant};
use zeroize::{Zeroize, ZeroizeOnDrop};

pub use phemeral_protocol::mail;
pub const MAX_PACKET: usize = 1024;
pub const DESCRIPTOR_LEN: usize = 109;
pub const HELLO_LEN: usize = DESCRIPTOR_LEN + 1 + 32;
pub const FORWARD: u8 = 0x90;
pub const REGISTERED: u8 = 0x80;
pub const PRESENCE: u8 = 0x81;
pub const OFFLINE: u8 = 0x82;
const AUTH: &str = "Noise_XN_25519_ChaChaPoly_SHA256";
const PEER: &str = "Noise_KK_25519_ChaChaPoly_SHA256";
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Invalid;
pub type Result<T> = std::result::Result<T, Invalid>;
pub fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0; N];
    getrandom::fill(&mut b).map_err(|_| Invalid)?;
    Ok(b)
}
pub fn hash(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}
/// Reject RFC7748 aliases as well as low-order points, before identity hashing.
pub fn valid_public(p: &[u8; 32]) -> bool {
    let mut prime = [0xff; 32];
    prime[0] = 0xed;
    prime[31] = 0x7f;
    p.iter().rev().cmp(prime.iter().rev()).is_lt()
        && MontgomeryPoint(*p).mul_clamped([0x42; 32]).to_bytes() != [0; 32]
}
#[derive(Clone, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct LocalKeys {
    relay: [u8; 32],
    peer: [u8; 32],
}
impl LocalKeys {
    pub fn generate() -> Result<Self> {
        Ok(Self {
            relay: random()?,
            peer: random()?,
        })
    }
    pub fn relay_public(&self) -> [u8; 32] {
        MontgomeryPoint::mul_base_clamped(self.relay).to_bytes()
    }
    pub fn peer_public(&self) -> [u8; 32] {
        MontgomeryPoint::mul_base_clamped(self.peer).to_bytes()
    }
    pub fn valid(&self) -> bool {
        self.relay_public() != self.peer_public()
    }
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Descriptor {
    pub nonce: [u8; 32],
    pub epoch: u64,
    pub keys: [[u8; 32]; 2],
}
impl Descriptor {
    pub fn valid(&self) -> bool {
        self.epoch > 0
            && self.nonce != [0; 32]
            && self.keys[0] != self.keys[1]
            && self.keys.iter().all(valid_public)
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut b = b"PHR1\x01".to_vec();
        b.extend(self.nonce);
        b.extend(self.epoch.to_be_bytes());
        b.extend(self.keys[0]);
        b.extend(self.keys[1]);
        b
    }
    pub fn parse(b: &[u8]) -> Result<Self> {
        if b.len() != DESCRIPTOR_LEN || &b[..5] != b"PHR1\x01" {
            return Err(Invalid);
        }
        let d = Self {
            nonce: b[5..37].try_into().map_err(|_| Invalid)?,
            epoch: u64::from_be_bytes(b[37..45].try_into().map_err(|_| Invalid)?),
            keys: [
                b[45..77].try_into().map_err(|_| Invalid)?,
                b[77..109].try_into().map_err(|_| Invalid)?,
            ],
        };
        if !d.valid() {
            return Err(Invalid);
        }
        Ok(d)
    }
    pub fn route(&self) -> [u8; 32] {
        let mut b = b"Phemeral/route/v1\0".to_vec();
        b.extend(self.encode());
        hash(&b)
    }
}
/// Canonical origin only, not a URL carrying a path/token. WS is test-loopback only.
pub fn canonical_origin(input: &str) -> Result<String> {
    if input.len() > 255 {
        return Err(Invalid);
    }
    let u = url::Url::parse(input).map_err(|_| Invalid)?;
    let loopback = u
        .host_str()
        .and_then(|s| s.trim_matches(['[', ']']).parse::<std::net::IpAddr>().ok())
        .is_some_and(|ip| ip.is_loopback());
    if !(u.scheme() == "wss" || (u.scheme() == "ws" && loopback))
        || !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
        || u.path() != "/"
        || u.host_str().is_none()
        || u.port() == Some(0)
    {
        return Err(Invalid);
    }
    Ok(u.origin().ascii_serialization())
}
fn auth_prologue(d: &Descriptor, role: u8, origin: &str) -> Result<Vec<u8>> {
    if !d.valid() || role > 1 {
        return Err(Invalid);
    }
    let origin = canonical_origin(origin)?;
    let mut p = b"Phemeral/relay-auth/v1\0".to_vec();
    p.extend((origin.len() as u16).to_be_bytes());
    p.extend(origin.as_bytes());
    p.extend(d.encode());
    p.push(role);
    Ok(p)
}
fn read_empty(h: &mut HandshakeState, b: &[u8]) -> Result<()> {
    if b.len() > MAX_PACKET {
        return Err(Invalid);
    }
    let mut out = [0; MAX_PACKET];
    if h.read_message(b, &mut out).map_err(|_| Invalid)? != 0 {
        return Err(Invalid);
    }
    Ok(())
}
fn write_empty(h: &mut HandshakeState) -> Result<Vec<u8>> {
    let mut out = [0; MAX_PACKET];
    let n = h.write_message(&[], &mut out).map_err(|_| Invalid)?;
    Ok(out[..n].to_vec())
}
/// All errors consume the active cipher state; never retry failed Noise operations.
pub struct Channel(Option<TransportState>);
impl Channel {
    fn alive(&self) -> bool {
        self.0.is_some()
    }
    fn from_handshake(h: HandshakeState) -> Result<Self> {
        Ok(Self(Some(h.into_transport_mode().map_err(|_| Invalid)?)))
    }
    pub fn seal(&mut self, plain: &[u8]) -> Result<Vec<u8>> {
        let mut s = self.0.take().ok_or(Invalid)?;
        if plain.len() > MAX_PACKET - 16 {
            return Err(Invalid);
        }
        let mut b = [0; MAX_PACKET];
        let n = s.write_message(plain, &mut b).map_err(|_| Invalid)?;
        self.0 = Some(s);
        Ok(b[..n].to_vec())
    }
    pub fn open(&mut self, packet: &[u8]) -> Result<Vec<u8>> {
        let mut s = self.0.take().ok_or(Invalid)?;
        if packet.len() > MAX_PACKET {
            return Err(Invalid);
        }
        let mut b = [0; MAX_PACKET];
        let n = s.read_message(packet, &mut b).map_err(|_| Invalid)?;
        self.0 = Some(s);
        Ok(b[..n].to_vec())
    }
}
pub struct AuthClient {
    handshake: Option<HandshakeState>,
    channel: Option<Channel>,
    started: Instant,
}
impl AuthClient {
    pub fn start(
        keys: &LocalKeys,
        d: &Descriptor,
        role: u8,
        origin: &str,
    ) -> Result<(Self, Vec<u8>)> {
        if role > 1 || d.keys[role as usize] != keys.relay_public() {
            return Err(Invalid);
        }
        let p = auth_prologue(d, role, origin)?;
        let mut h = Builder::new(AUTH.parse().map_err(|_| Invalid)?)
            .local_private_key(&keys.relay)
            .map_err(|_| Invalid)?
            .prologue(&p)
            .map_err(|_| Invalid)?
            .build_initiator()
            .map_err(|_| Invalid)?;
        let mut hello = d.encode();
        hello.push(role);
        hello.extend(write_empty(&mut h)?);
        Ok((
            Self {
                handshake: Some(h),
                channel: None,
                started: Instant::now(),
            },
            hello,
        ))
    }
    pub fn respond(&mut self, response: &[u8]) -> Result<Vec<u8>> {
        let mut h = self.handshake.take().ok_or(Invalid)?;
        if self.started.elapsed() > Duration::from_secs(5) {
            return Err(Invalid);
        }
        read_empty(&mut h, response)?;
        let final_proof = write_empty(&mut h)?;
        self.channel = Some(Channel::from_handshake(h)?);
        Ok(final_proof)
    }
    pub fn seal(&mut self, b: &[u8]) -> Result<Vec<u8>> {
        self.channel.as_mut().ok_or(Invalid)?.seal(b)
    }
    pub fn open(&mut self, b: &[u8]) -> Result<Vec<u8>> {
        self.channel.as_mut().ok_or(Invalid)?.open(b)
    }
    pub fn authenticated(&self) -> bool {
        self.channel.as_ref().is_some_and(Channel::alive)
    }
}
pub struct AuthServer {
    handshake: HandshakeState,
    descriptor: Descriptor,
    role: u8,
    started: Instant,
}
impl AuthServer {
    pub fn begin(hello: &[u8], origin: &str) -> Result<(Self, Vec<u8>)> {
        if hello.len() != HELLO_LEN {
            return Err(Invalid);
        }
        let d = Descriptor::parse(&hello[..DESCRIPTOR_LEN])?;
        let role = hello[DESCRIPTOR_LEN];
        let p = auth_prologue(&d, role, origin)?;
        let mut h = Builder::new(AUTH.parse().map_err(|_| Invalid)?)
            .prologue(&p)
            .map_err(|_| Invalid)?
            .build_responder()
            .map_err(|_| Invalid)?;
        read_empty(&mut h, &hello[DESCRIPTOR_LEN + 1..])?;
        let response = write_empty(&mut h)?;
        Ok((
            Self {
                handshake: h,
                descriptor: d,
                role,
                started: Instant::now(),
            },
            response,
        ))
    }
    pub fn finish(mut self, proof: &[u8]) -> Result<(Descriptor, u8, Channel)> {
        if self.started.elapsed() > Duration::from_secs(5) {
            return Err(Invalid);
        }
        read_empty(&mut self.handshake, proof)?;
        if self.handshake.get_remote_static()
            != Some(self.descriptor.keys[self.role as usize].as_slice())
        {
            return Err(Invalid);
        }
        Ok((
            self.descriptor,
            self.role,
            Channel::from_handshake(self.handshake)?,
        ))
    }
}

pub struct PeerUpdate {
    pub outbound: Vec<Vec<u8>>,
    pub data: Option<Vec<u8>>,
    pub ready: bool,
}
pub struct PeerSession {
    role: u8,
    handshake: Option<HandshakeState>,
    channel: Option<Channel>,
    stage: u8,
    started: Instant,
    last_confirmed: Instant,
    last_ping: Instant,
    challenge: Option<([u8; 16], Instant)>,
}
impl PeerSession {
    pub fn new(
        keys: &LocalKeys,
        d: &Descriptor,
        role: u8,
        remote: [u8; 32],
        commitment: [u8; 32],
    ) -> Result<Self> {
        if !d.valid()
            || role > 1
            || !keys.valid()
            || !valid_public(&remote)
            || remote == keys.peer_public()
            || remote == keys.relay_public()
            || d.keys.contains(&remote)
            || d.keys.contains(&keys.peer_public())
            || d.keys[role as usize] != keys.relay_public()
        {
            return Err(Invalid);
        }
        let own = keys.peer_public();
        let peers = if role == 0 {
            [own, remote]
        } else {
            [remote, own]
        };
        let mut p = b"Phemeral/peer-control/v1\0".to_vec();
        p.extend(d.encode());
        p.extend(peers[0]);
        p.extend(peers[1]);
        p.extend(commitment);
        let builder = Builder::new(PEER.parse().map_err(|_| Invalid)?)
            .local_private_key(&keys.peer)
            .map_err(|_| Invalid)?
            .remote_public_key(&remote)
            .map_err(|_| Invalid)?
            .prologue(&p)
            .map_err(|_| Invalid)?;
        let h = if role == 0 {
            builder.build_initiator()
        } else {
            builder.build_responder()
        }
        .map_err(|_| Invalid)?;
        Ok(Self {
            role,
            handshake: Some(h),
            channel: None,
            stage: 0,
            started: Instant::now(),
            last_confirmed: Instant::now(),
            last_ping: Instant::now(),
            challenge: None,
        })
    }
    pub fn start(&mut self) -> Result<Vec<u8>> {
        self.check_deadline()?;
        if self.role != 0 || self.stage != 0 {
            return Err(Invalid);
        }
        self.stage = 1;
        let mut b = vec![1];
        b.extend(write_empty(self.handshake.as_mut().ok_or(Invalid)?)?);
        Ok(b)
    }
    pub fn ready(&self) -> bool {
        self.stage == 4
            && self.channel.as_ref().is_some_and(Channel::alive)
            && self.last_confirmed.elapsed() < Duration::from_secs(35)
    }
    fn transport(&mut self, plain: &[u8]) -> Result<Vec<u8>> {
        let mut b = vec![3];
        b.extend(self.channel.as_mut().ok_or(Invalid)?.seal(plain)?);
        Ok(b)
    }
    pub fn receive(&mut self, packet: &[u8]) -> Result<PeerUpdate> {
        let result = self.receive_inner(packet);
        if result.is_err() {
            self.stage = 255;
            self.handshake = None;
            self.channel = None;
        }
        result
    }
    fn receive_inner(&mut self, packet: &[u8]) -> Result<PeerUpdate> {
        self.check_deadline()?;
        if packet.is_empty() || packet.len() > 512 {
            return Err(Invalid);
        }
        let mut outbound = Vec::new();
        let mut data = None;
        match packet[0] {
            1 if self.role == 1 && self.stage == 0 => {
                let mut h = self.handshake.take().ok_or(Invalid)?;
                read_empty(&mut h, &packet[1..])?;
                let mut b = vec![2];
                b.extend(write_empty(&mut h)?);
                self.channel = Some(Channel::from_handshake(h)?);
                self.stage = 2;
                outbound.push(b);
            }
            2 if self.role == 0 && self.stage == 1 => {
                let mut h = self.handshake.take().ok_or(Invalid)?;
                read_empty(&mut h, &packet[1..])?;
                self.channel = Some(Channel::from_handshake(h)?);
                self.stage = 3;
                outbound.push(self.transport(&[1])?);
            }
            3 => {
                let plain = self.channel.as_mut().ok_or(Invalid)?.open(&packet[1..])?;
                match plain.as_slice() {
                    [1] if self.role == 1 && self.stage == 2 => {
                        outbound.push(self.transport(&[2])?);
                        self.stage = 4;
                        self.last_confirmed = Instant::now();
                    }
                    [2] if self.role == 0 && self.stage == 3 => {
                        self.stage = 4;
                        self.last_confirmed = Instant::now();
                    }
                    [0x10, rest @ ..] if self.ready() && rest.len() == phemeral_protocol::WIRE => {
                        data = Some(rest.to_vec());
                    }
                    [0x20, nonce @ ..] if self.ready() && nonce.len() == 16 => {
                        let mut pong = vec![0x21];
                        pong.extend(nonce);
                        outbound.push(self.transport(&pong)?);
                    }
                    [0x21, nonce @ ..]
                        if self.ready()
                            && self.challenge.as_ref().is_some_and(|(n, sent)| {
                                n.as_slice() == nonce && sent.elapsed() < Duration::from_secs(35)
                            }) =>
                    {
                        // Conservatively date the proof to challenge issuance,
                        // not arrival: a buffered PONG cannot buy a new full window.
                        let (_, sent) = self.challenge.take().ok_or(Invalid)?;
                        self.last_confirmed = sent;
                    }
                    _ => return Err(Invalid),
                }
            }
            _ => return Err(Invalid),
        }
        Ok(PeerUpdate {
            outbound,
            data,
            ready: self.ready(),
        })
    }
    pub fn send(&mut self, envelope: &[u8]) -> Result<Vec<u8>> {
        self.check_deadline()?;
        if !self.ready()
            || envelope.len() != phemeral_protocol::WIRE
            || phemeral_protocol::Header::parse(envelope).is_none()
        {
            return Err(Invalid);
        }
        let mut p = vec![0x10];
        p.extend(envelope);
        self.transport(&p)
    }
    fn check_deadline(&mut self) -> Result<()> {
        let expired = if self.stage == 4 {
            self.last_confirmed.elapsed() >= Duration::from_secs(35)
        } else {
            self.started.elapsed() > Duration::from_secs(20)
        };
        if self.stage == 255 || expired {
            self.stage = 255;
            self.handshake = None;
            self.channel = None;
            self.challenge = None;
            return Err(Invalid);
        }
        Ok(())
    }
    /// Invoke every few seconds. Expiry destroys readiness; never restores old sessions.
    pub fn tick(&mut self) -> Result<Option<Vec<u8>>> {
        self.check_deadline()?;
        if self.stage != 4 {
            return Ok(None);
        }
        if !self.ready() {
            self.channel = None;
            self.stage = 255;
            return Err(Invalid);
        }
        if self.last_ping.elapsed() < Duration::from_secs(10) || self.challenge.is_some() {
            return Ok(None);
        }
        let nonce: [u8; 16] = random()?;
        self.challenge = Some((nonce, Instant::now()));
        self.last_ping = Instant::now();
        let mut b = vec![0x20];
        b.extend(nonce);
        Ok(Some(self.transport(&b)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pair() -> (LocalKeys, LocalKeys, Descriptor) {
        let a = LocalKeys::generate().unwrap();
        let b = LocalKeys::generate().unwrap();
        let d = Descriptor {
            nonce: random().unwrap(),
            epoch: 1,
            keys: [a.relay_public(), b.relay_public()],
        };
        (a, b, d)
    }
    #[test]
    fn authorization_is_fresh_role_bound_and_transport_replay_fails_closed() {
        let (a, _, d) = pair();
        let origin = "wss://test.invalid";
        let (mut client, hello) = AuthClient::start(&a, &d, 0, origin).unwrap();
        let (server, response) = AuthServer::begin(&hello, origin).unwrap();
        let proof = client.respond(&response).unwrap();
        let (_, role, mut server) = server.finish(&proof).unwrap();
        assert_eq!(role, 0);
        let p = client.seal(b"hello").unwrap();
        assert_eq!(server.open(&p).unwrap(), b"hello");
        assert!(server.open(&p).is_err());
        assert!(server.open(&client.seal(b"next").unwrap()).is_err());
        let (server2, _) = AuthServer::begin(&hello, origin).unwrap();
        assert!(server2.finish(&proof).is_err());
        let (mut other, other_hello) = AuthClient::start(&a, &d, 0, origin).unwrap();
        let (server3, response3) = AuthServer::begin(&other_hello, "wss://other.invalid").unwrap();
        assert!(other.respond(&response3).is_err());
        drop(server3);
        assert!(client.authenticated());
        assert!(client.seal(&[0; MAX_PACKET]).is_err());
        assert!(!client.authenticated());
        assert!(AuthClient::start(&a, &d, 1, origin).is_err());
        assert!(AuthServer::begin(&[0; 85], origin).is_err());
    }
    #[test]
    fn server_rejects_valid_noise_proof_with_unadvertised_static_key() {
        let (_, _, descriptor) = pair();
        let rogue = LocalKeys::generate().unwrap();
        for role in [0, 1] {
            let prologue = auth_prologue(&descriptor, role, "wss://test.invalid").unwrap();
            // Bypass the honest AuthClient guard: the server must enforce key
            // authorization even when a malicious initiator completes valid Noise.
            let mut handshake = Builder::new(AUTH.parse().unwrap())
                .local_private_key(&rogue.relay)
                .unwrap()
                .prologue(&prologue)
                .unwrap()
                .build_initiator()
                .unwrap();
            let mut hello = descriptor.encode();
            hello.push(role);
            hello.extend(write_empty(&mut handshake).unwrap());
            let (server, response) = AuthServer::begin(&hello, "wss://test.invalid").unwrap();
            read_empty(&mut handshake, &response).unwrap();
            let proof = write_empty(&mut handshake).unwrap();
            assert!(server.finish(&proof).is_err());
        }
    }
    #[test]
    fn peer_requires_fresh_post_handshake_confirmation_and_rejects_old_transcripts() {
        let (a, b, d) = pair();
        let commitment = random().unwrap();
        let mut alice = PeerSession::new(&a, &d, 0, b.peer_public(), commitment).unwrap();
        let mut bob = PeerSession::new(&b, &d, 1, a.peer_public(), commitment).unwrap();
        let first = alice.start().unwrap();
        let response = bob.receive(&first).unwrap().outbound.remove(0);
        assert!(!bob.ready());
        let ready = alice.receive(&response).unwrap().outbound.remove(0);
        assert!(!alice.ready());
        let ack = bob.receive(&ready).unwrap().outbound.remove(0);
        assert!(bob.ready());
        alice.receive(&ack).unwrap();
        assert!(alice.ready());
        let mut fresh_bob = PeerSession::new(&b, &d, 1, a.peer_public(), commitment).unwrap();
        fresh_bob.receive(&first).unwrap();
        assert!(!fresh_bob.ready());
        assert!(fresh_bob.receive(&ready).is_err());
        assert!(alice.receive(&ack).is_err());
        assert!(!alice.ready());
    }
    #[test]
    fn descriptors_and_origins_are_strict() {
        let (_, _, d) = pair();
        assert_eq!(Descriptor::parse(&d.encode()).unwrap().route(), d.route());
        let mut alias = [0xff; 32];
        alias[31] = 0x7f;
        assert!(!valid_public(&alias));
        assert!(!valid_public(&[0; 32]));
        let mut one = [0; 32];
        one[0] = 1;
        assert!(!valid_public(&one));
        for origin in [
            "ws://example.com",
            "https://example.com",
            "wss://x/a",
            "wss://x/?q=x",
            "wss://user@x",
            "wss://x/#a",
        ] {
            assert!(canonical_origin(origin).is_err());
        }
        assert_eq!(
            canonical_origin("wss://TEST.invalid:443/").unwrap(),
            "wss://test.invalid"
        );
        assert!(canonical_origin("ws://127.0.0.1:9000").is_ok());
    }
}

#[cfg(test)]
mod additional_tests {
    use super::*;
    fn ready_pair() -> (PeerSession, PeerSession) {
        let a = LocalKeys::generate().unwrap();
        let b = LocalKeys::generate().unwrap();
        let d = Descriptor {
            nonce: random().unwrap(),
            epoch: 1,
            keys: [a.relay_public(), b.relay_public()],
        };
        let commitment = random().unwrap();
        let mut a_peer = PeerSession::new(&a, &d, 0, b.peer_public(), commitment).unwrap();
        let mut b_peer = PeerSession::new(&b, &d, 1, a.peer_public(), commitment).unwrap();
        let response = b_peer
            .receive(&a_peer.start().unwrap())
            .unwrap()
            .outbound
            .remove(0);
        let ready = a_peer.receive(&response).unwrap().outbound.remove(0);
        let ack = b_peer.receive(&ready).unwrap().outbound.remove(0);
        a_peer.receive(&ack).unwrap();
        (a_peer, b_peer)
    }
    #[test]
    fn buffered_data_does_not_extend_challenge_confirmed_liveness() {
        let (mut a, mut b) = ready_pair();
        let previous = b.last_confirmed;
        let mut data = phemeral_protocol::Header {
            id: [7; 16],
            generation: 1,
            to_alice: false,
            index: 0,
        }
        .encode();
        data.resize(phemeral_protocol::WIRE, 0);
        let packet = a.send(&data).unwrap();
        b.receive(&packet).unwrap();
        assert_eq!(b.last_confirmed, previous);
        b.last_ping = Instant::now() - Duration::from_secs(11);
        let ping = b.tick().unwrap().unwrap();
        let pong = a.receive(&ping).unwrap().outbound.remove(0);
        b.receive(&pong).unwrap();
        assert!(b.last_confirmed > previous);
        b.last_confirmed = Instant::now() - Duration::from_secs(36);
        assert!(!b.ready());
        assert!(b.tick().is_err());
    }
    #[test]
    fn delayed_pong_does_not_extend_liveness_from_arrival_time() {
        let (mut a, mut b) = ready_pair();
        b.last_confirmed = Instant::now() - Duration::from_secs(30);
        b.last_ping = Instant::now() - Duration::from_secs(11);
        let ping = b.tick().unwrap().unwrap();
        let issued = Instant::now() - Duration::from_secs(25);
        b.challenge.as_mut().unwrap().1 = issued;
        let pong = a.receive(&ping).unwrap().outbound.remove(0);
        b.receive(&pong).unwrap();
        assert_eq!(b.last_confirmed, issued);
        assert!(b.last_confirmed.elapsed() >= Duration::from_secs(25));
    }
    #[test]
    fn inner_auth_and_peer_deadlines_are_enforced_without_tick() {
        let a = LocalKeys::generate().unwrap();
        let b = LocalKeys::generate().unwrap();
        let d = Descriptor {
            nonce: random().unwrap(),
            epoch: 1,
            keys: [a.relay_public(), b.relay_public()],
        };
        let origin = "wss://test.invalid";
        let (mut c, hello) = AuthClient::start(&a, &d, 0, origin).unwrap();
        let (_, response) = AuthServer::begin(&hello, origin).unwrap();
        c.started = Instant::now() - Duration::from_secs(6);
        assert!(c.respond(&response).is_err());
        assert!(!c.authenticated());
        let (mut c, hello) = AuthClient::start(&a, &d, 0, origin).unwrap();
        let (mut s, response) = AuthServer::begin(&hello, origin).unwrap();
        let proof = c.respond(&response).unwrap();
        s.started = Instant::now() - Duration::from_secs(6);
        assert!(s.finish(&proof).is_err());
        let commitment = random().unwrap();
        let mut ap = PeerSession::new(&a, &d, 0, b.peer_public(), commitment).unwrap();
        let mut bp = PeerSession::new(&b, &d, 1, a.peer_public(), commitment).unwrap();
        let first = ap.start().unwrap();
        bp.started = Instant::now() - Duration::from_secs(21);
        assert!(bp.receive(&first).is_err());
        assert!(bp.channel.is_none());
        let (mut ap, mut bp) = ready_pair();
        let mut data = phemeral_protocol::Header {
            id: [7; 16],
            generation: 1,
            to_alice: false,
            index: 0,
        }
        .encode();
        data.resize(phemeral_protocol::WIRE, 0);
        let packet = ap.send(&data).unwrap();
        bp.last_confirmed = Instant::now() - Duration::from_secs(36);
        assert!(bp.receive(&packet).is_err());
        assert!(bp.channel.is_none());
    }
    #[test]
    fn malformed_public_aliases_are_rejected_before_identity_hashing() {
        let mut p = [0xff; 32];
        p[0] = 0xec;
        p[31] = 0x7f;
        assert!(!valid_public(&p));
        p[0] = 0xed;
        assert!(!valid_public(&p));
        p[0] = 0xee;
        assert!(!valid_public(&p));
        let keys = LocalKeys::generate().unwrap();
        let mut high = keys.relay_public();
        high[31] |= 0x80;
        assert!(!valid_public(&high));
        let mut d = Descriptor {
            nonce: random().unwrap(),
            epoch: 1,
            keys: [keys.relay_public(), keys.relay_public()],
        };
        assert!(!d.valid());
        d.keys[1] = LocalKeys::generate().unwrap().relay_public();
        let mut bytes = d.encode();
        bytes.push(0);
        assert!(Descriptor::parse(&bytes).is_err());
    }
}
