//! Finding the Black Ops III folder (port of `Core/GameLocator.cs`) and the install hash the components registry
//! and the Stock Library key their folders by.

use std::path::{Path, PathBuf};

pub const GAME_DIR: &str = "Call of Duty Black Ops III";

pub fn is_game_folder(path: &Path) -> bool {
    path.join("BlackOps3.exe").is_file()
}

pub fn has_mod_tools(path: &Path) -> bool {
    path.join("bin").join("linker_modtools.exe").is_file()
}

/// Where to look, in order. Each source is handed in so a test sandbox never sees the real machine.
#[derive(Debug, Clone, Default)]
pub struct Locate {
    /// The folder the user picked last (`settings.json`'s `GameFolder`).
    pub remembered: Option<PathBuf>,
    /// The roots of our receipts.
    pub receipt_roots: Vec<PathBuf>,
    /// Steam library folders (each holding `steamapps`).
    pub steam_libraries: Vec<PathBuf>,
}

impl Locate {
    /// The remembered folder, else a folder any component is installed in, else the first Steam library with the game.
    pub fn find(&self) -> Option<PathBuf> {
        self.remembered.iter().chain(&self.receipt_roots).find(|p| is_game_folder(p)).cloned().or_else(|| {
            self.steam_libraries
                .iter()
                .map(|lib| lib.join("steamapps").join("common").join(GAME_DIR))
                .find(|p| is_game_folder(p))
        })
    }
}

/// The remembered folder from `<data>\settings.json` (`{"GameFolder": "..."}`, as the C# setup writes it).
pub fn remembered(settings: &Path) -> Option<PathBuf> {
    #[derive(serde::Deserialize)]
    struct Settings {
        #[serde(rename = "GameFolder")]
        game_folder: Option<String>,
    }
    let text = std::fs::read_to_string(settings).ok()?;
    let s: Settings = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    s.game_folder.filter(|g| !g.is_empty()).map(PathBuf::from)
}

pub fn remember(settings: &Path, game: &Path) -> std::io::Result<()> {
    if let Some(dir) = settings.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::json!({ "GameFolder": game.to_string_lossy() });
    std::fs::write(settings, json.to_string())
}

/// This machine's Steam libraries: the Steam folder from the registry (HKCU `SteamPath`, else HKLM's WOW6432Node
/// `InstallPath`), then every `"path"` in its `steamapps\libraryfolders.vdf`.
pub fn steam_libraries() -> Vec<PathBuf> {
    let steam = crate::win32::registry_string(false, "Software\\Valve\\Steam", "SteamPath")
        .or_else(|| crate::win32::registry_string(true, "SOFTWARE\\WOW6432Node\\Valve\\Steam", "InstallPath"));
    let Some(steam) = steam else { return Vec::new() };
    let steam = PathBuf::from(steam.replace('/', "\\"));
    let mut out = vec![steam.clone()];
    if let Ok(vdf) = std::fs::read_to_string(steam.join("steamapps").join("libraryfolders.vdf")) {
        out.extend(library_paths(&vdf).into_iter().map(PathBuf::from));
    }
    out
}

/// Every `"path" "<value>"` pair in a libraryfolders.vdf, with `\\` unescaped.
pub fn library_paths(vdf: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in vdf.lines() {
        let quoted: Vec<&str> = line.split('"').collect();
        // `\t"path"\t\t"C:\\Steam"` splits as ["\t", "path", "\t\t", "C:\\Steam", ""].
        if quoted.len() >= 5 && quoted[1].eq_ignore_ascii_case("path") && quoted[2].trim().is_empty() {
            out.push(quoted[3].replace("\\\\", "\\"));
        }
    }
    out
}

/// FNV-1a 64 of the path lowercased, `/` as `\`, without a trailing `\`, as 16 hex digits: the key the Stock Library,
/// Dragon and Blackbird name an install's folders by (bb-updates `fnv1a64_hex`, Stock Library `db::install_hash`).
pub fn fnv1a64_hex(path: &str) -> String {
    let text = path.to_lowercase().replace('/', "\\");
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.trim_end_matches('\\').bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// The install hash of `install`: its final path (links and substituted drives followed) as the Stock Library and
/// bb-updates compute it. The C# setup hashed `Path.GetFullPath`, which differs only through a link.
pub fn install_hash(install: &Path) -> String {
    let full = std::path::absolute(install).unwrap_or_else(|_| install.to_path_buf());
    let resolved = if full.is_dir() { std::fs::canonicalize(&full).unwrap_or(full) } else { full };
    let text = resolved.to_string_lossy().into_owned();
    let text = if let Some(unc) = text.strip_prefix("\\\\?\\UNC\\") {
        format!("\\\\{unc}")
    } else {
        text.strip_prefix("\\\\?\\").map(str::to_owned).unwrap_or(text)
    };
    fnv1a64_hex(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_library_paths() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"I:\\\\SteamLibrary\"\n\t}\n}";
        assert_eq!(library_paths(vdf), vec!["C:\\Program Files (x86)\\Steam", "I:\\SteamLibrary"]);
    }

    #[test]
    fn install_hash_matches_csharp() {
        // Cleanup.InstallHash's derivation, on a path that needn't exist.
        assert_eq!(fnv1a64_hex("C:\\Games\\BO3\\"), fnv1a64_hex("c:/games/bo3"));
        assert_eq!(fnv1a64_hex(""), "cbf29ce484222325");
    }

    #[test]
    fn finds_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let game = |name: &str| {
            let g = dir.path().join(name).join("steamapps").join("common").join(GAME_DIR);
            std::fs::create_dir_all(&g).unwrap();
            std::fs::write(g.join("BlackOps3.exe"), b"x").unwrap();
            g
        };
        let a = game("a");
        let b = game("b");
        let locate = Locate {
            remembered: None,
            receipt_roots: vec![],
            steam_libraries: vec![dir.path().join("a"), dir.path().join("b")],
        };
        assert_eq!(locate.find(), Some(a.clone()));
        let locate = Locate { receipt_roots: vec![PathBuf::from("Z:\\nope"), b.clone()], ..locate };
        assert_eq!(locate.find(), Some(b.clone()));
        let locate = Locate { remembered: Some(a.clone()), ..locate };
        assert_eq!(locate.find(), Some(a));
        let settings = dir.path().join("s").join("settings.json");
        remember(&settings, &b).unwrap();
        assert_eq!(remembered(&settings), Some(b));
    }
}
