//! Gathers the resolver's [`Facts`] from a game folder: external products, tool fingerprints, foreign proxies and
//! running processes. Receipts are the engine's; it hands them in as `installed`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use gsi_manifest::{ComponentId, PeTimestamp, RelPath, Sha256, Version};
use gsi_resolve::{Catalogue, External, Facts, ForeignFile, Installed, ToolFingerprint};

use crate::hash::{open_shared, sha256_file};
use crate::locator::install_hash;
use crate::originals::{Originals, product_of, same_product, version_of};
use crate::win32;

/// What [`gather`] reads besides the game folder.
pub struct Inputs<'a> {
    pub game: &'a Path,
    /// `%LOCALAPPDATA%` (for `BO3ModTools\components`).
    pub local_app_data: &'a Path,
    pub catalogue: &'a Catalogue,
    pub installed: BTreeMap<ComponentId, Installed>,
    /// Hashes of files we installed or ship, by path: a proxied path holding one of these is ours, not foreign.
    pub ours: BTreeMap<RelPath, BTreeSet<String>>,
    /// The version-info product and company of what we ship or installed there: an older or updated build of the same
    /// product is ours too.
    pub our_products: BTreeMap<RelPath, (Option<String>, Option<String>)>,
    pub originals: &'a Originals,
    /// None reads this machine's processes.
    pub running: Option<BTreeSet<String>>,
}

pub fn gather(inputs: Inputs<'_>) -> Facts {
    let game = inputs.game;
    let mut facts = Facts { installed: inputs.installed, ..Facts::default() };
    if let Some(v) = dragon(game, inputs.local_app_data) {
        facts.externals.insert(id("dragon"), External { version: v });
    }
    if game.join("bin/plugins/RadiantPlugins.dll").is_file() {
        facts.externals.insert(id("mtplugins"), External::default());
    }
    if let Some(v) = apex(game) {
        facts.externals.insert(id("apex"), External { version: v });
    }
    for o in inputs.catalogue.iter() {
        for t in &o.component.targets {
            if let Some(tool) = &t.tool
                && let Some(fp) = fingerprint(&resolve(game, tool))
            {
                facts.tools.insert(tool.clone(), fp);
            }
        }
        for f in o.component.files.iter().filter(|f| f.proxy_for.is_some()) {
            let Some(rel) = f.path() else { continue };
            let path = resolve(game, rel);
            let Ok(sha) = sha256_file(&path) else { continue };
            let ours = inputs.ours.get(rel).is_some_and(|s| s.contains(&sha))
                || f.sha256.as_ref().is_some_and(|s| s.as_str() == sha);
            let original =
                f.originals.iter().any(|x| x.sha256.as_str() == sha) || inputs.originals.is_treyarch(&path, Some(&sha));
            let older_build =
                inputs.our_products.get(rel).is_some_and(|(p, c)| same_product(&path, p.as_deref(), c.as_deref()));
            if !ours && !original && !older_build {
                facts.foreign.insert(rel.clone(), ForeignFile { product_name: product_of(&path).0 });
            }
        }
    }
    facts.running = inputs.running.unwrap_or_else(|| win32::running_processes().into_iter().collect());
    facts
}

fn id(s: &str) -> ComponentId {
    ComponentId::new(s).unwrap_or_else(|_| unreachable!("a literal id"))
}

pub fn resolve(game: &Path, rel: &RelPath) -> PathBuf {
    rel.as_str().split('/').fold(game.to_path_buf(), |p, seg| p.join(seg))
}

/// Dragon: its record in the components registry (when the exe it names is there), then `bin\dragon.exe`, then any
/// exe in `bin` whose version info says Dragon (Dragon installed as `linker_modtools.exe`). Some(version) when found.
pub fn dragon(game: &Path, local_app_data: &Path) -> Option<Option<Version>> {
    let record = local_app_data.join("BO3ModTools").join("components").join(install_hash(game)).join("dragon.json");
    if let Ok(text) = std::fs::read_to_string(&record)
        && let Ok(json) = serde_json::from_str::<serde_json::Value>(&text)
        && json["path"].as_str().is_some_and(|p| Path::new(p).is_file())
    {
        return Some(json["version"].as_str().and_then(|v| Version::parse(v).ok()));
    }
    let exe = game.join("bin").join("dragon.exe");
    if exe.is_file() {
        return Some(parse_version(&exe));
    }
    let bin = std::fs::read_dir(game.join("bin")).ok()?;
    bin.flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")))
        .find(|p| product_of(p).0.is_some_and(|n| n.eq_ignore_ascii_case("Dragon")))
        .map(|p| parse_version(&p))
}

