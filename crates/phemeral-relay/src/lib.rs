//! Authenticated relay candidate. See qualification gates in production-protocol.md.
mod mailbox;
use axum::{
    Router,
    extract::{
        ConnectInfo, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use futures_util::StreamExt;
use phemeral_session::mail;
use phemeral_session::{AuthServer, Channel, Descriptor, FORWARD, MAX_PACKET, canonical_origin};
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    net::TcpListener,
    sync::{Semaphore, mpsc, watch},
    time::{interval_at, timeout},
};

pub const REGISTER_LEN: usize = phemeral_session::HELLO_LEN;
pub const REGISTERED: u8 = 0x80;
pub const PRESENCE: u8 = 0x81;
pub const OFFLINE: u8 = 0x82;

/// Fixed limits, not remotely controlled. Shorter timings are used only by tests.
#[derive(Clone)]
pub struct Config {
    pub origin: String,
    pub max_handshakes: usize,
    pub max_connections: usize,
    pub per_ip_connections: usize,
    pub max_ip_buckets: usize,
    pub upgrades_per_minute: usize,
    pub frames_per_second: usize,
    pub queue_size: usize,
    pub registration_timeout: Duration,
    pub unmatched_timeout: Duration,
    pub heartbeat: Duration,
    pub pong_timeout: Duration,
    pub write_timeout: Duration,
    pub shutdown_timeout: Duration,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            origin: "wss://relay.phemeralchat.com".into(),
            max_handshakes: 16,
            max_connections: 256,
            per_ip_connections: 32,
            max_ip_buckets: 1024,
            upgrades_per_minute: 120,
            frames_per_second: 32,
            queue_size: 16,
            registration_timeout: Duration::from_secs(5),
            unmatched_timeout: Duration::from_secs(60),
            heartbeat: Duration::from_secs(15),
            pong_timeout: Duration::from_secs(45),
            write_timeout: Duration::from_secs(2),
            shutdown_timeout: Duration::from_secs(6),
        }
    }
}
struct Bucket {
    active: usize,
    attempts: usize,
    window: Instant,
}
#[derive(Default)]
struct Admission {
    active: usize,
    ips: HashMap<IpAddr, Bucket>,
}
#[derive(Clone)]
struct Peer {
    outgoing: mpsc::Sender<Vec<u8>>,
    cancel: watch::Sender<bool>,
}
#[derive(Default)]
struct Routes(HashMap<[u8; 32], [Option<Peer>; 2]>);
struct Inner {
    mailbox: Option<mailbox::Mailbox>,
    config: Config,
    handshakes: Semaphore,
    ready: AtomicBool,
    shutdown: watch::Sender<bool>,
    drained: tokio::sync::Notify,
    admission: Mutex<Admission>,
    routes: Mutex<Routes>,
    rejected_upgrades: AtomicU64,
    rejected_registrations: AtomicU64,
    rejected_frames: AtomicU64,
}
/// Aggregate operational counters only: no route IDs, peer IPs or payloads.
#[derive(Debug)]
pub struct Stats {
    pub active_connections: usize,
    pub active_routes: usize,
    pub rejected_upgrades: u64,
    pub rejected_registrations: u64,
    pub rejected_frames: u64,
}
#[derive(Clone)]
pub struct Relay(Arc<Inner>);
impl Relay {
    pub fn new(config: Config) -> Self {
        assert!(config.queue_size > 0 && config.max_connections > 0 && config.max_handshakes > 0);
        assert!(canonical_origin(&config.origin).is_ok());
        assert!(!config.heartbeat.is_zero() && config.pong_timeout > config.heartbeat);
        Self(Arc::new(Inner {
            mailbox: None,
            handshakes: Semaphore::new(config.max_handshakes),
            config,
            ready: AtomicBool::new(true),
            shutdown: watch::channel(false).0,
            drained: tokio::sync::Notify::new(),
            admission: Mutex::new(Admission::default()),
            routes: Mutex::new(Routes::default()),
            rejected_upgrades: AtomicU64::new(0),
            rejected_registrations: AtomicU64::new(0),
            rejected_frames: AtomicU64::new(0),
        }))
    }
    pub async fn with_mailbox(
        config: Config,
        path: std::path::PathBuf,
    ) -> tokio_rusqlite::Result<Self> {
        let mut relay = Self::new(config);
        Arc::get_mut(&mut relay.0).unwrap().mailbox = Some(mailbox::Mailbox::open(path).await?);
        let weak = Arc::downgrade(&relay.0);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(30)).await;
                let Some(inner) = weak.upgrade() else { break };
                if !inner.ready.load(Ordering::Relaxed) {
                    break;
                }
                if inner.mailbox.as_ref().unwrap().purge().await.is_err() {
                    tracing::error!("mail expiry unavailable");
                }
            }
        });
        Ok(relay)
    }
    pub fn stats(&self) -> Stats {
        let active_connections = self.0.admission.lock().unwrap().active;
        let active_routes = self.0.routes.lock().unwrap().0.len();
        Stats {
            active_connections,
            active_routes,
            rejected_upgrades: self.0.rejected_upgrades.load(Ordering::Relaxed),
            rejected_registrations: self.0.rejected_registrations.load(Ordering::Relaxed),
            rejected_frames: self.0.rejected_frames.load(Ordering::Relaxed),
        }
    }
    pub fn is_ready(&self) -> bool {
        self.0.ready.load(Ordering::Acquire)
    }
    pub fn shutdown(&self) {
        self.0.ready.store(false, Ordering::Release);
        self.0.shutdown.send_replace(true);
    }
    async fn wait_for_connections(&self) {
        loop {
            let notified = self.0.drained.notified();
            if self.0.admission.lock().unwrap().active == 0 {
                return;
            }
            notified.await;
        }
    }
    pub fn router(&self) -> Router {
        Router::new()
            .route("/up", get(up))
            .route("/v0/ws", get(upgrade))
            .with_state(self.clone())
    }
    fn admit(&self, ip: IpAddr) -> Result<Lease, StatusCode> {
        if !self.is_ready() {
            return Err(StatusCode::SERVICE_UNAVAILABLE);
        }
        let c = &self.0.config;
        let mut a = self.0.admission.lock().unwrap();
        let now = Instant::now();
        a.ips
            .retain(|_, b| b.active > 0 || now.duration_since(b.window) < Duration::from_secs(60));
        if a.active >= c.max_connections
            || (!a.ips.contains_key(&ip) && a.ips.len() >= c.max_ip_buckets)
        {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        let b = a.ips.entry(ip).or_insert(Bucket {
            active: 0,
            attempts: 0,
            window: now,
        });
        if now.duration_since(b.window) >= Duration::from_secs(60) {
            b.window = now;
            b.attempts = 0;
        }
        if b.active >= c.per_ip_connections || b.attempts >= c.upgrades_per_minute {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        b.attempts += 1;
        b.active += 1;
        a.active += 1;
        Ok(Lease {
            relay: self.clone(),
            ip,
        })
    }
    // Only called after a complete proof-of-possession handshake.
    fn register(
        &self,
        descriptor: &Descriptor,
        role: usize,
        peer: Peer,
    ) -> Result<Registration, ()> {
        if !self.is_ready() || !descriptor.valid() || role > 1 {
            return Err(());
        }
        let id = descriptor.route();
        let mut routes = self.0.routes.lock().unwrap();
        let pair = routes.0.entry(id).or_default();
        if pair[role].is_some() {
            return Err(());
        }
        if let Some(other) = &pair[1 - role]
            && other.outgoing.try_send(vec![PRESENCE, 1]).is_err()
        {
            other.cancel.send_replace(true);
            return Err(());
        }
        let online = pair[1 - role].is_some();
        // The new queue is empty; registration always precedes its first presence/data event.
        peer.outgoing
            .try_send(vec![REGISTERED, u8::from(online)])
            .map_err(|_| ())?;
        pair[role] = Some(peer);
        Ok(Registration {
            relay: self.clone(),
            id,
            role,
        })
    }
}
struct Lease {
    relay: Relay,
    ip: IpAddr,
}
impl Drop for Lease {
    fn drop(&mut self) {
        let mut a = self.relay.0.admission.lock().unwrap();
        a.active -= 1;
        a.ips.get_mut(&self.ip).unwrap().active -= 1;
        if a.active == 0 {
            self.relay.0.drained.notify_one();
        }
    }
}
struct Registration {
    relay: Relay,
    id: [u8; 32],
    role: usize,
}
impl Registration {
    async fn mail(&self, plain: Vec<u8>) -> Result<Vec<u8>, ()> {
        let db = self.relay.0.mailbox.as_ref().ok_or(())?;
        let response = db.handle(self.id, self.role as u8, plain).await?;
        if response[0] == mail::STORED {
            let routes = self.relay.0.routes.lock().unwrap();
            if let Some(other) = routes
                .0
                .get(&self.id)
                .and_then(|p| p[1 - self.role].as_ref())
                && other.outgoing.try_send(vec![mail::CHANGED]).is_err()
            {
                other.cancel.send_replace(true);
            }
        }
        Ok(response)
    }

    fn forward(&self, bytes: Vec<u8>) -> Result<(), ()> {
        if !(3..=513).contains(&bytes.len()) || bytes[0] != FORWARD || !matches!(bytes[1], 1..=3) {
            return Err(());
        }
        let routes = self.relay.0.routes.lock().unwrap();
        let pair = routes.0.get(&self.id).ok_or(())?;
        let own = pair[self.role].as_ref().ok_or(())?;
        let Some(other) = &pair[1 - self.role] else {
            return own.outgoing.try_send(vec![OFFLINE]).map_err(|_| ());
        };
        if other.outgoing.try_send(bytes).is_err() {
            other.cancel.send_replace(true);
            return Err(());
        }
        Ok(())
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        let mut routes = self.relay.0.routes.lock().unwrap();
        if let Some(pair) = routes.0.get_mut(&self.id) {
            pair[self.role] = None;
            if let Some(other) = &pair[1 - self.role] {
                if other.outgoing.try_send(vec![PRESENCE, 0]).is_err() {
                    other.cancel.send_replace(true);
                }
            } else {
                routes.0.remove(&self.id);
            }
        }
    }
}
async fn up(State(relay): State<Relay>) -> Response {
    if relay.is_ready() {
        "ok".into_response()
    } else {
        StatusCode::SERVICE_UNAVAILABLE.into_response()
    }
}
async fn upgrade(
    State(relay): State<Relay>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    ws: WebSocketUpgrade,
) -> Response {
    let lease = match relay.admit(addr.ip()) {
        Ok(l) => l,
        Err(s) => {
            relay.0.rejected_upgrades.fetch_add(1, Ordering::Relaxed);
            return s.into_response();
        }
    };
    ws.max_message_size(MAX_PACKET)
        .max_frame_size(MAX_PACKET)
        .read_buffer_size(512)
        .write_buffer_size(0)
        .max_write_buffer_size(2048)
        .on_upgrade(move |socket| connection(relay, socket, lease))
        .into_response()
}
async fn send(socket: &mut WebSocket, message: Message, limit: Duration) -> bool {
    matches!(timeout(limit, socket.send(message)).await, Ok(Ok(())))
}
async fn authenticate(
    socket: &mut WebSocket,
    config: &Config,
) -> Option<(Descriptor, u8, Channel)> {
    let Message::Binary(hello) = socket.next().await?.ok()? else {
        return None;
    };
    let (server, response) = AuthServer::begin(&hello, &config.origin).ok()?;
    if !send(
        socket,
        Message::Binary(response.into()),
        config.write_timeout,
    )
    .await
    {
        return None;
    }
    let Message::Binary(proof) = socket.next().await?.ok()? else {
        return None;
    };
    server.finish(&proof).ok()
}
async fn connection(relay: Relay, mut socket: WebSocket, _lease: Lease) {
    let config = &relay.0.config;
    let mut shutdown = relay.0.shutdown.subscribe();
    if *shutdown.borrow() {
        return;
    }
    let Ok(permit) = relay.0.handshakes.try_acquire() else {
        return;
    };
    let authenticated = tokio::select! {
        biased;
        _ = shutdown.changed() => return,
        value = timeout(config.registration_timeout, authenticate(&mut socket, config)) => value.ok().flatten(),
    };
    drop(permit);
    let Some((descriptor, role, mut channel)) = authenticated else {
        relay
            .0
            .rejected_registrations
            .fetch_add(1, Ordering::Relaxed);
        let _ = send(&mut socket, Message::Close(None), config.write_timeout).await;
        return;
    };
    let (tx, mut rx) = mpsc::channel(config.queue_size);
    let (cancel, mut cancelled) = watch::channel(false);
    let peer = Peer {
        outgoing: tx,
        cancel,
    };
    let Some(registration) = relay.register(&descriptor, role as usize, peer).ok() else {
        relay
            .0
            .rejected_registrations
            .fetch_add(1, Ordering::Relaxed);
        let _ = send(&mut socket, Message::Close(None), config.write_timeout).await;
        return;
    };
    let mut heartbeat = interval_at(
        tokio::time::Instant::now() + config.heartbeat,
        config.heartbeat,
    );
    heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_pong = Instant::now();
    let mut waiting_since = Some(Instant::now());
    let mut window = Instant::now();
    let mut frames = 0usize;
    loop {
        tokio::select! {
            biased;
            _ = shutdown.changed() => break,
            _ = cancelled.changed() => break,
            _ = async {
                if let Some(since) = waiting_since {
                    tokio::time::sleep_until((since + config.unmatched_timeout).into()).await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => break,
            _ = heartbeat.tick() => {
                if last_pong.elapsed() >= config.pong_timeout || !send(&mut socket, Message::Ping(vec![0].into()), config.write_timeout).await { break; }
            }
            message = rx.recv() => {
                let Some(bytes) = message else { break; };
                if bytes.len() == 2 && matches!(bytes[0], REGISTERED | PRESENCE) {
                    waiting_since = if bytes[1] == 0 { Some(Instant::now()) } else { None };
                }
                let Ok(packet) = channel.seal(&bytes) else { break; };
                if !send(&mut socket, Message::Binary(packet.into()), config.write_timeout).await { break; }
            }
            message = socket.next() => {
                if window.elapsed() >= Duration::from_secs(1) { window = Instant::now(); frames = 0; }
                frames += 1;
                if frames > config.frames_per_second {
                    relay.0.rejected_frames.fetch_add(1, Ordering::Relaxed);
                    break;
                }
                match message {
                    Some(Ok(Message::Binary(bytes))) => {
                        let Ok(plain) = channel.open(&bytes) else { break; };
                        if plain.first() != Some(&FORWARD) {
                            let Ok(response) = registration.mail(plain).await else { break; };
                            let Ok(packet) = channel.seal(&response) else { break; };
                            if !send(&mut socket, Message::Binary(packet.into()), config.write_timeout).await { break; }
                        } else if registration.forward(plain).is_err() {
                            relay.0.rejected_frames.fetch_add(1, Ordering::Relaxed);
                            break;
                        }
                    },
                    Some(Ok(Message::Pong(bytes))) if bytes.as_ref() == [0] => { last_pong = Instant::now(); },
                    Some(Ok(Message::Ping(_))) => {}, // tungstenite automatically queues the bounded pong.
                    _ => break,
                }
            }
        }
    }
    // Unregister before close I/O so no traffic enters a draining connection.
    drop(registration);
    let _ = send(&mut socket, Message::Close(None), config.write_timeout).await;
}
/// Serve until shutdown, allowing a brief readiness withdrawal before stopping HTTP accepts.
pub async fn serve(listener: TcpListener, relay: Relay) -> std::io::Result<()> {
    let mut signal = relay.0.shutdown.subscribe();
    let mut deadline_signal = relay.0.shutdown.subscribe();
    let grace = relay.0.config.shutdown_timeout;
    let server = axum::serve(
        listener,
        relay
            .router()
            .into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        if !*signal.borrow_and_update() {
            let _ = signal.changed().await;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    });
    let server = std::future::IntoFuture::into_future(server);
    tokio::pin!(server);
    tokio::select! {
        biased;
        _ = async { if !*deadline_signal.borrow_and_update() { let _ = deadline_signal.changed().await; } } => {
            timeout(grace, async {
                (&mut server).await?;
                relay.wait_for_connections().await;
                Ok(())
            }).await.map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "shutdown deadline"))?
        }
        result = &mut server => {
            relay.shutdown();
            result
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn peer(size: usize) -> (Peer, mpsc::Receiver<Vec<u8>>) {
        let (outgoing, rx) = mpsc::channel(size);
        (
            Peer {
                outgoing,
                cancel: watch::channel(false).0,
            },
            rx,
        )
    }
    fn descriptor() -> Descriptor {
        use phemeral_session::{LocalKeys, random};
        Descriptor {
            nonce: random().unwrap(),
            epoch: 1,
            keys: [
                LocalKeys::generate().unwrap().relay_public(),
                LocalKeys::generate().unwrap().relay_public(),
            ],
        }
    }
    #[test]
    fn bounded_queue_cancels_slow_peer_and_cleanup_is_complete() {
        let r = Relay::new(Config::default());
        let d = descriptor();
        let (p0, mut rx0) = peer(2);
        let a = r.register(&d, 0, p0).unwrap();
        rx0.try_recv().unwrap();
        let (p1, _rx1) = peer(1);
        let cancelled = p1.cancel.subscribe();
        let b = r.register(&d, 1, p1).unwrap();
        let w = vec![FORWARD, 3, 0];
        assert!(a.forward(w).is_err()); // B's single slot contains REGISTERED.
        assert!(*cancelled.borrow());
        drop(a);
        drop(b);
        assert!(r.0.routes.lock().unwrap().0.is_empty());
    }
    #[test]
    fn admission_limits_and_release() {
        let r = Relay::new(Config {
            max_connections: 2,
            per_ip_connections: 1,
            max_ip_buckets: 2,
            upgrades_per_minute: 1,
            ..Config::default()
        });
        let a = r.admit("127.0.0.1".parse().unwrap()).unwrap();
        assert!(r.admit("127.0.0.1".parse().unwrap()).is_err());
        let b = r.admit("127.0.0.2".parse().unwrap()).unwrap();
        assert!(r.admit("127.0.0.3".parse().unwrap()).is_err());
        drop(a);
        drop(b);
        assert!(r.admit("127.0.0.1".parse().unwrap()).is_err()); // Rate limit persists after disconnect.
        assert!(r.admit("127.0.0.3".parse().unwrap()).is_err()); // Bounded bucket map.
        r.shutdown();
        assert!(!r.is_ready());
    }
}
