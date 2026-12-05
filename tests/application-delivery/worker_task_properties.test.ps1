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

# The underlying lookup is replaced with a fixed synthetic mapping.
function Resolve-WorkerAccountSid([string]$Account) {
    if ($Account -ieq 'SYNTHETIC\Alias') { return $sid }
    if ($Account -ieq 'SYNTHETIC\Other') { return 'S-1-5-21-112-223-334-999' }
}

$definition.Triggers.Count = $definition.Actions.Count = 1
$definition.Principal.UserId = 'SYNTHETIC\Alias'
$trigger.UserId = $account
$action.Path = $payload
$result = Get-WorkerTaskProperties $task $worker $sid $account $payload
if ($result.principalLiteral -or !$result.principalResolved -or !$result.principalVerified -or
    !$result.triggerVerified -or $result.xmlAvailable) { throw 'account translation not witnessed' }

function New-TestTaskXml([string]$PrincipalUser, [string]$TriggerUser, [string]$Context = 'worker') {
    @"
<Task xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Principals><Principal id="worker"><UserId>$PrincipalUser</UserId></Principal></Principals>
  <Triggers><LogonTrigger><UserId>$TriggerUser</UserId></LogonTrigger></Triggers>
  <Actions Context="$Context"><Exec><Command>$payload</Command><Arguments>--campaign-sign-in-worker</Arguments>
    <WorkingDirectory>$([IO.Path]::GetDirectoryName($payload))</WorkingDirectory></Exec></Actions>
</Task>
"@
}

$definition.Principal.UserId = ''
$trigger.UserId = ''
$task.Xml = New-TestTaskXml $sid 'SYNTHETIC\Alias'
$result = Get-WorkerTaskProperties $task $worker $sid $account $payload
if (!$result.xmlAvailable -or !$result.xmlBound -or $null -ne $result.principalResolved -or
    !$result.principalXmlResolved -or !$result.principalVerified -or !$result.triggerXmlResolved -or
    !$result.triggerVerified -or !$result.actionPath) { throw 'registered XML did not independently verify identities' }

$definition.Principal.UserId = 'SYNTHETIC\Other'
$result = Get-WorkerTaskProperties $task $worker $sid $account $payload
if ($result.principalVerified -or $result.principalResolved -ne $false -or
    !$result.principalXmlResolved -or !$result.triggerVerified) { throw 'conflicting COM account was accepted' }

$definition.Principal.UserId = ''
$task.Xml = New-TestTaskXml $sid 'SYNTHETIC\Other'
$result = Get-WorkerTaskProperties $task $worker $sid $account $payload
if (!$result.principalVerified -or $result.triggerVerified -or $result.triggerXmlResolved -ne $false) {
    throw 'conflicting XML trigger was accepted'
}

$task.Xml = New-TestTaskXml $sid $sid 'different'
$result = Get-WorkerTaskProperties $task $worker $sid $account $payload
if (!$result.xmlAvailable -or $result.xmlBound -or $result.principalVerified -or $result.triggerVerified) {
    throw 'unbound action context was accepted'
}

$task.Xml = (New-TestTaskXml $sid $sid).Replace('--campaign-sign-in-worker', '--unrelated')
$result = Get-WorkerTaskProperties $task $worker $sid $account $payload
if (!$result.xmlAvailable -or $result.xmlBound -or $result.principalVerified -or $result.triggerVerified -or
    !$result.actionPath) { throw 'a conflicting XML action was accepted' }
$definition.Principal.UserId = $account
$trigger.UserId = $account
$result = Get-WorkerTaskProperties $task $worker $sid $account $payload
if ($result.xmlBound -or !$result.principalVerified -or !$result.triggerVerified) {
    throw 'unbound XML prevented independently verified COM identities'
}
Write-Output '10 synthetic task-property checks passed'
