$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'worker_start_evidence.ps1')
$program = 'C:\Synthetic\kareero.exe'
$sample = Get-WorkerStartSample @{State=2;LastTaskResult=-2147023584;LastRunTime=[datetime]::UtcNow} @(
    @{ExecutablePath=$program}, @{ExecutablePath=('\\?\' + $program)}, @{ExecutablePath=$null},
    @{ExecutablePath='C:\Other\kareero.exe'}) $program 0
if ($sample.taskState -cne 'queued' -or $sample.lastResult -ne 2147943712 -or
    !$sample.runnerSessionZero -or $sample.canonicalPayloadCount -ne 2 -or $sample.unreadablePathCount -ne 1 -or
    $sample.lastRunMs -le 0) { throw 'Unexpected scheduler sample' }

# The action log and console surface are synthetic. The test never opens their OS providers.
function Get-CimInstance { return @{UserName=$null} }
function Get-WinEvent {
    param($ListLog, $LogName, $FilterXPath, $MaxEvents, $ErrorAction)
    if ($ListLog) { return @{IsEnabled=$true} }
    if ($FilterXPath -notlike '*Data*TaskName*\Kareero Campaign Worker FFFFFFFFFFFFFFFFFFFFFFFF*' -or $MaxEvents -ne 24) { throw 'Invalid filter' }
    $entry = [pscustomobject]@{Id=101}
    $entry | Add-Member ScriptMethod ToXml {
        return '<Event><EventData><Data Name="TaskName">private-canary</Data><Data Name="ResultCode">2147943712</Data></EventData></Event>'
    }
    return $entry
}
$events = Get-WorkerStartEvents ('Kareero Campaign Worker ' + 'F'*24) 5000 'unused'
if ($events.channel -cne 'read' -or $events.events.Count -ne 1 -or $events.events[0].id -ne 101 -or
    $events.events[0].result -ne 2147943712 -or $events.consoleAccountObserved -ne $false -or
    ($events | ConvertTo-Json -Depth 4) -match 'private-canary') { throw 'Invalid event projection' }
Write-Output 'Scheduler and named-event fixtures passed'
