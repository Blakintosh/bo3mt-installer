//! The screen around the rows: header, folder, notices and the footer's status line and buttons. A single product
//! reads like the C# setup (its states and copy); a bundle with rows reads like the mockups.

use gsi_engine::State;
use gsi_manifest::ComponentId;
use gsi_resolve::{Reason, Step, resolve_uninstall};

use super::copy::{and_list, is_are};
use super::plan::{self, Block, Planned};
use super::screen::{Action, Choice, Folder, Footer, Handoff, Notice, NoticeLine, Screen, Tone};
use super::snapshot::Game;
use super::{JobKind, Outcome, Phase, SetupModel, rows};

pub(super) fn screen(m: &SetupModel) -> Screen {
    let s = &m.snap;
    let running = matches!(m.phase, Phase::Running(_));
    let mut screen = Screen {
        window_title: format!("{} setup", s.bundle.title),
        name: s.bundle.title.clone(),
        version: s.bundle.version.clone(),
        summary: s.bundle.summary.clone(),
        replaces: None,
        folder: folder(m, running),
        choice: None,
        rows_label: None,
        rows: Vec::new(),
        notices: Vec::new(),
        elevate: m.needs_elevation,
        cleanup: None,
        handoff: handoff(m),
        footer: Footer {
            status: String::new(),
            tone: Tone::Muted,
            done: false,
            secondary: None,
            primary: Action::new("Install"),
        },
        can_close: !running,
    };
    if m.layout.is_single() {
        single(m, &mut screen);
    } else {
        multi(m, &mut screen);
    }
    if let Phase::Running(r) = &m.phase {
        let total = r.order.len().max(1);
        let at = (r.done.len() + 1).min(total);
        screen.footer.status = if m.layout.is_single() || r.order.len() <= 1 {
            format!("{}…", r.kind.doing())
        } else {
            format!("{} {at} of {total} components…", r.kind.doing())
        };
        screen.footer.tone = Tone::Muted;
        screen.footer.done = false;
        screen.footer.secondary = None;
        screen.footer.primary = Action {
            label: format!("{}…", r.kind.doing()),
            disabled: Some("Wait for it to finish".to_owned()),
            accent: true,
        };
        screen.cleanup = None;
        screen.choice = screen.choice.map(|c| super::screen::Choice { enabled: false, ..c });
    } else if let Some(o) = &m.outcome {
        (screen.footer.status, screen.footer.tone, screen.footer.done) = match o {
            Outcome::Done(t) => (t.clone(), Tone::Positive, true),
            Outcome::Notes(t) => (t.clone(), Tone::Caution, false),
            Outcome::Failed(t) => (t.clone(), Tone::Danger, false),
        };
    }
    screen
}

fn handoff(m: &SetupModel) -> Option<Handoff> {
    if !m.handoff_offered() {
        return None;
    }
    let title = &m.snap.bundle.title;
    let action = if m.handing_off {
        Action {
            label: "Opening Blackbird…".to_owned(),
            disabled: Some("Blackbird is starting".to_owned()),
            accent: false,
        }
    } else {
        Action { label: "Continue with Blackbird".to_owned(), disabled: None, accent: false }
    };
    Some(Handoff {
        title: "Blackbird is installed in this folder".to_owned(),
        body: format!("Blackbird can install {title} as a module and keep it up to date. Or install it here as usual."),
        action,
    })
}

fn folder(m: &SetupModel, running: bool) -> Folder {
    let s = &m.snap;
    let (hint, hint_tone) = match (&m.folder_error, &s.game) {
        (Some(e), _) => (e.clone(), Tone::Caution),
        (None, Game::Looking) => ("Looking for Black Ops III…".to_owned(), Tone::Muted),
        (None, Game::NotFound) => (
            format!(
                "Black Ops III wasn't found in your Steam libraries. Choose its folder to install {}",
                s.bundle.title
            ),
            Tone::Caution,
        ),
        (None, Game::NotGame(_)) => (
            "That folder doesn't contain BlackOps3.exe. Choose the Call of Duty Black Ops III folder".to_owned(),
            Tone::Caution,
        ),
        (None, Game::NoModTools(_)) => {
            ("Mod Tools aren't installed in this folder. Install them from Steam first".to_owned(), Tone::Caution)
        }
        (None, Game::Ready(_)) => ("Mod Tools found".to_owned(), Tone::Muted),
    };
    Folder { path: s.game.path().map(|p| p.display().to_string()), hint, hint_tone, can_change: !running }
}

