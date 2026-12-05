param([Parameter(Mandatory)][string]$Payload,
      [Parameter(Mandatory)][string]$TaskName,
      [Parameter(Mandatory)][string]$ExpectedSid,
      [switch]$RegistrationOnly,
      [long]$StartEventsSince)
$ErrorActionPreference = 'Stop'
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
if ($sid -cne $ExpectedSid) { throw 'wrong_disposable_user' }
$session = [Diagnostics.Process]::GetCurrentProcess().SessionId
. (Join-Path $PSScriptRoot 'worker_start_evidence.ps1')
if ($StartEventsSince -gt 0) {
    [Console]::WriteLine(((Get-WorkerStartEvents $TaskName $StartEventsSince $sid) | ConvertTo-Json -Depth 4 -Compress))
    return
}
$task = $null
$lookingUpTask = $false
try {
    $service = New-Object -ComObject 'Schedule.Service'
    $service.Connect()
    $folder = $service.GetFolder('\')
    $lookingUpTask = $true
    $task = $folder.GetTask($TaskName)
}
catch {
    $failure = $_.Exception
    $codes = while ($failure) { $failure.HResult; $failure = $failure.InnerException }
    if (!$lookingUpTask -or -2147024894 -notin $codes) {
        if (!$RegistrationOnly) { throw }
        $reason = if (-2147024891 -in $codes) { 'access_denied' }
                  elseif (-2147023174 -in $codes -or -2147023834 -in $codes) { 'service_unavailable' }
                  else { 'failed' }
        [Console]::WriteLine((@{presence='unknown';query=$reason} | ConvertTo-Json -Compress))
        return
    }
}
. (Join-Path $PSScriptRoot 'worker_task_properties.ps1')
$definition = if ($task) { $task.Definition }
$knownName = try { [Security.Principal.WindowsIdentity]::GetCurrent().Name } catch { $null }
if ($RegistrationOnly) {
    $snapshot = @{presence='missing'}
    if ($task) {
        $snapshot = Get-WorkerTaskProperties $task (Read-ExpectedWorkerRegistration) $sid $knownName $Payload $definition
    }
    [Console]::WriteLine(($snapshot | ConvertTo-Json -Compress))
    return
}
$registration = $null
if ($task) {
    $properties = Get-WorkerTaskProperties $task $null $sid $knownName $Payload $definition
    $registration = @{
        marker = [string]$definition.RegistrationInfo.Source
        principal = $properties.principalVerified -and $properties.userPrincipal -and $properties.interactiveToken -and $properties.limited
        atLogon = $properties.singleTrigger -and $properties.logonTrigger -and $properties.triggerVerified -and
            $properties.triggerEnabled -and $properties.triggerSchedule -and ($properties.delayAccepted -or $properties.delayIsZero)
        action = $properties.singleAction -and $properties.execAction -and $properties.actionPath -and
            $properties.argument -and $properties.workingDirectory
        settings = $properties.enabled -and $properties.allowDemandStart -and $properties.singleInstance -and
            ($properties.unlimitedDuration -or $properties.timeLimitIsZero)
        properties = $properties
    }
}
$candidates = @(Get-CimInstance Win32_Process -Filter "Name='kareero.exe'" -Property ExecutablePath,ProcessId,CommandLine)
$rows = @($candidates | Where-Object { $_.ExecutablePath -ieq $Payload })
if ($registration) { $registration.startSample = Get-WorkerStartSample $task $candidates $Payload $session }
$processes = @()
if ($rows.Count) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class WorkerWindowWitness {
    private delegate bool Visitor(IntPtr hwnd, IntPtr context);
    [DllImport("user32.dll", SetLastError=true)] private static extern bool EnumWindows(Visitor visitor, IntPtr context);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    public static int Count(uint target) {
        int count = 0;
        if (!EnumWindows(delegate(IntPtr hwnd, IntPtr ignored) {
            uint owner;
            GetWindowThreadProcessId(hwnd, out owner);
            if (owner == target && IsWindowVisible(hwnd)) count++;
            return true;
        }, IntPtr.Zero)) throw new System.ComponentModel.Win32Exception();
        return count;
    }
}
'@
    foreach ($row in $rows) {
        $process = Get-Process -Id $row.ProcessId
        try {
            $owner = Invoke-CimMethod -InputObject $row -MethodName GetOwnerSid
            $image = $process.MainModule.FileName
            $processes += @{
                pid = [int]$process.Id
                startedMs = ([DateTimeOffset]$process.StartTime.ToUniversalTime()).ToUnixTimeMilliseconds()
                session = $process.SessionId
                sameUser = $owner.ReturnValue -eq 0 -and $owner.Sid -ceq $sid
                sameSession = $process.SessionId -eq $session
                payload = $image -ieq $Payload
                sha256 = (Get-FileHash -LiteralPath $image -Algorithm SHA256).Hash.ToLowerInvariant()
                workerArgument = $row.CommandLine -ceq ('"' + $Payload + '" --campaign-sign-in-worker') -or
                    $row.CommandLine -ceq ($Payload + ' --campaign-sign-in-worker')
                visibleWindows = [WorkerWindowWitness]::Count($process.Id)
            }
        } finally { $process.Dispose() }
    }
}
[Console]::WriteLine((ConvertTo-Json -Compress -Depth 4 -InputObject @{task=$registration; processes=$processes}))
