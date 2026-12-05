[CmdletBinding()]
param(
  [Parameter(Mandatory)][string]$InstalledRoot,
  [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$SourceRevision,
  [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{64}$')][string]$ArchiveSha256,
  [ValidatePattern('^[0-9a-f]{40}$')][string]$CompanionRevision = '773b16cfe8128c2d4133d0a33ef9aa014706514f',
  [ValidatePattern('^[0-9a-f]{64}$')][string]$CompanionArchiveSha256 = '59d5d4f60933a11faeb9bc10cf812968753bd1ec5c1a9fe913e1f29e2bc6677f',
  [ValidatePattern('^[a-p]{32}$')][string]$CompanionExtensionId = 'ecmebohahpppjkdmbelpjhgjajogncjk'
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or $env:RUNNER_ARCH -cne 'ARM64' -or !$env:RUNNER_TEMP) {
  throw 'Disposable hosted Windows ARM64 required.'
}
. (Join-Path $PSScriptRoot 'chrome-qa-process.ps1')
. (Join-Path $PSScriptRoot 'chrome-qa-driver-output.ps1')
$node = Get-Command node.exe -CommandType Application | Select-Object -First 1 -ExpandProperty Source
Invoke-ChromeQaDriver -Node $node -Driver (Join-Path $PSScriptRoot 'installed-chrome-reader.mjs') `
  -InstalledRoot $InstalledRoot -SourceRevision $SourceRevision -ArchiveSha256 $ArchiveSha256 `
  -CompanionRevision $CompanionRevision -CompanionArchiveSha256 $CompanionArchiveSha256 `
  -CompanionExtensionId $CompanionExtensionId | ConvertTo-Json -Compress -Depth 6
