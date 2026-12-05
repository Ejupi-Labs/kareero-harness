function Test-WorkerIdentity($Value, $Sid, $CurrentAccount) {
    if (!$Value) { return $null }
    if ($Value -ceq $Sid) { return $true }
    if ($Value -match '^S-\d+-') {
        try { return [Security.Principal.SecurityIdentifier]::new($Value).Value -ceq $Sid }
        catch { return $null }
    }
    # Compare only the account resolved from the known current token.
    if ($CurrentAccount -and $Value -ieq $CurrentAccount) { return $true }
    return $null
}

function Test-WorkerZeroDuration($Value) {
    if (!$Value -or $Value.Length -gt 64) { return $null }
    try { return [Xml.XmlConvert]::ToTimeSpan($Value) -eq [TimeSpan]::Zero }
    catch { return $null }
}

function Get-WorkerTaskProperties($Task, $Expected, $Sid, $CurrentAccount, $Payload) {
    $result = @{presence='present'}
    try {
        $d = $Task.Definition
        $result.singleTrigger = $d.Triggers.Count -eq 1
        $result.singleAction = $d.Actions.Count -eq 1
        $result.principalLiteral = $d.Principal.UserId -ceq $Sid
        $result.principalResolved = Test-WorkerIdentity $d.Principal.UserId $Sid $CurrentAccount
        $result.interactiveToken = $d.Principal.LogonType -eq 3
        $result.limited = $d.Principal.RunLevel -eq 0
        if ($Expected.marker) {
            $result.markerMatches = $d.RegistrationInfo.Source -ceq "urn:kareero:campaign-worker:$($Expected.marker)"
        }
        if ($result.singleTrigger) {
            $trigger = $d.Triggers.Item(1)
            $result.logonTrigger = $trigger.Type -eq 9
            $result.triggerEnabled = $trigger.Enabled -eq $true
            if ($result.logonTrigger) {
                $result.triggerLiteral = $trigger.UserId -ceq $Sid
                $result.triggerResolved = Test-WorkerIdentity $trigger.UserId $Sid $CurrentAccount
                $result.triggerSchedule = !$trigger.StartBoundary -and !$trigger.EndBoundary -and !$trigger.Repetition.Interval
                $result.delayAccepted = !$trigger.Delay -or $trigger.Delay -ceq 'PT0S'
                $result.delayIsZero = Test-WorkerZeroDuration $trigger.Delay
            }
        }
        if ($result.singleAction) {
            $action = $d.Actions.Item(1)
            $result.execAction = $action.Type -eq 0
            if ($result.execAction) {
                $result.actionPath = $action.Path -ieq $Payload
                $result.workingDirectory = $action.WorkingDirectory -ieq ([IO.Path]::GetDirectoryName($Payload))
                $result.argument = $action.Arguments -ceq '--campaign-sign-in-worker'
                if ($Expected.worker.executable) {
                    $result.nativeActionPathExact = $action.Path -ceq $Expected.worker.executable
                    $result.nativeDirectoryExact = $action.WorkingDirectory -ceq ([IO.Path]::GetDirectoryName($Expected.worker.executable))
                }
            }
        }
        $result.enabled = $Task.Enabled -eq $true
        $result.allowDemandStart = $d.Settings.AllowDemandStart -eq $true
        $result.singleInstance = $d.Settings.MultipleInstances -eq 2
        $result.unlimitedDuration = $d.Settings.ExecutionTimeLimit -ceq 'PT0S'
        $result.timeLimitIsZero = Test-WorkerZeroDuration $d.Settings.ExecutionTimeLimit
        $result.allowBatteryStart = $d.Settings.DisallowStartIfOnBatteries -eq $false
        $result.keepRunningOnBattery = $d.Settings.StopIfGoingOnBatteries -eq $false
    } catch { $result.query = 'failed' }
    return $result
}

function Read-ExpectedWorkerRegistration {
    try {
        $local = [Environment]::GetFolderPath('LocalApplicationData')
        $profile = Get-Item -LiteralPath (Join-Path $local 'com.ejupilabs.kareero') -Force
        if (!$profile.PSIsContainer -or ($profile.Attributes -band [IO.FileAttributes]::ReparsePoint)) { return }
        $state = Get-Item -LiteralPath (Join-Path $profile.FullName 'campaign-launcher.json') -Force
        if ($state.PSIsContainer -or ($state.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $state.Length -gt 12288) { return }
        $record = (Get-Content -Raw -LiteralPath $state.FullName | ConvertFrom-Json).registration
        if ($record.marker -cmatch '^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$') { return $record }
    } catch { return }
}
