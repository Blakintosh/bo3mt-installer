//! Installing one component: place, proxy, keep, when and mkdir (port of `InstallEngine.Install` and
//! `SecureOriginal`), always through the journal.

use std::path::{Path, PathBuf};

use gsi_facts::originals::{product_of, same_product, same_product_as};
use gsi_facts::{Originals, win32};
use gsi_manifest::{Component, RelPath};
use gsi_resolve::RequestedBy;

use crate::fsops::{
    OLD_SUFFIX, backup_rel, copy_verified, delete, delete_backup, folder_for, inside, legacy_backup, paths_equal, sha,
    stamp, with_suffix,
};
use crate::journal::Journal;
use crate::layout::{Options, Target};
use crate::receipt::{ProxyPair, Receipt, ReceiptFile};
use crate::release::Release;
use crate::{Engine, Error};

/// An install worked out before anything is written.
#[derive(Debug, Clone)]
pub struct Prepared<'r> {
    pub release: &'r Release,
    pub component: &'r Component,
    pub root: PathBuf,
    pub options: Options,
    pub requested_by: RequestedBy,
    pub receipt: Option<Receipt>,
    pub targets: Vec<Target>,
    /// Files the receipt lists that this install doesn't write (another version, or Apex's other mode).
    pub stale: Vec<ReceiptFile>,
}

impl Prepared<'_> {
    /// Relative paths the preflight probes: every target (a settings file already there needn't be writable), stale
    /// files, and each proxy's `_orig`.
    pub fn probe_paths(&self) -> Vec<String> {
        let mut out = Vec::new();
        for t in &self.targets {
            let kept = t.keep && inside(&self.root, t.rel.as_str()).is_ok_and(|p| p.is_file());
            if !kept {
                out.push(t.rel.to_string());
            }
            if let Some(orig) = &t.proxy_for {
                out.push(orig.to_string());
            }
        }
        out.extend(self.stale.iter().map(|f| f.path.to_string()));
        out
    }
}

/// The file we installed, or the same product updated in place since.
pub fn is_ours(path: &Path, file: &ReceiptFile, sha_known: Option<&str>) -> bool {
    if !path.is_file() {
        return false;
    }
    if file.user_file {
        return true;
    }
    let same_hash = match sha_known {
        Some(s) => s.eq_ignore_ascii_case(&file.sha256),
        None => sha(path).is_ok_and(|s| s.eq_ignore_ascii_case(&file.sha256)),
    };
    same_hash || same_product(path, file.product.as_deref(), file.company.as_deref())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    Missing,
    Ours,
    Treyarch,
    Unknown,
}

impl Engine {
    /// Refuses a proxy whose current file is someone else's (never replaced), before anything is written.
    pub(crate) fn check_proxies(&self, p: &Prepared<'_>) -> Result<(), Error> {
        for t in p.targets.iter().filter(|t| t.proxy_for.is_some()) {
            let target = inside(&p.root, t.rel.as_str())?;
            if !target.is_file() {
                continue;
            }
            let current = sha(&target)?;
            let previous = p.receipt.as_ref().and_then(|r| r.file(&t.rel));
            let ours = previous.is_some_and(|f| is_ours(&target, f, Some(&current)))
                || current == t.sha256
                || self.is_original(&target, &current, t);
            if !ours && !same_product_as_payload(p.release, t, &target) {
                return Err(Error::Foreign { owner: product_of(&target).0, path: target });
            }
        }
        Ok(())
    }

    fn is_original(&self, path: &Path, sha: &str, t: &Target) -> bool {
        t.originals.iter().any(|o| o.eq_ignore_ascii_case(sha)) || self.originals.is_treyarch(path, Some(sha))
    }

