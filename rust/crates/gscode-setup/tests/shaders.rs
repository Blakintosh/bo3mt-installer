//! T1: the Blak Shaders setup in each mockup state, from facts to rows, notices, status and buttons.

#![allow(clippy::unwrap_used, clippy::panic)]

use gscode_setup::fixture::{Fixture, by, by_user, id};
use gscode_setup::model::layout::RowKey;
use gscode_setup::model::screen::{Activity, NoticeLine, Row, Screen, Tick, Tone};
use gscode_setup::model::{Job, Progress};

fn row<'a>(s: &'a Screen, title: &str) -> &'a Row {
    s.rows.iter().find(|r| r.title.starts_with(title)).unwrap_or_else(|| {
        let titles: Vec<&str> = s.rows.iter().map(|r| r.title.as_str()).collect();
        panic!("no row {title}; rows: {titles:?}")
    })
}

fn feature(s: &str) -> RowKey {
    RowKey::Feature(id(s))
}

const TESS: &str = "Tessellation";
const COLLISION: &str = "Bullet collision";
const LINKER: &str = "Stock linker support";
const PREVIEW: &str = "Preview in Radiant";
const PARALLAX: &str = "Parallax";
const GLASS: &str = "Frosted glass";
const COMMON: &str = "Shared shader headers";

#[test]
fn fresh_install_ticks_every_shader_with_its_requirements_under_tessellation() {
    let s = Fixture::shaders().model().screen();
    let titles: Vec<&str> = s.rows.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Tessellation",
            "Bullet collision for tessellation",
            "Stock linker support for tessellation",
            "Preview in Radiant and APE",
            "Parallax",
            "Frosted glass",
            "Shared shader headers"
        ]
    );
    assert_eq!(row(&s, TESS).tick, Tick::On);
    assert_eq!(row(&s, COLLISION).tick, Tick::FixedOn);
    assert!(row(&s, COLLISION).caption.contains("Required. Adds the map compiler hook."));
    assert_eq!(row(&s, LINKER).tick, Tick::On);
    assert!(row(&s, LINKER).caption.contains("Adds the linker hook."));
    assert_eq!(row(&s, PREVIEW).tick, Tick::On);
    assert_eq!(row(&s, PARALLAX).tick, Tick::FixedOn, "Tessellation builds on Parallax");
    assert!(row(&s, PARALLAX).caption.contains("Tessellation builds on it"));
    assert_eq!(row(&s, GLASS).tick, Tick::On);
    assert_eq!(row(&s, COMMON).tick, Tick::FixedOn);
    assert!(s.rows.iter().all(|r| r.status == "Installs"), "{:?}", s.rows);
    assert_eq!(s.rows.iter().filter(|r| r.depth == 1).count(), 3);
    assert_eq!((s.footer.status.as_str(), s.footer.tone), ("Not installed", Tone::Muted));
    assert_eq!(s.footer.primary.label, "Install");
    assert!(s.footer.primary.enabled());
    assert!(s.footer.secondary.is_none());
    assert!(s.notices.is_empty());
    assert_eq!(s.folder.hint, "Mod Tools found");
}

#[test]
fn frosted_glass_only_leaves_the_mod_tools_alone() {
    let mut m = Fixture::shaders().model();
    m.toggle(&feature("blak-tessellation"));
    let s = m.screen();
    assert_eq!(row(&s, PARALLAX).tick, Tick::On, "Parallax is a free choice once Tessellation is off");
    for sub in [COLLISION, LINKER, PREVIEW] {
        assert_eq!(row(&s, sub).tick, Tick::FixedOff);
        assert!(row(&s, sub).dim);
        assert_eq!(row(&s, sub).status, "");
    }
    m.toggle(&feature("blak-parallax"));
    let s = m.screen();
    assert_eq!(row(&s, GLASS).status, "Installs");
    assert_eq!(row(&s, COMMON).status, "Installs");
    assert_eq!(row(&s, PARALLAX).status, "");
    assert_eq!(s.footer.status, "Installs 2 components. The Mod Tools aren't changed");
}

#[test]
fn dragon_present_leaves_the_stock_linker_plugin_unticked() {
    let m = Fixture::shaders().dragon().model();
    let s = m.screen();
    let linker = row(&s, LINKER);
    assert_eq!(linker.tick, Tick::Off);
    assert!(linker.dim);
    assert!(linker.caption.starts_with("Not required: Dragon is installed."), "{}", linker.caption);
    assert_eq!(linker.status, "Skipped");
    let planned = m.planned();
    assert!(planned.step(&id("mtp-linker-tessellation")).is_none());
    assert!(planned.step(&id("blak-tessellation")).is_some());
    assert_eq!(s.footer.status, "Not installed");
}

