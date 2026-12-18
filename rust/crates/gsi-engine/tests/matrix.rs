//! The install matrix (what `Matrix.cs` checked, minus running the products' own binaries): every product alone, in
//! pairs and all together, in several orders; the Stock Library's plugin following MTPlugins; settings kept across
//! updates; what uninstall leaves in LOCALAPPDATA; upgrades from older releases, from v1 receipts and from a
//! hand-deployed folder; and a Steam verify over everything.

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::path::Path;

use common::*;
use gsi_engine::{Release, State};

fn letter(c: char) -> &'static str {
    match c {
        'U' => "ultrasound",
        'B' => "blackbird",
        'A' => "apex",
        'D' => "dragon",
        _ => "stocklib",
    }
}

fn release(c: char, version: &str) -> Release {
    if c == 'A' { apex_for_stand_ins(version) } else { product(letter(c), version, 0) }
}

fn add_host(game: &Path) {
    write(game, "bin/d3d9.dll", b"stub bin/d3d9.dll");
    write(game, PLUGIN_HOST, b"stub RadiantPlugins");
}

fn remove_host(game: &Path) {
    for r in ["bin/d3d9.dll", PLUGIN_HOST] {
        std::fs::remove_file(path(game, r)).unwrap();
    }
    let plugins = path(game, "bin/plugins");
    if plugins.is_dir() && std::fs::read_dir(&plugins).unwrap().next().is_none() {
        std::fs::remove_dir(plugins).unwrap();
    }
}

fn state(s: &Fixture, r: &Release, game: &Path) -> State {
    s.engine
        .inspect(r, &gsi_manifest::ComponentId::new(r.name.clone()).unwrap(), &no_options(), Some(game))
        .unwrap()
        .state
}

/// Install in the order given, check each setup reopens as installed, then uninstall (in reverse unless given) and
/// require the folder exactly as before.
#[test]
fn combinations() {
    let all = ['U', 'B', 'A', 'D', 'S'];
    let mut table: Vec<(String, bool, Option<&str>)> = all.iter().map(|c| (c.to_string(), true, None)).collect();
    for i in 0..all.len() {
        for j in i + 1..all.len() {
            table.push((format!("{}{}", all[i], all[j]), true, None));
        }
    }
    table.extend([
        ("AB".to_owned(), true, None),
        ("SD".to_owned(), true, None),
        ("UBADS".to_owned(), true, None),
        ("SDABU".to_owned(), true, None),
        ("S".to_owned(), false, None),
        ("UBADS".to_owned(), true, Some("UBADS")),
    ]);
    for (order, host, uninstall_order) in table {
        let label = format!("{order} host={host} uninstall={uninstall_order:?}");
        let s = Fixture::new();
        let game = s.game("combo");
        if host {
            add_host(&game);
        }
        let before = snapshot(&game);
        let releases: Vec<(char, Release)> = order.chars().map(|c| (c, release(c, "1.0.0"))).collect();
        for (c, r) in &releases {
            s.install(r, letter(*c), &game, &no_options()).unwrap_or_else(|e| panic!("{label}: install {c}: {e}"));
        }
        for (c, r) in &releases {
            assert_eq!(state(&s, r, &game), State::Installed, "{label}: {c} reopened");
        }
        if order.contains('A') {
            let mode = s.engine.receipt(&id("apex")).unwrap().unwrap().options["mode"].clone();
            let bb_first = order.find('B').is_some_and(|b| b < order.find('A').unwrap_or(0));
            assert_eq!(mode, if bb_first { "alongside" } else { "replace" }, "{label}: Apex mode");
        }
        if order.contains('S') {
            assert_eq!(path(&game, PLUGIN).is_file(), host, "{label}: the plugin goes in only with the MTPlugins host");
        }
        let undo: String = uninstall_order.map_or_else(|| order.chars().rev().collect(), str::to_owned);
        for c in undo.chars() {
            s.uninstall(letter(c)).unwrap_or_else(|e| panic!("{label}: uninstall {c}: {e}"));
        }
        assert_eq!(diff(&before, &snapshot(&game)), "", "{label}: folder exactly as before");
    }
}