    pub(crate) fn install_one(
        &self,
        j: &mut Journal<'_>,
        p: &Prepared<'_>,
        notes: &mut Vec<String>,
    ) -> Result<(), Error> {
        let root = &p.root;
        let mut r = p.receipt.clone().unwrap_or_else(|| Receipt::new(p.component.id.clone(), &p.release.name, root));
        // Empty until every file is written, so an interrupted install reads as one.
        r.version = String::new();
        r.release.clone_from(&p.release.name);
        r.options.clone_from(&p.options);
        r.requested_by = p.requested_by.clone();
        r.manifest = Some(p.component.clone());
        adopt_directories(&mut r, root, &p.targets);
        save(j, &r)?;
        let stamp = stamp((self.clock)());

        for t in &p.targets {
            let target = inside(root, t.rel.as_str())?;
            let previous = r.file(&t.rel).cloned();
            if t.keep && target.is_file() {
                // The user's settings stay; the receipt lists what we last wrote (or the default) so uninstall can
                // tell an edited file from an untouched one.
                let recorded = previous.filter(|f| f.user_file).map_or_else(|| t.sha256.clone(), |f| f.sha256);
                r.remove_file(&t.rel);
                r.files.push(file_entry(&t.rel, recorded, None, (None, None), true, None));
                save(j, &r)?;
                continue;
            }
            create_directories(j, &mut r, target.parent().unwrap_or(root))?;
            let staging = with_suffix(&target, ".bo3mt-new");
            let bytes = p.release.read(&t.source).map_err(|e| Error::io(format!("unpacking {}", t.source), e))?;
            j.write_new(&staging, &bytes).map_err(|e| Error::io(format!("writing {}", staging.display()), e))?;
            if sha(&staging)? != t.sha256 {
                return Err(Error::Invalid(format!("{} didn't unpack intact", t.rel)));
            }
            let (backup, proxy) = match &t.proxy_for {
                Some(orig) => self.secure_proxy(j, root, t, orig, previous.as_ref(), &staging)?,
                None => (self.secure_original(j, root, t, &staging, previous.as_ref(), &stamp, notes)?, None),
            };
            let names = product_of(&staging);
            // Recorded before the move: if we stop in between, the next run finds our hash in the receipt and never
            // mistakes our file for an original.
            r.remove_file(&t.rel);
            let mut entry = file_entry(&t.rel, t.sha256.clone(), backup, names, t.keep, proxy);
            if entry.backed_up {
                entry.backup_path = Some(crate::fsops::find_backup(root, &entry)?);
            }
            r.files.push(entry);
            save(j, &r)?;
            j.place(&staging, &target).map_err(|e| Error::io(format!("writing {}", target.display()), e))?;
            self.delete_old(j, &target)?;
        }

        for file in &p.stale {
            if let Some(note) = self.restore(j, root, file)? {
                notes.push(note);
            }
            self.delete_old(j, &inside(root, file.path.as_str())?)?;
            r.remove_file(&file.path);
            save(j, &r)?;
        }
        prune_directories(j, &mut r)?;
        r.version = p.release.version.to_string();
        r.installed_at = (self.clock)();
        save(j, &r)
    }

