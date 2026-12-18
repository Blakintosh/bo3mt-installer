use std::collections::BTreeMap;
use std::io::{Cursor, Write};

use super::*;

fn manifest(release: &str, component: &str, path: &str) -> String {
    format!(
        r#"{{ "schema": "gscode.components/0", "release": "{release}", "repo": "Blakintosh/{release}",
            "components": [{{ "id": "{component}", "name": "{component}", "summary": "test",
                             "files": [{{ "path": "{path}" }}] }}] }}"#
    )
}

/// A release zip holding `files`, plus `components.json` when `inner` is given.
fn release_zip(inner: Option<&str>, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    if let Some(m) = inner {
        zip.start_file("components.json", options).unwrap();
        zip.write_all(m.as_bytes()).unwrap();
    }
    for (name, bytes) in files {
        zip.start_file(*name, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn sha(bytes: &[u8]) -> Sha256 {
    Sha256::new(sha256_bytes(bytes)).unwrap()
}

struct Fixture {
    spec: BundleSpec,
    files: BTreeMap<String, Vec<u8>>,
}

impl Fixture {
    /// Two releases: alpha with its manifest inside, beta (a pre-manifest product) with it beside.
    fn new() -> Self {
        let alpha = release_zip(Some(&manifest("alpha", "alpha", "bin/alpha.dll")), &[("bin/alpha.dll", b"alpha")]);
        let beta = release_zip(None, &[("bin/beta.exe", b"beta")]);
        let beta_manifest = manifest("beta", "beta", "bin/beta.exe").into_bytes();
        let spec = BundleSpec {
            schema: SCHEMA.to_owned(),
            id: ComponentId::new("alpha").unwrap(),
            title: "Alpha".to_owned(),
            summary: "Alpha and beta".to_owned(),
            icon: "alpha".to_owned(),
            roots: vec![ComponentId::new("alpha").unwrap()],
            releases: vec![
                Locked { file: "alpha-1.2.3-win-x64.zip".to_owned(), sha256: sha(&alpha), manifest: None },
                Locked {
                    file: "beta-0.9.0-win-x64.zip".to_owned(),
                    sha256: sha(&beta),
                    manifest: Some(LockedFile { file: "beta.components.json".to_owned(), sha256: sha(&beta_manifest) }),
                },
            ],
        };
        let files = BTreeMap::from([
            ("alpha-1.2.3-win-x64.zip".to_owned(), alpha),
            ("beta-0.9.0-win-x64.zip".to_owned(), beta),
            ("beta.components.json".to_owned(), beta_manifest),
        ]);
        Self { spec, files }
    }

    fn payload(&self) -> Vec<u8> {
        write_payload(&self.spec, &self.files).unwrap()
    }
}

#[test]
fn a_sealed_exe_reads_back() {
    let fx = Fixture::new();
    let exe = seal(b"MZ stand-in exe", &fx.payload()).unwrap();
    let bundle = Bundle::from_image(&exe).unwrap().unwrap();
    assert_eq!(bundle.spec(), &fx.spec);
    let names: Vec<_> = bundle.releases().iter().map(|r| (r.name.as_str(), r.version.to_string())).collect();
    assert_eq!(names, [("alpha", "1.2.3".to_owned()), ("beta", "0.9.0".to_owned())]);
    let catalogue = bundle.catalogue();
    let beta = catalogue.get(&ComponentId::new("beta").unwrap()).unwrap();
    assert_eq!(beta.version.to_string(), "0.9.0");
}

#[test]
fn an_exe_without_a_bundle_reads_as_none() {
    assert!(Bundle::from_image(b"MZ a development build").unwrap().is_none());
}

#[test]
fn the_payload_is_the_same_for_the_same_inputs() {
    assert_eq!(Fixture::new().payload(), Fixture::new().payload());
}

#[test]
fn an_exe_is_sealed_once() {
    let exe = seal(b"MZ", &Fixture::new().payload()).unwrap();
    assert!(matches!(seal(&exe, b"again"), Err(BundleError::AlreadyBundled)));
}

#[test]
fn a_damaged_payload_is_refused() {
    let mut exe = seal(b"MZ", &Fixture::new().payload()).unwrap();
    exe[10] ^= 0xff;
    assert!(matches!(Bundle::from_image(&exe), Err(BundleError::Damaged)));
}

#[test]
fn a_release_that_does_not_match_its_pin_is_refused() {
    let mut fx = Fixture::new();
    fx.files.insert(
        "alpha-1.2.3-win-x64.zip".to_owned(),
        release_zip(Some(&manifest("alpha", "alpha", "bin/alpha.dll")), &[("bin/alpha.dll", b"tampered")]),
    );
    let err = Bundle::from_payload(&fx.payload()).unwrap_err();
    assert!(matches!(&err, BundleError::Mismatch { file, .. } if file == "alpha-1.2.3-win-x64.zip"), "{err}");
}

#[test]
fn a_missing_release_is_refused() {
    let mut fx = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(SPEC_FILE), serde_json::to_vec(&fx.spec).unwrap()).unwrap();
    fx.files.remove("beta-0.9.0-win-x64.zip");
    for (name, bytes) in &fx.files {
        std::fs::write(dir.path().join(name), bytes).unwrap();
    }
    let err = Bundle::from_dir(dir.path()).unwrap_err();
    assert!(matches!(&err, BundleError::Missing(file) if file == "beta-0.9.0-win-x64.zip"), "{err}");
    // And a payload can't be written without it either.
    assert!(matches!(write_payload(&fx.spec, &fx.files), Err(BundleError::Missing(_))));
}

#[test]
fn a_folder_reads_like_a_payload() {
    let fx = Fixture::new();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(SPEC_FILE), serde_json::to_vec_pretty(&fx.spec).unwrap()).unwrap();
    for (name, bytes) in &fx.files {
        std::fs::write(dir.path().join(name), bytes).unwrap();
    }
    let bundle = Bundle::from_dir(dir.path()).unwrap();
    assert_eq!(bundle.releases().len(), 2);
    assert_eq!(bundle.roots(), [ComponentId::new("alpha").unwrap()]);
}

#[test]
fn a_file_the_spec_does_not_name_is_refused() {
    let fx = Fixture::new();
    let payload = {
        let mut zip = zip::ZipWriter::new_append(Cursor::new(fx.payload())).unwrap();
        zip.start_file("extra.zip", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(b"extra").unwrap();
        zip.finish().unwrap().into_inner()
    };
    assert!(matches!(Bundle::from_payload(&payload), Err(BundleError::Unlisted(f)) if f == "extra.zip"));
}

#[test]
fn a_path_owned_by_two_releases_is_refused() {
    let mut fx = Fixture::new();
    // beta now claims alpha's file too.
    let beta = release_zip(Some(&manifest("beta", "beta", "bin/alpha.dll")), &[("bin/alpha.dll", b"beta's")]);
    fx.spec.releases[1] = Locked { file: "beta-0.9.0-win-x64.zip".to_owned(), sha256: sha(&beta), manifest: None };
    fx.files.insert("beta-0.9.0-win-x64.zip".to_owned(), beta);
    fx.files.remove("beta.components.json");
    let err = Bundle::from_payload(&fx.payload()).unwrap_err();
    assert!(
        matches!(&err, BundleError::Catalogue(e) if matches!(e.as_slice(), [ManifestError::OwnedTwice { .. }])),
        "{err}"
    );
}

#[test]
fn a_root_no_release_carries_is_refused() {
    let mut fx = Fixture::new();
    fx.spec.roots.push(ComponentId::new("gamma").unwrap());
    assert!(matches!(Bundle::from_payload(&fx.payload()), Err(BundleError::UnknownRoot(id)) if id.as_str() == "gamma"));
}

#[test]
fn a_new_bundle_is_written_as_bo3mt() {
    let fx = Fixture::new();
    assert_eq!(fx.spec.schema, "bo3mt.bundle/0");
    let bundle = Bundle::from_payload(&fx.payload()).unwrap();
    assert_eq!(bundle.spec().schema, "bo3mt.bundle/0");
}

#[test]
fn a_legacy_gscode_bundle_still_opens() {
    let mut fx = Fixture::new();
    fx.spec.schema = LEGACY_SCHEMA.to_owned();
    // As a payload, sealed with the old footer magic, the way an existing <id>-setup.exe carries it.
    let payload = fx.payload();
    let mut exe = seal(b"MZ setup from before the rename", &payload).unwrap();
    let at = exe.len() - footer::LEN;
    exe[at..at + 16].copy_from_slice(&footer::LEGACY_MAGIC);
    let bundle = Bundle::from_image(&exe).unwrap().unwrap();
    assert_eq!(bundle.spec().schema, "gscode.bundle/0");
    assert_eq!(bundle.releases().len(), 2);
    // And as a development folder.
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(SPEC_FILE), serde_json::to_vec_pretty(&fx.spec).unwrap()).unwrap();
    for (name, bytes) in &fx.files {
        std::fs::write(dir.path().join(name), bytes).unwrap();
    }
    assert_eq!(Bundle::from_dir(dir.path()).unwrap().roots(), [ComponentId::new("alpha").unwrap()]);
}

#[test]
fn an_unknown_bundle_schema_is_refused() {
    let mut fx = Fixture::new();
    fx.spec.schema = "other.bundle/9".to_owned();
    let err = Bundle::from_payload(&fx.payload()).unwrap_err();
    assert!(matches!(&err, BundleError::Spec(e) if e.contains("other.bundle/9")), "{err}");
    assert!(is_schema(SCHEMA) && is_schema(LEGACY_SCHEMA) && !is_schema("other.bundle/9"));
}
