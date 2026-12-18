//! T1: a single-product setup (the five products, a standalone hook) reads like the C# setup: no rows, its states
//! and copy, the folder checks, admin rights and the Apex option.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::PathBuf;

use gscode_setup::fixture::{Fixture, by, by_user};
use gscode_setup::model::screen::Tone;
use gscode_setup::model::{Game, Job, JobError};
use gsi_engine::State;

fn installed(f: Fixture) -> Fixture {
    f.receipt("ultrasound", "1.2.0", by_user())
}

#[test]
fn a_single_product_has_no_rows() {
    let s = Fixture::ultrasound().model().screen();
    assert!(s.rows_label.is_none() && s.rows.is_empty());
    assert_eq!((s.name.as_str(), s.version.as_str()), ("Ultrasound", "1.2.0"));
    assert_eq!(s.window_title, "Ultrasound setup");
    assert_eq!(s.footer.status, "Not installed");
    assert_eq!(s.footer.primary.label, "Install");
    assert!(s.footer.secondary.is_none());
    assert!(s.choice.is_none());
}

#[test]
fn needs_game_asks_for_the_folder() {
    let s = Fixture::ultrasound().game(Game::NotFound).model().screen();
    assert_eq!(s.folder.path, None);
    assert_eq!(
        s.folder.hint,
        "Black Ops III wasn't found in your Steam libraries. Choose its folder to install Ultrasound"
    );
    assert_eq!(s.folder.hint_tone, Tone::Caution);
    assert_eq!(s.footer.primary.disabled.as_deref(), Some("Choose your Black Ops III folder first"));
}

#[test]
fn a_folder_without_the_game_is_refused() {
    let mut m = Fixture::ultrasound().model();
    m.folder_rejected();
    assert_eq!(
        m.screen().folder.hint,
        "That folder doesn't contain BlackOps3.exe. Choose the Call of Duty Black Ops III folder"
    );
}

#[test]
fn no_mod_tools_waits_for_them() {
    let s = Fixture::ultrasound().game(Game::NoModTools(PathBuf::from(r"D:\BO3"))).model().screen();
    assert_eq!(s.folder.hint, "Mod Tools aren't installed in this folder. Install them from Steam first");
    assert_eq!(
        (s.footer.status.as_str(), s.footer.tone),
        ("Needs the Mod Tools, which aren't installed in this folder", Tone::Caution)
    );
    assert_eq!(s.footer.primary.disabled.as_deref(), Some("Install the Mod Tools from Steam first"));
}

#[test]
fn installed_offers_reinstall_and_uninstall() {
    let s = installed(Fixture::ultrasound()).model().screen();
    assert_eq!(s.footer.status, "Installed 1.2.0");
    assert_eq!(s.footer.primary.label, "Reinstall");
    assert!(!s.footer.primary.accent);
    assert_eq!(s.footer.secondary.as_ref().unwrap().label, "Uninstall");
}

#[test]
fn update_available() {
    let f = installed(Fixture::ultrasound())
        .state("ultrasound", State::UpdateAvailable)
        .with("ultrasound", |i| i.installed = Some("1.1.0".to_owned()));
    let s = f.model().screen();
    assert_eq!(s.footer.status, "Installed 1.1.0, 1.2.0 is ready to install");
    assert_eq!(s.footer.primary.label, "Update");
    assert!(s.footer.primary.accent);
}

#[test]
fn newer_installed_offers_a_downgrade() {
    let f = installed(Fixture::ultrasound())
        .state("ultrasound", State::NewerInstalled)
        .with("ultrasound", |i| i.installed = Some("1.3.0".to_owned()));
    let mut m = f.model();
    let s = m.screen();
    assert_eq!(s.footer.status, "Installed 1.3.0, newer than this setup's 1.2.0");
    assert_eq!(s.footer.primary.label, "Downgrade");
    assert!(!s.footer.primary.accent);
    assert!(matches!(m.primary(), Some(Job::Install { .. })), "a downgrade is the user's own install");
    assert_eq!(m.screen().footer.status, "Installing…");
}

