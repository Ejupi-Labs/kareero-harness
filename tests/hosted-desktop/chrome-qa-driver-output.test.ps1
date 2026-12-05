$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'Run this process and path regression on Windows.' }
. (Join-Path $PSScriptRoot 'chrome-qa-process.ps1')
. (Join-Path $PSScriptRoot 'chrome-qa-driver-output.ps1')
. (Join-Path $PSScriptRoot 'chrome-qa-path.ps1')

function Assert-QA([bool]$Condition, [string]$Message) {
  if (!$Condition) { throw $Message }
}

function Assert-Rejected([scriptblock]$Action, [string]$ErrorMessage) {
  $failure = $null
  try { & $Action | Out-Null } catch { $failure = $_.Exception.Message }
  Assert-QA ($failure -ceq $ErrorMessage) 'Unexpected result for an invalid QA input.'
}

$node = Get-Command node.exe -CommandType Application | Select-Object -First 1 -ExpandProperty Source
$root = [IO.Directory]::CreateTempSubdirectory('kareero synthetic driver ').FullName
$driver = Join-Path $root 'installed-chrome-reader.mjs'
$pins = @{
  SourceRevision = 'a' * 40
  ArchiveSha256 = 'b' * 64
  CompanionRevision = 'c' * 40
  CompanionArchiveSha256 = 'd' * 64
  CompanionExtensionId = 'e' * 32
}
$directories = [Collections.Generic.List[string]]::new()
$files = [Collections.Generic.List[string]]::new()
$environment = [ordered]@{
  PATH = $env:PATH
  GITHUB_ACTIONS = $env:GITHUB_ACTIONS
  RUNNER_ENVIRONMENT = $env:RUNNER_ENVIRONMENT
  RUNNER_OS = $env:RUNNER_OS
  RUNNER_ARCH = $env:RUNNER_ARCH
  RUNNER_TEMP = $env:RUNNER_TEMP
}
$files.Add($driver)
@'
import { writeSync } from 'node:fs';
import { basename, dirname } from 'node:path';
const [mode, sourceRevision, archiveSha256, companionRevision, companionArchiveSha256, companionExtensionId, invocationId] = process.argv.slice(2);
const binding = {sourceRevision, archiveSha256, companionRevision, companionArchiveSha256, companionExtensionId, invocationId};
const keys = ['pairing','attachment','foreground','deniedAccess','originPermission','firstRead','secondRead','coldReadback','cleanup'];
const checks = Object.fromEntries(keys.map(key => [key, 'NOT_RUN']));
const send = record => writeSync(process.stdout.fd, JSON.stringify(record) + '\n');
const checkpoint = (check, status, scope = binding) =>
  send({schema:'installed-chrome-reader-checkpoint-v1', check, status, binding:scope});
const final = evidence =>
  send({schema:'installed-chrome-reader-v1', sourceRevision, archiveSha256, checks:evidence, binding});
const fail = () => { checks.pairing = 'PASS'; checks.firstRead = 'FAIL'; checks.cleanup = 'PASS'; };
if (mode === 'final') { fail(); final(checks); }
if (mode === 'before-cleanup') {
  checkpoint('pairing','PASS');
  checkpoint('firstRead','FAIL');
  checkpoint('firstRead','INCOMPLETE');
}
if (mode === 'invalid-evidence') {
  for (const key of Object.keys(binding)) {
    checkpoint('firstRead','FAIL',{...binding,[key]:'foreign'});
  }
  checkpoint('extraCheck','FAIL');
  checkpoint('pairing','OTHER');
  final({});
  writeSync(process.stdout.fd, JSON.stringify({schema:'installed-chrome-reader-checkpoint-v1',check:'pairing',status:'PASS',binding}));
}
if (mode === 'empty-map') final({});
if (mode === 'unknown-status') final({...checks,pairing:'OTHER'});
if (mode === 'two-nodes') {
  const first = basename(dirname(process.execPath)) === 'first-node';
  final(Object.fromEntries(keys.map(key => [key, first ? 'PASS' : 'FAIL'])));
}
if (['final','before-cleanup','invalid-evidence'].includes(mode)) setTimeout(() => {}, 60_000);
'@ | Set-Content -LiteralPath $driver -Encoding utf8NoBOM

