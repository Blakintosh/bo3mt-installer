//! The components the C# setup couldn't install: bo3-mt-patches' proxies and plugins, the Blak shaders and
//! TessTopology, from their real manifests with small stand-in files, applied as resolver plans. Plus the C# behaviours
//! fixed in the port (`*_fix_*` tests).

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use common::*;
use gsi_engine::{Engine, Error, Fault, Release, State};
use gsi_facts::sha256_bytes;
use gsi_manifest::{Manifest, Sha256, parse};
use gsi_resolve::{InstallRequest, Resolution, Step, resolve_install, resolve_uninstall};

const MT_PATCHES: &str = include_str!("../../gsi-manifest/tests/fixtures/mt-patches.components.json");
const BLAK_SHADERS: &str = include_str!("../../gsi-manifest/tests/fixtures/blak-shaders.components.json");
const SHADER_FILES: &str = include_str!("../../gsi-manifest/tests/fixtures/blak-shaders-0.1.0.files.txt");
const TESS_TOPOLOGY: &str = include_str!("../../gsi-manifest/tests/fixtures/tess-topology.components.json");

const JANSSON: &str = "bin/jansson64r.dll";
const JANSSON_ORIG: &str = "bin/jansson64r_orig.dll";
const ISPC: &str = "bin/ispc_texcomp64r.dll";
const ISPC_ORIG: &str = "bin/ispc_texcomp64r_orig.dll";
const TESS_SHOT: &str = "source_data/tess_shot.gdt";

fn stock(rel: &str, generation: u8) -> Vec<u8> {
    format!("stock {rel} from the Mod Tools, generation {generation}").into_bytes()
}

/// A game with the January 2020 tools (stand-ins), their stock proxied DLLs, gdtDB, and MTPlugins.
fn patch_game(s: &Fixture) -> std::path::PathBuf {
    let game = s.game("patches");
    write(&game, "bin/linker_modtools.exe", b"stand-in linker, January 2020");
    write(&game, "bin/cod2map64.exe", b"stand-in cod2map, January 2020");
    write(&game, JANSSON, &stock(JANSSON, 1));
    write(&game, ISPC, &stock(ISPC, 1));
    write(&game, "gdtDB/gdtdb.exe", b"stand-in gdtdb");
    write(&game, PLUGIN_HOST, b"stub RadiantPlugins");
    game
}

/// The real mt-patches manifest, its originals and targets pointed at the stand-ins.
fn mt_patches(version: &str, variant: u8) -> Release {
    let mut m: Manifest = parse(MT_PATCHES.as_bytes()).unwrap();
    for c in &mut m.components {
        for t in &mut c.targets {
            let tool = t.tool.as_ref().unwrap().as_str().to_owned();
            let bytes = if tool.ends_with("linker_modtools.exe") {
                b"stand-in linker, January 2020".as_slice()
            } else {
                b"stand-in cod2map, January 2020"
            };
            t.sha256 = Some(Sha256::new(sha256_bytes(bytes)).unwrap());
            t.pe_timestamp = None;
        }
        for f in &mut c.files {
            let p = f.path().unwrap().to_string();
            for o in &mut f.originals {
                o.sha256 = Sha256::new(sha256_bytes(&stock(&p, 1))).unwrap();
            }
            // A later Mod Tools build's stock file is an original too (what a verify puts back).
            if let Some(first) = f.originals.first().cloned() {
                f.originals.push(gsi_manifest::Original {
                    sha256: Sha256::new(sha256_bytes(&stock(&p, 2))).unwrap(),
                    ..first
                });
            }
        }
    }
    let files: Vec<(String, Vec<u8>)> = m
        .components
        .iter()
        .flat_map(|c| &c.files)
        .map(|f| {
            let p = f.path().unwrap().to_string();
            let bytes = format!("bo3-mt-patches {version}.{variant} {p}").into_bytes();
            (p, bytes)
        })
        .collect();
    let refs: Vec<(&str, &[u8])> = files.iter().map(|(p, b)| (p.as_str(), b.as_slice())).collect();
    zip_release("mt-patches", version, &refs, Some(&serde_json::to_string(&m).unwrap()), None)
}

