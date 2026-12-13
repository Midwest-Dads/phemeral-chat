use futures_util::{SinkExt, StreamExt};
use phemeral_relay::{Config, OFFLINE, PRESENCE, REGISTERED, Relay, serve};
use phemeral_session::{AuthClient, Descriptor, FORWARD, LocalKeys, random};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    net::{TcpListener, TcpStream},
    task::JoinHandle,
    time::timeout,
};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};
const ORIGIN: &str = "wss://relay-test.invalid";
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
struct Server {
    relay: Relay,
    task: JoinHandle<std::io::Result<()>>,
    http: String,
    ws: String,
}
impl Server {
    async fn start(mut config: Config) -> Self {
        config.origin = ORIGIN.into();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let relay = Relay::new(config);
        let task = tokio::spawn(serve(listener, relay.clone()));
        Self {
            relay,
            task,
            http: format!("http://{addr}"),
            ws: format!("ws://{addr}/v0/ws"),
        }
    }
    async fn stop(self) {
        self.relay.shutdown();
        timeout(Duration::from_secs(8), self.task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }
}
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
async fn raw(socket: &mut Socket) -> Vec<u8> {
    loop {
        match timeout(Duration::from_secs(3), socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap()
        {
            Message::Binary(b) => return b.to_vec(),
            Message::Ping(_) => socket.flush().await.unwrap(),
            _ => panic!("unexpected socket state"),
        }
    }
}
async fn closed(socket: &mut Socket) {
    timeout(Duration::from_secs(3), async {
        loop {
            match socket.next().await {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => break,
                Some(Ok(Message::Ping(_))) => {
                    let _ = socket.flush().await;
                }
                _ => {}
            }
        }
    })
    .await
    .unwrap();
}
struct Authorized {
    socket: Socket,
    auth: AuthClient,
}
impl Authorized {
    async fn connect(url: &str, keys: &LocalKeys, d: &Descriptor, role: u8) -> Self {
        let mut socket = connect_async(url).await.unwrap().0;
        let (mut auth, hello) = AuthClient::start(keys, d, role, ORIGIN).unwrap();
        socket.send(Message::Binary(hello.into())).await.unwrap();
        let proof = auth.respond(&raw(&mut socket).await).unwrap();
        socket.send(Message::Binary(proof.into())).await.unwrap();
        Self { socket, auth }
    }
    async fn recv(&mut self) -> Vec<u8> {
        self.auth.open(&raw(&mut self.socket).await).unwrap()
    }
    async fn send(&mut self, plain: &[u8]) {
        let p = self.auth.seal(plain).unwrap();
        self.socket.send(Message::Binary(p.into())).await.unwrap();
    }
}
#[tokio::test]
async fn authorized_routes_forward_opaque_data_without_takeover() {
    let s = Server::start(Config::default()).await;
    let (a, b, d) = pair();
    let mut alice = Authorized::connect(&s.ws, &a, &d, 0).await;
    assert_eq!(alice.recv().await, [REGISTERED, 0]);
    alice.send(&[FORWARD, 3, 1]).await;
    assert_eq!(alice.recv().await, [OFFLINE]);
    let mut bob = Authorized::connect(&s.ws, &b, &d, 1).await;
    assert_eq!(bob.recv().await, [REGISTERED, 1]);
    assert_eq!(alice.recv().await, [PRESENCE, 1]);
    let mut duplicate = Authorized::connect(&s.ws, &a, &d, 0).await;
    closed(&mut duplicate.socket).await;
    alice.send(&[FORWARD, 3, 2]).await;
    assert_eq!(bob.recv().await, [FORWARD, 3, 2]);
    bob.send(&[FORWARD, 3, 3]).await;
    assert_eq!(alice.recv().await, [FORWARD, 3, 3]);
    bob.socket.close(None).await.unwrap();
    assert_eq!(alice.recv().await, [PRESENCE, 0]);
    let mut bob = Authorized::connect(&s.ws, &b, &d, 1).await;
    assert_eq!(bob.recv().await, [REGISTERED, 1]);
    assert_eq!(alice.recv().await, [PRESENCE, 1]);
    s.stop().await;
    closed(&mut alice.socket).await;
    closed(&mut bob.socket).await;
}
#[tokio::test]
async fn captured_proof_does_not_claim_an_empty_route() {
    let s = Server::start(Config::default()).await;
    let (a, _, d) = pair();
    let (mut client, hello) = AuthClient::start(&a, &d, 0, ORIGIN).unwrap();
    let mut first = connect_async(&s.ws).await.unwrap().0;
    first
        .send(Message::Binary(hello.clone().into()))
        .await
        .unwrap();
    let proof = client.respond(&raw(&mut first).await).unwrap();
    assert_eq!(s.relay.stats().active_routes, 0);
    first
        .send(Message::Binary(proof.clone().into()))
        .await
        .unwrap();
    assert_eq!(
        client.open(&raw(&mut first).await).unwrap(),
        [REGISTERED, 0]
    );
    first.close(None).await.unwrap();
    closed(&mut first).await;
    let mut replay = connect_async(&s.ws).await.unwrap().0;
    replay.send(Message::Binary(hello.into())).await.unwrap();
    raw(&mut replay).await;
    assert_eq!(s.relay.stats().active_routes, 0);
    replay.send(Message::Binary(proof.into())).await.unwrap();
    closed(&mut replay).await;
    assert_eq!(s.relay.stats().active_routes, 0);
    let mut legitimate = Authorized::connect(&s.ws, &a, &d, 0).await;
    assert_eq!(legitimate.recv().await, [REGISTERED, 0]);
    s.stop().await;
}
#[tokio::test]
async fn malformed_legacy_oversized_and_origin_substitution_fail_closed() {
    let s = Server::start(Config::default()).await;
    for bytes in [vec![], vec![0; 85], vec![0; 1025], b"PHR0".to_vec()] {
        let mut socket = connect_async(&s.ws).await.unwrap().0;
        socket.send(Message::Binary(bytes.into())).await.unwrap();
        closed(&mut socket).await;
    }
    let (a, _, d) = pair();
    let (mut client, hello) = AuthClient::start(&a, &d, 0, "wss://other.invalid").unwrap();
    let mut socket = connect_async(&s.ws).await.unwrap().0;
    socket.send(Message::Binary(hello.into())).await.unwrap();
    assert!(client.respond(&raw(&mut socket).await).is_err());
    socket.close(None).await.unwrap();
    assert_eq!(s.relay.stats().active_routes, 0);
    let mut socket = Authorized::connect(&s.ws, &a, &d, 0).await;
    socket.recv().await;
    socket.send(b"PHM0 wrong outer framing").await;
    closed(&mut socket.socket).await;
    s.stop().await;
}
#[tokio::test]
async fn incomplete_handshake_is_bounded_and_does_not_reserve_route() {
    let s = Server::start(Config {
        registration_timeout: Duration::from_millis(100),
        max_handshakes: 1,
        ..Config::default()
    })
    .await;
    let mut idle = connect_async(&s.ws).await.unwrap().0;
    assert_eq!(s.relay.stats().active_routes, 0);
    closed(&mut idle).await;
    let (a, _, d) = pair();
    let mut authorized = Authorized::connect(&s.ws, &a, &d, 0).await;
    assert_eq!(authorized.recv().await, [REGISTERED, 0]);
    s.stop().await;
}
#[tokio::test]
async fn relay_transport_replay_closes_session() {
    let s = Server::start(Config::default()).await;
    let (a, _, d) = pair();
    let mut socket = Authorized::connect(&s.ws, &a, &d, 0).await;
    socket.recv().await;
    let p = socket.auth.seal(&[FORWARD, 3, 1]).unwrap();
    socket
        .socket
        .send(Message::Binary(p.clone().into()))
        .await
        .unwrap();
    assert_eq!(socket.recv().await, [OFFLINE]);
    socket.socket.send(Message::Binary(p.into())).await.unwrap();
    closed(&mut socket.socket).await;
    s.stop().await;
}

#[derive(Default)]
struct Memory(
    Mutex<Vec<u8>>,
    Mutex<Option<(std::sync::Weak<phemeral_ffi::MobileClient>, u64)>>,
);
impl phemeral_ffi::MobileStorage for Memory {
    fn identity(&self) -> Result<Vec<u8>, phemeral_ffi::MobileError> {
        Ok(format!("relay-fixture:{:p}", self).into_bytes())
    }
    fn load(&self) -> Result<Vec<u8>, phemeral_ffi::MobileError> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn commit(&self, expected_hash: Vec<u8>, b: Vec<u8>) -> Result<(), phemeral_ffi::MobileError> {
        let mut current = self.0.lock().unwrap();
        if phemeral_session::hash(&current).as_slice() != expected_hash {
            return Err(phemeral_ffi::MobileError::Storage);
        }
        *current = b;
        if let Some((client, generation)) = self.1.lock().unwrap().take() {
            client
                .upgrade()
                .unwrap()
                .network_closed(generation)
                .unwrap();
        }
        Ok(())
    }
}
fn scan(client: &phemeral_ffi::MobileClient, frames: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    let mut result = vec![];
    let generation = client.reset_scanner().unwrap();
    for f in frames {
        let p = client.scan(generation, f).unwrap();
        if !p.frames.is_empty() {
            result = p.frames
        }
    }
    result
}
struct Phone {
    client: Arc<phemeral_ffi::MobileClient>,
    socket: Socket,
    generation: u64,
    received: Vec<String>,
}
impl Phone {
    async fn connect(client: Arc<phemeral_ffi::MobileClient>, url: &str) -> Self {
        let mut socket = connect_async(url).await.unwrap().0;
        let start = client.connect_relay(ORIGIN.into()).unwrap();
        socket
            .send(Message::Binary(start.packet.into()))
            .await
            .unwrap();
        Self {
            client,
            socket,
            generation: start.generation,
            received: vec![],
        }
    }
    async fn step(&mut self) {
        let Ok(Some(Ok(message))) = timeout(Duration::from_millis(30), self.socket.next()).await
        else {
            return;
        };
        match message {
            Message::Binary(b) => {
                let update = self
                    .client
                    .relay_message(self.generation, b.to_vec())
                    .unwrap();
                for p in update.outbound {
                    self.socket.send(Message::Binary(p.into())).await.unwrap();
                }
                self.received.extend(update.received);
            }
            Message::Ping(_) => self.socket.flush().await.unwrap(),
            _ => panic!("unexpected phone socket state"),
        }
    }
    async fn send(&mut self, text: &str) {
        let p = self
            .client
            .prepare_message(self.generation, text.into())
            .unwrap();
        self.socket.send(Message::Binary(p.into())).await.unwrap();
    }
}
async fn drive(a: &mut Phone, b: &mut Phone, message: Option<&str>) {
    for _ in 0..100 {
        a.step().await;
        b.step().await;
        if let Some(text) = message {
            if a.received.iter().chain(&b.received).any(|s| s == text) {
                return;
            }
        } else if a.client.status().unwrap().peer_ready && b.client.status().unwrap().peer_ready {
            return;
        }
    }
    panic!("native client convergence deadline")
}
#[tokio::test]
async fn actual_uniffi_state_machine_pairs_authenticates_messages_and_reconnects() {
    let s = Server::start(Config::default()).await;
    client_contract(&s.ws).await;
    s.stop().await;
}
async fn client_contract(url: &str) {
    let sa = Arc::new(Memory::default());
    let sb = Arc::new(Memory::default());
    let a = phemeral_ffi::MobileClient::create(sa.clone()).unwrap();
    let b = phemeral_ffi::MobileClient::create(sb.clone()).unwrap();
    let reply = scan(&b, a.begin_pairing(3, 2).unwrap());
    let final_frames = scan(&a, reply);
    assert!(!b.status().unwrap().peer_ready);
    scan(&b, final_frames);
    assert!(a.prepare_message(0, "premature".into()).is_err());
    let mut a = Phone::connect(a, url).await;
    let mut b = Phone::connect(b, url).await;
    for _ in 0..100 {
        a.step().await;
        b.step().await;
        if a.client.status().unwrap().peer_ready && b.client.status().unwrap().peer_ready {
            break;
        }
    }
    assert!(a.client.status().unwrap().peer_ready && b.client.status().unwrap().peer_ready);
    a.send("synthetic hello").await;
    b.send("synthetic reply").await;
    for _ in 0..20 {
        a.step().await;
        b.step().await;
        if !a.received.is_empty() && !b.received.is_empty() {
            break;
        }
    }
    assert_eq!(a.received, ["synthetic reply"]);
    assert_eq!(b.received, ["synthetic hello"]);
    assert_eq!(a.client.status().unwrap().remaining, 2);
    let old_generation = a.generation;
    a.client.network_closed(a.generation).unwrap();
    assert!(!a.client.status().unwrap().peer_ready);
    assert!(
        a.client
            .prepare_message(a.generation, "offline".into())
            .is_err()
    );
    a.socket.close(None).await.unwrap();
    closed(&mut a.socket).await;
    b.client.network_closed(b.generation).unwrap();
    b.socket.close(None).await.unwrap();
    closed(&mut b.socket).await;
    let a_client = a.client;
    let b_client = b.client;
    let mut a = Phone::connect(a_client, url).await;
    let mut b = Phone::connect(b_client, url).await;
    a.client.network_closed(old_generation).unwrap(); // Late callback cannot kill replacement.
    for _ in 0..100 {
        a.step().await;
        b.step().await;
        if a.client.status().unwrap().peer_ready && b.client.status().unwrap().peer_ready {
            break;
        }
    }
    assert!(a.client.status().unwrap().peer_ready);
    a.send("last allocation").await;
    for _ in 0..20 {
        b.step().await;
        if !b.received.is_empty() {
            break;
        }
    }
    assert_eq!(b.received, ["last allocation"]);
    assert_eq!(a.client.status().unwrap().remaining, 1);
    // Terminal closure fires while the native authority and backend commit
    // mutexes are held. The slot commits, but no prepared packet may escape.
    *sa.1.lock().unwrap() = Some((Arc::downgrade(&a.client), a.generation));
    assert!(
        a.client
            .prepare_message(a.generation, "closure during commit".into())
            .is_err()
    );
    assert!(!a.client.status().unwrap().peer_ready);
    assert_eq!(a.client.status().unwrap().remaining, 0);
    assert!(
        a.client
            .prepare_message(a.generation, "no fallback".into())
            .is_err()
    );
    let reply = scan(&b.client, a.client.begin_pairing(1, 1).unwrap());
    let final_proof = scan(&a.client, reply);
    assert!(a.client.status().unwrap().needs_peer_confirmation);
    assert!(a.client.begin_pairing(1, 1).is_err());
    scan(&b.client, final_proof);
    a.socket.close(None).await.unwrap();
    b.socket.close(None).await.unwrap();
    let old_a_generation = a.generation;
    let old_b_generation = b.generation;
    let mut a = Phone::connect(a.client, url).await;
    let mut b = Phone::connect(b.client, url).await;
    drive(&mut a, &mut b, None).await;
    assert!(!a.client.status().unwrap().needs_peer_confirmation);
    assert!(!b.client.status().unwrap().needs_peer_confirmation);
    a.client.network_closed(old_a_generation).unwrap();
    b.client.network_closed(old_b_generation).unwrap();
    assert!(a.client.status().unwrap().peer_ready);
    assert!(b.client.status().unwrap().peer_ready);
    a.send("synthetic new epoch").await;
    drive(&mut a, &mut b, Some("synthetic new epoch")).await;
    assert!(
        a.client
            .prepare_message(a.generation, "no fallback when connected".into())
            .is_err()
    );
    assert!(a.client.status().unwrap().peer_ready);
    b.send("synthetic preserved old allocation").await;
    drive(&mut a, &mut b, Some("synthetic preserved old allocation")).await;
    b.send("synthetic new Bob allocation").await;
    drive(&mut a, &mut b, Some("synthetic new Bob allocation")).await;
    assert_eq!(a.client.status().unwrap().remaining, 0);
    assert_eq!(b.client.status().unwrap().remaining, 0);
    drop(a);
    drop(b);
    let resumed = phemeral_ffi::MobileClient::resume(sa).unwrap();
    assert_eq!(resumed.status().unwrap().remaining, 0);
    assert!(!resumed.status().unwrap().peer_ready);
}
fn image_http() -> Option<String> {
    let base = std::env::var("RELAY_TEST_HTTP").ok()?;
    assert!(base.starts_with("http://127.0.0.1:"));
    Some(base)
}
#[tokio::test]
async fn image_contract() {
    let Some(base) = image_http() else { return };
    assert_eq!(
        reqwest::get(format!("{base}/up")).await.unwrap().status(),
        200
    );
    let (a, b, d) = pair();
    let url = base.replacen("http://", "ws://", 1) + "/v0/ws";
    let mut a = Authorized::connect(&url, &a, &d, 0).await;
    assert_eq!(a.recv().await, [REGISTERED, 0]);
    let mut b = Authorized::connect(&url, &b, &d, 1).await;
    assert_eq!(b.recv().await, [REGISTERED, 1]);
    a.recv().await;
    a.send(&[FORWARD, 3, 42]).await;
    assert_eq!(b.recv().await, [FORWARD, 3, 42]);
    drop(a);
    drop(b);
    client_contract(&url).await;
}
#[tokio::test]
#[ignore = "CI sends actual SIGTERM to candidate image"]
async fn image_sigterm() {
    let base = image_http().unwrap();
    let (a, _, d) = pair();
    let url = base.replacen("http://", "ws://", 1) + "/v0/ws";
    let mut a = Authorized::connect(&url, &a, &d, 0).await;
    a.recv().await;
    std::fs::write(std::env::var("RELAY_SHUTDOWN_MARKER").unwrap(), b"ready").unwrap();
    closed(&mut a.socket).await;
}
#[tokio::test]
#[ignore = "bounded four-pair synthetic observation, not a capacity benchmark"]
async fn image_load() {
    let base = image_http().unwrap();
    let url = base.replacen("http://", "ws://", 1) + "/v0/ws";
    let mut pairs = Vec::new();
    for _ in 0..4 {
        let (a, b, d) = pair();
        let mut a = Authorized::connect(&url, &a, &d, 0).await;
        a.recv().await;
        let mut b = Authorized::connect(&url, &b, &d, 1).await;
        b.recv().await;
        a.recv().await;
        pairs.push((a, b));
    }
    for _ in 0..12 {
        for (a, b) in &mut pairs {
            a.send(&[FORWARD, 3, 42]).await;
            assert_eq!(b.recv().await, [FORWARD, 3, 42]);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}
#[tokio::test]
async fn health_is_not_pairing_readiness() {
    let s = Server::start(Config::default()).await;
    let response = reqwest::get(format!("{}/up", s.http)).await.unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.bytes().await.unwrap().as_ref(), b"ok");
    assert_eq!(s.relay.stats().active_routes, 0);
    s.stop().await;
}

#[tokio::test]
async fn offline_mail_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mail");
    async fn start(path: &std::path::Path) -> Server {
        let relay = Relay::with_mailbox(
            Config {
                origin: ORIGIN.into(),
                ..Config::default()
            },
            path.into(),
        )
        .await
        .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        Server {
            task: tokio::spawn(serve(listener, relay.clone())),
            relay,
            http: String::new(),
            ws: format!("ws://{addr}/v0/ws"),
        }
    }
    async fn exchange(phone: &mut Phone) -> String {
        let packet = raw(&mut phone.socket).await;
        let update = phone
            .client
            .relay_message(phone.generation, packet)
            .unwrap();
        for p in update.outbound {
            phone.socket.send(Message::Binary(p.into())).await.unwrap();
        }
        phone.received.extend(update.received);
        update.mail_event
    }
    async fn request(phone: &mut Phone, freeze: bool) {
        let packet = phone
            .client
            .fetch_mail(phone.generation, freeze)
            .unwrap()
            .unwrap();
        if !freeze {
            assert!(
                phone
                    .client
                    .fetch_mail(phone.generation, false)
                    .unwrap()
                    .is_none()
            );
        }
        phone
            .socket
            .send(Message::Binary(packet.into()))
            .await
            .unwrap();
    }
    let s = start(&path).await;
    let a = phemeral_ffi::MobileClient::create(Arc::new(Memory::default())).unwrap();
    let store = Arc::new(Memory::default());
    let b = phemeral_ffi::MobileClient::create(store.clone()).unwrap();
    let reply = scan(&b, a.begin_exchange(3, 2, true).unwrap());
    let proof = scan(&a, reply);
    scan(&b, proof);
    let mut a = Phone::connect(a, &s.ws).await;
    let mut b = Phone::connect(b, &s.ws).await;
    drive(&mut a, &mut b, None).await;
    b.socket.close(None).await.unwrap();
    closed(&mut b.socket).await;
    exchange(&mut a).await;
    assert!(!a.client.status().unwrap().peer_ready);
    for _ in 0..2 {
        a.send("fixture").await;
        assert_eq!(exchange(&mut a).await, "queued");
        assert!(a.client.status().unwrap().can_deposit);
    }
    assert_eq!(a.client.status().unwrap().remaining, 1);
    request(&mut a, true).await;
    assert_eq!(exchange(&mut a).await, "blocked");
    assert!(a.client.begin_pairing(1, 1).is_err());
    let alice = a.client.clone();
    drop(a);
    s.stop().await;
    let s = start(&path).await;
    let mut b = Phone::connect(b.client, &s.ws).await;
    exchange(&mut b).await;
    exchange(&mut b).await;
    request(&mut b, false).await;
    // Close during the durability callback: no ACK or plaintext escapes this generation.
    *store.1.lock().unwrap() = Some((Arc::downgrade(&b.client), b.generation));
    let page = raw(&mut b.socket).await;
    assert!(b.client.relay_message(b.generation, page).is_err());
    b.socket.close(None).await.unwrap();
    closed(&mut b.socket).await;
    drop(b);
    let bob = phemeral_ffi::MobileClient::resume(store).unwrap();
    assert_eq!(bob.unread_mail().unwrap().len(), 2);
    let mut b = Phone::connect(bob, &s.ws).await;
    exchange(&mut b).await;
    exchange(&mut b).await;
    for pass in 0..2 {
        request(&mut b, false).await;
        if pass == 0 {
            // Exactly one replay page, acknowledged without adding a second copy.
            assert!(exchange(&mut b).await.is_empty());
        }
        assert_eq!(exchange(&mut b).await, "done");
        assert!(b.received.is_empty());
        assert_eq!(b.client.unread_mail().unwrap().len(), 2);
    }
    let mut a = Phone::connect(alice, &s.ws).await;
    drive(&mut a, &mut b, None).await;
    request(&mut a, true).await;
    assert_eq!(exchange(&mut a).await, "frozen");
    let reply = scan(&b.client, a.client.begin_pairing(1, 1).unwrap());
    let proof = scan(&a.client, reply);
    scan(&b.client, proof);
    assert!(a.client.status().unwrap().mailbox);
    assert!(a.client.status().unwrap().needs_peer_confirmation);
    assert_eq!(a.client.status().unwrap().remaining, 2);
    assert_eq!(b.client.unread_mail().unwrap().len(), 2);
    s.stop().await;
}

#[tokio::test]
async fn simultaneous_routes_survive_sibling_disconnect_and_reconnect() {
    let s = Server::start(Config::default()).await;
    let (a, b, ab) = pair();
    let (other, c, ac) = pair();
    let mut first = Authorized::connect(&s.ws, &a, &ab, 0).await;
    let mut second = Authorized::connect(&s.ws, &other, &ac, 0).await;
    assert_eq!(first.recv().await, [REGISTERED, 0]);
    assert_eq!(second.recv().await, [REGISTERED, 0]);
    let mut left = Authorized::connect(&s.ws, &b, &ab, 1).await;
    let mut right = Authorized::connect(&s.ws, &c, &ac, 1).await;
    assert_eq!(left.recv().await, [REGISTERED, 1]);
    assert_eq!(right.recv().await, [REGISTERED, 1]);
    assert_eq!(first.recv().await, [PRESENCE, 1]);
    assert_eq!(second.recv().await, [PRESENCE, 1]);
    left.send(&[FORWARD, 3, 1]).await;
    right.send(&[FORWARD, 3, 2]).await;
    assert_eq!(second.recv().await, [FORWARD, 3, 2]);
    assert_eq!(first.recv().await, [FORWARD, 3, 1]);
    for _ in 0..3 {
        left.socket.close(None).await.unwrap();
        assert_eq!(first.recv().await, [PRESENCE, 0]);
        second.send(&[FORWARD, 3, 3]).await;
        assert_eq!(right.recv().await, [FORWARD, 3, 3]);
        left = Authorized::connect(&s.ws, &b, &ab, 1).await;
        assert_eq!(left.recv().await, [REGISTERED, 1]);
        assert_eq!(first.recv().await, [PRESENCE, 1]);
    }
    s.stop().await;
}