/// Apex, at either of its paths, by version info.
pub fn apex(game: &Path) -> Option<Option<Version>> {
    ["bin/Apex.exe", "bin/asseteditor_modtools.exe"]
        .iter()
        .map(|rel| game.join(rel))
        .find(|p| product_of(p).0.is_some_and(|n| n.eq_ignore_ascii_case("Apex")))
        .map(|p| parse_version(&p))
}

/// Where Blackbird lives: it replaces the Mod Tools launcher.
pub const BLACKBIRD_EXE: &str = "bin/modlauncher.exe";

/// Blackbird is the launcher in this game folder: `bin\modlauncher.exe`'s version-info ProductName is `Blackbird`.
pub fn blackbird(game: &Path) -> bool {
    let exe = BLACKBIRD_EXE.split('/').fold(game.to_path_buf(), |p, seg| p.join(seg));
    exe.is_file() && is_blackbird(product_of(&exe).0.as_deref())
}

/// Whether a version-info ProductName is Blackbird's (any case, trimmed).
pub fn is_blackbird(product_name: Option<&str>) -> bool {
    product_name.is_some_and(|n| n.trim().eq_ignore_ascii_case("Blackbird"))
}

fn parse_version(path: &Path) -> Option<Version> {
    version_of(path).and_then(|v| Version::parse(&v).ok())
}

/// SHA-256 and PE timestamp of a tool, or None when it isn't there.
pub fn fingerprint(path: &Path) -> Option<ToolFingerprint> {
    let sha = Sha256::new(sha256_file(path).ok()?).ok()?;
    Some(ToolFingerprint { sha256: sha, pe_timestamp: pe_timestamp(path) })
}

/// The COFF header's TimeDateStamp.
pub fn pe_timestamp(path: &Path) -> Option<PeTimestamp> {
    let mut head = vec![0u8; 4096];
    let n = open_shared(path).ok()?.read(&mut head).ok()?;
    head.truncate(n);
    let lfanew = usize::try_from(u32::from_le_bytes(head.get(0x3C..0x40)?.try_into().ok()?)).ok()?;
    if head.get(lfanew..lfanew + 4)? != b"PE\0\0" {
        return None;
    }
    let stamp = head.get(lfanew + 8..lfanew + 12)?;
    Some(PeTimestamp(u32::from_le_bytes(stamp.try_into().ok()?)))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn blackbird_is_known_by_its_product_name() {
        assert!(is_blackbird(Some("Blackbird")));
        assert!(is_blackbird(Some(" blackbird ")));
        assert!(!is_blackbird(Some("BlackOps3 Mod Tools Launcher")));
        assert!(!is_blackbird(Some("")));
        assert!(!is_blackbird(None));
    }

    #[test]
    fn a_stock_or_missing_launcher_is_not_blackbird() {
        let game = tempfile::tempdir().unwrap();
        assert!(!blackbird(game.path()));
        std::fs::create_dir_all(game.path().join("bin")).unwrap();
        std::fs::write(game.path().join("bin/modlauncher.exe"), b"MZ not a real launcher").unwrap();
        assert!(!blackbird(game.path()));
        // A real PE with other version info (Windows' own) isn't Blackbird either.
        std::fs::copy("C:\\Windows\\System32\\cmd.exe", game.path().join("bin/modlauncher.exe")).unwrap();
        assert!(!blackbird(game.path()));
    }

    /// A real Blackbird build, when this machine has one (BLACKBIRD_EXE_FOR_TESTS, or the game's own launcher via
    /// GSI_GAME): read through the same version-info path the setup uses.
    #[test]
    fn a_real_blackbird_launcher_is_detected_when_present() {
        let from_env = std::env::var_os("BLACKBIRD_EXE_FOR_TESTS").map(PathBuf::from);
        let from_game = std::env::var_os("GSI_GAME").map(|g| PathBuf::from(g).join("bin").join("modlauncher.exe"));
        let Some(exe) = from_env.or(from_game).filter(|p| p.is_file()) else { return };
        if !is_blackbird(product_of(&exe).0.as_deref()) {
            return; // the game's launcher is stock here
        }
        let game = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(game.path().join("bin")).unwrap();
        std::fs::copy(&exe, game.path().join("bin/modlauncher.exe")).unwrap();
        assert!(blackbird(game.path()));
    }

    #[test]
    fn reads_a_pe_timestamp() {
        assert!(pe_timestamp(Path::new("C:\\Windows\\System32\\cmd.exe")).is_some());
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("x"), b"not a pe").unwrap();
        assert!(pe_timestamp(&dir.path().join("x")).is_none());
    }
}
