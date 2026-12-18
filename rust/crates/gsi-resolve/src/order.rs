//! Apply order and the one busy-process preflight.

use std::collections::{BTreeMap, BTreeSet};

use gsi_manifest::ComponentId;

use crate::outcome::Plan;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Order {
    /// Install: what a component needs goes first.
    NeedsFirst,
    /// Uninstall: dependents go first.
    DependentsFirst,
}

/// Topological order over `ids` with `edges` of (needed, dependent), ties broken by id. On a cycle, returns the ids
/// left over.
pub(crate) fn apply_order(
    ids: &BTreeSet<ComponentId>,
    edges: &BTreeSet<(ComponentId, ComponentId)>,
    order: Order,
) -> Result<Vec<ComponentId>, Vec<ComponentId>> {
    let mut before: BTreeMap<&ComponentId, BTreeSet<&ComponentId>> =
        ids.iter().map(|id| (id, BTreeSet::new())).collect();
    for (needed, dependent) in edges.iter().filter(|(a, b)| a != b && ids.contains(a) && ids.contains(b)) {
        let (first, then) = match order {
            Order::NeedsFirst => (needed, dependent),
            Order::DependentsFirst => (dependent, needed),
        };
        if let Some(set) = before.get_mut(then) {
            set.insert(first);
        }
    }
    let mut out = Vec::new();
    while let Some(next) = before.iter().find(|(_, waits)| waits.is_empty()).map(|(id, _)| *id) {
        before.remove(next);
        for waits in before.values_mut() {
            waits.remove(next);
        }
        out.push(next.clone());
    }
    if before.is_empty() { Ok(out) } else { Err(before.into_keys().cloned().collect()) }
}

/// Fills `close_first` with the busy processes that are running, compared without case.
pub(crate) fn close_first(plan: &mut Plan, running: &BTreeSet<String>) {
    let running: BTreeSet<String> = running.iter().map(|r| r.to_ascii_lowercase()).collect();
    let mut seen = BTreeSet::new();
    plan.close_first = plan
        .busy
        .iter()
        .filter(|b| running.contains(&b.to_ascii_lowercase()) && seen.insert(b.to_ascii_lowercase()))
        .cloned()
        .collect();
}