/// Why the primary button can't run, from the folder alone.
fn folder_blocks(game: &Game) -> Option<String> {
    match game {
        Game::Looking => Some("Looking for the Black Ops III folder".to_owned()),
        Game::NotFound | Game::NotGame(_) => Some("Choose your Black Ops III folder first".to_owned()),
        Game::NoModTools(_) => Some("Install the Mod Tools from Steam first".to_owned()),
        Game::Ready(_) => None,
    }
}

fn single(m: &SetupModel, screen: &mut Screen) {
    let s = &m.snap;
    let Some(root) = m.root().cloned() else { return };
    let inspected = s.inspected.get(&root);
    let installed = inspected.and_then(|i| i.installed.clone()).unwrap_or_default();
    let v = &s.bundle.version;
    let name = &s.bundle.title;
    let state = s.state(&root);
    let restores = inspected.map(|i| i.restores.clone()).unwrap_or_default();
    if !restores.is_empty() {
        screen.replaces = Some(format!("Replaces {}, which uninstalling puts back.", and_list(&restores)));
    }
    let (mut status, mut label) = match state {
        State::NeedsGame | State::NotInstalled => ("Not installed".to_owned(), "Install"),
        State::Installed => (format!("Installed {installed}"), "Reinstall"),
        State::UpdateAvailable => (format!("Installed {installed}, {v} is ready to install"), "Update"),
        State::NewerInstalled => (format!("Installed {installed}, newer than this setup's {v}"), "Downgrade"),
        State::Reset if !restores.is_empty() => {
            (format!("A Mod Tools verify put {} back. Reinstall to use {name} again", and_list(&restores)), "Reinstall")
        }
        State::Reset => (format!("Some of {name}'s files are missing or changed. Reinstall to repair it"), "Reinstall"),
        State::Incomplete => ("The last install didn't finish. Install again to complete it".to_owned(), "Install"),
        State::Elsewhere => {
            let at = inspected.and_then(|i| i.root.as_ref()).map(|r| r.display().to_string()).unwrap_or_default();
            (format!("Installed in {at}. Installing here moves it"), "Install")
        }
        State::Rebuilt => (format!("Installed {installed}, a different build from this setup's {v}"), "Update"),
        State::Unreadable => (
            format!(
                "Couldn't read what was installed. The originals are still in {} beside each file. Repair to reinstall",
                gsi_engine::BACKUPS
            ),
            "Repair",
        ),
    };
    let warn = matches!(state, State::Reset | State::Incomplete | State::Elsewhere | State::Unreadable);

    // The option (Apex's mode): installed one way, chosen the other, installing switches it.
    if let Some(decl) = s.catalogue.get(&root).and_then(|o| o.component.options.first()) {
        let chosen = m.options().get(&decl.id).cloned().unwrap_or_default();
        let values: Vec<(String, String, String)> =
            decl.values.iter().map(|v| option_copy(&root, &decl.id, v, decl.why.as_deref())).collect();
        let selected = decl.values.iter().position(|v| v == &chosen).unwrap_or(0);
        if let Some(current) = inspected.and_then(|i| i.options.get(&decl.id))
            && current != &chosen
            && matches!(state, State::Installed | State::UpdateAvailable | State::NewerInstalled | State::Rebuilt)
        {
            let title = |v: &str| values.iter().find(|x| x.0 == v).map(|x| x.1.to_lowercase()).unwrap_or_default();
            status = format!("Installed {installed} ({}). Install to switch to {}", title(current), title(&chosen));
            label = "Install";
        }
        screen.choice =
            Some(Choice { id: decl.id.clone(), label: "How it installs".to_owned(), values, selected, enabled: true });
    }

    let mut tone = if warn { Tone::Caution } else { Tone::Muted };
    let has_receipt = inspected.is_some_and(super::Inspected::has_receipt);
    if matches!(s.game, Game::NoModTools(_)) && !has_receipt {
        status = "Needs the Mod Tools, which aren't installed in this folder".to_owned();
        tone = Tone::Caution;
    }
    let running: Vec<String> = busy_running(m, std::slice::from_ref(&root));
    if !running.is_empty() {
        status = running_status(&running);
        tone = Tone::Danger;
    }
    screen.footer.status = status;
    screen.footer.tone = tone;
    screen.footer.primary = Action {
        label: label.to_owned(),
        disabled: folder_blocks(&s.game),
        accent: !matches!(label, "Reinstall" | "Downgrade") || warn,
    };
    if has_receipt {
        let mut uninstall = Action { accent: false, ..Action::new("Uninstall") };
        let needed = still_needed(m, &root);
        if !needed.is_empty() {
            let users = and_list(&needed);
            let what = super::copy::lower_first(&s.name(&root));
            uninstall.disabled = Some(format!("{users} {} it", if needed.len() == 1 { "uses" } else { "use" }));
            screen.notices.push(Notice {
                tone: Tone::Caution,
                title: format!("{users} {} this {what}", if needed.len() == 1 { "uses" } else { "use" }),
                body: vec![NoticeLine::Text(format!(
                    "Remove {} first to uninstall it.",
                    if needed.len() == 1 { "it" } else { "them" }
                ))],
            });
        }
        screen.footer.secondary = Some(uninstall);
        if let Some(label) = &s.cleanup {
            screen.cleanup = Some((label.clone(), m.remove_data));
        }
    }
}

