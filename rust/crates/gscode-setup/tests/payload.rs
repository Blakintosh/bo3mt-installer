//! T1: `DevFolder` reads a bundle folder the way gsi-bundle will: bundle.json, then each release zip checked
//! against its SHA-256, with a manifest inside the zip or beside it.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::io::Write as _;
use std::path::Path;

use gscode_setup::payload::{DevFolder, PayloadSource};

const MANIFEST: &str = r#"{ "schema": "gscode.components/0", "release": "demo", "repo": "x/demo",
  "components": [{ "id": "demo", "name": "Demo", "summary": "A demo.", "files": [{ "path": "bin/demo.dll" }] }] }"#;

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut out);
    for (name, bytes) in entries {
        z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(bytes).unwrap();
    }
    z.finish().unwrap();
    out.into_inner()
}

fn bundle(dir: &Path, zip_bytes: &[u8], sha: &str, roots: &str) {
    std::fs::write(dir.join("demo-1.0.0-win-x64.zip"), zip_bytes).unwrap();
    let json = format!(
        r#"{{ "schema": "gscode.bundle/0", "id": "demo", "title": "Demo", "summary": "A demo setup.", "icon": "demo.png",
            "roots": [{roots}], "releases": [{{ "file": "demo-1.0.0-win-x64.zip", "sha256": "{sha}" }}] }}"#
    );
    std::fs::write(dir.join("bundle.json"), json).unwrap();
}

#[test]
fn reads_a_bundle_folder() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = zip(&[("demo.json", MANIFEST.as_bytes()), ("bin/demo.dll", b"dll")]);
    bundle(dir.path(), &bytes, &gsi_facts::sha256_bytes(&bytes), r#""demo""#);
    let p = DevFolder::open(dir.path()).unwrap();
    assert_eq!((p.bundle_id(), p.title(), p.summary()), ("demo", "Demo", "A demo setup."));
    assert_eq!(p.roots().iter().map(|r| r.as_str()).collect::<Vec<_>>(), ["demo"]);
    assert_eq!(p.icon(), Some(dir.path().join("demo.png").as_path()));
    let releases = p.releases();
    assert_eq!(releases.len(), 1);
    assert_eq!(releases[0].version.to_string(), "1.0.0");
}

#[test]
fn a_zip_without_a_manifest_reads_the_one_beside_it() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = zip(&[("bin/demo.dll", b"dll")]);
    bundle(dir.path(), &bytes, &gsi_facts::sha256_bytes(&bytes), r#""demo""#);
    std::fs::write(dir.path().join("demo.components.json"), MANIFEST).unwrap();
    assert!(DevFolder::open(dir.path()).is_ok());
}

#[test]
fn refuses_a_zip_that_doesnt_match_its_hash() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = zip(&[("demo.json", MANIFEST.as_bytes()), ("bin/demo.dll", b"dll")]);
    bundle(dir.path(), &bytes, &"0".repeat(64), r#""demo""#);
    let e = DevFolder::open(dir.path()).unwrap_err();
    assert!(e.contains("doesn't match"), "{e}");
}

#[test]
fn refuses_a_root_no_release_carries() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = zip(&[("demo.json", MANIFEST.as_bytes()), ("bin/demo.dll", b"dll")]);
    bundle(dir.path(), &bytes, &gsi_facts::sha256_bytes(&bytes), r#""demo", "other""#);
    let e = DevFolder::open(dir.path()).unwrap_err();
    assert!(e.contains("other"), "{e}");
}

#[test]
fn refuses_another_schema() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("bundle.json"),
        r#"{ "schema": "gscode.bundle/9", "id": "x", "title": "X", "summary": "", "roots": [], "releases": [] }"#,
    )
    .unwrap();
    assert!(DevFolder::open(dir.path()).unwrap_err().contains("gscode.bundle/9"));
}

#[test]
fn reads_a_bo3mt_bundle_folder_and_a_legacy_gscode_one() {
    for schema in ["bo3mt.bundle/0", "gscode.bundle/0"] {
        let dir = tempfile::tempdir().unwrap();
        let bytes = zip(&[("demo.json", MANIFEST.as_bytes()), ("bin/demo.dll", b"dll")]);
        bundle(dir.path(), &bytes, &gsi_facts::sha256_bytes(&bytes), r#""demo""#);
        let json = std::fs::read_to_string(dir.path().join("bundle.json")).unwrap();
        std::fs::write(dir.path().join("bundle.json"), json.replace("gscode.bundle/0", schema)).unwrap();
        let p = DevFolder::open(dir.path()).unwrap_or_else(|e| panic!("{schema}: {e}"));
        assert_eq!(p.bundle_id(), "demo", "{schema}");
    }
    assert_eq!(gscode_setup::payload::SCHEMA, "bo3mt.bundle/0");
    assert_eq!(gscode_setup::payload::LEGACY_SCHEMA, "gscode.bundle/0");
}
