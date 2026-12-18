//! "Continue with Blackbird": when Blackbird is the launcher in the chosen game folder, a setup for anything else can
//! hand its release to Blackbird's module manager instead of installing it itself. The setup copies the release zip
//! it carries to `%LOCALAPPDATA%\BO3ModTools\handoff\<release>-<version>.zip` (written beside, checked against its
//! SHA-256, then renamed into place) and starts `<BO3>\bin\modlauncher.exe --install-module <zip>`. It's only ever an
//! offer: Install stays where it was.

use std::ffi::OsString;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use gsi_engine::Release;

/// The release that is Blackbird itself: its own setup never hands off to it.
pub const BLACKBIRD_RELEASE: &str = "blackbird";
/// Blackbird's switch for installing a release zip as a module.
pub const INSTALL_MODULE: &str = "--install-module";

/// Whether to offer the handoff: Blackbird is in the game folder and this setup's release isn't Blackbird.
pub fn offered(blackbird_detected: bool, release: &str) -> bool {
    blackbird_detected && !release.trim().is_empty() && !release.eq_ignore_ascii_case(BLACKBIRD_RELEASE)
}

/// `<local>\BO3ModTools\handoff`.
pub fn handoff_dir(local_app_data: &Path) -> PathBuf {
    local_app_data.join(gsi_engine::setup_lock::SHARED_DIR).join("handoff")
}

/// `<local>\BO3ModTools\handoff\<release>-<version>.zip`.
pub fn handoff_path(local_app_data: &Path, release: &str, version: &str) -> PathBuf {
    handoff_dir(local_app_data).join(format!("{release}-{version}.zip"))
}

/// `<BO3>\bin\modlauncher.exe`.
pub fn launcher(game: &Path) -> PathBuf {
    game.join("bin").join("modlauncher.exe")
}

/// The program and arguments that hand `zip` to Blackbird.
pub fn command(game: &Path, zip: &Path) -> (PathBuf, Vec<OsString>) {
    (launcher(game), vec![OsString::from(INSTALL_MODULE), zip.as_os_str().to_owned()])
}

#[derive(Debug)]
pub enum HandoffError {
    /// The written copy didn't read back with the release's SHA-256.
    Damaged {
        expected: String,
        found: String,
    },
    Io {
        context: String,
        error: std::io::Error,
    },
}

impl std::fmt::Display for HandoffError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Damaged { expected, found } => {
                write!(f, "the copy of the release came out as SHA-256 {found}, not {expected}")
            }
            Self::Io { context, error } => write!(f, "{context}: {error}"),
        }
    }
}

impl std::error::Error for HandoffError {}

fn io(context: impl Into<String>) -> impl FnOnce(std::io::Error) -> HandoffError {
    let context = context.into();
    move |error| HandoffError::Io { context, error }
}

/// Writes `bytes` to `dest` all or nothing: a temporary file beside it, flushed, read back and checked against
/// `sha256`, then renamed over `dest`. A failure leaves no partial zip at `dest`.
pub fn stage_bytes(bytes: &[u8], sha256: &str, dest: &Path) -> Result<PathBuf, HandoffError> {
    let dir = dest.parent().ok_or_else(|| HandoffError::Io {
        context: dest.display().to_string(),
        error: std::io::Error::new(std::io::ErrorKind::InvalidInput, "no parent folder"),
    })?;
    std::fs::create_dir_all(dir).map_err(io(format!("creating {}", dir.display())))?;
    let name = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut file = std::fs::File::create(&tmp).map_err(io(format!("creating {}", tmp.display())))?;
        file.write_all(bytes).map_err(io(format!("writing {}", tmp.display())))?;
        file.sync_all().map_err(io(format!("flushing {}", tmp.display())))?;
        drop(file);
        let found = gsi_facts::sha256_file(&tmp).map_err(io(format!("reading back {}", tmp.display())))?;
        if !found.eq_ignore_ascii_case(sha256) {
            return Err(HandoffError::Damaged { expected: sha256.to_ascii_lowercase(), found });
        }
        std::fs::rename(&tmp, dest).map_err(io(format!("moving the release to {}", dest.display())))
    })();
    if result.is_err() {
        // Best effort: a stray temporary file is harmless, and the next handoff overwrites it.
        drop(std::fs::remove_file(&tmp));
    }
    result.map(|()| dest.to_path_buf())
}

