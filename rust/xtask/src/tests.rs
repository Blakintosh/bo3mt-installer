use std::io::{Cursor, Write};
use std::path::Path;

use crate::bundle::{build, read_source, read_sources};
use crate::catalogue::{check, load_dir};
use crate::{pack, train, workspace};

/// A release zip at `dir/<release>-<version>-win-x64.zip` with `components.json` inside, owning `files`.
fn release(dir: &Path, release: &str, version: &str, component: &str, extra: &str, files: &[&str]) {
    let entries: Vec<String> = files.iter().map(|f| format!(r#"{{ "path": "{f}" }}"#)).collect();
    let manifest = format!(
        r#"{{ "schema": "gscode.components/0", "release": "{release}", "repo": "Blakintosh/{release}",
            "components": [{{ "id": "{component}", "name": "{component}", "summary": "test", {extra}
                             "files": [{}] }}] }}"#,
        entries.join(", ")
    );
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("components.json", options).unwrap();
    zip.write_all(manifest.as_bytes()).unwrap();
    for f in files {
        zip.start_file(*f, options).unwrap();
        zip.write_all(f.as_bytes()).unwrap();
    }
    std::fs::write(dir.join(format!("{release}-{version}-win-x64.zip")), zip.finish().unwrap().into_inner()).unwrap();
}

fn setup(dir: &Path, id: &str, roots: &[&str], releases: &[&str]) {
    let json = serde_json::json!({
        "schema": "gscode.bundle/0", "id": id, "title": id, "summary": "A test setup.", "icon": id,
        "roots": roots, "releases": releases,
    });
    std::fs::write(dir.join(format!("{id}.json")), serde_json::to_vec_pretty(&json).unwrap()).unwrap();
}

#[test]
fn releases_that_fit_pass_the_catalogue_check() {
    let dir = tempfile::tempdir().unwrap();
    release(dir.path(), "alpha", "1.0.0", "alpha", r#""provides": ["alpha.api@1"],"#, &["bin/alpha.dll"]);
    release(
        dir.path(),
        "beta",
        "0.2.0",
        "beta",
        r#""requires": [{ "capability": "alpha.api@1" }, { "external": "mtplugins" }, { "capability": "link.tessellation" }],"#,
        &["bin/beta.dll"],
    );
    assert_eq!(check(&load_dir(dir.path()).unwrap()), Vec::<String>::new());
}

#[test]
fn a_path_owned_by_two_releases_fails_the_catalogue_check() {
    let dir = tempfile::tempdir().unwrap();
    release(dir.path(), "alpha", "1.0.0", "alpha", "", &["bin/shared.dll"]);
    release(dir.path(), "beta", "1.0.0", "beta", "", &["BIN/Shared.dll"]);
    let problems = check(&load_dir(dir.path()).unwrap());
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("belongs to both alpha and beta"), "{problems:?}");
}

#[test]
fn an_unmet_requirement_fails_the_catalogue_check() {
    let dir = tempfile::tempdir().unwrap();
    release(
        dir.path(),
        "beta",
        "1.0.0",
        "beta",
        r#""requires": [{ "capability": "alpha.api@1" }, { "component": "apex", "version": ">=0.3" }, { "external": "nobody" }],"#,
        &["bin/beta.dll"],
    );
    let problems = check(&load_dir(dir.path()).unwrap());
    assert_eq!(
        problems,
        [
            "beta requires alpha.api@1, which no release or known external provides",
            "beta requires external nobody, which no release or known external provides",
        ]
    );
}

#[test]
fn two_versions_of_a_release_fail_the_catalogue_check() {
    let dir = tempfile::tempdir().unwrap();
    release(dir.path(), "alpha", "1.0.0", "alpha", "", &["bin/alpha.dll"]);
    release(dir.path(), "alpha", "1.1.0", "alpha", "", &["bin/alpha.dll"]);
    let problems = check(&load_dir(dir.path()).unwrap());
    assert!(problems.iter().any(|p| p.contains("more than once")), "{problems:?}");
}

