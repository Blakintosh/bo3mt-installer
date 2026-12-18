//! Putting files back: one receipt file (`Restore`), a whole component (`Uninstall`), and following a moved Steam
//! library (`Rebase`). Port of the second half of `InstallEngine.cs`.

use std::path::Path;

use gsi_facts::is_game_folder;

use crate::fsops::{copy_verified, delete, delete_backup, find_backup, inside, paths_equal, sha};
use crate::install::{is_ours, prune_directories, save};
use crate::journal::Journal;
use crate::receipt::{Receipt, ReceiptFile};
use crate::{Engine, Error};

/// A relative path as the notes show it, the way Windows writes it.
pub fn shown(rel: &str) -> String {
    rel.replace('/', "\\")
}

impl Engine {
    /// Puts one receipt file back the way it was before we installed. A backup is deleted once it's restored, or once a
    /// newer Treyarch original has replaced our file; otherwise it stays. Returns anything the user should know.
    pub(crate) fn restore(
        &self,
        j: &mut Journal<'_>,
        root: &Path,
        file: &ReceiptFile,
    ) -> Result<Option<String>, Error> {
        let target = inside(root, file.path.as_str())?;
        let backup_rel = find_backup(root, file)?;
        let backup = inside(root, &backup_rel)?;
        let path = shown(file.path.as_str());

        if file.user_file {
            // A settings file goes only while it still has the contents we shipped; the user's edits stay.
            if !target.is_file() {
                return Ok(None);
            }
            if !sha(&target)?.eq_ignore_ascii_case(&file.sha256) {
                let dir = file.path.as_str().rsplit_once('/').map_or(String::new(), |(d, _)| shown(d));
                return Ok(Some(format!("{} was left in {dir} because it holds your settings", file.path.file_name())));
            }
            delete(j, &target)?;
            return Ok(None);
        }

        if target.is_file() && !is_ours(&target, file, None) {
            // Not ours any more. If Steam put Treyarch's file back, it's newer than our backup; anything else (a dev
            // build copied over ours) is left alone, and so is the backup.
            if !file.backed_up {
                return Ok(None);
            }
            if self.originals.is_treyarch(&target, None) || self.is_proxy_original(file, &target)? {
                delete_backup(j, &backup)?;
                self.drop_proxy_copy(j, root, file)?;
                return Ok(None);
            }
            return Ok(Some(format!(
                "{path} was changed after it was installed, so it was left as it is. The original is still in {}",
                shown(&backup_rel)
            )));
        }

        if !file.backed_up {
            delete(j, &target)?;
            return Ok(None);
        }
        if !backup.is_file() {
            // A proxy's original is also beside it under the _orig name.
            if let Some(p) = &file.proxy {
                let orig = inside(root, p.orig.as_str())?;
                if orig.is_file() && sha(&orig)?.eq_ignore_ascii_case(&p.sha256) {
                    copy_verified(j, &orig, &target)?;
                    delete(j, &orig)?;
                    return Ok(None);
                }
            }
            delete(j, &target)?;
            return Ok(Some(format!(
                "The backup of {path} was missing. Verify the Mod Tools in Steam to get the original back"
            )));
        }
        if file.backup_sha256.as_deref().is_some_and(|want| !sha(&backup).is_ok_and(|s| s.eq_ignore_ascii_case(want))) {
            delete(j, &target)?;
            return Ok(Some(format!(
                "The backup of {path} was damaged, so it wasn't put back. Verify the Mod Tools in Steam to get the original back"
            )));
        }
        copy_verified(j, &backup, &target)?;
        delete_backup(j, &backup)?;
        self.drop_proxy_copy(j, root, file)?;
        Ok(None)
    }

    fn is_proxy_original(&self, file: &ReceiptFile, target: &Path) -> Result<bool, Error> {
        let Some(p) = &file.proxy else { return Ok(false) };
        Ok(sha(target)?.eq_ignore_ascii_case(&p.sha256))
    }

    /// Deletes a proxy's `_orig` copy once the original is back under its own name, if it's still the copy we made.
    fn drop_proxy_copy(&self, j: &mut Journal<'_>, root: &Path, file: &ReceiptFile) -> Result<(), Error> {
        let Some(p) = &file.proxy else { return Ok(()) };
        let orig = inside(root, p.orig.as_str())?;
        if orig.is_file() && (sha(&orig)?.eq_ignore_ascii_case(&p.sha256) || self.originals.is_treyarch(&orig, None)) {
            delete(j, &orig)?;
        }
        Ok(())
    }

