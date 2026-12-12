use phemeral_relay::{Config, Relay, serve};
use tokio::net::TcpListener;

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt().with_target(false).init();
    let listener = TcpListener::bind("0.0.0.0:8080").await?;
    let relay = Relay::new(Config::default());
    let shutdown = relay.clone();
    tokio::spawn(async move {
        #[cfg(unix)]
        {
            let mut terminate =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                    .expect("install SIGTERM handler");
            tokio::select! { _ = terminate.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
        }
        #[cfg(not(unix))]
        {
            let _ = tokio::signal::ctrl_c().await;
        }
        tracing::info!("relay shutting down");
        shutdown.shutdown();
    });
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        "relay ready on port 8080; synthetic data only"
    );
    serve(listener, relay).await?;
    tracing::info!("relay stopped");
    Ok(())
}
