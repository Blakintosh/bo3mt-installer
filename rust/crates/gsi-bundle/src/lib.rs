//! A setup's bundle: `bundle.json` (schema `bo3mt.bundle/0`; `gscode.bundle/0` still reads) and the release zips it pins. A setup exe carries it
//! appended, as a zip of those files followed by a fixed [`footer`]; in development the same files sit in a folder.
//!
//! `bundle.json` is the lockfile: every release is named with its SHA-256, and each one is checked on load. A release
//! zip without a manifest inside (the products released before manifests existed) names a `manifest` file carried
//! beside it.

pub mod footer;

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::path::Path;

use gsi_engine::{Release, ReleaseError};
use gsi_facts::sha256_bytes;
use gsi_manifest::{ComponentId, ManifestError, Sha256, check_catalogue, parse};
use gsi_resolve::{Catalogue, Offered};
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "bo3mt.bundle/0";
/// The schema bundles were written with before the BO3 Mod Tools Setup rename. Still read, never written.
pub const LEGACY_SCHEMA: &str = "gscode.bundle/0";
/// The spec's name in the payload and in a development folder.
pub const SPEC_FILE: &str = "bundle.json";

/// `bundle.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleSpec {
    pub schema: String,
    /// The setup's id: `<id>-setup.exe`.
    pub id: ComponentId,
    pub title: String,
    pub summary: String,
    /// Which of the app's built-in icons the setup shows (`apex`, `blak-shaders`, ...).
    pub icon: String,
    /// The components the user can tick.
    pub roots: Vec<ComponentId>,
    pub releases: Vec<Locked>,
}

/// One pinned release zip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Locked {
    /// `<release>-X.Y.Z-win-x64.zip`
    pub file: String,
    pub sha256: Sha256,
    /// The manifest for a zip that carries none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest: Option<LockedFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockedFile {
    pub file: String,
    pub sha256: Sha256,
}

impl BundleSpec {
    /// Every file the bundle carries besides `bundle.json`.
    pub fn files(&self) -> impl Iterator<Item = (&str, &Sha256)> {
        self.releases.iter().flat_map(|r| {
            std::iter::once((r.file.as_str(), &r.sha256)).chain(r.manifest.iter().map(|m| (m.file.as_str(), &m.sha256)))
        })
    }
}

#[derive(Debug)]
pub enum BundleError {
    Io(std::io::Error),
    /// The payload doesn't match its footer's SHA-256.
    Damaged,
    Zip(String),
    Spec(String),
    /// A file `bundle.json` names isn't there.
    Missing(String),
    /// A file the payload holds that `bundle.json` doesn't name.
    Unlisted(String),
    Mismatch {
        file: String,
        expected: String,
        found: String,
    },
    Release {
        file: String,
        error: ReleaseError,
    },
    Manifest {
        file: String,
        errors: Vec<ManifestError>,
    },
    /// The releases, taken together, claim an id or a file twice.
    Catalogue(Vec<ManifestError>),
    UnknownRoot(ComponentId),
    /// The exe already carries a bundle.
    AlreadyBundled,
}

impl std::fmt::Display for BundleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::Damaged => f.write_str("the setup's payload is damaged"),
            Self::Zip(e) => write!(f, "the payload isn't a readable zip: {e}"),
            Self::Spec(e) => write!(f, "{SPEC_FILE}: {e}"),
            Self::Missing(file) => write!(f, "{file} is named in {SPEC_FILE} but isn't in the bundle"),
            Self::Unlisted(file) => write!(f, "{file} is in the bundle but not in {SPEC_FILE}"),
            Self::Mismatch { file, expected, found } => {
                write!(f, "{file} has SHA-256 {found}, but {SPEC_FILE} pins {expected}")
            }
            Self::Release { file, error } => write!(f, "{file}: {error}"),
            Self::Manifest { file, errors } => write!(f, "{file}: {}", join(errors)),
            Self::Catalogue(errors) => write!(f, "the releases don't fit together: {}", join(errors)),
            Self::UnknownRoot(id) => write!(f, "root {id} isn't a component of any release in the bundle"),
            Self::AlreadyBundled => f.write_str("the exe already carries a bundle"),
        }
    }
}

impl std::error::Error for BundleError {}

impl From<std::io::Error> for BundleError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

fn join(errors: &[ManifestError]) -> String {
    errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")
}

/// A loaded, checked bundle.
#[derive(Debug, Clone)]
pub struct Bundle {
    spec: BundleSpec,
    releases: Vec<Release>,
}

impl Bundle {
    /// The bundle appended to the running exe; `None` for an exe without one (a development build).
    pub fn embedded() -> Result<Option<Self>, BundleError> {
        Self::from_exe(&std::env::current_exe()?)
    }

    /// The bundle appended to the exe at `path`.
    pub fn from_exe(path: &Path) -> Result<Option<Self>, BundleError> {
        Self::from_image(&std::fs::read(path)?)
    }

    /// The bundle appended to `image`, a whole exe.
    pub fn from_image(image: &[u8]) -> Result<Option<Self>, BundleError> {
        let Some((footer, payload)) = footer::locate(image) else { return Ok(None) };
        if footer::Footer::for_payload(footer.offset, payload) != footer {
            return Err(BundleError::Damaged);
        }
        Self::from_payload(payload).map(Some)
    }

