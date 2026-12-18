//! Apex's two modes, Treyarch's own libFLAC.dll, every product in one folder, and the states a real machine gets into:
//! interrupted installs, hand deploys, dev builds, unreadable receipts, damaged backups, a game Steam removed, folders
//! that need admin, a changed game folder and a moved Steam library (`Checks.ApexModes` to `Checks.MovedAndBlocked` in
//! the C# Shots).

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::*;
use gsi_engine::{BlockReason, Error, Release, State, defaults};

fn state(s: &Fixture, r: &Release, component: &str, o: &gsi_engine::Options, game: &std::path::Path) -> State {
    s.engine.inspect(r, &id(component), o, Some(game)).unwrap().state
}

fn mode_of(s: &Fixture) -> Option<String> {
    s.engine.receipt(&id("apex")).unwrap().and_then(|r| r.options.get("mode").cloned())
}

#[test]
#[allow(clippy::too_many_lines)]
fn apex_modes() {
    let s = Fixture::new();
    let apex = apex_for_stand_ins("1.0.0");
    let component = apex.component(&id("apex")).unwrap().clone();
    let replace = options(&[("mode", "replace")]);
    let alongside = options(&[("mode", "alongside")]);
    let apex_bytes = payload_bytes(&apex, APEX_EXE);
    let game = s.game("ApexModes");
    let pristine = snapshot(&game);
    assert_eq!(defaults(&component, &game).get("mode").map(String::as_str), Some("replace"), "without Blackbird");

    s.install(&apex, "apex", &game, &replace).unwrap();
    assert!(same_bytes(&path(&game, APE), &apex_bytes) && !path(&game, APEX_EXE).exists());
    assert!(same_bytes(&backup_of(&game, APE), &original(APE, 1)), "APE is backed up byte for byte");
    assert_eq!(mode_of(&s).as_deref(), Some("replace"), "the receipt says how it's installed");
    assert_eq!(state(&s, &apex, "apex", &alongside, &game), State::Rebuilt, "the other way reads as a different build");

    let notes = s.install(&apex, "apex", &game, &alongside).unwrap();
    let mut expected = pristine.clone();
    expected.insert(key(APEX_EXE), gsi_facts::sha256_bytes(&apex_bytes));
    assert_eq!(diff(&expected, &snapshot(&game)), "", "APE restored, its backup removed, Apex is bin\\Apex.exe");
    assert!(notes.is_empty(), "{notes:?}");
    let files: Vec<String> =
        s.engine.receipt(&id("apex")).unwrap().unwrap().files.iter().map(|f| f.path.to_string()).collect();
    assert_eq!(files, vec![APEX_EXE.to_owned()]);

    let notes = s.install(&apex, "apex", &game, &replace).unwrap();
    assert!(!path(&game, APEX_EXE).exists() && same_bytes(&backup_of(&game, APE), &original(APE, 1)));
    assert!(same_bytes(&path(&game, APE), &apex_bytes) && notes.is_empty());

    // Replacing, running as asseteditor_modtools.exe, updates itself, then switches.
    let mut newer = apex_bytes.clone();
    newer.push(5);
    update_in_place(&game, APE, &newer);
    assert!(matches!(state(&s, &apex, "apex", &replace, &game), State::Installed | State::NewerInstalled));
    let notes = s.install(&apex, "apex", &game, &alongside).unwrap();
    assert_eq!(diff(&expected, &snapshot(&game)), "", "switching restores APE exactly and deletes the stray .old");
    assert!(notes.is_empty());
    s.uninstall("apex").unwrap();
    assert_eq!(diff(&pristine, &snapshot(&game)), "");

    // An open APE blocks the switch to replacing.
    {
        let _open = hold(&path(&game, APE));
        let e = s.install(&apex, "apex", &game, &replace).unwrap_err();
        assert!(matches!(e, Error::Blocked { reason: BlockReason::FileInUse, .. }), "{e}");
        assert_eq!(diff(&pristine, &snapshot(&game)), "");
        assert!(s.engine.receipt(&id("apex")).unwrap().is_none());
    }

    // With Blackbird installed, alongside is the default; Treyarch's launcher back, replace is again.
    s.install(&product("blackbird", "1.0.0", 0), "blackbird", &game, &no_options()).unwrap();
    assert_eq!(defaults(&component_of(&apex), &game).get("mode").map(String::as_str), Some("alongside"));
    s.uninstall("blackbird").unwrap();
    assert_eq!(defaults(&component, &game).get("mode").map(String::as_str), Some("replace"));
}

