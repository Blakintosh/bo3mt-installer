//! The engine: applies a resolver plan (install, upgrade, keep, remove) to a game folder in one journalled pass, with
//! one preflight across the whole plan.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use gsi_facts::Originals;
use gsi_facts::originals::product_of;
use gsi_manifest::{Component, ComponentId, FileEntry, FileSpec, RelPath};
use gsi_resolve::{Catalogue, Facts, Installed, Offered, RequestedBy, Step};

use crate::cleanup;
use crate::fsops::{BlockReason, inside, paths_equal, preflight};
use crate::inspect::{State, version_of_receipt};
use crate::install::{Prepared, save};
use crate::journal::{Fault, Journal, is_interrupted, recover};
use crate::layout::{Options, effective, targets};
use crate::receipt::{Receipt, Store};
use crate::release::Release;

#[derive(Debug)]
pub enum Error {
    /// Raised before anything is written, so a blocked apply changes nothing.
    Blocked {
        reason: BlockReason,
        path: PathBuf,
    },
    /// Someone else's file is where a proxy goes (another linker hook). Never replaced.
    Foreign {
        path: PathBuf,
        owner: Option<String>,
    },
    Io {
        context: String,
        error: std::io::Error,
    },
    Invalid(String),
    /// The test fault fired: the apply stopped as if the machine lost power. The journal is left for the next run.
    Interrupted,
}

impl Error {
    pub(crate) fn io(context: String, error: std::io::Error) -> Self {
        if is_interrupted(&error) { Self::Interrupted } else { Self::Io { context, error } }
    }

    pub(crate) fn blocked(reason: BlockReason, path: &Path) -> Self {
        Self::Blocked { reason, path: path.to_path_buf() }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Blocked { reason, path } => write!(f, "{reason:?}: {}", path.display()),
            Self::Foreign { path, owner } => {
                write!(f, "another program's file is at {} ({})", path.display(), owner.as_deref().unwrap_or("unnamed"))
            }
            Self::Io { context, error } => write!(f, "{context}: {error}"),
            Self::Invalid(s) => f.write_str(s),
            Self::Interrupted => f.write_str("interrupted"),
        }
    }
}

impl std::error::Error for Error {}

/// Runs `gdtDB\gdtdb.exe /update` in a game folder.
pub type GdtdbRunner = Box<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;

pub struct Engine {
    pub local_app_data: PathBuf,
    pub store: Store,
    pub originals: Originals,
    /// Test hook: stop after this many journalled operations.
    pub fault: Fault,
    pub gdtdb: GdtdbRunner,
    /// Unix seconds.
    pub clock: fn() -> u64,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// The real gdtDB update: the only program the engine runs, and no manifest can name another.
pub fn run_gdtdb(root: &Path) -> Result<(), String> {
    let exe = root.join("gdtDB").join("gdtdb.exe");
    if !exe.is_file() {
        return Err(format!("{} isn't there", exe.display()));
    }
    let status =
        std::process::Command::new(&exe).arg("/update").current_dir(root).status().map_err(|e| e.to_string())?;
    if status.success() { Ok(()) } else { Err(format!("gdtdb.exe /update exited with {status}")) }
}

impl Engine {
    pub fn new(local_app_data: &Path) -> Self {
        Self {
            local_app_data: local_app_data.to_path_buf(),
            store: Store::new(local_app_data),
            originals: Originals::new(),
            fault: Fault::default(),
            gdtdb: Box::new(run_gdtdb),
            clock: now,
        }
    }

    fn journal_path(&self) -> PathBuf {
        self.local_app_data.join(crate::setup_lock::SHARED_DIR).join("journal.json")
    }

    fn legacy_journal_path(&self) -> PathBuf {
        self.local_app_data.join("gscode").join("setup").join("journal.json")
    }

    /// Finishes or rolls back an apply an earlier run didn't complete. Every operation starts with this.
    pub fn recover(&self) -> Result<bool, Error> {
        let legacy = recover(&self.legacy_journal_path(), &self.store)
            .map_err(|e| Error::io("recovering the legacy journal".to_owned(), e))?;
        let current =
            recover(&self.journal_path(), &self.store).map_err(|e| Error::io("recovering the journal".to_owned(), e))?;
        Ok(legacy || current)
    }

    pub fn receipt(&self, id: &ComponentId) -> Result<Option<Receipt>, Error> {
        self.store.load(id).map_err(|e| Error::io("reading a receipt".to_owned(), e))
    }

