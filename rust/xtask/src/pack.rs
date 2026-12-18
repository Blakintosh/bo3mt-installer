//! Packs a release from a build folder whose `components.json` lists explicit paths (mt-plugins' TessTopology,
//! built by `build.bat`, with no `release.ps1`): `<release>-X.Y.Z-win-x64.zip` holding each file at its install path
//! and the packed manifest, with the version and each file's size and SHA-256 filled in.

use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use gsi_engine::Release;
use gsi_facts::sha256_bytes;
use gsi_manifest::{FileSpec, Sha256, Version, parse};

/// The packed manifest's name inside the zip.
pub const MANIFEST: &str = "components.json";

/// Each file is looked for at its install path under `folder`, then by its name alone (a flat build output).
pub fn pack(folder: &Path, version: &Version, out: &Path) -> Result<PathBuf, String> {
    let source = folder.join(MANIFEST);
    let bytes = std::fs::read(&source).map_err(|e| format!("{}: {e}", source.display()))?;
    let mut manifest = parse(&bytes).map_err(|e| {
        format!("{}: {}", source.display(), e.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))
    })?;
    if manifest.is_packed() {
        return Err(format!("{} is already packed", source.display()));
    }
    manifest.version = Some(version.clone());
    let mut shipped = Vec::new();
    for component in &mut manifest.components {
        for entry in &mut component.files {
            let FileSpec::Path(path) = &entry.spec else {
                return Err(format!("{}: {} uses a glob; pack needs explicit paths", source.display(), component.id));
            };
            let rel = entry.source.clone().unwrap_or_else(|| path.clone());
            let candidates = [folder.join(rel.as_str()), folder.join(rel.file_name())];
            let Some(data) = candidates.iter().find_map(|p| std::fs::read(p).ok()) else {
                return Err(format!("{rel} isn't in {}", folder.display()));
            };
            entry.size = Some(data.len() as u64);
            entry.sha256 = Some(Sha256::new(sha256_bytes(&data))?);
            shipped.push((rel, data));
        }
    }
    let file = format!("{}-{version}-win-x64.zip", manifest.release);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    let zip_err = |e: zip::result::ZipError| format!("{file}: {e}");
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (rel, data) in &shipped {
        zip.start_file(rel.as_str(), options).map_err(zip_err)?;
        zip.write_all(data).map_err(|e| e.to_string())?;
    }
    let mut json = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
    json.push(b'\n');
    zip.start_file(MANIFEST, options).map_err(zip_err)?;
    zip.write_all(&json).map_err(|e| e.to_string())?;
    let zipped = zip.finish().map_err(zip_err)?.into_inner();
    // The engine must read what we wrote.
    Release::from_zip(zipped.clone(), &file, None).map_err(|e| format!("{file}: {e}"))?;
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let path = out.join(&file);
    std::fs::write(&path, zipped).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}
