//! From rows to a plan: which boxes are ticked (the defaults, what blocks a row, the user's changes), the install
//! request and uninstall set they make, and the two resolutions merged into one ordered plan for the engine.

use std::collections::{BTreeMap, BTreeSet};

use gsi_manifest::{ComponentId, Need};
use gsi_resolve::{
    Catalogue, Conflict, InstallRequest, Reason, RecommendationStatus, Resolution, Step, resolve_install,
    resolve_uninstall,
};

use super::layout::{Layout, RowKey, Sub, SubKind};
use super::screen::Tick;
use super::snapshot::Snapshot;

/// Why a row can't be ticked, or why a requirement row is skipped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// The feature's own resolution failed (tool build, someone else's file, nothing provides a need).
    Conflict(Vec<Reason>),
    /// A recommendation this bundle carries but that can't install here (MTPlugins missing).
    Unavailable(Vec<Reason>),
    /// Someone else's file is where one of the row's components goes.
    Foreign(gsi_manifest::RelPath),
    /// Its feature isn't ticked.
    FeatureOff,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowTick {
    pub tick: Tick,
    pub block: Option<Block>,
    /// A ticked feature that requires this one (Tessellation for Parallax).
    pub held_by: Option<ComponentId>,
    /// The external that already provides what this row would (Dragon).
    pub covered_by: Option<ComponentId>,
}

/// The ticks for every row, given the user's changes.
pub fn ticks(snap: &Snapshot, layout: &Layout, changed: &BTreeMap<RowKey, bool>) -> BTreeMap<RowKey, RowTick> {
    let probe = probe(snap, layout);
    let any_installed = layout.features.iter().any(|f| snap.is_installed(&f.id));
    let mut out = BTreeMap::new();
    for f in &layout.features {
        let key = RowKey::Feature(f.id.clone());
        // Until a folder is read there are no tool builds or files to conflict with.
        let conflict = probe
            .conflicts
            .iter()
            .find(|c| c.component == f.id)
            .filter(|_| snap.game.is_ready() && !snap.is_installed(&f.id));
        let tick = match conflict {
            Some(c) => RowTick::blocked(Block::Conflict(c.reasons.clone())),
            None => {
                let default = snap.is_installed(&f.id) || !any_installed;
                RowTick::plain(changed.get(&key).copied().unwrap_or(default))
            }
        };
        out.insert(key, tick);
    }
    // A feature another ticked feature builds on is held on.
    for f in &layout.features {
        let holder = layout.features.iter().find(|other| {
            other.id != f.id
                && out.get(&RowKey::Feature(other.id.clone())).is_some_and(|t| t.tick.is_on())
                && snap.catalogue.get(&other.id).is_some_and(|o| {
                    o.component.requires.iter().any(|r| matches!(&r.need, Need::Component { id, .. } if id == &f.id))
                })
        });
        if let (Some(holder), Some(t)) = (holder, out.get_mut(&RowKey::Feature(f.id.clone())))
            && t.block.is_none()
        {
            t.tick = Tick::FixedOn;
            t.held_by = Some(holder.id.clone());
        }
    }
    for (f, s) in layout.subs() {
        let key = RowKey::Sub { feature: f.id.clone(), provider: s.provider.clone() };
        let feature_on = out.get(&RowKey::Feature(f.id.clone())).is_some_and(|t| t.tick.is_on());
        let tick = sub_tick(snap, &probe, s, feature_on, changed.get(&key).copied());
        out.insert(key, tick);
    }
    for id in &layout.shared {
        let needed = layout.features.iter().any(|f| {
            out.get(&RowKey::Feature(f.id.clone())).is_some_and(|t| t.tick.is_on())
                && snap.catalogue.get(&f.id).is_some_and(|o| {
                    o.component.requires.iter().any(|r| matches!(&r.need, Need::Component { id: n, .. } if n == id))
                })
        });
        let tick = if needed { Tick::FixedOn } else { Tick::FixedOff };
        out.insert(RowKey::Shared(id.clone()), RowTick { tick, ..RowTick::plain(false) });
    }
    out
}

