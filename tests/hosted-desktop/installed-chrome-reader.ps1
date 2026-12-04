[CmdletBinding()]
param(
  [Parameter(Mandatory)][string]$InstalledRoot,
  [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$SourceRevision,
  [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{64}$')][string]$ArchiveSha256,
  [ValidatePattern('^[0-9a-f]{40}$')][string]$CompanionRevision = 'ecc6e46149ec08e1722d70a34bdb8fc3a0587d98',
  [ValidatePattern('^[0-9a-f]{64}$')][string]$CompanionArchiveSha256 = 'c12d791ffec8c934fcacef4f72f901b16cbab0dc81cfc7601a27a611e2e690a8',
  [ValidatePattern('^[a-p]{32}$')][string]$CompanionExtensionId = 'ecmebohahpppjkdmbelpjhgjajogncjk'
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or $env:RUNNER_ARCH -cne 'ARM64' -or !$env:RUNNER_TEMP) {
  throw 'Disposable hosted Windows ARM64 required.'
}
& node (Join-Path $PSScriptRoot 'installed-chrome-reader.mjs') $InstalledRoot $SourceRevision $ArchiveSha256 $CompanionRevision $CompanionArchiveSha256 $CompanionExtensionId
if ($LASTEXITCODE -ne 0) { throw 'Installed Chrome vector process failed.' }
