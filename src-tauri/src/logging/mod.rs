use std::path::PathBuf;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::{fmt, layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

use crate::error::{X0uError, X0uResult};

/// Holds the non-blocking log writer guard for the lifetime of the application.
pub struct LoggingGuard {
    _file_guard: WorkerGuard,
}

/// Initializes structured logging with `tracing` to both stdout and a rotating daily log file.
pub fn init_logging(log_dir: &PathBuf) -> X0uResult<LoggingGuard> {
    std::fs::create_dir_all(log_dir)
        .map_err(|e| X0uError::Logging(format!("failed to create log dir: {e}")))?;

    let file_appender = tracing_appender::rolling::daily(log_dir, "x0u.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,x0u_launcher_lib=debug"));

    tracing_subscriber::registry()
        .with(filter)
        .with(fmt::layer().with_target(true))
        .with(fmt::layer().with_ansi(false).with_writer(non_blocking))
        .try_init()
        .map_err(|e| X0uError::Logging(format!("failed to initialize subscriber: {e}")))?;

    Ok(LoggingGuard { _file_guard: guard })
}