    /// Removes everything `r` lists and restores the originals it backed up; the receipt goes too.
    pub(crate) fn uninstall_one(
        &self,
        j: &mut Journal<'_>,
        mut r: Receipt,
        notes: &mut Vec<String>,
    ) -> Result<(), Error> {
        let root = r.root.clone();
        if !root.is_dir() {
            // A moved or deleted Steam library: the backups beside our files went with it.
            notes.push(format!("{} no longer exists, so there was nothing to put back", root.display()));
            return j.delete_receipt(&root, &r.component).map_err(|e| Error::io("deleting a receipt".to_owned(), e));
        }
        // Steam leaves the folder behind, with our files in it, when the game is uninstalled. Putting Treyarch's files
        // back would only rebuild part of a game that isn't there, so the backups stay.
        let game_gone = !is_game_folder(&root);
        let mut kept_backups = false;
        for file in r.files.clone() {
            if game_gone {
                self.remove_if_ours(j, &root, &file)?;
                let backup = inside(&root, &find_backup(&root, &file)?)?;
                kept_backups |= file.backed_up && backup.is_file();
            } else if let Some(note) = self.restore(j, &root, &file)? {
                notes.push(note);
            }
            self.delete_old(j, &inside(&root, file.path.as_str())?)?;
            r.remove_file(&file.path);
            save(j, &r)?;
        }
        prune_directories(j, &mut r)?;
        self.hand_over_directories(j, &r)?;
        if kept_backups {
            notes.push(format!(
                "Black Ops III is no longer installed in {}. Its original files were left in the hidden .bo3mt-backups or .gscode-backups folders there",
                root.display()
            ));
        }
        j.delete_receipt(&root, &r.component).map_err(|e| Error::io("deleting a receipt".to_owned(), e))
    }

    /// Folders this component created that still hold another component's files go to that component's receipt, so
    /// the last one out removes them. (The C# receipts dropped them, leaving a shared folder behind.)
    fn hand_over_directories(&self, j: &mut Journal<'_>, gone: &Receipt) -> Result<(), Error> {
        let left: Vec<_> = gone.directories.iter().filter(|d| d.is_dir()).cloned().collect();
        if left.is_empty() {
            return Ok(());
        }
        let others = self.store.all().map_err(|e| Error::io("reading receipts".to_owned(), e))?;
        for mut other in
            others.into_iter().filter(|o| o.component != gone.component && paths_equal(&o.root, &gone.root))
        {
            let mut changed = false;
            for dir in &left {
                let holds =
                    other.files.iter().any(|f| inside(&other.root, f.path.as_str()).is_ok_and(|p| p.starts_with(dir)));
                if holds && !other.directories.iter().any(|d| paths_equal(d, dir)) {
                    other.directories.push(dir.clone());
                    changed = true;
                }
            }
            if changed {
                save(j, &other)?;
            }
        }
        Ok(())
    }

    fn remove_if_ours(&self, j: &mut Journal<'_>, root: &Path, file: &ReceiptFile) -> Result<(), Error> {
        let target = inside(root, file.path.as_str())?;
        if !is_ours(&target, file, None) {
            return Ok(());
        }
        if file.user_file && !sha(&target)?.eq_ignore_ascii_case(&file.sha256) {
            return Ok(());
        }
        delete(j, &target)
    }

    /// A Steam library that was moved: the receipt's folder is gone and `root` holds our files, so the receipt (and the
    /// backups beside those files) follow it there.
    pub(crate) fn rebase(&self, r: &mut Receipt, root: Option<&Path>) -> Result<(), Error> {
        let Some(root) = root else { return Ok(()) };
        if paths_equal(&r.root, root) || r.root.is_dir() || !root.is_dir() {
            return Ok(());
        }
        let ours = r.files.iter().any(|f| inside(root, f.path.as_str()).is_ok_and(|p| is_ours(&p, f, None)));
        if !ours {
            return Ok(());
        }
        let old = r.root.clone();
        for d in &mut r.directories {
            if let Ok(rest) = d.strip_prefix(&old) {
                *d = root.join(rest);
            }
        }
        r.root = root.to_path_buf();
        self.store
            .save(r)
            .and_then(|()| self.store.delete_for(&old, &r.component))
            .map_err(|e| Error::io("saving a receipt".to_owned(), e))
    }
}
