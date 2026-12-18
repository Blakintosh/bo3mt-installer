//! The journal: every change an apply makes to the game folder and the receipts, written down before it is made, so an
//! interruption anywhere leaves the old set or the new set after the next run.
//!
//! A replaced or deleted file is moved into a hidden `.gscode-journal` folder at the root it's under (same volume, so a
//! rename, which Windows allows for a running exe) rather than lost, and only deleted once the whole
//! apply has committed. Recovery rolls an uncommitted journal back in reverse order (prev files back, created files
//! and folders gone, receipts as they were), or finishes a committed one (prev files deleted). The C# setup recorded
//! progress in the receipt but never rolled back files it had already swapped.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gsi_facts::win32;
use gsi_manifest::ComponentId;
use serde::{Deserialize, Serialize};

use crate::receipt::{Receipt, Store, write_atomic};

pub const STASH: &str = ".gscode-journal";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Op {
    /// `path` didn't exist; the apply creates it.
    Created {
        path: PathBuf,
    },
    /// `path` existed and was moved to `prev` before being replaced or deleted.
    Moved {
        path: PathBuf,
        prev: PathBuf,
        attributes: u32,
    },
    MadeDir {
        path: PathBuf,
    },
    RemovedDir {
        path: PathBuf,
        attributes: u32,
    },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Log {
    committed: bool,
    ops: Vec<Op>,
    /// Global snapshots from journals written before receipt v3.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    receipts: BTreeMap<ComponentId, Option<String>>,
    /// An upgrade may touch the same component in two roots (legacy per-user Apex).
    #[serde(default)]
    installs: BTreeMap<PathBuf, BTreeMap<ComponentId, Option<String>>>,
    /// The stash folders this apply made, removed once it's done either way.
    stashes: Vec<PathBuf>,
}

/// A failure injected after this many file operations, to test recovery: the apply stops as if the power went.
#[derive(Debug, Clone, Copy, Default)]
pub struct Fault {
    pub after_ops: Option<usize>,
}

pub struct Journal<'a> {
    path: PathBuf,
    store: &'a Store,
    log: Log,
    fault: Fault,
    /// Folders whose files this apply touches; each gets its own stash.
    roots: Vec<PathBuf>,
}

impl<'a> Journal<'a> {
    /// Starts an apply. Any journal left by an earlier run must have been recovered first.
    pub fn begin(path: &Path, store: &'a Store, fault: Fault) -> std::io::Result<Self> {
        let j = Self { path: path.to_path_buf(), store, log: Log::default(), fault, roots: Vec::new() };
        j.flush()?;
        Ok(j)
    }

    fn flush(&self) -> std::io::Result<()> {
        let json = serde_json::to_vec(&self.log).map_err(std::io::Error::other)?;
        write_atomic(&self.path, &json)
    }

    fn record(&mut self, op: Op) -> std::io::Result<()> {
        if self.fault.after_ops.is_some_and(|n| self.log.ops.len() >= n) {
            return Err(std::io::Error::other(InterruptedError));
        }
        self.log.ops.push(op);
        self.flush()
    }

    /// Moves `staged` to `target`, keeping whatever was at `target` until commit.
    pub fn place(&mut self, staged: &Path, target: &Path) -> std::io::Result<()> {
        self.set_aside(target)?;
        self.record(Op::Created { path: target.to_path_buf() })?;
        std::fs::rename(staged, target)
    }

    /// Writes a new file (a staging copy), recorded so a rollback deletes it.
    pub fn write_new(&mut self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        self.set_aside(path)?;
        self.record(Op::Created { path: path.to_path_buf() })?;
        std::fs::write(path, bytes)
    }

    /// Copies `source` to a new file at `path`, recorded so a rollback deletes it.
    pub fn copy_new(&mut self, source: &Path, path: &Path) -> std::io::Result<()> {
        self.set_aside(path)?;
        self.record(Op::Created { path: path.to_path_buf() })?;
        std::fs::copy(source, path).map(drop)
    }

    /// Moves `path` out of the way (into the stash) until commit; nothing if it isn't there.
    pub fn delete(&mut self, path: &Path) -> std::io::Result<()> {
        self.set_aside(path)
    }

    /// Files under `root` are stashed in `root\.gscode-journal`.
    pub fn add_root(&mut self, root: &Path) {
        if !self.roots.iter().any(|r| r == root) {
            self.roots.push(root.to_path_buf());
        }
    }

    fn set_aside(&mut self, path: &Path) -> std::io::Result<()> {
        let Some(attributes) = win32::attributes(path) else { return Ok(()) };
        let prev = self.stash_for(path)?;
        self.record(Op::Moved { path: path.to_path_buf(), prev: prev.clone(), attributes })?;
        std::fs::rename(path, &prev)
    }

    fn stash_for(&mut self, path: &Path) -> std::io::Result<PathBuf> {
        let root = self.roots.iter().filter(|r| path.starts_with(r)).max_by_key(|r| r.as_os_str().len()).cloned();
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let Some(root) = root else { return Ok(free(&path.with_file_name(format!("{name}.gscode-prev")))) };
        let stash = root.join(STASH);
        if !self.log.stashes.contains(&stash) {
            self.log.stashes.push(stash.clone());
            self.flush()?;
            std::fs::create_dir_all(&stash)?;
            win32::set_hidden(&stash)?;
        }
        Ok(free(&stash.join(format!("{}-{name}", self.log.ops.len()))))
    }

    pub fn make_dir(&mut self, dir: &Path) -> std::io::Result<()> {
        if dir.is_dir() {
            return Ok(());
        }
        self.record(Op::MadeDir { path: dir.to_path_buf() })?;
        std::fs::create_dir(dir)
    }