#[test]
fn ticking_the_linker_plugin_with_dragon_installs_it() {
    let mut m = Fixture::shaders().dragon().model();
    m.toggle(&RowKey::Sub { feature: id("blak-tessellation"), provider: id("mtp-linker-tessellation") });
    let planned = m.planned();
    assert!(planned.step(&id("mtp-linker-tessellation")).is_some());
    assert!(planned.step(&id("mtp-linker")).is_some(), "the host comes with it");
}

#[test]
fn another_linker_hook_is_kept_and_its_row_steps_aside() {
    let m = Fixture::shaders().dragon().foreign_linker_hook().model();
    let s = m.screen();
    let linker = row(&s, LINKER);
    assert_eq!(linker.tick, Tick::FixedOff);
    assert!(linker.caption.contains(r"bin\jansson64r.dll"), "{}", linker.caption);
    assert!(linker.caption.contains("Not required: Dragon is installed."));
    assert_eq!(linker.status, "Skipped");
    assert_eq!(row(&s, TESS).status, "Installs");
    assert!(m.planned().step(&id("mtp-linker")).is_none());
}

#[test]
fn another_linker_hook_without_dragon_blocks_tessellation() {
    let s = Fixture::shaders().foreign_linker_hook().model().screen();
    let tess = row(&s, TESS);
    assert_eq!(tess.tick, Tick::FixedOff);
    assert_eq!((tess.status.as_str(), tess.tone), ("Can't install", Tone::Caution));
    assert!(tess.caption.contains(r"bin\jansson64r.dll"), "{}", tess.caption);
    assert_eq!(s.footer.status, "Installs Parallax and Frosted glass only");
}

#[test]
fn unticking_the_linker_plugin_without_dragon_says_what_tessellation_needs() {
    let mut m = Fixture::shaders().model();
    m.toggle(&RowKey::Sub { feature: id("blak-tessellation"), provider: id("mtp-linker-tessellation") });
    let s = m.screen();
    let tess = row(&s, TESS);
    assert_eq!(tess.status, "Can't install");
    assert!(tess.caption.contains("Stock linker support for tessellation or Dragon"), "{}", tess.caption);
}

#[test]
fn mtplugins_missing_turns_the_preview_into_a_pointer() {
    let s = Fixture::shaders().without_mtplugins().model().screen();
    let preview = row(&s, PREVIEW);
    assert_eq!(preview.tick, Tick::FixedOff);
    assert_eq!((preview.status.as_str(), preview.tone), ("Needs MTPlugins", Tone::Caution));
    assert!(preview.caption.starts_with("Needs MTPlugins, which isn't installed in this folder."));
    assert_eq!(row(&s, TESS).status, "Installs");
    assert_eq!(s.footer.status, "Not installed");
}

#[test]
fn mod_tools_updated_holds_tessellation_back_and_installs_the_rest() {
    let m = Fixture::shaders().tools_updated().model();
    let s = m.screen();
    let tess = row(&s, TESS);
    assert_eq!(tess.tick, Tick::FixedOff);
    assert_eq!((tess.status.as_str(), tess.tone), ("Not compatible", Tone::Caution));
    assert!(tess.caption.contains("linker_modtools.exe and cod2map64.exe builds"), "{}", tess.caption);
    assert_eq!(row(&s, PARALLAX).tick, Tick::On);
    assert_eq!(row(&s, GLASS).status, "Installs");
    assert_eq!(s.notices.len(), 1);
    assert_eq!(s.notices[0].tone, Tone::Caution);
    assert_eq!(s.notices[0].title, "The Mod Tools have changed since this setup was made");
    assert_eq!((s.footer.status.as_str(), s.footer.tone), ("Installs Parallax and Frosted glass only", Tone::Caution));
    assert!(s.footer.primary.enabled());
    let planned = m.planned();
    assert!(planned.step(&id("mtp-linker")).is_none() && planned.step(&id("mtp-cod2map")).is_none());
}

