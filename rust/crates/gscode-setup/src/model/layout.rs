//! Which rows a bundle shows, read from its catalogue: one row per root (a feature), a sub-row under a feature for
//! each capability it requires or recommends that the bundle carries a provider for, and a fixed row for each shared
//! component the features pull in. Nothing here knows a product by name.

use std::collections::BTreeSet;

use gsi_manifest::{Capability, ComponentId, Need};
use gsi_resolve::{Catalogue, KNOWN_EXTERNALS};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub features: Vec<Feature>,
    /// Components the features require by id that aren't roots (the shared shader headers).
    pub shared: Vec<ComponentId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feature {
    pub id: ComponentId,
    pub subs: Vec<Sub>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sub {
    pub kind: SubKind,
    pub capability: Option<Capability>,
    /// The component the row is named after (the plugin).
    pub provider: ComponentId,
    /// The provider and what it pulls in that no other row shows (the plugin's host).
    pub members: Vec<ComponentId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubKind {
    /// Required, and only this bundle provides it: fixed while the feature is ticked.
    Required,
    /// Required, but an external product can provide it too (Dragon links tessellation): a choice.
    Alternative,
    /// Recommended: a choice, ticked when it can install.
    Recommended,
}

/// Keys rows by what the user ticks.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RowKey {
    Feature(ComponentId),
    Sub { feature: ComponentId, provider: ComponentId },
    Shared(ComponentId),
}

impl Layout {
    pub fn new(catalogue: &Catalogue, roots: &[ComponentId]) -> Self {
        let root_set: BTreeSet<&ComponentId> = roots.iter().collect();
        let mut shared = Vec::new();
        for root in roots {
            let Some(o) = catalogue.get(root) else { continue };
            for r in &o.component.requires {
                if let Need::Component { id, .. } = &r.need
                    && !root_set.contains(id)
                    && catalogue.get(id).is_some()
                    && !shared.contains(id)
                {
                    shared.push(id.clone());
                }
            }
        }
        let mut shown: BTreeSet<ComponentId> = roots.iter().chain(&shared).cloned().collect();
        let mut features = Vec::new();
        for root in roots {
            let Some(o) = catalogue.get(root) else { continue };
            let mut subs = Vec::new();
            let needs =
                o.component.requires.iter().map(|r| (r, false)).chain(o.component.recommends.iter().map(|r| (r, true)));
            for (r, recommended) in needs {
                let (capability, provider) = match &r.need {
                    Need::Capability(cap) => {
                        let Some(p) = catalogue.providers(cap).find(|p| !shown.contains(&p.component.id)) else {
                            continue;
                        };
                        (Some(cap.clone()), p.component.id.clone())
                    }
                    Need::Component { id, .. } if recommended && catalogue.get(id).is_some() && !shown.contains(id) => {
                        (None, id.clone())
                    }
                    _ => continue,
                };
                let kind = match (&capability, recommended) {
                    (_, true) => SubKind::Recommended,
                    (Some(cap), false) if external_could_provide(cap) => SubKind::Alternative,
                    _ => SubKind::Required,
                };
                let members = closure(catalogue, &provider, &shown);
                shown.extend(members.iter().cloned());
                subs.push(Sub { kind, capability, provider, members });
            }
            // Fixed rows first, then the choices, as the mockups list them.
            subs.sort_by_key(|s| match s.kind {
                SubKind::Required => 0,
                SubKind::Alternative => 1,
                SubKind::Recommended => 2,
            });
            features.push(Feature { id: root.clone(), subs });
        }
        Self { features, shared }
    }

    /// One product and nothing under it: the window looks like the C# setup, with no rows.
    pub fn is_single(&self) -> bool {
        self.features.len() == 1 && self.shared.is_empty() && self.features.iter().all(|f| f.subs.is_empty())
    }

    pub fn feature(&self, id: &ComponentId) -> Option<&Feature> {
        self.features.iter().find(|f| &f.id == id)
    }

    pub fn subs(&self) -> impl Iterator<Item = (&Feature, &Sub)> {
        self.features.iter().flat_map(|f| f.subs.iter().map(move |s| (f, s)))
    }

    /// Every component a row stands for, by row.
    pub fn members(&self, key: &RowKey) -> Vec<ComponentId> {
        match key {
            RowKey::Feature(id) | RowKey::Shared(id) => vec![id.clone()],
            RowKey::Sub { feature, provider } => self
                .feature(feature)
                .and_then(|f| f.subs.iter().find(|s| &s.provider == provider))
                .map(|s| s.members.clone())
                .unwrap_or_default(),
        }
    }

    /// Every row, in display order.
    pub fn keys(&self) -> Vec<RowKey> {
        let mut out = Vec::new();
        for f in &self.features {
            out.push(RowKey::Feature(f.id.clone()));
            out.extend(f.subs.iter().map(|s| RowKey::Sub { feature: f.id.clone(), provider: s.provider.clone() }));
        }
        out.extend(self.shared.iter().cloned().map(RowKey::Shared));
        out
    }
}

fn external_could_provide(cap: &Capability) -> bool {
    KNOWN_EXTERNALS.iter().flat_map(|k| k.provides).any(|p| Capability::parse(p).is_ok_and(|p| p.satisfies(cap)))
}

/// `provider` and every component it requires (by id or capability) that this bundle carries and no other row shows.
fn closure(catalogue: &Catalogue, provider: &ComponentId, shown: &BTreeSet<ComponentId>) -> Vec<ComponentId> {
    let mut out = vec![provider.clone()];
    let mut i = 0;
    while i < out.len() {
        let Some(o) = catalogue.get(&out[i]) else { break };
        for r in &o.component.requires {
            let next = match &r.need {
                Need::Component { id, .. } => catalogue.get(id).map(|o| o.component.id.clone()),
                Need::Capability(cap) => catalogue.providers(cap).next().map(|o| o.component.id.clone()),
                Need::External { .. } => None,
            };
            if let Some(id) = next
                && !shown.contains(&id)
                && !out.contains(&id)
            {
                out.push(id);
            }
        }
        i += 1;
    }
    out
}
