//! The design's scenario table ("What the Blak Shaders setup does"), one test per row, against the real 0.1.0
//! manifests: bo3-mt-patches and bo3-shaders as packed into their release zips, TessTopology as committed.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeSet;

use gsi_manifest::{Capability, ComponentId, Manifest, Need, PeTimestamp, RelPath, Sha256, Version, parse};
use gsi_resolve::{
    Catalogue, Conflict, Covered, External, Facts, ForeignFile, InstallRequest, Installed, Plan, Reason,
    RecommendationStatus, RequestedBy, Resolution, Step, ToolFingerprint, resolve_install, resolve_uninstall,
};

const FIXTURES: &str = "../gsi-manifest/tests/fixtures";
const MT_PATCHES: &[u8] = include_bytes!("../../gsi-manifest/tests/fixtures/mt-patches-0.1.0.packed.json");
const BLAK_SHADERS: &[u8] = include_bytes!("../../gsi-manifest/tests/fixtures/blak-shaders-0.1.0.packed.json");
const TESS_TOPOLOGY: &[u8] = include_bytes!("../../gsi-manifest/tests/fixtures/tess-topology.components.json");

const LINKER_SHA: &str = "ed408aa97f323c931032233a663e6ddfb7cb68d7111be0197e94e28c123186d0";
const COD2MAP_SHA: &str = "201a6b31072f74cfacab944014d446185570608e37e556132cc00db3f9db8efd";

const SHADER_ROWS: [&str; 3] = ["blak-frosted-glass", "blak-parallax", "blak-tessellation"];

// Fixtures.

fn manifest(bytes: &[u8]) -> Manifest {
    parse(bytes).unwrap_or_else(|e| panic!("{FIXTURES}: {e:?}"))
}

fn catalogue() -> Catalogue {
    let mut tess = manifest(TESS_TOPOLOGY);
    tess.version = Some(v("0.1.0"));
    Catalogue::from_manifests(&[manifest(MT_PATCHES), manifest(BLAK_SHADERS), tess]).unwrap()
}

fn id(s: &str) -> ComponentId {
    ComponentId::new(s).unwrap()
}

fn ids(list: &[&str]) -> BTreeSet<ComponentId> {
    list.iter().map(|s| id(s)).collect()
}

fn v(s: &str) -> Version {
    Version::parse(s).unwrap()
}

fn path(s: &str) -> RelPath {
    RelPath::new(s).unwrap()
}

fn cap(s: &str) -> Capability {
    Capability::parse(s).unwrap()
}

fn sha(s: &str) -> Sha256 {
    Sha256::new(s).unwrap()
}

/// The January 2020 tools and MTPlugins, nothing of ours.
fn stock() -> Facts {
    let mut f = Facts::default();
    f.tools.insert(path("bin/linker_modtools.exe"), ToolFingerprint { sha256: sha(LINKER_SHA), pe_timestamp: None });
    f.tools.insert(
        path("bin/cod2map64.exe"),
        ToolFingerprint { sha256: sha(COD2MAP_SHA), pe_timestamp: Some(PeTimestamp(0x5df4_499b)) },
    );
    f.externals.insert(id("mtplugins"), External::default());
    f
}

fn ticks(rows: &[&str]) -> InstallRequest {
    InstallRequest { explicit: ids(rows), take_recommended: true, declined: BTreeSet::new() }
}

/// What the engine would leave in the receipts after applying `plan`.
fn apply(cat: &Catalogue, facts: &Facts, plan: &Plan) -> Facts {
    let mut f = facts.clone();
    for step in &plan.steps {
        match step {
            Step::Install { id, version, requested_by } | Step::Upgrade { id, to: version, requested_by, .. } => {
                let component = cat.get(id).unwrap().component.clone();
                f.installed.insert(
                    id.clone(),
                    Installed { version: version.clone(), requested_by: requested_by.clone(), component },
                );
            }
            Step::Keep { id, requested_by, .. } => f.installed.get_mut(id).unwrap().requested_by = requested_by.clone(),
            Step::Remove { id, .. } => {
                f.installed.remove(id);
            }
        }
    }
    f
}

fn by(list: &[&str]) -> RequestedBy {
    RequestedBy { user: false, components: ids(list) }
}