impl RowTick {
    fn plain(on: bool) -> Self {
        Self { tick: if on { Tick::On } else { Tick::Off }, block: None, held_by: None, covered_by: None }
    }

    fn blocked(block: Block) -> Self {
        Self { tick: Tick::FixedOff, block: Some(block), held_by: None, covered_by: None }
    }
}

fn sub_tick(snap: &Snapshot, probe: &Resolution, s: &Sub, feature_on: bool, changed: Option<bool>) -> RowTick {
    let covered_by =
        s.capability.as_ref().and_then(|cap| probe.covered.iter().find(|c| &c.capability == cap).map(|c| c.by.clone()));
    let installed = snap.is_installed(&s.provider);
    let foreign = s.members.iter().find_map(|m| {
        let files = &snap.catalogue.get(m)?.component.files;
        files.iter().filter_map(|f| f.path()).find(|p| snap.facts.foreign.contains_key(*p)).cloned()
    });
    let mut t = match (s.kind, foreign) {
        _ if !feature_on => RowTick::blocked(Block::FeatureOff),
        (_, Some(path)) if !installed => RowTick::blocked(Block::Foreign(path)),
        (kind, _) => kind_tick(probe, s, kind, installed, covered_by.is_none(), changed),
    };
    t.covered_by = covered_by;
    t
}

fn kind_tick(
    probe: &Resolution,
    s: &Sub,
    kind: SubKind,
    installed: bool,
    uncovered: bool,
    changed: Option<bool>,
) -> RowTick {
    match kind {
        SubKind::Required => RowTick { tick: Tick::FixedOn, ..RowTick::plain(true) },
        SubKind::Alternative => RowTick::plain(changed.unwrap_or(installed || uncovered)),
        SubKind::Recommended => {
            let status = probe.recommendations.iter().find(|r| match &r.status {
                RecommendationStatus::Taken(id)
                | RecommendationStatus::Offered(id)
                | RecommendationStatus::Declined(id) => id == &s.provider,
                RecommendationStatus::Unavailable { component, .. } => component == &s.provider,
                RecommendationStatus::NotOffered => false,
            });
            match status.map(|r| &r.status) {
                Some(RecommendationStatus::Unavailable { reasons, .. }) if !installed => {
                    RowTick::blocked(Block::Unavailable(reasons.clone()))
                }
                _ => RowTick::plain(changed.unwrap_or(true)),
            }
        }
    }
}

/// Every root requested with recommendations taken: what blocks each feature, what covers each requirement and
/// which recommendations can install.
fn probe(snap: &Snapshot, layout: &Layout) -> Resolution {
    let request = InstallRequest {
        explicit: layout.features.iter().map(|f| f.id.clone()).collect(),
        take_recommended: true,
        declined: BTreeSet::new(),
    };
    resolve_install(&snap.catalogue, &snap.facts, &request)
}

/// The plan the current ticks make, and anything that holds part of it back.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Planned {
    /// In apply order: removals first, then installs (each in the resolver's order).
    pub steps: Vec<Step>,
    pub conflicts: Vec<Conflict>,
    pub close_first: BTreeSet<String>,
    pub busy: BTreeSet<String>,
    /// Components being removed.
    pub removing: BTreeSet<ComponentId>,
}

impl Planned {
    pub fn step(&self, id: &ComponentId) -> Option<&Step> {
        self.steps.iter().find(|s| s.id() == id)
    }

    pub fn writes(&self) -> impl Iterator<Item = &Step> {
        self.steps.iter().filter(|s| !matches!(s, Step::Keep { .. }))
    }

    pub fn conflict(&self, id: &ComponentId) -> Option<&Conflict> {
        self.conflicts.iter().find(|c| &c.component == id)
    }
}

