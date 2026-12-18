//! Resolving an install: the requested components, everything they require, and (if asked) what they recommend.

use std::collections::{BTreeMap, BTreeSet};

use gsi_manifest::{Capability, Component, ComponentId, Need, RelPath, Requirement, Target, Version, VersionReq};

use crate::catalogue::{Catalogue, Offered, external_provider, present_externals};
use crate::facts::{Facts, Installed, RequestedBy, ToolFingerprint};
use crate::order::{Order, apply_order};
use crate::outcome::{Conflict, Covered, Plan, Reason, Recommendation, RecommendationStatus, Resolution, Step};

/// What the user ticked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstallRequest {
    /// Installed as the user's own choice (`requested_by.user`). Anything they require comes along automatically.
    pub explicit: BTreeSet<ComponentId>,
    /// Also install what those components recommend, where this setup carries it and it can install. Taken
    /// recommendations are automatic, requested by the recommending component.
    pub take_recommended: bool,
    /// Recommendations the user unticked.
    pub declined: BTreeSet<ComponentId>,
}

pub fn resolve_install(catalogue: &Catalogue, facts: &Facts, request: &InstallRequest) -> Resolution {
    let externals = present_externals(facts);
    let mut state = State { catalogue, facts, externals: &externals, chosen: BTreeMap::new(), edges: BTreeSet::new() };
    let mut conflicts = Vec::new();
    for id in &request.explicit {
        let mut trial = state.clone();
        match trial.add(id, &RequestedBy::user()) {
            Ok(()) => state = trial,
            Err(reasons) => conflicts.push(Conflict { component: id.clone(), reasons: dedup(reasons) }),
        }
    }
    let recommendations = state.recommend(request);
    let covered = state.covered();
    let plan = match state.plan() {
        Ok(plan) => plan,
        Err(cycle) => {
            conflicts
                .push(Conflict { component: cycle[0].clone(), reasons: vec![Reason::Cycle { components: cycle }] });
            Plan::default()
        }
    };
    Resolution { plan, conflicts, recommendations, covered }
}

fn dedup(reasons: Vec<Reason>) -> Vec<Reason> {
    let mut out: Vec<Reason> = Vec::new();
    for r in reasons {
        if !out.contains(&r) {
            out.push(r);
        }
    }
    out
}

#[derive(Debug, Clone)]
enum Action {
    Install,
    Upgrade(Version),
    Keep,
}

#[derive(Debug, Clone)]
struct Choice<'a> {
    action: Action,
    version: Version,
    component: &'a Component,
    requested_by: RequestedBy,
}

/// The plan under construction. Cloned for every trial, so a component that fails leaves nothing behind.
#[derive(Debug, Clone)]
struct State<'a> {
    catalogue: &'a Catalogue,
    facts: &'a Facts,
    externals: &'a BTreeMap<ComponentId, Option<Version>>,
    chosen: BTreeMap<ComponentId, Choice<'a>>,
    /// (needed, dependent): requirement edges between chosen components, for apply order.
    edges: BTreeSet<(ComponentId, ComponentId)>,
}

impl<'a> State<'a> {
    fn add(&mut self, id: &ComponentId, by: &RequestedBy) -> Result<(), Vec<Reason>> {
        if let Some(choice) = self.chosen.get_mut(id) {
            choice.requested_by.merge(by);
            return Ok(());
        }
        let (catalogue, facts): (&'a Catalogue, &'a Facts) = (self.catalogue, self.facts);
        let offered = catalogue.get(id);
        let installed = facts.installed.get(id);
        match (offered, installed) {
            // Never downgrade: a receipt at this version or newer is kept as it is.
            (_, Some(inst)) if offered.is_none_or(|o| inst.version >= o.version) => {
                let mut requested_by = inst.requested_by.clone();
                requested_by.merge(by);
                let choice = Choice {
                    action: Action::Keep,
                    version: inst.version.clone(),
                    component: &inst.component,
                    requested_by,
                };
                self.chosen.insert(id.clone(), choice);
                // What it needs is kept too (so the engine can repair a dependency a Mod Tools verify reset), but a
                // kept component never blocks the plan: anything it can't find stays as it is.
                for r in &inst.component.requires {
                    let mut trial = self.clone();
                    if trial.satisfy(id, r).is_ok() {
                        *self = trial;
                    }
                }
                Ok(())
            }
            (Some(o), _) => self.place(o, installed, by),
            (None, _) => Err(vec![Reason::UnknownComponent { component: id.clone() }]),
        }
    }

