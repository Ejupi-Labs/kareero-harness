function Receive-ChromeQaProcessOutput($Process, [Text.StringBuilder]$Output, [int]$TimeoutMilliseconds) {
  $clock = [Diagnostics.Stopwatch]::StartNew()
  $limit = $TimeoutMilliseconds
  $exited = $false
  $buffer = [char[]]::new(2048)
  $reader = $Process.StandardOutput
  $read = $reader.ReadAsync($buffer, 0, $buffer.Length)
  while ($true) {
    if (!$exited -and $Process.HasExited) {
      $exited = $true
      $limit = [Math]::Min($limit, $clock.ElapsedMilliseconds + 5000)
    }
    $remaining = $limit - $clock.ElapsedMilliseconds
    if (!$read.IsCompleted) {
      if ($remaining -le 0) { return $false }
      if (!$read.Wait([int][Math]::Min(50, $remaining))) { continue }
    }
    $count = $read.GetAwaiter().GetResult()
    if ($count -eq 0) {
      return $Process.WaitForExit([int][Math]::Max(0, $limit - $clock.ElapsedMilliseconds))
    }
    $keep = [Math]::Min($count, 65536 - $Output.Length)
    [void]$Output.Append($buffer, 0, $keep)
    if ($remaining -le 0 -and $keep -eq 0) { return $false }
    $read = $reader.ReadAsync($buffer, 0, $buffer.Length)
  }
}

function Invoke-ChromeQaProcess {
  param(
    [Parameter(Mandatory)][string]$File,
    [Parameter(Mandatory)][string[]]$Arguments,
    [Parameter(Mandatory)][ValidatePattern('^[a-z_]+\z')][string]$Phase,
    [Parameter(Mandatory)][ValidateRange(1, 240000)][int]$TimeoutMilliseconds,
    [ref]$ProcessExited,
    [ref]$TimeoutOutput,
    [ref]$ProcessExitCode
  )

  $start = [Diagnostics.ProcessStartInfo]::new($File)
  $start.UseShellExecute = $false
  $start.RedirectStandardOutput = $true
  $start.RedirectStandardError = $true
  $start.CreateNoWindow = $true
  $start.WorkingDirectory = (Get-Location -PSProvider FileSystem).ProviderPath
  foreach ($argument in $Arguments) { $start.ArgumentList.Add($argument) }

  Write-Host "[chrome-qa] $Phase start"
  $process = [Diagnostics.Process]::Start($start)
  if ($ProcessExited) { $ProcessExited.Value = $false }
  $stdout = [Text.StringBuilder]::new()
  try {
    Write-Host "[chrome-qa] $Phase started"
    $stderr = $process.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
    if (!(Receive-ChromeQaProcessOutput $process $stdout $TimeoutMilliseconds)) {
      if (!$process.HasExited) {
        try { $process.Kill($true) } catch {
          # A concurrent exit can race the kill. The bounded wait establishes the child state.
        }
      }
      $exited = $process.WaitForExit(5000)
      if ($ProcessExited) { $ProcessExited.Value = $exited }
      if (!$exited) { Write-Host "[chrome-qa] $Phase exit_unconfirmed" }
      throw [TimeoutException]::new("${Phase}_timeout")
    }
    if ($ProcessExited) { $ProcessExited.Value = $true }
    $code = $process.ExitCode
    if ($ProcessExitCode) { $ProcessExitCode.Value = $code }

    try { [void]$stderr.WaitAsync([TimeSpan]::FromSeconds(5)).GetAwaiter().GetResult() }
    catch [TimeoutException] { throw [TimeoutException]::new("${Phase}_timeout") }
    if ($code -ne 0) {
      if (!$ProcessExitCode) { throw 'Owned QA process returned a failure.' }
      Write-Host "[chrome-qa] $Phase failed"
    } else { Write-Host "[chrome-qa] $Phase complete" }
    $stdout.ToString()
  } catch [TimeoutException] {
    if ($TimeoutOutput) { $TimeoutOutput.Value = $stdout.ToString() }
    Write-Host "[chrome-qa] $Phase timeout"
    throw
  } catch {
    Write-Host "[chrome-qa] $Phase failed"
    throw
  } finally { $process.Dispose() }
}