    /// Makes sure Treyarch's original of `t` is in its backups folder before the file is replaced. Returns the
    /// backup's hash, or None when no original is held. Only a file classified as Treyarch's is ever copied over a
    /// backup; anything unrecognised is set aside beside it so it isn't lost.
    #[allow(clippy::too_many_arguments)]
    fn secure_original(
        &self,
        j: &mut Journal<'_>,
        root: &Path,
        t: &Target,
        staged: &Path,
        previous: Option<&ReceiptFile>,
        stamp: &str,
        notes: &mut Vec<String>,
    ) -> Result<Option<String>, Error> {
        let target = inside(root, t.rel.as_str())?;
        let backup_rel = backup_rel(&t.rel);
        let backup = inside(root, &backup_rel)?;
        let legacy = inside(root, &legacy_backup(&t.rel))?;
        let held = self.held_original(root, &t.rel, previous)?;
        let origin = self.classify(&target, staged, &t.sha256, previous)?;
        let name = t.rel.file_name();

        // Fresh, or put back by a Mod Tools verify: the newest Treyarch copy, so it replaces an older backup. Unless
        // it's also exactly what we ship (Ultrasound's libFLAC.dll) and an original is already held.
        if origin == Origin::Treyarch && !(sha(&target)? == t.sha256 && held.is_some()) {
            let hash = copy_verified(j, &target, &backup)?;
            if legacy.is_file() && self.held_backup(&legacy, previous)?.is_some() {
                delete_backup(j, &legacy)?;
            }
            return Ok(Some(hash));
        }
        let replaced = format!("{backup_rel}.replaced-{stamp}");
        let kept_as = crate::uninstall::shown(&replaced);
        if origin == Origin::Unknown {
            copy_verified(j, &target, &inside(root, &replaced)?)?;
        }
        if let Some((hash, from_legacy)) = held {
            if from_legacy {
                copy_verified(j, &legacy, &backup)?;
                delete_backup(j, &legacy)?;
            } else if legacy.is_file() && sha(&legacy).is_ok_and(|s| s.eq_ignore_ascii_case(&hash)) {
                delete_backup(j, &legacy)?;
            }
            return Ok(Some(hash));
        }
        // A hand deploy usually renamed the original to <name>.bak beside it.
        let sibling = with_suffix(&target, ".bak");
        if self.originals.is_treyarch(&sibling, None) {
            return copy_verified(j, &sibling, &backup).map(Some);
        }
        let shipped_path = Originals::is_treyarch_path(&t.rel);
        let verify = "If you uninstall, verify the Mod Tools in Steam to get it back";
        if origin == Origin::Unknown && !shipped_path {
            notes.push(format!("{name} was already there and isn't one of ours. It was kept as {kept_as}"));
        } else if origin == Origin::Unknown {
            notes.push(format!(
                "No Treyarch original found for {name}. {verify}. The file it replaced was kept as {kept_as}"
            ));
        } else if previous.is_none() && shipped_path {
            notes.push(format!("No Treyarch original found for {name}. {verify}"));
        }
        Ok(None)
    }

    fn classify(
        &self,
        target: &Path,
        staged: &Path,
        expected: &str,
        previous: Option<&ReceiptFile>,
    ) -> Result<Origin, Error> {
        if !target.is_file() {
            return Ok(Origin::Missing);
        }
        let current = sha(target)?;
        if previous.is_some_and(|f| is_ours(target, f, Some(&current))) {
            return Ok(Origin::Ours);
        }
        // Before the payload's own hash: Ultrasound ships Treyarch's libFLAC.dll unchanged, still Treyarch's to put back.
        if self.originals.is_treyarch(target, Some(&current)) {
            return Ok(Origin::Treyarch);
        }
        if current == expected || same_product_as(target, staged) {
            return Ok(Origin::Ours);
        }
        Ok(Origin::Unknown)
    }

    /// Returns `(hash, from_legacy)` when an intact original is already held in `.bo3mt-backups` or `.gscode-backups`.
    fn held_original(
        &self,
        root: &Path,
        rel: &RelPath,
        previous: Option<&ReceiptFile>,
    ) -> Result<Option<(String, bool)>, Error> {
        for (name, from_legacy) in [(backup_rel(rel), false), (legacy_backup(rel), true)] {
            if let Some(hash) = self.held_backup(&inside(root, &name)?, previous)? {
                return Ok(Some((hash, from_legacy)));
            }
        }
        Ok(None)
    }