    /// A payload zip: `bundle.json` and the files it names, nothing else.
    pub fn from_payload(payload: &[u8]) -> Result<Self, BundleError> {
        let mut zip = zip::ZipArchive::new(Cursor::new(payload)).map_err(|e| BundleError::Zip(e.to_string()))?;
        let mut files = BTreeMap::new();
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| BundleError::Zip(e.to_string()))?;
            let mut data = Vec::new();
            entry.read_to_end(&mut data)?;
            files.insert(entry.name().to_owned(), data);
        }
        let spec_bytes = files.remove(SPEC_FILE).ok_or_else(|| BundleError::Missing(SPEC_FILE.to_owned()))?;
        let spec = read_spec(&spec_bytes)?;
        if let Some(extra) = files.keys().find(|name| !spec.files().any(|(f, _)| f == name.as_str())) {
            return Err(BundleError::Unlisted(extra.clone()));
        }
        Self::load(spec, |name| Ok(files.remove(name)))
    }

    /// `bundle.json` and the files it names, in a folder (development).
    pub fn from_dir(dir: &Path) -> Result<Self, BundleError> {
        let spec = read_spec(&std::fs::read(dir.join(SPEC_FILE))?)?;
        Self::load(spec, |name| match std::fs::read(dir.join(name)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        })
    }

    fn load(
        spec: BundleSpec,
        mut get: impl FnMut(&str) -> Result<Option<Vec<u8>>, BundleError>,
    ) -> Result<Self, BundleError> {
        let mut fetch = |file: &str, pinned: &Sha256| -> Result<Vec<u8>, BundleError> {
            let bytes = get(file)?.ok_or_else(|| BundleError::Missing(file.to_owned()))?;
            let found = sha256_bytes(&bytes);
            if found != pinned.as_str() {
                return Err(BundleError::Mismatch { file: file.to_owned(), expected: pinned.to_string(), found });
            }
            Ok(bytes)
        };
        let mut releases = Vec::with_capacity(spec.releases.len());
        for locked in &spec.releases {
            let fallback = match &locked.manifest {
                Some(m) => Some(
                    parse(&fetch(&m.file, &m.sha256)?)
                        .map_err(|errors| BundleError::Manifest { file: m.file.clone(), errors })?,
                ),
                None => None,
            };
            let bytes = fetch(&locked.file, &locked.sha256)?;
            let release = Release::from_zip(bytes, &locked.file, fallback.as_ref())
                .map_err(|error| BundleError::Release { file: locked.file.clone(), error })?;
            releases.push(release);
        }
        let manifests: Vec<_> = releases.iter().map(|r| r.manifest.clone()).collect();
        let errors = check_catalogue(&manifests);
        if !errors.is_empty() {
            return Err(BundleError::Catalogue(errors));
        }
        if let Some(root) = spec.roots.iter().find(|id| !releases.iter().any(|r| r.component(id).is_some())) {
            return Err(BundleError::UnknownRoot(root.clone()));
        }
        Ok(Self { spec, releases })
    }

    pub fn spec(&self) -> &BundleSpec {
        &self.spec
    }

    pub fn id(&self) -> &ComponentId {
        &self.spec.id
    }

    pub fn roots(&self) -> &[ComponentId] {
        &self.spec.roots
    }

    pub fn releases(&self) -> &[Release] {
        &self.releases
    }

    /// Every component the setup carries, at the version it carries.
    pub fn catalogue(&self) -> Catalogue {
        Catalogue::new(self.releases.iter().flat_map(|r| {
            let version = r.manifest.version.clone().unwrap_or_else(|| r.version.clone());
            r.components().map(move |c| Offered { version: version.clone(), component: c.clone() })
        }))
    }
}

fn read_spec(bytes: &[u8]) -> Result<BundleSpec, BundleError> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let spec: BundleSpec = serde_json::from_slice(bytes).map_err(|e| BundleError::Spec(e.to_string()))?;
    if !is_schema(&spec.schema) {
        return Err(BundleError::Spec(format!("schema is `{}`, not `{SCHEMA}`", spec.schema)));
    }
    Ok(spec)
}

/// Whether `schema` names a bundle this reader understands: [`SCHEMA`], or [`LEGACY_SCHEMA`] from before the rename.
pub fn is_schema(schema: &str) -> bool {
    schema == SCHEMA || schema == LEGACY_SCHEMA
}

/// The payload zip for `spec`: `bundle.json` then each file it names, stored (the zips are already compressed) and
/// with fixed timestamps, so the same inputs give the same bytes. `files` maps names to bytes.
pub fn write_payload(spec: &BundleSpec, files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, BundleError> {
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .last_modified_time(zip::DateTime::default())
        .large_file(false);
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let zip_err = |e: zip::result::ZipError| BundleError::Zip(e.to_string());
    let mut json = serde_json::to_vec_pretty(spec).map_err(|e| BundleError::Spec(e.to_string()))?;
    json.push(b'\n');
    zip.start_file(SPEC_FILE, options).map_err(zip_err)?;
    zip.write_all(&json)?;
    for (name, _) in spec.files() {
        let bytes = files.get(name).ok_or_else(|| BundleError::Missing(name.to_owned()))?;
        zip.start_file(name, options).map_err(zip_err)?;
        zip.write_all(bytes)?;
    }
    Ok(zip.finish().map_err(zip_err)?.into_inner())
}

/// `exe` with `payload` and its footer appended.
pub fn seal(exe: &[u8], payload: &[u8]) -> Result<Vec<u8>, BundleError> {
    if footer::locate(exe).is_some() {
        return Err(BundleError::AlreadyBundled);
    }
    let mut out = Vec::with_capacity(exe.len() + payload.len() + footer::LEN);
    out.extend_from_slice(exe);
    out.extend_from_slice(payload);
    out.extend_from_slice(&footer::Footer::for_payload(exe.len() as u64, payload).encode());
    Ok(out)
}

#[cfg(test)]
mod tests;
