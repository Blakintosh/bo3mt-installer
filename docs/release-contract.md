# Release contract

How Ultrasound, Blackbird, Apex, Dragon and the Stock Library are released, installed and updated. The installer, each
product's `release.ps1` and each product's updater all follow this file; change it here first.

## Where

Each product releases from its own GitHub repo: `Blakintosh/ultrasound`, `Blakintosh/blackbird` (named `Starlaunch`
until it goes public), `Blakintosh/apex`. Until a repo is public its update check fails quietly ("Couldn't check").

Dragon (`dragon`) and the Stock Library (`stocklib` and its Radiant plugin) are closed source. Only compiled
binaries are ever published, to repos that hold releases and a README and no source. **The repos exist (public, empty until the
first release):** `Blakintosh/dragon-releases` and `Blakintosh/stocklib-releases`. Each name is a single
constant, so renaming one is a one-line change, but rebuild every binary that carries it (curl in the update check does
not follow GitHub's redirect for a renamed repo):

| id         | repo                            | constant                       | file                                             |
|------------|---------------------------------|--------------------------------|--------------------------------------------------|
| `dragon`   | `Blakintosh/dragon-releases`    | `$ReleaseRepo`, `RELEASE_REPO` | the Dragon repo's `release.ps1`, `src/update.rs` |
| `stocklib` | `Blakintosh/stocklib-releases`  | `$ReleaseRepo`, `RELEASE_REPO` | `stocklib\release.ps1`, `src/update.rs`          |

Asset names are unchanged: `dragon-X.Y.Z-win-x64.zip`, `dragon-setup.exe`, `stocklib-X.Y.Z-win-x64.zip`,
`stocklib-setup.exe`. Blackbird's `ComponentSpecs` carries the same two repo names.

Both then follow every rule below like the other three. A binaries-only repo needs one commit (the README) before the
first release, because `gh release create` tags its default branch and the release script has no source commit to point
it at.

## A release

- Tag `vX.Y.Z`, equal to the product's version (`Cargo.toml` / `<Version>` in the csproj). A full release, never a
  pre-release; updaters read `GET https://api.github.com/repos/<owner>/<repo>/releases/latest`.
- Two assets, `<id>` being `ultrasound`, `blackbird`, `apex`, `dragon` or `stocklib`:
  - `<id>-X.Y.Z-win-x64.zip`: the bundle. Paths are relative to the Black Ops III folder, no top-level folder,
    nothing but the files that get installed. Unzipping it into the BO3 folder is the manual install.

    | id         | files                                                                                        |
    |------------|----------------------------------------------------------------------------------------------|
    | ultrasound | `sound/snd_convert.exe`, `sound/libFLAC.dll`                                                 |
    | blackbird  | `bin/modlauncher.exe`, `bin/steam/steam_api64.dll`                                           |
    | apex       | `bin/Apex.exe`                                                                               |
    | dragon     | `bin/dragon.exe`                                                                |
    | stocklib   | `bin/stocklib/stocklib.exe`, `bin/plugins/StockLibrary/StockLibrary.dll`, `bin/plugins/StockLibrary/StockLibrary.ini` |

  - `<id>-setup.exe`: the installer, built from gscode-installer with the bundle embedded.
- Integrity: updaters accept a bundle only if its SHA-256 equals the asset's `digest` (`sha256:<hex>`) in the
  release API response. No digest, no install.
- Release notes are the release body, plain Markdown.
- Hygiene, for every file that ships, the setups included: no PDB beside it or named in it, no local or user path, no
  confidential names. Each app's release script checks its binaries and `cargo xtask bundle` checks the setup.

## Files that don't install the same way everywhere

Only the Stock Library has these; the setup and an updater apply the same rules:

- The Radiant plugin (`StockLibrary.dll` and `StockLibrary.ini`) is installed only when the MTPlugins host,
  `bin/plugins/RadiantPlugins.dll` (loaded through `bin/d3d9.dll`), exists. Without it only `stocklib.exe` is installed,
  and `stocklib status` reports the plugin as not installed. When the host appears later, the setup reads as "a different
  build" and Reinstall adds the plugin; when it goes, Reinstall takes the plugin out.
- `StockLibrary.ini` is the user's once it exists. It is written only when it isn't there, never replaced by an update
  or a reinstall, and uninstall deletes it only while it still has the contents we shipped (an edited one stays, with a
  note).
- `stocklib.exe` and `dragon.exe` carry a version resource (product `Stock Library` / `Dragon`, company `Blakintosh`,
  product version equal to the release), which is how the installer recognises a copy the product updated itself. The
  plugin DLL has none.

## Updating in place

- The BO3 folder is the parent of the folder the running exe's bundle path starts with (`bin/` or `sound/`).
- Apex installed as a replacement for the Asset Property Editor runs as `bin\asseteditor_modtools.exe`; its
  `bin/Apex.exe` is installed under the running exe's name. Every other file keeps its bundle name.
- Swap: for each file, delete any `<file>.old`, rename the existing file to `<file>.old` (Windows allows this for
  a running exe or loaded DLL), move the new file in. If any step fails, put every file back and report it.
  Each app deletes leftover `<file>.old` files on start; uninstall deletes them too. (Dragon and the Stock Library do
  this at the start of every run, for their own exe and, for the Stock Library, its plugin files.)
- An updated file is still "ours" to the installer: same version-info product and company as the receipt's.
- Test feed: the environment variable `GSCODE_UPDATE_FEED`, when set, replaces the releases/latest URL (an
  `http://` or `file://` URL to a JSON document of the same shape). Tests and Shots use it; nothing else does.
  Dragon and the Stock Library also replace `{id}` in it with their id (`dragon`, `stocklib`), so one variable can
  serve every product, e.g. `file:///C:/feeds/{id}.json`.

## Who updates what: `BO3MT_UPDATES_MANAGED_BY`

A host that manages updates sets `BO3MT_UPDATES_MANAGED_BY=<host>` (for example `blackbird`) in the environment of every
process it starts; products with their own updater defer to it. The variable is inherited, because the product is often
started by another program rather than by the host (the Linker runs `snd_convert.exe`, Blackbird runs the Linker).
A product that sees it non-empty never checks for, downloads or installs an update on its own initiative. Run outside the
host the variable is absent and the product updates itself exactly as before.

- Ultrasound has a background updater (a detached `--update` after a successful run). That, and any other self-update
  trigger, is skipped while the variable is set. An explicit `--check-update` still answers.
- Dragon and the Stock Library never update themselves, so the variable changes nothing for them.
- The host does the checking, so every product answers the same question the same way: Ultrasound too has
  `snd_convert --check-update [--json] [--refresh]`, with the JSON object of the next section, the same cache rules
  (`%LOCALAPPDATA%\BO3ModTools\updates\ultrasound.json`), `GSCODE_UPDATE_FEED` with `{id}` replaced by `ultrasound`, and
  exit code 0.

## Checking for an update from outside (Dragon, Stock Library, Ultrasound)

Dragon and the Stock Library are command line tools: they never prompt, and they never check on their own. A program
that does have a window (Blackbird, which Apex can reuse) asks them:

```
dragon -check-update [-json] [-refresh]
stocklib update-check [--json] [--refresh]
```

- It is its own command. No link, watch, index, serve or any other command runs it, so a check can never happen during
  a link or hold one up. A caller starts it as a separate process, off its UI thread, and may ignore the answer.
- It reads the release feed (`GSCODE_UPDATE_FEED` when set, else the product's `releases/latest`) with Windows' own
  `curl.exe`: 3 s to connect, 6 s in all, https only (any of https, http and file with the test feed), 1 MiB at most.
- The answer is cached in `%LOCALAPPDATA%\BO3ModTools\updates\<id>.json` and reused for a day (a failure for an hour, so
  an offline machine isn't asked again at once). The cache is keyed by the feed URL, a clock set back makes it stale, and
  `-refresh` / `--refresh` skips it. The last good release survives a failed check, so an update already found is still
  offered. It is judged against the running version every time, so it clears itself after an update.
- It always exits 0. Trouble is part of the answer.
- `-json` / `--json` prints one JSON object on one line; without it, one sentence.

```json
{
  "current": "1.0.0",
  "latest": "1.1.0",
  "update_available": true,
  "url": "https://github.com/Blakintosh/dragon-releases/releases/tag/v1.1.0",
  "digest": "sha256:<64 hex digits>",
  "notes": "the release body, Markdown, at most 16 KiB",
  "bundle_url": "https://github.com/.../dragon-1.1.0-win-x64.zip",
  "installer_url": "https://github.com/.../dragon-setup.exe",
  "checked_at": 1791900000,
  "cached": false,
  "error": null
}
```

  | field                         | meaning                                                                                 |
  |-------------------------------|-----------------------------------------------------------------------------------------|
  | `current`                     | the running product's version                                                           |
  | `latest`                      | the newest full release's version, or `null` when none is known                         |
  | `update_available`            | `latest` is newer than `current`                                                        |
  | `url`                         | the release page, to show the user                                                      |
  | `digest`                      | the bundle's `sha256:<hex>`, or `null`. With no digest there is nothing to install       |
  | `notes`                       | the release notes                                                                       |
  | `bundle_url`, `installer_url` | where to download the two assets, or `null`                                             |
  | `checked_at`, `cached`        | when the feed was last asked (Unix seconds) and whether this answer came from the cache |
  | `error`                       | why the check failed (`latest` may still hold an earlier answer), else `null`           |

A program that prompts on `update_available` installs it as this contract says: download `bundle_url`, require its
SHA-256 to equal `digest`, then swap the files in. Dragon and the Stock Library are separate programs, so the installing
program must not run while a link is in progress, and a running `dragon.exe` is replaced by the rename to `.old`
like any other running exe. Or it opens `installer_url`'s release page (`url`) and lets the user run the setup.

## What the setups leave behind

Receipts live in `%LOCALAPPDATA%\gscode\installer\receipts`, as for every product. Dragon and the Stock Library also
write a component record that Blackbird, Apex and each other read, and build data of their own. Uninstall:

- always removes the product's record, `%LOCALAPPDATA%\BO3ModTools\components\<hash>\<id>.json`;
- offers, as a checkbox (off by default), to also delete what the tool built: for the Stock Library
  `%LOCALAPPDATA%\BO3ModTools\stock\<hash>` (the index and its caches, a few hundred MB), for Dragon
  `%LOCALAPPDATA%\Dragon\cache`. The checkbox names the size;
- never deletes through a link: a junction or symlink anywhere in a folder it was asked to delete leaves the whole
  folder alone, with a note.

`<hash>` is FNV-1a 64 of the lowercased install path (backslashes, no trailing one) as 16 hex digits, the same key
`stocklib` and Dragon use.
