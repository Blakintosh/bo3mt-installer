//! Paths under a root, preflight probes and verified copies (the helpers at the bottom of `InstallEngine.cs`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use gsi_facts::{sha256_file, win32};
use gsi_manifest::RelPath;

use crate::Error;
use crate::journal::Journal;

pub const BACKUPS: &str = ".bo3mt-backups";
pub const LEGACY_BACKUPS: &str = ".gscode-backups";
/// What an app's in-place update leaves beside a file it swapped.
pub const OLD_SUFFIX: &str = ".old";

/// Resolves a `/`-separated relative path under `root`, refusing anything that escapes it.
pub fn inside(root: &Path, rel: &str) -> Result<PathBuf, Error> {
    let mut out = root.to_path_buf();
    for seg in rel.split(['/', '\\']) {
        if seg.is_empty() || seg == "." || seg == ".." || seg.contains(':') {
            return Err(Error::Invalid(format!("{rel} is outside {}", root.display())));
        }
        out.push(seg);
    }
    Ok(out)
}

/// `<dir>/.bo3mt-backups/<name>`.
pub fn backup_rel(rel: &RelPath) -> String {
    backup_in(rel, BACKUPS)
}

fn backup_in(rel: &RelPath, folder: &str) -> String {
    match rel.as_str().rsplit_once('/') {
        Some((dir, name)) => format!("{dir}/{folder}/{name}"),
        None => format!("{folder}/{}", rel.as_str()),
    }
}

pub fn legacy_backup(rel: &RelPath) -> String {
    backup_in(rel, LEGACY_BACKUPS)
}

/// Only probe the two reserved siblings. Prefer the recorded location, then a hash match.
pub fn find_backup(root: &Path, f: &crate::receipt::ReceiptFile) -> Result<String, Error> {
    let mut paths = [backup_rel(&f.path), legacy_backup(&f.path)];
    if f.backup_path.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(&paths[1])) {
        paths.reverse();
    }
    let mut fallback = None;
    for rel in &paths {
        let path = inside(root, rel)?;
        if !path.is_file() {
            continue;
        }
        if f.backup_sha256.as_ref().is_none_or(|h| sha(&path).is_ok_and(|s| s.eq_ignore_ascii_case(h))) {
            return Ok(rel.clone());
        }
        fallback.get_or_insert(rel);
    }
    Ok(fallback.unwrap_or(&paths[0]).clone())
}

pub fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    PathBuf::from(format!("{}{suffix}", path.display()))
}

pub fn is_backups_folder(dir: &Path) -> bool {
    dir.file_name().is_some_and(|n| gsi_manifest::is_backup_dir(&n.to_string_lossy()))
}

/// Compares full paths without case or a trailing separator.
pub fn paths_equal(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        let full = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
        full.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase()
    };
    norm(a) == norm(b)
}

pub fn sha(path: &Path) -> Result<String, Error> {
    sha256_file(path).map_err(|e| Error::io(format!("reading {}", path.display()), e))
}

/// Fails before anything is written if a target (or the `.old` an update left beside it) is open, or a folder can't
/// be written.
pub fn preflight(root: &Path, rels: &[String], probed: &mut Vec<PathBuf>) -> Result<(), Error> {
    for rel in rels {
        let target = inside(root, rel)?;
        if let Some(dir) = target.parent().and_then(nearest_existing)
            && !probed.contains(&dir)
        {
            probe_write(&dir)?;
            probed.push(dir);
        }
        // The backups folders beside it can carry permissions of their own.
        for folder in [BACKUPS, LEGACY_BACKUPS] {
            if let Some(backups) = target.parent().map(|d| d.join(folder))
                && backups.is_dir()
                && !probed.contains(&backups)
            {
                probe_write(&backups)?;
                probed.push(backups);
            }
        }
        probe_file(&target)?;
        probe_file(&with_suffix(&target, OLD_SUFFIX))?;
    }
    Ok(())
}

fn nearest_existing(dir: &Path) -> Option<PathBuf> {
    dir.ancestors().find(|d| d.is_dir()).map(Path::to_path_buf)
}

static PROBES: AtomicU64 = AtomicU64::new(0);

fn probe_write(dir: &Path) -> Result<(), Error> {
    let name = format!(".bo3mt-probe-{}-{}", std::process::id(), PROBES.fetch_add(1, Ordering::Relaxed));
    let path = dir.join(name);
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(f) => {
            drop(f);
            std::fs::remove_file(&path).map_err(|e| Error::io(format!("removing {}", path.display()), e))
        }
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Err(Error::blocked(BlockReason::NeedsAdmin, dir)),
        Err(e) => Err(Error::io(format!("writing in {}", dir.display()), e)),
    }
}

