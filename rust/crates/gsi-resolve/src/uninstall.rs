//! Resolving an uninstall: the requested components, then every automatic component nothing left still needs.
//! Refused as a whole while something that stays would lose what it requires.

use std::collections::{BTreeMap, BTreeSet};

use gsi_manifest::{ComponentId, Need, Version};

use crate::catalogue::{external_provider, present_externals};
use crate::facts::{Facts, Installed};
use crate::order::{Order, apply_order, close_first};
use crate::outcome::{Conflict, Plan, Reason, Resolution, Step};

pub fn resolve_uninstall(facts: &Facts, ids: &BTreeSet<ComponentId>) -> Resolution {
    let externals = present_externals(facts);
    let mut conflicts: Vec<Conflict> = ids
        .iter()
        .filter(|id| !facts.installed.contains_key(*id))
        .map(|id| Conflict { component: id.clone(), reasons: vec![Reason::NotInstalled { component: id.clone() }] })
        .collect();
    let mut remove: BTreeSet<ComponentId> =
        ids.iter().filter(|id| facts.installed.contains_key(*id)).cloned().collect();

    // Automatic components whose every requester is going, unless something staying needs them. Taking one may also
    // settle a break (TessTopology needing the Tessellation being removed), so only new breaks keep it.
    loop {
        let baseline = broken(facts, &externals, &remove);
        let next = facts.installed.iter().find(|(id, i)| {
            let asked = &i.requested_by.components;
            !remove.contains(*id)
                && !i.requested_by.user
                && asked.iter().any(|c| remove.contains(c))
                && asked.iter().all(|c| remove.contains(c))
                && {
                    let mut with = remove.clone();
                    with.insert((*id).clone());
                    broken(facts, &externals, &with).iter().all(|r| baseline.contains(r))
                }
        });
        match next {
            Some((id, _)) => {
                remove.insert(id.clone());
            }
            None => break,
        }
    }

    let reasons = broken(facts, &externals, &remove);
    let mut by_component: BTreeMap<ComponentId, Vec<Reason>> = BTreeMap::new();
    for r in reasons {
        if let Reason::StillNeeded { component, .. } = &r {
            by_component.entry(component.clone()).or_default().push(r);
        }
    }
    conflicts.extend(by_component.into_iter().map(|(component, reasons)| Conflict { component, reasons }));
    if !conflicts.is_empty() {
        return Resolution { conflicts, ..Resolution::default() };
    }
    match plan(facts, &remove) {
        Ok(plan) => Resolution { plan, ..Resolution::default() },
        Err(cycle) => Resolution {
            conflicts: vec![Conflict {
                component: cycle[0].clone(),
                reasons: vec![Reason::Cycle { components: cycle }],
            }],
            ..Resolution::default()
        },
    }
}

fn meets(i: &Installed, id: &ComponentId, need: &Need) -> bool {
    match need {
        Need::Capability(cap) => i.component.provides_capability(cap),
        Need::Component { id: wanted, version } => {
            wanted == id && version.as_ref().is_none_or(|v| v.matches(&i.version))
        }
        Need::External { .. } => false,
    }
}

fn external_meets(externals: &BTreeMap<ComponentId, Option<Version>>, need: &Need) -> bool {
    match need {
        Need::Capability(cap) => external_provider(externals, cap).is_some(),
        Need::Component { id, version } => match (externals.get(id), version) {
            (Some(_), None) => true,
            (Some(Some(v)), Some(req)) => req.matches(v),
            _ => false,
        },
        Need::External { id, .. } => externals.contains_key(id),
    }
}

/// What staying components would lose if `removing` went, attributed to the removed components that met it.
fn broken(
    facts: &Facts,
    externals: &BTreeMap<ComponentId, Option<Version>>,
    removing: &BTreeSet<ComponentId>,
) -> Vec<Reason> {
    let staying = || facts.installed.iter().filter(|(id, _)| !removing.contains(*id));
    let mut out = Vec::new();
    for (dependent, i) in staying() {
        for r in &i.component.requires {
            if external_meets(externals, &r.need) || staying().any(|(id, p)| meets(p, id, &r.need)) {
                continue;
            }
            for (gone, p) in facts.installed.iter().filter(|(id, _)| removing.contains(*id)) {
                if meets(p, gone, &r.need) {
                    out.push(Reason::StillNeeded {
                        component: gone.clone(),
                        needed_by: dependent.clone(),
                        need: r.need.clone(),
                    });
                }
            }
        }
    }
    out
}

fn plan(facts: &Facts, remove: &BTreeSet<ComponentId>) -> Result<Plan, Vec<ComponentId>> {
    let mut edges = BTreeSet::new();
    for (dependent, i) in facts.installed.iter().filter(|(id, _)| remove.contains(*id)) {
        for r in &i.component.requires {
            for (needed, p) in facts.installed.iter().filter(|(id, _)| remove.contains(*id)) {
                if meets(p, needed, &r.need) {
                    edges.insert((needed.clone(), dependent.clone()));
                }
            }
        }
    }
    let mut plan = Plan::default();
    for id in apply_order(remove, &edges, Order::DependentsFirst)? {
        let Some(i) = facts.installed.get(&id) else { continue };
        plan.gdtdb_update |= i.component.needs_gdtdb_update();
        plan.busy.extend(i.component.busy.iter().cloned());
        plan.steps.push(Step::Remove { id, version: i.version.clone() });
    }
    // Receipts that stay lose the requesters that went.
    for (id, i) in facts.installed.iter().filter(|(id, _)| !remove.contains(*id)) {
        if i.requested_by.components.iter().any(|c| remove.contains(c)) {
            let mut requested_by = i.requested_by.clone();
            requested_by.components.retain(|c| !remove.contains(c));
            plan.steps.push(Step::Keep { id: id.clone(), version: i.version.clone(), requested_by });
        }
    }
    close_first(&mut plan, &facts.running);
    Ok(plan)
}