fn shaders() -> Release {
    let files: Vec<(String, Vec<u8>)> = SHADER_FILES
        .lines()
        .filter(|l| !l.is_empty())
        .map(|p| (p.to_owned(), format!("shader {p}").into_bytes()))
        .collect();
    let refs: Vec<(&str, &[u8])> = files.iter().map(|(p, b)| (p.as_str(), b.as_slice())).collect();
    zip_release("blak-shaders", "0.1.0", &refs, Some(BLAK_SHADERS), None)
}

fn tess_topology() -> Release {
    let m: Manifest = parse(TESS_TOPOLOGY.as_bytes()).unwrap();
    let files: Vec<(String, Vec<u8>)> = m.components[0]
        .files
        .iter()
        .map(|f| f.path().unwrap().to_string())
        .map(|p| (p.clone(), p.into_bytes()))
        .collect();
    let refs: Vec<(&str, &[u8])> = files.iter().map(|(p, b)| (p.as_str(), b.as_slice())).collect();
    zip_release("tess-topology", "0.1.0", &refs, Some(TESS_TOPOLOGY), None)
}

fn setup(s: &mut Fixture, game: &Path) {
    for (rel, generation) in [(JANSSON, 1), (ISPC, 1), (JANSSON, 2), (ISPC, 2)] {
        s.engine.originals.vouch(&sha256_bytes(&stock(rel, generation)));
    }
    let _ = game;
}

fn plan(s: &Fixture, game: &Path, releases: &[&Release], rows: &[&str], running: &[&str]) -> Resolution {
    let (catalogue, facts) =
        s.engine.facts(game, releases, Some(running.iter().map(|r| (*r).to_owned()).collect())).unwrap();
    resolve_install(
        &catalogue,
        &facts,
        &InstallRequest {
            explicit: rows.iter().map(|r| id(r)).collect(),
            take_recommended: true,
            declined: BTreeSet::new(),
        },
    )
}

const ROWS: [&str; 3] = ["blak-frosted-glass", "blak-parallax", "blak-tessellation"];

