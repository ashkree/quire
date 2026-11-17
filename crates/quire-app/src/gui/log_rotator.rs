use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// 5 Megabytes in bytes (ERR-3).
pub const FIVE_MB: u64 = 5 * 1024 * 1024;

/// A size-rotating log file writer (ERR-3).
///
/// When the log file exceeds `max_bytes`, it is rotated to `<filename>.1`
/// (overwriting any previous backup) and a new empty log file is created.
pub struct RotatingLogFile {
    path: PathBuf,
    backup_path: PathBuf,
    max_bytes: u64,
    current_bytes: u64,
    file: Option<File>,
}

impl RotatingLogFile {
    /// Create a new `RotatingLogFile` with the specified path and maximum size in bytes.
    pub fn new(path: impl Into<PathBuf>, max_bytes: u64) -> Self {
        let path = path.into();
        let backup_path = PathBuf::from(format!("{}.1", path.display()));
        Self {
            path,
            backup_path,
            max_bytes,
            current_bytes: 0,
            file: None,
        }
    }

    /// Return the path of the active log file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Return the path of the backup rotated log file.
    pub fn backup_path(&self) -> &Path {
        &self.backup_path
    }

    fn ensure_file_open(&mut self) -> io::Result<&mut File> {
        if self.file.is_none() {
            if let Some(parent) = self.path.parent() {
                fs::create_dir_all(parent)?;
            }

            if self.path.exists() {
                let meta = fs::metadata(&self.path)?;
                if meta.len() >= self.max_bytes {
                    self.rotate()?;
                } else {
                    self.current_bytes = meta.len();
                }
            }

            let file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.path)?;
            self.file = Some(file);
        }
        Ok(self.file.as_mut().expect("file was just set"))
    }

    fn rotate(&mut self) -> io::Result<()> {
        // Drop file handle before rotating/renaming
        self.file = None;

        if self.path.exists() {
            if self.backup_path.exists() {
                let _ = fs::remove_file(&self.backup_path);
            }
            fs::rename(&self.path, &self.backup_path)?;
        }

        self.current_bytes = 0;
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&self.path)?;
        self.file = Some(file);
        Ok(())
    }
}

impl Write for RotatingLogFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.ensure_file_open()?;

        if self.current_bytes + buf.len() as u64 > self.max_bytes && self.current_bytes > 0 {
            self.rotate()?;
        }

        let file = self.ensure_file_open()?;
        let written = file.write(buf)?;
        self.current_bytes += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(file) = &mut self.file {
            file.flush()?;
        }
        Ok(())
    }
}

/// Thread-safe wrapper around `RotatingLogFile` implementing `std::io::Write` and `MakeWriter`.
#[derive(Clone)]
pub struct RotatingLogWriter {
    inner: Arc<Mutex<RotatingLogFile>>,
}

impl RotatingLogWriter {
    pub fn new(path: impl Into<PathBuf>, max_bytes: u64) -> Self {
        Self {
            inner: Arc::new(Mutex::new(RotatingLogFile::new(path, max_bytes))),
        }
    }
}

impl Write for RotatingLogWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.inner
            .lock()
            .map_err(|e| io::Error::other(e.to_string()))?
            .write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner
            .lock()
            .map_err(|e| io::Error::other(e.to_string()))?
            .flush()
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for RotatingLogWriter {
    type Writer = RotatingLogWriter;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// Initialize tracing subscriber for the GUI (ERR-3).
///
/// Logs to stderr AND `<data_dir>/quire.log`, rotated at 5 MB.
/// Log level is configured via the `QUIRE_LOG` environment variable (default `info`).
pub fn init_gui_logging(data_dir: &Path) -> Result<(), anyhow::Error> {
    let log_path = data_dir.join("quire.log");
    let file_rotator = RotatingLogWriter::new(log_path, FIVE_MB);

    let env_filter = tracing_subscriber::EnvFilter::try_from_env("QUIRE_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));

    let stderr_layer = tracing_subscriber::fmt::layer().with_writer(io::stderr);

    let file_layer = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_writer(file_rotator);

    let _ = tracing_subscriber::registry()
        .with(env_filter)
        .with(stderr_layer)
        .with(file_layer)
        .try_init();

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_five_mb_constant() {
        assert_eq!(FIVE_MB, 5 * 1024 * 1024);
        assert_eq!(FIVE_MB, 5_242_880);
    }

    #[test]
    fn test_log_rotation_on_threshold() {
        let dir = tempdir().expect("tempdir");
        let log_file = dir.path().join("test.log");
        let backup_file = dir.path().join("test.log.1");

        // Rotate at 20 bytes
        let mut rotator = RotatingLogFile::new(&log_file, 20);

        // First write: 12 bytes
        rotator.write_all(b"Hello World!").expect("write 1");
        rotator.flush().expect("flush 1");
        assert!(log_file.exists());
        assert!(!backup_file.exists());
        assert_eq!(fs::read(&log_file).expect("read"), b"Hello World!");

        // Second write: 15 bytes. Total would be 27 > 20, so it must rotate!
        rotator.write_all(b"New log segment").expect("write 2");
        rotator.flush().expect("flush 2");

        assert!(backup_file.exists(), "backup file test.log.1 must exist");
        assert_eq!(
            fs::read(&backup_file).expect("read backup"),
            b"Hello World!"
        );
        assert_eq!(
            fs::read(&log_file).expect("read active"),
            b"New log segment"
        );
    }

    #[test]
    fn test_log_rotation_reopen_exceeding_threshold() {
        let dir = tempdir().expect("tempdir");
        let log_file = dir.path().join("test.log");
        let backup_file = dir.path().join("test.log.1");

        // Write 30 bytes to file directly
        fs::write(&log_file, b"Existing data that is quite big!").expect("write");

        // Open with max 20 bytes
        let mut rotator = RotatingLogFile::new(&log_file, 20);
        rotator.write_all(b"Fresh entry").expect("write");
        rotator.flush().expect("flush");

        assert!(backup_file.exists());
        assert_eq!(
            fs::read(&backup_file).expect("read backup"),
            b"Existing data that is quite big!"
        );
        assert_eq!(fs::read(&log_file).expect("read active"), b"Fresh entry");
    }

    #[test]
    fn test_rotating_writer_thread_safe() {
        let dir = tempdir().expect("tempdir");
        let log_file = dir.path().join("quire.log");
        let mut writer = RotatingLogWriter::new(&log_file, 100);

        writer.write_all(b"thread safe test").expect("write");
        writer.flush().expect("flush");

        assert_eq!(fs::read(&log_file).expect("read"), b"thread safe test");
    }
}