fn requested_by<'a>(r: &'a Resolution, component: &str) -> &'a RequestedBy {
    r.plan.step(component).and_then(Step::requested_by).unwrap()
}

fn sorted(mut list: Vec<&str>) -> Vec<&str> {
    list.sort_unstable();
    list
}

/// Every requirement edge between written components points forwards.
fn assert_needs_first(r: &Resolution, pairs: &[(&str, &str)]) {
    let pos =
        |s: &str| r.plan.steps.iter().position(|x| x.id().as_str() == s).unwrap_or_else(|| panic!("{s} not planned"));
    for (needed, dependent) in pairs {
        assert!(pos(needed) < pos(dependent), "{needed} should come before {dependent}: {:?}", r.plan.writes());
    }
}

fn writes_into_bin(cat: &Catalogue, r: &Resolution) -> bool {
    r.plan.writes().iter().any(|w| cat.get(&id(w)).unwrap().component.paths().any(|p| p.as_str().starts_with("bin/")))
}

fn recommendation<'a>(r: &'a Resolution, capability: &str) -> &'a RecommendationStatus {
    &r.recommendations.iter().find(|x| matches!(&x.need, Need::Capability(c) if c == &cap(capability))).unwrap().status
}

const ALL_NINE: [&str; 9] = [
    "blak-frosted-glass",
    "blak-parallax",
    "blak-shader-common",
    "blak-tessellation",
    "mtp-cod2map",
    "mtp-cod2map-tess-collision",
    "mtp-linker",
    "mtp-linker-tessellation",
    "tess-topology",
];

// Row: stock tools, nothing else.

#[test]
fn stock_tools_installs_all_nine() {
    let cat = catalogue();
    let r = resolve_install(&cat, &stock(), &ticks(&SHADER_ROWS));
    assert_eq!(r.conflicts, vec![]);
    assert_eq!(sorted(r.plan.writes()), ALL_NINE.to_vec());
    assert!(r.plan.steps.iter().all(|s| matches!(s, Step::Install { version, .. } if *version == v("0.1.0"))));
    assert_needs_first(
        &r,
        &[
            ("blak-shader-common", "blak-parallax"),
            ("blak-parallax", "blak-tessellation"),
            ("mtp-linker", "mtp-linker-tessellation"),
            ("mtp-linker-tessellation", "blak-tessellation"),
            ("mtp-cod2map", "mtp-cod2map-tess-collision"),
            ("mtp-cod2map-tess-collision", "blak-tessellation"),
            ("blak-tessellation", "tess-topology"),
        ],
    );
    assert!(r.plan.gdtdb_update, "tess_shot.gdt needs a gdtDB update");
    assert_eq!(recommendation(&r, "editor.tess-preview"), &RecommendationStatus::Taken(id("tess-topology")));
    assert_eq!(recommendation(&r, "link.tessellation.material-controls"), &RecommendationStatus::NotOffered);
    assert!(r.recommendations.iter().any(|x| matches!(&x.need, Need::Component { id, .. } if id.as_str() == "apex")
        && x.status == RecommendationStatus::NotOffered));

    // Explicit vs automatic.
    assert_eq!(requested_by(&r, "blak-tessellation"), &RequestedBy { user: true, components: ids(&["tess-topology"]) });
    assert_eq!(
        requested_by(&r, "blak-shader-common"),
        &by(&["blak-frosted-glass", "blak-parallax", "blak-tessellation"])
    );
    assert_eq!(requested_by(&r, "mtp-linker-tessellation"), &by(&["blak-tessellation"]));
    assert_eq!(requested_by(&r, "mtp-linker"), &by(&["mtp-linker-tessellation"]));
    assert_eq!(requested_by(&r, "tess-topology"), &by(&["blak-tessellation"]));
    assert_eq!(r.covered, vec![]);
}

