//! The rows of a bundle with more than one thing to tick: their boxes, captions and statuses, idle and while a job
//! runs.

use std::collections::{BTreeMap, BTreeSet};

use gsi_engine::State;
use gsi_manifest::ComponentId;
use gsi_resolve::{Reason, Step};

use super::copy::{and_list, lower_first, win_path};
use super::layout::{Layout, RowKey, SubKind};
use super::plan::{Block, Planned, RowTick};
use super::screen::{Activity, Row, Tick, Tone};
use super::snapshot::Snapshot;

pub fn rows(snap: &Snapshot, layout: &Layout, ticks: &BTreeMap<RowKey, RowTick>, planned: &Planned) -> Vec<Row> {
    layout
        .keys()
        .into_iter()
        .map(|key| {
            let t = ticks.get(&key).cloned().unwrap_or(RowTick {
                tick: Tick::FixedOff,
                block: None,
                held_by: None,
                covered_by: None,
            });
            row(snap, layout, &key, &t, planned)
        })
        .collect()
}

fn row(snap: &Snapshot, layout: &Layout, key: &RowKey, t: &RowTick, planned: &Planned) -> Row {
    let (id, depth, feature) = match key {
        RowKey::Feature(id) => (id, 0, true),
        RowKey::Sub { provider, .. } => (provider, 1, false),
        RowKey::Shared(id) => (id, 0, false),
    };
    let summary = snap.catalogue.get(id).map(|o| o.component.summary.clone()).unwrap_or_default();
    let mut r = Row {
        key: key.clone(),
        depth,
        feature,
        title: snap.name(id),
        caption: summary.clone(),
        tick: t.tick,
        fixed_reason: None,
        dim: !t.tick.is_on(),
        status: String::new(),
        tone: Tone::Muted,
        activity: Activity::Idle,
    };
    match key {
        RowKey::Feature(_) => feature_row(snap, &mut r, id, t, planned),
        RowKey::Sub { feature, provider } => {
            let Some(sub) = layout.feature(feature).and_then(|f| f.subs.iter().find(|s| &s.provider == provider))
            else {
                return r;
            };
            let hosts: Vec<String> =
                sub.members.iter().skip(1).map(|m| format!("the {}", lower_first(&snap.name(m)))).collect();
            let adds = if hosts.is_empty() { String::new() } else { format!(" Adds {}.", and_list(&hosts)) };
            let feature_name = snap.name(feature);
            r.caption = match sub.kind {
                SubKind::Required => format!("{summary} Required.{adds}"),
                SubKind::Alternative => format!("{summary}{adds}"),
                SubKind::Recommended => summary.clone(),
            };
            if sub.kind == SubKind::Required && t.tick == Tick::FixedOn {
                r.fixed_reason = Some(format!("{feature_name} needs it"));
            }
            sub_row(snap, &mut r, id, t, planned, &summary);
        }
        RowKey::Shared(_) => {
            r.fixed_reason = Some("It comes with the rows that need it".to_owned());
            shared_row(snap, &mut r, id, planned);
        }
    }
    r
}

fn feature_row(snap: &Snapshot, r: &mut Row, id: &ComponentId, t: &RowTick, planned: &Planned) {
    if let Some(holder) = &t.held_by {
        let holder = snap.name(holder);
        r.caption = format!("{} {holder} builds on it, so it's fixed while {holder} is ticked.", r.caption);
        r.fixed_reason = Some(format!("{holder} builds on it"));
    }
    let reasons = match (&t.block, planned.conflict(id)) {
        (Some(Block::Conflict(reasons)), _) => Some(reasons.clone()),
        (_, Some(c)) if t.tick.is_on() => Some(c.reasons.clone()),
        _ => None,
    };
    if let Some(reasons) = reasons {
        let (caption, status) = explain(snap, &reasons);
        r.caption = caption;
        r.status = status;
        r.tone = Tone::Caution;
        r.dim = true;
        r.fixed_reason = Some(r.status.clone());
        return;
    }
    (r.status, r.tone) = step_status(snap, id, planned, true);
}

fn sub_row(snap: &Snapshot, r: &mut Row, id: &ComponentId, t: &RowTick, planned: &Planned, summary: &str) {
    let covered = t.covered_by.as_ref().map(|by| format!("Not required: {} is installed.", snap.name(by)));
    match &t.block {
        Some(Block::FeatureOff) => {
            r.fixed_reason = Some("Tick the feature above first".to_owned());
            return;
        }
        Some(Block::Foreign(path)) => {
            r.caption = format!(
                "Another program's file is in {}. It's kept as it is, so this doesn't install.{}",
                win_path(path),
                covered.map(|c| format!(" {c}")).unwrap_or_default()
            );
            r.status = "Skipped".to_owned();
            r.fixed_reason = Some("Another program's file is in the way".to_owned());
            return;
        }
        Some(Block::Unavailable(reasons)) => {
            let missing: Vec<String> = reasons
                .iter()
                .filter_map(|x| match x {
                    Reason::MissingExternal { external, .. } => Some(snap.name(external)),
                    _ => None,
                })
                .collect();
            if missing.is_empty() {
                (r.caption, r.status) = explain(snap, reasons);
            } else {
                let what = and_list(&missing);
                r.caption = format!(
                    "Needs {what}, which {} installed in this folder. Install it, then run this setup again to add this.",
                    if missing.len() == 1 { "isn't" } else { "aren't" }
                );
                r.status = format!("Needs {what}");
            }
            r.tone = Tone::Caution;
            r.fixed_reason = Some(r.status.clone());
            return;
        }
        Some(Block::Conflict(_)) | None => {}
    }
    if !t.tick.is_on() {
        if let Some(c) = covered {
            r.caption = format!("{c} {summary}");
            r.status = "Skipped".to_owned();
        } else if planned.removing.contains(id) {
            (r.status, r.tone) = ("Removes".to_owned(), Tone::Caution);
        }
        return;
    }
    (r.status, r.tone) = step_status(snap, id, planned, false);
}