#[test]
#[allow(clippy::too_many_lines)]
fn blak_shaders_setup_installs_patches_and_preview_then_uninstalls() {
    let mut s = Fixture::new();
    let game = patch_game(&s);
    setup(&mut s, &game);
    let (mtp, shd, tt) = (mt_patches("0.1.0", 0), shaders(), tess_topology());
    let releases = [&mtp, &shd, &tt];
    let pristine = snapshot(&game);

    let r = plan(&s, &game, &releases, &ROWS, &["Radiant_modtools.exe", "explorer.exe"]);
    assert!(r.conflicts.is_empty(), "{:?}", r.conflicts);
    assert_eq!(r.plan.writes().len(), 9);
    assert_eq!(
        r.plan.close_first,
        BTreeSet::from(["radiant_modtools.exe".to_owned()]),
        "one preflight for the whole plan"
    );
    let notes = s.engine.apply(&game, &r.plan.steps, &releases, &BTreeMap::new()).unwrap();
    assert!(notes.is_empty(), "{notes:?}");

    // The proxy pairs: the stock file under its _orig name and in .bo3mt-backups, the host in its place.
    assert!(
        same_bytes(&path(&game, JANSSON_ORIG), &stock(JANSSON, 1))
            && same_bytes(&backup_of(&game, JANSSON), &stock(JANSSON, 1))
    );
    assert!(same_bytes(&path(&game, ISPC_ORIG), &stock(ISPC, 1)));
    assert!(same_bytes(&path(&game, JANSSON), &payload_bytes(&mtp, JANSSON)));
    assert!(path(&game, TESS_SHOT).is_file() && path(&game, "bin/plugins/TessTopology/TessTopology.dll").is_file());
    assert_eq!(s.gdtdb_runs.lock().unwrap().len(), 1, "gdtDB updated once for the whole apply");
    let host = s.engine.receipt(&id("mtp-linker")).unwrap().unwrap();
    assert_eq!(host.files[0].proxy.as_ref().unwrap().orig.as_str(), JANSSON_ORIG);
    assert_eq!(host.requested_by.components, BTreeSet::from([id("mtp-linker-tessellation")]));
    assert!(!host.requested_by.user);
    for (release, component) in [
        (&mtp, "mtp-linker"),
        (&mtp, "mtp-cod2map-tess-collision"),
        (&shd, "blak-tessellation"),
        (&tt, "tess-topology"),
    ] {
        assert_eq!(
            s.engine.inspect(release, &id(component), &no_options(), Some(&game)).unwrap().state,
            State::Installed,
            "{component}"
        );
    }

    // Reopened, nothing to do: everything is kept.
    let again = plan(&s, &game, &releases, &ROWS, &[]);
    assert!(again.plan.writes().is_empty(), "{:?}", again.plan.writes());

    // A Steam verify puts the newer stock jansson back over the host: Reset, and reinstalling proxies the new one.
    write(&game, JANSSON, &stock(JANSSON, 2));
    assert_eq!(s.engine.inspect(&mtp, &id("mtp-linker"), &no_options(), Some(&game)).unwrap().state, State::Reset);
    let repair = plan(&s, &game, &releases, &ROWS, &[]);
    assert!(matches!(repair.plan.step("mtp-linker"), Some(Step::Keep { .. })), "the resolver keeps it at its version");
    s.engine.apply(&game, &repair.plan.steps, &releases, &BTreeMap::new()).unwrap();
    assert_eq!(
        s.engine.inspect(&mtp, &id("mtp-linker"), &no_options(), Some(&game)).unwrap().state,
        State::Installed,
        "and the engine repairs it"
    );
    assert!(!s.engine.receipt(&id("mtp-linker")).unwrap().unwrap().requested_by.user, "still automatic");
    assert!(same_bytes(&path(&game, JANSSON_ORIG), &stock(JANSSON, 2)), "the new stock file becomes _orig");
    assert!(same_bytes(&backup_of(&game, JANSSON), &stock(JANSSON, 2)));
    assert!(same_bytes(&path(&game, JANSSON), &payload_bytes(&mtp, JANSSON)));

    // Uninstalling the three rows takes what they pulled in, and puts the stock files back under their own names.
    let (_, facts) = s.engine.facts(&game, &releases, Some(BTreeSet::new())).unwrap();
    let u = resolve_uninstall(&facts, &ids(&ROWS));
    assert!(u.conflicts.is_empty(), "{:?}", u.conflicts);
    let notes = s.engine.apply(&game, &u.plan.steps, &releases, &BTreeMap::new()).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let mut expected = pristine.clone();
    expected.insert(key(JANSSON), sha256_bytes(&stock(JANSSON, 2)));
    assert_eq!(diff(&expected, &snapshot(&game)), "", "the folder as it was, with the verified jansson");
    assert_eq!(
        s.gdtdb_runs.lock().unwrap().len(),
        2,
        "and gdtDB again after tess_shot.gdt went (the repair left it alone)"
    );
    assert!(s.engine.store.all().unwrap().is_empty(), "no receipts left");
}

fn ids(list: &[&str]) -> BTreeSet<gsi_manifest::ComponentId> {
    list.iter().map(|s| id(s)).collect()
}

#[test]
fn frosted_glass_alone_touches_nothing_in_bin() {
    let mut s = Fixture::new();
    let game = patch_game(&s);
    setup(&mut s, &game);
    let (mtp, shd, tt) = (mt_patches("0.1.0", 0), shaders(), tess_topology());
    let before = snapshot(&game);
    let r = plan(&s, &game, &[&mtp, &shd, &tt], &["blak-frosted-glass"], &[]);
    s.engine.apply(&game, &r.plan.steps, &[&mtp, &shd, &tt], &BTreeMap::new()).unwrap();
    let changed: Vec<String> = diff(&before, &snapshot(&game)).split("; ").map(str::to_owned).collect();
    assert!(changed.iter().all(|c| c.starts_with("extra share\\raw\\")), "{changed:?}");
    assert_eq!(
        changed.iter().filter(|c| !c.ends_with('\\')).count(),
        22,
        "8 frosted glass files and the 14 shared headers"
    );
    assert!(s.gdtdb_runs.lock().unwrap().is_empty());
}