#[test]
fn stock_tools_without_taking_recommendations_offers_tess_topology() {
    let r = resolve_install(&catalogue(), &stock(), &InstallRequest { take_recommended: false, ..ticks(&SHADER_ROWS) });
    assert!(r.plan.step("tess-topology").is_none());
    assert_eq!(recommendation(&r, "editor.tess-preview"), &RecommendationStatus::Offered(id("tess-topology")));

    let declined = InstallRequest { declined: ids(&["tess-topology"]), ..ticks(&SHADER_ROWS) };
    let r = resolve_install(&catalogue(), &stock(), &declined);
    assert!(r.plan.step("tess-topology").is_none());
    assert_eq!(recommendation(&r, "editor.tess-preview"), &RecommendationStatus::Declined(id("tess-topology")));
}

// Row: MTPlugins missing.

#[test]
fn mtplugins_missing_installs_eight_and_explains_the_preview() {
    let cat = catalogue();
    let mut facts = stock();
    facts.externals.clear();
    let r = resolve_install(&cat, &facts, &ticks(&SHADER_ROWS));
    assert_eq!(r.conflicts, vec![]);
    assert_eq!(r.plan.writes().len(), 8);
    assert!(r.plan.step("tess-topology").is_none());
    assert_eq!(
        recommendation(&r, "editor.tess-preview"),
        &RecommendationStatus::Unavailable {
            component: id("tess-topology"),
            reasons: vec![Reason::MissingExternal {
                component: id("tess-topology"),
                external: id("mtplugins"),
                detect: Some(path("bin/plugins/RadiantPlugins.dll")),
            }],
        }
    );
    // Ticking TessTopology on its own says why it can't.
    let r = resolve_install(&cat, &facts, &ticks(&["tess-topology"]));
    assert_eq!(r.plan.steps, vec![]);
    assert!(
        r.conflicts[0]
            .reasons
            .iter()
            .any(|x| matches!(x, Reason::MissingExternal { external, .. } if external.as_str() == "mtplugins"))
    );
}

// Row: Dragon installed.

#[test]
fn dragon_covers_the_linker_plugin() {
    let cat = catalogue();
    let mut facts = stock();
    facts.externals.insert(id("dragon"), External { version: Some(v("1.4.0")) });
    let r = resolve_install(&cat, &facts, &ticks(&SHADER_ROWS));
    assert_eq!(r.conflicts, vec![]);
    assert!(r.plan.step("mtp-linker-tessellation").is_none(), "starts unticked");
    assert!(r.plan.step("mtp-linker").is_none());
    assert!(r.plan.step("mtp-cod2map-tess-collision").is_some(), "Dragon doesn't do collision");
    assert_eq!(
        r.covered,
        vec![Covered {
            capability: cap("link.tessellation"),
            needed_by: id("blak-tessellation"),
            by: id("dragon"),
            alternatives: vec![id("mtp-linker-tessellation")],
        }]
    );
    assert!(
        !r.recommendations
            .iter()
            .any(|x| matches!(&x.need, Need::Capability(c) if c.name.ends_with("material-controls")))
    );

    // Ticking it covers links Dragon hands back to the stock linker.
    let r = resolve_install(
        &cat,
        &facts,
        &ticks(&["blak-frosted-glass", "blak-parallax", "blak-tessellation", "mtp-linker-tessellation"]),
    );
    assert_eq!(r.conflicts, vec![]);
    assert_eq!(requested_by(&r, "mtp-linker-tessellation"), &RequestedBy::user());
    assert_eq!(requested_by(&r, "mtp-linker"), &by(&["mtp-linker-tessellation"]));
    assert_eq!(r.covered.len(), 1, "the row still says it isn't required");
    assert_needs_first(&r, &[("mtp-linker", "mtp-linker-tessellation")]);
}

// Row: newer mtp-linker already installed by another setup.

#[test]
fn a_newer_host_is_kept_and_gains_a_dependant() {
    let cat = catalogue();
    let mut facts = stock();
    let mut host = cat.get(&id("mtp-linker")).unwrap().component.clone();
    host.summary = "0.2.0's entry".into();
    facts.installed.insert(
        id("mtp-linker"),
        Installed { version: v("0.2.0"), requested_by: RequestedBy::user(), component: host },
    );
    let r = resolve_install(&cat, &facts, &ticks(&SHADER_ROWS));
    assert_eq!(r.conflicts, vec![]);
    assert_eq!(
        r.plan.step("mtp-linker"),
        Some(&Step::Keep {
            id: id("mtp-linker"),
            version: v("0.2.0"),
            requested_by: RequestedBy { user: true, components: ids(&["mtp-linker-tessellation"]) },
        })
    );
    assert!(!r.plan.writes().contains(&"mtp-linker"), "never downgraded");
    assert_needs_first(&r, &[("mtp-linker", "mtp-linker-tessellation")]);
}

