//! Release tooling for BO3 Mod Tools Setup (bo3mt-setup, formerly Gscode Setup 2) (`cargo xtask <command>`, run from `rust/`). See `docs/release.md`.
//!
//! It builds artifacts only. Nothing here publishes, tags or uploads anything.

// A command-line tool: its output is the point.
#![allow(clippy::print_stdout, clippy::print_stderr)]

mod bundle;
mod catalogue;
mod check;
mod hygiene;
mod pack;
mod train;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
usage: cargo xtask <command>

  pack <folder> --version X.Y.Z --out <dir>
      Packs a build folder whose components.json lists explicit paths into <release>-X.Y.Z-win-x64.zip.
  catalogue --releases <dir>
      Checks every release zip in <dir> together.
  bundle <bundles/X.json> --releases <dir> --app <bo3mt-setup.exe> --out <dir>
      Builds <id>-setup.exe: the app with the setup's pinned releases appended.
  train --releases <dir> --app <bo3mt-setup.exe> --out <dir> [--bundles <dir>]
      The catalogue check, every setup in bundles/, SHA256SUMS.txt and RELEASE-NOTES.md. Publishes nothing.
  check
      cargo test --workspace -- --include-ignored, clippy and rustfmt.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `rust/`
fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().map(Path::to_path_buf).unwrap_or_default()
}

/// Positional arguments and `--flag value` pairs.
struct Args {
    positional: Vec<String>,
    flags: BTreeMap<String, String>,
}

impl Args {
    fn parse(args: &[String], known: &[&str]) -> Result<Self, String> {
        let mut positional = Vec::new();
        let mut flags = BTreeMap::new();
        let mut it = args.iter();
        while let Some(arg) = it.next() {
            if let Some(flag) = arg.strip_prefix("--") {
                if !known.contains(&flag) {
                    return Err(format!("unknown option --{flag}\n\n{USAGE}"));
                }
                let value = it.next().ok_or_else(|| format!("--{flag} needs a value"))?;
                flags.insert(flag.to_owned(), value.clone());
            } else {
                positional.push(arg.clone());
            }
        }
        Ok(Self { positional, flags })
    }

    fn path(&self, flag: &str) -> Result<PathBuf, String> {
        self.flags.get(flag).map(PathBuf::from).ok_or_else(|| format!("--{flag} is required\n\n{USAGE}"))
    }

    fn one(&self) -> Result<&str, String> {
        match self.positional.as_slice() {
            [one] => Ok(one),
            _ => Err(USAGE.to_owned()),
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let (command, rest) = args.split_first().ok_or_else(|| USAGE.to_owned())?;
    match command.as_str() {
        "pack" => {
            let a = Args::parse(rest, &["version", "out"])?;
            let version = a.flags.get("version").ok_or_else(|| format!("--version is required\n\n{USAGE}"))?;
            let version = gsi_manifest::Version::parse(version).map_err(|e| format!("--version {version}: {e}"))?;
            let zip = pack::pack(Path::new(a.one()?), &version, &a.path("out")?)?;
            println!("{}", zip.display());
        }
        "catalogue" => {
            let a = Args::parse(rest, &["releases"])?;
            let loaded = catalogue::load_dir(&a.path("releases")?)?;
            let problems = catalogue::check(&loaded);
            if !problems.is_empty() {
                return Err(format!("the catalogue check failed:\n  {}", problems.join("\n  ")));
            }
            let components: usize = loaded.iter().map(|l| l.release.manifest.components.len()).sum();
            println!("{} releases, {components} components: they fit together", loaded.len());
        }
        "bundle" => {
            let a = Args::parse(rest, &["releases", "app", "out"])?;
            let source = bundle::read_source(Path::new(a.one()?))?;
            let loaded = catalogue::load_dir(&a.path("releases")?)?;
            let app = a.path("app")?;
            let app = std::fs::read(&app).map_err(|e| format!("{}: {e}", app.display()))?;
            let (exe, _) = bundle::build(&source, &loaded, &app, &a.path("out")?)?;
            println!("{}", exe.display());
        }
        "train" => {
            let a = Args::parse(rest, &["releases", "app", "out", "bundles"])?;
            let bundles = a.flags.get("bundles").map_or_else(|| workspace().join("..").join("bundles"), PathBuf::from);
            let out = a.path("out")?;
            let built = train::train(&a.path("releases")?, &a.path("app")?, &bundles, &out)?;
            for setup in &built.setups {
                println!("{}", out.join(setup).display());
            }
            println!("{}", out.join(train::SUMS).display());
            println!("{}", out.join(train::NOTES).display());
            for file in &built.unused {
                eprintln!("note: no setup carries {file}");
            }
        }
        "check" => {
            Args::parse(rest, &[])?;
            check::check(&workspace())?;
        }
        _ => return Err(USAGE.to_owned()),
    }
    Ok(())
}

#[cfg(test)]
mod tests;