fn component_of(r: &Release) -> gsi_manifest::Component {
    r.components().next().unwrap().clone()
}

#[test]
fn treyarch_libflac_is_backed_up_not_deleted() {
    let s = Fixture::new();
    let us = product("ultrasound", "1.0.0", 0);
    let game = s.game("SameLibFlac");
    let flac = payload_bytes(&us, LIBFLAC);
    write(&game, LIBFLAC, &flac);
    let mut s = s;
    s.vouch_for(&path(&game, LIBFLAC)); // Ultrasound ships Treyarch's own libFLAC.dll: a known hash.
    let before = snapshot(&game);
    s.install(&us, "ultrasound", &game, &no_options()).unwrap();
    let r = s.engine.receipt(&id("ultrasound")).unwrap().unwrap();
    assert!(r.file(&rel(LIBFLAC)).unwrap().backed_up && same_bytes(&backup_of(&game, LIBFLAC), &flac));
    s.uninstall("ultrasound").unwrap();
    assert_eq!(diff(&before, &snapshot(&game)), "", "left in place, not deleted");
}

#[test]
fn every_product_in_one_folder() {
    let s = Fixture::new();
    let game = s.game("All");
    let pristine = snapshot(&game);
    let apex = apex_for_stand_ins("1.0.0");
    let releases = [
        product("ultrasound", "1.0.0", 0),
        product("blackbird", "1.0.0", 0),
        apex,
        product("dragon", "1.0.0", 0),
        product("stocklib", "1.0.0", 0),
    ];
    for r in &releases {
        s.install(r, &r.name, &game, &no_options()).unwrap();
    }
    for r in &releases {
        assert_eq!(state(&s, r, &r.name, &no_options(), &game), State::Installed, "{}", r.name);
    }
    assert_eq!(mode_of(&s).as_deref(), Some("alongside"), "Blackbird was already there");
    let mut notes = Vec::new();
    for r in &releases {
        notes.extend(s.uninstall(&r.name).unwrap());
    }
    assert_eq!(diff(&pristine, &snapshot(&game)), "");
    assert!(notes.is_empty(), "{notes:?}");
}

#[test]
fn blackbird_stopped_between_replacing_and_recording() {
    let s = Fixture::new();
    let bb = product("blackbird", "1.0.0", 0);
    let game = s.game("Crash");
    let before = snapshot(&game);
    s.install(&bb, "blackbird", &game, &no_options()).unwrap();
    let mut r = s.engine.receipt(&id("blackbird")).unwrap().unwrap();
    r.version.clear();
    r.remove_file(&rel(LAUNCHER));
    s.engine.store.save(&r).unwrap();
    assert_eq!(state(&s, &bb, "blackbird", &no_options(), &game), State::Incomplete);
    let notes = s.install(&bb, "blackbird", &game, &no_options()).unwrap();
    let launcher =
        |s: &Fixture| s.engine.receipt(&id("blackbird")).unwrap().unwrap().file(&rel(LAUNCHER)).unwrap().clone();
    assert!(
        same_bytes(&backup_of(&game, LAUNCHER), &original(LAUNCHER, 1)) && launcher(&s).backed_up,
        "Treyarch's launcher stays the backup"
    );
    assert!(notes.is_empty() && state(&s, &bb, "blackbird", &no_options(), &game) == State::Installed, "{notes:?}");
    s.engine.store.delete(&id("blackbird")).unwrap();
    s.install(&bb, "blackbird", &game, &no_options()).unwrap();
    assert!(
        same_bytes(&backup_of(&game, LAUNCHER), &original(LAUNCHER, 1)) && launcher(&s).backed_up,
        "receipt lost: still not overwritten"
    );
    s.uninstall("blackbird").unwrap();
    assert_eq!(diff(&before, &snapshot(&game)), "");
}

