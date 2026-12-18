//! Embeds the Windows exe icon (resource 1) and VS_VERSION_INFO, and delay-loads DirectX DLLs so the setup never
//! picks up DXVK/proxy DLLs if run from a game folder.
//!
//! Optional build-time overrides for product-specific setups:
//! - `BO3MT_SETUP_ICON`: built-in name (`apex`, `blackbird`, `dragon`, `stocklib`, `ultrasound`) or path to an `.ico`
//! - `BO3MT_SETUP_PRODUCT`: display name (e.g. `Apex Setup`)
//! - `BO3MT_SETUP_VERSION`: `X.Y.Z` version string

use std::path::PathBuf;

// allow: a build script, not the app; the app tier's IO rule doesn't apply here.
#[allow(clippy::disallowed_methods)]
fn main() {
    println!("cargo:rerun-if-env-changed=BO3MT_SETUP_ICON");
    println!("cargo:rerun-if-env-changed=BO3MT_SETUP_PRODUCT");
    println!("cargo:rerun-if-env-changed=BO3MT_SETUP_VERSION");

    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        for dll in ["d3d11.dll", "dxgi.dll", "dcomp.dll"] {
            println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{dll}");
        }
        println!("cargo:rustc-link-arg-bins=delayimp.lib");
        if std::env::var("PROFILE").as_deref() == Ok("release") {
            println!("cargo:rustc-link-arg-bins=/DEBUG:NONE");
        }
    }

    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let icon_override = std::env::var("BO3MT_SETUP_ICON").ok().filter(|s| !s.trim().is_empty());
    let icon = match icon_override.as_deref() {
        Some(name) if !name.contains(['\\', '/']) && !name.ends_with(".ico") => {
            let candidate = manifest.join("assets").join(format!("{name}.ico"));
            if candidate.is_file() { candidate } else { manifest.join("assets/blackbird.ico") }
        }
        Some(path) => PathBuf::from(path),
        None => manifest.join("assets/blackbird.ico"),
    };
    println!("cargo:rerun-if-changed={}", icon.display());
    if !icon.is_file() {
        return;
    }

    let Some(out) = std::env::var_os("OUT_DIR").map(PathBuf::from) else {
        return;
    };
    let icon = icon.canonicalize().unwrap_or(icon);
    let product = std::env::var("BO3MT_SETUP_PRODUCT")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "BO3 Mod Tools Setup".to_owned());
    let version = std::env::var("BO3MT_SETUP_VERSION")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".to_owned()));
    let mut parts = version.split('.');
    let major: u16 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let minor: u16 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1);
    let patch: u16 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let escaped_product = product.replace('\\', "\\\\").replace('"', "\"\"");

    let rc = format!(
        concat!(
            "1 ICON \"{icon}\"\n",
            "1 VERSIONINFO\n",
            "FILEVERSION {major},{minor},{patch},0\n",
            "PRODUCTVERSION {major},{minor},{patch},0\n",
            "FILEFLAGSMASK 0x3fL\n",
            "FILEFLAGS 0x0L\n",
            "FILEOS 0x40004L\n",
            "FILETYPE 0x1L\n",
            "FILESUBTYPE 0x0L\n",
            "BEGIN\n",
            "  BLOCK \"StringFileInfo\"\n",
            "  BEGIN\n",
            "    BLOCK \"040904b0\"\n",
            "    BEGIN\n",
            "      VALUE \"FileDescription\", \"{product}\\0\"\n",
            "      VALUE \"FileVersion\", \"{version}.0\\0\"\n",
            "      VALUE \"InternalName\", \"bo3mt-setup\\0\"\n",
            "      VALUE \"OriginalFilename\", \"bo3mt-setup.exe\\0\"\n",
            "      VALUE \"ProductName\", \"{product}\\0\"\n",
            "      VALUE \"ProductVersion\", \"{version}\\0\"\n",
            "    END\n",
            "  END\n",
            "  BLOCK \"VarFileInfo\"\n",
            "  BEGIN\n",
            "    VALUE \"Translation\", 0x0409, 1200\n",
            "  END\n",
            "END\n",
        ),
        icon = icon.display().to_string().trim_start_matches(r"\\?\").replace('\\', "\\\\"),
        major = major,
        minor = minor,
        patch = patch,
        product = escaped_product,
        version = version,
    );

    let script = out.join("bo3mt-setup.rc");
    if std::fs::write(&script, rc).is_err() {
        println!("cargo:warning=couldn't write {}; the exe will have no icon or version info", script.display());
        return;
    }
    if let Err(error) = embed_resource::compile(&script, embed_resource::NONE).manifest_optional() {
        println!("cargo:warning=couldn't embed the setup icon: {error}");
    }
}
