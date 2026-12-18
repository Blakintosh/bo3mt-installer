//! A release zip and its manifest (port of `Core/Payload.cs`). The zip is laid out like the BO3 folder; a root-level
//! JSON with schemas `gscode.components/0` and `bo3mt.components/1` is its manifest (`mtpatches.json`, `blak-shaders.json`). The five products
//! released before manifests existed have none inside, so the caller hands one in.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::sync::Arc;

use gsi_facts::sha256_bytes;
use gsi_manifest::{Component, ComponentId, FileSpec, Manifest, RelPath, Version, expand, parse};

#[derive(Debug)]
pub enum ReleaseError {
    Zip(String),
    Name(String),
    Manifest(String),
    /// A file's bytes don't match the manifest's SHA-256.
    Damaged(RelPath),
}

impl std::fmt::Display for ReleaseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Zip(e) => write!(f, "not a readable zip: {e}"),
            Self::Name(n) => write!(f, "{n} isn't named <release>-X.Y.Z-win-x64.zip"),
            Self::Manifest(e) => write!(f, "manifest: {e}"),
            Self::Damaged(p) => write!(f, "{p} doesn't match its manifest"),
        }
    }
}

impl std::error::Error for ReleaseError {}

/// One release, held in memory. Cheap to clone.
#[derive(Debug, Clone)]
pub struct Release {
    pub name: String,
    pub version: Version,
    /// Every entry a concrete path; `version` filled in.
    pub manifest: Manifest,
    bytes: Arc<Vec<u8>>,
    /// SHA-256 of every shipped file, by its path in the zip.
    hashes: Arc<BTreeMap<RelPath, String>>,
}

/// `<release>-X.Y.Z-win-x64.zip` → (release, version).
pub fn parse_name(file_name: &str) -> Option<(String, Version)> {
    let stem = file_name.strip_suffix("-win-x64.zip").or_else(|| file_name.strip_suffix("-win-x64.ZIP"))?;
    let (name, version) = stem.rsplit_once('-')?;
    let version = Version::parse(version).ok()?;
    ComponentId::new(name.to_ascii_lowercase()).ok()?;
    Some((name.to_ascii_lowercase(), version))
}

impl Release {
    /// Reads `bytes`, a zip called `file_name`. `fallback` is the manifest for a release that carries none.
    pub fn from_zip(bytes: Vec<u8>, file_name: &str, fallback: Option<&Manifest>) -> Result<Self, ReleaseError> {
        let (name, version) = parse_name(file_name).ok_or_else(|| ReleaseError::Name(file_name.to_owned()))?;
        let mut zip = zip::ZipArchive::new(Cursor::new(&bytes[..])).map_err(|e| ReleaseError::Zip(e.to_string()))?;
        let mut hashes = BTreeMap::new();
        let mut inner = None;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| ReleaseError::Zip(e.to_string()))?;
            if entry.is_dir() {
                continue;
            }
            let path = entry.name().replace('\\', "/");
            // Only ever a user's originals: never packed, never installed.
            if path.split('/').any(gsi_manifest::is_backup_dir) {
                continue;
            }
            let mut data = Vec::new();
            entry.read_to_end(&mut data).map_err(|e| ReleaseError::Zip(e.to_string()))?;
            if !path.contains('/')
                && path.to_ascii_lowercase().ends_with(".json")
                && let Ok(m) = parse(&data)
            {
                inner = Some(m);
                continue;
            }
            let rel = RelPath::new(path).map_err(ReleaseError::Zip)?;
            hashes.insert(rel, sha256_bytes(&data));
        }
        let mut manifest = inner
            .or_else(|| fallback.cloned())
            .ok_or_else(|| ReleaseError::Manifest(format!("{file_name} has no manifest and none was given")))?;
        let shipped: Vec<RelPath> = hashes.keys().cloned().collect();
        if manifest.components.iter().flat_map(|c| &c.files).any(|f| matches!(f.spec, FileSpec::Glob(_))) {
            manifest = expand(&manifest, &shipped).map_err(|e| ReleaseError::Manifest(format!("{e:?}")))?;
        }
        manifest.version = Some(manifest.version.clone().unwrap_or_else(|| version.clone()));
        for f in manifest.components.iter().flat_map(|c| &c.files) {
            let Some(source) = f.source_path() else { continue };
            let Some(have) = hashes.get(source) else {
                return Err(ReleaseError::Manifest(format!("{source} isn't in {file_name}")));
            };
            if f.sha256.as_ref().is_some_and(|want| want.as_str() != have) {
                return Err(ReleaseError::Damaged(source.clone()));
            }
        }
        Ok(Self { name, version, manifest, bytes: Arc::new(bytes), hashes: Arc::new(hashes) })
    }

    pub fn component(&self, id: &ComponentId) -> Option<&Component> {
        self.manifest.component(id)
    }

    pub fn components(&self) -> impl Iterator<Item = &Component> {
        self.manifest.components.iter()
    }

    pub fn hash(&self, source: &RelPath) -> Option<&str> {
        self.hashes.get(source).map(String::as_str)
    }

    /// The bytes of one shipped file.
    pub fn read(&self, source: &RelPath) -> std::io::Result<Vec<u8>> {
        let mut zip = zip::ZipArchive::new(Cursor::new(&self.bytes[..])).map_err(std::io::Error::other)?;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(std::io::Error::other)?;
            if entry.name().replace('\\', "/").eq_ignore_ascii_case(source.as_str()) {
                let mut data = Vec::new();
                entry.read_to_end(&mut data)?;
                return Ok(data);
            }
        }
        Err(std::io::Error::new(std::io::ErrorKind::NotFound, source.to_string()))
    }

    /// The same release with a different manifest (tests derive variants).
    pub fn with_manifest(&self, manifest: Manifest) -> Self {
        Self { manifest, ..self.clone() }
    }

    pub fn zip_bytes(&self) -> &[u8] {
        &self.bytes
    }
}