#[test]
fn blackbird_deployed_by_hand_with_a_bak() {
    let s = Fixture::new();
    let bb = product("blackbird", "1.0.0", 0);
    let game = s.game("HandDeploy");
    std::fs::rename(path(&game, LAUNCHER), path(&game, &format!("{LAUNCHER}.bak"))).unwrap();
    let mut older = payload_bytes(&bb, LAUNCHER);
    older.push(7);
    write(&game, LAUNCHER, &older);
    let mut dll = payload_bytes(&bb, STEAM_DLL);
    dll.push(7);
    write(&game, STEAM_DLL, &dll);
    let before = snapshot(&game);
    let notes = s.install(&bb, "blackbird", &game, &no_options()).unwrap();
    assert!(
        same_bytes(&backup_of(&game, LAUNCHER), &original(LAUNCHER, 1)),
        "the .bak is adopted as Treyarch's original"
    );
    assert!(notes.is_empty() && replaced_copy(&game, LAUNCHER).is_none(), "the older Blackbird isn't kept: {notes:?}");
    let notes = s.uninstall("blackbird").unwrap();
    let mut expected = before.clone();
    expected.insert(key(LAUNCHER), gsi_facts::sha256_bytes(&original(LAUNCHER, 1)));
    expected.remove(&key(STEAM_DLL));
    expected.remove("bin\\steam\\");
    assert_eq!(diff(&expected, &snapshot(&game)), "", "launcher back, bin\\steam removed, the .bak left alone");
    assert!(notes.is_empty(), "{notes:?}");
}

#[test]
fn blackbird_dev_build_over_it_then_uninstall() {
    let s = Fixture::new();
    let game = s.game("DevBuild");
    s.install(&product("blackbird", "1.0.0", 0), "blackbird", &game, &no_options()).unwrap();
    write(&game, LAUNCHER, b"a dev build with no version info");
    let notes = s.uninstall("blackbird").unwrap();
    assert_eq!(std::fs::read(path(&game, LAUNCHER)).unwrap(), b"a dev build with no version info");
    assert!(same_bytes(&backup_of(&game, LAUNCHER), &original(LAUNCHER, 1)));
    assert!(notes.iter().any(|n| n.contains("bin\\.bo3mt-backups\\modlauncher.exe")), "{notes:?}");
}

#[test]
fn blackbird_over_something_unrecognised() {
    let s = Fixture::new();
    let game = s.game("Unrecognised");
    write(&game, LAUNCHER, b"someone else's launcher");
    let notes = s.install(&product("blackbird", "1.0.0", 0), "blackbird", &game, &no_options()).unwrap();
    let copy = replaced_copy(&game, LAUNCHER).unwrap();
    assert!(notes.len() == 1 && notes[0].starts_with("No Treyarch original found for modlauncher.exe"), "{notes:?}");
    assert!(same_bytes(&copy, b"someone else's launcher"));
    assert!(!s.engine.receipt(&id("blackbird")).unwrap().unwrap().file(&rel(LAUNCHER)).unwrap().backed_up);
    s.uninstall("blackbird").unwrap();
    assert!(!path(&game, LAUNCHER).exists() && copy.is_file(), "our launcher gone, the copy kept");
}

#[test]
fn blackbird_rebuild_of_the_same_version() {
    let s = Fixture::new();
    let game = s.game("Rebuild");
    let before = snapshot(&game);
    s.install(&product("blackbird", "1.0.0", 0), "blackbird", &game, &no_options()).unwrap();
    let rebuilt = product("blackbird", "1.0.0", 3);
    assert_eq!(state(&s, &rebuilt, "blackbird", &no_options(), &game), State::Rebuilt);
    s.install(&rebuilt, "blackbird", &game, &no_options()).unwrap();
    s.uninstall("blackbird").unwrap();
    assert_eq!(diff(&before, &snapshot(&game)), "");
}

