param([Parameter(Mandatory)][string]$Payload,
      [Parameter(Mandatory)][string]$TaskName,
      [Parameter(Mandatory)][string]$ExpectedSid,
      [switch]$RegistrationOnly)
$ErrorActionPreference = 'Stop'
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
if ($sid -cne $ExpectedSid) { throw 'wrong_disposable_user' }
$session = [Diagnostics.Process]::GetCurrentProcess().SessionId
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
if ($RegistrationOnly) {
    $snapshot = @{presence='missing'}
    if ($task) {
        . (Join-Path $PSScriptRoot 'worker_task_properties.ps1')
        $knownName = try { [Security.Principal.WindowsIdentity]::GetCurrent().Name } catch { $null }
        $snapshot = Get-WorkerTaskProperties $task (Read-ExpectedWorkerRegistration) $sid $knownName $Payload
    }
    [Console]::WriteLine(($snapshot | ConvertTo-Json -Compress))
    return
}
$registration = $null
if ($task) {
    $d = $task.Definition
    $trigger = $d.Triggers.Item(1)
    $action = $d.Actions.Item(1)
    $registration = @{
        marker = [string]$d.RegistrationInfo.Source
        principal = $d.Principal.UserId -ceq $sid -and $d.Principal.LogonType -eq 3 -and $d.Principal.RunLevel -eq 0
        atLogon = $d.Triggers.Count -eq 1 -and $trigger.Type -eq 9 -and $trigger.UserId -ceq $sid -and
            $trigger.Enabled -and !$trigger.StartBoundary -and !$trigger.EndBoundary -and !$trigger.Repetition.Interval -and
            (!$trigger.Delay -or $trigger.Delay -eq 'PT0S')
        action = $d.Actions.Count -eq 1 -and $action.Type -eq 0 -and $action.Path -ieq $Payload -and
            $action.Arguments -ceq '--campaign-sign-in-worker' -and $action.WorkingDirectory -ieq ([IO.Path]::GetDirectoryName($Payload))
        settings = $task.Enabled -and $d.Settings.AllowDemandStart -and $d.Settings.MultipleInstances -eq 2 -and $d.Settings.ExecutionTimeLimit -ceq 'PT0S'
    }
}
$quoted = $Payload.Replace('\','\\').Replace("'","\'")
$rows = @(Get-CimInstance Win32_Process -Filter "Name='kareero.exe' AND ExecutablePath='$quoted'")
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
