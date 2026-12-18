//! The setup's IO: finding the game, reading what's installed into a [`Snapshot`], running a [`Job`] through
//! gsi-engine, and handing a release to Blackbird. Everything here blocks; the app calls it on a background task.
//!
//! Blackbird's module manager applies plans through the same engine and journal, so every engine call here holds
//! `%LOCALAPPDATA%\BO3ModTools\setup.lock` (gsi-engine's `setup_lock`): a job takes it or reports who has it, and a
//! read waits for it, since a read first recovers the shared journal and must not roll back a write in progress.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gsi_engine::setup_lock::{self, LockError, SetupLock};
use gsi_engine::{BlockReason, Engine, Error, Options, Release, State};
use gsi_facts::locator::{self, Locate};
use gsi_resolve::{Catalogue, Facts, Offered};

use crate::model::{Bundle, Game, Inspected, Job, JobError, Snapshot};
use crate::payload::PayloadSource;

/// Built once in `main` and shared with background tasks.
pub struct Services {
    engine: Engine,
    local_app_data: PathBuf,
    releases: Vec<Release>,
    bundle: Bundle,
    /// The C# setup's settings file, which remembers the folder the user chose.
    settings: PathBuf,
    elevated: bool,
}

impl Services {
    /// `local_app_data` is `%LOCALAPPDATA%` (or a sandbox for dev runs).
    pub fn new(payload: &dyn PayloadSource, local_app_data: &Path) -> Arc<Self> {
        let releases = payload.releases();
        let primary = payload.roots().first().and_then(|root| releases.iter().find(|r| r.component(root).is_some()));
        let version = primary.map(|r| r.version.to_string()).unwrap_or_default();
        let release = primary.map(|r| r.name.clone()).unwrap_or_default();
        let bundle = Bundle {
            id: payload.bundle_id().to_owned(),
            title: payload.title().to_owned(),
            summary: payload.summary().to_owned(),
            version,
            release,
            icon: payload.icon().map(Path::to_path_buf),
            icon_name: payload.icon_name().map(str::to_owned),
            roots: payload.roots().to_vec(),
        };
        Arc::new(Self {
            engine: Engine::new(local_app_data),
            local_app_data: local_app_data.to_path_buf(),
            releases,
            bundle,
            settings: local_app_data.join("gscode").join("installer").join("settings.json"),
            elevated: is_elevated(),
        })
    }

    pub fn bundle(&self) -> &Bundle {
        &self.bundle
    }

    /// The remembered folder, else one we installed into, else the first Steam library with the game.
    pub fn locate(&self) -> Option<PathBuf> {
        let _lock = self.read_lock();
        // Roll back a pending global journal before migrating its receipts.
        if self.engine.recover().is_err() {
            return None;
        }
        let receipt_roots =
            self.engine.store.all().map(|all| all.into_iter().map(|r| r.root).collect()).unwrap_or_default();
        Locate {
            remembered: locator::remembered(&self.settings),
            receipt_roots,
            steam_libraries: locator::steam_libraries(),
        }
        .find()
    }

    /// Remembers a folder the user chose. Returns false when it isn't the game's.
    pub fn choose(&self, folder: &Path) -> bool {
        if !locator::is_game_folder(folder) {
            return false;
        }
        // Not remembering only costs the user a pick next time.
        drop(locator::remember(&self.settings, folder));
        true
    }

    /// Everything the model needs about `game`, read now.
    pub fn gather(&self, game: Option<&Path>) -> Snapshot {
        let _lock = self.read_lock();
        let refs: Vec<&Release> = self.releases.iter().collect();
        let status = match game {
            None => Game::NotFound,
            Some(g) if !locator::is_game_folder(g) => Game::NotGame(g.to_path_buf()),
            Some(g) if !locator::has_mod_tools(g) => Game::NoModTools(g.to_path_buf()),
            Some(g) => Game::Ready(g.to_path_buf()),
        };
        let (catalogue, facts) = match status.path() {
            Some(g) => self.engine.facts(g, &refs, None).unwrap_or_else(|_| (catalogue_of(&refs), Facts::default())),
            None => (catalogue_of(&refs), Facts::default()),
        };
        let single = self.bundle.roots.len() == 1;
        let mut inspected = BTreeMap::new();
        let mut cleanup = None;
        let mut option_defaults = Options::new();
        for release in &self.releases {
            for c in release.components() {
                let is_root = self.bundle.roots.first() == Some(&c.id);
                let options = match status.path() {
                    Some(g) if single && is_root => {
                        option_defaults = gsi_engine::defaults(c, g);
                        self.engine.options_for(c, g).unwrap_or_default()
                    }
                    _ => Options::new(),
                };
                let found = match self.engine.inspect(release, &c.id, &options, status.path()) {
                    Ok(i) => inspected_of(i),
                    Err(_) => Inspected::new(State::Unreadable),
                };
                if single && is_root && found.has_receipt() {
                    cleanup =
                        found.root.as_deref().and_then(|root| self.engine.cleanup_offer(&c.id, root)).map(|o| o.label);
                }
                if !matches!(found.state, State::NotInstalled | State::NeedsGame) {
                    inspected.insert(c.id.clone(), found);
                }
            }
        }
        let blackbird = matches!(status, Game::Ready(_)) && status.path().is_some_and(gsi_facts::blackbird);
        Snapshot {
            blackbird,
            bundle: self.bundle.clone(),
            game: status,
            catalogue,
            facts,
            inspected,
            elevated: self.elevated,
            cleanup,
            option_defaults,
        }
    }