pub fn plan(snap: &Snapshot, layout: &Layout, ticks: &BTreeMap<RowKey, RowTick>) -> Planned {
    let on = |k: &RowKey| ticks.get(k).is_some_and(|t| t.tick.is_on());
    let mut explicit = BTreeSet::new();
    let mut declined = BTreeSet::new();
    let mut excluded = BTreeSet::new();
    let mut remove = BTreeSet::new();
    for f in &layout.features {
        let key = RowKey::Feature(f.id.clone());
        if on(&key) {
            explicit.insert(f.id.clone());
        } else if snap.is_installed(&f.id) {
            remove.insert(f.id.clone());
        }
        for s in &f.subs {
            let k = RowKey::Sub { feature: f.id.clone(), provider: s.provider.clone() };
            let t = ticks.get(&k);
            let ticked = on(&k);
            match s.kind {
                SubKind::Required => {}
                SubKind::Alternative if ticked && t.is_some_and(|t| t.covered_by.is_some()) => {
                    explicit.insert(s.provider.clone());
                }
                SubKind::Alternative if !ticked && on(&key) => {
                    if snap.is_installed(&s.provider) {
                        remove.insert(s.provider.clone());
                    } else {
                        excluded.extend(s.members.iter().filter(|m| !snap.is_installed(m)).cloned());
                    }
                }
                SubKind::Recommended if !ticked && on(&key) => {
                    declined.insert(s.provider.clone());
                    if snap.is_installed(&s.provider) {
                        remove.insert(s.provider.clone());
                    }
                }
                _ => {}
            }
        }
    }
    let catalogue = Catalogue::new(snap.catalogue.iter().filter(|o| !excluded.contains(&o.component.id)).cloned());
    let install =
        resolve_install(&catalogue, &snap.facts, &InstallRequest { explicit, take_recommended: true, declined });
    let removal = if remove.is_empty() { Resolution::default() } else { resolve_uninstall(&snap.facts, &remove) };
    let mut planned = merge(install, removal);
    if !snap.game.is_ready() {
        planned.conflicts.clear();
    }
    planned
}

/// The uninstall of everything this bundle's rows installed.
pub fn uninstall_all(snap: &Snapshot, layout: &Layout) -> Planned {
    let ids: BTreeSet<ComponentId> =
        layout.features.iter().map(|f| f.id.clone()).filter(|id| snap.is_installed(id)).collect();
    merge(Resolution::default(), resolve_uninstall(&snap.facts, &ids))
}

fn merge(install: Resolution, removal: Resolution) -> Planned {
    let removing: BTreeSet<ComponentId> =
        removal.plan.steps.iter().filter(|s| matches!(s, Step::Remove { .. })).map(|s| s.id().clone()).collect();
    let mut steps: Vec<Step> = removal.plan.steps;
    for s in install.plan.steps {
        if removing.contains(s.id()) {
            continue;
        }
        steps.push(match s {
            Step::Install { id, version, mut requested_by } => {
                requested_by.components.retain(|c| !removing.contains(c));
                Step::Install { id, version, requested_by }
            }
            Step::Upgrade { id, from, to, mut requested_by } => {
                requested_by.components.retain(|c| !removing.contains(c));
                Step::Upgrade { id, from, to, requested_by }
            }
            Step::Keep { id, version, mut requested_by } => {
                requested_by.components.retain(|c| !removing.contains(c));
                Step::Keep { id, version, requested_by }
            }
            remove @ Step::Remove { .. } => remove,
        });
    }
    let mut conflicts = install.conflicts;
    conflicts.extend(removal.conflicts);
    let mut close_first = install.plan.close_first;
    close_first.extend(removal.plan.close_first);
    let mut busy = install.plan.busy;
    busy.extend(removal.plan.busy);
    Planned { steps, conflicts, close_first, busy, removing }
}