#[test]
fn reset_by_a_mod_tools_verify() {
    let f = installed(Fixture::ultrasound())
        .state("ultrasound", State::Reset)
        .with("ultrasound", |i| i.restores = vec!["snd_convert.exe".to_owned(), "libFLAC.dll".to_owned()]);
    let s = f.model().screen();
    assert_eq!(
        s.footer.status,
        "A Mod Tools verify put snd_convert.exe and libFLAC.dll back. Reinstall to use Ultrasound again"
    );
    assert_eq!(s.footer.tone, Tone::Caution);
    assert_eq!(s.footer.primary.label, "Reinstall");
    assert!(s.footer.primary.accent, "a warning makes it the accent button");
    assert_eq!(s.replaces.as_deref(), Some("Replaces snd_convert.exe and libFLAC.dll, which uninstalling puts back."));
}

#[test]
fn reset_without_a_backup_says_files_changed() {
    let s = installed(Fixture::ultrasound()).state("ultrasound", State::Reset).model().screen();
    assert_eq!(s.footer.status, "Some of Ultrasound's files are missing or changed. Reinstall to repair it");
}

#[test]
fn incomplete_installs_again() {
    let s = installed(Fixture::ultrasound()).state("ultrasound", State::Incomplete).model().screen();
    assert_eq!(
        (s.footer.status.as_str(), s.footer.tone),
        ("The last install didn't finish. Install again to complete it", Tone::Caution)
    );
    assert_eq!(s.footer.primary.label, "Install");
}

#[test]
fn elsewhere_moves_it() {
    let f = installed(Fixture::ultrasound())
        .state("ultrasound", State::Elsewhere)
        .with("ultrasound", |i| i.root = Some(PathBuf::from(r"E:\Games\BO3")));
    let s = f.model().screen();
    assert_eq!(s.footer.status, r"Installed in E:\Games\BO3. Installing here moves it");
    assert_eq!(s.footer.primary.label, "Install");
}

#[test]
fn rebuilt_reads_as_an_update() {
    let s = installed(Fixture::ultrasound()).state("ultrasound", State::Rebuilt).model().screen();
    assert_eq!(s.footer.status, "Installed 1.2.0, a different build from this setup's 1.2.0");
    assert_eq!(s.footer.primary.label, "Update");
}

#[test]
fn unreadable_offers_a_repair() {
    let s = Fixture::ultrasound().state("ultrasound", State::Unreadable).model().screen();
    assert_eq!(
        s.footer.status,
        "Couldn't read what was installed. The originals are still in .bo3mt-backups beside each file. Repair to reinstall"
    );
    assert_eq!(s.footer.primary.label, "Repair");
    assert!(s.footer.secondary.is_none(), "there's no receipt to uninstall from");
}

#[test]
fn needs_admin_offers_a_restart_as_administrator() {
    let mut m = Fixture::ultrasound().model();
    m.primary().unwrap();
    m.finish(Err(JobError::NeedsAdmin(PathBuf::from(r"C:\Program Files\BO3\sound"))), Fixture::ultrasound().snap);
    let s = m.screen();
    assert!(s.elevate);
    assert_eq!(s.footer.status, "Not installed");
}

#[test]
fn refused_even_as_administrator_says_so() {
    let mut m = Fixture::ultrasound().elevated().model();
    m.primary().unwrap();
    m.finish(Err(JobError::NeedsAdmin(PathBuf::from(r"C:\BO3\sound"))), Fixture::ultrasound().elevated().snap);
    let s = m.screen();
    assert!(!s.elevate);
    assert_eq!(
        (s.footer.status.as_str(), s.footer.tone),
        (r"Windows refused access to C:\BO3\sound, even as administrator", Tone::Danger)
    );
}

#[test]
fn a_file_in_use_names_what_to_close() {
    let mut m = Fixture::ultrasound().model();
    m.primary().unwrap();
    m.finish(Err(JobError::InUse(PathBuf::from(r"D:\BO3\sound\snd_convert.exe"))), Fixture::ultrasound().snap);
    assert_eq!(
        m.screen().footer.status,
        "snd_convert.exe is in use. Close linker_modtools.exe and snd_convert.exe and try again"
    );
}