    /// The hash of the backup already held for a file, if it's intact and an original.
    fn held_backup(&self, backup: &Path, previous: Option<&ReceiptFile>) -> Result<Option<String>, Error> {
        if !backup.is_file() {
            return Ok(None);
        }
        let current = sha(backup)?;
        if let Some(recorded) = previous.and_then(|f| f.backup_sha256.as_deref()) {
            return Ok(current.eq_ignore_ascii_case(recorded).then_some(current));
        }
        let held = previous.is_some_and(|f| f.backed_up) || self.originals.is_treyarch(backup, Some(&current));
        Ok(held.then_some(current))
    }

    /// The proxy action: the current stock file is backed up and copied to the `_orig` name, then the proxy goes in.
    /// After a Steam verify (the stock file back over our proxy) the new stock file becomes `_orig` and the backup.
    fn secure_proxy(
        &self,
        j: &mut Journal<'_>,
        root: &Path,
        t: &Target,
        orig: &RelPath,
        previous: Option<&ReceiptFile>,
        staged: &Path,
    ) -> Result<(Option<String>, Option<ProxyPair>), Error> {
        let target = inside(root, t.rel.as_str())?;
        let orig_path = inside(root, orig.as_str())?;
        let backup = inside(root, &backup_rel(&t.rel))?;
        let legacy = inside(root, &legacy_backup(&t.rel))?;
        let pair = |sha256: String| Some(ProxyPair { orig: orig.clone(), sha256 });
        let current = if target.is_file() { Some(sha(&target)?) } else { None };
        let stock = current.as_deref().is_some_and(|c| self.is_original(&target, c, t));
        if stock {
            let held = copy_verified(j, &target, &backup)?;
            if legacy.is_file() && self.held_backup(&legacy, previous)?.is_some() {
                delete_backup(j, &legacy)?;
            }
            let copied = copy_verified(j, &target, &orig_path)?;
            return Ok((Some(held), pair(copied)));
        }
        // Ours already (an update or a repair), or missing: the original must already be beside it.
        let ours = current.as_deref().is_some_and(|c| {
            c == t.sha256 || previous.is_some_and(|f| is_ours(&target, f, Some(c))) || same_product_as(&target, staged)
        });
        if current.is_some() && !ours {
            return Err(Error::Foreign { owner: product_of(&target).0, path: target });
        }
        let orig_sha = if orig_path.is_file() { Some(sha(&orig_path)?) } else { None };
        match orig_sha {
            Some(s)
                if self.is_original(&orig_path, &s, t)
                    || previous.and_then(|f| f.proxy.as_ref()).is_some_and(|p| p.sha256 == s) =>
            {
                let held = match self.held_original(root, &t.rel, previous)? {
                    Some((hash, true)) => {
                        copy_verified(j, &legacy, &backup)?;
                        delete_backup(j, &legacy)?;
                        Some(hash)
                    }
                    Some((hash, false)) => {
                        if legacy.is_file() && sha(&legacy).is_ok_and(|h| h.eq_ignore_ascii_case(&hash)) {
                            delete_backup(j, &legacy)?;
                        }
                        Some(hash)
                    }
                    None => None,
                };
                Ok((held, pair(s)))
            }
            _ => Err(Error::Invalid(format!(
                "{} has no original beside it ({orig}). Verify the Mod Tools in Steam, then install again",
                t.rel
            ))),
        }
    }

    /// Deletes the `<file>.old` an in-place update left beside one of our files. Never one that's Treyarch's.
    pub(crate) fn delete_old(&self, j: &mut Journal<'_>, target: &Path) -> Result<(), Error> {
        let old = with_suffix(target, OLD_SUFFIX);
        if old.is_file() && !self.originals.is_treyarch(&old, None) {
            delete(j, &old)?;
        }
        Ok(())
    }
}

/// Whether the file at `target` is a build of the same product as the release's copy (an older host of ours). The
/// release's copy is written to a temp file to read its version info.
fn same_product_as_payload(release: &Release, t: &Target, target: &Path) -> bool {
    let (product, company) = payload_product(release, &t.source, &t.rel);
    same_product(target, product.as_deref(), company.as_deref())
}

