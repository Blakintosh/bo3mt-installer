//! Install, install again, update, update in place, Mod Tools verify, repair, file in use and uninstall, for each way a
//! product installs (the behaviour `Checks.Lifecycle` in the C# Shots checked). Each test has its own temp folder.

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::path::Path;

use common::*;
use gsi_engine::{BlockReason, Error, Release, State, targets};
use gsi_facts::originals::{product_of, version_of};

struct Flavour {
    release: &'static str,
    component: &'static str,
    mode: Option<&'static str>,
    /// The file the app updates in place (as it installs).
    main: &'static str,
}

impl Flavour {
    fn opts(&self) -> gsi_engine::Options {
        self.mode.map_or_else(no_options, |m| options(&[("mode", m)]))
    }

    /// The main file's path in the zip.
    fn source(&self) -> &'static str {
        if self.release == "apex" { APEX_EXE } else { self.main }
    }
}

fn state(s: &Fixture, r: &Release, f: &Flavour, game: &Path) -> State {
    s.engine.inspect(r, &id(f.component), &f.opts(), Some(game)).unwrap().state
}

/// Each file as it installs here, with its hash.
fn hashes(r: &Release, f: &Flavour, game: &Path) -> Vec<(String, String)> {
    let c = r.component(&id(f.component)).unwrap();
    let o = gsi_engine::effective(c, game, &f.opts(), None);
    targets(r, c, game, &o).into_iter().map(|t| (t.rel.to_string(), t.sha256)).collect()
}

fn old(rel: &str) -> String {
    format!("{rel}.old")
}