#[test]
fn stock_library_plugin_follows_the_mtplugins_host() {
    let s = Fixture::new();
    let sl = product("stocklib", "1.0.0", 0);
    let game = s.game("closed-host");
    let before = snapshot(&game);
    s.install(&sl, "stocklib", &game, &no_options()).unwrap();
    assert!(path(&game, HELPER).is_file() && !path(&game, PLUGIN).exists() && !path(&game, INI).exists());
    assert_eq!(s.engine.receipt(&id("stocklib")).unwrap().unwrap().files.len(), 1);
    assert_eq!(state(&s, &sl, &game), State::Installed);

    add_host(&game);
    assert_eq!(state(&s, &sl, &game), State::Rebuilt, "the host appears: Reinstall adds the plugin");
    s.install(&sl, "stocklib", &game, &no_options()).unwrap();
    assert!(path(&game, PLUGIN).is_file() && path(&game, INI).is_file());
    assert!(same_bytes(&path(&game, PLUGIN), &payload_bytes(&sl, PLUGIN)));
    assert_eq!(state(&s, &sl, &game), State::Installed);

    remove_host(&game);
    assert_eq!(state(&s, &sl, &game), State::Rebuilt, "the host goes: Reinstall drops the plugin");
    s.install(&sl, "stocklib", &game, &no_options()).unwrap();
    assert!(!path(&game, PLUGIN).exists() && !path(&game, INI).exists() && path(&game, HELPER).is_file());
    assert!(!path(&game, "bin/plugins/StockLibrary").exists());
    let plugins = path(&game, "bin/plugins");
    if plugins.is_dir() && std::fs::read_dir(&plugins).unwrap().next().is_none() {
        std::fs::remove_dir(plugins).unwrap(); // made by this test (the host stub), not the setup
    }
    s.uninstall("stocklib").unwrap();
    assert_eq!(diff(&before, &snapshot(&game)), "");
}

#[test]
fn dragon_replaces_nothing_and_shares_the_backups_folder() {
    let s = Fixture::new();
    let dragon = product("dragon", "1.0.0", 0);
    let game = s.game("closed-dragon");
    let before = snapshot(&game);
    s.install(&dragon, "dragon", &game, &no_options()).unwrap();
    let r = s.engine.receipt(&id("dragon")).unwrap().unwrap();
    assert!(
        r.files.iter().all(|f| !f.backed_up)
            && !path(&game, "bin/.bo3mt-backups").exists()
            && !path(&game, "bin/.gscode-backups").exists()
    );
    assert_eq!(state(&s, &dragon, &game), State::Installed);
    s.uninstall("dragon").unwrap();
    assert_eq!(diff(&before, &snapshot(&game)), "");

    let kept = path(&game, "bin/.gscode-backups/modlauncher.exe");
    write(&game, "bin/.gscode-backups/modlauncher.exe", b"a Treyarch original another product backed up");
    s.install(&dragon, "dragon", &game, &no_options()).unwrap();
    s.uninstall("dragon").unwrap();
    assert!(!path(&game, DRAGON).exists() && kept.is_file(), "another product's backup and its folder stay");
}

#[test]
fn stock_library_update_and_uninstall_keep_edited_settings() {
    let s = Fixture::new();
    let rc = product("stocklib", "1.0.0", 0);
    let next = derive(&product("stocklib", "1.0.1", 0), "1.0.1", |p, b| {
        Some(if p.ends_with(".ini") { b"[stock]\nverbose=0\nnew_key=1\n".to_vec() } else { b })
    });
    let game = s.game("closed-ini");
    add_host(&game);
    let before = snapshot(&game);
    s.install(&rc, "stocklib", &game, &no_options()).unwrap();
    let ini = path(&game, INI);
    let shipped = std::fs::read(&ini).unwrap();
    let mut mine = shipped.clone();
    mine.extend_from_slice(b"\r\n; mine\r\nverbose=1\r\n");
    std::fs::write(&ini, &mine).unwrap();

    assert_eq!(state(&s, &next, &game), State::UpdateAvailable, "an edited ini isn't a changed install");
    s.install(&next, "stocklib", &game, &no_options()).unwrap();
    assert!(same_bytes(&path(&game, HELPER), &payload_bytes(&next, HELPER)));
    assert!(same_bytes(&path(&game, PLUGIN), &payload_bytes(&next, PLUGIN)));
    assert_eq!(std::fs::read(&ini).unwrap(), mine, "ini untouched");
    assert_eq!(state(&s, &next, &game), State::Installed);
    assert_eq!(s.engine.receipt(&id("stocklib")).unwrap().unwrap().version, "1.0.1");
    s.install(&rc, "stocklib", &game, &no_options()).unwrap();
    assert_eq!(std::fs::read(&ini).unwrap(), mine, "a downgrade leaves it too");
    s.install(&next, "stocklib", &game, &no_options()).unwrap();

    let notes = s.uninstall("stocklib").unwrap();
    assert!(
        ini.is_file()
            && std::fs::read(&ini).unwrap() == mine
            && !path(&game, PLUGIN).exists()
            && !path(&game, HELPER).exists()
    );
    assert!(notes.iter().any(|n| n.contains("holds your settings")), "{notes:?}");
    s.install(&rc, "stocklib", &game, &no_options()).unwrap();
    assert_eq!(std::fs::read(&ini).unwrap(), mine, "reinstalling uses the edited ini as it is");
    std::fs::write(&ini, &shipped).unwrap();
    s.install(&next, "stocklib", &game, &no_options()).unwrap();
    s.uninstall("stocklib").unwrap();
    assert!(!ini.exists(), "never edited: everything goes");
    assert_eq!(diff(&before, &snapshot(&game)), "");
}