#[test]
fn a_newer_host_with_another_api_is_not_downgraded() {
    let cat = catalogue();
    let mut facts = stock();
    let mut host = cat.get(&id("mtp-linker")).unwrap().component.clone();
    host.provides = vec![cap("mtp.linker-host@2")];
    facts.installed.insert(
        id("mtp-linker"),
        Installed { version: v("0.2.0"), requested_by: RequestedBy::user(), component: host },
    );
    let r = resolve_install(&cat, &facts, &ticks(&SHADER_ROWS));
    let tess = r.conflicts.iter().find(|c| c.component.as_str() == "blak-tessellation").unwrap();
    assert!(tess.reasons.contains(&Reason::WouldDowngrade {
        component: id("mtp-linker"),
        installed: v("0.2.0"),
        offered: v("0.1.0"),
        needed: cap("mtp.linker-host@1"),
    }));
    assert!(r.plan.step("blak-parallax").is_some() && r.plan.step("blak-frosted-glass").is_some());
}

#[test]
fn an_older_install_is_upgraded_unless_that_breaks_a_dependant() {
    let cat = catalogue();
    let mut facts = stock();
    let host = cat.get(&id("mtp-linker")).unwrap().component.clone();
    facts.installed.insert(
        id("mtp-linker"),
        Installed { version: v("0.0.9"), requested_by: RequestedBy::user(), component: host.clone() },
    );
    let r = resolve_install(&cat, &facts, &ticks(&["mtp-linker"]));
    assert_eq!(
        r.plan.step("mtp-linker"),
        Some(&Step::Upgrade {
            id: id("mtp-linker"),
            from: v("0.0.9"),
            to: v("0.1.0"),
            requested_by: RequestedBy::user(),
        })
    );

    // An installed plugin from another release that only works with host API 0.
    let mut old_plugin = host;
    old_plugin.id = id("old-linker-plugin");
    old_plugin.provides = vec![];
    old_plugin.files = vec![];
    old_plugin.requires =
        vec![gsi_manifest::Requirement { need: Need::Capability(cap("mtp.linker-host@0")), why: None }];
    facts.installed.get_mut(&id("mtp-linker")).unwrap().component.provides = vec![cap("mtp.linker-host@0")];
    facts.installed.insert(
        id("old-linker-plugin"),
        Installed { version: v("1.0.0"), requested_by: RequestedBy::user(), component: old_plugin },
    );
    let r = resolve_install(&cat, &facts, &ticks(&["mtp-linker"]));
    assert_eq!(
        r.conflicts,
        vec![Conflict {
            component: id("mtp-linker"),
            reasons: vec![Reason::BreaksDependent {
                component: id("mtp-linker"),
                dependent: id("old-linker-plugin"),
                need: Need::Capability(cap("mtp.linker-host@0")),
            }],
        }]
    );
}

// Row: another linker hook in jansson64r.dll (the private bo3-linker-patches host, or anyone's). It is never released
// or named: whatever it calls itself, it provides nothing and is never replaced.

fn with_foreign_hook(product_name: Option<&str>) -> Facts {
    let mut f = stock();
    f.foreign.insert(path("bin/jansson64r.dll"), ForeignFile { product_name: product_name.map(str::to_owned) });
    f
}

fn assert_names_the_hook(reasons: &[Reason]) {
    let hook = reasons.iter().find_map(|x| match x {
        Reason::ForeignFile { component, path: p, what, .. } if component.as_str() == "mtp-linker" => Some((p, what)),
        _ => None,
    });
    let (p, what) = hook.unwrap_or_else(|| panic!("no foreign-hook reason: {reasons:?}"));
    assert_eq!(p.as_str(), "bin/jansson64r.dll");
    assert!(what.as_deref().unwrap().starts_with("another linker hook"));
}

