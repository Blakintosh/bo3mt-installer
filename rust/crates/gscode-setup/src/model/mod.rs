//! The view model: a [`Snapshot`] of the machine plus what the user changed, turned into a [`Screen`], and the
//! [`Job`] each button starts. No IO and no GPUI, so every state is tested without a window (T1).

pub mod copy;
mod footer;
pub mod layout;
pub mod plan;
mod rows;
pub mod screen;
pub mod snapshot;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use gsi_engine::{Options, State};
use gsi_manifest::ComponentId;
use gsi_resolve::Step;

use layout::{Layout, RowKey};
use plan::{Planned, RowTick};
use screen::{Activity, Row, Screen, Tick, Tone};
pub use snapshot::{Bundle, Game, Inspected, Snapshot};

/// What a button asks the engine to do, run off the UI thread.
#[derive(Debug, Clone, PartialEq)]
pub enum Job {
    /// A resolver plan, in order (installs, updates, removals, repairs).
    Apply {
        game: PathBuf,
        steps: Vec<Step>,
        options: BTreeMap<ComponentId, Options>,
    },
    /// The single product, as the user's own choice: install, reinstall, repair, downgrade or switch its option.
    Install {
        game: PathBuf,
        id: ComponentId,
        options: Options,
    },
    Uninstall {
        game: Option<PathBuf>,
        id: ComponentId,
        remove_data: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    Install,
    Update,
    Reinstall,
    Repair,
    Downgrade,
    Change,
    Uninstall,
}

impl JobKind {
    fn doing(self) -> &'static str {
        match self {
            Self::Install | Self::Downgrade => "Installing",
            Self::Update => "Updating",
            Self::Reinstall => "Reinstalling",
            Self::Repair => "Repairing",
            Self::Change => "Applying changes",
            Self::Uninstall => "Uninstalling",
        }
    }

    /// The row status while a component's step runs.
    fn working(self) -> &'static str {
        match self {
            Self::Uninstall => "Removing",
            Self::Update => "Updating",
            _ => "Installing",
        }
    }
}

/// Why a job stopped. Nothing was changed: the engine rolls back, or never started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobError {
    InUse(PathBuf),
    NeedsAdmin(PathBuf),
    Foreign(PathBuf),
    /// `BO3ModTools\setup.lock` is held: Blackbird or another setup is installing or removing something.
    Busy,
    Other(String),
}

/// What the footer says when a job can't take the setup lock.
pub const BUSY_MESSAGE: &str =
    "Blackbird or another setup is installing or removing something. Wait for it to finish, then try again";