#[test]
fn uninstall_removes_records_and_offers_the_data() {
    let s = Fixture::new();
    let game = s.game("closed-cleanup");
    s.install(&product("dragon", "1.0.0", 0), "dragon", &game, &no_options()).unwrap();
    s.install(&product("stocklib", "1.0.0", 0), "stocklib", &game, &no_options()).unwrap();
    // What the tools write themselves: their records, the index and the link cache.
    let components = gsi_engine::record_path(&s.local, &game, "x").parent().unwrap().to_path_buf();
    for name in ["dragon", "stocklib", "blackbird"] {
        write(&components, &format!("{name}.json"), format!("{{\"id\":\"{name}\"}}").as_bytes());
    }
    let stock = s.local.join("BO3ModTools").join("stock").join(gsi_facts::install_hash(&game));
    write(&stock, "stock.db", &vec![0u8; 3 << 20]);
    write(&s.local, "Dragon/cache/x/1.bin", &[0u8; 4096]);
    let other = s.local.join("BO3ModTools/stock/0123456789abcdef");
    write(&other, "stock.db", &[0u8; 100]);

    let offer = s.engine.cleanup_offer(&id("stocklib"), &game).unwrap();
    assert!(offer.folders == vec![stock.clone()] && offer.label.contains("3 MB"), "{offer:?}");
    assert_eq!(s.engine.cleanup_offer(&id("dragon"), &game).unwrap().folders.len(), 1);
    for p in ["ultrasound", "blackbird", "apex"] {
        assert!(s.engine.cleanup_offer(&id(p), &game).is_none());
    }
    let records = || -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&components)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        v.sort();
        v
    };

    s.engine.uninstall(&id("stocklib"), false).unwrap();
    assert_eq!(records(), vec!["blackbird.json", "dragon.json"], "stocklib.json goes either way");
    assert!(stock.join("stock.db").is_file() && other.is_dir(), "unticked: the index stays");
    s.install(&product("stocklib", "1.0.0", 0), "stocklib", &game, &no_options()).unwrap();
    s.engine.uninstall(&id("stocklib"), true).unwrap();
    assert!(!stock.exists() && other.is_dir(), "ticked: this install's index goes, another install's stays");
    s.engine.uninstall(&id("dragon"), true).unwrap();
    assert!(!s.local.join("Dragon").exists());
    assert_eq!(records(), vec!["blackbird.json"]);

    // Never delete through a link.
    s.install(&product("stocklib", "1.0.0", 0), "stocklib", &game, &no_options()).unwrap();
    std::fs::create_dir_all(&stock).unwrap();
    let target = s.local.join("precious");
    write(&target, "keep.txt", &[1, 2, 3]);
    let junction = stock.join("link");
    let mk =
        std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&junction).arg(&target).output().unwrap();
    assert!(mk.status.success());
    let notes = s.engine.uninstall(&id("stocklib"), true).unwrap();
    assert!(stock.is_dir() && target.join("keep.txt").is_file(), "the folder is left alone");
    assert!(notes.iter().any(|n| n.contains("link")), "{notes:?}");
    std::fs::remove_dir(&junction).unwrap();
}

