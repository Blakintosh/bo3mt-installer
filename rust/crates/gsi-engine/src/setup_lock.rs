//! `%LOCALAPPDATA%\BO3ModTools\setup.lock`: the one writer lock between every program that applies a plan through this
//! engine. Blackbird's module manager (`bb-modules`, `Manager::lock`) holds it with the same open and the same
//! exclusive `File::try_lock` while it installs or removes a module, and BO3 Mod Tools Setup holds it while it runs a
//! job. Both share one journal (`gscode\setup\journal.json`), so only one may write at a time; and since every engine
//! read starts by recovering that journal, a reader takes the lock too and waits for a writer to finish.
//!
//! The engine itself never takes the lock: a caller that already holds it (Blackbird) would otherwise lock itself out.

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

/// The folder under `%LOCALAPPDATA%` that BO3 Mod Tools programs share.
pub const SHARED_DIR: &str = "BO3ModTools";
pub const LOCK_FILE: &str = "setup.lock";

/// `<local>\BO3ModTools\setup.lock`.
pub fn lock_path(local_app_data: &Path) -> PathBuf {
    local_app_data.join(SHARED_DIR).join(LOCK_FILE)
}

/// Held until dropped; the OS releases it if the process dies.
#[derive(Debug)]
pub struct SetupLock {
    _file: File,
    path: PathBuf,
}

impl SetupLock {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[derive(Debug)]
pub enum LockError {
    /// Another program (Blackbird, or another setup) holds the lock: it's installing or removing something.
    Busy,
    Io(std::io::Error),
}

impl std::fmt::Display for LockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Busy => f.write_str(
                "Blackbird or another setup is installing or removing something. Wait for it to finish, then try again",
            ),
            Self::Io(e) => write!(f, "couldn't open the setup lock: {e}"),
        }
    }
}

impl std::error::Error for LockError {}

fn open(local_app_data: &Path) -> Result<(File, PathBuf), LockError> {
    let path = lock_path(local_app_data);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(LockError::Io)?;
    }
    // As Blackbird opens it: created if missing, never truncated.
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(&path).map_err(LockError::Io)?;
    Ok((file, path))
}

/// Takes the lock now, or says who has it. For writes: a job never queues behind another program's.
pub fn try_acquire(local_app_data: &Path) -> Result<SetupLock, LockError> {
    let (file, path) = open(local_app_data)?;
    match file.try_lock() {
        Ok(()) => Ok(SetupLock { _file: file, path }),
        Err(std::fs::TryLockError::WouldBlock) => Err(LockError::Busy),
        Err(std::fs::TryLockError::Error(e)) => Err(LockError::Io(e)),
    }
}

/// Waits for the lock. For reads, which recover the shared journal and so must not run during another's write.
pub fn acquire(local_app_data: &Path) -> Result<SetupLock, LockError> {
    let (file, path) = open(local_app_data)?;
    file.lock().map_err(LockError::Io)?;
    Ok(SetupLock { _file: file, path })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_is_blackbirds() {
        assert_eq!(
            lock_path(Path::new(r"C:\Users\me\AppData\Local")),
            Path::new(r"C:\Users\me\AppData\Local").join("BO3ModTools").join("setup.lock")
        );
    }

    #[test]
    fn a_second_holder_is_refused_until_the_first_lets_go() {
        let local = tempfile::tempdir().unwrap();
        let first = try_acquire(local.path()).unwrap();
        assert!(first.path().is_file());
        assert!(matches!(try_acquire(local.path()), Err(LockError::Busy)));
        drop(first);
        let again = try_acquire(local.path()).unwrap();
        drop(again);
        drop(acquire(local.path()).unwrap());
    }

    #[test]
    fn a_lock_blackbird_holds_refuses_a_job() {
        // Exactly what bb-modules' Manager::lock does.
        let local = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(local.path().join("BO3ModTools")).unwrap();
        let blackbird = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(local.path().join("BO3ModTools/setup.lock"))
            .unwrap();
        blackbird.try_lock().unwrap();
        let err = try_acquire(local.path()).unwrap_err();
        assert!(matches!(err, LockError::Busy));
        assert!(err.to_string().starts_with("Blackbird or another setup is installing"));
        drop(blackbird);
        assert!(try_acquire(local.path()).is_ok());
    }

    #[test]
    fn a_waiting_reader_gets_the_lock_once_the_writer_lets_go() {
        let local = tempfile::tempdir().unwrap();
        let writer = try_acquire(local.path()).unwrap();
        let dir = local.path().to_path_buf();
        let (tx, rx) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            let held = acquire(&dir).map(|_| ());
            tx.send(held.is_ok()).ok();
        });
        assert!(rx.recv_timeout(std::time::Duration::from_millis(200)).is_err(), "the reader waited");
        drop(writer);
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(10)), Ok(true));
        reader.join().unwrap();
    }
}
