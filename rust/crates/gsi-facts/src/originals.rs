//! Tells Treyarch's files from anything else at a target path, so a backup only ever holds an original
//! (port of `Core/Originals.cs`). The Mod Tools binaries carry no version resource and most aren't signed, so the main
//! evidence is a table of known hashes; version info or a certificate naming Treyarch or Activision covers a build
//! the table doesn't know.

use std::collections::BTreeSet;
use std::path::Path;

use gsi_manifest::RelPath;

use crate::hash::sha256_file;
use crate::win32;

/// SHA-256 of Treyarch's shipped files, lowercase.
const KNOWN: &[&str] = &[
    // bin\modlauncher.exe: Treyarch Modtools Launcher, 256,072 bytes, linked 2020-07-10.
    "7f7f2ec29424129dab1658a38cce9716dd94caedbe06a717f500caa3e173eca8",
    // sound\snd_convert.exe: .NET, 352,768 bytes.
    "03ee891962a3e57b120f932a31b6a504b9ce4455f2755497db40cc3db59acb06",
    // sound\libFLAC.dll: 522,240 bytes. Ultrasound ships this same file, so it's backed up rather than mistaken for
    // ours and deleted on uninstall.
    "f93499172875fc2c0df80b57086f32e3f39e835283952ee2a59a3d4ffb097644",
    // bin\asseteditor_modtools.exe: the Asset Property Editor, 19,324,928 bytes.
    "441f3cf612a76ed77ee40f756b5b28fe77ecbb7d871fa060181472557a655524",
    // bin\jansson64r.dll: the linker's jansson, 51,200 bytes (bo3-mt-patches' `originals`).
    "dc46621eeb1448d1735d47debd0bebcd067702dfcdaf15bd0cdcd16e4007a9d0",
    // bin\ispc_texcomp64r.dll: cod2map's ispc_texcomp, 839,680 bytes.
    "68936179e6f2c5a6832600ae21f24f423f4e12581a3cd81d57be498bbc573f31",
];

/// Paths where the Mod Tools ship a file of their own, so replacing one without an original in hand is worth a note.
const TREYARCH_PATHS: &[&str] = &[
    "bin/modlauncher.exe",
    "bin/asseteditor_modtools.exe",
    "sound/snd_convert.exe",
    "sound/libFLAC.dll",
    "bin/jansson64r.dll",
    "bin/ispc_texcomp64r.dll",
];

/// The classifier, with any extra hashes a caller vouches for (the test sandbox's stand-in originals, a manifest's
/// `originals`).
#[derive(Debug, Clone, Default)]
pub struct Originals {
    extra: BTreeSet<String>,
}

impl Originals {
    pub fn new() -> Self {
        Self::default()
    }

    /// Treats files with this SHA-256 as Treyarch's.
    pub fn vouch(&mut self, sha256: &str) {
        self.extra.insert(sha256.to_ascii_lowercase());
    }

    pub fn is_known(&self, sha256: &str) -> bool {
        let sha = sha256.to_ascii_lowercase();
        KNOWN.contains(&sha.as_str()) || self.extra.contains(&sha)
    }

    pub fn is_treyarch_path(rel: &RelPath) -> bool {
        TREYARCH_PATHS.iter().any(|p| p.eq_ignore_ascii_case(rel.as_str()))
    }

    /// Whether the file at `path` is Treyarch's: a known hash, version info naming Treyarch or Activision, or a
    /// certificate that does. `sha` saves hashing it again.
    pub fn is_treyarch(&self, path: &Path, sha: Option<&str>) -> bool {
        if !path.is_file() {
            return false;
        }
        let sha = match sha {
            Some(s) => s.to_owned(),
            None => match sha256_file(path) {
                Ok(s) => s,
                Err(_) => return false,
            },
        };
        if self.is_known(&sha) {
            return true;
        }
        let info = win32::version_info(path).unwrap_or_default();
        [info.company_name, info.product_name, info.legal_copyright].iter().flatten().any(|s| names(s))
            || win32::signer_subjects(path).iter().any(|s| names(s))
    }
}

fn names(s: &str) -> bool {
    let s = s.to_ascii_lowercase();
    s.contains("treyarch") || s.contains("activision")
}

/// The version-info product and company names, trimmed; None where blank.
pub fn product_of(path: &Path) -> (Option<String>, Option<String>) {
    let info = win32::version_info(path).unwrap_or_default();
    let clean = |s: Option<String>| s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    (clean(info.product_name), clean(info.company_name))
}

/// Whether `path` is a build of the named product: same non-empty product, same company (both compared without case).
pub fn same_product(path: &Path, product: Option<&str>, company: Option<&str>) -> bool {
    let Some(product) = product.map(str::trim).filter(|p| !p.is_empty()) else { return false };
    if !path.is_file() {
        return false;
    }
    let (p, c) = product_of(path);
    p.is_some_and(|p| p.eq_ignore_ascii_case(product))
        && c.unwrap_or_default().eq_ignore_ascii_case(company.unwrap_or_default().trim())
}

/// Whether both files are builds of the same product.
pub fn same_product_as(path: &Path, other: &Path) -> bool {
    let (p, c) = product_of(other);
    same_product(path, p.as_deref(), c.as_deref())
}

/// The version-info product version without build metadata ("0.9.0+abc" reads 0.9.0).
pub fn version_of(path: &Path) -> Option<String> {
    let v = win32::version_info(path)?.product_version?;
    let v = v.split('+').next().unwrap_or_default().trim().to_owned();
    (!v.is_empty()).then_some(v)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// The real Mod Tools files, when this machine has them (GSI_GAME, or the author's library): every Treyarch file
    /// the setups replace is classified as Treyarch's, by hash or by its signer.
    #[test]
    fn classifies_real_originals_when_present() {
        let game = std::env::var("GSI_GAME")
            .unwrap_or_else(|_| r"I:\SteamLibrary\steamapps\common\Call of Duty Black Ops III".to_owned());
        let game = Path::new(&game);
        if !game.is_dir() {
            return;
        }
        let o = Originals::new();
        for rel in [
            "bin/.bo3mt-backups/modlauncher.exe",
            "sound/.bo3mt-backups/snd_convert.exe",
            "bin/.gscode-backups/modlauncher.exe",
            "sound/.gscode-backups/snd_convert.exe",
            "sound/libFLAC.dll",
            "bin/asseteditor_modtools.exe",
            "bin/jansson64r_orig.dll",
            "bin/ispc_texcomp64r_orig.dll",
        ] {
            let p = game.join(rel);
            if p.is_file() {
                assert!(o.is_treyarch(&p, None), "{rel}: {:?}", crate::win32::signer_subjects(&p));
            }
        }
        assert!(!o.is_treyarch(&game.join("bin/linker_modtools.exe").with_extension("nope"), None));
    }
}