#[allow(clippy::too_many_lines)]
fn lifecycle(f: &Flavour) {
    let s = Fixture::new();
    let this = product(f.release, "1.0.0", 0);
    let game = s.game(f.release);
    let pristine = snapshot(&game);
    let files = hashes(&this, f, &game);
    let replaced: Vec<&str> =
        files.iter().map(|(r, _)| r.as_str()).filter(|r| pristine.contains_key(&key(r))).collect();

    // Fresh install.
    let notes = s.install(&this, f.component, &game, &f.opts()).unwrap();
    for (r, sha) in &files {
        assert_eq!(gsi_facts::sha256_file(&path(&game, r)).ok().as_ref(), Some(sha), "{r} in place");
    }
    assert_eq!(state(&s, &this, f, &game), State::Installed);
    assert!(notes.is_empty(), "{notes:?}");
    for r in &replaced {
        assert!(same_bytes(&backup_of(&game, r), &original(r, 1)), "Treyarch's {r} is backed up byte for byte");
    }
    let now = snapshot(&game);
    for (k, v) in pristine.iter().filter(|(k, _)| !files.iter().any(|(r, _)| key(r) == **k)) {
        assert_eq!(now.get(k), Some(v), "untouched: {k}");
    }
    let leftovers: Vec<&String> = now
        .keys()
        .filter(|k| {
            (k.contains(".bo3mt-") && !k.contains(".bo3mt-backups"))
                || (k.contains(".gscode-") && !k.contains(".gscode-backups"))
        })
        .collect();
    assert!(leftovers.is_empty(), "no staging, probe or journal files left: {leftovers:?}");
    let backups = backups_in(&game);
    let folders: std::collections::BTreeSet<_> = replaced.iter().map(|r| r.rsplit_once('/').map(|x| x.0)).collect();
    assert_eq!(backups.len(), if replaced.is_empty() { 0 } else { folders.len() + replaced.len() }, "{backups:?}");
    for k in backups.keys().filter(|k| k.ends_with(".bo3mt-backups\\")) {
        assert!(gsi_facts::win32::is_hidden(&game.join(k.trim_end_matches('\\'))), "{k} is hidden");
    }
    let receipt = s.engine.receipt(&id(f.component)).unwrap().unwrap();
    assert!(receipt.files.iter().all(|rf| rf.product == product_of(&path(&game, rf.path.as_str())).0));

    // Install again: nothing changes.
    let before = snapshot(&game);
    s.install(&this, f.component, &game, &f.opts()).unwrap();
    assert_eq!(diff(&before, &snapshot(&game)), "");

    // Update, and back down.
    let next = product(f.release, "99.0.0", 0);
    assert_eq!(state(&s, &next, f, &game), State::UpdateAvailable);
    s.install(&next, f.component, &game, &f.opts()).unwrap();
    for (r, sha) in hashes(&next, f, &game) {
        assert_eq!(gsi_facts::sha256_file(&path(&game, &r)).unwrap(), sha);
    }
    assert_eq!(state(&s, &this, f, &game), State::NewerInstalled);
    for r in &replaced {
        assert!(same_bytes(&backup_of(&game, r), &original(r, 1)), "{r} backup still Treyarch's");
    }
    s.install(&this, f.component, &game, &f.opts()).unwrap();
    assert_eq!(state(&s, &this, f, &game), State::Installed, "downgrade back to this setup's");

    // The app updates itself in place: same product, different hash.
    let main = path(&game, f.main);
    let mut updated = payload_bytes(&this, f.source());
    updated.push(2);
    update_in_place(&game, f.main, &updated);
    let inspection = s.engine.inspect(&this, &id(f.component), &f.opts(), Some(&game)).unwrap();
    assert!(matches!(inspection.state, State::Installed | State::NewerInstalled), "{:?}", inspection.state);
    assert_eq!(inspection.installed_version, version_of(&main), "the version shown is the one it updated to");
    assert!(path(&game, &old(f.main)).is_file());
    let notes = s.install(&this, f.component, &game, &f.opts()).unwrap();
    assert!(same_bytes(&main, &payload_bytes(&this, f.source())));
    assert!(!path(&game, &old(f.main)).exists(), "the stray .old is deleted");
    assert!(replaced.iter().all(|r| same_bytes(&backup_of(&game, r), &original(r, 1))));
    assert!(notes.is_empty(), "{notes:?}");
    update_in_place(&game, f.main, &updated);

    // Uninstall after an in-place update.
    let notes = s.uninstall(f.component).unwrap();
    assert_eq!(diff(&pristine, &snapshot(&game)), "", "originals back, updated file and its .old gone");
    assert!(notes.is_empty(), "{notes:?}");
    assert!(s.engine.receipt(&id(f.component)).unwrap().is_none());

    // Mod Tools verify, repair, uninstall.
    s.install(&this, f.component, &game, &f.opts()).unwrap();
    for r in &replaced {
        write(&game, r, &original(r, 2));
    }
    if replaced.is_empty() {
        std::fs::remove_file(&main).unwrap();
    }
    assert_eq!(state(&s, &this, f, &game), State::Reset);
    s.install(&this, f.component, &game, &f.opts()).unwrap();
    assert_eq!(state(&s, &this, f, &game), State::Installed, "repaired");
    for r in &replaced {
        assert!(same_bytes(&backup_of(&game, r), &original(r, 2)), "{r} backup is the newer original Steam restored");
    }
    let notes = s.uninstall(f.component).unwrap();
    let mut expected = pristine.clone();
    for r in &replaced {
        expected.insert(key(r), gsi_facts::sha256_bytes(&original(r, 2)));
    }
    assert_eq!(diff(&expected, &snapshot(&game)), "", "the newest Treyarch files");
    assert!(notes.is_empty() && backups_in(&game).is_empty());

    // File in use.
    let before = snapshot(&game);
    let held = if main.is_file() { main.clone() } else { path(&game, &files[0].0) };
    if held.is_file() {
        let _open = hold(&held);
        let e = s.install(&this, f.component, &game, &f.opts()).unwrap_err();
        assert!(matches!(e, Error::Blocked { reason: BlockReason::FileInUse, .. }), "{e}");
        assert_eq!(diff(&before, &snapshot(&game)), "", "nothing written");
        assert!(s.engine.receipt(&id(f.component)).unwrap().is_none());
    }
    s.install(&this, f.component, &game, &f.opts()).unwrap();
    update_in_place(&game, f.main, &updated);
    let mid = snapshot(&game);
    {
        let _open = hold(&path(&game, &old(f.main)));
        let e = s.uninstall(f.component).unwrap_err();
        assert!(
            matches!(&e, Error::Blocked { reason: BlockReason::FileInUse, path } if path.to_string_lossy().ends_with(".old")),
            "an old copy still running blocks uninstall: {e}"
        );
        assert_eq!(diff(&mid, &snapshot(&game)), "");
    }
    s.uninstall(f.component).unwrap();
    assert_eq!(diff(&before, &snapshot(&game)), "", "closed, uninstall restores the folder exactly");
}

#[test]
fn lifecycle_ultrasound() {
    lifecycle(&Flavour { release: "ultrasound", component: "ultrasound", mode: None, main: SND_CONVERT });
}

#[test]
fn lifecycle_blackbird() {
    lifecycle(&Flavour { release: "blackbird", component: "blackbird", mode: None, main: LAUNCHER });
}

#[test]
fn lifecycle_apex_replacing_ape() {
    lifecycle(&Flavour { release: "apex", component: "apex", mode: Some("replace"), main: APE });
}

#[test]
fn lifecycle_apex_alongside_ape() {
    lifecycle(&Flavour { release: "apex", component: "apex", mode: Some("alongside"), main: APEX_EXE });
}

#[test]
fn lifecycle_dragon() {
    lifecycle(&Flavour { release: "dragon", component: "dragon", mode: None, main: DRAGON });
}

#[test]
fn lifecycle_stock_library_without_mtplugins() {
    lifecycle(&Flavour { release: "stocklib", component: "stocklib", mode: None, main: HELPER });
}
