[CmdletBinding()]
param(
  [Parameter(Mandatory)]
  [ValidateSet('archive-installed-worker', 'archive-installed-worker-before-window',
               'archive-installed-worker-quiet-bootstrap', 'archive-installed-worker-limited-readback',
               'archive-installed-worker-manual-console')]
  [string]$Operation
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$evidence = Join-Path $env:RUNNER_TEMP 'kareero-document-qualification'
$setupReceipt = Join-Path $evidence 'archive-qualification.json'
$archive = Get-Content -Raw -LiteralPath $setupReceipt | ConvertFrom-Json -AsHashtable
if ($archive.archiveIntegrity -cne 'PASS' -or $archive.defaultInstallation -cne 'PASS' -or
    $archive.sourceRevision -cne $env:PACKAGE_REVISION -or $archive.archiveSha256 -cne $env:ARCHIVE_SHA256) {
  throw 'Expected a verified installation of the pinned archive.'
}
$root = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Programs/Kareero'
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$raw = Join-Path $evidence 'worker-local.json'
$arguments = @('--installed-root', $root, '--source-revision', $env:PACKAGE_REVISION,
               '--disposable-sid', $sid, '--evidence', $raw)
$afterWindow = $Operation -ceq 'archive-installed-worker'
$observations = @('desktopAbsentAfterSetup', 'configuredLogonTrigger', 'explicitStartBeforeFirstWindow',
                  'stoppedAndDrained', 'removedOwnedTask', 'zeroCampaignsAndExecutions')
$scope = 'installed_worker_before_first_window'
if ($afterWindow) {
  $firstRun = Join-Path $evidence 'documents/installed-documents.json'
  $documents = Get-Content -Raw -LiteralPath $firstRun | ConvertFrom-Json -AsHashtable
  if ($archive.documentImport -cne 'PASS' -or $archive.stage -cne 'complete' -or
      $documents.outcome -cne 'PASS' -or $documents.sourceRevision -cne $env:PACKAGE_REVISION -or
      $documents.desktopSha256 -cne $archive.desktopSha256 -or $documents.cliSha256 -cne $archive.cliSha256 -or
      $documents.launcherSha256 -cne $archive.setupSha256) {
    throw 'The worker requires a successful first run of this installation.'
  }
  $arguments += @('--first-run-receipt', $firstRun)
  $scope = 'installed_worker_after_window_close'
  $observations[0] = 'desktopClosed'
  $observations[2] = 'explicitStartWithWindowClosed'
} else {
  if ($archive.stage -cne 'setup_complete' -or $archive.documentImport -cne 'NOT_RUN') {
    throw 'The worker requires default Setup before the first desktop window.'
  }
  $arguments += @('--setup-receipt', $setupReceipt, '--archive-sha256', $env:ARCHIVE_SHA256)
}

switch -CaseSensitive ($Operation) {
  'archive-installed-worker-quiet-bootstrap' { $arguments += '--quiet-bootstrap' }
  'archive-installed-worker-limited-readback' {
    $scope = 'installed_worker_limited_readback'
    $observations = @('desktopAbsentAfterSetup', 'configuredLogonTrigger', 'sameUserLimitedReadback',
                      'removedOwnedTask', 'zeroCampaignsAndExecutions')
    $arguments += '--limited-readback'
  }
  'archive-installed-worker-manual-console' {
    $scope = 'installed_worker_manual_console'
    $observations = @('desktopAbsentAfterSetup', 'manualWorkerTwoIntervalsAndNormalExit', 'zeroCampaignsAndExecutions')
    $arguments += '--manual-console'
  }
}

& python -B (Join-Path $PSScriptRoot 'run_installed_worker.py') @arguments *> (Join-Path $evidence 'worker-local.log')
$exit = $LASTEXITCODE
$checks = [ordered]@{}
foreach ($name in $observations) { $checks[$name] = 'NOT_RUN' }
$receipt = [ordered]@{
  schema = 'windows-arm64-installed-worker-replay-v1'
  qualification = $scope
  operation = $Operation
  sourceRevision = $env:PACKAGE_REVISION
  archiveSha256 = $env:ARCHIVE_SHA256
  outcome = 'INCOMPLETE'
  actualSignIn = 'NOT_RUN'
  controllerExitCode = $exit
  cleanup = 'NOT_RUN'
  observed = $checks
}
if (Test-Path -LiteralPath $raw -PathType Leaf) {
  try {
    $data = Get-Content -Raw -LiteralPath $raw | ConvertFrom-Json -AsHashtable
    if ($data.qualification -cne $scope -or $data.sourceRevision -cne $env:PACKAGE_REVISION -or
        $data.desktopSha256 -cne $archive.desktopSha256 -or
        (!$afterWindow -and $data.archiveSha256 -cne $env:ARCHIVE_SHA256) -or
        $data.actualSignIn -cne 'NOT_RUN' -or $data.observed -isnot [System.Collections.IDictionary]) {
      throw 'Unbound worker receipt.'
    }
    foreach ($name in $observations) {
      if ($data.observed[$name] -ceq 'PASS') { $checks[$name] = 'PASS' }
    }
    if ($data.cleanup -cin @('PASS', 'INCOMPLETE', 'NOT_RUN')) { $receipt.cleanup = $data.cleanup }
    if ($data.ContainsKey('diagnostics')) {
      $detail = & python -B (Join-Path $PSScriptRoot 'worker_registration_diagnostics.py') $raw
      if ($LASTEXITCODE -ne 0) { throw 'Invalid worker diagnostic projection.' }
      $receipt.diagnostics = $detail | ConvertFrom-Json -AsHashtable
    }
    if ($exit -eq 0 -and $data.outcome -ceq 'PASS' -and $receipt.cleanup -ceq 'PASS' -and
        @($checks.Values | Where-Object { $_ -cne 'PASS' }).Count -eq 0) {
      $receipt.outcome = 'PASS'
    }
  } catch { $receipt.outcome = 'INCOMPLETE' }
}
$json = $receipt | ConvertTo-Json -Compress -Depth 7
$json | Set-Content -LiteralPath (Join-Path $evidence 'installed-worker.json') -Encoding utf8NoBOM
$json
if ($receipt.outcome -cne 'PASS') { throw 'Installed worker qualification was incomplete.' }
