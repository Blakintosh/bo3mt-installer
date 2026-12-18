//! The three manifests committed in P0 (copied from bo3-mt-patches, bo3-shaders and mt-plugins/TessTopology), the
//! two packed ones release.ps1 wrote into the 0.1.0 zips, and the file list of the blak-shaders 0.1.0 zip.

#![allow(clippy::unwrap_used, clippy::panic)]

use gsi_manifest::{
    After, Capability, ComponentId, FileSpec, Manifest, ManifestError, Need, RelPath, check_catalogue, expand, parse,
};

const MT_PATCHES: &[u8] = include_bytes!("fixtures/mt-patches.components.json");
const BLAK_SHADERS: &[u8] = include_bytes!("fixtures/blak-shaders.components.json");
const TESS_TOPOLOGY: &[u8] = include_bytes!("fixtures/tess-topology.components.json");
const MT_PATCHES_PACKED: &[u8] = include_bytes!("fixtures/mt-patches-0.1.0.packed.json");
const BLAK_SHADERS_PACKED: &[u8] = include_bytes!("fixtures/blak-shaders-0.1.0.packed.json");
const BLAK_SHADERS_FILES: &str = include_str!("fixtures/blak-shaders-0.1.0.files.txt");

fn ok(bytes: &[u8]) -> Manifest {
    match parse(bytes) {
        Ok(m) => m,
        Err(errors) => panic!("{}", errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n")),
    }
}

fn id(s: &str) -> ComponentId {
    ComponentId::new(s).unwrap()
}

fn shader_files() -> Vec<RelPath> {
    BLAK_SHADERS_FILES.lines().filter(|l| !l.is_empty()).map(|l| RelPath::new(l).unwrap()).collect()
}

#[test]
fn mt_patches_parses() {
    let m = ok(MT_PATCHES);
    assert_eq!(m.release.as_str(), "mt-patches");
    assert_eq!(m.components.len(), 4);
    let linker = m.component(&id("mtp-linker")).unwrap();
    assert_eq!(linker.provides, vec![Capability::parse("mtp.linker-host@1").unwrap()]);
    assert!(linker.targets[0].is_checked());
    let proxy = &linker.files[0];
    assert_eq!(proxy.proxy_for.as_ref().unwrap().as_str(), "bin/jansson64r_orig.dll");
    assert_eq!(proxy.originals[0].size, 51200);
    assert_eq!(linker.conflicts[0].file.as_str(), "bin/jansson64r.dll");
    let cod2map = m.component(&id("mtp-cod2map")).unwrap();
    assert_eq!(cod2map.targets[0].pe_timestamp.unwrap().0, 0x5df4_499b);
    let collision = m.component(&id("mtp-cod2map-tess-collision")).unwrap();
    assert!(collision.needs_gdtdb_update());
    assert_eq!(collision.files[1].after, Some(After::GdtdbUpdate));
}

#[test]
fn blak_shaders_parses_and_expands_to_the_zip() {
    let m = ok(BLAK_SHADERS);
    assert_eq!(m.components.len(), 4);
    let tess = m.component(&id("blak-tessellation")).unwrap();
    assert_eq!(tess.requires.len(), 4);
    assert_eq!(tess.recommends.len(), 2);
    let glass = m.component(&id("blak-frosted-glass")).unwrap();
    assert!(matches!(&glass.recommends[0].need, Need::Component { id, version: Some(v) }
        if id.as_str() == "apex" && v.to_string() == ">=0.3"));

    let expanded = expand(&m, &shader_files()).unwrap();
    let counts: Vec<(&str, usize)> = expanded.components.iter().map(|c| (c.id.as_str(), c.files.len())).collect();
    // The counts the design's component table gives.
    assert_eq!(
        counts,
        vec![("blak-shader-common", 14), ("blak-parallax", 12), ("blak-tessellation", 38), ("blak-frosted-glass", 8)]
    );
    assert!(expanded.components.iter().flat_map(|c| &c.files).all(|f| matches!(f.spec, FileSpec::Path(_))));
}

#[test]
fn expansion_agrees_with_release_ps1() {
    let packed = ok(BLAK_SHADERS_PACKED);
    let expanded = expand(&ok(BLAK_SHADERS), &shader_files()).unwrap();
    for (ours, theirs) in expanded.components.iter().zip(&packed.components) {
        let mut a: Vec<&RelPath> = ours.files.iter().filter_map(|f| f.path()).collect();
        let mut b: Vec<&RelPath> = theirs.files.iter().filter_map(|f| f.path()).collect();
        a.sort();
        b.sort();
        assert_eq!(a, b, "{}", ours.id);
    }
}

#[test]
fn tess_topology_parses() {
    let m = ok(TESS_TOPOLOGY);
    let c = &m.components[0];
    assert_eq!(c.id.as_str(), "tess-topology");
    assert!(matches!(&c.requires[0].need, Need::External { id, detect: Some(p) }
        if id.as_str() == "mtplugins" && p.as_str() == "bin/plugins/RadiantPlugins.dll"));
    assert!(!c.targets[0].is_checked(), "a note-only target fingerprints nothing");
    assert_eq!(c.files.len(), 6);
}

#[test]
fn packed_manifests_parse() {
    let mtp = ok(MT_PATCHES_PACKED);
    assert_eq!(mtp.version.as_ref().unwrap().to_string(), "0.1.0");
    assert!(mtp.components.iter().flat_map(|c| &c.files).all(|f| f.sha256.is_some() && f.size.is_some()));
    let shaders = ok(BLAK_SHADERS_PACKED);
    assert_eq!(shaders.components.iter().map(|c| c.files.len()).sum::<usize>(), 72);
}

#[test]
fn the_three_releases_form_one_catalogue() {
    let all = [ok(MT_PATCHES), ok(BLAK_SHADERS), ok(TESS_TOPOLOGY)];
    assert_eq!(check_catalogue(&all), vec![]);
}

// Validation failures.

fn errors(json: &str) -> Vec<ManifestError> {
    parse(json.as_bytes()).unwrap_err()
}

const HEAD: &str = r#""schema": "gscode.components/0", "release": "t", "repo": "o/t""#;

#[test]
fn unknown_fields_are_refused_at_every_level() {
    for (json, field) in [
        (format!(r#"{{ {HEAD}, "components": [], "extra": 1 }}"#), "extra"),
        (
            format!(
                r#"{{ {HEAD}, "components": [{{ "id": "a", "name": "A", "summary": "", "files": [], "provide": [] }}] }}"#
            ),
            "provide",
        ),
        (
            format!(
                r#"{{ {HEAD}, "components": [{{ "id": "a", "name": "A", "summary": "", "files": [{{ "path": "x", "proxy": "y" }}] }}] }}"#
            ),
            "proxy",
        ),
        (
            format!(
                r#"{{ {HEAD}, "components": [{{ "id": "a", "name": "A", "summary": "", "files": [], "requires": [{{ "capability": "x", "major": 1 }}] }}] }}"#
            ),
            "major",
        ),
    ] {
        let e = errors(&json);
        assert!(matches!(&e[..], [ManifestError::UnknownField { field: f, .. }] if f == field), "{e:?}");
    }
}

#[test]
fn duplicate_ids_are_refused() {
    let e = errors(&format!(
        r#"{{ {HEAD}, "components": [{{ "id": "a", "name": "A", "summary": "", "files": [] }},
                                    {{ "id": "a", "name": "A", "summary": "", "files": [] }}] }}"#
    ));
    assert_eq!(e, vec![ManifestError::DuplicateId { id: id("a") }]);
}