try {
  foreach ($case in @('final', 'before-cleanup')) {
    $result = Invoke-ChromeQaDriver -Node $node -Driver $driver -InstalledRoot $case @pins -TimeoutMilliseconds 1800
    Assert-QA ($result.reason -ceq 'driver_timeout' -and $result.checks.pairing -ceq 'PASS' -and
      $result.checks.firstRead -ceq 'FAIL' -and $result.checks.cleanup -ceq 'INCOMPLETE' -and
      @($result.checks.Values | Where-Object { $_ -ceq 'NOT_RUN' }).Count -eq 6 -and
      (Get-ChromeQaOutcome $result 'PASS' 'PASS') -ceq 'FAIL') 'An observed failure was lost on deadline.'
    Write-Output "PASS $case preserves observed checkpoints and FAIL"
  }
  $result = Invoke-ChromeQaDriver -Node $node -Driver $driver -InstalledRoot 'invalid-evidence' @pins -TimeoutMilliseconds 1800
  Assert-QA ($result.reason -ceq 'driver_timeout' -and $result.checks.cleanup -ceq 'INCOMPLETE' -and
    @($result.checks.Values | Where-Object { $_ -ceq 'NOT_RUN' }).Count -eq 8 -and
    (Get-ChromeQaOutcome $result 'PASS' 'PASS') -ceq 'INCOMPLETE') 'Invalid or foreign evidence changed a checkpoint.'
  Write-Output 'PASS no usable evidence leaves every measurement NOT_RUN'

  $binding = @{
    sourceRevision = $pins.SourceRevision
    archiveSha256 = $pins.ArchiveSha256
    companionRevision = $pins.CompanionRevision
    companionArchiveSha256 = $pins.CompanionArchiveSha256
    companionExtensionId = $pins.CompanionExtensionId
    invocationId = [guid]::NewGuid().ToString()
  }
  $cleanupObservation = @{schema = 'installed-chrome-reader-checkpoint-v1'; binding = $binding; check = 'cleanup'; status = 'FAIL'}
  $result = Read-ChromeQaDriverOutput (($cleanupObservation | ConvertTo-Json -Compress) + "`n") $binding $true
  Assert-QA ((Get-ChromeQaOutcome $result 'PASS' 'PASS') -ceq 'FAIL') 'An observed cleanup failure must also take precedence.'
  Write-Output 'PASS an explicit cleanup failure also survives the watchdog'

  foreach ($case in @('empty-map', 'unknown-status')) {
    Assert-Rejected { Invoke-ChromeQaDriver -Node $node -Driver $driver -InstalledRoot $case @pins -TimeoutMilliseconds 5000 } `
      'Chrome driver did not produce a valid final receipt.'
  }
  $invalidChecks = New-ChromeQaChecks
  $invalidChecks.pairing = 'OTHER'
  $wrongKey = New-ChromeQaChecks
  $wrongKey.Remove('pairing')
  $wrongKey['Pairing'] = 'PASS'
  foreach ($map in @(@{}, @{pairing = 'OTHER'}, $invalidChecks, $wrongKey)) {
    Assert-Rejected { Get-ChromeQaOutcome @{checks = $map} 'PASS' 'PASS' } 'Chrome receipt has invalid checkpoints.'
  }
  Write-Output 'PASS malformed checkpoint maps cannot produce an outcome'

  foreach ($name in @('installed-chrome-reader.ps1', 'chrome-qa-process.ps1', 'chrome-qa-driver-output.ps1')) {
    $copy = Join-Path $root $name
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot $name) -Destination $copy
    $files.Add($copy)
  }
  $nodeDirectories = foreach ($name in @('first-node', 'second-node')) {
    $directory = [IO.Directory]::CreateDirectory((Join-Path $root $name)).FullName
    $directories.Add($directory)
    $launcher = Join-Path $directory 'node.exe'
    New-Item -ItemType HardLink -Path $launcher -Target $node | Out-Null
    $files.Add($launcher)
    $directory
  }
  $env:PATH = (@($nodeDirectories) + $environment.PATH) -join [IO.Path]::PathSeparator
  $env:GITHUB_ACTIONS = 'true'
  $env:RUNNER_ENVIRONMENT = 'github-hosted'
  $env:RUNNER_OS = 'Windows'
  $env:RUNNER_ARCH = 'ARM64'
  $env:RUNNER_TEMP = $root
  $candidates = @(Get-Command node.exe -CommandType Application -All)
  Assert-QA ($candidates.Count -ge 2 -and $candidates[1].Source -ieq (Join-Path $nodeDirectories[1] 'node.exe')) 'The harness requires two visible Node executables.'
  $publicOutput = @(& (Join-Path $root 'installed-chrome-reader.ps1') -InstalledRoot 'two-nodes' @pins)
  $passedBrowser = $publicOutput | ConvertFrom-Json -AsHashtable
  Assert-QA ($publicOutput.Count -eq 1 -and !$passedBrowser.Contains('binding') -and
    (Get-ChromeQaOutcome $passedBrowser 'PASS' 'PASS') -ceq 'PASS') 'The wrapper must run the first Node and emit one public receipt.'
  Write-Output 'PASS actual adapter selects the first of two Node executables'

  $config = Join-Path $root 'synthetic-config.json'
  $files.Add($config)
  [IO.File]::WriteAllText($config, '{}')
  $previous = $env:KAREERO_QA_CHROME_CONFIG
  $lock = [IO.File]::Open($config, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::None)
  try {
    $cleanup = 'NOT_RUN'
    $retained = Invoke-ChromeQaDriverConfig $config {
      Assert-QA ($env:KAREERO_QA_CHROME_CONFIG -ceq $config) 'The scoped config was not visible.'
      $passedBrowser
    } ([ref]$cleanup)
    Assert-QA ($cleanup -ceq 'INCOMPLETE' -and $retained.checks.firstRead -ceq 'PASS' -and
      (Get-ChromeQaOutcome $retained 'PASS' $cleanup) -ceq 'INCOMPLETE' -and
      $env:KAREERO_QA_CHROME_CONFIG -ceq $previous) 'Config cleanup failure must preserve the receipt and restore the environment.'
  } finally { $lock.Dispose() }
  Write-Output 'PASS locked configuration leaves cleanup incomplete and retains the receipt'

  $inputRoot = [IO.Directory]::CreateDirectory((Join-Path $root 'inputs')).FullName
  $directories.Add($inputRoot)
  $nested = [IO.Directory]::CreateDirectory((Join-Path $inputRoot 'nested')).FullName
  $directories.Add($nested)
  $issuer = Join-Path $inputRoot 'fixture-issuer.pem'
  $files.Add($issuer)
  [IO.File]::WriteAllText($issuer, 'synthetic path probe')
  Assert-QA ((Get-ChromeQaIssuerFile $root $inputRoot).FullName -ieq $issuer) 'The ordinary direct-child fixture must resolve.'
  Assert-Rejected { Get-ChromeQaInputDirectory $root $nested } 'Fixture trust inputs must be a direct child of runner temporary storage.'
  $junction = Join-Path $root 'redirected-input'
  New-Item -ItemType Junction -Path $junction -Target $inputRoot | Out-Null
  $directories.Add($junction)
  Assert-Rejected { Get-ChromeQaIssuerFile $root $junction } 'Fixture trust inputs require ordinary directories.'
  Assert-Rejected { Get-ChromeQaInputDirectory $junction (Join-Path $junction 'nested') } 'Fixture trust inputs require ordinary directories.'
  Write-Output 'PASS direct-child confinement rejects nested input and runner or input junctions'
} finally {
  foreach ($name in $environment.Keys) { [Environment]::SetEnvironmentVariable($name, $environment[$name], 'Process') }
  foreach ($file in $files) { [IO.File]::Delete($file) }
  $directories.Reverse()
  foreach ($directory in $directories) { [IO.Directory]::Delete($directory) }
  [IO.Directory]::Delete($root)
}