/// An option value's title and caption. The manifest gives values and one `why`; Apex's two read as the C# setup's.
fn option_copy(root: &ComponentId, option: &str, value: &str, why: Option<&str>) -> (String, String, String) {
    let (title, caption) = match (root.as_str(), option, value) {
        ("apex", "mode", "replace") => (
            "Replace Asset Property Editor",
            "Apex opens wherever APE did. APE is kept, and uninstalling puts it back.",
        ),
        ("apex", "mode", "alongside") => (
            "Alongside Asset Property Editor",
            "APE stays as it is. Apex opens from Blackbird, so you need Blackbird too.",
        ),
        _ => {
            let mut t = value.to_owned();
            if let Some(c) = t.get_mut(0..1) {
                c.make_ascii_uppercase();
            }
            return (value.to_owned(), t, why.unwrap_or_default().to_owned());
        }
    };
    (value.to_owned(), title.to_owned(), caption.to_owned())
}

/// Installed components that would lose what they need if `id` went.
fn still_needed(m: &SetupModel, id: &ComponentId) -> Vec<String> {
    let r = resolve_uninstall(&m.snap.facts, &std::iter::once(id.clone()).collect());
    let mut out: Vec<String> = r
        .conflicts
        .iter()
        .flat_map(|c| &c.reasons)
        .filter_map(|x| match x {
            Reason::StillNeeded { needed_by, .. } => Some(m.snap.name(needed_by)),
            _ => None,
        })
        .collect();
    out.dedup();
    out
}

/// The busy processes of `ids` that are running now.
fn busy_running(m: &SetupModel, ids: &[ComponentId]) -> Vec<String> {
    let running: Vec<String> = m.snap.facts.running.iter().map(|r| r.to_ascii_lowercase()).collect();
    let mut out: Vec<String> = ids
        .iter()
        .filter_map(|id| m.snap.catalogue.get(id))
        .flat_map(|o| o.component.busy.iter())
        .filter(|b| running.contains(&b.to_ascii_lowercase()))
        .cloned()
        .collect();
    out.sort();
    out.dedup();
    out
}

