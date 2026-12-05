function Invoke-ChromeQaProcess {
  param(
    [Parameter(Mandatory)][string]$File,
    [Parameter(Mandatory)][string[]]$Arguments,
    [Parameter(Mandatory)][ValidatePattern('^[a-z_]+\z')][string]$Phase,
    [Parameter(Mandatory)][ValidateRange(1, 240000)][int]$TimeoutMilliseconds,
    [ref]$ProcessExited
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
  try {
    Write-Host "[chrome-qa] $Phase started"
    $stdout = $process.StandardOutput.ReadToEndAsync()
    $stderr = $process.StandardError.ReadToEndAsync()
    if (!$process.WaitForExit($TimeoutMilliseconds)) {
      try { $process.Kill($true) } catch {
        # A concurrent exit can race the kill. The bounded wait establishes the child state.
      }
      $exited = $process.WaitForExit(5000)
      if ($ProcessExited) { $ProcessExited.Value = $exited }
      if (!$exited) { Write-Host "[chrome-qa] $Phase exit_unconfirmed" }
      throw [TimeoutException]::new("${Phase}_timeout")
    }
    if ($ProcessExited) { $ProcessExited.Value = $true }

    $drain = [Threading.Tasks.Task]::WhenAll([Threading.Tasks.Task[]]@($stdout, $stderr))
    try { [void]$drain.WaitAsync([TimeSpan]::FromSeconds(5)).GetAwaiter().GetResult() }
    catch [TimeoutException] { throw [TimeoutException]::new("${Phase}_timeout") }
    if ($process.ExitCode -ne 0) { throw 'Owned QA process returned a failure.' }
    Write-Host "[chrome-qa] $Phase complete"
    $stdout.Result
  } catch [TimeoutException] {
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

function New-ChromeQaTimeoutReceipt([string]$SourceRevision, [string]$ArchiveSha256, [string]$Reason) {
  $checks = [ordered]@{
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
  if ($Reason -ceq 'driver_timeout') { $checks.cleanup = 'INCOMPLETE' }
  @{
    schema = 'installed-chrome-reader-v1'
    sourceRevision = $SourceRevision
    archiveSha256 = $ArchiveSha256
    reason = $Reason
    checks = $checks
  }
}
