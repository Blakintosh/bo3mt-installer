# BO3 Mod Tools installer

The native Rust/GPUI setup template for the BO3 Mod Tools family of replacements and companions (`bo3mt-setup.exe`). One build is one product's setup (`<id>-setup.exe`), carrying that product's release bundle; there is no suite. How a release is made, installed and updated is in `docs/release-contract.md` and `docs/release.md`.

| Product       | Installs into `<BO3>`                                                                                 | Replaces (backed up) |
|---------------|-------------------------------------------------------------------------------------------------------|----------------------|
| Ultrasound    | `sound\snd_convert.exe`, `sound\libFLAC.dll`                                                          | both                 |
| Blackbird     | `bin\modlauncher.exe`, `bin\steam\steam_api64.dll`                                                    | `bin\modlauncher.exe` |
| Apex          | `bin\asseteditor_modtools.exe` (Replace) or `bin\Apex.exe` (Alongside)                                | APE, in Replace mode |
| Dragon        | `bin\dragon.exe`                                                                                      | nothing              |
| Stock Library | `bin\stocklib\stocklib.exe`; `bin\plugins\StockLibrary\StockLibrary.dll` and `.ini` when MTPlugins is present | nothing              |

It follows the same philosophy as the apps: the job, done well, and nothing else. It installs, updates, restores after a Mod Tools verify, and uninstalls. It does not download, auto-update, collect anything or ask questions that have a right answer. Apex's Replace/Alongside choice is the one question, and it defaults to Alongside when Blackbird (which opens `bin\Apex.exe`) is installed, else Replace.

## Non-negotiables

- **Never lose a Treyarch file.** Before overwriting anything we did not put there, copy it into a hidden `.bo3mt-backups` folder beside it (`<BO3>\bin\.bo3mt-backups\modlauncher.exe`). Legacy `.gscode-backups` folders from older installs are still read on uninstall and automatically migrated to `.bo3mt-backups` on upgrade/reinstall. Uninstall restores originals byte for byte, deletes the backup and removes the folder once it's empty (`docs/manual-uninstall.md`).
- Only files `gsi-facts` (`originals.rs`) classifies as Treyarch's (known hash, Treyarch/Activision version info or signer) are backed up or replace a backup, including one Steam restored during a verify. Anything unrecognised is copied to `.bo3mt-backups\<name>.replaced-<timestamp>` and the user is told no original was found.
- Receipts (`%LOCALAPPDATA%\BO3ModTools\receipts\<hash>\<id>.json`, automatically migrated from legacy `%LOCALAPPDATA%\gscode\`) are the only source of truth for what we installed. Uninstall touches nothing a receipt doesn't list, plus `<file>.old` left by an in-place update.
- Installing over a receipt that lists other files (another version, or Apex's other mode) puts those back first, so switching Apex between Replace and Alongside restores APE or removes `bin\Apex.exe`.
- Bundles are appended at release time via `cargo xtask bundle`; binaries are never committed. Backup folders (`.bo3mt-backups`, `.gscode-backups`) are never packed or installed.
- UI uses Titanium (`titanium-kit`) tokens and components on GPUI Kit (`rust/crates/gscode-setup`).

## Workspace (`rust/`)

- `gsi-manifest`: component and bundle manifest parsing, glob expansion, validation (pure, no IO).
- `gsi-resolve`: pure install/update/uninstall resolver (no IO).
- `gsi-facts`: game folder detection, Treyarch original classification, Win32 version info.
- `gsi-engine`: transactional install/uninstall/backup/receipt engine with journal recovery.
- `gsi-bundle`: embedded trailing-zip bundle reader/writer.
- `gscode-setup`: GPUI/Titanium setup app (`bo3mt-setup.exe` and `gscode-setup.exe`).
- `xtask`: `bundle`, `train`, `catalogue`, `pack`, `check`, and release hygiene checks.

## Build & Verify

From `rust/`:

```
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask bundle ../bundles/<id>.json --releases <dir> --app <bo3mt-setup.exe> --out <out>
```

UI stories run via Chase (`chase launch app`, `chase set story <name>`).