#[test]
fn dragon_in_use_updated_in_place_and_old_files() {
    let s = Fixture::new();
    let dragon = product("dragon", "1.0.0", 0);
    let game = s.game("closed-inuse");
    s.install(&dragon, "dragon", &game, &no_options()).unwrap();
    let exe = path(&game, DRAGON);
    {
        let _open = hold(&exe);
        assert!(matches!(
            s.install(&dragon, "dragon", &game, &no_options()),
            Err(gsi_engine::Error::Blocked { reason: gsi_engine::BlockReason::FileInUse, .. })
        ));
    }
    let mut newer = std::fs::read(&exe).unwrap();
    newer.extend_from_slice(&[0, 0, 0]);
    update_in_place(&game, DRAGON, &newer);
    // The stand-in's version resource is Windows', newer than 1.0.0, so it may read as newer; either way it's ours.
    assert!(
        matches!(state(&s, &dragon, &game), State::Installed | State::NewerInstalled),
        "an in-place update is still ours"
    );
    s.install(&dragon, "dragon", &game, &no_options()).unwrap();
    assert!(same_bytes(&exe, &payload_bytes(&dragon, DRAGON)) && !path(&game, "bin/dragon.exe.old").exists());
    write(&game, "bin/dragon.exe.old", &[1]);
    s.uninstall("dragon").unwrap();
    assert!(
        !exe.exists()
            && !path(&game, "bin/dragon.exe.old").exists()
            && !path(&game, "bin/.bo3mt-backups").exists()
            && !path(&game, "bin/.gscode-backups").exists()
    );
}

/// Each product's older release installed with its setup, then this release's setup over it.
#[test]
fn upgrades_from_older_releases() {
    let table: &[(char, &str, Option<&str>)] = &[
        ('U', "0.3.1", None),
        ('U', "1.0.0", None),
        ('B', "0.9.0", None),
        ('B', "0.9.2", None),
        ('A', "0.3.0", Some("replace")),
        ('A', "0.3.1", Some("alongside")),
        ('D', "0.9.0", None),
        ('S', "0.9.0", None),
    ];
    for (c, old_version, mode) in table {
        let label = format!("{c} {old_version} {mode:?}");
        let s = Fixture::new();
        let game = s.game("upgrade");
        let before = snapshot(&game);
        if *mode == Some("alongside") {
            s.install(&product("blackbird", "1.1.0", 0), "blackbird", &game, &no_options()).unwrap();
        }
        let o = mode.map_or_else(no_options, |m| options(&[("mode", m)]));
        s.install(&release(*c, old_version), letter(*c), &game, &o).unwrap();
        let rc = release(*c, "1.1.0");
        assert_eq!(state(&s, &rc, &game), State::UpdateAvailable, "{label}");
        s.install(&rc, letter(*c), &game, &no_options()).unwrap();
        assert_eq!(state(&s, &rc, &game), State::Installed, "{label}");
        if let Some(m) = mode {
            assert_eq!(
                &s.engine.receipt(&id("apex")).unwrap().unwrap().options["mode"],
                m,
                "{label}: the mode carries over"
            );
        }
        s.uninstall(letter(*c)).unwrap();
        if mode.is_some() {
            drop(s.uninstall("blackbird"));
        }
        assert_eq!(diff(&before, &snapshot(&game)), "", "{label}");
    }
}

fn v1(local: &Path, id: &str, version: &str, root: &Path, files: &str, dirs: &str) {
    let json = format!(
        r#"{{"ProductId":"{id}","Version":"{version}","Root":{root},"InstalledAt":"2026-10-01T10:00:00+01:00","Files":[{files}],"Directories":[{dirs}]}}"#,
        root = serde_json::to_string(&root.to_string_lossy()).unwrap()
    );
    write(local, &format!("gscode/installer/receipts/{id}.json"), json.as_bytes());
}

