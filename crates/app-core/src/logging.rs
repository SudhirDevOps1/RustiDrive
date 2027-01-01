//! Logging initialisation. Every line written to disk is scrubbed by [`crate::redact`].
//!
//! Verbose levels are enabled with `RUST_LOG` (for example `RUST_LOG=rustidrive=debug`).

use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};

use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// A `MakeWriter` that redacts secrets and appends to a daily file, mirroring to stderr.
pub struct RedactingWriter {
    file: Arc<Mutex<std::fs::File>>,
}

impl RedactingWriter {
    pub fn new(log_dir: &Path) -> std::io::Result<Self> {
        let name = chrono::Local::now().format("rustidrive-%Y-%m-%d.log").to_string();
        let path = log_dir.join(name);
        let file = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(Self { file: Arc::new(Mutex::new(file)) })
    }
}

impl Write for RedactingWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let line = crate::redact::redact(&String::from_utf8_lossy(buf));
        let mut f = self.file.lock().expect("log mutex poisoned");
        f.write_all(line.as_bytes())?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.file.lock().expect("log mutex poisoned").flush()
    }
}

impl<'a> MakeWriter<'a> for RedactingWriter {
    type Writer = RedactingWriter;
    fn make_writer(&'a self) -> Self::Writer {
        RedactingWriter { file: Arc::clone(&self.file) }
    }
}

/// Initialises tracing exactly once. Safe to call repeatedly (later calls are no-ops).
pub fn init(log_dir: &Path) -> Result<(), crate::error::RustDriveError> {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let filter = tracing_subscriber::EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,rustidrive=info,hyper=warn,grammers=warn"));
        let file_layer = match RedactingWriter::new(log_dir) {
            Ok(w) => Some(tracing_subscriber::fmt::layer().with_writer(w).with_ansi(false).with_target(true)),
            Err(_) => None,
        };
        let registry = tracing_subscriber::registry().with(filter).with(file_layer);
        let _ = registry.with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr).with_ansi(true)).try_init();
    });
    Ok(())
}