fn running_status(names: &[String]) -> String {
    let them = if names.len() == 1 { "it" } else { "them" };
    format!("{} {} running. Close {them} and try again", and_list(names), is_are(names.len()))
}

fn multi(m: &SetupModel, screen: &mut Screen) {
    let s = &m.snap;
    let ticks = m.ticks();
    let planned = m.planned();
    screen.rows_label = Some("Components".to_owned());
    screen.rows = rows::rows(s, &m.layout, &ticks, &planned);
    let any_installed = m.layout.features.iter().any(|f| s.is_installed(&f.id));

    // The Mod Tools changed under the hooks: the features that need them can't be ticked.
    let mismatched: Vec<String> = m
        .layout
        .features
        .iter()
        .filter(|f| {
            ticks.get(&super::RowKey::Feature(f.id.clone())).is_some_and(|t| {
                matches!(&t.block, Some(Block::Conflict(r)) if r.iter().any(|x| matches!(x, Reason::ToolMismatch { .. })))
            })
        })
        .map(|f| s.name(&f.id))
        .collect();
    if !mismatched.is_empty() {
        screen.notices.push(Notice {
            tone: Tone::Caution,
            title: "The Mod Tools have changed since this setup was made".to_owned(),
            body: vec![NoticeLine::Text(format!(
                "Get the newest {} setup to add {}, or wait for one that supports this Mod Tools build.",
                s.bundle.title,
                and_list(&mismatched)
            ))],
        });
    }
    // Unticked, but something that stays still needs it.
    for c in &planned.conflicts {
        let needed: Vec<String> = c
            .reasons
            .iter()
            .filter_map(|r| match r {
                Reason::StillNeeded { needed_by, .. } => Some(s.name(needed_by)),
                _ => None,
            })
            .collect();
        if !needed.is_empty() {
            screen.notices.push(Notice {
                tone: Tone::Caution,
                title: format!("{} stays installed", s.name(&c.component)),
                body: vec![NoticeLine::Text(format!(
                    "{} {} it.",
                    and_list(&needed),
                    if needed.len() == 1 { "needs" } else { "need" }
                ))],
            });
        }
    }

    let (label, disabled, accent) = multi_label(m, &planned);
    screen.footer.primary = Action { label: label.to_owned(), disabled, accent };
    if any_installed {
        screen.footer.secondary = Some(Action { accent: false, ..Action::new("Uninstall") });
    }
    (screen.footer.status, screen.footer.tone) = multi_status(m, &planned, any_installed);

    if m.phase == Phase::Reviewing {
        review(m, screen);
    }
    if let Phase::Running(r) = &m.phase {
        screen.rows_label = Some(if r.kind == JobKind::Uninstall { "Removing" } else { "Installing" }.to_owned());
        screen.rows = m.running_rows(r);
        screen.notices.clear();
    }
}

/// The primary button for a bundle with rows: its label, why it's disabled, and whether it's the accent one.
pub(super) fn multi_label(m: &SetupModel, planned: &Planned) -> (&'static str, Option<String>, bool) {
    let s = &m.snap;
    let any_installed = m.layout.features.iter().any(|f| s.is_installed(&f.id));
    let writes: Vec<&Step> = planned.writes().collect();
    let repairs = planned.steps.iter().any(|st| matches!(st, Step::Keep { .. }) && m.needs_repair(st.id()));
    let label = if !any_installed {
        "Install"
    } else if !writes.is_empty() && writes.iter().all(|w| matches!(w, Step::Upgrade { .. })) {
        "Update"
    } else if writes.is_empty() && repairs {
        "Repair"
    } else {
        "Apply changes"
    };
    let disabled = folder_blocks(&s.game).or_else(|| {
        (writes.is_empty() && !repairs).then(|| {
            if any_installed { "Nothing to change. Tick or untick a row first" } else { "Tick something to install" }
                .to_owned()
        })
    });
    (label, disabled, true)
}