#[test]
fn blackbird_running_launcher_and_a_read_only_original() {
    let mut s = Fixture::new();
    let bb = product("blackbird", "1.0.0", 0);
    let game = s.game("Locked");
    std::fs::copy(r"C:\Windows\System32\PING.EXE", path(&game, LAUNCHER)).unwrap();
    s.vouch_for(&path(&game, LAUNCHER));
    let before = snapshot(&game);
    {
        let _running = run_stand_in(&path(&game, LAUNCHER));
        let e = s.install(&bb, "blackbird", &game, &no_options()).unwrap_err();
        assert!(matches!(e, Error::Blocked { reason: BlockReason::FileInUse, .. }), "{e}");
        assert_eq!(diff(&before, &snapshot(&game)), "");
        assert!(s.engine.receipt(&id("blackbird")).unwrap().is_none());
    }
    gsi_facts::win32::set_read_only(&path(&game, LAUNCHER), true).unwrap();
    let before = snapshot(&game);
    s.install(&bb, "blackbird", &game, &no_options()).unwrap();
    s.uninstall("blackbird").unwrap();
    assert_eq!(diff(&before, &snapshot(&game)), "");
    assert!(gsi_facts::win32::is_read_only(&path(&game, LAUNCHER)), "still read-only");
}

#[test]
fn ultrasound_unreadable_receipt() {
    let s = Fixture::new();
    let us = product("ultrasound", "1.0.0", 0);
    let game = s.game("Corrupt");
    let before = snapshot(&game);
    let receipt = s.engine.store.path(&game, &id("ultrasound"));
    for content in ["", "{\"schema\": \"gscode.rec"] {
        s.install(&us, "ultrasound", &game, &no_options()).unwrap();
        std::fs::write(&receipt, content).unwrap();
        assert_eq!(state(&s, &us, "ultrasound", &no_options(), &game), State::Unreadable);
        assert!(receipt.with_extension("json.corrupt").is_file() && !receipt.exists());
        s.install(&us, "ultrasound", &game, &no_options()).unwrap();
        assert_eq!(state(&s, &us, "ultrasound", &no_options(), &game), State::Installed);
        assert!(!s.engine.store.is_unreadable(&id("ultrasound")));
        assert!(
            same_bytes(&backup_of(&game, SND_CONVERT), &original(SND_CONVERT, 1)),
            "Treyarch's originals stay the backups"
        );
        s.uninstall("ultrasound").unwrap();
        assert_eq!(diff(&before, &snapshot(&game)), "");
    }
}

#[test]
fn inspect_repair_and_restore_across_both_backup_folders() {
    let s = Fixture::new();
    let us = product("ultrasound", "1.0.0", 0);
    let game = s.game("mixed");
    let before = snapshot(&game);
    let component = id("ultrasound");
    s.install(&us, "ultrasound", &game, &no_options()).unwrap();
    let new = path(&game, "sound/.bo3mt-backups/snd_convert.exe");
    let old = path(&game, "sound/.gscode-backups/snd_convert.exe");
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::rename(&new, &old).unwrap();
    std::fs::write(&new, "damaged").unwrap();
    let inspect = s.engine.inspect(&us, &component, &no_options(), Some(&game)).unwrap();
    assert_eq!(
        inspect.receipt.unwrap().file(&rel(SND_CONVERT)).unwrap().backup_path.as_deref(),
        Some("sound/.gscode-backups/snd_convert.exe")
    );
    std::fs::remove_file(&new).unwrap();
    s.install(&us, "ultrasound", &game, &no_options()).unwrap();
    assert!(new.is_file() && !old.exists() && !old.parent().unwrap().exists());
    s.uninstall("ultrasound").unwrap();
    assert_eq!(diff(&before, &snapshot(&game)), "");
}

#[test]
fn ultrasound_damaged_backup() {
    let s = Fixture::new();
    let game = s.game("Damaged");
    s.install(&product("ultrasound", "1.0.0", 0), "ultrasound", &game, &no_options()).unwrap();
    std::fs::write(backup_of(&game, SND_CONVERT), "not the original any more").unwrap();
    let notes = s.uninstall("ultrasound").unwrap();
    assert!(notes.iter().any(|n| n.contains("damaged")), "{notes:?}");
    assert!(!path(&game, SND_CONVERT).exists() && same_bytes(&path(&game, LIBFLAC), &original(LIBFLAC, 1)));
}