    pub fn receipt_for(&self, root: &Path, id: &ComponentId) -> Result<Option<Receipt>, Error> {
        let read = |e| Error::io("reading a receipt".to_owned(), e);
        if let Some(r) = self.store.load_for(root, id).map_err(read)? {
            return Ok(Some(r));
        }
        // Follow a moved Steam library only if a single previous location vanished.
        let mut candidates = self.store.for_component(id).map_err(read)?.into_iter().filter(|r| !r.root.is_dir());
        if let Some(mut r) = candidates.next()
            && candidates.next().is_none()
        {
            self.rebase(&mut r, Some(root))?;
            if paths_equal(&r.root, root) {
                return Ok(Some(r));
            }
        }
        Ok(None)
    }

    /// The options `component` would install with in `root` if the user changes nothing.
    pub fn options_for(&self, component: &Component, root: &Path) -> Result<Options, Error> {
        let recorded = self.receipt_for(root, &component.id)?.map(|r| r.options);
        Ok(effective(component, root, &Options::new(), recorded.as_ref()))
    }

    /// Installs (or updates, repairs, switches the options of) one component, as the user's own choice.
    pub fn install(
        &self,
        release: &Release,
        id: &ComponentId,
        root: &Path,
        options: &Options,
    ) -> Result<Vec<String>, Error> {
        let step =
            Step::Install { id: id.clone(), version: release.version.clone(), requested_by: RequestedBy::user() };
        let opts = BTreeMap::from([(id.clone(), options.clone())]);
        self.apply(root, &[step], &[release], &opts)
    }

    /// Uninstalls one component; `remove_data` also deletes the index or cache it built.
    pub fn uninstall(&self, id: &ComponentId, remove_data: bool) -> Result<Vec<String>, Error> {
        self.recover()?;
        let Some(r) = self.receipt(id)? else { return Ok(Vec::new()) };
        self.uninstall_from(&r.root, id, remove_data)
    }

    /// Remove only the component owned by this game installation.
    pub fn uninstall_from(&self, root: &Path, id: &ComponentId, remove_data: bool) -> Result<Vec<String>, Error> {
        self.recover()?;
        let Some(r) = self.receipt_for(root, id)? else { return Ok(Vec::new()) };
        let step = Step::Remove { id: id.clone(), version: version_of_receipt(&r) };
        self.apply_with(&r.root.clone(), &[step], &[], &BTreeMap::new(), remove_data)
    }

    /// Applies a plan in its order. Steps that install name a component in one of `releases`.
    pub fn apply(
        &self,
        root: &Path,
        steps: &[Step],
        releases: &[&Release],
        options: &BTreeMap<ComponentId, Options>,
    ) -> Result<Vec<String>, Error> {
        self.apply_with(root, steps, releases, options, false)
    }

