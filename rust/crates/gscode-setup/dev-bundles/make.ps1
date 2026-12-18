# Assembles the dev bundles gscode-setup reads with --bundle <dir>: a folder holding bundle.json (gscode.bundle/0)
# and the release zips it names, from each repo's artifacts\. Binaries are never committed, so run this after the
# repos' release.ps1:
#   pwsh rust/crates/gscode-setup/dev-bundles/make.ps1
#   gscode-setup --bundle rust/crates/gscode-setup/dev-bundles/out/blak-shaders
param(
  [string]$Out = (Join-Path $PSScriptRoot 'out'),
  [string]$MtPatches = 'J:\Github\bo3-mt-patches\artifacts\mt-patches-0.1.0-win-x64.zip',
  [string]$Shaders = 'J:\Github\bo3-shaders\artifacts\blak-shaders-0.1.0-win-x64.zip'
)
$ErrorActionPreference = 'Stop'

function Make-Bundle([string]$Id, [string]$Title, [string]$Summary, [string[]]$Roots, [string[]]$Zips) {
  $dir = Join-Path $Out $Id
  New-Item -ItemType Directory -Force $dir | Out-Null
  $releases = foreach ($zip in $Zips) {
    Copy-Item $zip $dir -Force
    @{ file = (Split-Path $zip -Leaf); sha256 = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLowerInvariant() }
  }
  $bundle = [ordered]@{
    schema = 'gscode.bundle/0'; id = $Id; title = $Title; summary = $Summary; icon = $Id; roots = $Roots; releases = @($releases)
  }
  $bundle | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $dir 'bundle.json') -Encoding utf8NoBOM
  Write-Output "$dir"
}

Make-Bundle 'blak-shaders' 'Blak Shaders' 'Custom shaders and techsets for the game, Radiant and APE. Tick the ones you want.' `
  @('blak-tessellation', 'blak-parallax', 'blak-frosted-glass') @($Shaders, $MtPatches)
Make-Bundle 'mt-patches' 'Mod Tools patches' 'Tessellation support for the stock linker and map compiler. Treyarch''s DLLs are kept, and uninstalling puts them back.' `
  @('mtp-linker-tessellation', 'mtp-cod2map-tess-collision') @($MtPatches)