#[test]
fn ultrasound_after_steam_removed_the_game() {
    let s = Fixture::new();
    let us = product("ultrasound", "1.0.0", 0);
    let game = s.game("Leftover");
    s.install(&us, "ultrasound", &game, &no_options()).unwrap();
    for (k, _) in snapshot(&game) {
        let p = game.join(&k);
        if p.is_file() && !k.contains(".bo3mt-backups") && k != key(SND_CONVERT) && k != key(LIBFLAC) {
            std::fs::remove_file(p).unwrap();
        }
    }
    let notes = s.uninstall("ultrasound").unwrap();
    let files: Vec<String> = snapshot(&game).into_iter().filter(|(_, v)| v != "dir").map(|(k, _)| k).collect();
    assert!(files.iter().all(|f| f.contains(".bo3mt-backups")), "{files:?}");
    assert!(same_bytes(&backup_of(&game, SND_CONVERT), &original(SND_CONVERT, 1)));
    assert!(notes.len() == 1 && notes[0].contains("no longer installed"), "{notes:?}");
}

#[test]
fn folder_that_needs_admin() {
    let s = Fixture::new();
    let game = s.game("Admin");
    let before = snapshot(&game);
    let _denied = deny_writes(&game.join("sound"));
    let e = s.install(&product("ultrasound", "1.0.0", 0), "ultrasound", &game, &no_options()).unwrap_err();
    assert!(matches!(e, Error::Blocked { reason: BlockReason::NeedsAdmin, .. }), "{e}");
    assert_eq!(diff(&before, &snapshot(&game)), "");
    assert!(s.engine.receipt(&id("ultrasound")).unwrap().is_none());
}

#[test]
fn changing_the_game_folder_and_a_deleted_library() {
    let s = Fixture::new();
    let us = product("ultrasound", "1.0.0", 0);
    let game = s.game("First");
    let before = snapshot(&game);
    s.install(&us, "ultrasound", &game, &no_options()).unwrap();
    let other = s.game("Second");
    assert_eq!(state(&s, &us, "ultrasound", &no_options(), &other), State::NotInstalled);
    s.install(&us, "ultrasound", &other, &no_options()).unwrap();
    assert_eq!(state(&s, &us, "ultrasound", &no_options(), &game), State::Installed);
    assert!(s.engine.receipt(&id("ultrasound")).is_err());
    assert_eq!(s.engine.store.all().unwrap().len(), 2);
    s.engine.uninstall_from(&game, &id("ultrasound"), false).unwrap();
    assert_eq!(diff(&before, &snapshot(&game)), "", "only the first install is removed");
    assert_eq!(state(&s, &us, "ultrasound", &no_options(), &other), State::Installed);
    delete_tree(other.parent().unwrap());
    let notes = s.uninstall("ultrasound").unwrap();
    assert!(notes.len() == 1 && notes[0].contains("no longer exists"), "{notes:?}");
    assert!(s.engine.receipt(&id("ultrasound")).unwrap().is_none());
}

#[test]
fn steam_library_moved_to_another_drive() {
    let s = Fixture::new();
    let us = product("ultrasound", "1.0.0", 0);
    let bb = product("blackbird", "1.0.0", 0);
    let game = s.game("MoveFrom");
    let before = snapshot(&game);
    s.install(&us, "ultrasound", &game, &no_options()).unwrap();
    s.install(&bb, "blackbird", &game, &no_options()).unwrap();
    let moved = s.root.join("Steam").join("MoveTo").join("Call of Duty Black Ops III");
    copy_tree(&game, &moved);
    delete_tree(game.parent().unwrap());
    assert_eq!(state(&s, &us, "ultrasound", &no_options(), &moved), State::Installed);
    assert_eq!(s.engine.receipt(&id("ultrasound")).unwrap().unwrap().root, moved, "the receipt follows it");
    assert_eq!(state(&s, &bb, "blackbird", &no_options(), &moved), State::Installed);
    let mut notes = s.uninstall("ultrasound").unwrap();
    notes.extend(s.uninstall("blackbird").unwrap());
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(diff(&before, &snapshot(&moved)), "", "every original restored from the backups beside it");
}