#[test]
fn a_foreign_hook_with_dragon_installs_tessellation_and_skips_the_linker() {
    let cat = catalogue();
    for name in [None, Some("bo3-linker-patches")] {
        let mut facts = with_foreign_hook(name);
        facts.externals.insert(id("dragon"), External::default());
        let r = resolve_install(&cat, &facts, &ticks(&SHADER_ROWS));
        assert_eq!(r.conflicts, vec![], "{name:?}");
        assert!(r.plan.step("blak-tessellation").is_some());
        assert!(r.plan.step("mtp-linker").is_none() && r.plan.step("mtp-linker-tessellation").is_none());
        assert_eq!(r.covered[0].by, id("dragon"), "Dragon covers it, not the hook");
        assert_eq!(r.plan.writes().len(), 7);

        // Ticking the linker plugin anyway is refused: the hook is never replaced.
        let r = resolve_install(&cat, &facts, &ticks(&["mtp-linker-tessellation"]));
        assert_eq!(r.plan.steps, vec![]);
        assert_eq!(r.conflicts[0].component.as_str(), "mtp-linker-tessellation");
        assert_names_the_hook(&r.conflicts[0].reasons);
    }
}

#[test]
fn a_foreign_hook_without_dragon_blocks_tessellation() {
    let cat = catalogue();
    for name in [None, Some("bo3-linker-patches")] {
        let r = resolve_install(&cat, &with_foreign_hook(name), &ticks(&SHADER_ROWS));
        assert!(r.plan.step("mtp-linker").is_none());
        let [Conflict { component, reasons }] = &r.conflicts[..] else { panic!("{:?}", r.conflicts) };
        assert_eq!(component.as_str(), "blak-tessellation");
        assert!(reasons.contains(&Reason::Unsatisfied {
            component: id("blak-tessellation"),
            need: Need::Capability(cap("link.tessellation")),
        }));
        assert_names_the_hook(reasons);
        assert!(r.covered.is_empty(), "a foreign hook provides nothing, whatever its name");
        // The rows that don't need the linker still install.
        assert_eq!(sorted(r.plan.writes()), vec!["blak-frosted-glass", "blak-parallax", "blak-shader-common"]);
    }
}

// Row: unknown linker_modtools.exe build (Mod Tools updated).

fn mod_tools_updated() -> Facts {
    let mut f = stock();
    let other = sha(&"ab".repeat(32));
    f.tools.insert(path("bin/linker_modtools.exe"), ToolFingerprint { sha256: other.clone(), pe_timestamp: None });
    f.tools.insert(
        path("bin/cod2map64.exe"),
        ToolFingerprint { sha256: other, pe_timestamp: Some(PeTimestamp(0x6000_0000)) },
    );
    f
}

