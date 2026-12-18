//! `bundles/<id>.json` (the source form: releases by name) → a pinned `bundle.json` → `<id>-setup.exe`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gsi_bundle::{Bundle, BundleSpec, Locked, LockedFile, SCHEMA, is_schema, seal, write_payload};
use gsi_facts::sha256_bytes;
use gsi_manifest::{ComponentId, Manifest, Sha256};
use serde::Deserialize;

use crate::catalogue::{Loaded, unresolved};
use crate::hygiene;

/// A setup as committed in `bundles/`: `bundle.json` with each release named, not pinned.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub schema: String,
    pub id: ComponentId,
    pub title: String,
    pub summary: String,
    pub icon: String,
    pub roots: Vec<ComponentId>,
    /// Release names (`mt-patches`), each matched to the one zip of that name in the releases folder.
    pub releases: Vec<ComponentId>,
}

pub fn read_source(path: &Path) -> Result<Source, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let source: Source = serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    if !is_schema(&source.schema) {
        return Err(format!("{}: schema is `{}`, not `{SCHEMA}`", path.display(), source.schema));
    }
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    if stem != source.id.as_str() {
        return Err(format!("{}: its id is {}; name the file {}.json", path.display(), source.id, source.id));
    }
    Ok(source)
}

/// Every `bundles/*.json`, by file name.
pub fn read_sources(dir: &Path) -> Result<Vec<Source>, String> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("json")))
        .collect();
    paths.sort();
    paths.iter().map(|p| read_source(p)).collect()
}

/// Pins `source` to the zips in `loaded`: the spec, and the files the payload carries.
pub fn lock(source: &Source, loaded: &[Loaded]) -> Result<(BundleSpec, BTreeMap<String, Vec<u8>>), String> {
    let mut releases = Vec::new();
    let mut files = BTreeMap::new();
    let mut carried: Vec<&Loaded> = Vec::new();
    for name in &source.releases {
        let found: Vec<&Loaded> = loaded.iter().filter(|l| l.release.name == name.as_str()).collect();
        let l = match found.as_slice() {
            [l] => *l,
            [] => return Err(format!("{}: no {name}-X.Y.Z-win-x64.zip in the releases folder", source.id)),
            _ => return Err(format!("{}: more than one {name} zip in the releases folder", source.id)),
        };
        let manifest = match &l.fallback {
            Some((file, bytes)) => {
                files.insert(file.clone(), bytes.clone());
                Some(LockedFile { file: file.clone(), sha256: digest(bytes)? })
            }
            None => None,
        };
        files.insert(l.file.clone(), l.bytes.clone());
        releases.push(Locked { file: l.file.clone(), sha256: digest(&l.bytes)?, manifest });
        carried.push(l);
    }
    if let Some(root) = source.roots.iter().find(|id| !carried.iter().any(|l| l.release.component(id).is_some())) {
        return Err(format!("{}: root {root} isn't in any release it carries", source.id));
    }
    let manifests: Vec<Manifest> = carried.iter().map(|l| l.release.manifest.clone()).collect();
    let missing = unresolved(&manifests);
    if !missing.is_empty() {
        return Err(format!("{} doesn't carry everything it needs: {}", source.id, missing.join("; ")));
    }
    let spec = BundleSpec {
        schema: SCHEMA.to_owned(),
        id: source.id.clone(),
        title: source.title.clone(),
        summary: source.summary.clone(),
        icon: source.icon.clone(),
        roots: source.roots.clone(),
        releases,
    };
    Ok((spec, files))
}

fn digest(bytes: &[u8]) -> Result<Sha256, String> {
    Sha256::new(sha256_bytes(bytes))
}

/// Builds `<out>/<id>-setup.exe`: the app exe with the payload appended, hygiene-scanned and read back.
pub fn build(source: &Source, loaded: &[Loaded], app: &[u8], out: &Path) -> Result<(PathBuf, Bundle), String> {
    let (spec, files) = lock(source, loaded)?;
    let payload = write_payload(&spec, &files).map_err(|e| format!("{}: {e}", source.id))?;
    let exe = seal(app, &payload).map_err(|e| format!("{}: {e}", source.id))?;
    let file = format!("{}-setup.exe", source.id);
    let found = hygiene::scan(&exe, &hygiene::forbidden(source.id.as_str()));
    if !found.is_empty() {
        return Err(format!("{file} still contains: {}", found.join(", ")));
    }
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let path = out.join(&file);
    std::fs::write(&path, &exe).map_err(|e| format!("{}: {e}", path.display()))?;
    let bundle = Bundle::from_exe(&path)
        .map_err(|e| format!("{file} doesn't read back: {e}"))?
        .ok_or_else(|| format!("{file} doesn't read back: no bundle found"))?;
    Ok((path, bundle))
}