#[test]
fn the_tools_running_is_one_message_naming_each() {
    let s = Fixture::shaders().running(&["linker_modtools.exe", "cod2map64.exe"]).model().screen();
    assert_eq!(s.footer.tone, Tone::Danger);
    assert!(s.footer.status.contains("linker_modtools.exe"), "{}", s.footer.status);
    assert!(s.footer.status.contains("cod2map64.exe"));
    assert!(s.footer.status.ends_with("are running. Close them and try again"));
}

#[test]
fn installing_reports_per_row_and_keeps_the_window_open() {
    let mut m = Fixture::shaders().model();
    let Some(Job::Apply { steps, .. }) = m.primary() else { panic!("Install starts an apply") };
    assert_eq!(steps.len(), 9);
    let s = m.screen();
    assert_eq!(s.rows_label.as_deref(), Some("Installing"));
    assert!(!s.can_close);
    assert_eq!(s.footer.primary.label, "Installing…");
    assert!(!s.footer.primary.enabled());
    assert!(s.footer.secondary.is_none());
    assert!(s.rows.iter().all(|r| r.tick == Tick::None && r.depth == 0));
    assert_eq!(s.footer.status, "Installing 1 of 9 components…");
    assert_eq!(s.rows[0].title, COMMON, "leaves first");
    assert_eq!(s.rows[0].activity, Activity::Working);

    m.progress(Progress::Finished(id("blak-shader-common")));
    let s = m.screen();
    assert_eq!((row(&s, COMMON).status.as_str(), row(&s, COMMON).tone), ("Done", Tone::Positive));
    assert_eq!(s.footer.status, "Installing 2 of 9 components…");
    assert!(s.rows.iter().any(|r| r.activity == Activity::Waiting));
    assert!(m.primary().is_none(), "one job at a time");
}

#[test]
fn a_finished_install_says_so_and_frees_the_window() {
    let mut m = Fixture::shaders().model();
    m.primary().unwrap();
    m.finish(
        Ok(Vec::new()),
        Fixture::shaders().installed(&["blak-tessellation", "blak-parallax", "blak-frosted-glass"]).snap,
    );
    let s = m.screen();
    assert!(s.can_close);
    assert_eq!(
        (s.footer.status.as_str(), s.footer.tone, s.footer.done),
        ("Installed Blak Shaders 0.1.0", Tone::Positive, true)
    );
    assert_eq!(row(&s, TESS).status, "Installed 0.1.0");
    assert_eq!(s.footer.secondary.as_ref().map(|a| a.label.as_str()), Some("Uninstall"));
}

fn all_installed() -> Fixture {
    Fixture::shaders().installed(&["blak-tessellation", "blak-parallax", "blak-frosted-glass"])
}

#[test]
fn removing_one_shader_keeps_the_headers_another_uses() {
    let mut m = all_installed().model();
    let s = m.screen();
    assert_eq!(s.footer.primary.label, "Apply changes");
    assert!(!s.footer.primary.enabled(), "nothing to change yet");
    m.toggle(&feature("blak-frosted-glass"));
    let s = m.screen();
    assert_eq!((row(&s, GLASS).status.as_str(), row(&s, GLASS).tone), ("Removes", Tone::Caution));
    assert_eq!(row(&s, COMMON).status, "Kept: Parallax and Tessellation use it");
    assert_eq!(row(&s, TESS).status, "Installed 0.1.0");
    assert_eq!(row(&s, COLLISION).status, "Installed");
    assert_eq!((s.footer.status.as_str(), s.footer.tone), ("Installed Blak Shaders 0.1.0", Tone::Positive));
    assert_eq!(s.footer.secondary.as_ref().unwrap().label, "Uninstall");
    assert_eq!(s.footer.primary.label, "Apply changes");
    assert!(s.footer.primary.enabled());
    let Some(Job::Apply { steps, .. }) = m.primary() else { panic!() };
    assert!(
        steps
            .iter()
            .any(|st| matches!(st, gsi_resolve::Step::Remove { id: c, .. } if c.as_str() == "blak-frosted-glass"))
    );
    assert!(
        !steps
            .iter()
            .any(|st| matches!(st, gsi_resolve::Step::Remove { id: c, .. } if c.as_str() == "blak-shader-common"))
    );
}