#[test]
fn another_linker_hook_is_never_replaced() {
    let mut s = Fixture::new();
    let game = patch_game(&s);
    setup(&mut s, &game);
    write(&game, JANSSON, b"someone else's linker hook");
    let mtp = mt_patches("0.1.0", 0);
    let before = snapshot(&game);
    let r = plan(&s, &game, &[&mtp, &shaders(), &tess_topology()], &["mtp-linker"], &[]);
    assert_eq!(r.conflicts[0].component.as_str(), "mtp-linker", "the resolver blocks it");
    let e = s.install(&mtp, "mtp-linker", &game, &no_options()).unwrap_err();
    assert!(matches!(e, Error::Foreign { .. }), "and so does the engine, before writing: {e}");
    assert_eq!(diff(&before, &snapshot(&game)), "");
}

/// A hook build copied in by hand (a dev build: no receipt, other bytes) is adopted when its version info names the
/// same product and company as the hook this release ships, as the C# setup took a dev build of Blackbird. Its stock
/// original is already beside it, and stays. A hook naming another product, or none (the private hook), stays foreign.
#[test]
fn proxy_fix_hand_deployed_build_of_our_hook_is_adopted() {
    let mut s = Fixture::new();
    let game = patch_game(&s);
    setup(&mut s, &game);
    let release_build = versioned("sort.exe", "mt-patches release build");
    let mtp = derive(&mt_patches("0.1.0", 0), "0.1.0", |p, b| Some(if p == ISPC { release_build.clone() } else { b }));
    write(&game, ISPC, &versioned("sort.exe", "mt-patches dev build"));
    write(&game, ISPC_ORIG, &stock(ISPC, 1));
    write(&game, JANSSON, &versioned("whoami.exe", "another program's linker hook"));
    write(&game, JANSSON_ORIG, &stock(JANSSON, 1));

    let r = plan(&s, &game, &[&mtp], &["mtp-cod2map", "mtp-linker"], &[]);
    let blocked: Vec<&str> = r.conflicts.iter().map(|c| c.component.as_str()).collect();
    assert!(!blocked.contains(&"mtp-cod2map"), "our own dev build isn't foreign: {blocked:?}");
    assert!(blocked.contains(&"mtp-linker"), "another product's hook is: {blocked:?}");

    s.install(&mtp, "mtp-cod2map", &game, &no_options()).unwrap();
    assert!(same_bytes(&path(&game, ISPC), &release_build), "the release build replaces the dev build");
    assert!(same_bytes(&path(&game, ISPC_ORIG), &stock(ISPC, 1)), "the stock original beside it is kept");
}

