# The release train (Gscode Setup 2)

One coordinated release builds every setup from the same release zips: Ultrasound, Blackbird, Apex, Dragon, the Stock
Library, Blak Shaders and Mod Tools patches. A setup is one copy of the app (`gscode-setup.exe`) with a bundle
appended: the setup's `bundle.json` and the release zips it pins. A setup never downloads anything.

The train builds artifacts only. Nothing in it publishes, tags or uploads; that is the last step, done by hand.

All commands run from `rust/`. Builds use `CARGO_TARGET_DIR=C:\cargo-target\gscode-installer`.

## 1. Each repo makes its release zip

Each repo's `release.ps1` produces `<release>-X.Y.Z-win-x64.zip`, laid out like the BO3 folder, with its packed
`components.json` (schema `gscode.components/0`, version filled in, every file a path with its size and SHA-256) at
the root of the zip.

| Release         | Repo                    | Zip                                                     |
|-----------------|-------------------------|---------------------------------------------------------|
| `ultrasound`    | `J:\Github\ultrasound`  | `artifacts\ultrasound-X.Y.Z-win-x64.zip`                |
| `blackbird`     | `J:\Github\blackbird`   | `artifacts\blackbird-X.Y.Z-win-x64.zip`                 |
| `apex`          | `J:\Github\apex`        | `artifacts\apex-X.Y.Z-win-x64.zip`                      |
| `dragon`        | `J:\Github\bb-linker`   | `artifacts\dragon-X.Y.Z-win-x64.zip`                    |
| `stocklib`      | `J:\Github\stocklib`    | `artifacts\stocklib-X.Y.Z-win-x64.zip`                  |
| `mt-patches`    | `J:\Github\bo3-mt-patches` | `artifacts\mt-patches-X.Y.Z-win-x64.zip`             |
| `blak-shaders`  | `J:\Github\bo3-shaders` | `artifacts\blak-shaders-X.Y.Z-win-x64.zip`              |
| `tess-topology` | `J:\Github\mt-plugins`  | packed by `cargo xtask pack` (below)                    |

TessTopology has `build.bat` and no `release.ps1`. Build it, then pack its folder; its `components.json` lists
explicit paths, and each file is found at its install path or by name in the build folder. The version is
`api.version` in `TessTopology.c`:

```
cargo xtask pack J:\Github\mt-plugins\TessTopology --version 1.0.0 --out <releases>
```

A zip from before manifests existed (a product whose `release.ps1` doesn't pack `components.json` yet) can still go
in: put its manifest beside it as `<release>.components.json`. The setup then carries that file next to the zip.

## 2. Put the zips in one folder

Copy every zip, one version per release, into one folder (`<releases>` below), with any `<release>.components.json`
from step 1.

## 3. `cargo xtask train`

```
cargo xtask train --releases <releases> --app <gscode-setup.exe> --out <out>
```

It does, in order, and stops at the first failure:

1. **The catalogue check** (also `cargo xtask catalogue --releases <releases>` on its own): every manifest is valid,
   every file matches its SHA-256, there is one version per release, each component id and each installed path is
   owned by exactly one component across all releases, and every `requires` is met by some component or a known
   external (`dragon`, `mtplugins`, `apex`).
2. **Every setup in `bundles/`** (also `cargo xtask bundle bundles/<id>.json --releases ... --app ... --out ...`):
   each release it names is pinned by SHA-256 into `bundle.json`; its roots must be components it carries and every
   `requires` of what it carries must be met inside it or by a known external. The app exe is copied, the payload
   appended, and the result `<out>/<id>-setup.exe` is scanned for forbidden strings (user paths, this machine's user
   name, the build folders, PDB names, the closed-source research) and read back.
3. **`SHA256SUMS.txt`** for every setup, and **`RELEASE-NOTES.md`**: one section per setup listing each component and
   version it carries (the ones the user ticks as `choice`), with an empty "What's new" to fill in.

It also says which zips in the folder no setup carries.

## 4. Publish

By hand: fill in `RELEASE-NOTES.md`, check `SHA256SUMS.txt`, then tag and upload the setups. Each product's own
release (its zip and its digest, `docs/release-contract.md`) is published from its own repo as before.

## The bundle format

`bundles/<id>.json` is the committed form, schema `gscode.bundle/0`, with releases named:

```json
{ "schema": "gscode.bundle/0", "id": "blak-shaders", "title": "Blak Shaders", "summary": "...", "icon": "blak-shaders",
  "roots": ["blak-parallax", "blak-tessellation", "blak-frosted-glass"],
  "releases": ["blak-shaders", "mt-patches", "tess-topology"] }
```

The setup carries `bundle.json`, the same with each release pinned, which acts as the lockfile:

```json
"releases": [{ "file": "mt-patches-0.1.0-win-x64.zip", "sha256": "..." },
             { "file": "apex-0.9.0-win-x64.zip", "sha256": "...",
               "manifest": { "file": "apex.components.json", "sha256": "..." } }]
```

`icon` names one of the app's built-in icons. The exe's own Windows icon is the app's.

The setup exe is laid out as:

```
gscode-setup.exe | payload | footer (64 bytes)
payload = a zip, stored, fixed timestamps: bundle.json, then each file it names
footer  = magic "gscode.bundle/0\n" (16) | payload offset u64 LE | payload length u64 LE | payload SHA-256 (32)
```

`gsi_bundle::Bundle::embedded()` reads it from the running exe (`None` for a development build without one), checks
the footer's SHA-256, then every file against `bundle.json`, and refuses a file the payload holds that `bundle.json`
doesn't name. `Bundle::from_dir` reads `bundle.json` and its files from a folder, for development. An exe signed after
bundling still reads: the footer is also looked for just before a trailing certificate table.

## What the app exe needs

The train takes `gscode-setup.exe` as built, and refuses a setup that names this machine:

- Build it with paths remapped, or panic locations name `C:\Users\<you>\.cargo\registry\...` and the repo:
  `RUSTFLAGS="--remap-path-prefix=<cargo home>=cargo --remap-path-prefix=<repo>=gscode-installer"`.
- Don't let the linker write the PDB's full path into the exe (`-C link-arg=/PDBALTPATH:%_PDB%`, or no debug info).
- Find its bundle with `Bundle::embedded()`, and run with none in development (`Bundle::from_dir`).
- Sign, if at all, after `xtask bundle`; appending to a signed exe breaks its signature.

## Checks

`cargo xtask check` runs `cargo test --workspace -- --include-ignored` (including the slow journal fault sweep and the
end-to-end bundle of the real mt-patches and blak-shaders zips), clippy with warnings as errors, and rustfmt. Plain
`cargo test` skips those two.
