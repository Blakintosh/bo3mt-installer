//! One story per mockup state, and one per C# setup state, over the fixtures: `bo3mt-setup --story <name>`, or
//! `chase set story <name>` in a running debug build. Nothing runs in a story; its buttons only change the model.

use std::path::PathBuf;

use gsi_engine::State;

use crate::fixture::{Fixture, by, by_user, id};
use crate::model::layout::RowKey;
use crate::model::{Game, JobError, Progress, SetupModel};

const SHADERS: [&str; 3] = ["blak-tessellation", "blak-parallax", "blak-frosted-glass"];

pub const NAMES: &[&str] = &[
    "fresh",
    "frosted-glass-only",
    "dragon",
    "other-linker-hook",
    "no-mtplugins",
    "tools-updated",
    "tools-running",
    "installing",
    "removing-one",
    "uninstall-review",
    "hook-still-needed",
    "product",
    "needs-game",
    "needs-admin",
    "reset",
    "incomplete",
    "elsewhere",
    "rebuilt",
    "unreadable",
    "newer-installed",
    "apex",
    "blackbird-handoff",
    "setup-busy",
];

pub fn story(name: &str) -> Option<SetupModel> {
    let feature = |s: &str| RowKey::Feature(id(s));
    Some(match name {
        "fresh" => Fixture::shaders().model(),
        "blackbird-handoff" => Fixture::apex().blackbird().model(),
        "setup-busy" => {
            let mut m = Fixture::ultrasound().model();
            m.primary();
            m.finish(Err(JobError::Busy), Fixture::ultrasound().snap);
            m
        }
        "frosted-glass-only" => {
            let mut m = Fixture::shaders().model();
            m.toggle(&feature("blak-tessellation"));
            m.toggle(&feature("blak-parallax"));
            m
        }
        "dragon" => Fixture::shaders().dragon().model(),
        "other-linker-hook" => Fixture::shaders().dragon().foreign_linker_hook().model(),
        "no-mtplugins" => Fixture::shaders().without_mtplugins().model(),
        "tools-updated" => Fixture::shaders().tools_updated().model(),
        "tools-running" => Fixture::shaders().running(&["linker_modtools.exe", "cod2map64.exe"]).model(),
        "installing" => {
            let mut m = Fixture::shaders().model();
            m.primary();
            for done in ["blak-shader-common", "mtp-cod2map", "mtp-cod2map-tess-collision", "mtp-linker"] {
                m.progress(Progress::Finished(id(done)));
            }
            m
        }
        "removing-one" => {
            let mut m = Fixture::shaders().installed(&SHADERS).model();
            m.toggle(&feature("blak-frosted-glass"));
            m
        }
        "uninstall-review" => {
            let f = Fixture::shaders()
                .installed(&SHADERS)
                .receipt("mtp-linker", "0.1.0", by_user())
                .with("mtp-cod2map", |i| i.restores = vec!["ispc_texcomp64r.dll".to_owned()]);
            let mut m = f.model();
            m.secondary();
            m
        }
        "hook-still-needed" => Fixture::hook()
            .receipt("mtp-cod2map", "0.1.0", by(&["mtp-cod2map-tess-collision"]))
            .receipt("mtp-cod2map-tess-collision", "0.1.0", by(&["blak-tessellation"]))
            .receipt("blak-tessellation", "0.1.0", by_user())
            .state("mtp-cod2map", State::UpdateAvailable)
            .with("mtp-cod2map", |i| i.installed = Some("0.0.9".to_owned()))
            .model(),
        "product" => Fixture::ultrasound().model(),
        "needs-game" => Fixture::ultrasound().game(Game::NotFound).model(),
        "needs-admin" => {
            let mut m = Fixture::ultrasound().model();
            m.primary();
            m.finish(
                Err(JobError::NeedsAdmin(PathBuf::from(
                    r"C:\Program Files (x86)\Steam\steamapps\common\Call of Duty Black Ops III\sound",
                ))),
                Fixture::ultrasound().snap,
            );
            m
        }
        "reset" => installed_ultrasound()
            .state("ultrasound", State::Reset)
            .with("ultrasound", |i| i.restores = vec!["snd_convert.exe".to_owned(), "libFLAC.dll".to_owned()])
            .model(),
        "incomplete" => installed_ultrasound().state("ultrasound", State::Incomplete).model(),
        "elsewhere" => installed_ultrasound()
            .state("ultrasound", State::Elsewhere)
            .with("ultrasound", |i| {
                i.root = Some(PathBuf::from(r"E:\SteamLibrary\steamapps\common\Call of Duty Black Ops III"))
            })
            .model(),
        "rebuilt" => installed_ultrasound().state("ultrasound", State::Rebuilt).model(),
        "unreadable" => Fixture::ultrasound().state("ultrasound", State::Unreadable).model(),
        "newer-installed" => installed_ultrasound()
            .state("ultrasound", State::NewerInstalled)
            .with("ultrasound", |i| i.installed = Some("1.3.0".to_owned()))
            .model(),
        "apex" => Fixture::apex().model(),
        _ => return None,
    })
}

fn installed_ultrasound() -> Fixture {
    Fixture::ultrasound().receipt("ultrasound", "1.2.0", by_user())
}
