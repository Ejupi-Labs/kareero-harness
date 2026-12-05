function Test-ChromeQaUniqueJsonProperties([System.Text.Json.JsonElement]$Element) {
  if ($Element.ValueKind -eq [System.Text.Json.JsonValueKind]::Object) {
    $names = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($property in $Element.EnumerateObject()) {
      if (!$names.Add($property.Name) -or !(Test-ChromeQaUniqueJsonProperties $property.Value)) { return $false }
    }
  } elseif ($Element.ValueKind -eq [System.Text.Json.JsonValueKind]::Array) {
    foreach ($item in $Element.EnumerateArray()) {
      if (!(Test-ChromeQaUniqueJsonProperties $item)) { return $false }
    }
  }
  $true
}

function ConvertFrom-ChromeQaJson([string]$Json) {
  $options = [System.Text.Json.JsonDocumentOptions]::new()
  $options.MaxDepth = 8
  $document = [System.Text.Json.JsonDocument]::Parse($Json, $options)
  try {
    if ($document.RootElement.ValueKind -ne [System.Text.Json.JsonValueKind]::Object) { throw 'Chrome receipt must be a JSON object.' }
    if (!(Test-ChromeQaUniqueJsonProperties $document.RootElement)) { throw 'Chrome receipt has duplicate JSON properties.' }
    ConvertFrom-Json -InputObject $Json -AsHashtable -NoEnumerate -Depth 8 -ErrorAction Stop
  } finally { $document.Dispose() }
}

function Test-ChromeQaBinding($Actual, $Expected) {
  if ($Actual -isnot [System.Collections.IDictionary] -or $Actual.get_Count() -ne $Expected.get_Count()) { return $false }
  $names = $Actual.get_Keys()
  foreach ($name in $Expected.get_Keys()) {
    if ($names -cnotcontains $name -or $Actual[$name] -isnot [string] -or $Actual[$name] -cne $Expected[$name]) {
      return $false
    }
  }
  $true
}

function Set-ChromeQaObservation($Checks, [string]$Name, [string]$Status) {
  if ($Checks[$Name] -cne 'FAIL' -and $Status -cne 'NOT_RUN') { $Checks[$Name] = $Status }
}

function Copy-ChromeQaDriverMeasurements($Final, $Binding, $Receipt) {
  $version = '\A[0-9]+(?:\.[0-9]+){2}\z'
  $sha256 = '\A[0-9a-f]{64}\z'
  $allowed = @{
    browser = @{
      version = '\A(?:Chrome|HeadlessChrome)/[0-9]+(?:\.[0-9]+){3}\z'
      architecture = '\A(?:x86|x64|arm64)\z'
    }
    companion = @{
      revision = '\A' + [regex]::Escape($Binding['companionRevision']) + '\z'
      archiveSha256 = '\A' + [regex]::Escape($Binding['companionArchiveSha256']) + '\z'
      loadedExtensionId = '\A' + [regex]::Escape($Binding['companionExtensionId']) + '\z'
      archiveVersion = $version
      loadedVersion = $version
    }
    foregroundTab = @{
      inventory = '\A(?:pages_ok|pages_failed)\z'
      selection = '\A(?:not_run|existing|created)\z'
      identity = '\A(?:not_run|matched|invalid)\z'
      visibility = '\A(?:not_run|visible|hidden)\z'
      focus = '\A(?:not_run|focused|unfocused)\z'
    }
    fixtureSha256 = @{ 'QA-101' = $sha256; 'QA-102' = $sha256 }
  }
  foreach ($group in $allowed.GetEnumerator()) {
    $source = $Final[$group.Key]
    if ($source -isnot [System.Collections.IDictionary]) { continue }
    if ($group.Key -ceq 'companion' -and $source['archiveVersion'] -cne $source['loadedVersion']) { continue }
    $selected = @{}
    foreach ($rule in $group.Value.GetEnumerator()) {
      $value = $source[$rule.Key]
      if ($value -isnot [string] -or $value -cnotmatch $rule.Value) { break }
      $selected[$rule.Key] = $value
    }
    if ($selected.get_Count() -eq $group.Value.get_Count()) { $Receipt[$group.Key] = $selected }
  }
}

function Read-ChromeQaDriverOutput([string]$Output, $Binding, [bool]$TimedOut, [int]$ExitCode = 0) {
  $interrupted = $TimedOut -or $ExitCode -ne 0
  $observed = New-ChromeQaChecks
  $final = $null
  $lastNewline = $Output.LastIndexOf("`n")
  if ($lastNewline -ge 0) {
    foreach ($line in ($Output.Substring(0, $lastNewline) -split '\r?\n')) {
      try { $record = ConvertFrom-ChromeQaJson $line }
      catch { continue }
      $schema = $record['schema']
      if ($schema -isnot [string] -or !(Test-ChromeQaBinding $record['binding'] $Binding)) { continue }
      if ($schema -ceq 'installed-chrome-reader-checkpoint-v1') {
        $check = $record['check']
        $status = $record['status']
        if ($check -is [string] -and $observed.get_Keys() -ccontains $check -and
            $status -is [string] -and $status -cin @('PASS', 'FAIL', 'INCOMPLETE')) {
          Set-ChromeQaObservation $observed $check $status
        }
      } elseif ($schema -ceq 'installed-chrome-reader-v1' -and
                $record['sourceRevision'] -is [string] -and $record['sourceRevision'] -ceq $Binding['sourceRevision'] -and
                $record['archiveSha256'] -is [string] -and $record['archiveSha256'] -ceq $Binding['archiveSha256'] -and
                (Test-ChromeQaChecks $record['checks'])) {
        if ($final -and !$interrupted) { throw 'Chrome driver produced more than one final receipt.' }
        $final = $record
        foreach ($name in @($observed.get_Keys())) {
          Set-ChromeQaObservation $observed $name $final['checks'][$name]
        }
      }
    }
  }

  if (!$final -and !$interrupted) { throw 'Chrome driver did not produce a valid final receipt.' }
  $reason = if ($TimedOut) { 'driver_timeout' } elseif ($ExitCode -ne 0) { 'driver_process_failed' }
  $receipt = New-ChromeQaReceipt $Binding['sourceRevision'] $Binding['archiveSha256'] $reason
  if ($interrupted -and $observed['cleanup'] -cne 'FAIL') { $observed['cleanup'] = 'INCOMPLETE' }
  $receipt['checks'] = $observed
  if ($ExitCode -ne 0) { $receipt['driverExitCode'] = $ExitCode }
  if ($final) {
    Copy-ChromeQaDriverMeasurements $final $Binding $receipt
    if (!$interrupted -and $final.Contains('reason')) {
      $finalReason = $final['reason']
      if ($null -eq $finalReason -or ($finalReason -is [string] -and $finalReason -cmatch '\A[a-z_]+\z')) {
        $receipt['reason'] = $finalReason
      }
    }
  }
  $receipt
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
  $arguments = @($Driver, $InstalledRoot) + @($binding.get_Values())
  $output = ''
  $timeoutOutput = ''
  $timedOut = $false
  $exitCode = 0
  try {
    $output = Invoke-ChromeQaProcess -File $Node -Arguments $arguments -Phase 'driver' `
      -TimeoutMilliseconds $TimeoutMilliseconds -TimeoutOutput ([ref]$timeoutOutput) -ProcessExitCode ([ref]$exitCode)
  } catch [TimeoutException] {
    $timedOut = $true
    $output = $timeoutOutput
  }
  Read-ChromeQaDriverOutput $output $binding $timedOut $exitCode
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
