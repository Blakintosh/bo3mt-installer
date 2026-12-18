# Uninstalling by hand

The setup's Uninstall button does all of this for you. These steps are for when the setup isn't available.
`<BO3>` is your `Call of Duty Black Ops III` folder.

Every Treyarch file a setup replaced is kept in a hidden `.bo3mt-backups` folder beside it (older installs may have
used `.gscode-backups`). To see hidden folders in File Explorer, choose View > Show > Hidden items. A file ending in
`.old` beside a tool is left by the tool updating itself; it's safe to delete once the tool is closed.

## Ultrasound

1. Close the Mod Tools.
2. Move the files in `<BO3>\sound\.bo3mt-backups\` (`snd_convert.exe` and `libFLAC.dll`) up into
   `<BO3>\sound\`, replacing the files there.
3. Delete `<BO3>\sound\.bo3mt-backups\`.

A file named like `snd_convert.exe.replaced-20261002-153000` isn't Treyarch's original: it's a copy of an
unrecognised file the setup found in that spot. Keep it only if you know what it is.

## Blackbird

1. Close the Mod Tools Launcher.
2. Move `modlauncher.exe` from `<BO3>\bin\.bo3mt-backups\` up into `<BO3>\bin\`, replacing the file there.
3. Delete `<BO3>\bin\.bo3mt-backups\` and `<BO3>\bin\steam\`. Leave `<BO3>\bin\steam_api64.dll` alone; it's
   Treyarch's.

## Apex

1. Close Apex and the Asset Property Editor.
2. If Apex replaced the Asset Property Editor: move `asseteditor_modtools.exe` from `<BO3>\bin\.bo3mt-backups\`
   up into `<BO3>\bin\`, replacing the file there, and delete `<BO3>\bin\.bo3mt-backups\` if it's now empty.
3. If Apex was installed alongside it: delete `<BO3>\bin\Apex.exe`.

## Dragon

1. Close Blackbird and the Mod Tools.
2. Delete `<BO3>\bin\dragon.exe`. Dragon replaced nothing, so there's nothing to put back.
3. Optionally delete what it built: `%LOCALAPPDATA%\Dragon\cache` and
   `%LOCALAPPDATA%\BO3ModTools\components\<hash>\dragon.json`.

## Stock Library

1. Close Apex, Blackbird and Radiant.
2. Delete `<BO3>\bin\stocklib\` and `<BO3>\bin\plugins\StockLibrary\` (keep `StockLibrary.ini` from it if you want
   your settings back later). Don't delete `<BO3>\bin\plugins\RadiantPlugins.dll`; that's the plugin host.
3. Optionally delete the index and caches it built: the folder `%LOCALAPPDATA%\BO3ModTools\stock\<hash>`, and
   `%LOCALAPPDATA%\BO3ModTools\components\<hash>\stocklib.json`. `<hash>` is the folder name under `stock` that holds
   `stock.db` (there is one per Black Ops III folder).

## Or let Steam put the originals back

The simplest alternative is to verify the Mod Tools in Steam: in your Library, right-click Call of Duty: Black
Ops III - Mod Tools, choose Properties > Installed Files > Verify integrity of game files. Steam puts back
Treyarch's `snd_convert.exe`, `libFLAC.dll`, `modlauncher.exe` and `asseteditor_modtools.exe`.

Steam doesn't remove files it didn't install, so afterwards these are left behind and are safe to delete:

- `<BO3>\bin\steam\` and `<BO3>\bin\Apex.exe`
- `<BO3>\bin\.bo3mt-backups\` and `<BO3>\sound\.bo3mt-backups\` (and `.gscode-backups\` if present from an older install)

## Afterwards

The setups' records are in `%LOCALAPPDATA%\BO3ModTools\receipts\` (and `%LOCALAPPDATA%\gscode\` for older installs).
Delete those folders too, or a setup will still show its tool as installed.
