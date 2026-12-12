use futures_util::{SinkExt, StreamExt};
use phemeral_protocol::{Header, Id, WIRE};
use phemeral_relay::{Config, OFFLINE, PRESENCE, REGISTERED, Relay, serve};
use sha2::{Digest, Sha256};
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};
use tokio::{
    net::{TcpListener, TcpStream},
    task::JoinHandle,
    time::timeout,
};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
struct Server {
    relay: Relay,
    task: JoinHandle<std::io::Result<()>>,
    http: String,
    ws: String,
}
impl Server {
    async fn start(config: Config) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let relay = Relay::new(config);
        let state = relay.clone();
        let task = tokio::spawn(serve(listener, state));
        Self {
            relay,
            task,
            http: format!("http://{address}"),
            ws: format!("ws://{address}/v0/ws"),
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
fn id() -> Id {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let mut id = [0; 16];
    id[..8].copy_from_slice(&NEXT.fetch_add(1, Ordering::Relaxed).to_be_bytes());
    id[8..12].copy_from_slice(&std::process::id().to_be_bytes());
    id
}
fn registration(id: Id, role: u8, token: u8, expected: u8) -> Vec<u8> {
    let mut bytes = b"PHR0".to_vec();
    bytes.extend(id);
    bytes.push(role);
    bytes.extend([token; 32]);
    bytes.extend(Sha256::digest([expected; 32]));
    bytes
}
async fn recv(socket: &mut Socket) -> Vec<u8> {
    loop {
        match timeout(Duration::from_secs(3), socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap()
        {
            Message::Binary(b) => return b.to_vec(),
            Message::Ping(_) => socket.flush().await.unwrap(),
            other => panic!("unexpected event: {other:?}"),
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
async fn connect(url: &str, route: Id, role: u8) -> Socket {
    let mut socket = connect_async(url).await.unwrap().0;
    socket
        .send(Message::Binary(
            registration(route, role, role + 2, 3 - role).into(),
        ))
        .await
        .unwrap();
    socket
}
fn wire(route: Id, role: u8) -> Vec<u8> {
    let mut bytes = Header {
        id: route,
        generation: 1,
        to_alice: role == 1,
        index: 0,
    }
    .encode();
    bytes.resize(WIRE, 0);
    bytes
}

#[tokio::test]
async fn offline_crossed_sends_disconnect_reconnect_and_no_takeover() {
    let server = Server::start(Config::default()).await;
    let route = id();
    let mut a = connect(&server.ws, route, 0).await;
    assert_eq!(recv(&mut a).await, [REGISTERED, 0]);
    a.send(Message::Binary(wire(route, 0).into()))
        .await
        .unwrap();
    assert_eq!(recv(&mut a).await, [OFFLINE]);
    let mut b = connect(&server.ws, route, 1).await;
    assert_eq!(recv(&mut b).await, [REGISTERED, 1]);
    assert_eq!(recv(&mut a).await, [PRESENCE, 1]);
    let mut duplicate = connect(&server.ws, route, 0).await;
    closed(&mut duplicate).await;
    a.send(Message::Binary(wire(route, 0).into()))
        .await
        .unwrap();
    b.send(Message::Binary(wire(route, 1).into()))
        .await
        .unwrap();
    assert_eq!(recv(&mut a).await, wire(route, 1));
    assert_eq!(recv(&mut b).await, wire(route, 0));
    b.close(None).await.unwrap();
    assert_eq!(recv(&mut a).await, [PRESENCE, 0]);
    for (own, expected) in [(9, 2), (3, 9)] {
        let mut attacker = connect_async(&server.ws).await.unwrap().0;
        attacker
            .send(Message::Binary(
                registration(route, 1, own, expected).into(),
            ))
            .await
            .unwrap();
        closed(&mut attacker).await;
    }
    let mut b = connect(&server.ws, route, 1).await;
    assert_eq!(recv(&mut b).await, [REGISTERED, 1]);
    assert_eq!(recv(&mut a).await, [PRESENCE, 1]);
    server.stop().await;
    closed(&mut a).await;
    closed(&mut b).await;
}

#[tokio::test]
async fn malformed_wrong_direction_route_and_oversized_input() {
    let server = Server::start(Config::default()).await;
    for malformed in [
        vec![],
        vec![0; 85],
        registration(id(), 2, 2, 3),
        vec![0; WIRE + 1],
    ] {
        let mut s = connect_async(&server.ws).await.unwrap().0;
        s.send(Message::Binary(malformed.into())).await.unwrap();
        closed(&mut s).await;
    }
    let mut text = connect_async(&server.ws).await.unwrap().0;
    text.send(Message::Text("unsupported".into()))
        .await
        .unwrap();
    closed(&mut text).await;
    for invalid in [
        vec![0; WIRE - 1],
        wire(id(), 0),
        wire([8; 16], 1),
        vec![0; WIRE + 1],
    ] {
        let mut a = connect(&server.ws, [8; 16], 0).await;
        assert_eq!(recv(&mut a).await, [REGISTERED, 0]);
        a.send(Message::Binary(invalid.into())).await.unwrap();
        closed(&mut a).await;
    }
    server.stop().await;
}

#[tokio::test]
async fn registration_timeout_heartbeat_expiry_rate_and_connection_caps() {
    let config = Config {
        registration_timeout: Duration::from_millis(80),
        heartbeat: Duration::from_millis(50),
        pong_timeout: Duration::from_millis(150),
        frames_per_second: 2,
        max_connections: 2,
        ..Config::default()
    };
    let server = Server::start(config).await;
    let mut unregistered = connect_async(&server.ws).await.unwrap().0;
    closed(&mut unregistered).await;
    let mut silent = connect(&server.ws, id(), 0).await;
    recv(&mut silent).await;
    // Do not read: tungstenite cannot automatically answer pings without being polled.
    tokio::time::sleep(Duration::from_millis(250)).await;
    closed(&mut silent).await;
    let route = id();
    let mut a = connect(&server.ws, route, 0).await;
    recv(&mut a).await;
    let mut b = connect(&server.ws, route, 1).await;
    recv(&mut b).await;
    recv(&mut a).await;
    let error = connect_async(&server.ws).await.unwrap_err();
    assert!(
        matches!(error,tokio_tungstenite::tungstenite::Error::Http(response) if response.status()==429)
    );
    for _ in 0..3 {
        a.send(Message::Binary(wire(route, 0).into()))
            .await
            .unwrap();
    }
    closed(&mut a).await;
    server.stop().await;
}

#[tokio::test]
async fn health_readiness_withdrawal_and_shutdown_deadline() {
    let server = Server::start(Config::default()).await;
    let client = reqwest::Client::new();
    assert_eq!(
        client
            .get(format!("{}/up", server.http))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        client
            .get(format!("{}/unknown", server.http))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    let mut a = connect(&server.ws, id(), 0).await;
    recv(&mut a).await;
    server.relay.shutdown();
    assert_eq!(
        client
            .get(format!("{}/up", server.http))
            .send()
            .await
            .unwrap()
            .status(),
        503
    );
    closed(&mut a).await;
    server.stop().await;
}

async fn core_exchange(url: &str) {
    use phemeral_core::{Conversation, Error, Progress};
    let dir = tempfile::tempdir().unwrap();
    let mut alice = Conversation::create(dir.path().join("alice")).unwrap();
    let mut bob = Conversation::create(dir.path().join("bob")).unwrap();
    let mut reply = None;
    for frame in alice.start(2, 1).unwrap() {
        if let Progress::Confirm(r) = bob.scan(&frame).unwrap() {
            reply = Some(r);
        }
    }
    bob.finish(&alice.confirm(&reply.unwrap()).unwrap())
        .unwrap();
    let route = alice.status().unwrap().id;
    let mut a = connect(url, route, 0).await;
    assert_eq!(recv(&mut a).await, [REGISTERED, 0]);
    let mut b = connect(url, route, 1).await;
    assert_eq!(recv(&mut b).await, [REGISTERED, 1]);
    assert_eq!(recv(&mut a).await, [PRESENCE, 1]);
    let first = alice.prepare("synthetic hello").unwrap();
    let mut altered = first.clone();
    altered[40] ^= 1;
    a.send(Message::Binary(altered.into())).await.unwrap();
    assert_eq!(bob.open(&recv(&mut b).await), Err(Error::Rejected));
    a.send(Message::Binary(first.clone().into())).await.unwrap();
    assert_eq!(bob.open(&recv(&mut b).await).unwrap(), "synthetic hello");
    a.send(Message::Binary(first.into())).await.unwrap();
    assert_eq!(bob.open(&recv(&mut b).await), Err(Error::Rejected));
    b.send(Message::Binary(bob.prepare("reply").unwrap().into()))
        .await
        .unwrap();
    assert_eq!(alice.open(&recv(&mut a).await).unwrap(), "reply");
    b.close(None).await.unwrap();
    assert_eq!(recv(&mut a).await, [PRESENCE, 0]);
    a.send(Message::Binary(alice.prepare("lost").unwrap().into()))
        .await
        .unwrap();
    assert_eq!(recv(&mut a).await, [OFFLINE]);
    assert_eq!(alice.status().unwrap().remaining, 0);
    a.close(None).await.unwrap();
}

/// Same test is reused against the exact Docker image by CI.
#[tokio::test]
async fn image_contract() {
    if let Ok(base) = std::env::var("RELAY_TEST_HTTP") {
        assert!(
            base.starts_with("http://127.0.0.1:"),
            "tests must stay isolated"
        );
        let client = reqwest::Client::new();
        assert_eq!(
            client
                .get(format!("{base}/up"))
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
        assert_eq!(
            client
                .get(format!("{base}/unknown"))
                .send()
                .await
                .unwrap()
                .status(),
            404
        );
        core_exchange(&format!("{}/v0/ws", base.replacen("http:", "ws:", 1))).await;
    } else {
        let server = Server::start(Config::default()).await;
        core_exchange(&server.ws).await;
        server.stop().await;
    }
}

/// CI starts this separately, waits for the marker, then sends SIGTERM to the container.
#[tokio::test]
#[ignore = "requires CI-controlled container SIGTERM"]
async fn image_sigterm() {
    let base = std::env::var("RELAY_TEST_HTTP").unwrap();
    assert!(base.starts_with("http://127.0.0.1:"));
    let mut socket = connect(
        &format!("{}/v0/ws", base.replacen("http:", "ws:", 1)),
        id(),
        0,
    )
    .await;
    assert_eq!(recv(&mut socket).await, [REGISTERED, 0]);
    std::fs::write(std::env::var("RELAY_SHUTDOWN_MARKER").unwrap(), b"ready").unwrap();
    timeout(Duration::from_secs(3), async {
        loop {
            match socket.next().await {
                Some(Ok(Message::Close(_))) => break,
                Some(Ok(Message::Ping(_))) => socket.flush().await.unwrap(),
                other => panic!("SIGTERM must deliver a WebSocket close frame: {other:?}"),
            }
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
#[ignore = "bounded synthetic image resource observation"]
async fn image_load() {
    let base = std::env::var("RELAY_TEST_HTTP").unwrap();
    assert!(base.starts_with("http://127.0.0.1:"));
    let url = format!("{}/v0/ws", base.replacen("http:", "ws:", 1));
    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..4 {
        let url = url.clone();
        tasks.spawn(async move {
            let route = id();
            let mut a = connect(&url, route, 0).await;
            recv(&mut a).await;
            let mut b = connect(&url, route, 1).await;
            recv(&mut b).await;
            recv(&mut a).await;
            for _ in 0..30 {
                a.send(Message::Binary(wire(route, 0).into()))
                    .await
                    .unwrap();
                assert_eq!(recv(&mut b).await, wire(route, 0));
                b.send(Message::Binary(wire(route, 1).into()))
                    .await
                    .unwrap();
                assert_eq!(recv(&mut a).await, wire(route, 1));
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
            a.close(None).await.unwrap();
            b.close(None).await.unwrap();
        });
    }
    while let Some(result) = tasks.join_next().await {
        result.unwrap();
    }
}

#[tokio::test]
async fn unmatched_registration_expires_even_with_heartbeats() {
    let server = Server::start(Config {
        unmatched_timeout: Duration::from_millis(180),
        heartbeat: Duration::from_millis(30),
        pong_timeout: Duration::from_millis(120),
        ..Config::default()
    })
    .await;
    let route = id();
    let mut a = connect(&server.ws, route, 0).await;
    assert_eq!(recv(&mut a).await, [REGISTERED, 0]);
    closed(&mut a).await; // Reads/flushes pongs; unmatched expiry still closes it.
    let mut replacement = connect(&server.ws, route, 0).await;
    assert_eq!(recv(&mut replacement).await, [REGISTERED, 0]);
    server.stop().await;
}