fn multi_status(m: &SetupModel, planned: &Planned, any_installed: bool) -> (String, Tone) {
    let s = &m.snap;
    if matches!(s.game, Game::NoModTools(_)) && !any_installed {
        return ("Needs the Mod Tools, which aren't installed in this folder".to_owned(), Tone::Caution);
    }
    if !planned.close_first.is_empty() {
        let names: Vec<String> = planned.close_first.iter().cloned().collect();
        return (running_status(&names), Tone::Danger);
    }
    let states: Vec<(State, &ComponentId)> = s.inspected.iter().map(|(id, i)| (i.state, id)).collect();
    let has = |st: State| states.iter().find(|(x, _)| *x == st).map(|(_, id)| *id);
    if has(State::Unreadable).is_some() {
        return (
            format!(
                "Couldn't read what was installed. The originals are still in {} beside each file. Repair to reinstall",
                gsi_engine::BACKUPS
            ),
            Tone::Caution,
        );
    }
    if has(State::Incomplete).is_some() {
        return ("The last install didn't finish. Install again to complete it".to_owned(), Tone::Caution);
    }
    if let Some(id) = has(State::Reset) {
        let restores = &s.inspected[id].restores;
        let text = if restores.is_empty() {
            "Some files are missing or changed. Repair to put them back".to_owned()
        } else {
            format!("A Mod Tools verify put {} back. Repair to use {} again", and_list(restores), s.bundle.title)
        };
        return (text, Tone::Caution);
    }
    if let Some(id) = has(State::Elsewhere) {
        let at = s.inspected[id].root.as_ref().map(|r| r.display().to_string()).unwrap_or_default();
        return (format!("Installed in {at}. Installing here moves it"), Tone::Caution);
    }
    let ticked = m.ticks();
    let blocked = m.layout.features.iter().any(|f| {
        ticked.get(&super::RowKey::Feature(f.id.clone())).is_some_and(|t| matches!(t.block, Some(Block::Conflict(_))))
            || planned.conflict(&f.id).is_some()
    });
    let installing: Vec<String> = m
        .layout
        .features
        .iter()
        .filter(|f| matches!(planned.step(&f.id), Some(Step::Install { .. })))
        .map(|f| s.name(&f.id))
        .collect();
    if blocked && !installing.is_empty() {
        return (format!("Installs {} only", and_list(&installing)), Tone::Caution);
    }
    if !any_installed {
        if m.changed.is_empty() {
            return ("Not installed".to_owned(), Tone::Muted);
        }
        let installs: Vec<&ComponentId> =
            planned.steps.iter().filter(|st| matches!(st, Step::Install { .. })).map(Step::id).collect();
        let n = installs.len();
        let touches_tools = installs.iter().filter_map(|id| s.catalogue.get(id)).any(|o| {
            o.component
                .files
                .iter()
                .filter_map(|f| f.path())
                .any(|p| p.as_str().to_ascii_lowercase().starts_with("bin/"))
        });
        let tools = if touches_tools { "" } else { ". The Mod Tools aren't changed" };
        return (format!("Installs {n} component{}{tools}", if n == 1 { "" } else { "s" }), Tone::Muted);
    }
    let version = m
        .layout
        .features
        .iter()
        .find_map(|f| s.inspected.get(&f.id).and_then(|i| i.installed.clone()))
        .unwrap_or_default();
    if planned.writes().any(|w| matches!(w, Step::Upgrade { .. })) {
        return (format!("Installed {version}, {} is ready to install", s.bundle.version), Tone::Muted);
    }
    (format!("Installed {} {version}", s.bundle.title), Tone::Positive)
}

