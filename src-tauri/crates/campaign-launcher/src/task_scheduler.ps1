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

function Test-TaskAccount($Account, $Sid) {
    if ([string]::IsNullOrWhiteSpace($Account)) { return $false }
    if ($Account -ceq $Sid) { return $true }
    if ($Account -match '^S-\d+-') { return $false }
    try { return [Security.Principal.NTAccount]::new($Account).Translate([Security.Principal.SecurityIdentifier]).Value -ceq $Sid }
    catch { return $false }
}

function Get-RegisteredPrincipalUser($Task) {
    # COM can omit UserId; only the execution principal in the registered XML can supply it.
    try {
        $settings = [Xml.XmlReaderSettings]::new()
        $settings.DtdProcessing = [Xml.DtdProcessing]::Prohibit
        $settings.XmlResolver = $null
        $settings.MaxCharactersInDocument = 65536
        $inputText = [IO.StringReader]::new($Task.Xml)
        $reader = [Xml.XmlReader]::Create($inputText, $settings)
        try {
            $document = [Xml.XmlDocument]::new()
            $document.XmlResolver = $null
            $document.Load($reader)
        } finally { $reader.Dispose(); $inputText.Dispose() }
        $ns = [Xml.XmlNamespaceManager]::new($document.NameTable)
        $ns.AddNamespace('t', 'http://schemas.microsoft.com/windows/2004/02/mit/task')
        $principals = $document.SelectNodes('/t:Task/t:Principals/t:Principal', $ns)
        $actions = $document.SelectNodes('/t:Task/t:Actions', $ns)
        if ($principals.Count -ne 1 -or $actions.Count -ne 1) { return }
        $principal = $principals.Item(0)
        $context = $actions.Item(0).GetAttribute('Context')
        if ($context -and $context -cne $principal.GetAttribute('id')) { return }
        $users = $principal.SelectNodes('t:UserId', $ns)
        if ($users.Count -eq 1 -and !$principal.SelectSingleNode('t:GroupId', $ns)) { return $users.Item(0).InnerText }
    } catch { return }
}

function Test-OwnedTask($Task, $Expected, $Sid) {
    if ($null -eq $Task -or !$Expected.marker) { return $false }
    $definition = $Task.Definition
    if ($definition.RegistrationInfo.Source -cne "urn:kareero:campaign-worker:$($Expected.marker)" -or
        $definition.Principal.GroupId -or $definition.Principal.LogonType -ne 3 -or
        $definition.Principal.RunLevel -ne 0 -or $definition.Triggers.Count -ne 1 -or
        $definition.Actions.Count -ne 1) { return $false }
    $trigger = $definition.Triggers.Item(1)
    $action = $definition.Actions.Item(1)
    $user = $definition.Principal.UserId
    if ([string]::IsNullOrEmpty($user)) { $user = Get-RegisteredPrincipalUser $Task }
    return ((Test-TaskAccount $user $Sid) -and $trigger.Type -eq 9 -and (Test-TaskAccount $trigger.UserId $Sid) -and $trigger.Enabled -and
        !$trigger.StartBoundary -and !$trigger.EndBoundary -and !$trigger.Repetition.Interval -and
        (!$trigger.Delay -or $trigger.Delay -eq 'PT0S') -and
        $action.Type -eq 0 -and $action.Path -ceq $Expected.executable -and
        $action.Arguments -ceq $Expected.workerArgument -and
        $action.WorkingDirectory -ceq ([IO.Path]::GetDirectoryName($Expected.executable)) -and
        $definition.Settings.MultipleInstances -eq 2 -and
        $definition.Settings.ExecutionTimeLimit -ceq 'PT0S')
}

function Invoke-Launcher {
    [Console]::Error.WriteLine('input')
    $request = [Console]::In.ReadLine() | ConvertFrom-Json
    if ($request.profileIdentifier -cnotmatch '^[A-Za-z0-9._-]{1,128}$' -or
        $request.workerArgument -cne '--campaign-sign-in-worker' -or
        ($request.marker -and $request.marker -cnotmatch '^[a-f0-9-]{36}$')) {
        return 'unavailable'
    }
    [Console]::Error.WriteLine('account')
    $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    $hash = [Security.Cryptography.SHA256]::Create()
    try {
        $bytes = [Text.Encoding]::UTF8.GetBytes("$sid/$($request.profileIdentifier)")
        $key = [BitConverter]::ToString($hash.ComputeHash($bytes)).Replace('-', '').Substring(0, 24)
    } finally { $hash.Dispose() }
    $name = "Kareero Campaign Worker $key"
    [Console]::Error.WriteLine('connect')
    $service = New-Object -ComObject 'Schedule.Service'
    [void]$service.Connect()
    [Console]::Error.WriteLine('lookup')
    $folder = $service.GetFolder('')
    $task = Find-Task $folder $name
    [Console]::Error.WriteLine('ownership')
    $owned = Test-OwnedTask $task $request $sid

    if ($request.action -in 'observe', 'observe_worker') {
        if ($null -eq $task) { return 'missing' }
        if (!$owned) { return 'foreign' }
        $status = if ($task.Enabled) { 'owned' } else { 'owned_disabled' }
        if ($request.action -eq 'observe_worker') { return $status }
        try { return @{status=$status;lastResult=([long]$task.LastTaskResult -band 4294967295L)} }
        catch { return $status }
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
catch {
    $reply = 'unavailable'
    $exception = $_.Exception
    while ($null -ne $exception) {
        if ($exception.HResult -eq -2147024891) { $reply = 'access_denied'; break }
        $exception = $exception.InnerException
    }
}
[Console]::WriteLine( (ConvertTo-Json -Compress -InputObject $reply) )