#[test]
fn engine_notes_show_as_a_caution() {
    let mut m = Fixture::ultrasound().model();
    m.primary().unwrap();
    m.finish(
        Ok(vec!["No original was found for sound\\libFLAC.dll".to_owned()]),
        installed(Fixture::ultrasound()).snap,
    );
    let s = m.screen();
    assert_eq!(s.footer.tone, Tone::Caution);
    assert!(!s.footer.done);
}

#[test]
fn uninstall_runs_at_once_and_reports_the_original_back() {
    let f = installed(Fixture::ultrasound()).with("ultrasound", |i| i.restores = vec!["snd_convert.exe".to_owned()]);
    let mut m = f.model();
    let Some(Job::Uninstall { remove_data, .. }) = m.secondary() else {
        panic!("Uninstall needs no review for one product")
    };
    assert!(!remove_data);
    m.finish(Ok(Vec::new()), Fixture::ultrasound().snap);
    assert_eq!(m.screen().footer.status, "Uninstalled Ultrasound. snd_convert.exe is back");
}

#[test]
fn the_cleanup_offer_rides_along_with_uninstall() {
    let mut f = installed(Fixture::ultrasound());
    f.snap.cleanup = Some("Also delete its link cache (2.1 MB)".to_owned());
    let mut m = f.model();
    assert_eq!(m.screen().cleanup, Some(("Also delete its link cache (2.1 MB)".to_owned(), false)));
    m.set_remove_data(true);
    assert!(matches!(m.secondary(), Some(Job::Uninstall { remove_data: true, .. })));
}

#[test]
fn apex_keeps_its_replace_or_alongside_choice() {
    let mut m = Fixture::apex().model();
    let s = m.screen();
    let choice = s.choice.unwrap();
    assert_eq!(
        choice.values.iter().map(|v| v.1.as_str()).collect::<Vec<_>>(),
        ["Replace Asset Property Editor", "Alongside Asset Property Editor"]
    );
    assert_eq!(choice.selected, 0, "replace unless Blackbird is there");
    m.choose("alongside");
    assert_eq!(m.screen().choice.unwrap().selected, 1);
    let Some(Job::Install { options, .. }) = m.primary() else { panic!() };
    assert_eq!(options.get("mode").map(String::as_str), Some("alongside"));
}

#[test]
fn apex_installed_the_other_way_switches() {
    let f = Fixture::apex().receipt("apex", "1.2.0", by_user()).with("apex", |i| {
        i.options.insert("mode".to_owned(), "replace".to_owned());
    });
    let mut m = f.model();
    assert_eq!(m.screen().footer.primary.label, "Reinstall");
    m.choose("alongside");
    let s = m.screen();
    assert_eq!(
        s.footer.status,
        "Installed 1.2.0 (replace asset property editor). Install to switch to alongside asset property editor"
    );
    assert_eq!(s.footer.primary.label, "Install");
}

#[test]
fn a_standalone_hook_still_needed_cant_be_uninstalled() {
    let f = Fixture::hook()
        .receipt("mtp-cod2map", "0.1.0", by(&["mtp-cod2map-tess-collision"]))
        .receipt("mtp-cod2map-tess-collision", "0.1.0", by(&["blak-tessellation"]))
        .receipt("blak-tessellation", "0.1.0", by_user())
        .state("mtp-cod2map", State::UpdateAvailable)
        .with("mtp-cod2map", |i| i.installed = Some("0.0.9".to_owned()));
    let s = f.model().screen();
    assert!(s.rows.is_empty());
    assert_eq!(s.footer.status, "Installed 0.0.9, 0.1.0 is ready to install");
    assert_eq!(s.footer.primary.label, "Update");
    let uninstall = s.footer.secondary.unwrap();
    assert_eq!(uninstall.disabled.as_deref(), Some("Bullet collision for tessellation uses it"));
    assert_eq!(s.notices.len(), 1);
    assert_eq!(s.notices[0].title, "Bullet collision for tessellation uses this map compiler hook");
}

#[test]
fn the_first_read_is_looking_for_the_game() {
    let s = Fixture::ultrasound().game(Game::Looking).model().screen();
    assert_eq!((s.folder.hint.as_str(), s.folder.hint_tone), ("Looking for Black Ops III…", Tone::Muted));
    assert_eq!(s.footer.primary.disabled.as_deref(), Some("Looking for the Black Ops III folder"));
}