#[test]
fn register_writes_and_removes_a_components_record() {
    let s = Fixture::new();
    let game = s.game("register");
    let mut tt = tess_topology();
    let mut m = tt.manifest.clone();
    m.schema = "bo3mt.components/1".into();
    m.components[0].register = true;
    m.components[0].provides = vec![gsi_manifest::Capability::parse("runtime.demo@1").unwrap()];
    m.components[0].runtime = Some(
        serde_json::from_value(serde_json::json!({
        "api":1,"scope":"both","exes":["retail"],
        "dll":{"source":"bin/demo.dll","deployName":"demo.dll"},
        "loader":{"mode":"standard","rawfile":"ui/demo.lua","export":"init","phase":"early","order":1}
        }))
        .unwrap(),
    );
    m.components[0].contributes = Some(
        serde_json::from_value(serde_json::json!({
         "apex":{"api":1,"extensionDir":"bin/demo/apex"},
         "blackbird":{"api":1,"projectKey":"demo"}
        }))
        .unwrap(),
    );
    m.components[0].requires.clear();
    tt = tt.with_manifest(m);
    s.install(&tt, "tess-topology", &game, &no_options()).unwrap();
    let record = gsi_engine::record_path(&s.local, &game, "tess-topology");
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&record).unwrap()).unwrap();
    assert_eq!(json["version"], "0.1.0");
    assert_eq!(json["provides"][0], "runtime.demo@1");
    assert_eq!(json["runtime"]["dll"]["deployName"], "demo.dll");
    assert_eq!(json["contributes"]["apex"]["extensionDir"], "bin/demo/apex");
    assert_eq!(json["contributes"]["blackbird"]["projectKey"], "demo");
    let receipt = s.engine.receipt_for(&game, &id("tess-topology")).unwrap().unwrap();
    assert_eq!(receipt.manifest.unwrap().runtime, tt.manifest.components[0].runtime);
    assert_eq!(json["files"].as_array().unwrap().len(), 6);
    s.uninstall("tess-topology").unwrap();
    assert!(!record.exists() && !record.parent().unwrap().exists());
}

/// An apply stopped after any number of steps (a crash, a power cut) is rolled back on the next run: the game folder,
/// the backups and the receipts are exactly as before. The C# setup marked such an install incomplete but left every
/// file it had already swapped.
#[test]
#[ignore = "slow fault sweep: cargo xtask check"]
fn journal_fix_interrupted_apply_rolls_back_every_component() {
    let (mtp, shd, tt) = (mt_patches("0.1.0", 0), shaders(), tess_topology());
    let releases = [&mtp, &shd, &tt];
    let mut rolled_back = 0;
    for after_ops in (1..).step_by(7) {
        let mut s = Fixture::new();
        let game = patch_game(&s);
        setup(&mut s, &game);
        let r = plan(&s, &game, &releases, &ROWS, &[]);
        let before = snapshot(&game);
        let receipts_before = snapshot(&s.engine.store.dir);
        s.engine.fault = Fault { after_ops: Some(after_ops) };
        match s.engine.apply(&game, &r.plan.steps, &releases, &BTreeMap::new()) {
            Err(Error::Interrupted) => {}
            Ok(_) => break, // stepped past the last operation: the apply finished
            Err(e) => panic!("{after_ops}: {e}"),
        }
        rolled_back += 1;
        assert_ne!(diff(&before, &snapshot(&game)), "", "{after_ops}: something was written before the stop");

        let next = Engine::new(&s.local);
        assert!(next.recover().unwrap(), "{after_ops}: the next run finds the journal");
        assert_eq!(diff(&before, &snapshot(&game)), "", "{after_ops}: the old set, exactly");
        assert_eq!(diff(&receipts_before, &snapshot(&s.engine.store.dir)), "", "{after_ops}: receipts as before");
    }
    assert!(rolled_back > 20, "stopped at {rolled_back} points");
}

/// An uninstall stopped part way is rolled back too: everything stays installed.
#[test]
fn journal_fix_interrupted_uninstall_rolls_back() {
    let mut s = Fixture::new();
    let game = s.game("interrupted-uninstall");
    let us = product("ultrasound", "1.0.0", 0);
    s.install(&us, "ultrasound", &game, &no_options()).unwrap();
    let before = snapshot(&game);
    s.engine.fault = Fault { after_ops: Some(3) };
    assert!(matches!(s.engine.uninstall(&id("ultrasound"), false), Err(Error::Interrupted)));
    s.engine.fault = Fault::default();
    assert_eq!(s.engine.inspect(&us, &id("ultrasound"), &no_options(), Some(&game)).unwrap().state, State::Installed);
    assert_eq!(diff(&before, &snapshot(&game)), "");
}

