use crate::config::Log;
use tracing_subscriber::EnvFilter;

/// The level is set by `RUST_LOG`, `info` by default.
pub fn init(format: Log) {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn"));
    let colours = std::io::IsTerminal::is_terminal(&std::io::stderr());
    let b = tracing_subscriber::fmt().with_env_filter(filter).with_ansi(colours).with_writer(std::io::stderr);
    // A repeated call in tests is not an error.
    let _ = match format {
        Log::Text => b.try_init(),
        Log::Json => b.json().try_init(),
    };
}