/// What the engine reports while it applies. It reports only the end today (see the report's engine gaps); the
/// model already draws per-row progress from these.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    Started(ComponentId),
    Finished(ComponentId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Running {
    kind: JobKind,
    /// The components the job writes, in order.
    order: Vec<ComponentId>,
    done: BTreeSet<ComponentId>,
    working: Option<ComponentId>,
    busy: BTreeSet<String>,
    done_message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Phase {
    Idle,
    /// The uninstall notice is up, waiting for Uninstall or Cancel.
    Reviewing,
    Running(Box<Running>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    Done(String),
    Notes(String),
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct SetupModel {
    snap: Snapshot,
    layout: Layout,
    changed: BTreeMap<RowKey, bool>,
    /// The single product's option, once the user picks one.
    option: Option<String>,
    remove_data: bool,
    phase: Phase,
    outcome: Option<Outcome>,
    needs_elevation: bool,
    folder_error: Option<String>,
    /// "Continue with Blackbird" was clicked and Blackbird is being started.
    handing_off: bool,
}

impl SetupModel {
    pub fn new(snap: Snapshot) -> Self {
        let layout = Layout::new(&snap.catalogue, &snap.bundle.roots);
        Self {
            snap,
            layout,
            changed: BTreeMap::new(),
            option: None,
            remove_data: false,
            phase: Phase::Idle,
            outcome: None,
            needs_elevation: false,
            folder_error: None,
            handing_off: false,
        }
    }

    pub fn snapshot(&self) -> &Snapshot {
        &self.snap
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn is_running(&self) -> bool {
        matches!(self.phase, Phase::Running(_))
    }

    /// The machine was read again (the window came back to the front). A finished job's message stays until what's
    /// installed changes underneath it.
    pub fn refresh(&mut self, snap: Snapshot) {
        if self.is_running() {
            return;
        }
        if snap.inspected != self.snap.inspected || snap.facts != self.snap.facts {
            self.outcome = None;
        }
        self.snap = snap;
    }

    /// A different game folder: start over from its defaults.
    pub fn folder_changed(&mut self, snap: Snapshot) {
        self.changed.clear();
        self.option = None;
        self.outcome = None;
        self.folder_error = None;
        self.needs_elevation = false;
        self.phase = Phase::Idle;
        self.snap = snap;
    }

    /// The picked folder isn't the game's.
    pub fn folder_rejected(&mut self) {
        self.folder_error =
            Some("That folder doesn't contain BlackOps3.exe. Choose the Call of Duty Black Ops III folder".to_owned());
    }

    pub fn toggle(&mut self, key: &RowKey) {
        if self.is_running() {
            return;
        }
        let Some(t) = self.ticks().get(key).cloned() else { return };
        if t.tick.can_toggle() {
            self.changed.insert(key.clone(), !t.tick.is_on());
            self.outcome = None;
            self.phase = Phase::Idle;
        }
    }

    pub fn choose(&mut self, value: &str) {
        if !self.is_running() {
            self.option = Some(value.to_owned());
            self.outcome = None;
        }
    }

    /// Whether "Continue with Blackbird" is offered: Blackbird is the launcher in a ready game folder, this setup
    /// isn't Blackbird's own, and nothing is running. It's never the only way: Install stays.
    pub fn handoff_offered(&self) -> bool {
        !self.is_running()
            && self.snap.game.is_ready()
            && crate::handoff::offered(self.snap.blackbird, &self.snap.bundle.release)
    }

    pub fn is_handing_off(&self) -> bool {
        self.handing_off
    }

    /// "Continue with Blackbird": the game folder to hand over to, when it's offered and not already under way.
    pub fn start_handoff(&mut self) -> Option<PathBuf> {
        if !self.handoff_offered() || self.handing_off {
            return None;
        }
        self.handing_off = true;
        self.outcome = None;
        self.snap.game.path().map(PathBuf::from)
    }

    /// Blackbird couldn't be started: say why and stay open, so the user can still install here.
    pub fn handoff_failed(&mut self, error: &str) {
        self.handing_off = false;
        self.outcome = Some(Outcome::Failed(format!(
            "Couldn't open Blackbird: {error}. You can still install {} here",
            self.snap.bundle.title
        )));
    }

    pub fn set_remove_data(&mut self, on: bool) {
        self.remove_data = on;
    }

    pub(crate) fn ticks(&self) -> BTreeMap<RowKey, RowTick> {
        plan::ticks(&self.snap, &self.layout, &self.changed)
    }

    pub fn planned(&self) -> Planned {
        plan::plan(&self.snap, &self.layout, &self.ticks())
    }

    fn root(&self) -> Option<&ComponentId> {
        self.layout.features.first().map(|f| &f.id)
    }

    /// The single product's option values as they'd install now.
    fn options(&self) -> Options {
        let mut out = Options::new();
        let Some(root) = self.root() else { return out };
        let Some(decl) = self.snap.catalogue.get(root).and_then(|o| o.component.options.first()) else { return out };
        let recorded = self.snap.inspected.get(root).and_then(|i| i.options.get(&decl.id));
        let value = self
            .option
            .clone()
            .or_else(|| recorded.cloned())
            .or_else(|| self.snap.option_defaults.get(&decl.id).cloned())
            .or_else(|| decl.values.first().cloned());
        if let Some(v) = value {
            out.insert(decl.id.clone(), v);
        }
        out
    }

    /// The primary button.
    pub fn primary(&mut self) -> Option<Job> {
        let screen = self.screen();
        if !screen.footer.primary.enabled() {
            return None;
        }
        let game = self.snap.game.path()?.to_path_buf();
        if self.layout.is_single() {
            let id = self.root()?.clone();
            let kind = match screen.footer.primary.label.as_str() {
                "Update" => JobKind::Update,
                "Reinstall" => JobKind::Reinstall,
                "Repair" => JobKind::Repair,
                "Downgrade" => JobKind::Downgrade,
                _ => JobKind::Install,
            };
            let busy = self.busy_of(std::slice::from_ref(&id));
            self.start(kind, vec![id.clone()], busy);
            return Some(Job::Install { game, id, options: self.options() });
        }
        let planned = match self.phase {
            Phase::Reviewing => plan::uninstall_all(&self.snap, &self.layout),
            _ => self.planned(),
        };
        let kind = match (&self.phase, footer::multi_label(self, &planned).0) {
            (Phase::Reviewing, _) => JobKind::Uninstall,
            (_, "Install") => JobKind::Install,
            (_, "Update") => JobKind::Update,
            (_, "Repair") => JobKind::Repair,
            _ => JobKind::Change,
        };
        let order: Vec<ComponentId> = planned
            .steps
            .iter()
            .filter(|s| !matches!(s, Step::Keep { .. }) || self.needs_repair(s.id()))
            .map(|s| s.id().clone())
            .collect();
        self.start(kind, order, planned.busy.clone());
        Some(Job::Apply { game, steps: planned.steps, options: BTreeMap::new() })
    }

    /// The secondary button: Uninstall, or Cancel while the uninstall notice is up.
    pub fn secondary(&mut self) -> Option<Job> {
        let screen = self.screen();
        if !screen.footer.secondary.as_ref().is_some_and(|a| a.enabled()) {
            return None;
        }
        self.outcome = None;
        match self.phase {
            Phase::Reviewing => {
                self.phase = Phase::Idle;
                None
            }
            Phase::Running(_) => None,
            Phase::Idle if self.layout.is_single() => {
                let id = self.root()?.clone();
                let busy = self.busy_of(std::slice::from_ref(&id));
                self.start(JobKind::Uninstall, vec![id.clone()], busy);
                Some(Job::Uninstall {
                    game: self
                        .snap
                        .inspected
                        .get(&id)
                        .and_then(|i| i.root.clone())
                        .or_else(|| self.snap.game.path().map(PathBuf::from)),
                    id,
                    remove_data: self.snap.cleanup.is_some() && self.remove_data,
                })
            }
            Phase::Idle => {
                self.phase = Phase::Reviewing;
                None
            }
        }
    }

    pub fn needs_repair(&self, id: &ComponentId) -> bool {
        matches!(self.snap.state(id), State::Reset | State::Incomplete)
    }

    fn busy_of(&self, ids: &[ComponentId]) -> BTreeSet<String> {
        ids.iter().filter_map(|id| self.snap.catalogue.get(id)).flat_map(|o| o.component.busy.iter().cloned()).collect()
    }

    fn start(&mut self, kind: JobKind, order: Vec<ComponentId>, busy: BTreeSet<String>) {
        let done_message = footer::done_message(self, kind);
        let working = order.first().cloned();
        self.outcome = None;
        self.needs_elevation = false;
        self.phase =
            Phase::Running(Box::new(Running { kind, order, done: BTreeSet::new(), working, busy, done_message }));
    }

    pub fn progress(&mut self, event: Progress) {
        let Phase::Running(r) = &mut self.phase else { return };
        match event {
            Progress::Started(id) => r.working = Some(id),
            Progress::Finished(id) => {
                r.done.insert(id.clone());
                if r.working.as_ref() == Some(&id) {
                    r.working = r.order.iter().find(|c| !r.done.contains(*c)).cloned();
                }
            }
        }
    }

    /// The job ended (the journal committed or rolled back) and the machine was read again.
    pub fn finish(&mut self, result: Result<Vec<String>, JobError>, snap: Snapshot) {
        let Phase::Running(running) = std::mem::replace(&mut self.phase, Phase::Idle) else { return };
        self.snap = snap;
        self.option = None;
        self.outcome = Some(match result {
            Ok(notes) if notes.is_empty() => {
                self.changed.clear();
                Outcome::Done(running.done_message.clone())
            }
            Ok(notes) => {
                self.changed.clear();
                Outcome::Notes(notes.join(". "))
            }
            Err(JobError::InUse(path)) => {
                let file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                let close: Vec<&str> = running.busy.iter().map(String::as_str).collect();
                let close = if close.is_empty() { "the Mod Tools".to_owned() } else { copy::and_list(&close) };
                Outcome::Failed(format!("{file} is in use. Close {close} and try again"))
            }
            Err(JobError::NeedsAdmin(path)) => {
                if self.snap.elevated {
                    Outcome::Failed(format!("Windows refused access to {}, even as administrator", path.display()))
                } else {
                    self.needs_elevation = true;
                    return;
                }
            }
            Err(JobError::Foreign(path)) => Outcome::Failed(format!(
                "Another program's file is at {}. It's kept as it is, so nothing was changed",
                path.display()
            )),
            Err(JobError::Busy) => Outcome::Failed(BUSY_MESSAGE.to_owned()),
            Err(JobError::Other(e)) => Outcome::Failed(format!("Couldn't finish: {e}")),
        });
    }

    pub fn screen(&self) -> Screen {
        footer::screen(self)
    }

    /// The rows while a job runs: what it writes, in order, each with its own progress.
    fn running_rows(&self, r: &Running) -> Vec<Row> {
        let ticks = self.ticks();
        let planned = self.planned();
        let mut rows: Vec<(usize, Row)> = Vec::new();
        for row in rows::rows(&self.snap, &self.layout, &ticks, &planned) {
            let members = self.layout.members(&row.key);
            let Some(first) = r.order.iter().position(|c| members.contains(c)) else { continue };
            let mine: Vec<&ComponentId> = r.order.iter().filter(|c| members.contains(c)).collect();
            let (status, tone, activity) = if mine.iter().all(|c| r.done.contains(*c)) {
                ("Done".to_owned(), Tone::Positive, Activity::Done)
            } else if mine.iter().any(|c| r.working.as_ref() == Some(*c)) {
                (r.kind.working().to_owned(), Tone::Accent, Activity::Working)
            } else {
                ("Waiting".to_owned(), Tone::Muted, Activity::Waiting)
            };
            // While it runs, a row is only what it is: its summary, not why its box was fixed.
            let id = members.first().cloned();
            let caption =
                id.and_then(|id| self.snap.catalogue.get(&id).map(|o| o.component.summary.clone())).unwrap_or_default();
            rows.push((
                first,
                Row {
                    depth: 0,
                    tick: Tick::None,
                    dim: false,
                    caption,
                    status,
                    tone,
                    activity,
                    fixed_reason: None,
                    ..row
                },
            ));
        }
        rows.sort_by_key(|(i, _)| *i);
        rows.into_iter().map(|(_, r)| r).collect()
    }
}
