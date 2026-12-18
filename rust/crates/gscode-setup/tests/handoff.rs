//! "Continue with Blackbird" and the shared setup lock: when the offer shows (and when it's suppressed), what the
//! action stages and starts, and a job refused while Blackbird or another setup holds `BO3ModTools\setup.lock`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Write as _;
use std::path::{Path, PathBuf};

use gscode_setup::fixture::{Fixture, id};
use gscode_setup::handoff;
use gscode_setup::model::screen::Tone;
use gscode_setup::model::{BUSY_MESSAGE, Game, Job, JobError};
use gscode_setup::payload::{DevFolder, PayloadSource};
use gscode_setup::services::Services;
use gsi_engine::Options;

// --- the offer ---------------------------------------------------------------------------------------------------

#[test]
fn blackbird_in_the_folder_offers_the_handoff_beside_install() {
    let s = Fixture::apex().blackbird().model().screen();
    let h = s.handoff.expect("offered");
    assert_eq!(h.action.label, "Continue with Blackbird");
    assert!(h.action.enabled() && !h.action.accent);
    assert_eq!(h.title, "Blackbird is installed in this folder");
    assert!(h.body.contains("Apex"));
    // Non-blocking: Install is still the primary button, and still works.
    assert_eq!(s.footer.primary.label, "Install");
    assert!(s.footer.primary.enabled());
}

#[test]
fn no_blackbird_no_offer() {
    assert!(Fixture::apex().model().screen().handoff.is_none());
    assert!(Fixture::ultrasound().model().screen().handoff.is_none());
}

#[test]
fn blackbirds_own_setup_never_offers_it() {
    let m = Fixture::ultrasound().blackbird().as_release("blackbird").model();
    assert!(!m.handoff_offered());
    assert!(m.screen().handoff.is_none());
}

#[test]
fn no_offer_without_a_ready_game_folder() {
    let f = || Fixture::apex().blackbird();
    assert!(f().game(Game::NotFound).model().screen().handoff.is_none());
    assert!(f().game(Game::NoModTools(PathBuf::from(r"D:\BO3"))).model().screen().handoff.is_none());
}

#[test]
fn no_offer_while_a_job_runs() {
    let mut m = Fixture::apex().blackbird().model();
    assert!(m.primary().is_some());
    assert!(m.screen().handoff.is_none());
    assert_eq!(m.start_handoff(), None);
}

#[test]
fn starting_the_handoff_names_the_folder_and_waits() {
    let mut m = Fixture::apex().blackbird().model();
    let game = m.start_handoff().expect("a folder");
    assert_eq!(Some(game.as_path()), m.snapshot().game.path());
    assert!(m.is_handing_off());
    let h = m.screen().handoff.unwrap();
    assert_eq!(h.action.label, "Opening Blackbird…");
    assert!(!h.action.enabled());
    // A second click does nothing.
    assert_eq!(m.start_handoff(), None);
}

#[test]
fn a_failed_handoff_stays_open_and_install_still_works() {
    let mut m = Fixture::apex().blackbird().model();
    m.start_handoff().unwrap();
    m.handoff_failed("modlauncher.exe isn't there");
    let s = m.screen();
    assert_eq!(s.footer.tone, Tone::Danger);
    assert_eq!(
        s.footer.status,
        "Couldn't open Blackbird: modlauncher.exe isn't there. You can still install Apex here"
    );
    assert_eq!(s.handoff.unwrap().action.label, "Continue with Blackbird");
    assert!(matches!(m.primary(), Some(Job::Install { .. })));
}

#[test]
fn a_busy_lock_reads_as_blackbird_or_another_setup() {
    let mut m = Fixture::ultrasound().model();
    m.primary();
    m.finish(Err(JobError::Busy), Fixture::ultrasound().snap);
    let s = m.screen();
    assert_eq!(s.footer.status, BUSY_MESSAGE);
    assert_eq!(s.footer.tone, Tone::Danger);
    assert!(s.footer.primary.enabled(), "try again once it's done");
}

// --- the services ------------------------------------------------------------------------------------------------

const MANIFEST: &str = r#"{ "schema": "gscode.components/0", "release": "demo", "repo": "x/demo",
  "components": [{ "id": "demo", "name": "Demo", "summary": "A demo.", "files": [{ "path": "bin/demo.dll" }] }] }"#;

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut out);
    for (name, bytes) in entries {
        z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(bytes).unwrap();
    }
    z.finish().unwrap();
    out.into_inner()
}

