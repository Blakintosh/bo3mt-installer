//! BO3 Mod Tools Setup's start-up, shared by `bo3mt-setup.exe` and the legacy `gscode-setup.exe` binary. A released
//! `<id>-setup.exe` reads the bundle appended to itself; a bare build takes `--bundle <dir>` for a dev bundle; with the
//! `chase` feature, `--story <name>` opens one of the stories instead. `BO3MT_SETUP_DATA` (or the legacy
//! `GSCODE_SETUP_DATA`) points `%LOCALAPPDATA%` (receipts, journal) at a sandbox; see [`crate::env`].

use std::path::PathBuf;
use std::sync::Arc;

use gsi_bundle::Bundle;
use titanium::prelude::*;

use crate::app::SetupApp;
use crate::env::{self, Var};
use crate::model::SetupModel;
use crate::services::Services;
use crate::view::raw;

/// The product name on message boxes.
pub const PRODUCT: &str = "BO3 Mod Tools Setup";

/// `--name value`, else the environment variable under its new or legacy name (which is how `chase launch app` passes
/// them, from chase.toml).
fn arg(name: &str, var: Var) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned().or_else(|| env::string(var))
}

fn fatal(text: &str) {
    drop(winx::message_box::show_fatal_error(PRODUCT, text));
}

/// What to open: a bundle's model and its services, or a story with none.
fn start() -> Option<(SetupModel, Option<Arc<Services>>)> {
    let bundle = arg("--bundle", env::BUNDLE);
    // A bundle wins over chase.toml's default story, so `chase launch app` can open a real one too.
    #[cfg(feature = "chase")]
    if let (None, Some(name)) = (&bundle, arg("--story", env::STORY)) {
        let Some(model) = crate::stories::story(&name) else {
            fatal(&format!("There's no story called {name}. Try one of: {}", crate::stories::NAMES.join(", ")));
            return None;
        };
        return Some((model, None));
    }
    let payload = match Bundle::embedded() {
        Ok(Some(b)) => b,
        Ok(None) => {
            let Some(dir) = bundle else {
                fatal(
                    "This setup has no bundle. Run it with --bundle <folder>, a folder holding bundle.json and its release zips.",
                );
                return None;
            };
            match Bundle::from_dir(&PathBuf::from(&dir)) {
                Ok(b) => b,
                Err(e) => {
                    fatal(&format!("Couldn't read the bundle in {dir}: {e}"));
                    return None;
                }
            }
        }
        Err(e) => {
            fatal(&format!("This setup is damaged and can't be used: {e}. Download it again."));
            return None;
        }
    };
    let services = Services::new(&payload, &env::local_app_data());
    // The first read happens in the window, off the UI thread; until then the folder reads as being looked for.
    let mut snap = services.gather(None);
    snap.game = crate::model::Game::Looking;
    let model = SetupModel::new(snap);
    Some((model, Some(services)))
}

/// Runs the setup to the end. Both binaries are this.
pub fn main() {
    // Before anything loads DirectX: never resolve native DLLs from the current folder (e.g. DXVK in a game folder).
    winx::dll_dirs::harden_dll_search().ok();
    let Some((model, services)) = start() else { return };
    titanium::app::application().run(move |cx: &mut App| {
        let theme = match arg("--theme", env::THEME).and_then(|t| ThemeId::from_name(&t)) {
            Some(t) => t,
            None if titanium::theme::system_is_dark(cx) => ThemeId::Graphite,
            None => ThemeId::Light,
        };
        titanium::init(theme, cx);
        let title = model.screen().window_title;
        let loads = services.is_some();
        let opened = titanium::app::open_window(raw::window_options(title, cx), cx, move |window, cx| {
            cx.new(|cx| {
                let mut app = SetupApp::new(model, services);
                if loads {
                    app.load(cx);
                }
                // The window comes back to the front: read the machine again.
                cx.observe_window_activation(window, |this: &mut SetupApp, window, cx| {
                    if window.is_window_active() {
                        this.refresh(cx);
                    }
                })
                .detach(); // detach: lives as long as the window
                app
            })
        });
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            let Ok((window, app)) = opened.await else {
                cx.update(|cx| {
                    fatal("Couldn't open the setup window.");
                    cx.quit();
                });
                return;
            };
            // The journal is open while a job runs: closing then would only be refused by Windows half way.
            let _ = window.update(cx, |_, window, cx| {
                let app = app.clone();
                window.on_window_should_close(cx, move |_, cx| app.read(cx).screen().can_close);
            });
            #[cfg(feature = "chase")]
            cx.update(|cx| crate::probe::start(window, app, cx));
        })
        .detach();
    });
}