/// The developer's folder as the C# setups left it: v1 receipts from older setups, newer builds copied over by hand,
/// an Apex receipt from the old per-user installer, hand-deployed Dragon and Stock Library, and the `.pre-*` copies
/// the dev loop leaves. This release's setups install over all of it, and uninstalling brings Treyarch's files back.
#[test]
#[allow(clippy::too_many_lines)]
fn upgrade_from_a_hand_deployed_folder_with_v1_receipts() {
    let s = Fixture::new();
    let game = s.game("upgrade-deployed");
    add_host(&game);
    let us_old = product("ultrasound", "0.3.1", 0);
    let us = product("ultrasound", "1.1.0", 0);
    let bb_old = product("blackbird", "0.9.0", 0);
    let bb = product("blackbird", "1.1.0", 0);
    let apex = apex_for_stand_ins("1.1.0");
    let sha = |r: &Release, p: &str| r.hash(&rel(p)).unwrap().to_uppercase();
    let json = |p: &Path| serde_json::to_string(&p.to_string_lossy()).unwrap();

    // Ultrasound: a 0.3.1 setup (an old receipt: no backup hash), then 1.1.0 copied over by hand.
    write(&game, "sound/.gscode-backups/snd_convert.exe", &original(SND_CONVERT, 1));
    write(&game, "sound/.gscode-backups/libFLAC.dll", &original(LIBFLAC, 1));
    write(&game, SND_CONVERT, &payload_bytes(&us, SND_CONVERT));
    write(&game, "sound/snd_convert.exe.pre-stocksound", &payload_bytes(&us_old, SND_CONVERT));
    v1(
        &s.local,
        "ultrasound",
        "0.3.1",
        &game,
        &format!(
            r#"{{"Path":"sound\\snd_convert.exe","Sha256":"{}","BackedUp":true}},{{"Path":"sound\\libFLAC.dll","Sha256":"{}","BackedUp":true}}"#,
            sha(&us_old, SND_CONVERT),
            sha(&us_old, LIBFLAC)
        ),
        "",
    );
    // Blackbird: a 0.9.0 setup, then a newer build by hand.
    write(&game, "bin/.gscode-backups/modlauncher.exe", &original(LAUNCHER, 1));
    write(&game, LAUNCHER, &payload_bytes(&bb, LAUNCHER));
    write(&game, STEAM_DLL, &payload_bytes(&bb, STEAM_DLL));
    write(&game, "bin/modlauncher.exe.pre-stocklib", b"an older Blackbird kept by hand");
    let product_of = |p: &str| gsi_facts::originals::product_of(&path(&game, p));
    let (bp, bc) = product_of(LAUNCHER);
    v1(
        &s.local,
        "blackbird",
        "0.9.0",
        &game,
        &format!(
            r#"{{"Path":"bin\\modlauncher.exe","Sha256":"{}","BackedUp":true,"BackupSha256":"{}","BackupPath":"bin\\.gscode-backups\\modlauncher.exe","Product":{},"Company":{}}},{{"Path":"bin\\steam\\steam_api64.dll","Sha256":"{}","BackedUp":false}}"#,
            sha(&bb_old, LAUNCHER),
            gsi_facts::sha256_bytes(&original(LAUNCHER, 1)),
            serde_json::to_string(&bp).unwrap(),
            serde_json::to_string(&bc).unwrap(),
            sha(&bb_old, STEAM_DLL)
        ),
        &json(&game.join("bin").join("steam")),
    );
    // Apex: the old per-user install, plus a hand-deployed bin\Apex.exe with no receipt.
    let programs = s.local.join("Programs").join("gscode").join("Apex");
    write(&programs, "Apex.exe", b"apex 0.1.0");
    write(&programs, "Apex.dll", b"apex 0.1.0 dll");
    v1(
        &s.local,
        "apex",
        "0.1.0",
        &programs,
        &format!(
            r#"{{"Path":"Apex.exe","Sha256":"{}","BackedUp":false}},{{"Path":"Apex.dll","Sha256":"{}","BackedUp":false}}"#,
            gsi_facts::sha256_bytes(b"apex 0.1.0"),
            gsi_facts::sha256_bytes(b"apex 0.1.0 dll")
        ),
        "",
    );
    write(&game, APEX_EXE, &payload_bytes(&apex_for_stand_ins("0.3.0"), APEX_EXE));
    write(&game, "bin/Apex.exe.pre-stocklib", b"an older Apex kept by hand");
    // Dragon and the Stock Library by hand, with what the dev loop leaves.
    write(&game, DRAGON, &payload_bytes(&product("dragon", "0.9.0", 0), DRAGON));
    write(&game, "bin/dragon.exe.pre-carry", b"older Dragon");
    write(&game, HELPER, b"a pre-1.0 helper with no version resource");
    write(&game, "bin/stocklib/stocklib.exe.prev", b"older helper");
    write(&game, PLUGIN, b"plugin built by hand");

    // Blackbird's v1 receipt names its product, so the hand-copied build is still ours; Ultrasound 0.3.1's names none,
    // so its hand-copied snd_convert reads as replaced (as it did with the C# setup).
    let opens = |r: &Release| s.engine.inspect(r, &id(&r.name), &no_options(), Some(&game)).unwrap().state;
    assert_ne!(opens(&bb), State::Reset, "the hand-copied Blackbird is still ours");
    assert_eq!(opens(&us), State::Reset);
    s.install(&us, "ultrasound", &game, &no_options()).unwrap();
    assert!(
        s.engine.originals.is_treyarch(&path(&game, "sound/.bo3mt-backups/snd_convert.exe"), None),
        "Treyarch originals migrated to .bo3mt-backups"
    );
    assert!(
        s.engine.originals.is_treyarch(&path(&game, "sound/.bo3mt-backups/libFLAC.dll"), None),
        "libFLAC original migrated to .bo3mt-backups"
    );
    assert!(!path(&game, "sound/.gscode-backups").exists(), "empty legacy backups folder removed");
    assert!(s.local.join(format!("gscode/installer/receipts/ultrasound.json{}", gsi_engine::MIGRATED)).is_file());
    s.install(&bb, "blackbird", &game, &no_options()).unwrap();
    assert!(
        s.engine.originals.is_treyarch(&path(&game, "bin/.bo3mt-backups/modlauncher.exe"), None),
        "Blackbird original migrated to .bo3mt-backups"
    );
    assert!(!path(&game, "bin/.gscode-backups").exists(), "empty legacy bin backups folder removed");
    s.install(&apex, "apex", &game, &no_options()).unwrap();
    assert_eq!(s.engine.receipt(&id("apex")).unwrap().unwrap().options["mode"], "alongside", "Blackbird present");
    assert!(
        !programs.join("Apex.exe").exists() && !programs.join("Apex.dll").exists(),
        "the old per-user copy is removed"
    );
    let notes = s.install(&product("dragon", "1.1.0", 0), "dragon", &game, &no_options()).unwrap();
    assert!(notes.is_empty(), "an older Dragon is recognised as the same product: {notes:?}");
    let notes = s.install(&product("stocklib", "1.1.0", 0), "stocklib", &game, &no_options()).unwrap();
    assert!(notes.iter().all(|n| n.contains("isn't one of ours")), "anything else is set aside, never lost: {notes:?}");
    assert!(replaced_copy(&game, HELPER).is_some() && replaced_copy(&game, PLUGIN).is_some());

    for p in ["stocklib", "dragon", "apex", "blackbird", "ultrasound"] {
        s.uninstall(p).unwrap();
    }
    for r in [LAUNCHER, APE, SND_CONVERT, LIBFLAC] {
        assert!(same_bytes(&path(&game, r), &original(r, 1)), "Treyarch's {r} is back");
    }
    for r in [
        "bin/modlauncher.exe.pre-stocklib",
        "bin/Apex.exe.pre-stocklib",
        "bin/dragon.exe.pre-carry",
        "bin/stocklib/stocklib.exe.prev",
        "sound/snd_convert.exe.pre-stocksound",
    ] {
        assert!(path(&game, r).is_file(), "hand-made copies no receipt listed are left alone: {r}");
    }
}