#[test]
fn mod_tools_updated_blocks_tessellation_and_installs_nothing_inert() {
    let cat = catalogue();
    let r = resolve_install(&cat, &mod_tools_updated(), &ticks(&SHADER_ROWS));
    let [Conflict { component, reasons }] = &r.conflicts[..] else { panic!("{:?}", r.conflicts) };
    assert_eq!(component.as_str(), "blak-tessellation");
    let mismatched: BTreeSet<&str> = reasons
        .iter()
        .filter_map(|x| match x {
            Reason::ToolMismatch { component, .. } => Some(component.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(mismatched, BTreeSet::from(["mtp-cod2map", "mtp-linker"]));
    assert!(!r.plan.writes().iter().any(|w| w.starts_with("mtp-")), "nothing inert installed");
    assert_eq!(sorted(r.plan.writes()), vec!["blak-frosted-glass", "blak-parallax", "blak-shader-common"]);
    assert!(!writes_into_bin(&cat, &r));
    assert!(!r.plan.gdtdb_update);

    // Dragon covers the linker, but collision is still required.
    let mut facts = mod_tools_updated();
    facts.externals.insert(id("dragon"), External::default());
    let r = resolve_install(&cat, &facts, &ticks(&SHADER_ROWS));
    let reasons = &r.conflicts[0].reasons;
    assert!(
        reasons
            .iter()
            .any(|x| matches!(x, Reason::ToolMismatch { component, .. } if component.as_str() == "mtp-cod2map"))
    );
    assert!(
        !reasons
            .iter()
            .any(|x| matches!(x, Reason::ToolMismatch { component, .. } if component.as_str() == "mtp-linker"))
    );

    // A missing tool is no match either.
    let mut facts = stock();
    facts.tools.clear();
    let r = resolve_install(&cat, &facts, &ticks(&["mtp-cod2map"]));
    assert!(matches!(&r.conflicts[0].reasons[..], [Reason::ToolMismatch { found: None, .. }]));
}

// Row: only Frosted glass ticked, Tessellation already installed.

#[test]
fn frosted_glass_alongside_installed_tessellation() {
    let cat = catalogue();
    let before = resolve_install(&cat, &stock(), &ticks(&["blak-parallax", "blak-tessellation"]));
    let facts = apply(&cat, &stock(), &before.plan);
    let r = resolve_install(&cat, &facts, &ticks(&["blak-frosted-glass"]));
    assert_eq!(r.conflicts, vec![]);
    assert_eq!(r.plan.writes(), vec!["blak-frosted-glass"]);
    assert_eq!(
        r.plan.step("blak-shader-common"),
        Some(&Step::Keep {
            id: id("blak-shader-common"),
            version: v("0.1.0"),
            requested_by: by(&["blak-frosted-glass", "blak-parallax", "blak-tessellation"]),
        })
    );
    assert!(r.plan.close_first.is_empty() && r.plan.busy.is_empty(), "shader files aren't held by any tool");
}

#[test]
fn frosted_glass_alone_touches_nothing_in_bin() {
    let cat = catalogue();
    let r = resolve_install(&cat, &stock(), &ticks(&["blak-frosted-glass"]));
    assert_eq!(r.plan.writes(), vec!["blak-shader-common", "blak-frosted-glass"]);
    assert!(!writes_into_bin(&cat, &r));
    let apex = |r: &Resolution| {
        r.recommendations.iter().any(|x| matches!(&x.need, Need::Component { id, .. } if id.as_str() == "apex"))
    };
    assert!(apex(&r));

    let mut facts = stock();
    facts.externals.insert(id("apex"), External { version: Some(v("0.3.2")) });
    assert!(!apex(&resolve_install(&cat, &facts, &ticks(&["blak-frosted-glass"]))));
    facts.externals.insert(id("apex"), External { version: Some(v("0.2.9")) });
    assert!(apex(&resolve_install(&cat, &facts, &ticks(&["blak-frosted-glass"]))), "APE-era Apex draws it flat grey");
}

// Row: linker or cod2map running.

#[test]
fn tools_running_is_one_preflight_for_the_whole_plan() {
    let cat = catalogue();
    let mut facts = stock();
    facts.running = ["LINKER_MODTOOLS.EXE", "radiant_modtools.exe", "notepad.exe"].map(str::to_owned).into();
    let r = resolve_install(&cat, &facts, &ticks(&SHADER_ROWS));
    assert_eq!(r.conflicts, vec![], "running tools don't change the plan");
    assert_eq!(
        r.plan.busy,
        ["AssetEditor_modtools.exe", "cod2map64.exe", "linker_modtools.exe", "radiant_modtools.exe"]
            .map(str::to_owned)
            .into()
    );
    assert_eq!(r.plan.close_first, ["linker_modtools.exe", "radiant_modtools.exe"].map(str::to_owned).into());
}

// Uninstalling one shader keeps the shared headers.

fn everything_installed(cat: &Catalogue) -> Facts {
    let r = resolve_install(cat, &stock(), &ticks(&SHADER_ROWS));
    apply(cat, &stock(), &r.plan)
}

#[test]
fn uninstalling_one_shader_keeps_the_shared_headers() {
    let cat = catalogue();
    let facts = everything_installed(&cat);
    let r = resolve_uninstall(&facts, &ids(&["blak-frosted-glass"]));
    assert_eq!(r.conflicts, vec![]);
    assert_eq!(r.plan.writes(), vec!["blak-frosted-glass"]);
    assert_eq!(
        r.plan.step("blak-shader-common"),
        Some(&Step::Keep {
            id: id("blak-shader-common"),
            version: v("0.1.0"),
            requested_by: by(&["blak-parallax", "blak-tessellation"]),
        })
    );
}

#[test]
fn uninstalling_tessellation_takes_the_patches_it_pulled_in() {
    let cat = catalogue();
    let facts = everything_installed(&cat);
    let r = resolve_uninstall(&facts, &ids(&["blak-tessellation"]));
    assert_eq!(r.conflicts, vec![]);
    assert_eq!(
        sorted(r.plan.writes()),
        vec![
            "blak-tessellation",
            "mtp-cod2map",
            "mtp-cod2map-tess-collision",
            "mtp-linker",
            "mtp-linker-tessellation",
            "tess-topology"
        ]
    );
    assert_eq!(
        r.plan.step("blak-parallax").and_then(Step::requested_by),
        Some(&RequestedBy::user()),
        "the user ticked Parallax; its receipt loses Tessellation"
    );
    // Dependents go first.
    let pos = |s: &str| r.plan.steps.iter().position(|x| x.id().as_str() == s).unwrap();
    assert!(pos("tess-topology") < pos("blak-tessellation"));
    assert!(pos("blak-tessellation") < pos("mtp-linker-tessellation"));
    assert!(pos("mtp-linker-tessellation") < pos("mtp-linker"));
    assert!(pos("mtp-cod2map-tess-collision") < pos("mtp-cod2map"));
    assert!(r.plan.gdtdb_update);

    // Patches the user installed themselves stay.
    let mut facts = everything_installed(&cat);
    facts.installed.get_mut(&id("mtp-linker-tessellation")).unwrap().requested_by.user = true;
    let r = resolve_uninstall(&facts, &ids(&["blak-tessellation"]));
    assert!(r.plan.step("mtp-linker-tessellation").is_some_and(|s| matches!(s, Step::Keep { .. })));
    assert!(r.plan.step("mtp-linker").is_none());
}

// Uninstalling a host that something still needs.

#[test]
fn uninstalling_a_host_something_needs_is_refused() {
    let cat = catalogue();
    let facts = everything_installed(&cat);
    let r = resolve_uninstall(&facts, &ids(&["mtp-linker"]));
    assert_eq!(r.plan, Plan::default());
    assert_eq!(
        r.conflicts,
        vec![Conflict {
            component: id("mtp-linker"),
            reasons: vec![Reason::StillNeeded {
                component: id("mtp-linker"),
                needed_by: id("mtp-linker-tessellation"),
                need: Need::Capability(cap("mtp.linker-host@1")),
            }],
        }]
    );

    // The plugin itself is needed by Tessellation, unless Dragon links.
    let r = resolve_uninstall(&facts, &ids(&["mtp-linker-tessellation"]));
    assert!(
        matches!(&r.conflicts[0].reasons[..], [Reason::StillNeeded { needed_by, .. }] if needed_by.as_str() == "blak-tessellation")
    );
    let mut with_dragon = facts.clone();
    with_dragon.externals.insert(id("dragon"), External::default());
    let r = resolve_uninstall(&with_dragon, &ids(&["mtp-linker-tessellation"]));
    assert_eq!(r.conflicts, vec![]);
    assert_eq!(r.plan.writes(), vec!["mtp-linker-tessellation", "mtp-linker"], "the host it pulled in goes with it");

    // A preview the user installed themselves keeps Tessellation.
    let mut facts = everything_installed(&cat);
    facts.installed.get_mut(&id("tess-topology")).unwrap().requested_by.user = true;
    let r = resolve_uninstall(&facts, &ids(&["blak-tessellation"]));
    assert!(
        matches!(&r.conflicts[0].reasons[..], [Reason::StillNeeded { needed_by, .. }] if needed_by.as_str() == "tess-topology")
    );

    let r = resolve_uninstall(&facts, &ids(&["apex"]));
    assert_eq!(r.conflicts[0].reasons, vec![Reason::NotInstalled { component: id("apex") }]);
}

#[test]
fn unknown_components_are_conflicts() {
    let r = resolve_install(&catalogue(), &stock(), &ticks(&["nope"]));
    assert_eq!(
        r.conflicts,
        vec![Conflict { component: id("nope"), reasons: vec![Reason::UnknownComponent { component: id("nope") }] }]
    );
}