    /// Install or upgrade `o`, then everything it requires.
    fn place(&mut self, o: &'a Offered, installed: Option<&'a Installed>, by: &RequestedBy) -> Result<(), Vec<Reason>> {
        let mut reasons = self.blockers(o, installed);
        let mut requested_by = installed.map(|i| i.requested_by.clone()).unwrap_or_default();
        requested_by.merge(by);
        let action = installed.map_or(Action::Install, |i| Action::Upgrade(i.version.clone()));
        let choice = Choice { action, version: o.version.clone(), component: &o.component, requested_by };
        self.chosen.insert(o.component.id.clone(), choice);
        for r in &o.component.requires {
            if let Err(mut more) = self.satisfy(&o.component.id, r) {
                reasons.append(&mut more);
            }
        }
        if reasons.is_empty() { Ok(()) } else { Err(reasons) }
    }

    /// What stops `o` itself from installing: the wrong tool build, someone else's file, or an upgrade that takes
    /// away what an installed component needs.
    fn blockers(&self, o: &Offered, installed: Option<&Installed>) -> Vec<Reason> {
        let c = &o.component;
        let mut reasons = Vec::new();
        let mut by_tool: BTreeMap<&RelPath, Vec<&Target>> = BTreeMap::new();
        for t in c.targets.iter().filter(|t| t.is_checked()) {
            if let Some(tool) = &t.tool {
                by_tool.entry(tool).or_default().push(t);
            }
        }
        for (tool, targets) in by_tool {
            let found = self.facts.tools.get(tool);
            if !targets.iter().any(|t| found.is_some_and(|f| fits(t, f))) {
                let found = found.map(|f| f.sha256.clone());
                reasons.push(Reason::ToolMismatch { component: c.id.clone(), tool: tool.clone(), found });
            }
        }
        for path in c.files.iter().filter_map(|f| f.path()) {
            if let Some(foreign) = self.facts.foreign.get(path) {
                let declared = c.conflicts.iter().find(|k| &k.file == path);
                reasons.push(Reason::ForeignFile {
                    component: c.id.clone(),
                    path: path.clone(),
                    owner: foreign.product_name.clone(),
                    what: declared.map(|k| k.what.clone()),
                    why: declared.and_then(|k| k.why.clone()),
                });
            }
        }
        if let Some(inst) = installed {
            reasons.extend(self.broken_by_upgrade(inst, o));
        }
        reasons
    }

    fn broken_by_upgrade(&self, inst: &Installed, o: &Offered) -> Vec<Reason> {
        let id = &o.component.id;
        let mut reasons = Vec::new();
        for (dep_id, dep) in self.facts.installed.iter().filter(|(d, _)| *d != id) {
            for r in &dep.component.requires {
                let broken = match &r.need {
                    Need::Capability(cap) => {
                        inst.component.provides_capability(cap)
                            && !o.component.provides_capability(cap)
                            && external_provider(self.externals, cap).is_none()
                            && !self
                                .facts
                                .installed
                                .iter()
                                .any(|(k, i)| k != id && i.component.provides_capability(cap))
                    }
                    Need::Component { id: wanted, version: Some(req) } => wanted == id && !req.matches(&o.version),
                    _ => false,
                };
                if broken {
                    reasons.push(Reason::BreaksDependent {
                        component: id.clone(),
                        dependent: dep_id.clone(),
                        need: r.need.clone(),
                    });
                }
            }
        }
        reasons
    }

