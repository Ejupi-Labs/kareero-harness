$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'worker_task_properties.ps1')

function New-ItemCollection($Value) {
    $collection = [pscustomobject]@{Count=1; Value=$Value}
    $collection | Add-Member ScriptMethod Item { param($Index) if ($Index -ne 1) { throw 'unexpected index' }; $this.Value }
    return $collection
}

$sid = 'S-1-5-21-112-223-334-456'
$account = 'SYNTHETIC\Worker'
$payload = 'C:\Synthetic Case\kareero.exe'
$worker = @{marker='01234567-89ab-cdef-0123-456789abcdef'; worker=@{executable=$payload}}
$action = @{Type=0; Path=$payload; Arguments='--campaign-sign-in-worker'; WorkingDirectory=[IO.Path]::GetDirectoryName($payload)}
$trigger = @{Type=9; Enabled=$true; UserId=$account; Delay='PT0M'; Repetition=@{}}
$settings = @{AllowDemandStart=$true; MultipleInstances=2; ExecutionTimeLimit='PT0M'; DisallowStartIfOnBatteries=$false; StopIfGoingOnBatteries=$false}
$definition = @{
    RegistrationInfo=@{Source="urn:kareero:campaign-worker:$($worker.marker)"}
    Principal=@{UserId=$account;LogonType=3;RunLevel=0}
    Triggers=(New-ItemCollection $trigger); Actions=(New-ItemCollection $action); Settings=$settings
}
$task = @{Definition=$definition;Enabled=$true}
$result = Get-WorkerTaskProperties $task $worker $sid $account $payload
foreach ($key in @('principalResolved','triggerResolved','markerMatches','singleTrigger','singleAction','limited','logonTrigger',
                    'actionPath','nativeActionPathExact','nativeDirectoryExact','timeLimitIsZero','delayIsZero')) {
    if ($result[$key] -ne $true) { throw "missing expected property $key" }
}
foreach ($key in @('principalLiteral','triggerLiteral','unlimitedDuration','delayAccepted')) {
    if ($result[$key] -ne $false) { throw "unexpected literal match $key" }
}
$action.Path = $payload.ToUpperInvariant()
$trigger.UserId = 'S-1-5-21-112-223-334-999'
$definition.Principal.UserId = 'OTHER\Unknown'
$definition.RegistrationInfo.Source = 'other-marker'
$settings.ExecutionTimeLimit = 'PT3M'
$trigger.Delay = ''
$result = Get-WorkerTaskProperties $task $worker $sid $account $payload
if ($result.actionPath -ne $true -or $result.nativeActionPathExact -ne $false -or
    $result.triggerResolved -ne $false -or $null -ne $result.principalResolved -or
    $result.markerMatches -ne $false -or $result.timeLimitIsZero -ne $false -or
    $result.delayAccepted -ne $true -or $null -ne $result.delayIsZero) { throw 'unexpected properties' }
$definition.Triggers.Count = 2
$definition.Actions.Count = 0
$result = Get-WorkerTaskProperties $task $null $sid $account $payload
if ($result.singleTrigger -ne $false -or $result.singleAction -ne $false -or $result.ContainsKey('markerMatches') -or
    $result.ContainsKey('logonTrigger') -or $result.ContainsKey('execAction')) { throw 'unexpected item access' }
Write-Output '3 synthetic task-property checks passed'