#[test]
fn a_setup_that_leaves_out_a_requirement_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    release(dir.path(), "alpha", "1.0.0", "alpha", r#""provides": ["alpha.api@1"],"#, &["bin/alpha.dll"]);
    release(dir.path(), "beta", "1.0.0", "beta", r#""requires": [{ "capability": "alpha.api@1" }],"#, &["bin/b.dll"]);
    let bundles = tempfile::tempdir().unwrap();
    setup(bundles.path(), "beta", &["beta"], &["beta"]);
    let source = read_source(&bundles.path().join("beta.json")).unwrap();
    let out = tempfile::tempdir().unwrap();
    let err = build(&source, &load_dir(dir.path()).unwrap(), b"MZ", out.path()).unwrap_err();
    assert!(err.contains("doesn't carry everything it needs"), "{err}");
}

#[test]
fn a_setup_with_a_forbidden_string_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    release(dir.path(), "alpha", "1.0.0", "alpha", "", &["bin/alpha.dll"]);
    let bundles = tempfile::tempdir().unwrap();
    setup(bundles.path(), "alpha", &["alpha"], &["alpha"]);
    let source = read_source(&bundles.path().join("alpha.json")).unwrap();
    let out = tempfile::tempdir().unwrap();
    let app = br"MZ panicked at C:\Users\someone\.cargo\registry\src\x.rs";
    let err = build(&source, &load_dir(dir.path()).unwrap(), app, out.path()).unwrap_err();
    assert!(err.contains(r":\Users\"), "{err}");
    assert!(!out.path().join("alpha-setup.exe").exists());
}

#[test]
fn the_train_builds_every_setup_with_sums_and_notes() {
    let releases = tempfile::tempdir().unwrap();
    release(releases.path(), "alpha", "1.0.0", "alpha", "", &["bin/alpha.dll"]);
    release(releases.path(), "beta", "2.1.0", "beta", "", &["bin/beta.dll"]);
    release(releases.path(), "gamma", "0.1.0", "gamma", "", &["bin/gamma.dll"]);
    let bundles = tempfile::tempdir().unwrap();
    setup(bundles.path(), "alpha", &["alpha"], &["alpha"]);
    setup(bundles.path(), "both", &["beta"], &["alpha", "beta"]);
    let app = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(app.path(), b"MZ stand-in").unwrap();
    let out = tempfile::tempdir().unwrap();
    let built = train::train(releases.path(), app.path(), bundles.path(), out.path()).unwrap();
    assert_eq!(built.setups, ["alpha-setup.exe", "both-setup.exe"]);
    assert_eq!(built.unused, ["gamma-0.1.0-win-x64.zip"]);
    let sums = std::fs::read_to_string(out.path().join(train::SUMS)).unwrap();
    let both = gsi_facts::sha256_bytes(&std::fs::read(out.path().join("both-setup.exe")).unwrap());
    assert!(sums.contains(&format!("{both}  both-setup.exe\n")), "{sums}");
    let notes = std::fs::read_to_string(out.path().join(train::NOTES)).unwrap();
    assert!(notes.contains("| alpha | `alpha` | 1.0.0 | carried |"), "{notes}");
    assert!(notes.contains("| beta | `beta` | 2.1.0 | choice |"), "{notes}");
}

#[test]
fn every_committed_setup_reads() {
    let sources = read_sources(&workspace().join("..").join("bundles")).unwrap();
    let ids: Vec<&str> = sources.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["apex", "blackbird", "blak-shaders", "dragon", "mt-patches", "stocklib", "ultrasound"]);
}

const MT_PATCHES: &str = r"J:\Github\bo3-mt-patches\artifacts\mt-patches-0.1.0-win-x64.zip";
const BLAK_SHADERS: &str = r"J:\Github\bo3-shaders\artifacts\blak-shaders-0.1.0-win-x64.zip";
const TESS_TOPOLOGY: &str = r"J:\Github\mt-plugins\TessTopology";
/// Any small exe will do until the app exists.
const STAND_IN: &str = r"C:\Windows\System32\whoami.exe";

/// The real mt-patches and blak-shaders zips (and TessTopology, packed from its build folder) bundled onto a stand-in
/// exe and read back the way the setup reads itself.
#[test]
#[ignore = "needs the real release zips: cargo xtask check"]
fn the_real_releases_bundle_and_read_back() {
    let releases = tempfile::tempdir().unwrap();
    for zip in [MT_PATCHES, BLAK_SHADERS] {
        let zip = Path::new(zip);
        std::fs::copy(zip, releases.path().join(zip.file_name().unwrap())).unwrap();
    }
    let version = gsi_manifest::Version::new(1, 0, 0);
    let packed = pack::pack(Path::new(TESS_TOPOLOGY), &version, releases.path()).unwrap();
    assert_eq!(packed.file_name().unwrap(), "tess-topology-1.0.0-win-x64.zip");
    let loaded = load_dir(releases.path()).unwrap();
    assert_eq!(check(&loaded), Vec::<String>::new());

    let app = std::fs::read(STAND_IN).unwrap();
    let out = tempfile::tempdir().unwrap();
    let bundles = workspace().join("..").join("bundles");
    for (id, components) in [("mt-patches", 4), ("blak-shaders", 9)] {
        let source = read_source(&bundles.join(format!("{id}.json"))).unwrap();
        let (exe, _) = build(&source, &loaded, &app, out.path()).unwrap();
        let image = std::fs::read(&exe).unwrap();
        assert!(image.starts_with(&app), "{id}: the app's bytes come first, unchanged");

        let bundle = gsi_bundle::Bundle::from_exe(&exe).unwrap().unwrap();
        assert_eq!(bundle.id().as_str(), id);
        assert_eq!(bundle.roots(), source.roots.as_slice());
        let names: Vec<&str> = bundle.releases().iter().map(|r| r.name.as_str()).collect();
        let wanted: Vec<&str> = source.releases.iter().map(|r| r.as_str()).collect();
        assert_eq!(names, wanted);
        assert_eq!(bundle.catalogue().iter().count(), components, "{id}");
        for r in bundle.releases() {
            for c in r.components() {
                for f in &c.files {
                    let path = f.source_path().unwrap();
                    assert_eq!(gsi_facts::sha256_bytes(&r.read(path).unwrap()), r.hash(path).unwrap());
                }
            }
        }
    }
    // The stand-in itself carries no bundle.
    assert!(gsi_bundle::Bundle::from_exe(Path::new(STAND_IN)).unwrap().is_none());
}