    /// Removes an empty folder.
    pub fn remove_dir(&mut self, dir: &Path) -> std::io::Result<()> {
        let attributes = win32::attributes(dir).unwrap_or(0);
        self.record(Op::RemovedDir { path: dir.to_path_buf(), attributes })?;
        std::fs::remove_dir(dir)
    }

    /// Saves a receipt, remembering the one it replaces the first time this apply touches it.
    pub fn save_receipt(&mut self, r: &Receipt) -> std::io::Result<()> {
        self.snapshot(&r.root, &r.component)?;
        self.store.save(r)
    }

    pub fn delete_receipt(&mut self, root: &Path, id: &ComponentId) -> std::io::Result<()> {
        self.snapshot(root, id)?;
        self.store.delete_for(root, id)
    }

    fn snapshot(&mut self, root: &Path, id: &ComponentId) -> std::io::Result<()> {
        let receipts = self.log.installs.entry(root.to_owned()).or_default();
        if !receipts.contains_key(id) {
            let path = self.store.path(root, id);
            let raw = if path.exists() { Some(std::fs::read_to_string(path)?) } else { None };
            receipts.insert(id.clone(), raw);
            self.flush()?;
        }
        Ok(())
    }

    /// The new set is complete: mark it so, then delete what was set aside.
    pub fn commit(mut self) -> std::io::Result<()> {
        self.log.committed = true;
        self.flush()?;
        finish(&self.log)?;
        std::fs::remove_file(&self.path)
    }

    /// Puts everything back now (an apply that failed part way with an error it could report).
    pub fn roll_back(self) -> std::io::Result<()> {
        roll_back(&self.log, self.store)?;
        std::fs::remove_file(&self.path)
    }
}

/// Recognises the injected fault in an `io::Error`.
#[derive(Debug)]
pub struct InterruptedError;

impl std::fmt::Display for InterruptedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("interrupted (test fault)")
    }
}

impl std::error::Error for InterruptedError {}

pub fn is_interrupted(e: &std::io::Error) -> bool {
    e.get_ref().is_some_and(|inner| inner.is::<InterruptedError>())
}

fn free(path: &Path) -> PathBuf {
    let base = path.display().to_string();
    let mut candidate = path.to_path_buf();
    let mut n = 1;
    while win32::attributes(&candidate).is_some() {
        candidate = PathBuf::from(format!("{base}{n}"));
        n += 1;
    }
    candidate
}

/// Finishes or rolls back the journal at `path`, if there is one. Returns whether there was.
pub fn recover(path: &Path, store: &Store) -> std::io::Result<bool> {
    let Ok(text) = std::fs::read(path) else { return Ok(false) };
    // A journal cut short before its first flush finished holds nothing that happened.
    if let Ok(log) = serde_json::from_slice::<Log>(&text) {
        if log.committed { finish(&log)? } else { roll_back(&log, store)? }
    }
    std::fs::remove_file(path)?;
    Ok(true)
}

fn finish(log: &Log) -> std::io::Result<()> {
    for op in &log.ops {
        if let Op::Moved { prev, .. } = op
            && win32::attributes(prev).is_some()
        {
            win32::clear_read_only(prev)?;
            std::fs::remove_file(prev)?;
        }
    }
    remove_stashes(log)
}

fn remove_stashes(log: &Log) -> std::io::Result<()> {
    for stash in &log.stashes {
        if stash.is_dir() && std::fs::read_dir(stash)?.next().is_none() {
            std::fs::remove_dir(stash)?;
        }
    }
    Ok(())
}

fn roll_back(log: &Log, store: &Store) -> std::io::Result<()> {
    for op in log.ops.iter().rev() {
        match op {
            Op::Created { path } => {
                if win32::attributes(path).is_some() {
                    win32::clear_read_only(path)?;
                    std::fs::remove_file(path)?;
                }
            }
            Op::Moved { path, prev, attributes } => {
                if win32::attributes(prev).is_some() {
                    if win32::attributes(path).is_some() {
                        win32::clear_read_only(path)?;
                        std::fs::remove_file(path)?;
                    }
                    std::fs::rename(prev, path)?;
                    win32::set_attributes(path, *attributes)?;
                }
            }
            Op::MadeDir { path } => {
                if path.is_dir() && std::fs::read_dir(path)?.next().is_none() {
                    std::fs::remove_dir(path)?;
                }
            }
            Op::RemovedDir { path, attributes } => {
                if !path.is_dir() {
                    std::fs::create_dir(path)?;
                    win32::set_attributes(path, *attributes)?;
                }
            }
        }
    }
    for (id, raw) in &log.receipts {
        store.restore_raw(None, id, raw.as_deref())?;
    }
    for (root, receipts) in &log.installs {
        for (id, raw) in receipts {
            store.restore_raw(Some(root), id, raw.as_deref())?;
        }
    }
    remove_stashes(log)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_distinguishes_two_roots_with_the_same_component() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path());
        let journal = temp.path().join("journal.json");
        let id = ComponentId::new("apex").unwrap();
        let old = Receipt::new(id.clone(), "apex", &temp.path().join("old"));
        let new = Receipt::new(id.clone(), "apex", &temp.path().join("new"));
        store.save(&old).unwrap();
        {
            let mut j = Journal::begin(&journal, &store, Fault::default()).unwrap();
            j.delete_receipt(&old.root, &id).unwrap();
            j.save_receipt(&new).unwrap();
        }
        assert!(recover(&journal, &store).unwrap());
        assert_eq!(store.all().unwrap(), vec![old]);
    }
}