/// Opens the file for writing with no sharing. Read-only is cleared for the probe (it's an attribute we clear when
/// replacing, not a permissions problem) and put back.
fn probe_file(path: &Path) -> Result<(), Error> {
    if !path.is_file() {
        return Ok(());
    }
    let read_only = win32::is_read_only(path);
    if read_only {
        win32::clear_read_only(path).map_err(|e| classify(path, &e))?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    let result = options.open(path).map(drop).map_err(|e| classify(path, &e));
    if read_only {
        win32::set_read_only(path, true).map_err(|e| Error::io(format!("restoring {}", path.display()), e))?;
    }
    result
}

fn classify(path: &Path, e: &std::io::Error) -> Error {
    match e.raw_os_error() {
        Some(32 | 33) => Error::blocked(BlockReason::FileInUse, path),
        Some(5) => Error::blocked(BlockReason::NeedsAdmin, path),
        _ => Error::io(format!("opening {}", path.display()), std::io::Error::new(e.kind(), e.to_string())),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockReason {
    /// A file we need to replace or remove is open, usually because the tool is running.
    FileInUse,
    /// Windows refused to let us write to the folder.
    NeedsAdmin,
}

/// Creates `dest`'s folder through the journal; a backups folder is hidden.
pub fn folder_for(j: &mut Journal<'_>, dest: &Path) -> Result<(), Error> {
    let Some(dir) = dest.parent() else { return Ok(()) };
    let missing: Vec<&Path> = dir.ancestors().take_while(|d| !d.is_dir()).collect();
    for d in missing.into_iter().rev() {
        j.make_dir(d).map_err(|e| Error::io(format!("creating {}", d.display()), e))?;
    }
    if is_backups_folder(dir) {
        win32::set_hidden(dir).map_err(|e| Error::io(format!("hiding {}", dir.display()), e))?;
    }
    Ok(())
}

/// Copies through a temp file and checks the copy's hash before it takes the destination's name. Returns its hash.
pub fn copy_verified(j: &mut Journal<'_>, source: &Path, dest: &Path) -> Result<String, Error> {
    folder_for(j, dest)?;
    let temp = with_suffix(dest, ".bo3mt-copy");
    let want = sha(source)?;
    j.copy_new(source, &temp).map_err(|e| Error::io(format!("copying {}", source.display()), e))?;
    if sha(&temp)? != want {
        return Err(Error::Invalid(format!("The copy of {} didn't match the original", source.display())));
    }
    j.place(&temp, dest).map_err(|e| Error::io(format!("writing {}", dest.display()), e))?;
    Ok(want)
}

/// Deletes a file through the journal (read-only or not).
pub fn delete(j: &mut Journal<'_>, path: &Path) -> Result<(), Error> {
    j.delete(path).map_err(|e| Error::io(format!("deleting {}", path.display()), e))
}

/// Deletes one backup, and its backups folder if that leaves it empty.
pub fn delete_backup(j: &mut Journal<'_>, backup: &Path) -> Result<(), Error> {
    delete(j, backup)?;
    if let Some(dir) = backup.parent()
        && is_backups_folder(dir)
        && dir.is_dir()
        && std::fs::read_dir(dir).map(|mut d| d.next().is_none()).unwrap_or(false)
    {
        j.remove_dir(dir).map_err(|e| Error::io(format!("removing {}", dir.display()), e))?;
    }
    Ok(())
}

/// `yyyyMMdd-HHmmss` (UTC) for `.replaced-<stamp>` copies.
pub fn stamp(unix: u64) -> String {
    let days = i64::try_from(unix / 86_400).unwrap_or(0);
    let secs = unix % 86_400;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}{m:02}{d:02}-{:02}{:02}{:02}", secs / 3600, secs / 60 % 60, secs % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps() {
        assert_eq!(stamp(0), "19700101-000000");
        assert_eq!(stamp(1_791_900_000), "20261013-140000");
    }

    #[test]
    fn inside_refuses_escapes() {
        let root = Path::new("C:\\g");
        assert!(inside(root, "bin/x.dll").is_ok());
        assert!(inside(root, "bin\\..\\..\\x").is_err());
        assert!(inside(root, "C:/x").is_err());
        assert_eq!(backup_rel(&RelPath::new("bin/modlauncher.exe").unwrap()), "bin/.bo3mt-backups/modlauncher.exe");
    }
}
