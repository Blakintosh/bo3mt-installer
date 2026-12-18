//! The window's entity: the view model, the screen it last produced, and the background work each button starts.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use titanium::prelude::*;

use crate::model::layout::RowKey;
use crate::model::screen::Screen;
use crate::model::{Game, Job, SetupModel};
use crate::services::{self, Services};

pub struct SetupApp {
    pub(crate) model: SetupModel,
    pub(crate) screen: Screen,
    /// None in a story: buttons change the model and nothing runs.
    services: Option<Arc<Services>>,
    /// The running job. Never replaced while it runs: the model allows one job at a time, and the window stays open
    /// until it ends.
    work: Option<Task<()>>,
    /// Re-reading the machine (start, activation, a new folder). Replacing it drops a stale read.
    reading: Option<Task<()>>,
}

impl SetupApp {
    pub fn new(model: SetupModel, services: Option<Arc<Services>>) -> Self {
        let screen = model.screen();
        Self { model, screen, services, work: None, reading: None }
    }

    pub fn model(&self) -> &SetupModel {
        &self.model
    }

    pub fn screen(&self) -> &Screen {
        &self.screen
    }

    /// Replaces the model (a story, or a test's fixture).
    pub fn set_model(&mut self, model: SetupModel, cx: &mut Context<Self>) {
        self.model = model;
        self.sync(cx);
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        self.screen = self.model.screen();
        cx.notify();
    }

    /// Changes the model, then starts whatever job that asked for.
    fn act(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut SetupModel) -> Option<Job>) {
        let job = f(&mut self.model);
        self.sync(cx);
        if let Some(job) = job {
            self.run(job, cx);
        }
    }

    pub fn toggle(&mut self, key: &RowKey, cx: &mut Context<Self>) {
        self.act(cx, |m| {
            m.toggle(key);
            None
        });
    }

    pub fn choose(&mut self, value: &str, cx: &mut Context<Self>) {
        self.act(cx, |m| {
            m.choose(value);
            None
        });
    }

    pub fn set_remove_data(&mut self, on: bool, cx: &mut Context<Self>) {
        self.act(cx, |m| {
            m.set_remove_data(on);
            None
        });
    }

    pub fn primary(&mut self, cx: &mut Context<Self>) {
        self.act(cx, SetupModel::primary);
    }

    pub fn secondary(&mut self, cx: &mut Context<Self>) {
        self.act(cx, SetupModel::secondary);
    }

    fn game(&self) -> Option<PathBuf> {
        self.model.snapshot().game.path().map(Path::to_path_buf)
    }

    fn run(&mut self, job: Job, cx: &mut Context<Self>) {
        let Some(services) = self.services.clone() else { return };
        let game = self.game();
        self.work = Some(cx.spawn(async move |this, cx| {
            let (result, snap) = cx
                .background_spawn(async move {
                    let result = services.run(&job);
                    (result, services.gather(game.as_deref()))
                })
                .await;
            this.update(cx, |this, cx| {
                this.model.finish(result, snap);
                this.sync(cx);
            })
            .ok();
        }));
    }

    /// Reads the machine again, as when the window comes back to the front: a Mod Tools verify, a closed tool or
    /// another setup's work shows up without a button. Skipped while a job runs.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(services) = self.services.clone() else { return };
        if self.model.is_running() {
            return;
        }
        match self.model.snapshot().game {
            // The first read is still finding the game: replacing it would cancel it and read no folder at all.
            Game::Looking => return,
            // Nothing found yet: look again (the game may have been installed since), rather than re-reading nothing.
            Game::NotFound => return self.load(cx),
            _ => {}
        }
        let game = self.game();
        self.reading = Some(cx.spawn(async move |this, cx| {
            let snap = cx.background_spawn(async move { services.gather(game.as_deref()) }).await;
            this.update(cx, |this, cx| {
                this.model.refresh(snap);
                this.sync(cx);
            })
            .ok();
        }));
    }

    /// The first read: find the game, then read it.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let Some(services) = self.services.clone() else { return };
        self.reading = Some(cx.spawn(async move |this, cx| {
            let snap = cx
                .background_spawn(async move {
                    let game = services.locate();
                    services.gather(game.as_deref())
                })
                .await;
            this.update(cx, |this, cx| {
                this.model.folder_changed(snap);
                this.sync(cx);
            })
            .ok();
        }));
    }

    pub fn change_folder(&mut self, cx: &mut Context<Self>) {
        let Some(services) = self.services.clone() else { return };
        if self.model.is_running() {
            return;
        }
        let picked = titanium::app::pick_folder("Choose the Call of Duty Black Ops III folder".into(), cx);
        self.reading = Some(cx.spawn(async move |this, cx| {
            let Ok(Some(folder)) = picked.await else { return };
            let snap = cx
                .background_spawn(async move { services.choose(&folder).then(|| services.gather(Some(&folder))) })
                .await;
            this.update(cx, |this, cx| {
                match snap {
                    Some(snap) => this.model.folder_changed(snap),
                    None => this.model.folder_rejected(),
                }
                this.sync(cx);
            })
            .ok();
        }));
    }

    /// "Continue with Blackbird": stage the release for Blackbird and start it, then close. If Blackbird can't be
    /// started, the setup stays open and says why, and Install still works.
    pub fn continue_with_blackbird(&mut self, cx: &mut Context<Self>) {
        let Some(game) = self.model.start_handoff() else { return };
        self.sync(cx);
        let Some(services) = self.services.clone() else { return };
        self.reading = Some(cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { services.hand_off(&game) }).await;
            match result {
                Ok(_) => {
                    cx.update(|cx| cx.quit());
                }
                Err(e) => {
                    this.update(cx, |this, cx| {
                        this.model.handoff_failed(&e);
                        this.sync(cx);
                    })
                    .ok();
                }
            }
        }));
    }

    /// Starts this setup again as administrator and closes this one; stays open if the prompt is declined.
    pub fn restart_elevated(&mut self, cx: &mut Context<Self>) {
        self.reading = Some(cx.spawn(async move |_, cx| {
            let started = cx.background_spawn(async move { services::relaunch_elevated() }).await;
            if started {
                cx.update(|cx| cx.quit());
            }
        }));
    }
}
