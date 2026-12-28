//! forum.kmerhosting.com. docs/ARCHITECTURE.md describes the parts and docs/CONTRACTS.md what
//! each one promises to the others.

pub mod app;
pub mod auth;
pub mod community;
pub mod config;
pub mod content;
pub mod context;
pub mod db;
pub mod error;
pub mod import;
pub mod ip;
pub mod locale;
pub mod messages;
pub mod moderation;
pub mod page;
pub mod safety;
pub mod search;

use app::AppState;
use config::Config;
use error::Error;

pub async fn run(arguments: &[String]) -> Result<(), Error> {
    match arguments.first().map(String::as_str) {
        None => serve().await,
        Some("import-sqlite") => import::run(&arguments[1..]).await,
        Some("--version") => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some(other) => Err(Error::Config(format!("unknown command: {other}"))),
    }
}

async fn serve() -> Result<(), Error> {
    let config = Config::from_env()?;
    let addr = config.addr;
    let state = AppState::new(config)?;
    auth::spawn(&state);
    content::spawn(&state);
    community::spawn(&state);
    moderation::spawn(&state);
    search::spawn(&state);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(%addr, "forum.kmerhosting.com listening");
    axum::serve(listener, app::router(state))
        .with_graceful_shutdown(shutdown())
        .await?;
    Ok(())
}

async fn shutdown() {
    let interrupt = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    let terminate = async {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            signal.recv().await;
        }
    };
    tokio::select! {
        () = interrupt => {},
        () = terminate => {},
    }
}
