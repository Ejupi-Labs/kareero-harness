function Get-WorkerStartSample($Task, $Rows, $Payload, $Session) {
    $snapshot = @{runnerSessionZero=($Session -eq 0)}
    try {
        $snapshot.taskState = @('unknown','disabled','queued','ready','running')[[int]$Task.State]
        $snapshot.lastResult = [long]$Task.LastTaskResult -band 4294967295L
        $snapshot.lastRunMs = ([DateTimeOffset]$Task.LastRunTime.ToUniversalTime()).ToUnixTimeMilliseconds()
    } catch {}
    $canonical = 0
    $unreadable = 0
    foreach ($row in $Rows) {
        $path = $row.ExecutablePath
        if (!$path) { $unreadable++; continue }
        if ($path.StartsWith('\\?\')) { $path = $path.Substring(4) }
        if ($path -ieq $Payload) { $canonical++ }
    }
    $snapshot.canonicalPayloadCount = $canonical
    $snapshot.unreadablePathCount = $unreadable
    return $snapshot
}

function Get-WorkerStartEvents($TaskName, $SinceMs, $Sid) {
    $result = @{channel='unknown'; events=@()}
    try {
        $consoleAccount = (Get-CimInstance Win32_ComputerSystem -Property UserName).UserName
        $result.consoleAccountObserved = ![string]::IsNullOrWhiteSpace($consoleAccount)
        if ($result.consoleAccountObserved) {
            $result.consoleAccountMatches = ([Security.Principal.NTAccount]::new($consoleAccount).Translate(
                [Security.Principal.SecurityIdentifier]).Value -ceq $Sid)
        }
    } catch {}
    $channel = 'Microsoft-Windows-TaskScheduler/Operational'
    try {
        if (!(Get-WinEvent -ListLog $channel -ErrorAction Stop).IsEnabled) { $result.channel = 'disabled'; return $result }
        if ($TaskName -cnotmatch '^Kareero Campaign Worker [A-F0-9]{24}$') { return $result }
        $start = [DateTimeOffset]::FromUnixTimeMilliseconds($SinceMs).UtcDateTime.ToString('o')
        $path = '\' + $TaskName
        $filter = "*[System[TimeCreated[@SystemTime >= '$start']] and EventData[Data[@Name='TaskName'] = '$path']]"
        $entries = @(Get-WinEvent -LogName $channel -FilterXPath $filter -MaxEvents 24 -ErrorAction Stop)
        $result.channel = 'read'
        foreach ($entry in $entries) {
            $item = @{id=[int]$entry.Id}
            $xml = [xml]$entry.ToXml()
            foreach ($field in @($xml.Event.EventData.Data)) {
                if ($field.Name -in @('ResultCode','ErrorValue','Result','ErrorCode')) {
                    $value = 0L
                    if ([long]::TryParse($field.InnerText, [ref]$value)) { $item.result = $value -band 4294967295L }
                }
            }
            $result.events += $item
        }
    } catch {
        if ($_.FullyQualifiedErrorId -like 'NoMatchingEventsFound*') { $result.channel = 'read' }
    }
    return $result
}