    #[allow(clippy::too_many_lines)]
    fn apply_with(
        &self,
        root: &Path,
        steps: &[Step],
        releases: &[&Release],
        options: &BTreeMap<ComponentId, Options>,
        remove_data: bool,
    ) -> Result<Vec<String>, Error> {
        self.recover()?;
        enum Work<'r> {
            Install(Box<Prepared<'r>>),
            Keep(ComponentId, RequestedBy),
            Remove(Box<Receipt>),
        }
        let mut work = Vec::new();
        for step in steps {
            match step {
                Step::Install { id, requested_by, .. } | Step::Upgrade { id, requested_by, .. } => {
                    let (release, component) = releases
                        .iter()
                        .find_map(|r| r.component(id).map(|c| (*r, c)))
                        .ok_or_else(|| Error::Invalid(format!("no release carries {id}")))?;
                    let chosen = options.get(id).cloned().unwrap_or_default();
                    // The first Apex setup installed outside the game. Retire that per-user
                    // copy on upgrade, without disturbing any other Steam library.
                    let programs = self.local_app_data.join("Programs/gscode/Apex");
                    if id.as_str() == "apex"
                        && !paths_equal(root, &programs)
                        && let Some(old) = self
                            .store
                            .load_for(&programs, id)
                            .map_err(|e| Error::io("reading the legacy Apex receipt".into(), e))?
                        && old.manifest.is_none()
                    {
                        work.push(Work::Remove(Box::new(old)));
                    }
                    work.push(Work::Install(Box::new(self.prepare(
                        release,
                        component,
                        root,
                        &chosen,
                        requested_by,
                    )?)));
                }
                Step::Keep { id, requested_by, .. } => {
                    // Kept at its version, but repaired when a Mod Tools verify reset it or an install stopped part way.
                    let carried = releases.iter().find_map(|r| r.component(id).map(|c| (*r, c)));
                    let chosen = options.get(id).cloned().unwrap_or_default();
                    match carried {
                        Some((release, component))
                            if release.version.to_string()
                                == self.receipt_for(root, id)?.map(|r| r.version).unwrap_or_default()
                                && matches!(
                                    self.inspect(release, id, &chosen, Some(root))?.state,
                                    State::Reset | State::Incomplete
                                ) =>
                        {
                            work.push(Work::Install(Box::new(self.prepare(
                                release,
                                component,
                                root,
                                &chosen,
                                requested_by,
                            )?)));
                        }
                        _ => work.push(Work::Keep(id.clone(), requested_by.clone())),
                    }
                }
                Step::Remove { id, .. } => {
                    if let Some(r) = self.receipt_for(root, id)? {
                        work.push(Work::Remove(Box::new(r)));
                    }
                }
            }
        }

        // One preflight across the whole plan, before anything is written.
        let mut probed = Vec::new();
        for w in &work {
            match w {
                Work::Install(p) => {
                    preflight(&p.root, &p.probe_paths(), &mut probed)?;
                    self.check_proxies(p)?;
                }
                Work::Remove(r) if r.root.is_dir() => preflight(&r.root, &receipt_paths(r), &mut probed)?,
                _ => {}
            }
        }

        let mut j = Journal::begin(&self.journal_path(), &self.store, self.fault)
            .map_err(|e| Error::io("starting the journal".to_owned(), e))?;
        j.add_root(root);
        let mut notes = Vec::new();
        let mut after = Vec::new();
        let result = (|| -> Result<(), Error> {
            for w in &work {
                match w {
                    Work::Install(p) => {
                        self.install_one(&mut j, p, &mut notes)?;
                    }
                    Work::Keep(id, rb) => {
                        if let Some(mut r) = self.receipt_for(root, id)? {
                            r.requested_by = rb.clone();
                            save(&mut j, &r)?;
                        }
                    }
                    Work::Remove(r) => {
                        j.add_root(&r.root);
                        after.push((r.component.clone(), r.root.clone(), r.registered, remove_data));
                        // As it is now: an earlier step may have handed it a folder.
                        let current = self.receipt_for(&r.root, &r.component)?.unwrap_or_else(|| (**r).clone());
                        self.uninstall_one(&mut j, current, &mut notes)?;
                    }
                }
            }
            Ok(())
        })();
        match result {
            Ok(()) => j.commit().map_err(|e| Error::io("committing".to_owned(), e))?,
            Err(Error::Interrupted) => return Err(Error::Interrupted),
            Err(e) => {
                j.roll_back().map_err(|re| Error::io(format!("rolling back after: {e}"), re))?;
                return Err(e);
            }
        }

        // After the commit: the components registry, the data a removed tool built, and gdtDB.
        for (id, old_root, registered, data) in after {
            let name = id.to_string();
            notes.extend(cleanup::remove(&self.local_app_data, &id, &name, &old_root, registered, data));
        }
        let mut gdtdb = false;
        for w in &work {
            match w {
                Work::Install(p) => {
                    self.store
                        .clear_unreadable(root, &p.component.id)
                        .map_err(|e| Error::io("clearing a marker".to_owned(), e))?;
                    gdtdb |=
                        p.targets.iter().any(|t| t.gdtdb) || p.stale.iter().any(|f| touches_gdt(p.component, &f.path));
                    if p.component.register {
                        let files: Vec<String> = p.targets.iter().map(|t| t.rel.to_string()).collect();
                        cleanup::register(
                            &self.local_app_data,
                            &p.root,
                            p.component,
                            &p.release.version.to_string(),
                            &files,
                        )
                        .map_err(|e| Error::io("registering".to_owned(), e))?;
                        if let Some(mut r) = self.receipt_for(root, &p.component.id)? {
                            r.registered = true;
                            self.store.save(&r).map_err(|e| Error::io("saving a receipt".to_owned(), e))?;
                        }
                    }
                }
                Work::Remove(r) => {
                    gdtdb |= r.manifest.as_ref().is_some_and(Component::needs_gdtdb_update);
                }
                Work::Keep(..) => {}
            }
        }
        if gdtdb && let Err(e) = (self.gdtdb)(root) {
            notes.push(format!("The GDT database wasn't updated ({e}). Run gdtDB\\gdtdb.exe /update, or open Radiant, to pick up tess_shot.gdt"));
        }
        Ok(notes)
    }

