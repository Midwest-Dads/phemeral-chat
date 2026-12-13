use phemeral_relay::{Config, Relay, serve};
use tokio::net::TcpListener;

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt().with_target(false).init();
    // Install termination handling before the listener can advertise readiness.
    #[cfg(unix)]
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let listener = TcpListener::bind("0.0.0.0:8080").await?;
    let mut config = Config::default();
    if let Ok(origin) = std::env::var("PHEMERAL_RELAY_ORIGIN") {
        config.origin = phemeral_session::canonical_origin(&origin)
            .map_err(|_| "Invalid relay origin configuration")?;
    }
    let relay = match std::env::var_os("PHEMERAL_MAILBOX_DB") {
        Some(path) if std::path::Path::new(&path).is_absolute() => {
            Relay::with_mailbox(config, path.into()).await?
        }
        Some(_) => return Err("Mailbox needs an absolute path".into()),
        None => Relay::new(config),
    };
    let shutdown = relay.clone();
    tokio::spawn(async move {
        #[cfg(unix)]
        {
            tokio::select! { _ = terminate.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
        }
        #[cfg(not(unix))]
        {
            let _ = tokio::signal::ctrl_c().await;
        }
        tracing::info!("relay shutting down");
        shutdown.shutdown();
    });
    let metrics = relay.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
        tick.tick().await; // The first tick is immediate; report only once per minute.
        loop {
            tick.tick().await;
            if !metrics.is_ready() {
                break;
            }
            tracing::info!(stats = ?metrics.stats(), "relay aggregate counters");
        }
    });
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        "relay ready on port 8080; qualification candidate, not independently reviewed"
    );
    serve(listener, relay.clone()).await?;
    tracing::info!(stats = ?relay.stats(), "relay stopped");
    Ok(())
}
