[CmdletBinding(DefaultParameterSetName='Parent')]
param(
    [Parameter(Mandatory,ParameterSetName='Parent')][string]$Cli,
    [Parameter(Mandatory,ParameterSetName='Parent')][string]$Payload,
    [Parameter(Mandatory,ParameterSetName='Parent')][string]$ExpectedSid,
    [Parameter(Mandatory,ParameterSetName='Parent')][string]$TaskName,
    [Parameter(Mandatory,ParameterSetName='Parent')][long]$Revision,
    [Parameter(Mandatory,ParameterSetName='Child')][string]$Request
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'worker_task_properties.ps1')

function Readback-Error($Exception) {
    $codes = while ($Exception) { $Exception.HResult; $Exception = $Exception.InnerException }
    if (-2147024891 -in $codes) { return 'access_denied' }
    if (-2147024894 -in $codes -or -2147024893 -in $codes) { return 'missing' }
    if (-2147023174 -in $codes -or -2147023834 -in $codes) { return 'service_unavailable' }
    return 'failed'
}
function Open-ReadOnly([string]$Path) {
    try {
        $leaf = Get-Item -LiteralPath $Path
        if ($leaf.PSIsContainer -or ($leaf.Attributes -band [IO.FileAttributes]::ReparsePoint)) { return 'identity_unverified' }
        $file = [IO.File]::Open($Path,[IO.FileMode]::Open,[IO.FileAccess]::Read,
            [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete)
        $file.Dispose()
        return 'readable'
    } catch [System.Management.Automation.ItemNotFoundException] { return 'missing' }
    catch { return Readback-Error $_.Exception }
}
function Read-Launcher([string]$Path,[string]$Action,[long]$ExpectedRevision) {
    $result = @{outcome='failed'}
    $body = @{version=1;action=$Action}
    if ($Action -ceq 'review') { $body.pollSeconds = 2 }
    $start = [Diagnostics.ProcessStartInfo]::new($Path)
    foreach ($arg in @('campaign','launcher')) { $start.ArgumentList.Add($arg) }
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $process = $null
    try {
        $process = [Diagnostics.Process]::Start($start)
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        $process.StandardInput.WriteLine(($body | ConvertTo-Json -Compress))
        $process.StandardInput.Close()
        if (!$process.WaitForExit(8000)) {
            $process.Kill($true)
            [void]$process.WaitForExit(2000)
            return @{outcome='timeout'}
        }
        $result.exitCode = $process.ExitCode
        if (!$stdout.Wait(1000) -or !$stderr.Wait(1000) -or $stdout.Result.Length -gt 16384) { return $result }
        $reply = $stdout.Result | ConvertFrom-Json -AsHashtable
        if ($reply.version -ne 1) { return $result }
        if ($result.exitCode -ne 0) {
            if ($reply.status -cin @('installation_unavailable','scheduler_unavailable','store_unavailable','foreign_registration',
                'invalid_request','stale_review','stale_revision','busy','platform_unsupported')) { $result.nativeStatus = $reply.status }
        } elseif ($Action -ceq 'review' -and $reply.status -ceq 'reviewed') {
            $result.outcome = 'read'
            $result.sameRevision = $reply.review.expectedRevision -eq $ExpectedRevision
            $result.currentRelease = $reply.review.installedRevision -ceq '912972c69621b158489f9f5fe29d9492d37b316a'
        } elseif ($Action -ceq 'status' -and $reply.status -ceq 'state') {
            $result.outcome = 'read'
            $result.sameRevision = $reply.launcher.revision -eq $ExpectedRevision
            if ($reply.launcher.registration -cin @('owned','owned_disabled','missing','foreign','unavailable')) {
                $result.registration = $reply.launcher.registration
            }
            $result.currentRelease = $reply.launcher.installedReleaseCurrent -eq $true
            $result.configured = $reply.launcher.configured -eq $true
            $result.running = $reply.launcher.running -eq $true
        }
        return $result
    } catch { return $result }
    finally { if ($process) { $process.Dispose() } }
}

function Read-ProductTask($InputData,$Identity) {
    $result = @{point='connect';outcome='failed'}
    try {
        $service = New-Object -ComObject 'Schedule.Service'
        [void]$service.Connect()
        $result.point = 'folder'
        $folder = $service.GetFolder('\')
        $result.point = 'get_task'
        $task = $folder.GetTask($InputData.productTask)
        $result.point = 'definition'
        $definition = $task.Definition
        $result.properties = Get-WorkerTaskProperties $task (Read-ExpectedWorkerRegistration) $Identity.User.Value $Identity.Name $InputData.payload $definition
        $result.point = 'xml'
        $xml = $task.Xml
        $result.outcome = if ($xml -is [string] -and $xml.Length -gt 0) { 'read' } else { 'failed' }
    } catch { $result.outcome = Readback-Error $_.Exception }
    return $result
}
function Run-Child([string]$RequestPath) {
    $item = Get-Item -LiteralPath $RequestPath
    if ($item.Length -gt 8192 -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Unbound probe request.' }
    $inputData = Get-Content -Raw -LiteralPath $RequestPath | ConvertFrom-Json
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $session = [Diagnostics.Process]::GetCurrentProcess().SessionId
    $programs = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'Programs/Kareero'
    $release = Join-Path $programs 'releases/912972c69621b158489f9f5fe29d9492d37b316a'
    $nameBytes = [Text.Encoding]::UTF8.GetBytes($identity.User.Value + '/com.ejupilabs.kareero')
    $expectedTask = 'Kareero Campaign Worker ' + [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($nameBytes)).Substring(0,24)
    if ($item.Name -cne 'request.json' -or $item.Directory.Name -cnotmatch '^[a-f0-9]{32}$' -or
        $item.Directory.Name -cne $inputData.nonce -or ($item.Directory.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        $inputData.cli -ine (Join-Path $programs 'kareero-cli.exe') -or
        $inputData.payload -ine (Join-Path $release 'kareero.exe') -or $inputData.productTask -cne $expectedTask) {
        throw 'Unbound stock probe request.'
    }
    $token = & (Join-Path $PSScriptRoot '../hosted-desktop/runner-preflight.ps1') -Artifact $inputData.payload -UserNonce $inputData.nonce |
        ConvertFrom-Json
    $result = [ordered]@{
        schema='worker-limited-readback-v1'; sameUser=$identity.User.Value -ceq $inputData.sid
        sameSession=$session -eq $inputData.session; elevated=$token.runnerElevated; integrityRid=$token.runnerIntegrityRid
    }
    if ($result.sameUser -and $result.sameSession -and $session -gt 0 -and
        $result.elevated -eq $false -and $result.integrityRid -eq 8192) {
        $result.review = Read-Launcher $inputData.cli 'review' $inputData.revision
        $result.status = Read-Launcher $inputData.cli 'status' $inputData.revision
        $result.task = Read-ProductTask $inputData $identity
        $root = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'com.ejupilabs.kareero'
        try {
            $rootItem = Get-Item -LiteralPath $root
            if ($rootItem.PSIsContainer -and !($rootItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
                $result.stateRead = Open-ReadOnly (Join-Path $root 'campaign-launcher.json')
                $result.controlRead = Open-ReadOnly (Join-Path $root 'campaign-launcher-control.lock')
            } else { $result.stateRead = $result.controlRead = 'identity_unverified' }
        } catch { $result.stateRead = $result.controlRead = Readback-Error $_.Exception }
    }
    $temporary = Join-Path $item.DirectoryName 'reply.tmp'
    [IO.File]::WriteAllText($temporary,($result | ConvertTo-Json -Compress -Depth 6))
    [IO.File]::Move($temporary,(Join-Path $item.DirectoryName 'reply.json'))
}
if ($PSCmdlet.ParameterSetName -ceq 'Child') { Run-Child $Request; return }

if ($env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or $env:RUNNER_OS -cne 'Windows' -or $env:RUNNER_ARCH -cne 'ARM64' -or
    $env:GITHUB_EVENT_NAME -cne 'workflow_dispatch' -or $env:GITHUB_RUN_ATTEMPT -cne '1' -or
    $TaskName -cnotmatch '^Kareero Campaign Worker [A-F0-9]{24}$') { throw 'Fresh hosted worker diagnostic required.' }
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$session = [Diagnostics.Process]::GetCurrentProcess().SessionId
if ($identity.User.Value -cne $ExpectedSid -or $session -le 0) { throw 'Unexpected probe context.' }
$token = & (Join-Path $PSScriptRoot '../hosted-desktop/runner-preflight.ps1') -Artifact $Payload -UserNonce ([guid]::NewGuid().ToString()) |
    ConvertFrom-Json
if (!$token.sessionKnown -or !$token.sameActiveConsole -or !$token.runnerElevated) { throw 'Elevated interactive baseline required.' }
$nonce = [guid]::NewGuid().ToString('N')
$name = 'Kareero QA Worker Readback ' + $nonce
$marker = 'urn:kareero:qa:worker-readback:' + $nonce
$scratch = Join-Path $env:RUNNER_TEMP $nonce
$parent = Get-Item -LiteralPath $env:RUNNER_TEMP
if (!$parent.PSIsContainer -or ($parent.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Unexpected scratch root.' }
if (Test-Path -LiteralPath $scratch) { throw 'Readback scratch already exists.' }
[void][IO.Directory]::CreateDirectory($scratch)
$requestPath = Join-Path $scratch 'request.json'
$replyPath = Join-Path $scratch 'reply.json'
[IO.File]::WriteAllText($requestPath,(@{
    nonce=$nonce; sid=$ExpectedSid; session=$session; cli=$Cli; payload=$Payload; productTask=$TaskName; revision=$Revision
} | ConvertTo-Json -Compress))
$shell = (Get-Process -Id $PID).Path
$arguments = '-NoProfile -NonInteractive -File "' + $PSCommandPath + '" -Request "' + $requestPath + '"'
$report = [ordered]@{point='connect';outcome='failed';cleanup='NOT_RUN'}
$folder = $null
$attempted = $false
function Find-OwnReadback {
    try { return $folder.GetTask($name) }
    catch { if ((Readback-Error $_.Exception) -ne 'missing') { throw } }
}
function Match-OwnReadback($Task) {
    $definition = $Task.Definition
    return ($definition.RegistrationInfo.Source -ceq $marker -and $definition.Triggers.Count -eq 0 -and
        $definition.Actions.Count -eq 1 -and $definition.Actions.Item(1).Path -ieq $shell -and
        $definition.Actions.Item(1).Arguments -ceq $arguments -and $definition.Actions.Item(1).WorkingDirectory -ieq $scratch)
}
try {
    $service = New-Object -ComObject 'Schedule.Service'
    [void]$service.Connect()
    $folder = $service.GetFolder('\')
    $report.point = 'register'
    if (Find-OwnReadback) { throw 'Readback task already exists.' }
    $definition = $service.NewTask(0)
    $definition.RegistrationInfo.Source = $marker
    $definition.Principal.UserId = $ExpectedSid
    $definition.Principal.LogonType = 3
    $definition.Principal.RunLevel = 0
    $definition.Settings.AllowDemandStart = $true
    $definition.Settings.DisallowStartIfOnBatteries = $false
    $definition.Settings.StopIfGoingOnBatteries = $false
    $definition.Settings.ExecutionTimeLimit = 'PT30S'
    $definition.Settings.MultipleInstances = 2
    $action = $definition.Actions.Create(0)
    $action.Path = $shell
    $action.Arguments = $arguments
    $action.WorkingDirectory = $scratch
    $attempted = $true
    $task = $folder.RegisterTaskDefinition($name,$definition,2,$ExpectedSid,$null,3,$null)
    $report.point = 'start'
    if (!(Match-OwnReadback $task) -or $task.Definition.Principal.RunLevel -ne 0 -or
        $task.Definition.Principal.LogonType -ne 3) { throw 'Unbound readback registration.' }
    [void]$task.Run($null)
    $report.point = 'reply'
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while (!(Test-Path -LiteralPath $replyPath -PathType Leaf) -and $clock.ElapsedMilliseconds -lt 34000) {
        Start-Sleep -Milliseconds 150
    }
    if (!(Test-Path -LiteralPath $replyPath -PathType Leaf)) { $report.outcome = 'timeout' }
    else {
        $item = Get-Item -LiteralPath $replyPath
        if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $item.Length -gt 8192) { throw 'Unbound readback reply.' }
        $reply = Get-Content -Raw -LiteralPath $replyPath | ConvertFrom-Json -AsHashtable
        if ($reply.schema -cne 'worker-limited-readback-v1') { throw 'Unknown readback schema.' }
        $report.child = $reply
        $report.outcome = 'observed'
    }
} catch { $report.outcome = Readback-Error $_.Exception }
finally {
    if ($attempted) {
        $report.cleanup = 'INCOMPLETE'
        try {
            $task = Find-OwnReadback
            if ($task) {
                if (!(Match-OwnReadback $task)) { throw 'Readback task was replaced.' }
                if ($task.State -in @(2,4)) {
                    [void]$task.Stop(0)
                    $clock = [Diagnostics.Stopwatch]::StartNew()
                    do { Start-Sleep -Milliseconds 100; $task = Find-OwnReadback }
                    while ($task -and $task.State -in @(2,4) -and $clock.ElapsedMilliseconds -lt 3500)
                    if ($task -and (!(Match-OwnReadback $task) -or $task.State -in @(2,4))) { throw 'Readback task still pending.' }
                }
                if ($task) { $folder.DeleteTask($name,0) }
            }
            if (Find-OwnReadback) { throw 'Readback task still present.' }
            $report.cleanup = 'PASS'
        } catch { $report.cleanup = 'INCOMPLETE' }
    }
}
[Console]::WriteLine(($report | ConvertTo-Json -Compress -Depth 7))
