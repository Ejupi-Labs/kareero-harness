[CmdletBinding()]
param(
    [string]$ProductRoot = (Split-Path -Parent $PSScriptRoot),
    [string]$OutputDirectory,
    [switch]$Offline
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$builder = Split-Path -Parent $PSScriptRoot
$ProductRoot = (Resolve-Path -LiteralPath $ProductRoot).Path
if (-not $OutputDirectory) { $OutputDirectory = Join-Path $builder 'src-tauri/target/distributions' }
$OutputDirectory = [IO.Path]::GetFullPath($OutputDirectory)
if ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'Arm64' -or
    [Environment]::OSVersion.Platform -ne 'Win32NT') { throw 'Run this builder on Windows ARM64.' }
function Assert-Exit { if ($LASTEXITCODE -ne 0) { throw "Command exited $LASTEXITCODE." } }
function Source-Revision([string]$directory) {
    $revision = git -C $directory rev-parse HEAD; Assert-Exit
    # Tauri may rewrite Cargo.toml to identical bytes. Compare contents and index
    # instead of rejecting an otherwise harmless worktree stat-cache entry.
    git -C $directory diff --quiet --no-ext-diff HEAD --; Assert-Exit
    git -C $directory diff --cached --quiet --no-ext-diff HEAD --; Assert-Exit
    $unknown = @(git -C $directory ls-files --others --exclude-standard); Assert-Exit
    $flags = @(git -C $directory ls-files -v); Assert-Exit
    if ($revision -cnotmatch '^[a-f0-9]{40}$' -or $unknown.Count -or @($flags | Where-Object { $_ -cnotlike 'H *' }).Count) { throw 'Build from a clean Git revision.' }
    $revision
}
function File-Pin([string]$path) {
    $bytes = [IO.File]::ReadAllBytes($path)
    if ($bytes.Length -lt 128 -or $bytes.Length -gt 150MB -or $bytes[0] -ne 77 -or $bytes[1] -ne 90) { throw 'Unexpected PE file.' }
    $pe = [BitConverter]::ToInt32($bytes,60)
    if ($pe -lt 64 -or $pe -gt $bytes.Length-6 -or [BitConverter]::ToUInt32($bytes,$pe) -ne 17744 -or [BitConverter]::ToUInt16($bytes,$pe+4) -ne 43620) { throw 'Expected an ARM64 PE.' }
    [ordered]@{bytes=$bytes.Length;sha256=(Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()}
}
$revision = Source-Revision $ProductRoot
$builderRevision = Source-Revision $builder
$version = (Get-Content -Raw -LiteralPath (Join-Path $ProductRoot 'src-tauri/tauri.conf.json') | ConvertFrom-Json).version
if($version -cnotmatch '^[0-9]+\.[0-9]+\.[0-9]+$'){throw 'Invalid product version.'}
[void][IO.Directory]::CreateDirectory($OutputDirectory)
$archive = Join-Path $OutputDirectory ("Kareero-$version-windows-arm64-"+$revision.Substring(0,12)+'.zip')
if (Test-Path -LiteralPath $archive) {throw 'An archive already exists for that revision in this directory.'}
$oldTarget = $env:CARGO_TARGET_DIR
$oldDigest = $env:KAREERO_PACKAGE_MANIFEST_SHA256
$oldOffline = $env:CARGO_NET_OFFLINE
if (!$oldTarget) { $env:CARGO_TARGET_DIR = Join-Path $builder 'src-tauri/target' }
$env:CARGO_TARGET_DIR = [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR)
$stageParent = Join-Path $OutputDirectory ('.construction-'+[guid]::NewGuid().ToString('N'))
if(Test-Path -LiteralPath $stageParent){throw 'Staging collision.'}
[void][IO.Directory]::CreateDirectory($stageParent)
$stage = Join-Path $stageParent 'contents'
$payload = Join-Path $stage 'payload'
[void][IO.Directory]::CreateDirectory($payload)
try {
    if($Offline){ $env:CARGO_NET_OFFLINE='true' }
    $cargoFlags = @('--locked')
    $npmFlags = @('--no-audit','--no-fund')
    if($Offline){$cargoFlags+='--offline';$npmFlags+='--offline'}
    Push-Location -LiteralPath $ProductRoot
    try {
        npm.cmd ci @npmFlags; Assert-Exit
        # A previous build may not have watched an optional file that was absent.
        # Forward it explicitly so Cargo sees target configuration changes on a warm build.
        $platformConfig = Join-Path $ProductRoot 'src-tauri/tauri.windows.conf.json'
        $overlay = if (Test-Path -LiteralPath $platformConfig -PathType Leaf) { $platformConfig } else { '{}' }
        node node_modules/@tauri-apps/cli/tauri.js build --no-bundle --config $overlay -- --bin kareero --bin kareero-cli @cargoFlags; Assert-Exit
        $build = Join-Path $env:CARGO_TARGET_DIR 'release'
        [IO.File]::Copy((Join-Path $build 'kareero.exe'), (Join-Path $payload 'kareero.exe'), $false)
        [IO.File]::Copy((Join-Path $build 'kareero-cli.exe'), (Join-Path $payload 'kareero-cli.exe'), $false)
    } finally { Pop-Location }
    $manifest=[ordered]@{format=1;revision=$revision;productVersion=$version;platform='windows-arm64';desktop=(File-Pin (Join-Path $payload 'kareero.exe'));cli=(File-Pin (Join-Path $payload 'kareero-cli.exe'))}
    $manifestPath=Join-Path $stage 'release.json'
    [IO.File]::WriteAllText($manifestPath,($manifest | ConvertTo-Json -Compress -Depth 4),[Text.UTF8Encoding]::new($false))
    $env:KAREERO_PACKAGE_MANIFEST_SHA256=(Get-FileHash -LiteralPath $manifestPath -Algorithm SHA256).Hash.ToLowerInvariant()
    cargo build --release -p kareero-setup --manifest-path (Join-Path $builder 'src-tauri/Cargo.toml') @cargoFlags; Assert-Exit
    $setup=Join-Path $stage 'Kareero Setup.exe'
    [IO.File]::Copy((Join-Path $env:CARGO_TARGET_DIR 'release/kareero-setup.exe'),$setup,$false)
    $setupPin=File-Pin $setup
    $instructions = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'windows-installation.txt')).TrimEnd()
    $notice = [IO.File]::ReadAllText((Join-Path $ProductRoot 'src/assets/NOTICE.md'))
    [IO.File]::WriteAllText((Join-Path $stage 'Installation.txt'), ($instructions + [Environment]::NewLine + [Environment]::NewLine + $notice), [Text.UTF8Encoding]::new($false))
    if((Source-Revision $ProductRoot) -cne $revision -or (Source-Revision $builder) -cne $builderRevision){throw 'Source changed during build.'}
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $partial=Join-Path $stageParent 'complete.zip'
    [IO.Compression.ZipFile]::CreateFromDirectory($stage,$partial,[IO.Compression.CompressionLevel]::Optimal,$false)
    [IO.File]::Move($partial,$archive)
    [ordered]@{archive=$archive;sha256=(Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant();productRevision=$revision;builderRevision=$builderRevision;manifest=$manifest;setup=$setupPin;signing='unsigned'} | ConvertTo-Json -Depth 6
} finally {
    $env:CARGO_TARGET_DIR=$oldTarget;$env:CARGO_NET_OFFLINE=$oldOffline;$env:KAREERO_PACKAGE_MANIFEST_SHA256=$oldDigest
    $resolved = (Resolve-Path -LiteralPath $stageParent).Path
    if([IO.Path]::GetDirectoryName($resolved) -eq $OutputDirectory -and [IO.Path]::GetFileName($resolved) -match '^\.construction-[a-f0-9]{32}$'){
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}