/// After an app updates itself in place, the receipt is refreshed to what is there, so the resolver sees the version
/// actually installed and a setup carrying the older build keeps it (never downgrades). The C# receipt kept naming the
/// build the setup installed.
#[test]
fn receipt_fix_in_place_update_refreshes_the_receipt() {
    let s = Fixture::new();
    let game = s.game("refresh");
    let dragon = product("dragon", "1.0.0", 0);
    s.install(&dragon, "dragon", &game, &no_options()).unwrap();
    let mut newer = payload_bytes(&dragon, DRAGON);
    newer.push(9);
    update_in_place(&game, DRAGON, &newer);

    let (catalogue, facts) = s.engine.facts(&game, &[&dragon], Some(BTreeSet::new())).unwrap();
    let installed = &facts.installed[&id("dragon")];
    assert!(
        installed.version > gsi_manifest::Version::new(1, 0, 0),
        "the updated build's version: {}",
        installed.version
    );
    let r = s.engine.receipt(&id("dragon")).unwrap().unwrap();
    assert_eq!(r.files[0].sha256, sha256_bytes(&newer));
    assert_eq!(r.files[0].shipped_sha256.as_deref(), Some(dragon.hash(&rel(DRAGON)).unwrap()));

    let plan =
        resolve_install(&catalogue, &facts, &InstallRequest { explicit: ids(&["dragon"]), ..Default::default() });
    assert!(matches!(plan.plan.steps[..], [Step::Keep { .. }]), "kept, not downgraded: {:?}", plan.plan.steps);
    assert!(matches!(
        s.engine.inspect(&dragon, &id("dragon"), &no_options(), Some(&game)).unwrap().state,
        State::NewerInstalled
    ));
    s.uninstall("dragon").unwrap();
    assert!(!path(&game, DRAGON).exists() && !path(&game, "bin/dragon.exe.old").exists());
}

/// A folder one component made and another still uses goes with the last of them. The C# receipt that made it
/// dropped it, leaving it behind.
#[test]
fn folders_fix_shared_folder_goes_with_the_last_component() {
    let s = Fixture::new();
    let game = s.game("shared-folder");
    let before = snapshot(&game);
    let shd = shaders();
    s.install(&shd, "blak-shader-common", &game, &no_options()).unwrap();
    s.install(&shd, "blak-frosted-glass", &game, &no_options()).unwrap();
    s.install(&shd, "blak-parallax", &game, &no_options()).unwrap();
    assert!(path(&game, "share/raw/techsetdefs_stable/include").is_dir());
    for c in ["blak-frosted-glass", "blak-parallax", "blak-shader-common"] {
        s.uninstall(c).unwrap();
    }
    assert_eq!(diff(&before, &snapshot(&game)), "", "the include folder went with blak-parallax");
}

/// A Mod Tools verify that reset a dependency is repaired through the plan: the resolver keeps it (same version) and
/// the engine reinstalls it, still automatic. The C# setups repaired one product at a time and had no dependencies.
#[test]
fn repair_fix_keep_repairs_a_reset_dependency() {
    let mut s = Fixture::new();
    let game = patch_game(&s);
    setup(&mut s, &game);
    let (mtp, shd, tt) = (mt_patches("0.1.0", 0), shaders(), tess_topology());
    let releases = [&mtp, &shd, &tt];
    let r = plan(&s, &game, &releases, &["blak-tessellation"], &[]);
    s.engine.apply(&game, &r.plan.steps, &releases, &BTreeMap::new()).unwrap();
    write(&game, JANSSON, &stock(JANSSON, 2));
    let repair = plan(&s, &game, &releases, &["blak-tessellation"], &[]);
    assert!(matches!(repair.plan.step("mtp-linker"), Some(Step::Keep { .. })));
    s.engine.apply(&game, &repair.plan.steps, &releases, &BTreeMap::new()).unwrap();
    assert_eq!(s.engine.inspect(&mtp, &id("mtp-linker"), &no_options(), Some(&game)).unwrap().state, State::Installed);
    assert!(same_bytes(&path(&game, JANSSON_ORIG), &stock(JANSSON, 2)));
    assert!(!s.engine.receipt(&id("mtp-linker")).unwrap().unwrap().requested_by.user);
}