    fn satisfy(&mut self, dependent: &ComponentId, r: &Requirement) -> Result<(), Vec<Reason>> {
        let unsatisfied = || Reason::Unsatisfied { component: dependent.clone(), need: r.need.clone() };
        match &r.need {
            Need::External { id, detect } => {
                if self.externals.contains_key(id) {
                    Ok(())
                } else {
                    Err(vec![Reason::MissingExternal {
                        component: dependent.clone(),
                        external: id.clone(),
                        detect: detect.clone(),
                    }])
                }
            }
            Need::Component { id, version } => {
                if !self.chosen.contains_key(id) && self.external_fits(id, version.as_ref()) {
                    return Ok(());
                }
                self.add(id, &RequestedBy::component(dependent.clone()))?;
                if self.chosen.get(id).is_some_and(|c| version.as_ref().is_none_or(|v| v.matches(&c.version))) {
                    self.edges.insert((id.clone(), dependent.clone()));
                    Ok(())
                } else {
                    Err(vec![unsatisfied()])
                }
            }
            Need::Capability(cap) => self.satisfy_capability(dependent, cap).map_err(|mut reasons| {
                reasons.insert(0, unsatisfied());
                reasons
            }),
        }
    }

    fn external_fits(&self, id: &ComponentId, version: Option<&VersionReq>) -> bool {
        match (self.externals.get(id), version) {
            (Some(_), None) => true,
            (Some(Some(v)), Some(req)) => req.matches(v),
            _ => false,
        }
    }

    /// Prefer what the plan already has, then an external, then an installed component, then the catalogue.
    fn satisfy_capability(&mut self, dependent: &ComponentId, cap: &Capability) -> Result<(), Vec<Reason>> {
        let by = RequestedBy::component(dependent.clone());
        let in_plan = self.chosen.iter().find(|(_, c)| c.component.provides_capability(cap)).map(|(id, _)| id.clone());
        if let Some(id) = in_plan {
            return self.add(&id, &by).map(|()| {
                self.edges.insert((id, dependent.clone()));
            });
        }
        if external_provider(self.externals, cap).is_some() {
            return Ok(());
        }
        let (catalogue, facts): (&'a Catalogue, &'a Facts) = (self.catalogue, self.facts);
        let installed = facts.installed.iter().filter(|(_, i)| i.component.provides_capability(cap)).map(|(id, _)| id);
        let mut candidates: Vec<&ComponentId> = Vec::new();
        for id in installed.chain(catalogue.providers(cap).map(|o| &o.component.id)) {
            if !candidates.contains(&id) {
                candidates.push(id);
            }
        }
        let mut reasons = Vec::new();
        for id in candidates {
            if let (Some(inst), Some(o)) = (self.facts.installed.get(id), self.catalogue.get(id))
                && inst.version >= o.version
                && !inst.component.provides_capability(cap)
            {
                reasons.push(Reason::WouldDowngrade {
                    component: id.clone(),
                    installed: inst.version.clone(),
                    offered: o.version.clone(),
                    needed: cap.clone(),
                });
                continue;
            }
            let mut trial = self.clone();
            match trial.add(id, &by) {
                Ok(()) => {
                    *self = trial;
                    self.edges.insert((id.clone(), dependent.clone()));
                    return Ok(());
                }
                Err(mut more) => reasons.append(&mut more),
            }
        }
        Err(reasons)
    }

    fn is_met(&self, need: &Need) -> bool {
        match need {
            Need::External { id, .. } => self.externals.contains_key(id),
            Need::Component { id, version } => {
                let fits = |v: &Version| version.as_ref().is_none_or(|req| req.matches(v));
                self.chosen.get(id).is_some_and(|c| fits(&c.version))
                    || self.facts.installed.get(id).is_some_and(|i| fits(&i.version))
                    || self.external_fits(id, version.as_ref())
            }
            Need::Capability(cap) => {
                self.chosen.values().any(|c| c.component.provides_capability(cap))
                    || self.facts.installed.values().any(|i| i.component.provides_capability(cap))
                    || external_provider(self.externals, cap).is_some()
            }
        }
    }