    fn prepare<'r>(
        &self,
        release: &'r Release,
        component: &'r Component,
        root: &Path,
        chosen: &Options,
        requested_by: &RequestedBy,
    ) -> Result<Prepared<'r>, Error> {
        let receipt = self.receipt_for(root, &component.id)?;
        let options = effective(component, root, chosen, receipt.as_ref().map(|r| &r.options));
        let targets = targets(release, component, root, &options);
        let stale = receipt
            .as_ref()
            .map(|r| r.files.iter().filter(|f| !targets.iter().any(|t| t.rel == f.path)).cloned().collect())
            .unwrap_or_default();
        let mut requested_by = requested_by.clone();
        if let Some(r) = &receipt {
            requested_by.merge(&r.requested_by);
        }
        Ok(Prepared { release, component, root: root.to_path_buf(), options, requested_by, receipt, targets, stale })
    }

    /// Everything about this machine the resolver needs, for a setup carrying `releases`.
    pub fn facts(
        &self,
        game: &Path,
        releases: &[&Release],
        running: Option<BTreeSet<String>>,
    ) -> Result<(Catalogue, Facts), Error> {
        self.recover()?;
        let catalogue = Catalogue::new(releases.iter().flat_map(|r| {
            r.components().map(|c| Offered { version: r.version.clone(), component: c.clone() }).collect::<Vec<_>>()
        }));
        let mut receipts = Vec::new();
        for r in self.store.all().map_err(|e| Error::io("reading receipts".to_owned(), e))? {
            if paths_equal(&r.root, game) {
                receipts.extend(self.refresh_receipt(r)?);
            }
        }
        let mut installed = BTreeMap::new();
        let mut ours: BTreeMap<RelPath, BTreeSet<String>> = BTreeMap::new();
        let mut our_products = BTreeMap::new();
        for r in &receipts {
            let component = r.manifest.clone().unwrap_or_else(|| synthesize(r));
            installed.insert(
                r.component.clone(),
                Installed { version: version_of_receipt(r), requested_by: r.requested_by.clone(), component },
            );
            for f in &r.files {
                ours.entry(f.path.clone()).or_default().insert(f.sha256.clone());
                our_products.insert(f.path.clone(), (f.product.clone(), f.company.clone()));
            }
        }
        for r in releases {
            for c in r.components() {
                for f in &c.files {
                    if let (Some(rel), Some(src)) = (f.path(), f.source_path())
                        && let Some(h) = r.hash(src)
                    {
                        ours.entry(rel.clone()).or_default().insert(h.to_owned());
                        // A proxy built by hand from the same product (a dev build, no receipt) is ours to adopt,
                        // as the C# setup took a dev build over Blackbird: same ProductName and CompanyName as the
                        // file this release ships. A hook with no name, or another name, stays foreign.
                        if f.proxy_for.is_some() && !our_products.contains_key(rel) {
                            our_products.insert(rel.clone(), crate::install::payload_product(r, src, rel));
                        }
                    }
                }
            }
        }
        let facts = gsi_facts::gather(gsi_facts::Inputs {
            game,
            local_app_data: &self.local_app_data,
            catalogue: &catalogue,
            installed,
            ours,
            our_products,
            originals: &self.originals,
            running,
        });
        Ok((catalogue, facts))
    }

    /// What uninstalling `id` can also delete.
    pub fn cleanup_offer(&self, id: &ComponentId, root: &Path) -> Option<cleanup::Offer> {
        cleanup::offer(&self.local_app_data, id, root)
    }
}

/// Every path an uninstall of `r` touches: its files and each proxy's `_orig`.
fn receipt_paths(r: &Receipt) -> Vec<String> {
    r.files
        .iter()
        .flat_map(|f| std::iter::once(f.path.to_string()).chain(f.proxy.as_ref().map(|p| p.orig.to_string())))
        .collect()
}

fn touches_gdt(component: &Component, rel: &RelPath) -> bool {
    component.files.iter().any(|f| f.path() == Some(rel) && f.after.is_some())
}

/// A manifest entry for a receipt that has none (a migrated v1 receipt): its files, providing nothing.
fn synthesize(r: &Receipt) -> Component {
    Component {
        id: r.component.clone(),
        name: r.component.to_string(),
        summary: String::new(),
        runtime: None,
        contributes: None,
        provides: Vec::new(),
        requires: Vec::new(),
        recommends: Vec::new(),
        targets: Vec::new(),
        busy: Vec::new(),
        files: r
            .files
            .iter()
            .map(|f| FileEntry {
                spec: FileSpec::Path(f.path.clone()),
                proxy_for: None,
                originals: Vec::new(),
                after: None,
                source: None,
                when: None,
                keep: f.user_file,
                size: None,
                sha256: None,
            })
            .collect(),
        conflicts: Vec::new(),
        options: Vec::new(),
        register: false,
    }
}

/// The product name at `rel` under `root` (the Apex default reads Blackbird's).
pub fn product_at(root: &Path, rel: &str) -> Option<String> {
    inside(root, rel).ok().and_then(|p| product_of(&p).0)
}