/// The product and company in a payload file's version info (read from a temp copy: Windows reads version info
/// from a file, not from bytes).
pub(crate) fn payload_product(release: &Release, source: &RelPath, rel: &RelPath) -> (Option<String>, Option<String>) {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let Ok(bytes) = release.read(source) else { return (None, None) };
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temp = std::env::temp_dir().join(format!("gsi-{}-{n}-{}", std::process::id(), rel.file_name()));
    if std::fs::write(&temp, bytes).is_err() {
        return (None, None);
    }
    let found = product_of(&temp);
    drop(std::fs::remove_file(&temp));
    found
}

fn file_entry(
    rel: &RelPath,
    sha256: String,
    backup: Option<String>,
    (product, company): (Option<String>, Option<String>),
    user_file: bool,
    proxy: Option<ProxyPair>,
) -> ReceiptFile {
    let backed_up = backup.is_some();
    ReceiptFile {
        path: rel.clone(),
        sha256,
        backed_up,
        backup_path: backed_up.then(|| backup_rel(rel)),
        backup_sha256: backup,
        product,
        company,
        user_file,
        shipped_sha256: None,
        proxy,
    }
}

pub(crate) fn save(j: &mut Journal<'_>, r: &Receipt) -> Result<(), Error> {
    j.save_receipt(r).map_err(|e| Error::io("saving a receipt".to_owned(), e))
}

/// Records folders that already exist but hold nothing except files we install (the `bin\steam` a hand deploy of
/// Blackbird leaves), so uninstall removes them like folders we created.
fn adopt_directories(r: &mut Receipt, root: &Path, targets: &[Target]) {
    let ours: Vec<PathBuf> = targets.iter().filter_map(|t| inside(root, t.rel.as_str()).ok()).collect();
    let is_ours = |e: &Path| {
        ours.iter().any(|o| paths_equal(o, e))
            || e.to_string_lossy()
                .strip_suffix(OLD_SUFFIX)
                .is_some_and(|s| ours.iter().any(|o| paths_equal(o, Path::new(s))))
    };
    for file in &ours {
        for d in file.ancestors().skip(1).take_while(|d| d.starts_with(root) && *d != root) {
            if !d.is_dir() {
                continue;
            }
            if r.directories.iter().any(|x| paths_equal(x, d)) {
                continue;
            }
            if !walk(d).iter().all(|e| e.is_dir() || is_ours(e)) {
                break;
            }
            r.directories.push(d.to_path_buf());
        }
    }
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return out };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() && !win32::is_reparse_point(&p) {
            out.extend(walk(&p));
        }
        out.push(p);
    }
    out
}

/// Creates `dir` and records each folder that didn't exist yet.
fn create_directories(j: &mut Journal<'_>, r: &mut Receipt, dir: &Path) -> Result<(), Error> {
    let missing: Vec<PathBuf> = dir.ancestors().take_while(|d| !d.is_dir()).map(Path::to_path_buf).collect();
    if missing.is_empty() {
        return Ok(());
    }
    folder_for(j, &dir.join("x"))?;
    for d in missing {
        if !r.directories.iter().any(|x| paths_equal(x, &d)) {
            r.directories.push(d);
        }
    }
    save(j, r)
}

/// Removes folders we created (or adopted) that are now empty, deepest first; never any others.
pub(crate) fn prune_directories(j: &mut Journal<'_>, r: &mut Receipt) -> Result<(), Error> {
    let mut dirs = r.directories.clone();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.as_os_str().len()));
    for dir in dirs {
        if dir.is_dir() {
            if std::fs::read_dir(&dir).map(|mut d| d.next().is_some()).unwrap_or(true) {
                continue;
            }
            j.remove_dir(&dir).map_err(|e| Error::io(format!("removing {}", dir.display()), e))?;
        }
        r.directories.retain(|d| d != &dir);
    }
    save(j, r)
}