#[test]
fn a_file_owned_twice_is_refused() {
    let e = errors(&format!(
        r#"{{ {HEAD}, "components": [{{ "id": "a", "name": "A", "summary": "", "files": [{{ "path": "bin/x.dll" }}] }},
                                    {{ "id": "b", "name": "B", "summary": "", "files": [{{ "path": "BIN/X.dll" }}] }}] }}"#
    ));
    assert!(
        matches!(&e[..], [ManifestError::OwnedTwice { first, second, .. }] if first == &id("a") && second == &id("b"))
    );

    // A proxy's _orig counts as owned too.
    let e = errors(&format!(
        r#"{{ {HEAD}, "components": [{{ "id": "a", "name": "A", "summary": "", "files": [
              {{ "path": "bin/j.dll", "proxyFor": "bin/j_orig.dll", "originals": [{{ "sha256": "{0}", "size": 1 }}] }}] }},
            {{ "id": "b", "name": "B", "summary": "", "files": [{{ "path": "bin/j_orig.dll" }}] }}] }}"#,
        "0".repeat(64)
    ));
    assert!(matches!(&e[..], [ManifestError::OwnedTwice { .. }]), "{e:?}");

    // Overlapping globs only show up against a file list.
    let m = parse(
        format!(
            r#"{{ {HEAD}, "components": [{{ "id": "a", "name": "A", "summary": "", "files": [{{ "glob": "s/*.h" }}] }},
                                        {{ "id": "b", "name": "B", "summary": "", "files": [{{ "glob": "s/x*" }}] }}] }}"#
        )
        .as_bytes(),
    )
    .unwrap();
    let e = expand(&m, &[RelPath::new("s/x.h").unwrap()]).unwrap_err();
    assert!(matches!(&e[..], [ManifestError::OwnedTwice { .. }]), "{e:?}");
}

