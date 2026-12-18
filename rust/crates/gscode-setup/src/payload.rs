//! Where the setup's releases come from. The app sees only [`PayloadSource`]. A released setup reads the bundle
//! appended to its own exe, and a development run reads `--bundle <dir>`, both through gsi-bundle's [`Bundle`].
//! [`DevFolder`] is the reader the app had before gsi-bundle; the payload tests still exercise it.

use std::path::{Path, PathBuf};

use gsi_bundle::Bundle;
use gsi_engine::Release;
use gsi_manifest::ComponentId;
use serde::Deserialize;

/// `bo3mt.bundle/0`; a `gscode.bundle/0` folder from before the rename still opens.
pub const SCHEMA: &str = gsi_bundle::SCHEMA;
pub const LEGACY_SCHEMA: &str = gsi_bundle::LEGACY_SCHEMA;

/// What one setup carries: its name, the components it offers as rows (its roots), and the releases that hold
/// them and everything they need.
pub trait PayloadSource {
    fn bundle_id(&self) -> &str;
    fn title(&self) -> &str;
    fn summary(&self) -> &str;
    /// The setup's icon (PNG file on disk), if a dev bundle provides one.
    fn icon(&self) -> Option<&Path>;
    /// The setup's built-in icon name (`apex`, `blackbird`, `dragon`, `stocklib`, `ultrasound`, ...).
    fn icon_name(&self) -> Option<&str> {
        None
    }
    fn roots(&self) -> &[ComponentId];
    /// Every release, verified. Cheap to call: releases share their bytes.
    fn releases(&self) -> Vec<Release>;
}

#[derive(Debug, Deserialize)]
struct BundleFile {
    schema: String,
    id: String,
    title: String,
    summary: String,
    #[serde(default)]
    icon: Option<String>,
    roots: Vec<String>,
    releases: Vec<ReleaseRef>,
}

#[derive(Debug, Deserialize)]
struct ReleaseRef {
    file: String,
    sha256: String,
}

/// A folder holding `bundle.json` and the release zips it names. A zip released before manifests existed (the five
/// products) is read with `<release>.components.json` from the same folder.
#[derive(Debug, Clone)]
pub struct DevFolder {
    id: String,
    title: String,
    summary: String,
    icon: Option<PathBuf>,
    icon_name: Option<String>,
    roots: Vec<ComponentId>,
    releases: Vec<Release>,
}

impl DevFolder {
    pub fn open(dir: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(dir.join("bundle.json"))
            .map_err(|e| format!("{} has no readable bundle.json: {e}", dir.display()))?;
        let file: BundleFile =
            serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("bundle.json: {e}"))?;
        if !gsi_bundle::is_schema(&file.schema) {
            return Err(format!("bundle.json is {}, not {SCHEMA}", file.schema));
        }
        let mut releases = Vec::new();
        for r in &file.releases {
            let bytes = std::fs::read(dir.join(&r.file)).map_err(|e| format!("{}: {e}", r.file))?;
            let sha = gsi_facts::sha256_bytes(&bytes);
            if !sha.eq_ignore_ascii_case(&r.sha256) {
                return Err(format!("{} doesn't match bundle.json's SHA-256", r.file));
            }
            let fallback = gsi_engine::parse_name(&r.file)
                .map(|(name, _)| dir.join(format!("{name}.components.json")))
                .and_then(|p| std::fs::read(p).ok())
                .map(|b| gsi_manifest::parse(&b).map_err(|e| format!("{}'s manifest: {e:?}", r.file)))
                .transpose()?;
            releases.push(Release::from_zip(bytes, &r.file, fallback.as_ref()).map_err(|e| e.to_string())?);
        }
        let roots = file
            .roots
            .iter()
            .map(|r| ComponentId::new(r.clone()).map_err(|e| format!("root {r}: {e:?}")))
            .collect::<Result<Vec<_>, _>>()?;
        for root in &roots {
            if !releases.iter().any(|r| r.component(root).is_some()) {
                return Err(format!("no release in the bundle carries the root {root}"));
            }
        }
        let icon_name = file.icon.clone();
        Ok(Self {
            id: file.id,
            title: file.title,
            summary: file.summary,
            icon: file.icon.map(|i| dir.join(i)),
            icon_name,
            roots,
            releases,
        })
    }
}

impl PayloadSource for DevFolder {
    fn bundle_id(&self) -> &str {
        &self.id
    }
    fn title(&self) -> &str {
        &self.title
    }
    fn summary(&self) -> &str {
        &self.summary
    }
    fn icon(&self) -> Option<&Path> {
        self.icon.as_deref()
    }
    fn icon_name(&self) -> Option<&str> {
        self.icon_name.as_deref()
    }
    fn roots(&self) -> &[ComponentId] {
        &self.roots
    }
    fn releases(&self) -> Vec<Release> {
        self.releases.clone()
    }
}

impl PayloadSource for Bundle {
    fn bundle_id(&self) -> &str {
        self.spec().id.as_str()
    }
    fn title(&self) -> &str {
        &self.spec().title
    }
    fn summary(&self) -> &str {
        &self.spec().summary
    }
    fn icon(&self) -> Option<&Path> {
        None
    }
    fn icon_name(&self) -> Option<&str> {
        let name = self.spec().icon.trim();
        (!name.is_empty()).then_some(name)
    }
    fn roots(&self) -> &[ComponentId] {
        Bundle::roots(self)
    }
    fn releases(&self) -> Vec<Release> {
        Bundle::releases(self).to_vec()
    }
}