/// The uninstall notice: what goes, what stays and why, and which Treyarch files come back.
fn review(m: &SetupModel, screen: &mut Screen) {
    let s = &m.snap;
    let planned = plan::uninstall_all(s, &m.layout);
    screen.rows_label = None;
    screen.rows.clear();
    screen.notices.clear();
    screen.footer.secondary = Some(Action { accent: false, ..Action::new("Cancel") });
    if !planned.conflicts.is_empty() {
        let lines = planned
            .conflicts
            .iter()
            .flat_map(|c| &c.reasons)
            .filter_map(|r| match r {
                Reason::StillNeeded { component, needed_by, .. } => {
                    Some(NoticeLine::Item(format!("{} needs {}", s.name(needed_by), s.name(component))))
                }
                _ => None,
            })
            .collect();
        screen.notices.push(Notice {
            tone: Tone::Danger,
            title: format!("{} can't be uninstalled yet", s.bundle.title),
            body: lines,
        });
        screen.footer.primary = Action {
            label: "Uninstall".to_owned(),
            disabled: Some("Something installed still needs it".to_owned()),
            accent: true,
        };
        return;
    }
    let mut body = vec![NoticeLine::Text("Removed:".to_owned())];
    let mut removed_rows = Vec::new();
    for key in m.layout.keys() {
        if m.layout.members(&key).iter().any(|c| planned.removing.contains(c)) {
            let id = match &key {
                super::RowKey::Feature(id) | super::RowKey::Shared(id) => id,
                super::RowKey::Sub { provider, .. } => provider,
            };
            removed_rows.push(s.name(id));
        }
    }
    body.extend(removed_rows.into_iter().map(NoticeLine::Item));
    let kept: Vec<String> = s
        .facts
        .installed
        .iter()
        .filter(|(id, _)| !planned.removing.contains(*id) && s.catalogue.get(id).is_some())
        .map(|(id, i)| {
            if i.requested_by.user {
                format!("{} {}, which you installed with its own setup", s.name(id), i.version)
            } else {
                let users: Vec<String> = i.requested_by.components.iter().map(|c| s.name(c)).collect();
                format!(
                    "{} {}, which {} {}",
                    s.name(id),
                    i.version,
                    and_list(&users),
                    if users.len() == 1 { "uses" } else { "use" }
                )
            }
        })
        .collect();
    if !kept.is_empty() {
        body.push(NoticeLine::Text("Kept:".to_owned()));
        body.extend(kept.into_iter().map(NoticeLine::Item));
    }
    let restores: Vec<String> =
        planned.removing.iter().filter_map(|id| s.inspected.get(id)).flat_map(|i| i.restores.iter().cloned()).collect();
    if !restores.is_empty() {
        let back = if restores.len() == 1 { "goes back where it was" } else { "go back where they were" };
        body.push(NoticeLine::Text(format!("Treyarch's {} {back}.", and_list(&restores))));
    }
    screen.notices.push(Notice { tone: Tone::Accent, title: format!("Uninstall {}?", s.bundle.title), body });
    screen.footer.primary = Action::new("Uninstall");
}

/// What the status line says once a job finishes cleanly.
pub(super) fn done_message(m: &SetupModel, kind: JobKind) -> String {
    let s = &m.snap;
    let (name, v) = (&s.bundle.title, &s.bundle.version);
    match kind {
        JobKind::Install | JobKind::Downgrade => format!("Installed {name} {v}"),
        JobKind::Update => format!("Updated to {v}"),
        JobKind::Reinstall => format!("Reinstalled {v}"),
        JobKind::Repair => format!("Repaired. {name} {v} is installed"),
        JobKind::Change => "Changes applied".to_owned(),
        JobKind::Uninstall => {
            let restores: Vec<String> = if m.layout.is_single() {
                m.root().and_then(|r| s.inspected.get(r)).map(|i| i.restores.clone()).unwrap_or_default()
            } else {
                Vec::new()
            };
            if restores.is_empty() {
                format!("Uninstalled {name}")
            } else {
                format!("Uninstalled {name}. {} {} back", and_list(&restores), is_are(restores.len()))
            }
        }
    }
}