/// Everything installed, then a Mod Tools verify puts Treyarch's files back.
#[test]
fn steam_verify_over_everything() {
    let s = Fixture::new();
    let game = s.game("steam-verify");
    add_host(&game);
    let rs: Vec<(char, Release)> = "UBADS".chars().map(|c| (c, release(c, "1.0.0"))).collect();
    for (c, r) in &rs {
        s.install(r, letter(*c), &game, &no_options()).unwrap();
    }
    for r in ORIGINALS {
        write(&game, r, &original(r, 2));
    }
    for (c, r) in &rs[..3] {
        let want = if *c == 'A' { State::Installed } else { State::Reset };
        assert_eq!(state(&s, r, &game), want, "{c} after the verify (Apex is alongside: APE untouched)");
    }
    for (c, r) in &rs[..3] {
        s.install(r, letter(*c), &game, &no_options()).unwrap();
    }
    assert!([DRAGON, HELPER, PLUGIN].iter().all(|r| path(&game, r).is_file()), "Steam doesn't know them");
    for c in ['A', 'B', 'U'] {
        s.uninstall(letter(c)).unwrap();
    }
    for r in [LAUNCHER, SND_CONVERT, LIBFLAC, APE] {
        assert!(same_bytes(&path(&game, r), &original(r, 2)), "{r}: the verified Treyarch file is in place");
    }
}

