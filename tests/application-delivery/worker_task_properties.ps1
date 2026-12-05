function Resolve-WorkerAccountSid([string]$Account) {
    try {
        $name = [Security.Principal.NTAccount]::new($Account)
        return $name.Translate([Security.Principal.SecurityIdentifier]).Value
    } catch { return $null }
}

function Test-WorkerIdentity($Value, $Sid, $CurrentAccount) {
    if ($Value -isnot [string] -or !$Value -or $Value.Length -gt 512) { return $null }
    if ($Value -ceq $Sid) { return $true }
    if ($Value -match '^S-\d+-') {
        try { return [Security.Principal.SecurityIdentifier]::new($Value).Value -ceq $Sid }
        catch { return $null }
    }
    if ($CurrentAccount -and $Value -ieq $CurrentAccount) { return $true }
    $resolved = Resolve-WorkerAccountSid $Value
    if ($resolved) { return $resolved -ceq $Sid }
    return $null
}

function Get-WorkerXmlIdentity($Task, $Sid, $CurrentAccount, $Payload) {
    $proof = @{available=$false; bound=$false; principal=$null; trigger=$null}
    $xml = try { [string]$Task.Xml } catch { return $proof }
    if (!$xml) { return $proof }
    $proof.available = $true
    if ($xml.Length -gt 65536) { return $proof }

    try {
        $settings = [Xml.XmlReaderSettings]::new()
        $settings.DtdProcessing = [Xml.DtdProcessing]::Prohibit
        $settings.XmlResolver = $null
        $settings.MaxCharactersInDocument = 65536
        $text = [IO.StringReader]::new($xml)
        $reader = [Xml.XmlReader]::Create($text, $settings)
        try {
            $document = [Xml.XmlDocument]::new()
            $document.XmlResolver = $null
            $document.Load($reader)
        } finally { $reader.Dispose(); $text.Dispose() }
        $ns = [Xml.XmlNamespaceManager]::new($document.NameTable)
        $ns.AddNamespace('t', 'http://schemas.microsoft.com/windows/2004/02/mit/task')
        $principal = $document.SelectSingleNode('/t:Task/t:Principals/t:Principal', $ns)
        $actions = $document.SelectSingleNode('/t:Task/t:Actions', $ns)
        $trigger = $document.SelectSingleNode('/t:Task/t:Triggers/t:LogonTrigger', $ns)
        if (!$principal -or !$actions -or !$trigger -or
            $document.SelectNodes('/t:Task/t:Principals', $ns).Count -ne 1 -or
            $document.SelectNodes('/t:Task/t:Principals/*', $ns).Count -ne 1 -or
            $document.SelectNodes('/t:Task/t:Actions', $ns).Count -ne 1 -or
            $actions.SelectNodes('*', $ns).Count -ne 1 -or !$actions.SelectSingleNode('t:Exec', $ns) -or
            $document.SelectNodes('/t:Task/t:Triggers', $ns).Count -ne 1 -or
            $document.SelectNodes('/t:Task/t:Triggers/*', $ns).Count -ne 1 -or
            $principal.SelectSingleNode('t:GroupId', $ns)) {
            return $proof
        }
        if ($actions.HasAttribute('Context') -and
            (!$principal.GetAttribute('id') -or $actions.GetAttribute('Context') -cne $principal.GetAttribute('id'))) {
            return $proof
        }
        $exec = $actions.SelectSingleNode('t:Exec', $ns)
        $command = $exec.SelectSingleNode('t:Command', $ns)
        $arguments = $exec.SelectSingleNode('t:Arguments', $ns)
        $directory = $exec.SelectSingleNode('t:WorkingDirectory', $ns)
        if ($command.InnerText -ine $Payload -or $arguments.InnerText -cne '--campaign-sign-in-worker' -or
            $directory.InnerText -ine ([IO.Path]::GetDirectoryName($Payload))) { return $proof }
        $execUser = $principal.SelectNodes('t:UserId', $ns)
        $triggerUser = $trigger.SelectNodes('t:UserId', $ns)
        if ($execUser.Count -gt 1 -or $triggerUser.Count -gt 1) { return $proof }
        $proof.bound = $true
        if ($execUser.Count) { $proof.principal = Test-WorkerIdentity $execUser[0].InnerText $Sid $CurrentAccount }
        if ($triggerUser.Count) { $proof.trigger = Test-WorkerIdentity $triggerUser[0].InnerText $Sid $CurrentAccount }
    } catch { return $proof }
    return $proof
}

function Test-WorkerIdentityEvidence($Com, $Xml, $XmlBound) {
    if ($Com -eq $false -or ($XmlBound -and $Xml -eq $false)) { return $false }
    return ($Com -eq $true -or ($XmlBound -and $Xml -eq $true))
}

function Test-WorkerZeroDuration($Value) {
    if (!$Value -or $Value.Length -gt 64) { return $null }
    try { return [Xml.XmlConvert]::ToTimeSpan($Value) -eq [TimeSpan]::Zero }
    catch { return $null }
}

function Get-WorkerTaskProperties($Task, $Expected, $Sid, $CurrentAccount, $Payload, $Definition = $Task.Definition) {
    $result = @{presence='present'}
    try {
        $d = $Definition
        $result.singleTrigger = $d.Triggers.Count -eq 1
        $result.singleAction = $d.Actions.Count -eq 1
        $result.principalLiteral = $d.Principal.UserId -ceq $Sid
        $result.principalResolved = Test-WorkerIdentity $d.Principal.UserId $Sid $CurrentAccount
        $xml = Get-WorkerXmlIdentity $Task $Sid $CurrentAccount $Payload
        $result.xmlAvailable = $xml.available
        $result.xmlBound = $xml.bound
        $result.principalXmlResolved = $xml.principal
        $result.principalVerified = Test-WorkerIdentityEvidence $result.principalResolved $xml.principal $xml.bound
        $result.userPrincipal = !$d.Principal.GroupId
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
                $result.triggerXmlResolved = $xml.trigger
                $result.triggerVerified = Test-WorkerIdentityEvidence $result.triggerResolved $xml.trigger $xml.bound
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
