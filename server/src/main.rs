use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            // Postgres notices (a search made only of common words, for one) are not worth a line.
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,sqlx::postgres::notice=warn")),
        )
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stdout()))
        .init();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if let Err(error) = forum::run(&arguments).await {
        tracing::error!(%error, "the forum stopped");
        std::process::exit(1);
    }
}