/// Legacy `.gscode-backups` folders stay compatible on direct uninstall and migrate to `.bo3mt-backups` on upgrade,
/// without touching another product's backup in the same folder. A legacy `gscode/setup/journal.json` also recovers.
#[test]
fn legacy_gscode_backups_migrate_and_uninstall_and_legacy_journal_recovers() {
    let s = Fixture::new();
    let game = s.game("legacy-backups-migrate");
    let bb_old = product("blackbird", "0.9.0", 0);
    let bb_new = product("blackbird", "1.0.0", 0);
    let apex_old = apex_for_stand_ins("0.9.0");
    let sha = |r: &Release, p: &str| r.hash(&rel(p)).unwrap().to_uppercase();

    // Simulate two products previously installed into bin/.gscode-backups/ with v1 receipts.
    write(&game, "bin/.gscode-backups/modlauncher.exe", &original(LAUNCHER, 1));
    write(&game, LAUNCHER, &payload_bytes(&bb_old, LAUNCHER));
    write(&game, STEAM_DLL, &payload_bytes(&bb_old, STEAM_DLL));
    v1(
        &s.local,
        "blackbird",
        "0.9.0",
        &game,
        &format!(
            r#"{{"Path":"bin\\modlauncher.exe","Sha256":"{}","BackedUp":true,"BackupSha256":"{}","BackupPath":"bin\\.gscode-backups\\modlauncher.exe"}},{{"Path":"bin\\steam\\steam_api64.dll","Sha256":"{}","BackedUp":false}}"#,
            sha(&bb_old, LAUNCHER),
            gsi_facts::sha256_bytes(&original(LAUNCHER, 1)),
            sha(&bb_old, STEAM_DLL)
        ),
        "",
    );

    write(&game, "bin/.gscode-backups/asseteditor_modtools.exe", &original(APE, 1));
    write(&game, APE, &payload_bytes(&apex_old, APEX_EXE));
    v1(
        &s.local,
        "apex",
        "0.9.0",
        &game,
        &format!(
            r#"{{"Path":"bin\\asseteditor_modtools.exe","Sha256":"{}","BackedUp":true,"BackupSha256":"{}","BackupPath":"bin\\.gscode-backups\\asseteditor_modtools.exe"}}"#,
            sha(&apex_old, APEX_EXE),
            gsi_facts::sha256_bytes(&original(APE, 1)),
        ),
        "",
    );

    // Upgrade Blackbird: its backup migrates to bin/.bo3mt-backups, while Apex's stays in bin/.gscode-backups.
    s.install(&bb_new, "blackbird", &game, &no_options()).unwrap();
    assert!(same_bytes(&path(&game, "bin/.bo3mt-backups/modlauncher.exe"), &original(LAUNCHER, 1)));
    assert!(!path(&game, "bin/.gscode-backups/modlauncher.exe").exists());
    assert!(same_bytes(&path(&game, "bin/.gscode-backups/asseteditor_modtools.exe"), &original(APE, 1)));
    let bb_receipt = s.engine.receipt(&id("blackbird")).unwrap().unwrap();
    assert_eq!(
        bb_receipt.file(&rel(LAUNCHER)).unwrap().backup_path.as_deref(),
        Some("bin/.bo3mt-backups/modlauncher.exe")
    );

    // Uninstall Apex directly while its backup is still in bin/.gscode-backups: original is restored and the now-empty
    // legacy folder is removed.
    s.uninstall("apex").unwrap();
    assert!(same_bytes(&path(&game, APE), &original(APE, 1)));
    assert!(!path(&game, "bin/.gscode-backups").exists());

    // Uninstall Blackbird: restores from bin/.bo3mt-backups and cleans up bin/.bo3mt-backups too.
    s.uninstall("blackbird").unwrap();
    assert!(same_bytes(&path(&game, LAUNCHER), &original(LAUNCHER, 1)));
    assert!(!path(&game, "bin/.bo3mt-backups").exists());

    // A leftover legacy journal under gscode/setup/journal.json is recovered and removed.
    let legacy_journal = s.local.join("gscode/setup/journal.json");
    std::fs::create_dir_all(legacy_journal.parent().unwrap()).unwrap();
    std::fs::write(&legacy_journal, r#"{"committed":false,"ops":[],"stashes":[]}"#).unwrap();
    assert!(s.engine.recover().unwrap());
    assert!(!legacy_journal.exists());
}