#[test]
fn uninstall_review_lists_what_goes_and_what_stays() {
    let f = all_installed().receipt("mtp-linker", "0.1.0", by_user());
    let mut m = f.model();
    assert!(m.secondary().is_none(), "Uninstall opens the review first");
    let s = m.screen();
    assert!(s.rows_label.is_none() && s.rows.is_empty());
    assert_eq!(s.notices.len(), 1);
    let n = &s.notices[0];
    assert_eq!((n.tone, n.title.as_str()), (Tone::Accent, "Uninstall Blak Shaders?"));
    let items: Vec<&str> = n
        .body
        .iter()
        .filter_map(|l| match l {
            NoticeLine::Item(t) => Some(t.as_str()),
            NoticeLine::Text(_) => None,
        })
        .collect();
    for gone in [TESS, PARALLAX, GLASS, COMMON, "Bullet collision for tessellation", "Preview in Radiant and APE"] {
        assert!(items.contains(&gone), "{gone} in {items:?}");
    }
    assert!(items.contains(&"Linker hook 0.1.0, which you installed with its own setup"), "{items:?}");
    assert_eq!(s.footer.secondary.as_ref().unwrap().label, "Cancel");
    assert_eq!(s.footer.primary.label, "Uninstall");

    let Some(Job::Apply { steps, .. }) = m.primary() else { panic!("Uninstall applies the removal") };
    assert!(steps.iter().all(|st| matches!(st, gsi_resolve::Step::Remove { .. })));
    assert!(!steps.iter().any(|st| st.id().as_str() == "mtp-linker"));
    assert_eq!(m.screen().rows_label.as_deref(), Some("Removing"));
}

#[test]
fn cancel_closes_the_review() {
    let mut m = all_installed().model();
    m.secondary();
    m.secondary();
    let s = m.screen();
    assert!(s.notices.is_empty());
    assert_eq!(s.rows.len(), 7);
}

#[test]
fn the_review_names_the_treyarch_file_that_comes_back() {
    let f = all_installed().with("mtp-cod2map", |i| i.restores = vec!["ispc_texcomp64r.dll".to_owned()]);
    let mut m = f.model();
    m.secondary();
    let s = m.screen();
    assert!(
        s.notices[0]
            .body
            .contains(&NoticeLine::Text("Treyarch's ispc_texcomp64r.dll goes back where it was.".to_owned())),
        "{:?}",
        s.notices[0].body
    );
}

#[test]
fn an_update_reads_as_one() {
    let f = Fixture::shaders().receipt("blak-shader-common", "0.0.9", by(&["blak-frosted-glass"])).receipt(
        "blak-frosted-glass",
        "0.0.9",
        by_user(),
    );
    let s = f.model().screen();
    assert_eq!(row(&s, GLASS).status, "Updates to 0.1.0");
    assert_eq!(row(&s, GLASS).tone, Tone::Accent);
    assert_eq!(s.footer.status, "Installed 0.0.9, 0.1.0 is ready to install");
    assert_eq!(row(&s, TESS).tick, Tick::Off, "what wasn't installed starts unticked");
    assert_eq!(s.footer.primary.label, "Update");
}

#[test]
fn a_verify_reset_reads_as_a_repair() {
    let f = all_installed()
        .state("mtp-cod2map", gsi_engine::State::Reset)
        .with("mtp-cod2map", |i| i.restores = vec!["ispc_texcomp64r.dll".to_owned()]);
    let s = f.model().screen();
    assert_eq!(row(&s, COLLISION).status, "Installed");
    assert_eq!(s.footer.tone, Tone::Caution);
    assert_eq!(s.footer.status, "A Mod Tools verify put ispc_texcomp64r.dll back. Repair to use Blak Shaders again");
    assert_eq!(s.footer.primary.label, "Repair");
    assert!(s.footer.primary.enabled());
}

#[test]
fn a_component_still_needed_by_something_else_stays_with_a_note() {
    let f = all_installed().receipt("tess-topology", "0.1.0", by_user());
    let mut m = f.model();
    m.toggle(&feature("blak-tessellation"));
    m.toggle(&feature("blak-parallax"));
    let s = m.screen();
    assert!(s.notices.iter().any(|n| n.title == "Tessellation stays installed"), "{:?}", s.notices);
}

#[test]
fn without_a_folder_nothing_reads_as_incompatible() {
    let mut f = Fixture::shaders().game(gscode_setup::model::Game::NotFound);
    f.snap.facts = gsi_resolve::Facts::default();
    let s = f.model().screen();
    assert_eq!(row(&s, TESS).tick, Tick::On);
    assert!(s.notices.is_empty());
    assert_eq!(s.footer.status, "Not installed");
    assert_eq!(s.footer.primary.disabled.as_deref(), Some("Choose your Black Ops III folder first"));
}
