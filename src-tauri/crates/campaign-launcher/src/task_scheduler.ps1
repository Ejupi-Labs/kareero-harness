$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = [Text.UTF8Encoding]::new($false)
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)

function Find-Task($Folder, $Name) {
    try { return $Folder.GetTask($Name) }
    catch {
        $exception = $_.Exception
        while ($null -ne $exception) {
            if ($exception.HResult -eq -2147024894) { return $null }
            $exception = $exception.InnerException
        }
        throw
    }
}

function Test-OwnedTask($Task, $Expected, $Sid) {
    if ($null -eq $Task -or !$Expected.marker) { return $false }
    $definition = $Task.Definition
    if ($definition.RegistrationInfo.Source -cne "urn:kareero:campaign-worker:$($Expected.marker)" -or
        $definition.Principal.UserId -cne $Sid -or $definition.Principal.LogonType -ne 3 -or
        $definition.Principal.RunLevel -ne 0 -or $definition.Triggers.Count -ne 1 -or
        $definition.Actions.Count -ne 1) { return $false }
    $trigger = $definition.Triggers.Item(1)
    $action = $definition.Actions.Item(1)
    return ($trigger.Type -eq 9 -and $trigger.UserId -ceq $Sid -and $trigger.Enabled -and
        !$trigger.StartBoundary -and !$trigger.EndBoundary -and !$trigger.Repetition.Interval -and
        (!$trigger.Delay -or $trigger.Delay -eq 'PT0S') -and
        $action.Type -eq 0 -and $action.Path -ceq $Expected.executable -and
        $action.Arguments -ceq $Expected.workerArgument -and
        $action.WorkingDirectory -ceq ([IO.Path]::GetDirectoryName($Expected.executable)) -and
        $definition.Settings.MultipleInstances -eq 2 -and
        $definition.Settings.ExecutionTimeLimit -ceq 'PT0S')
}

function Invoke-Launcher {
    $request = [Console]::In.ReadToEnd() | ConvertFrom-Json
    if ($request.profileIdentifier -cnotmatch '^[A-Za-z0-9._-]{1,128}$' -or
        $request.workerArgument -cne '--campaign-sign-in-worker' -or
        ($request.marker -and $request.marker -cnotmatch '^[a-f0-9-]{36}$')) {
        return 'unavailable'
    }
    $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    $hash = [Security.Cryptography.SHA256]::Create()
    try {
        $bytes = [Text.Encoding]::UTF8.GetBytes("$sid/$($request.profileIdentifier)")
        $key = [BitConverter]::ToString($hash.ComputeHash($bytes)).Replace('-', '').Substring(0, 24)
    } finally { $hash.Dispose() }
    $name = "Kareero Campaign Worker $key"
    $service = New-Object -ComObject 'Schedule.Service'
    [void]$service.Connect()
    $folder = $service.GetFolder('')
    $task = Find-Task $folder $name
    $owned = Test-OwnedTask $task $request $sid

    if ($request.action -eq 'observe') {
        if ($null -eq $task) { return 'missing' }
        if (!$owned) { return 'foreign' }
        if (!$task.Enabled) { return 'owned_disabled' }
        return 'owned'
    }
    if ($request.action -eq 'create') {
        if ($null -ne $task) { return 'foreign' }
        if (!$request.marker -or ![IO.Path]::IsPathRooted($request.executable)) { return 'unavailable' }
        $definition = $service.NewTask(0)
        $definition.RegistrationInfo.Source = "urn:kareero:campaign-worker:$($request.marker)"
        $definition.RegistrationInfo.Description = 'Run the opted-in Kareero campaign worker when this user signs in.'
        $definition.Principal.UserId = $sid
        $definition.Principal.LogonType = 3
        $definition.Principal.RunLevel = 0
        $definition.Settings.MultipleInstances = 2
        $definition.Settings.ExecutionTimeLimit = 'PT0S'
        $definition.Settings.AllowDemandStart = $true
        $definition.Settings.DisallowStartIfOnBatteries = $false
        $definition.Settings.StopIfGoingOnBatteries = $false
        $trigger = $definition.Triggers.Create(9)
        $trigger.UserId = $sid
        $trigger.Enabled = $true
        $action = $definition.Actions.Create(0)
        $action.Path = $request.executable
        $action.Arguments = $request.workerArgument
        $action.WorkingDirectory = [IO.Path]::GetDirectoryName($request.executable)
        [void]$folder.RegisterTaskDefinition($name, $definition, 2, $sid, $null, 3, $null)
        return 'ok'
    }
    if ($request.action -eq 'remove' -and $null -eq $task) { return 'ok' }
    if (!$owned) { return 'foreign' }
    if ($request.action -eq 'remove') {
        [void]$folder.DeleteTask($name, 0)
        return 'ok'
    }
    if ($request.action -eq 'start' -and $task.Enabled) {
        [void]$task.Run($null)
        return 'ok'
    }
    return 'unavailable'
}

try { $reply = Invoke-Launcher }
catch { $reply = 'unavailable' }
[Console]::WriteLine( (ConvertTo-Json -Compress -InputObject $reply) )
