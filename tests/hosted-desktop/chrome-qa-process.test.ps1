$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'chrome-qa-process.ps1')

function Assert-QA([bool]$Condition, [string]$Message) {
  if (!$Condition) { throw $Message }
}

$shell = Join-Path $PSHOME $(if ($IsWindows) { 'pwsh.exe' } else { 'pwsh' })
$root = [IO.Directory]::CreateTempSubdirectory('kareero synthetic replay ').FullName
$script = Join-Path $root 'simulated process.ps1'
$state = Join-Path $root 'synthetic-state'
$witness = Join-Path $root 'remove-observed'
@'
param([string]$Root, [string]$Mode, [string]$Operation)
$ErrorActionPreference = 'Stop'
$state = Join-Path $Root 'synthetic-state'
$witness = Join-Path $Root 'remove-observed'
if ($Mode -eq 'Json') {
  [Console]::Error.WriteLine('synthetic stderr is private to the child')
  [Console]::WriteLine('{"simulated":true}')
  exit 0
}
if ($Mode -eq 'Failure') { exit 7 }
if ($Mode -eq 'Wait') { Start-Sleep -Seconds 60; exit 0 }
if ($Operation -eq 'Add') {
  [IO.File]::WriteAllText($state, [string]$PID)
  if ($Mode -eq 'Hang') { Start-Sleep -Seconds 60 }
} else {
  if ($Mode -eq 'Unreadable') { exit 8 }
  $addPid = [int][IO.File]::ReadAllText($state)
  if (Get-Process -Id $addPid -ErrorAction SilentlyContinue) { exit 9 }
  [IO.File]::Delete($state)
  if ([IO.File]::Exists($state)) { exit 10 }
  [IO.File]::WriteAllText($witness, 'exit observed before absence')
}
'@ | Set-Content -LiteralPath $script -Encoding utf8NoBOM
$command = @('-NoLogo', '-NoProfile', '-File', $script, '-Root', $root, '-Mode')
try {
  $output = @(Invoke-ChromeQaProcess -File $shell -Arguments ($command + 'Json') -Phase 'simulation' -TimeoutMilliseconds 10000)
  Assert-QA ($output.Count -eq 1 -and ($output[0] | ConvertFrom-Json).simulated) 'Only the child JSON belongs on the success stream.'
  $observed = @(Invoke-ChromeQaProcess -File $shell -Arguments ($command + 'Json') -Phase 'simulation' -TimeoutMilliseconds 10000 6>&1)
  $markers = @($observed | Where-Object { $_ -is [Management.Automation.InformationRecord] })
  Assert-QA (($markers -join '|') -ceq '[chrome-qa] simulation start|[chrome-qa] simulation started|[chrome-qa] simulation complete') 'Unexpected information stream.'
  Write-Output 'PASS JSON stream and fixed markers'

  $failure = $null
  try { Invoke-ChromeQaProcess -File $shell -Arguments ($command + 'Failure') -Phase 'simulation' -TimeoutMilliseconds 10000 }
  catch { $failure = $_.Exception.Message }
  Assert-QA ($failure -ceq 'Owned QA process returned a failure.') 'A failed child must remain a failure.'
  Write-Output 'PASS nonzero child is not a timeout'

  $cleanup = 'NOT_RUN'
  $timeout = $null
  $timer = [Diagnostics.Stopwatch]::StartNew()
  try {
    Invoke-ChromeQaIssuerScope -File $shell -Arguments ($command + @('Hang', '-Operation')) `
      -IssuerCleanupStatus ([ref]$cleanup) -AddTimeoutMilliseconds 3500 -OnTrusted { throw 'Driver must not run.' }
  } catch [TimeoutException] { $timeout = $_.Exception.Message }
  Assert-QA ($timeout -ceq 'fixture_trust_add_timeout' -and $timer.Elapsed.TotalSeconds -lt 20) 'The simulated consent wait must end within its budget.'
  Assert-QA ($cleanup -ceq 'PASS' -and !(Test-Path -LiteralPath $state) -and
    (Get-Content -Raw -LiteralPath $witness) -ceq 'exit observed before absence') 'Cleanup must observe the add child exit before removing the issuer.'
  Write-Output 'PASS timed-out add, observed exit, then verified removal'

  $cleanup = 'NOT_RUN'
  $fixtureOwned = $false
  $callback = Invoke-ChromeQaIssuerScope -File $shell -Arguments ($command + @('Unreadable', '-Operation')) `
    -IssuerCleanupStatus ([ref]$cleanup) -OnTrusted {
      $owned = [ref]$fixtureOwned
      $owned.Value = $true
      'synthetic driver result'
    }
  Assert-QA ($fixtureOwned -and $callback -ceq 'synthetic driver result' -and $cleanup -ceq 'INCOMPLETE') 'An unavailable final readback must preserve the driver result and leave cleanup unconfirmed.'
  Write-Output 'PASS unreadable cleanup stays incomplete and keeps driver result'

  & {
    function Invoke-ChromeQaProcess($File, $Arguments, $Phase, $TimeoutMilliseconds, [ref]$ProcessExited) {
      if ($Phase -ceq 'fixture_trust_add') {
        $ProcessExited.Value = $false
        throw [TimeoutException]::new('fixture_trust_add_timeout')
      }
      Assert-QA ($Phase -ceq 'fixture_trust_remove') 'An unconfirmed exit still requires a removal attempt.'
    }
    $cleanup = 'NOT_RUN'
    $timeout = $null
    try {
      Invoke-ChromeQaIssuerScope -File 'simulated' -Arguments @('issuer') -IssuerCleanupStatus ([ref]$cleanup) `
        -OnTrusted { throw 'Driver must not run.' }
    } catch [TimeoutException] { $timeout = $_.Exception.Message }
    Assert-QA ($timeout -ceq 'fixture_trust_add_timeout' -and $cleanup -ceq 'INCOMPLETE') 'A removal readback cannot establish cleanup while the add worker may still write.'
  }
  Write-Output 'PASS unconfirmed add exit overrides successful removal readback'

  Remove-Item -LiteralPath $witness
  $cleanup = 'NOT_RUN'
  $timeout = $null
  try {
    Invoke-ChromeQaIssuerScope -File $shell -Arguments ($command + @('Normal', '-Operation')) `
      -IssuerCleanupStatus ([ref]$cleanup) -OnTrusted {
        Invoke-ChromeQaProcess -File $shell -Arguments ($command + 'Wait') -Phase 'driver' -TimeoutMilliseconds 3500
      }
  } catch [TimeoutException] { $timeout = $_.Exception.Message }
  Assert-QA ($timeout -ceq 'driver_timeout' -and $cleanup -ceq 'PASS' -and
    !(Test-Path -LiteralPath $state) -and (Test-Path -LiteralPath $witness)) 'The isolated driver must time out and allow issuer cleanup.'
  Write-Output 'PASS driver watchdog still allows issuer cleanup'

  $startup = New-ChromeQaTimeoutReceipt ('a' * 40) ('b' * 64) 'setup_timeout'
  $driver = New-ChromeQaTimeoutReceipt ('a' * 40) ('b' * 64) 'driver_timeout'
  Assert-QA ($startup.checks.Count -eq 9 -and @($startup.checks.Values | Where-Object { $_ -cne 'NOT_RUN' }).Count -eq 0) 'No browser checks ran before a Setup timeout.'
  Assert-QA ($driver.checks.cleanup -ceq 'INCOMPLETE' -and
    @($driver.checks.Values | Where-Object { $_ -ceq 'NOT_RUN' }).Count -eq 8 -and !$driver.ContainsKey('companion')) 'A lost driver receipt cannot confirm checks or identity.'
  Write-Output 'PASS early and driver timeout receipt states'
} finally {
  foreach ($file in @($script, $state, $witness)) {
    if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file }
  }
  [IO.Directory]::Delete($root)
}
