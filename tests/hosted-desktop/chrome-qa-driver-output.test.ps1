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
const receipt = evidence => ({schema:'installed-chrome-reader-v1', sourceRevision, archiveSha256, checks:evidence, binding});
const final = (evidence, measurements) => send({...receipt(evidence), ...measurements});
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
  checkpoint('firstRead','FAIL',{...binding, Count:Object.keys(binding).length, Keys:Object.keys(binding)});
  checkpoint('extraCheck','FAIL');
  checkpoint('pairing','OTHER');
  final({});
  writeSync(process.stdout.fd, JSON.stringify({schema:'installed-chrome-reader-checkpoint-v1',check:'pairing',status:'PASS',binding}));
}
if (mode === 'empty-map') final({});
if (mode === 'unknown-status') final({...checks,pairing:'OTHER'});
if (mode === 'shadow-map') final({...checks, Count:keys.length, Keys:keys, Values:['PASS']});
if (mode === 'duplicate-check') {
  const raw = JSON.stringify(receipt(checks)).replace('"pairing":"NOT_RUN"', '"pairing":"FAIL","pairing":"PASS"');
  writeSync(process.stdout.fd, raw + '\n');
}
if (mode === 'nonzero-exit') {
  checkpoint('pairing','PASS');
  process.exitCode = 17;
}
if (mode === 'pairing-only' || mode === 'host-channel-only') {
  checks.pairing = 'PASS';
  checks.cleanup = 'PASS';
  if (mode === 'host-channel-only') {
    for (const key of ['foreground','attachment','deniedAccess']) checks[key] = 'PASS';
  }
  final(checks, {
    browser: {version:'Chrome/151.0.7922.47', architecture:'x64'},
    companion: {revision:companionRevision, archiveSha256:companionArchiveSha256, archiveVersion:'0.1.0',
      loadedVersion:'0.1.0', loadedExtensionId:companionExtensionId},
  });
}
if (mode === 'measured-exit' || mode === 'measured-stall') {
  for (const key of keys) checks[key] = 'PASS';
  final(checks, {
    browser: {version:'Chrome/151.0.7922.47', architecture:'x64', extra:'synthetic unused field'},
    companion: {revision:companionRevision, archiveSha256:companionArchiveSha256, archiveVersion:'0.1.0',
      loadedVersion:'0.1.0', loadedExtensionId:companionExtensionId, extra:'synthetic unused field'},
    foregroundTab: {inventory:'pages_failed', selection:'existing', identity:'matched', visibility:'visible',
      focus:'focused', targetId:'synthetic unused field'},
    fixtureSha256: {'QA-101':'f'.repeat(64), 'QA-102':'1'.repeat(64), 'QA-999':'9'.repeat(64)},
    unrelated: 'synthetic unused field',
  });
}
if (mode === 'invalid-tab-measurement') {
  final(checks, {foregroundTab:{inventory:'pages_ok',selection:'existing',identity:'matched',
    visibility:'visible',focus:'unexpected evidence'}});
}
if (mode === 'two-nodes') {
  const first = basename(dirname(process.execPath)) === 'first-node';
  final(Object.fromEntries(keys.map(key => [key, first ? 'PASS' : 'FAIL'])));
}
if (['final','before-cleanup','invalid-evidence','measured-stall'].includes(mode)) setTimeout(() => {}, 60_000);
'@ | Set-Content -LiteralPath $driver -Encoding utf8NoBOM