fn shared_row(snap: &Snapshot, r: &mut Row, id: &ComponentId, planned: &Planned) {
    if planned.removing.contains(id) {
        (r.status, r.tone) = ("Removes".to_owned(), Tone::Caution);
        return;
    }
    if let Some(Step::Keep { requested_by, .. }) = planned.step(id)
        && let Some(inst) = snap.facts.installed.get(id)
        && inst.requested_by.components.iter().any(|c| planned.removing.contains(c))
    {
        let users: Vec<String> = requested_by.components.iter().map(|c| snap.name(c)).collect();
        r.status = format!("Kept: {} {}", and_list(&users), if users.len() == 1 { "uses it" } else { "use it" });
        return;
    }
    (r.status, r.tone) = step_status(snap, id, planned, false);
}

/// What a planned step means for a row.
fn step_status(snap: &Snapshot, id: &ComponentId, planned: &Planned, feature: bool) -> (String, Tone) {
    let state = snap.state(id);
    match planned.step(id) {
        Some(Step::Remove { .. }) => ("Removes".to_owned(), Tone::Caution),
        Some(Step::Install { .. }) if state == State::Incomplete => ("Didn't finish".to_owned(), Tone::Caution),
        Some(Step::Install { .. }) => ("Installs".to_owned(), Tone::Muted),
        Some(Step::Upgrade { to, .. }) => (format!("Updates to {to}"), Tone::Accent),
        Some(Step::Keep { version, .. }) => match state {
            State::Reset => ("Reset by a Mod Tools verify".to_owned(), Tone::Caution),
            State::Incomplete => ("Didn't finish".to_owned(), Tone::Caution),
            _ if feature => (format!("Installed {version}"), Tone::Muted),
            _ => ("Installed".to_owned(), Tone::Muted),
        },
        None if snap.is_installed(id) => ("Installed".to_owned(), Tone::Muted),
        None => (String::new(), Tone::Muted),
    }
}

/// A caption and a short status for why a feature can't install.
pub fn explain(snap: &Snapshot, reasons: &[Reason]) -> (String, String) {
    let mut hosts = Vec::new();
    let mut tools = Vec::new();
    for r in reasons {
        if let Reason::ToolMismatch { component, tool, .. } = r {
            hosts.push(format!("the {}", lower_first(&snap.name(component))));
            tools.push(super::copy::file_name(tool));
        }
    }
    if !hosts.is_empty() {
        hosts.dedup();
        tools.dedup();
        let builds = if tools.len() == 1 { "build" } else { "builds" };
        return (
            format!("Needs {}, and this setup doesn't know your {} {builds}.", and_list(&hosts), and_list(&tools)),
            "Not compatible".to_owned(),
        );
    }
    let mut foreign = BTreeSet::new();
    let mut missing = BTreeSet::new();
    let mut unmet = Vec::new();
    for r in reasons {
        match r {
            Reason::ForeignFile { path, .. } => {
                foreign.insert(win_path(path));
            }
            Reason::MissingExternal { external, .. } => {
                missing.insert(snap.name(external));
            }
            Reason::Unsatisfied { need: gsi_manifest::Need::Capability(cap), .. } => unmet.push(cap.clone()),
            _ => {}
        }
    }
    if let Some(path) = foreign.iter().next() {
        return (
            format!("Another program's file is in {path}. It's kept as it is, so this can't install here."),
            "Can't install".to_owned(),
        );
    }
    if !missing.is_empty() {
        let missing: Vec<String> = missing.into_iter().collect();
        let what = and_list(&missing);
        return (format!("Needs {what}, which isn't installed in this folder."), format!("Needs {what}"));
    }
    if let Some(cap) = unmet.first() {
        let providers: Vec<String> = snap
            .catalogue
            .providers(cap)
            .map(|o| o.component.name.clone())
            .chain(
                gsi_resolve::KNOWN_EXTERNALS
                    .iter()
                    .filter(|k| {
                        k.provides.iter().any(|p| gsi_manifest::Capability::parse(p).is_ok_and(|p| p.satisfies(cap)))
                    })
                    .map(|k| k.name.to_owned()),
            )
            .collect();
        let either = if providers.len() > 1 { "either " } else { "" };
        let or = if providers.is_empty() { cap.name.clone() } else { super::copy::or_list(&providers) };
        return (format!("Needs {either}{or}."), "Can't install".to_owned());
    }
    ("This can't install here.".to_owned(), "Can't install".to_owned())
}