/// Copies `release`'s zip, as this setup carries it, to its handoff path. The SHA-256 is the one the bundle pinned:
/// the bytes were checked against it when the setup opened.
pub fn stage(local_app_data: &Path, release: &Release) -> Result<PathBuf, HandoffError> {
    let bytes = release.zip_bytes();
    let sha = gsi_facts::sha256_bytes(bytes);
    stage_bytes(bytes, &sha, &handoff_path(local_app_data, &release.name, &release.version.to_string()))
}

/// Starts Blackbird with the zip, detached from this setup so it outlives it. Doesn't wait.
pub fn launch(game: &Path, zip: &Path) -> Result<(), HandoffError> {
    let (exe, args) = command(game, zip);
    if !exe.is_file() {
        return Err(HandoffError::Io {
            context: format!("starting {}", exe.display()),
            error: std::io::Error::new(std::io::ErrorKind::NotFound, "it isn't there"),
        });
    }
    let mut cmd = std::process::Command::new(&exe);
    cmd.args(&args).current_dir(exe.parent().unwrap_or(game));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    // The child is not waited for: Blackbird carries on after the setup closes.
    let child = cmd.spawn().map_err(io(format!("starting {}", exe.display())))?;
    drop(child);
    Ok(())
}

/// Stage then launch: the whole "Continue with Blackbird" action.
pub fn run(local_app_data: &Path, game: &Path, release: &Release) -> Result<PathBuf, HandoffError> {
    let zip = stage(local_app_data, release)?;
    launch(game, &zip)?;
    Ok(zip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_offered_only_with_blackbird_and_never_for_blackbird() {
        assert!(offered(true, "apex"));
        assert!(offered(true, "ultrasound"));
        assert!(!offered(false, "apex"));
        assert!(!offered(true, "blackbird"));
        assert!(!offered(true, "Blackbird"));
        assert!(!offered(true, ""));
    }

    #[test]
    fn the_paths_and_arguments_are_blackbirds() {
        let local = Path::new(r"C:\Users\me\AppData\Local");
        let zip = handoff_path(local, "apex", "0.9.0");
        assert_eq!(zip, local.join("BO3ModTools").join("handoff").join("apex-0.9.0.zip"));
        let game = Path::new(r"D:\SteamLibrary\steamapps\common\Call of Duty Black Ops III");
        let (exe, args) = command(game, &zip);
        assert_eq!(exe, game.join("bin").join("modlauncher.exe"));
        assert_eq!(args, vec![OsString::from("--install-module"), zip.into_os_string()]);
    }

    #[test]
    fn staging_writes_the_zip_atomically_and_checks_it() {
        let local = tempfile::tempdir().unwrap();
        let dest = handoff_path(local.path(), "apex", "0.9.0");
        let bytes = b"PK release bytes".to_vec();
        let sha = gsi_facts::sha256_bytes(&bytes);
        assert_eq!(stage_bytes(&bytes, &sha, &dest).unwrap(), dest);
        assert_eq!(std::fs::read(&dest).unwrap(), bytes);
        // Again over an older copy: replaced whole.
        std::fs::write(&dest, b"stale").unwrap();
        stage_bytes(&bytes, &sha.to_ascii_uppercase(), &dest).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), bytes);
        // Nothing but the zip is left in the folder.
        let names: Vec<_> =
            std::fs::read_dir(handoff_dir(local.path())).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(names, [OsString::from("apex-0.9.0.zip")]);
    }

    #[test]
    fn a_copy_that_does_not_match_is_not_left_behind() {
        let local = tempfile::tempdir().unwrap();
        let dest = handoff_path(local.path(), "apex", "0.9.0");
        let wrong = "0".repeat(64);
        let err = stage_bytes(b"bytes", &wrong, &dest).unwrap_err();
        assert!(matches!(err, HandoffError::Damaged { .. }), "{err}");
        assert!(!dest.exists());
        assert_eq!(std::fs::read_dir(handoff_dir(local.path())).unwrap().count(), 0);
    }

    #[test]
    fn launching_without_a_launcher_fails_cleanly() {
        let game = tempfile::tempdir().unwrap();
        let err = launch(game.path(), Path::new("x.zip")).unwrap_err();
        assert!(err.to_string().contains("modlauncher.exe"), "{err}");
    }
}