    /// Runs a job to the end: the journal is committed (or rolled back) when this returns.
    pub fn run(&self, job: &Job) -> Result<Vec<String>, JobError> {
        let _lock = self.write_lock()?;
        let refs: Vec<&Release> = self.releases.iter().collect();
        let result = match job {
            Job::Apply { game, steps, options } => self.engine.apply(game, steps, &refs, options),
            Job::Install { game, id, options } => {
                let release = self
                    .releases
                    .iter()
                    .find(|r| r.component(id).is_some())
                    .ok_or_else(|| JobError::Other(format!("this setup doesn't carry {id}")))?;
                self.engine.install(release, id, game, options)
            }
            Job::Uninstall { game, id, remove_data } => match game {
                Some(root) => self.engine.uninstall_from(root, id, *remove_data),
                None => self.engine.uninstall(id, *remove_data),
            },
        };
        result.map_err(job_error)
    }
}

impl Services {
    /// The writer lock, now or not at all: Blackbird (or another setup) installing means this job doesn't start.
    fn write_lock(&self) -> Result<SetupLock, JobError> {
        write_lock(&self.local_app_data)
    }

    /// The lock for a read, waiting out a write in progress. A lock that can't be opened (a read-only sandbox) doesn't
    /// stop the read: it only ever guards against another writer.
    fn read_lock(&self) -> Option<SetupLock> {
        setup_lock::acquire(&self.local_app_data).ok()
    }

    /// The release this setup is for (the one carrying its first root).
    pub fn primary_release(&self) -> Option<&Release> {
        let root = self.bundle.roots.first()?;
        self.releases.iter().find(|r| r.component(root).is_some())
    }

    /// "Continue with Blackbird": copies the primary release zip to `BO3ModTools\handoff` and starts Blackbird's
    /// `modlauncher.exe --install-module <zip>` from `game`. Returns the zip handed over.
    pub fn hand_off(&self, game: &Path) -> Result<PathBuf, String> {
        let release = self.primary_release().ok_or_else(|| "this setup carries no release to hand over".to_owned())?;
        if !crate::handoff::offered(gsi_facts::blackbird(game), &release.name) {
            return Err("Blackbird isn't the launcher in this folder any more".to_owned());
        }
        crate::handoff::run(&self.local_app_data, game, release).map_err(|e| e.to_string())
    }
}

/// `%LOCALAPPDATA%\BO3ModTools\setup.lock`, taken for a job.
pub fn write_lock(local_app_data: &Path) -> Result<SetupLock, JobError> {
    setup_lock::try_acquire(local_app_data).map_err(|e| match e {
        LockError::Busy => JobError::Busy,
        LockError::Io(e) => JobError::Other(format!("couldn't open the setup lock: {e}")),
    })
}

fn catalogue_of(releases: &[&Release]) -> Catalogue {
    Catalogue::new(releases.iter().flat_map(|r| {
        r.components().map(|c| Offered { version: r.version.clone(), component: c.clone() }).collect::<Vec<_>>()
    }))
}

fn inspected_of(i: gsi_engine::Inspection) -> Inspected {
    let restores = i
        .receipt
        .as_ref()
        .map(|r| {
            r.files
                .iter()
                .filter(|f| f.backed_up || f.proxy.is_some())
                .map(|f| crate::model::copy::file_name(&f.path))
                .collect()
        })
        .unwrap_or_default();
    Inspected {
        state: i.state,
        installed: i.installed_version,
        root: i.receipt.as_ref().map(|r| r.root.clone()),
        restores,
        options: i.receipt.map(|r| r.options).unwrap_or_default(),
    }
}

fn job_error(e: Error) -> JobError {
    match e {
        Error::Blocked { reason: BlockReason::FileInUse, path } => JobError::InUse(path),
        Error::Blocked { reason: BlockReason::NeedsAdmin, path } => JobError::NeedsAdmin(path),
        Error::Foreign { path, .. } => JobError::Foreign(path),
        other => JobError::Other(other.to_string()),
    }
}

/// Suppresses a console window when spawning a helper command from this GUI subsystem exe.
#[cfg(windows)]
fn no_window(cmd: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW)
}

#[cfg(not(windows))]
fn no_window(cmd: &mut std::process::Command) -> &mut std::process::Command {
    cmd
}

/// Whether this process runs elevated: its token carries the High (or System) mandatory level. Read once at start.
fn is_elevated() -> bool {
    let mut cmd = std::process::Command::new("whoami");
    cmd.arg("/groups");
    no_window(&mut cmd)
        .output()
        .map(|o| {
            let text = String::from_utf8_lossy(&o.stdout);
            text.contains("S-1-16-12288") || text.contains("S-1-16-16384")
        })
        .unwrap_or(false)
}

/// Starts this exe again elevated, with the same arguments. Returns false when the UAC prompt was declined.
pub fn relaunch_elevated() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let quote = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let args: Vec<String> = std::env::args().skip(1).map(|a| quote(&format!("\"{a}\""))).collect();
    let mut script = format!("Start-Process -FilePath {} -Verb RunAs", quote(&exe.to_string_lossy()));
    if !args.is_empty() {
        script.push_str(&format!(" -ArgumentList {}", args.join(",")));
    }
    let mut cmd = std::process::Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    no_window(&mut cmd).status().is_ok_and(|s| s.success())
}
