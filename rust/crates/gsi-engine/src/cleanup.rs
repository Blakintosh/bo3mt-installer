//! What components leave in `%LOCALAPPDATA%` (port of `Core/Cleanup.cs`), and the register action. Dragon and the
//! Stock Library write their own record in the components registry; uninstall always removes it, and offers to delete
//! the index or cache they built. Nothing is ever deleted through a link.

use std::path::{Path, PathBuf};

use gsi_facts::{install_hash, win32};
use gsi_manifest::ComponentId;

/// The checkbox an uninstall offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub label: String,
    pub folders: Vec<PathBuf>,
    pub bytes: u64,
}

/// Who wrote a record we made (`written_by`): BO3 Mod Tools Setup, formerly `gscode-setup`.
pub const WRITTEN_BY: &str = "bo3mt-setup";

/// Components that write their own `components\<hash>\<id>.json`.
const SELF_RECORDING: &[&str] = &["dragon", "stocklib"];

pub fn record_path(local: &Path, root: &Path, id: &str) -> PathBuf {
    local.join("BO3ModTools").join("components").join(install_hash(root)).join(format!("{id}.json"))
}

fn data_folders(local: &Path, id: &str, root: &Path) -> Vec<PathBuf> {
    match id {
        "stocklib" => vec![local.join("BO3ModTools").join("stock").join(install_hash(root))],
        "dragon" => vec![local.join("Dragon").join("cache")],
        _ => Vec::new(),
    }
}

/// What uninstalling `id` from `root` can also delete, sized; None when there's nothing.
pub fn offer(local: &Path, id: &ComponentId, root: &Path) -> Option<Offer> {
    let folders: Vec<PathBuf> = data_folders(local, id.as_str(), root).into_iter().filter(|f| f.is_dir()).collect();
    if folders.is_empty() {
        return None;
    }
    let bytes = folders.iter().map(|f| size_of(f)).sum();
    let what = if id.as_str() == "stocklib" { "the stock index and its caches" } else { "its link cache" };
    Some(Offer { label: format!("Also delete {what} ({})", size(bytes)), folders, bytes })
}

/// Removes the record (theirs or ours), and the data folders when `remove_data`. Returns anything to tell the user.
pub fn remove(
    local: &Path,
    id: &ComponentId,
    name: &str,
    root: &Path,
    registered: bool,
    remove_data: bool,
) -> Vec<String> {
    let mut notes = Vec::new();
    let mut run = || -> std::io::Result<()> {
        if registered || SELF_RECORDING.contains(&id.as_str()) {
            let entry = record_path(local, root, id.as_str());
            if entry.is_file() {
                std::fs::remove_file(&entry)?;
                if let Some(dir) = entry.parent() {
                    remove_if_empty(dir)?;
                    if let Some(up) = dir.parent() {
                        remove_if_empty(up)?;
                    }
                }
            }
        }
        if !remove_data {
            return Ok(());
        }
        for folder in data_folders(local, id.as_str(), root).into_iter().filter(|f| f.is_dir()) {
            if has_link(&folder) {
                notes.push(format!("{} contains a link, so it was left alone", folder.display()));
                continue;
            }
            std::fs::remove_dir_all(&folder)?;
            if let Some(parent) = folder.parent() {
                remove_if_empty(parent)?;
            }
        }
        Ok(())
    };
    if let Err(e) = run() {
        notes.push(format!("Couldn't remove everything {name} left in your local app data: {e}"));
    }
    notes
}

/// The register action: our record of a component, for components that don't write their own.
pub fn register(
    local: &Path,
    root: &Path,
    component: &gsi_manifest::Component,
    version: &str,
    files: &[String],
) -> std::io::Result<()> {
    let id = &component.id;
    let path = record_path(local, root, id.as_str());
    let mut json = serde_json::json!({
        "id": id.as_str(),
        "version": version,
        "install": root.to_string_lossy(),
        "files": files,
        "provides": component.provides,
        "written_by": WRITTEN_BY,
    });
    if let Some(runtime) = &component.runtime {
        json["runtime"] = serde_json::to_value(runtime)?;
    }
    if let Some(hosts) = &component.contributes {
        json["contributes"] = serde_json::to_value(hosts)?;
    }
    crate::receipt::write_atomic(&path, json.to_string().as_bytes())
}

/// True when the folder or anything in it is a junction or symlink, which a delete must never follow.
fn has_link(dir: &Path) -> bool {
    if win32::is_reparse_point(dir) {
        return true;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return true };
    entries.flatten().any(|e| {
        let p = e.path();
        win32::is_reparse_point(&p) || (p.is_dir() && has_link(&p))
    })
}

fn remove_if_empty(dir: &Path) -> std::io::Result<()> {
    if dir.is_dir() && std::fs::read_dir(dir)?.next().is_none() {
        std::fs::remove_dir(dir)?;
    }
    Ok(())
}

fn size_of(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .flatten()
        .map(|e| {
            let p = e.path();
            if win32::is_reparse_point(&p) {
                0
            } else if p.is_dir() {
                size_of(&p)
            } else {
                e.metadata().map(|m| m.len()).unwrap_or(0)
            }
        })
        .sum()
}

#[allow(clippy::cast_precision_loss)]
fn size(bytes: u64) -> String {
    const GB: u64 = 1 << 30;
    const MB: u64 = 1 << 20;
    if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{} MB", bytes / MB)
    } else {
        format!("{} KB", (bytes / 1024).max(1))
    }
}