try {
  foreach ($case in @('final', 'before-cleanup')) {
    $result = Invoke-ChromeQaDriver -Node $node -Driver $driver -InstalledRoot $case @pins -TimeoutMilliseconds 1800
    Assert-QA ($result.reason -ceq 'driver_timeout' -and $result.checks.pairing -ceq 'PASS' -and
      $result.checks.firstRead -ceq 'FAIL' -and $result.checks.cleanup -ceq 'INCOMPLETE' -and
      @($result.checks.Values | Where-Object { $_ -ceq 'NOT_RUN' }).Count -eq 6 -and
      (Get-ChromeQaOutcome $result 'PASS' 'PASS') -ceq 'FAIL') 'An observed failure was lost on deadline.'
    foreach ($name in @('companion', 'browser', 'fixtureSha256')) {
      Assert-QA (!$result.Contains($name)) 'A deadline must leave missing measurements absent.'
    }
    Write-Output "PASS $case preserves observed checkpoints and FAIL"
  }
  $result = Invoke-ChromeQaDriver -Node $node -Driver $driver -InstalledRoot 'invalid-evidence' @pins -TimeoutMilliseconds 1800
  Assert-QA ($result.reason -ceq 'driver_timeout' -and $result.checks.cleanup -ceq 'INCOMPLETE' -and
    @($result.checks.Values | Where-Object { $_ -ceq 'NOT_RUN' }).Count -eq 8 -and
    (Get-ChromeQaOutcome $result 'PASS' 'PASS') -ceq 'INCOMPLETE') 'Invalid or foreign evidence changed a checkpoint.'
  Write-Output 'PASS no usable evidence leaves every measurement NOT_RUN'

  $result = Invoke-ChromeQaDriver -Node $node -Driver $driver -InstalledRoot 'nonzero-exit' @pins -TimeoutMilliseconds 5000
  $result = ConvertFrom-ChromeQaJson ($result | ConvertTo-Json -Compress -Depth 6)
  Assert-QA ($result['driverExitCode'] -eq 17 -and $result['reason'] -ceq 'driver_process_failed' -and
    $result['checks']['pairing'] -ceq 'PASS' -and $result['checks']['cleanup'] -ceq 'INCOMPLETE' -and
    @($result['checks'].get_Values() | Where-Object { $_ -ceq 'NOT_RUN' }).Length -eq 7 -and
    (Get-ChromeQaOutcome $result 'PASS' 'PASS') -ceq 'FAIL') 'A process fault must preserve measured checkpoints and fail the replay.'
  foreach ($name in @('companion', 'browser', 'fixtureSha256')) {
    Assert-QA (!$result.Contains($name)) 'Measurements without a final receipt must stay absent.'
  }
  Write-Output 'PASS exit 17 preserves the checkpoint and fails the replay'

  $invalidTab = Invoke-ChromeQaDriver -Node $node -Driver $driver -InstalledRoot 'invalid-tab-measurement' @pins -TimeoutMilliseconds 5000
  Assert-QA (!$invalidTab.Contains('foregroundTab')) 'An invalid foreground measurement must be withheld.'
  Write-Output 'PASS invalid foreground measurement withheld'
  $normal = Invoke-ChromeQaDriver -Node $node -Driver $driver -InstalledRoot 'measured-exit' @pins -TimeoutMilliseconds 5000
  $stalled = Invoke-ChromeQaDriver -Node $node -Driver $driver -InstalledRoot 'measured-stall' @pins -TimeoutMilliseconds 1800
  $expectedMeasurements = @{
    browser = @{version = 'Chrome/151.0.7922.47'; architecture = 'x64'}
    companion = @{revision = $pins.CompanionRevision; archiveSha256 = $pins.CompanionArchiveSha256;
                  archiveVersion = '0.1.0'; loadedVersion = '0.1.0'; loadedExtensionId = $pins.CompanionExtensionId}
    foregroundTab = @{inventory = 'pages_failed'; selection = 'existing'; identity = 'matched';
                      visibility = 'visible'; focus = 'focused'}
    fixtureSha256 = @{'QA-101' = 'f' * 64; 'QA-102' = '1' * 64}
  }
  foreach ($candidate in @($normal, $stalled)) {
    Assert-QA ($candidate['checks']['firstRead'] -ceq 'PASS' -and !$candidate.Contains('unrelated')) 'The emitted receipt must contain only approved evidence.'
    foreach ($group in $expectedMeasurements.GetEnumerator()) {
      $actual = $candidate[$group.Key]
      Assert-QA ($null -ne $actual -and $actual.get_Count() -eq $group.Value.get_Count()) 'Measurement fields were lost or expanded.'
      foreach ($field in $group.Value.GetEnumerator()) {
        Assert-QA ($actual[$field.Key] -ceq $field.Value) 'A measured value changed when constructing the public receipt.'
      }
    }
  }
  Assert-QA ($normal['checks']['cleanup'] -ceq 'PASS' -and $stalled['checks']['cleanup'] -ceq 'INCOMPLETE' -and
    $stalled['reason'] -ceq 'driver_timeout' -and
    (Get-ChromeQaOutcome $normal 'PASS' 'PASS') -ceq 'PASS' -and
    (Get-ChromeQaOutcome $stalled 'PASS' 'PASS') -ceq 'INCOMPLETE') 'A timeout must leave the cleanup unconfirmed and make the overall result incomplete.'
  Write-Output 'PASS final receipt measurements match with and without a stall'

  $paired = Invoke-ChromeQaDriver -Node $node -Driver $driver -InstalledRoot 'pairing-only' @pins -TimeoutMilliseconds 5000
  Assert-QA ((Get-ChromeQaOutcome $paired 'NOT_RUN' 'PASS' -PairingOnly) -ceq 'PASS' -and
    @($paired['checks'].get_Values() | Where-Object { $_ -ceq 'NOT_RUN' }).Length -eq 7 -and
    (Get-ChromeQaOutcome $paired 'PASS' 'PASS') -ceq 'INCOMPLETE') 'Pairing can pass only within its narrower qualification.'
  Assert-QA ((Get-ChromeQaOutcome $paired 'NOT_RUN' 'INCOMPLETE' -PairingOnly) -ceq 'INCOMPLETE' -and
    (Get-ChromeQaOutcome $paired 'PASS' 'PASS' -PairingOnly) -ceq 'FAIL') 'Pairing qualification requires cleanup and no TLS operation.'
  $paired['checks']['attachment'] = 'PASS'
  Assert-QA ((Get-ChromeQaOutcome $paired 'NOT_RUN' 'PASS' -PairingOnly) -ceq 'FAIL') 'Pairing must not claim native attachment.'
  $paired['checks']['attachment'] = 'NOT_RUN'
  [void]$paired.Remove('companion')
  Assert-QA ((Get-ChromeQaOutcome $paired 'NOT_RUN' 'PASS' -PairingOnly) -ceq 'INCOMPLETE') 'Pairing requires a measured Companion identity.'
  Write-Output 'PASS pairing verdict requires live identity and cleanup and leaves seven reader checks unmeasured'

  $hostChannel = Invoke-ChromeQaDriver -Node $node -Driver $driver -InstalledRoot 'host-channel-only' @pins -TimeoutMilliseconds 5000
  Assert-QA ((Get-ChromeQaOutcome $hostChannel 'NOT_RUN' 'PASS' -HostChannelOnly) -ceq 'PASS' -and
    @($hostChannel['checks'].get_Values() | Where-Object { $_ -ceq 'NOT_RUN' }).Length -eq 4 -and
    (Get-ChromeQaOutcome $hostChannel 'NOT_RUN' 'PASS') -ceq 'INCOMPLETE' -and
    (Get-ChromeQaOutcome $hostChannel 'NOT_RUN' 'PASS' -PairingOnly) -ceq 'FAIL') 'Host channel success must be scoped.'
  Assert-QA ((Get-ChromeQaOutcome $hostChannel 'NOT_RUN' 'INCOMPLETE' -HostChannelOnly) -ceq 'INCOMPLETE' -and
    (Get-ChromeQaOutcome $hostChannel 'PASS' 'PASS' -HostChannelOnly) -ceq 'FAIL') 'Host channel requires cleanup and no TLS operation.'
  $hostChannel['checks']['deniedAccess'] = 'INCOMPLETE'
  Assert-QA ((Get-ChromeQaOutcome $hostChannel 'NOT_RUN' 'PASS' -HostChannelOnly) -ceq 'INCOMPLETE') 'An offer alone cannot pass.'
  $hostChannel['checks']['deniedAccess'] = 'PASS'
  $hostChannel['checks']['originPermission'] = 'PASS'
  Assert-QA ((Get-ChromeQaOutcome $hostChannel 'NOT_RUN' 'PASS' -HostChannelOnly) -ceq 'FAIL') 'Host channel may not grant permission.'
  $hostChannel['checks']['originPermission'] = 'NOT_RUN'
  $hostChannel['fixtureSha256'] = $expectedMeasurements.fixtureSha256
  Assert-QA ((Get-ChromeQaOutcome $hostChannel 'NOT_RUN' 'PASS' -HostChannelOnly) -ceq 'FAIL') 'Host channel may not project publication evidence.'
  Write-Output 'PASS host channel verdict requires bound Stop and leaves the four site checks unmeasured'

  $archiveHelper = Join-Path $PSScriptRoot 'run-installed-chrome-from-archive.ps1'
  $tokens = $null
  $parseErrors = $null
  $archiveParameters = [Management.Automation.Language.Parser]::ParseFile($archiveHelper,[ref]$tokens,[ref]$parseErrors)
  Assert-QA (!$parseErrors.Count) 'The archive helper must parse.'
  $attributes = $archiveParameters.ParamBlock.Attributes.Extent.Text -join [Environment]::NewLine
  $bindingProbe = [scriptblock]::Create($attributes + [Environment]::NewLine +
    $archiveParameters.ParamBlock.Extent.Text + [Environment]::NewLine + '$PSCmdlet.ParameterSetName')
  $archiveArgs = @{PackageDirectory = 'synthetic'; InputRoot = 'synthetic'; SourceRevision = $pins.SourceRevision}
  Assert-QA ((& $bindingProbe @archiveArgs) -ceq 'Reader' -and
    (& $bindingProbe @archiveArgs -PairingOnly) -ceq 'Pairing' -and
    (& $bindingProbe @archiveArgs -HostChannelOnly) -ceq 'HostChannel') 'The archive helper must retain the default reader and two explicit modes.'
  $mixedModesRejected = $false
  try { & $bindingProbe @archiveArgs -PairingOnly -HostChannelOnly | Out-Null }
  catch [Management.Automation.ParameterBindingException] { $mixedModesRejected = $true }
  Assert-QA $mixedModesRejected 'The archive helper must reject mixed scoped modes.'
  Write-Output 'PASS archive helper parameter binding preserves the default and rejects mixed modes'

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

  $attachment = @{seed='matched'; reference='matched'; review='matched'; grant='matched';
                  listener='checking'; popup='not_run'; response='not_run'}
  $foreignScope = $binding.Clone(); $foreignScope.invocationId = [guid]::NewGuid().ToString()
  $foreignAttachment = $attachment.Clone(); $foreignAttachment.listener = 'ready'
  $badAttachment = $attachment.Clone(); $badAttachment.listener = 'private unbounded text'
  $observations = @(
    @{schema='installed-chrome-reader-attachment-v1'; binding=$binding;
      attachmentProbe=($attachment + @{requestId='synthetic unused field'})},
    @{schema='installed-chrome-reader-attachment-v1'; binding=$foreignScope; attachmentProbe=$foreignAttachment},
    @{schema='installed-chrome-reader-attachment-v1'; binding=$binding; attachmentProbe=$badAttachment}
  )
  $lines = ($observations | ForEach-Object { ConvertTo-Json -InputObject $_ -Compress }) -join "`n"
  $result = Read-ChromeQaDriverOutput ($lines + "`n") $binding $true
  $actual = $result['attachmentProbe']
  Assert-QA ($result['reason'] -ceq 'driver_timeout' -and $actual.get_Count() -eq $attachment.get_Count() -and
    $actual['grant'] -ceq 'matched' -and $actual['listener'] -ceq 'checking' -and $actual['popup'] -ceq 'not_run') `
    'A watchdog stall must preserve only the typed attachment observations from the current invocation.'
  Write-Output 'PASS typed attachment progress survives the watchdog and ignores invalid or foreign records'

  foreach ($case in @('empty-map', 'unknown-status', 'shadow-map', 'duplicate-check')) {
    Assert-Rejected { Invoke-ChromeQaDriver -Node $node -Driver $driver -InstalledRoot $case @pins -TimeoutMilliseconds 5000 } `
      'Chrome driver did not produce a valid final receipt.'
  }
  Assert-Rejected { ConvertFrom-ChromeQaJson '{"schema":"test","measurements":[{"field":"one","\u0066ield":"two"}]}' } `
    'Chrome receipt has duplicate JSON properties.'
  Write-Output 'PASS duplicate decoded JSON properties are rejected before conversion'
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
