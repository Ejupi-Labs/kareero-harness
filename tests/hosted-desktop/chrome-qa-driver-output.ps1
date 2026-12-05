function Test-ChromeQaBinding($Actual, $Expected) {
  if ($Actual -isnot [System.Collections.IDictionary] -or $Actual.Count -ne $Expected.Count) { return $false }
  foreach ($name in $Expected.Keys) {
    if ($Actual.Keys -cnotcontains $name -or $Actual[$name] -isnot [string] -or $Actual[$name] -cne $Expected[$name]) {
      return $false
    }
  }
  $true
}

function Set-ChromeQaObservation($Checks, [string]$Name, [string]$Status) {
  if ($Checks[$Name] -cne 'FAIL' -and $Status -cne 'NOT_RUN') { $Checks[$Name] = $Status }
}

function Read-ChromeQaDriverOutput([string]$Output, $Binding, [bool]$TimedOut) {
  $result = New-ChromeQaTimeoutReceipt $Binding.sourceRevision $Binding.archiveSha256 'driver_timeout'
  $observed = New-ChromeQaChecks
  $final = $null
  $lastNewline = $Output.LastIndexOf("`n")
  if ($lastNewline -ge 0) {
    foreach ($line in ($Output.Substring(0, $lastNewline) -split '\r?\n')) {
      try { $record = ConvertFrom-Json -InputObject $line -AsHashtable -NoEnumerate -Depth 8 -ErrorAction Stop }
      catch { continue }
      if ($record -isnot [System.Collections.IDictionary] -or $record.schema -isnot [string] -or
          !(Test-ChromeQaBinding $record.binding $Binding)) { continue }
      if ($record.schema -ceq 'installed-chrome-reader-checkpoint-v1') {
        if ($record.check -is [string] -and $observed.Keys -ccontains $record.check -and
            $record.status -is [string] -and $record.status -cin @('PASS', 'FAIL', 'INCOMPLETE')) {
          Set-ChromeQaObservation $observed $record.check $record.status
        }
      } elseif ($record.schema -ceq 'installed-chrome-reader-v1' -and
                $record.sourceRevision -is [string] -and $record.sourceRevision -ceq $Binding.sourceRevision -and
                $record.archiveSha256 -is [string] -and $record.archiveSha256 -ceq $Binding.archiveSha256 -and
                (Test-ChromeQaChecks $record.checks)) {
        if ($final -and !$TimedOut) { throw 'Chrome driver produced more than one final receipt.' }
        $final = $record
        foreach ($name in @($observed.Keys)) {
          Set-ChromeQaObservation $observed $name $final.checks[$name]
        }
      }
    }
  }

  if ($TimedOut) {
    if ($observed.cleanup -cne 'FAIL') { $observed.cleanup = 'INCOMPLETE' }
    $result.checks = $observed
    return $result
  }
  if (!$final) { throw 'Chrome driver did not produce a valid final receipt.' }
  [void]$final.Remove('binding')
  $final.checks = $observed
  $final
}

function Invoke-ChromeQaDriver {
  param(
    [string]$Node,
    [string]$Driver,
    [string]$InstalledRoot,
    [string]$SourceRevision,
    [string]$ArchiveSha256,
    [string]$CompanionRevision,
    [string]$CompanionArchiveSha256,
    [string]$CompanionExtensionId,
    [int]$TimeoutMilliseconds = 240000
  )

  $binding = [ordered]@{
    sourceRevision = $SourceRevision
    archiveSha256 = $ArchiveSha256
    companionRevision = $CompanionRevision
    companionArchiveSha256 = $CompanionArchiveSha256
    companionExtensionId = $CompanionExtensionId
    invocationId = [guid]::NewGuid().ToString()
  }
  $arguments = @($Driver, $InstalledRoot) + @($binding.Values)
  $output = ''
  $timeoutOutput = ''
  $timedOut = $false
  try {
    $output = Invoke-ChromeQaProcess -File $Node -Arguments $arguments -Phase 'driver' `
      -TimeoutMilliseconds $TimeoutMilliseconds -TimeoutOutput ([ref]$timeoutOutput)
  } catch [TimeoutException] {
    $timedOut = $true
    $output = $timeoutOutput
  }
  Read-ChromeQaDriverOutput $output $binding $timedOut
}

function Invoke-ChromeQaDriverConfig([string]$Config, [scriptblock]$Action, [ref]$CleanupStatus) {
  $priorConfig = $env:KAREERO_QA_CHROME_CONFIG
  try {
    $env:KAREERO_QA_CHROME_CONFIG = $Config
    & $Action
  } finally {
    $env:KAREERO_QA_CHROME_CONFIG = $priorConfig
    $CleanupStatus.Value = 'INCOMPLETE'
    try {
      Remove-Item -LiteralPath $Config -Force -ErrorAction Stop
      if (!(Test-Path -LiteralPath $Config -ErrorAction Stop)) { $CleanupStatus.Value = 'PASS' }
    } catch { Write-Host '[chrome-qa] driver_config_removal unconfirmed' }
  }
}