#[test]
fn a_glob_that_matches_nothing_is_refused() {
    let mut m = ok(BLAK_SHADERS);
    let mut files = shader_files();
    files.retain(|p| !p.as_str().contains("frosted_glass.hlsl"));
    let e = expand(&m, &files).unwrap_err();
    assert!(
        matches!(&e[..], [ManifestError::GlobMatchesNothing { component, glob }]
        if component.as_str() == "blak-frosted-glass" && glob.as_str().ends_with("blak_frosted_glass.hlsl")),
        "{e:?}"
    );

    // And the converse: a shipped file nobody owns.
    m.components.retain(|c| c.id.as_str() != "blak-frosted-glass");
    let e = expand(&m, &shader_files()).unwrap_err();
    assert_eq!(e.len(), 8);
    assert!(e.iter().all(|e| matches!(e, ManifestError::Unowned { .. })));
}

#[test]
fn shape_errors() {
    let bad = [
        // Two kinds in one requirement.
        r#"{ "id": "a", "name": "A", "summary": "", "files": [], "requires": [{ "capability": "x", "component": "y" }] }"#,
        // Path and glob together.
        r#"{ "id": "a", "name": "A", "summary": "", "files": [{ "path": "x", "glob": "y*" }] }"#,
        // Backslash path.
        r#"{ "id": "a", "name": "A", "summary": "", "files": [{ "path": "bin\\x.dll" }] }"#,
        // Uppercase id.
        r#"{ "id": "A", "name": "A", "summary": "", "files": [] }"#,
        // ? in a glob.
        r#"{ "id": "a", "name": "A", "summary": "", "files": [{ "glob": "x?.h" }] }"#,
    ];
    for c in bad {
        let e = errors(&format!(r#"{{ {HEAD}, "components": [{c}] }}"#));
        assert!(matches!(&e[..], [ManifestError::Parse { .. }]), "{c}: {e:?}");
    }
    let e = errors(&format!(
        r#"{{ {HEAD}, "components": [{{ "id": "a", "name": "A", "summary": "", "files": [{{ "path": "x", "proxyFor": "y" }}],
             "targets": [{{ "sha256": "{0}" }}], "requires": [{{ "component": "a" }}] }}] }}"#,
        "0".repeat(64)
    ));
    assert!(e.contains(&ManifestError::ProxyWithoutOriginals { component: id("a"), path: RelPath::new("x").unwrap() }));
    assert!(e.contains(&ManifestError::BadTarget { component: id("a") }));
    assert!(e.contains(&ManifestError::RequiresItself { component: id("a") }));
    assert_eq!(
        errors(r#"{ "schema": "gscode.components/1", "release": "t", "repo": "o/t", "components": [] }"#),
        vec![ManifestError::Schema { found: "gscode.components/1".to_owned() }]
    );
}

#[test]
fn round_trips() {
    for bytes in [MT_PATCHES, BLAK_SHADERS, TESS_TOPOLOGY, MT_PATCHES_PACKED] {
        let m = ok(bytes);
        let again = ok(serde_json::to_string(&m).unwrap().as_bytes());
        assert_eq!(m, again);
    }
}