    /// Goes through the recommendations of everything being installed or upgraded, until taking one brings no new
    /// ones.
    fn recommend(&mut self, request: &InstallRequest) -> Vec<Recommendation> {
        let mut out = Vec::new();
        let mut seen: BTreeSet<(ComponentId, usize)> = BTreeSet::new();
        loop {
            let pending: Vec<(ComponentId, usize, &'a Requirement)> = self
                .chosen
                .values()
                .filter(|c| !matches!(c.action, Action::Keep))
                .flat_map(|c| c.component.recommends.iter().enumerate().map(|(i, r)| (c.component.id.clone(), i, r)))
                .filter(|(from, i, _)| !seen.contains(&(from.clone(), *i)))
                .collect();
            if pending.is_empty() {
                return out;
            }
            for (from, i, r) in pending {
                seen.insert((from.clone(), i));
                if let Some(status) = self.recommend_one(&from, r, request) {
                    out.push(Recommendation { from, need: r.need.clone(), why: r.why.clone(), status });
                }
            }
        }
    }

    fn recommend_one(
        &mut self,
        from: &ComponentId,
        r: &Requirement,
        request: &InstallRequest,
    ) -> Option<RecommendationStatus> {
        if self.is_met(&r.need) {
            return None;
        }
        let catalogue: &'a Catalogue = self.catalogue;
        let candidates: Vec<&ComponentId> = match &r.need {
            Need::Capability(cap) => catalogue.providers(cap).map(|o| &o.component.id).collect(),
            Need::Component { id, version } => catalogue
                .get(id)
                .filter(|o| version.as_ref().is_none_or(|v| v.matches(&o.version)))
                .map(|o| &o.component.id)
                .into_iter()
                .collect(),
            Need::External { .. } => Vec::new(),
        };
        let mut first_failure = None;
        for id in candidates {
            if request.declined.contains(id) {
                return Some(RecommendationStatus::Declined(id.clone()));
            }
            let mut trial = self.clone();
            match trial.add(id, &RequestedBy::component(from.clone())) {
                Ok(()) if request.take_recommended => {
                    *self = trial;
                    return Some(RecommendationStatus::Taken(id.clone()));
                }
                Ok(()) => return Some(RecommendationStatus::Offered(id.clone())),
                Err(reasons) => {
                    first_failure.get_or_insert(RecommendationStatus::Unavailable {
                        component: id.clone(),
                        reasons: dedup(reasons),
                    });
                }
            }
        }
        Some(first_failure.unwrap_or(RecommendationStatus::NotOffered))
    }

    fn covered(&self) -> Vec<Covered> {
        let mut out = Vec::new();
        for (id, c) in &self.chosen {
            for r in &c.component.requires {
                let Need::Capability(cap) = &r.need else { continue };
                if let Some(by) = external_provider(self.externals, cap) {
                    let alternatives = self.catalogue.providers(cap).map(|o| o.component.id.clone()).collect();
                    out.push(Covered { capability: cap.clone(), needed_by: id.clone(), by, alternatives });
                }
            }
        }
        out
    }

    fn plan(&self) -> Result<Plan, Vec<ComponentId>> {
        let ids: BTreeSet<ComponentId> = self.chosen.keys().cloned().collect();
        let order = apply_order(&ids, &self.edges, Order::NeedsFirst)?;
        let mut plan = Plan::default();
        for id in order {
            let Some(c) = self.chosen.get(&id) else { continue };
            let requested_by = c.requested_by.clone();
            let version = c.version.clone();
            let step = match &c.action {
                Action::Install => Step::Install { id, version, requested_by },
                Action::Upgrade(from) => Step::Upgrade { id, from: from.clone(), to: version, requested_by },
                Action::Keep => Step::Keep { id, version, requested_by },
            };
            if !matches!(step, Step::Keep { .. }) {
                plan.gdtdb_update |= c.component.needs_gdtdb_update();
                plan.busy.extend(c.component.busy.iter().cloned());
            }
            plan.steps.push(step);
        }
        crate::order::close_first(&mut plan, &self.facts.running);
        Ok(plan)
    }
}

fn fits(target: &Target, found: &ToolFingerprint) -> bool {
    target.sha256.as_ref().is_none_or(|s| s == &found.sha256)
        && target.pe_timestamp.is_none_or(|t| found.pe_timestamp == Some(t))
}