function Invoke-ChromeQaIssuerScope {
  param(
    [Parameter(Mandatory)][string]$File,
    [Parameter(Mandatory)][string[]]$Arguments,
    [Parameter(Mandatory)][scriptblock]$OnTrusted,
    [Parameter(Mandatory)][ref]$IssuerCleanupStatus,
    [int]$AddTimeoutMilliseconds = 30000,
    [int]$RemoveTimeoutMilliseconds = 15000
  )

  $addExited = $true
  try {
    Invoke-ChromeQaProcess -File $File -Arguments ($Arguments + 'Add') -Phase 'fixture_trust_add' `
      -TimeoutMilliseconds $AddTimeoutMilliseconds -ProcessExited ([ref]$addExited) | Out-Null
    & $OnTrusted
  } finally {
    $IssuerCleanupStatus.Value = 'INCOMPLETE'
    try {
      Invoke-ChromeQaProcess -File $File -Arguments ($Arguments + 'Remove') -Phase 'fixture_trust_remove' `
        -TimeoutMilliseconds $RemoveTimeoutMilliseconds | Out-Null
      if ($addExited) { $IssuerCleanupStatus.Value = 'PASS' }
    } catch { Write-Host '[chrome-qa] fixture_trust_removal unconfirmed' }
  }
}

function New-ChromeQaChecks {
  [ordered]@{
    pairing = 'NOT_RUN'
    attachment = 'NOT_RUN'
    foreground = 'NOT_RUN'
    deniedAccess = 'NOT_RUN'
    originPermission = 'NOT_RUN'
    firstRead = 'NOT_RUN'
    secondRead = 'NOT_RUN'
    coldReadback = 'NOT_RUN'
    cleanup = 'NOT_RUN'
  }
}

function Test-ChromeQaChecks($Checks) {
  $expected = New-ChromeQaChecks
  if ($Checks -isnot [System.Collections.IDictionary] -or $Checks.get_Count() -ne $expected.get_Count()) { return $false }
  $names = $Checks.get_Keys()
  foreach ($name in $expected.get_Keys()) {
    if ($names -cnotcontains $name -or $Checks[$name] -isnot [string] -or
        $Checks[$name] -cnotin @('NOT_RUN', 'PASS', 'FAIL', 'INCOMPLETE')) { return $false }
  }
  $true
}

function Get-ChromeQaOutcome($Browser, [string]$FixtureTrustCleanup, [string]$DriverConfigCleanup,
                             [switch]$PairingOnly, [switch]$HostChannelOnly) {
  $checks = $Browser['checks']
  if (!(Test-ChromeQaChecks $checks)) { throw 'Chrome receipt has invalid checkpoints.' }
  if ($Browser.Contains('driverExitCode')) {
    $code = $Browser['driverExitCode']
    if (($code -isnot [int] -and $code -isnot [long]) -or $code -eq 0) { throw 'Chrome receipt has an invalid driver exit code.' }
    return 'FAIL'
  }
  $statuses = $checks.get_Values()
  if ($statuses -ccontains 'FAIL') { return 'FAIL' }
  if ($PairingOnly -or $HostChannelOnly) {
    $required = @('pairing', 'cleanup')
    if ($HostChannelOnly) { $required += @('foreground', 'attachment', 'deniedAccess') }
    foreach ($name in $checks.get_Keys()) {
      if ($name -cnotin $required -and $checks[$name] -cne 'NOT_RUN') { return 'FAIL' }
    }
    if ($FixtureTrustCleanup -cne 'NOT_RUN' -or $Browser.Contains('fixtureSha256')) { return 'FAIL' }
    if ($DriverConfigCleanup -cne 'PASS' -or !$Browser.Contains('browser') -or !$Browser.Contains('companion')) {
      return 'INCOMPLETE'
    }
    foreach ($name in $required) {
      if ($checks[$name] -cne 'PASS') { return 'INCOMPLETE' }
    }
    return 'PASS'
  }
  if ($FixtureTrustCleanup -cne 'PASS' -or $DriverConfigCleanup -cne 'PASS' -or $statuses -ccontains 'INCOMPLETE' -or
      $statuses -ccontains 'NOT_RUN') { return 'INCOMPLETE' }
  'PASS'
}

function New-ChromeQaReceipt([string]$SourceRevision, [string]$ArchiveSha256, [string]$Reason) {
  $checks = New-ChromeQaChecks
  if ($Reason -cin @('driver_timeout', 'driver_process_failed')) { $checks.cleanup = 'INCOMPLETE' }
  $receipt = @{
    schema = 'installed-chrome-reader-v1'
    sourceRevision = $SourceRevision
    archiveSha256 = $ArchiveSha256
    checks = $checks
  }
  if ($Reason) { $receipt['reason'] = $Reason }
  $receipt
}