/// A `bo3mt.bundle/0` folder carrying demo 1.0.0.
fn demo_bundle(dir: &Path) -> (DevFolder, Vec<u8>) {
    let bytes = zip(&[("demo.json", MANIFEST.as_bytes()), ("bin/demo.dll", b"dll")]);
    std::fs::write(dir.join("demo-1.0.0-win-x64.zip"), &bytes).unwrap();
    let json = format!(
        r#"{{ "schema": "bo3mt.bundle/0", "id": "demo", "title": "Demo", "summary": "A demo setup.",
            "roots": ["demo"], "releases": [{{ "file": "demo-1.0.0-win-x64.zip", "sha256": "{}" }}] }}"#,
        gsi_facts::sha256_bytes(&bytes)
    );
    std::fs::write(dir.join("bundle.json"), json).unwrap();
    (DevFolder::open(dir).unwrap(), bytes)
}

/// A fake game folder: `BlackOps3.exe`, and `bin\modlauncher.exe` as `launcher` when given.
fn game(dir: &Path, launcher: Option<&Path>) -> PathBuf {
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    std::fs::write(dir.join("BlackOps3.exe"), b"MZ").unwrap();
    std::fs::write(dir.join("bin").join("linker_modtools.exe"), b"MZ").unwrap();
    if let Some(exe) = launcher {
        std::fs::copy(exe, dir.join("bin").join("modlauncher.exe")).unwrap();
    }
    dir.to_path_buf()
}

#[test]
fn a_job_is_refused_while_blackbird_holds_the_setup_lock() {
    let bundle = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let (payload, _) = demo_bundle(bundle.path());
    let services = Services::new(&payload, local.path());
    // Blackbird's Manager::lock, as it holds it during an install.
    std::fs::create_dir_all(local.path().join("BO3ModTools")).unwrap();
    let blackbird = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(local.path().join("BO3ModTools").join("setup.lock"))
        .unwrap();
    blackbird.try_lock().unwrap();
    let job = Job::Install { game: game(folder.path(), None), id: id("demo"), options: Options::new() };
    assert_eq!(services.run(&job), Err(JobError::Busy));
    assert!(!folder.path().join("bin").join("demo.dll").exists(), "nothing was written");
    // Once Blackbird lets go, the same job runs.
    drop(blackbird);
    assert_ne!(services.run(&job), Err(JobError::Busy));
    // And the setup let go of it when the job ended.
    assert!(gsi_engine::setup_lock::try_acquire(local.path()).is_ok());
}

#[test]
fn the_snapshot_says_whether_blackbird_is_there() {
    let bundle = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let (payload, _) = demo_bundle(bundle.path());
    let services = Services::new(&payload, local.path());
    assert_eq!(services.bundle().release, "demo");
    let g = game(folder.path(), Some(Path::new(r"C:\Windows\System32\whoami.exe")));
    // A launcher that isn't Blackbird's, in a folder that is otherwise ready.
    let snap = services.gather(Some(&g));
    assert!(snap.game.is_ready());
    assert!(!snap.blackbird);
    assert!(!services.gather(None).blackbird);
}

#[test]
fn the_handoff_is_refused_without_blackbird_and_stages_nothing() {
    let bundle = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let (payload, _) = demo_bundle(bundle.path());
    let services = Services::new(&payload, local.path());
    let g = game(folder.path(), None);
    assert!(services.hand_off(&g).is_err());
    assert!(!handoff::handoff_dir(local.path()).exists());
}

#[test]
fn the_handoff_stages_the_verified_zip_and_starts_the_launcher_with_it() {
    let bundle = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let (payload, bytes) = demo_bundle(bundle.path());
    let release = payload.releases().remove(0);
    // whoami.exe stands in for Blackbird: it starts, rejects the switch and exits, touching nothing.
    let g = game(folder.path(), Some(Path::new(r"C:\Windows\System32\whoami.exe")));
    let zip = handoff::run(local.path(), &g, &release).unwrap();
    assert_eq!(zip, local.path().join("BO3ModTools").join("handoff").join("demo-1.0.0.zip"));
    assert_eq!(std::fs::read(&zip).unwrap(), bytes);
    assert_eq!(gsi_facts::sha256_file(&zip).unwrap(), gsi_facts::sha256_bytes(&bytes));
    let (exe, args) = handoff::command(&g, &zip);
    assert_eq!(exe, g.join("bin").join("modlauncher.exe"));
    assert_eq!(args, vec![std::ffi::OsString::from("--install-module"), zip.clone().into_os_string()]);
}

#[test]
fn a_launcher_that_is_missing_leaves_the_staged_zip_and_reports_it() {
    let bundle = tempfile::tempdir().unwrap();
    let local = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let (payload, _) = demo_bundle(bundle.path());
    let release = payload.releases().remove(0);
    let g = game(folder.path(), None);
    let err = handoff::run(local.path(), &g, &release).unwrap_err();
    assert!(err.to_string().contains("modlauncher.exe"), "{err}");
}
