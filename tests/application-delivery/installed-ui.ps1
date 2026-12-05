[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$InstalledRoot,
    [Parameter(Mandatory)][string]$CaseFile,
    [Parameter(Mandatory)][string]$Evidence,
    [string]$Maildir,
    [switch]$FirstRunOnly,
    [switch]$FirstRunWithDocuments,
    [string]$GuiTestImage,
    [string]$GuiTestSha256,
    [switch]$DomControls,
    [switch]$SendToOwnedReceiver
)
# Interactive acceptance on an ordinary, isolated installation. Passwords and OAuth never enter this driver.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($DomControls -and !$GuiTestImage) { throw 'DOM controls require the controlled GUI test image.' }
if (-not [Environment]::UserInteractive -or [Environment]::OSVersion.Platform -ne 'Win32NT') { throw 'Interactive disposable Windows account required.' }
$caseData = Get-Content -Raw -LiteralPath $CaseFile | ConvertFrom-Json
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
if ($sid -cne $caseData.disposableUserSid) { throw 'Wrong disposable account.' }
$offline = $FirstRunOnly -or $FirstRunWithDocuments
if (($offline -and $SendToOwnedReceiver) -or ($FirstRunOnly -and $FirstRunWithDocuments)) { throw 'Select exactly one qualification.' }
$localData = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'com.ejupilabs.kareero'
if (Test-Path -LiteralPath $localData) { throw 'A fresh standard profile is required.' }
if (Test-Path -LiteralPath $Evidence) { throw 'The evidence directory must be new.' }
if (!$offline) {
    if (!$Maildir -or $caseData.controlledPosting -isnot [bool] -or !$caseData.controlledPosting -or
        $caseData.controlledRecipient -isnot [bool] -or !$caseData.controlledRecipient) { throw 'An owned posting and independent receiving mailbox are required.' }
    if ($caseData.sourceUrl -cnotmatch '^https://(job-)?boards\.greenhouse\.io/([A-Za-z0-9_-]+)/jobs/([1-9][0-9]{0,19})$' -or
        $caseData.sender -eq $caseData.recipient -or @($caseData.documents).Count -ne 2) { throw 'Case scope is invalid.' }
    $publicationHost = ([uri]$caseData.sourceUrl).Host
    $tenant, $postingId = $Matches[2], $Matches[3]
}
$desktop = Join-Path $InstalledRoot 'Kareero.exe'
$cli = Join-Path $InstalledRoot 'kareero-cli.exe'
if ($caseData.sourceRevision -cnotmatch '^[a-f0-9]{40}$') { throw 'Invalid package revision.' }
$release = Join-Path (Join-Path $InstalledRoot 'releases') $caseData.sourceRevision
$desktopPayload = Join-Path $release 'kareero.exe'
if ($GuiTestImage -and ($offline -or !$SendToOwnedReceiver -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    !$GuiTestSha256 -or (Get-FileHash -LiteralPath $GuiTestImage).Hash -ine $GuiTestSha256)) { throw 'Controlled GUI test image mismatch.' }
if ($DomControls) {
    $domWork = Get-Item -LiteralPath $env:KAREERO_QA_GUI_WORK
    $runnerTemp = Get-Item -LiteralPath $env:RUNNER_TEMP
    if (!$domWork.PSIsContainer -or ($domWork.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        $domWork.Parent.FullName -ine $runnerTemp.FullName -or !$domWork.Name.StartsWith('kareero-gui-network-')) {
        throw 'DOM controls require the isolated GUI test directory.'
    }
}
foreach ($pin in @(@($desktop,$caseData.launcherSha256), @($cli,$caseData.launcherSha256),
        @($desktopPayload,$caseData.desktopSha256), @((Join-Path $release 'kareero-cli.exe'),$caseData.cliSha256))) {
    if ($pin[1] -notmatch '^[a-f0-9]{64}$' -or (Get-FileHash -LiteralPath $pin[0]).Hash -ine $pin[1]) { throw 'Installed launcher or payload digest mismatch.' }
}
if (!$FirstRunOnly) {
    foreach ($name in $caseData.documents) {
        if ($name -ne [IO.Path]::GetFileName($name) -or !(Test-Path -LiteralPath (Join-Path (Split-Path -LiteralPath $CaseFile) $name) -PathType Leaf)) { throw 'Original document is missing.' }
    }
}
$null = [IO.Directory]::CreateDirectory($Evidence)
$binding = Join-Path $Evidence 'binding.json'
$resolved = Join-Path $Evidence 'reviewed-case.json'
if (!$FirstRunOnly) { $python = (Get-Command python -CommandType Application | Select-Object -First 1).Source }
$caseHelper = Join-Path $PSScriptRoot 'installed_campaign_case.py'
$comparator = Join-Path $PSScriptRoot 'installed_mail_acceptance.py'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -Path (Join-Path $PSScriptRoot '../windows-distribution/InstalledWindow.cs')
$probe = Join-Path $PSScriptRoot '../hosted-desktop/runner-preflight.ps1'
$seat = & { Set-StrictMode -Off; & $probe -Artifact $desktopPayload -UserNonce ([Guid]::NewGuid().ToString()) } | ConvertFrom-Json
$hostedUia = $env:GITHUB_REPOSITORY -ceq 'Ejupi-Labs/kareero-harness' -and $env:GITHUB_ACTIONS -ceq 'true' -and
    $env:RUNNER_ENVIRONMENT -ceq 'github-hosted' -and $env:RUNNER_ARCH -ceq 'ARM64' -and
    $env:GITHUB_EVENT_NAME -ceq 'workflow_dispatch' -and $env:GITHUB_RUN_ATTEMPT -ceq '1' -and
    $seat.sessionKnown -and $seat.inputDesktopOpened -and $seat.inputDesktopDefault -and $seat.sameThreadDesktop
$seatEvidence = [ordered]@{
    sessionKnown=$seat.sessionKnown; sameActiveConsole=$seat.sameActiveConsole; inputDesktopOpened=$seat.inputDesktopOpened
    inputDesktopDefault=$seat.inputDesktopDefault; sameThreadDesktop=$seat.sameThreadDesktop
    webViewRegistered=(@($seat.registeredWebViewVersions).Count -gt 0); hostedUia=$hostedUia
}
$processes = [Collections.Generic.List[object]]::new()
$launches = [Collections.Generic.List[object]]::new()
$choosers = [Collections.Generic.List[object]]::new()
$imports = [Collections.Generic.List[object]]::new()
$controlTrace = [Collections.Generic.List[object]]::new()
$domTrace = [Collections.Generic.List[object]]::new()
$domActive = $false
$domSequence = 0
$domInstance = $null
$domDirectory = $null
$launchSnapshot = $null
$ui = [System.Windows.Automation.AutomationElement]
$types = [System.Windows.Automation.ControlType]
$proc = $null
$confirmedClose = $false
$closeRequested = $false
. (Join-Path $PSScriptRoot 'installed-process-close.ps1')
if ($DomControls) { . (Join-Path $PSScriptRoot 'installed-dom-exchange.ps1') }
$observed = [ordered]@{}
$stage = 'first_launch'
$qualification = if ($FirstRunWithDocuments) { 'installed_documents' } elseif ($FirstRunOnly) { 'first_launch' } elseif ($GuiTestImage) { 'gui_with_synthetic_transport' } else { 'campaign_application' }
function Write-Receipt([string]$Name, $Receipt) {
    $destination = Join-Path $Evidence $Name
    $temporary = $destination + '.new'
    [IO.File]::WriteAllText($temporary, (ConvertTo-Json -InputObject $Receipt -Depth 5))
    if ([IO.File]::Exists($destination)) { [IO.File]::Replace($temporary,$destination,$destination + '.bak') } else { [IO.File]::Move($temporary,$destination) }
}
function Record([string]$Point) {
    $observed[$Point] = 'PASS'
    Write-Receipt 'last-checkpoint.json' ([ordered]@{stage=$Point;observed=$observed})
}
function Record-Launch([string]$Point) {
    $probeState['point'] = $Point
    $snapshot = [ordered]@{seat=$seatEvidence; launches=$launches.ToArray()}
    $serialized = $snapshot | ConvertTo-Json -Compress -Depth 5
    if ($launchSnapshot -cne $serialized) {
        Write-Receipt 'launch-checkpoint.json' $snapshot
        $script:launchSnapshot = $serialized
    }
}
function Launch {
    $script:proc = $null
    $script:confirmedClose = $false
    $script:closeRequested = $false
    $script:mainHwnd = [IntPtr]::Zero
    $first = $launches.Count -eq 0
    $probeState = [ordered]@{
        instance=$(if ($first) { 'first' } else { 'cold' })
        mode=$(if ($GuiTestImage) { 'gui_image' } else { 'installed_launcher' })
        point='start'; failure=$null; launcherExitCode=$null; payloadExitCode=$null; candidate='NOT_SEEN'
        sameSession=$null; sameUser=$null; token=$null; window=$null
        focusRequest='NOT_RUN'; foregroundAtBind=$null; binding=$null
    }
    $launches.Add($probeState)
    Record-Launch 'start'
    $session = [Diagnostics.Process]::GetCurrentProcess().SessionId
    $launcher = $null
    $candidate = $null
    $bound = [IntPtr]::Zero
    $window = $null
    $reason = 'process_start'
    try {
        if ($GuiTestImage) {
            $start = [Diagnostics.ProcessStartInfo]::new($GuiTestImage)
            $start.EnvironmentVariables['KAREERO_QA_GUI_STAGE'] = $probeState.instance
            [void]$start.EnvironmentVariables.Remove('KAREERO_QA_GUI_DOM')
            if ($DomControls) {
                $script:domSequence = 0
                $script:domInstance = $probeState.instance
                $script:domDirectory = Join-Path $domWork.FullName ('dom-' + $domInstance)
                if (Test-Path -LiteralPath $domDirectory) { throw 'Test image exchange directory already exists.' }
                $start.EnvironmentVariables['KAREERO_QA_GUI_DOM'] = '1'
            }
            $start.WorkingDirectory = $InstalledRoot
            $start.Arguments = '--ignored --exact gui_network_qualification::desktop --test-threads=1 --nocapture'
            $start.UseShellExecute = $false
            $start.CreateNoWindow = $true
            $candidate = [Diagnostics.Process]::Start($start)
            [void]$candidate.Handle
            $probeState.candidate = 'ONE_EXPECTED'
        } else {
            $launcher = Start-Process -FilePath $desktop -WorkingDirectory $InstalledRoot -PassThru
            [void]$launcher.Handle
        }
        Record-Launch 'process_started'
        $deadline = [DateTime]::UtcNow.AddSeconds(25)
        while ([DateTime]::UtcNow -lt $deadline) {
            if (!$candidate) {
                if ($launcher.HasExited) { $probeState.launcherExitCode = $launcher.ExitCode }
                $reason = 'child_enumeration'
                $children = @(Get-CimInstance Win32_Process -Filter "ParentProcessId = $($launcher.Id)" -OperationTimeoutSec 3)
                $unfiltered = $children.Count
                $children = @($children | Where-Object { $_.ExecutablePath -ieq $desktopPayload })
                $probeState.candidate = if ($children.Count -gt 1) { 'MULTIPLE_EXPECTED' } elseif ($children.Count -eq 1) { 'ONE_EXPECTED' } elseif ($unfiltered) { 'OTHER_CHILD_ONLY' } else { 'NOT_SEEN' }
                Record-Launch 'child_observed'
                if ($children.Count -gt 1) { $reason = 'multiple_payloads'; throw 'Multiple installed desktop payloads.' }
                if ($children.Count -eq 1) {
                    $reason = 'process_binding'
                    $candidate = [Diagnostics.Process]::GetProcessById($children[0].ProcessId)
                    [void]$candidate.Handle
                    $identity = Get-CimInstance Win32_Process -Filter "ProcessId = $($candidate.Id)" -OperationTimeoutSec 3
                    if ($null -eq $identity -or (Invoke-CimMethod -InputObject $identity -MethodName GetOwnerSid -OperationTimeoutSec 3).Sid -cne $sid -or
                        $identity.ParentProcessId -ne $launcher.Id) { throw 'Unexpected desktop payload owner.' }
                }
            }
            if ($candidate) {
                $reason = 'payload_lifetime'
                $candidate.Refresh()
                if ($candidate.HasExited) {
                    $probeState['payloadExitCode'] = $candidate.ExitCode
                    $reason = 'payload_exited_early'
                    throw 'Desktop payload exited early.'
                }
                if (!$proc) {
                    $reason = 'process_binding'
                    $path = if ($GuiTestImage) { $GuiTestImage } else { $desktopPayload }
                    $probeState.sameSession = $candidate.SessionId -eq $session
                    if ($candidate.Path -ine $path -or !$probeState.sameSession -or ($launcher -and $candidate.StartTime -lt $launcher.StartTime)) {
                        throw 'Unexpected desktop payload path or session.'
                    }
                    Record-Launch 'process_identity'
                    $reason = 'payload_token'
                    $token = [InstalledWindow]::ReadToken($candidate)
                    try {
                        $owner = [Security.Principal.WindowsIdentity]::new($token.DangerousGetHandle())
                        try {
                            $probeState.sameUser = $owner.User.Value -ceq $sid
                            $probeState.token = @{elevated=([HostedDesktopProbe]::TokenNumber($owner.Token,20) -ne 0)
                                integrityRid=[HostedDesktopProbe]::TokenNumber($owner.Token,25)}
                        } finally { $owner.Dispose() }
                    } finally { $token.Dispose() }
                    if (!$probeState.sameUser) { throw 'Desktop token owner differs.' }
                    $script:proc = $candidate
                    Record-Launch 'process_bound'
                }
                $reason = 'window_observation'
                $window = [InstalledWindow]::ObserveMain($proc)
                $probeState.window = [ordered]@{
                    handle=($window.Handle -ne [IntPtr]::Zero); owned=$window.Owned; visible=$window.Visible; minimized=$window.Minimized
                    topLevel=$window.TopLevel; monitor=$window.Monitor; dwmRead=$window.DwmRead; cloaked=$window.Cloaked
                    title=$(if ($window.TitleMatches) { 'MATCH' } elseif ($window.HasTitle) { 'OTHER' } else { 'UNAVAILABLE' })
                    foreground=$window.Foreground
                }
                Record-Launch 'window_observed'
                if ($window.Qualified) {
                    if (!$window.Foreground -and $hostedUia -and $probeState.focusRequest -ceq 'NOT_RUN') {
                        $reason = 'window_automation_binding'
                        $element = $ui::FromHandle($window.Handle)
                        if ($element.Current.ProcessId -ne $proc.Id -or $element.Current.NativeWindowHandle -ne $window.Handle.ToInt64() -or
                            $element.Current.IsOffscreen) { throw 'Main window UI Automation binding differs.' }
                        try { $element.SetFocus(); $probeState.focusRequest = 'RETURNED' }
                        catch { $probeState.focusRequest = 'UNAVAILABLE' }
                        Record-Launch 'focus_requested'
                    }
                    if ($window.Foreground -or $hostedUia) {
                        $bound = $window.Handle
                        break
                    }
                }
            }
            Start-Sleep -Milliseconds 125
        }
        if (!$proc -or $bound -eq [IntPtr]::Zero) {
            $reason = if (!$proc) { 'exact_payload_missing' } elseif ($window -and $window.Qualified) { 'foreground_not_observed' } else { 'visible_window_not_observed' }
            throw 'The verified desktop window is unavailable.'
        }
        if ($launcher) {
            $reason = 'launcher_exit'
            if (!$launcher.WaitForExit(5000)) { throw 'Desktop launcher did not exit.' }
            $probeState.launcherExitCode = $launcher.ExitCode
            if ($launcher.ExitCode -ne 0) { throw 'Desktop launcher exited unsuccessfully.' }
        }
        $reason = 'window_automation_binding'
        if ([InstalledWindow]::Main($proc) -ne $bound) { throw 'Bound main window changed.' }
        $root = $ui::FromHandle($bound)
        if ($root.Current.ProcessId -ne $proc.Id -or $root.Current.NativeWindowHandle -ne $bound.ToInt64() -or $root.Current.IsOffscreen) {
            throw 'Main window UI Automation binding differs.'
        }
        $probeState.foregroundAtBind = [InstalledWindow]::IsForeground($bound)
        if (!$hostedUia -and !$probeState.foregroundAtBind) { $reason = 'foreground_not_observed'; throw 'Foreground desktop window unavailable.' }
        $probeState.binding = if ($probeState.foregroundAtBind) { 'FOREGROUND' } else { 'VISIBLE_UIA' }
        $script:mainHwnd = $bound
        $launcherId = if ($launcher) { $launcher.Id } else { $null }
        $processes.Add([ordered]@{launcherPid=$launcherId;desktopPid=$proc.Id;desktopSession=$proc.SessionId;
            sameUser=$true;foregroundOwner=$probeState.foregroundAtBind;visibleUiaBound=$true
            elevated=$probeState.token.elevated;integrityRid=$probeState.token.integrityRid})
        Record-Launch 'window_bound'
    } catch {
        $original = $_
        $probeState.failure = $reason
        try { Record-Launch 'launch_failed' } catch { Write-Warning 'Launch checkpoint could not be written.' }
        throw $original
    } finally {
        if ($launcher) { $launcher.Dispose() }
    }
}
function Close-OwnedWindow {
    if (!$processes.Count -or $processes[$processes.Count - 1].desktopPid -ne $proc.Id) { throw 'Desktop payload binding unavailable.' }
    if ($closeRequested) { throw 'Normal close has already been requested.' }
    $script:closeRequested = $true
    $close = Confirm-OwnedWindowClose $proc $mainHwnd { param($handle,$id) [InstalledWindow]::HasOwner($handle,$id) }
    $processes[$processes.Count - 1]['normalClose'] = $close
    $script:confirmedClose = $true
}
function Start-ControlTrace([string]$Operation,[string]$Kind,[string]$Pattern) {
    $entry = [ordered]@{
        ordinal=$controlTrace.Count + 1; stage=$stage; operation=$Operation; kind=$Kind
        pattern=$Pattern; enabledMatches=$null; point='lookup'
    }
    $controlTrace.Add($entry)
    Write-Receipt 'control-checkpoint.json' $controlTrace.ToArray()
    return $entry
}
function Set-ControlMatch($Entry,[int]$Count) {
    if ($Entry.enabledMatches -eq $Count) { return }
    $Entry.enabledMatches = $Count
    Write-Receipt 'control-checkpoint.json' $controlTrace.ToArray()
}
function Set-ControlPoint($Entry,[string]$Point,[string]$Pattern) {
    if ($Pattern) { $Entry.pattern = $Pattern }
    $Entry.point = $Point
    Write-Receipt 'control-checkpoint.json' $controlTrace.ToArray()
}
function Read-ControlRoot {
    if ([InstalledWindow]::Main($proc) -ne $mainHwnd -or (!$hostedUia -and ![InstalledWindow]::IsForeground($mainHwnd))) {
        throw 'The verified desktop window is no longer available for UI Automation.'
    }
    $root = $ui::FromHandle($mainHwnd)
    if ($root.Current.ProcessId -ne $proc.Id -or $root.Current.IsOffscreen) { throw 'Desktop UI Automation owner changed.' }
    return $root
}
function Name-Condition([string[]]$Names,[string]$Kind) {
    $conditions = @($Names | ForEach-Object {
        [System.Windows.Automation.PropertyCondition]::new($ui::NameProperty,$_)
    })
    $nameCondition = if ($conditions.Count -eq 1) { $conditions[0] } else {
        [System.Windows.Automation.OrCondition]::new([System.Windows.Automation.Condition[]]$conditions)
    }
    $kinds = if ($Kind -eq 'Heading') { @('Text','Group') } elseif ($Kind -eq 'Option') { @('ListItem','RadioButton') } else { @($Kind) }
    $properties = @($kinds | ForEach-Object {
        [System.Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,$types::$_)
    })
    $typeCondition = if ($properties.Count -eq 1) { $properties[0] } else {
        [System.Windows.Automation.OrCondition]::new([System.Windows.Automation.Condition[]]$properties)
    }
    return [System.Windows.Automation.AndCondition]::new($nameCondition,$typeCondition)
}
function Find-Control([string[]]$Names,[string]$Kind,[int]$Timeout = 12,$Trace = $null) {
    if (!$Trace) { $Trace = Start-ControlTrace 'FIND' $Kind 'NONE' }
    $deadline = [DateTime]::UtcNow.AddSeconds($Timeout)
    $condition = Name-Condition $Names $Kind
    do {
        $root = Read-ControlRoot
        $active = @($root.FindAll([System.Windows.Automation.TreeScope]::Descendants,$condition) | Where-Object { $_.Current.IsEnabled })
        Set-ControlMatch $Trace $active.Count
        if ($Kind -in @('Heading','Text')) {
            # A heading and its text, or the polite announcer and visible feedback, can have the same name.
            $observed = @($active | Where-Object { !$_.Current.IsOffscreen })
            if ($observed.Count) {
                Set-ControlPoint $Trace 'found'
                return $observed[0]
            }
        }
        if ($active.Count -eq 1) {
            $item = $active[0]
            if ($item.Current.IsOffscreen) {
                $scroll = $null
                if ($item.TryGetCurrentPattern([System.Windows.Automation.ScrollItemPattern]::Pattern, [ref]$scroll)) { $scroll.ScrollIntoView() }
            }
            Set-ControlPoint $Trace 'found'
            return $item
        } elseif ($active.Count -gt 1 -and $Kind -notin @('Heading','Text')) {
            throw "Ambiguous $Kind control at $stage."
        }
        Start-Sleep -Milliseconds 175
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Required $Kind control missing at $stage."
}
function Invoke-Control($Item,$Trace) {
    $invoke = $Item.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
    Set-ControlPoint $Trace 'requested'
    $invoke.Invoke()
    Set-ControlPoint $Trace 'returned'
}
function Invoke-DomControl {
    param([string]$Action,[string]$Name,[string]$Value,[int]$Timeout = 12)
    if (!$DomControls -or !$domActive -or !$GuiTestImage) { throw 'DOM control mode unavailable.' }
    $script:domSequence++
    $request = @{ Directory=$domDirectory;Sequence=$domSequence;Action=$Action;Name=$Name;TimeoutMs=1000 * $Timeout }
    if ($PSBoundParameters.ContainsKey('Value')) { $request.Value = $Value }
    $trace = [ordered]@{ instance=$domInstance;seq=$domSequence;stage=$stage;action=$Action;status='requested';choice=0 }
    $domTrace.Add($trace)
    if ($proc.HasExited -or [InstalledWindow]::Main($proc) -ne $mainHwnd -or
        ![InstalledWindow]::HasOwner($mainHwnd,$proc.Id)) {
        $trace.status = 'unavailable'
        Write-Receipt 'dom-checkpoint.json' $domTrace.ToArray()
        throw 'Bound main window unavailable for the DOM request.'
    }
    Write-Receipt 'dom-checkpoint.json' $domTrace.ToArray()
    try { $reply = Invoke-InstalledDomRequest @request }
    catch {
        $trace.status = 'uncertain'
        Write-Receipt 'dom-checkpoint.json' $domTrace.ToArray()
        throw
    }
    $trace.status = $reply.status
    $trace.choice = $reply.choice
    if ('page' -cin @($reply.PSObject.Properties.Name)) { $trace.page = $reply.page }
    Write-Receipt 'dom-checkpoint.json' $domTrace.ToArray()
    if ($reply.status -cne 'done') { throw "Test image action $Action at $stage ended with $($reply.status)." }
    return $reply.choice
}
function Press([string]$Name) {
    if ($domActive) { $null = Invoke-DomControl 'press' $Name; return }
    $trace = Start-ControlTrace 'PRESS' 'Button' 'INVOKE'
    Invoke-Control (Find-Control $Name Button -Trace $trace) $trace
}
function Observe([string]$Name,[int]$Timeout = 12) {
    if ($domActive) { $null = Invoke-DomControl 'text' $Name -Timeout $Timeout; return }
    $null = Find-Control $Name Text $Timeout
}
function Observe-Heading([string]$Name,[int]$Timeout = 12) {
    if ($domActive) { $null = Invoke-DomControl 'heading' $Name -Timeout $Timeout; return }
    $null = Find-Control $Name Heading $Timeout
}
function Open-ExpectedCandidate([string]$Title,[string]$Publication) {
    if ($domActive) { $null = Invoke-DomControl 'candidate' $Title $Publication; return }
    $trace = Start-ControlTrace 'CANDIDATE_ACTION' 'Button' 'INVOKE'
    $scope = [System.Windows.Automation.TreeScope]::Descendants
    $rowKind = [System.Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,$types::ListItem)
    $titleName = [System.Windows.Automation.PropertyCondition]::new($ui::NameProperty,$Title)
    $sourceName = [System.Windows.Automation.PropertyCondition]::new($ui::NameProperty,$Publication)
    $prepare = [System.Windows.Automation.AndCondition]::new(
        [System.Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,$types::Button),
        [System.Windows.Automation.PropertyCondition]::new($ui::NameProperty,'Prepare application'))
    $deadline = [DateTime]::UtcNow.AddSeconds(12)
    do {
        $root = Read-ControlRoot
        $actions = @(foreach ($row in $root.FindAll($scope,$rowKind)) {
            $matchingTitle = $row.FindFirst($scope,$titleName)
            $matchingSource = $row.FindFirst($scope,$sourceName)
            if ($matchingTitle -and $matchingSource -and $matchingSource.Current.ControlType -ne $types::Hyperlink) {
                $row.FindAll($scope,$prepare) | Where-Object { $_.Current.IsEnabled }
            }
        })
        Set-ControlMatch $trace $actions.Count
        if ($actions.Count -gt 1) { throw 'Multiple candidate actions match the same title and publication.' }
        if ($actions.Count -eq 1) {
            $action = $actions[0]
            if ($action.Current.IsOffscreen) {
                $scroll = $null
                if ($action.TryGetCurrentPattern([System.Windows.Automation.ScrollItemPattern]::Pattern,[ref]$scroll)) { $scroll.ScrollIntoView() }
            }
            Set-ControlPoint $trace 'found'
            Invoke-Control $action $trace
            return
        }
        Start-Sleep -Milliseconds 175
    } while ([DateTime]::UtcNow -lt $deadline)
    throw 'The expected publication has no unique candidate action.'
}
function Fill([string]$Name,[string]$Value,[string]$Kind = 'Edit') {
    if ($domActive) { $null = Invoke-DomControl 'fill' $Name $Value; return }
    $pattern = if ($Kind -eq 'Spinner') { 'RANGE_VALUE' } else { 'VALUE' }
    $trace = Start-ControlTrace 'FILL' $Kind $pattern
    $item = Find-Control $Name $Kind -Trace $trace
    $range = $null
    if ($Kind -eq 'Spinner' -and $item.TryGetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern,[ref]$range)) {
        Set-ControlPoint $trace 'requested'
        $range.SetValue([double]$Value)
    } else {
        Set-ControlPoint $trace 'found' 'VALUE'
        $controlValue = $item.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
        Set-ControlPoint $trace 'requested'
        $controlValue.SetValue($Value)
    }
    Set-ControlPoint $trace 'returned'
}
function Inside-Control($Element,$Container) {
    $walker = [System.Windows.Automation.TreeWalker]::RawViewWalker
    for ($i = 0; $Element -and $i -lt 24; $i++) {
        if ($Element.Equals($Container)) { return $true }
        $Element = $walker.GetParent($Element)
    }
    return $false
}
function Select-Option([string]$Name,[string]$Option) {
    if ($domActive) { $null = Invoke-DomControl 'select' $Name $Option; return }
    $trace = Start-ControlTrace 'EXPAND' 'ComboBox' 'EXPAND_COLLAPSE'
    $control = Find-Control $Name ComboBox -Trace $trace
    $expand = $control.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern)
    if ($expand.Current.ExpandCollapseState -ne 'Collapsed') { throw 'The verified combo was not closed.' }
    Set-ControlPoint $trace 'requested'
    $expand.Expand()
    Set-ControlPoint $trace 'returned'

    $trace = Start-ControlTrace 'SELECT' 'Option' 'SELECTION_ITEM'
    $condition = Name-Condition $Option 'Option'
    $deadline = [DateTime]::UtcNow.AddSeconds(12)
    do {
        $root = Read-ControlRoot
        if (!($expand.Current.ExpandCollapseState -in @('Expanded','PartiallyExpanded'))) { throw 'The verified combo closed before selection.' }
        $eligible = @(foreach ($optionItem in $root.FindAll([System.Windows.Automation.TreeScope]::Descendants,$condition)) {
            if (!$optionItem.Current.IsEnabled -or $optionItem.Current.IsOffscreen) { continue }
            $selection = $null
            $selectable = $optionItem.TryGetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern,[ref]$selection)
            if ((Inside-Control $optionItem $control) -or ($selectable -and (Inside-Control $selection.Current.SelectionContainer $control))) {
                @{selection=$selection}
            }
        })
        Set-ControlMatch $trace $eligible.Count
        if ($eligible.Count -gt 1) { throw 'The verified combo exposes more than one enabled option with that name.' }
        if ($eligible.Count -eq 1) {
            Set-ControlPoint $trace 'found'
            if (!$eligible[0].selection) { throw 'The verified option has no selection pattern.' }
            Set-ControlPoint $trace 'requested'
            $eligible[0].selection.Select()
            Set-ControlPoint $trace 'returned'
            return
        }
        Start-Sleep -Milliseconds 175
    } while ([DateTime]::UtcNow -lt $deadline)
    throw 'The verified combo exposes no matching enabled visible option.'
}
function Check([string]$Name) {
    if ($domActive) { $null = Invoke-DomControl 'check' $Name; return }
    $trace = Start-ControlTrace 'CHECK' 'CheckBox' 'TOGGLE'
    $toggle = (Find-Control $Name CheckBox -Trace $trace).GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern)
    if ($toggle.Current.ToggleState -ne 'Off') { throw 'Unexpected previous selection.' }
    Set-ControlPoint $trace 'requested'
    $toggle.Toggle()
    Set-ControlPoint $trace 'returned'
}
function Choose-Original([string]$Path,[switch]$Cancel) {
    $scope = [System.Windows.Automation.TreeScope]
    $picker = [ordered]@{
        stage=$stage; point='choose_invocation'; failure=$null; feedback='NOT_READ'; ownedWindow=$false
        dialogClass=$false; caption=$false; recognizedDialog=$false; eligibleWindows=0
        visibleOwned=$false; foreground=$null; uia='NOT_SEEN'; action=$null; dismissalObserved=$null
    }
    $choosers.Add($picker)
    Write-Receipt 'chooser-checkpoint.json' $choosers.ToArray()
    $reason = 'choose_invocation'
    try {
        Press 'Choose a file'
        $picker.point = 'choose_returned'
        Write-Receipt 'chooser-checkpoint.json' $choosers.ToArray()
        $deadline = [DateTime]::UtcNow.AddSeconds(15)
        $dialog = $null
        $hwnd = [IntPtr]::Zero
        $reason = 'native_dialog_enumeration'
        do {
            $native = [InstalledWindow]::ObserveChooser($mainHwnd,$proc.Id)
            $picker.ownedWindow = $picker.ownedWindow -or $native.OwnedWindow
            $picker.dialogClass = $picker.dialogClass -or $native.DialogClass
            $picker.caption = $picker.caption -or $native.Caption
            $picker.recognizedDialog = $picker.recognizedDialog -or $native.RecognizedDialog
            $picker.eligibleWindows = [Math]::Max($picker.eligibleWindows,$native.Candidates.Count)
            if ($native.Candidates.Count -gt 1) {
                $reason = 'multiple_visible_dialogs'
                throw 'Multiple visible native file choosers match the installed window.'
            }
            if ($native.Candidates.Count -eq 1) {
                $hwnd = $native.Candidates[0]
                $picker.foreground = [InstalledWindow]::IsForeground($hwnd)
                if (!$picker.visibleOwned) {
                    $picker.visibleOwned = $true
                    $picker.point = 'native_window_observed'
                    Write-Receipt 'chooser-checkpoint.json' $choosers.ToArray()
                }
                try {
                    $element = $ui::FromHandle($hwnd)
                    if ($element.Current.ProcessId -eq $proc.Id -and $element.Current.NativeWindowHandle -eq $hwnd.ToInt64() -and
                        !$element.Current.IsOffscreen) {
                        $picker.uia = 'BOUND'
                        if ($hostedUia -or $picker.foreground) { $dialog = $element; break }
                    } else { $picker.uia = 'UNAVAILABLE' }
                } catch { $picker.uia = 'UNAVAILABLE' }
            }
            Start-Sleep -Milliseconds 125
        } while ([DateTime]::UtcNow -lt $deadline)
        if (!$dialog) {
            if ($picker.visibleOwned) {
                $reason = if ($picker.uia -eq 'BOUND') { 'dialog_foreground_not_observed' } else { 'dialog_uia_not_bound' }
            } elseif ($picker.recognizedDialog) {
                $reason = 'dialog_not_visible'
            } else {
                $reason = 'expected_native_dialog_missing'
            }
            $picker.point = 'dialog_unavailable'
            $picker.failure = $reason
            Write-Receipt 'chooser-checkpoint.json' $choosers.ToArray()
            $picker.feedback = Read-ChooserFeedback
            throw 'The verified native file chooser is unavailable.'
        }
        $reason = 'dialog_binding_changed'
        if (![InstalledWindow]::IsVisibleOwnedDialog($hwnd,$mainHwnd,$proc.Id) -or
            (!$hostedUia -and ![InstalledWindow]::IsForeground($hwnd))) {
            throw 'Native file chooser binding changed.'
        }
        $picker.point = 'dialog_bound'
        $picker.foreground = [InstalledWindow]::IsForeground($hwnd)
        Write-Receipt 'chooser-checkpoint.json' $choosers.ToArray()
        if (!$Cancel) {
            $reason = 'filename_lookup'
            $editKind = [System.Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,$types::Edit)
            $hostId = [System.Windows.Automation.PropertyCondition]::new($ui::AutomationIdProperty,'FileNameControlHost')
            $value = $null
            $filenameMethod = 'UNAVAILABLE'
            $deadline = [DateTime]::UtcNow.AddSeconds(3)
            do {
                try {
                    $field = @($dialog.FindAll($scope::Descendants,$editKind) | Where-Object {
                        $_.Current.IsEnabled -and !$_.Current.IsOffscreen -and $_.Current.Name.Trim().TrimEnd(':').Trim() -ceq 'File name'
                    })
                    if ($field.Count -eq 1 -and $field[0].TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern,[ref]$value)) {
                        $filenameMethod = 'UIA_NAMED_EDIT'
                        break
                    }
                    $hosts = @($dialog.FindAll($scope::Descendants,$hostId) | Where-Object { !$_.Current.IsOffscreen })
                    if ($hosts.Count -eq 1) {
                        $field = @($hosts[0].FindAll($scope::Descendants,$editKind) | Where-Object {
                            $_.Current.IsEnabled -and !$_.Current.IsOffscreen
                        })
                        if ($field.Count -eq 1 -and $field[0].TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern,[ref]$value)) {
                            $filenameMethod = 'UIA_FILENAME_HOST'
                            break
                        }
                    }
                } catch { $picker['uiaFilenameUnavailable'] = $true }
                Start-Sleep -Milliseconds 125
            } while ([DateTime]::UtcNow -lt $deadline)
            $edit = [IntPtr]::Zero
            if ($filenameMethod -ceq 'UNAVAILABLE' -and $hostedUia) {
                $edit = [InstalledWindow]::ChooserFilenameEdit($hwnd,$mainHwnd,$proc.Id)
                if ($edit -ne [IntPtr]::Zero) { $filenameMethod = 'WIN32_EDIT' }
            }
            $picker['filenameMethod'] = $filenameMethod
            $picker.point = 'filename_observed'
            Write-Receipt 'chooser-checkpoint.json' $choosers.ToArray()
            if ($filenameMethod -ceq 'UNAVAILABLE') { throw 'No verified file name control was available.' }
            if (![InstalledWindow]::IsVisibleOwnedDialog($hwnd,$mainHwnd,$proc.Id)) { throw 'Native file chooser binding changed.' }
            $reason = 'filename_write_unconfirmed'
            $picker.point = 'filename_write_requested'
            Write-Receipt 'chooser-checkpoint.json' $choosers.ToArray()
            if ($filenameMethod -ceq 'WIN32_EDIT') {
                $verified = [InstalledWindow]::SetChooserFilename($hwnd,$mainHwnd,$proc.Id,$edit,$Path)
            } else {
                $value.SetValue($Path)
                $verified = $value.Current.Value -ieq $Path
            }
            if (!$verified) { throw 'File name field did not retain the selected path.' }
            $picker.point = 'filename_verified'
            Write-Receipt 'chooser-checkpoint.json' $choosers.ToArray()
        }
        $reason = 'dialog_control_lookup'
        $id = if ($Cancel) { 2 } else { 1 }
        $label = if ($Cancel) { 'Cancel' } else { 'Open' }
        $pattern = $null
        $matches = @()
        $deadline = [DateTime]::UtcNow.AddSeconds(3)
        do {
            $nativeButton = [InstalledWindow]::ChooserButton($hwnd,$mainHwnd,$proc.Id,$id)
            try {
                $buttons = $dialog.FindAll($scope::Descendants, [System.Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,$types::Button))
                $matches = @($buttons | Where-Object {
                    $info = $_.Current
                    $info.IsEnabled -and !$info.IsOffscreen -and
                        ($info.Name.Trim().Replace('&','') -ceq $label -or
                            ($nativeButton -ne [IntPtr]::Zero -and [IntPtr]$info.NativeWindowHandle -eq $nativeButton))
                })
                if ($matches.Count -eq 1) {
                    $null = $matches[0].TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern,[ref]$pattern)
                }
            } catch { $picker['uiaButtonUnavailable'] = $true }
            if ($pattern) { break }
            Start-Sleep -Milliseconds 125
        } while ([DateTime]::UtcNow -lt $deadline)
        $picker['nativeButton'] = $nativeButton -ne [IntPtr]::Zero
        $picker['uiaButtonCount'] = [Math]::Min(2,$matches.Count)
        $picker.action = if ($pattern) { 'UIA_INVOKE' } elseif ($hostedUia -and $picker.nativeButton) { 'WIN32_BUTTON' } else { 'UNAVAILABLE' }
        $picker.point = 'button_observed'
        Write-Receipt 'chooser-checkpoint.json' $choosers.ToArray()
        if ($picker.action -ceq 'UNAVAILABLE') { throw 'No verified native chooser action was available.' }
        if (![InstalledWindow]::IsVisibleOwnedDialog($hwnd,$mainHwnd,$proc.Id)) { throw 'Native file chooser binding changed.' }
        $reason = 'dialog_action_unconfirmed'
        $picker.point = 'action_requested'
        Write-Receipt 'chooser-checkpoint.json' $choosers.ToArray()
        if ($pattern) { $pattern.Invoke() }
        else { [InstalledWindow]::ClickChooserButton($hwnd,$mainHwnd,$proc.Id,$id,$nativeButton) }
        $picker.point = if ($Cancel) { 'cancel_returned' } else { 'open_returned' }
        Write-Receipt 'chooser-checkpoint.json' $choosers.ToArray()
        $reason = 'dialog_dismissal_not_observed'
        $deadline = [DateTime]::UtcNow.AddSeconds(6)
        do {
            if (![InstalledWindow]::IsVisibleOwnedDialog($hwnd,$mainHwnd,$proc.Id)) { $picker.dismissalObserved = $true; break }
            Start-Sleep -Milliseconds 125
        } while ([DateTime]::UtcNow -lt $deadline)
        if (!$picker.dismissalObserved) { throw 'The verified file chooser did not dismiss after the single action.' }
        Write-Receipt 'chooser-checkpoint.json' $choosers.ToArray()
    } catch {
        $original = $_
        $picker.failure = $reason
        try { Write-Receipt 'chooser-checkpoint.json' $choosers.ToArray() } catch { Write-Warning 'Chooser checkpoint could not be written.' }
        throw $original
    }
}
function Read-ChooserFeedback {
    try {
        if ([InstalledWindow]::Main($proc) -ne $mainHwnd) { return 'APP_WINDOW_UNAVAILABLE' }
        $root = $ui::FromHandle($mainHwnd)
        if ($root.Current.ProcessId -ne $proc.Id -or $root.Current.IsOffscreen) { return 'APP_WINDOW_UNAVAILABLE' }
        $scope = [System.Windows.Automation.TreeScope]::Descendants
        $known = [ordered]@{
            CANCELLED_OR_UNAVAILABLE='No file was selected or the file chooser could not open.'
            CANCELLED='No file selected.'
            INSPECTION_UNAVAILABLE='The file could not be inspected. Try choosing it again.'
        }
        foreach ($kind in $known.Keys) {
            $condition = [System.Windows.Automation.PropertyCondition]::new($ui::NameProperty,$known[$kind])
            if (@($root.FindAll($scope,$condition) | Where-Object { !$_.Current.IsOffscreen }).Count) { return $kind }
        }
        $choose = [System.Windows.Automation.PropertyCondition]::new($ui::NameProperty,'Choose a file')
        $buttons = @($root.FindAll($scope,$choose) | Where-Object {
            $_.Current.ControlType -eq $types::Button -and !$_.Current.IsOffscreen
        })
        if ($buttons.Count -eq 1 -and !$buttons[0].Current.IsEnabled) { return 'CHOICE_PENDING' }
        return 'NO_KNOWN_FEEDBACK'
    } catch { return 'APP_WINDOW_UNAVAILABLE' }
}
function Import-Originals {
    foreach ($name in $caseData.documents) {
        $file = Get-Item -LiteralPath (Join-Path (Split-Path -LiteralPath $CaseFile) $name)
        $format = $file.Extension.Substring(1).ToUpperInvariant()
        $script:stage = "choose_$format"
        Choose-Original $file.FullName
        $script:stage = "review_$format"
        Observe-Heading 'Review selected file'
        $separator = [char]0x00b7
        Observe "$name $separator $format $separator $($file.Length) bytes"
        $script:stage = "import_$format"
        $receipt = [ordered]@{format=$format;point='import_requested';feedback='NOT_SEEN';savedRow=$false;checkRequested=$false;store='NOT_READ'}
        $imports.Add($receipt)
        Write-Receipt 'import-checkpoint.json' $imports.ToArray()
        try {
            Press 'Import this file'
            $receipt.point = 'import_returned'
            Write-Receipt 'import-checkpoint.json' $imports.ToArray()
            Wait-ImportedOriginal "$name $separator $format" $receipt
        } finally {
            try {
                $store = & $python -B (Join-Path $PSScriptRoot 'installed_documents.py') observe-one --profile $localData --case $CaseFile --document $name
                $receipt.store = if ($LASTEXITCODE -eq 0 -and $store -in @('EXACT','ABSENT','MISMATCH','UNAVAILABLE')) { $store } else { 'UNAVAILABLE' }
            } catch { $receipt.store = 'UNAVAILABLE' }
            Write-Receipt 'import-checkpoint.json' $imports.ToArray()
        }
        if (!$receipt.savedRow -or $receipt.store -cne 'EXACT') { throw 'Independent evidence did not confirm the imported document and library row.' }
        Record "imported_$format"
    }
}
function Has-SavedOriginal($Root,[string]$Label) {
    $name = [System.Windows.Automation.PropertyCondition]::new($ui::NameProperty,$Label)
    foreach ($row in $Root.FindAll([System.Windows.Automation.TreeScope]::Descendants,$name)) {
        if ($row.Current.ControlType -in @($types::ListItem,$types::Text)) { return $true }
    }
    return $false
}
function Read-ImportWindow {
    if ([InstalledWindow]::Main($proc) -ne $mainHwnd -or (!$hostedUia -and ![InstalledWindow]::IsForeground($mainHwnd))) {
        throw 'The verified desktop window is no longer available for the document library.'
    }
    $root = $ui::FromHandle($mainHwnd)
    if ($root.Current.ProcessId -ne $proc.Id -or $root.Current.IsOffscreen) { throw 'Document library window owner changed.' }
    return $root
}
function Wait-ImportedOriginal([string]$Label,$Receipt) {
    $scope = [System.Windows.Automation.TreeScope]::Descendants
    $known = [ordered]@{
        SAVED='Imported and saved on this device. Nothing has been sent.'
        UNCONFIRMED='The import is not confirmed. Check the same request before starting another.'
        CONFLICT='This import conflicts with the original request. Check the same import before proceeding.'
        START_UNAVAILABLE='Could not start this import. Try again.'
        CHECK_UNAVAILABLE='The check is unavailable. You can check the same request again.'
    }
    $check = [System.Windows.Automation.AndCondition]::new(
        [System.Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,$types::Button),
        [System.Windows.Automation.PropertyCondition]::new($ui::NameProperty,'Check import'))
    $deadline = [DateTime]::UtcNow.AddSeconds(25)
    do {
        $root = Read-ImportWindow
        foreach ($kind in $known.Keys) {
            $message = [System.Windows.Automation.PropertyCondition]::new($ui::NameProperty,$known[$kind])
            if ($root.FindFirst($scope,$message)) { $Receipt.feedback = $kind; break }
        }
        $Receipt.savedRow = Has-SavedOriginal $root $Label
        if ($Receipt.savedRow -or $Receipt.feedback -ceq 'START_UNAVAILABLE') { return }
        if (!$Receipt.checkRequested -and $Receipt.feedback -in @('UNCONFIRMED','CONFLICT','CHECK_UNAVAILABLE')) {
            $buttons = @($root.FindAll($scope,$check) | Where-Object { $_.Current.IsEnabled })
            if ($buttons.Count -gt 1) { throw 'Multiple controls matched the pending import check.' }
            if ($buttons.Count -eq 1) {
                $Receipt.checkRequested = $true
                $Receipt.point = 'check_requested'
                Write-Receipt 'import-checkpoint.json' $imports.ToArray()
                $trace = Start-ControlTrace 'PRESS' 'Button' 'INVOKE'
                Set-ControlMatch $trace $buttons.Count
                Set-ControlPoint $trace 'found'
                Invoke-Control $buttons[0] $trace
                $Receipt.point = 'check_returned'
                Write-Receipt 'import-checkpoint.json' $imports.ToArray()
            }
        }
        Start-Sleep -Milliseconds 175
    } while ([DateTime]::UtcNow -lt $deadline)
}
function Observe-Originals([string]$Point) {
    foreach ($name in $caseData.documents) {
        $format = [IO.Path]::GetExtension($name).Substring(1).ToUpperInvariant()
        $deadline = [DateTime]::UtcNow.AddSeconds(12)
        do {
            $saved = Has-SavedOriginal (Read-ImportWindow) "$name $([char]0x00b7) $format"
            if ($saved) { break }
            Start-Sleep -Milliseconds 175
        } while ([DateTime]::UtcNow -lt $deadline)
        if (!$saved) { throw 'The exact saved library row was unavailable.' }
    }
    $params = @('-B', (Join-Path $PSScriptRoot 'installed_documents.py'), 'observe', '--profile', $localData,
        '--case', $CaseFile, '--output', (Join-Path $Evidence "$Point.json"))
    if ($Point -eq 'cold-originals') { $params += @('--previous', (Join-Path $Evidence 'saved-originals.json')) }
    & $python @params
    if ($LASTEXITCODE) { throw 'Retained goal or original-document versions differ.' }
    Record $Point
}
function Capture([string]$Point) {
    $argsExtra = @()
    if ($GuiTestImage) { $argsExtra += @('--synthetic-receiver-envelope',(Join-Path $Maildir 'authenticated-envelope.json')) }
    & $python -B $comparator $Point --case $resolved --originals (Split-Path -LiteralPath $CaseFile) --database (Join-Path $localData 'goal-agent.sqlite3') --maildir $Maildir --evidence $Evidence @argsExtra
    if ($LASTEXITCODE) { throw "Independent receiver/native comparison failed at $Point." }
    Record $Point
}
function Goal-Session([string]$Phase) {
    $script:stage = "${Phase}_today"
    Observe-Heading 'Today'
    $script:stage = "${Phase}_open_goal"
    Press 'Open goal'
    if ($domActive) { $null = Invoke-DomControl 'goal_detail' $caseData.goalTitle }
    else { Observe-Heading $caseData.goalTitle }
    Record "${Phase}GoalOpened"
    $script:stage = "${Phase}_open_agent"
    Press 'Open agent session'
    Observe-Heading 'Agent session'
    Record "${Phase}AgentOpened"
}
$outcome = 'INCOMPLETE'
$driverFailed = $false
$cleanup = 'NOT_RUN'
try {
    Launch
    $stage = 'first_goal_controls'
    $firstPid = $proc.Id
    Press 'Create a goal'
    Fill 'Goal title' $caseData.goalTitle
    Fill 'Aim (optional)' $caseData.aim
    Press 'Save goal'
    Press 'Open goal'
    Record 'firstLaunchAndGoal'
    if ($FirstRunWithDocuments) {
        $stage = 'open_library'
        Press 'Settings'; Press 'Career documents'
        Observe 'No saved sources yet.'
        $stage = 'cancel_picker'
        Choose-Original -Cancel
        Observe 'No file was selected or the file chooser could not open.'
        Observe 'No saved sources yet.'
        & $python -B (Join-Path $PSScriptRoot 'installed_documents.py') empty --profile $localData --case $CaseFile
        if ($LASTEXITCODE) { throw 'Cancel produced a document record.' }
        Record 'cancelledEmpty'
        Import-Originals
        Observe-Originals 'saved-originals'
        $stage = 'close_first_process'
        Close-OwnedWindow
        if (!$confirmedClose) { throw 'First process exit unconfirmed.' }
        Record 'firstProcessExited'
        $stage = 'reopen_goal'
        Launch
        if ($proc.Id -eq $firstPid) { throw 'Distinct process identity unconfirmed.' }
        Press 'Open goal'; Observe-Heading $caseData.goalTitle; Record 'reopenedGoal'
        $stage = 'reopen_library'
        Press 'Settings'; Press 'Career documents'
        Observe-Originals 'cold-originals'
        $outcome = 'PASS'
        return
    }
    if ($FirstRunOnly) {
        $stage = 'reopen_goal'
        Close-OwnedWindow; Launch; Press 'Open goal'
        Observe-Heading $caseData.goalTitle
        $observed.reopenedGoal = 'PASS'
        $outcome = 'PASS'
        return
    }
    $stage = 'confirm_contribution'
    Press 'Back to Today'; Press 'Career profile'; Press 'Add a fact'
    $contribution = "I have experience with $($caseData.skill)."
    Fill 'What did you do?' $contribution
    Fill 'Source reference' $caseData.skillSource
    Press 'Review fact'; Press 'Confirm and save'; Press 'Back to Today'
    $stage = 'import_originals'
    Press 'Settings'; Press 'Career documents'; Import-Originals
    if (!$GuiTestImage) {
        $stage = 'open_connection_settings'
        Press 'Back'; Press 'Connections'
        Observe-Heading 'AI and Gmail connections'
        $null = Read-Host 'Connect the dedicated test Gmail and API accounts using their normal prompts, remain in Connections, then press Enter'
        $stage = 'leave_connection_settings'
        Press 'Back to Settings'
    }
    $stage = 'return_to_today'
    $domActive = [bool]$DomControls
    Press 'Today'
    Goal-Session 'research'
    $stage = 'choose_search_source'
    Press 'Choose a source'
    $stage = 'open_online_search'
    Press 'Search online'
    Observe-Heading 'Search online'
    Record 'onlineSearchOpened'
    $stage = 'campaign_search'
    Fill 'Search query' $caseData.query
    Fill 'Limit to domains (optional, comma separated)' $publicationHost
    Select-Option 'Discovery connection' $caseData.model
    Fill 'Maximum leads per run' '1' Spinner
    Check 'Automatically process supported official postings after each search'
    Check 'Assess vacancies against my criteria'
    Select-Option 'Compare' 'Skill or experience'
    Fill 'Skill to compare with your contributions' $caseData.skill
    Check "$contribution $([char]0x2014) $($caseData.skillSource)"
    $stage = 'review_search'
    Press 'Review search'
    Observe-Heading 'Review online search'
    $stage = 'authorize_search'
    Press 'Authorize campaign'
    $stage = 'run_search_once'
    Press 'Run due search'
    Observe-Heading 'Assessment complete' 100
    & $python -B $caseHelper campaign --case $CaseFile --cli $cli --binding $binding
    if ($LASTEXITCODE) { throw 'The native result did not have the one expected eligible source and published recipient.' }
    Record 'discoveryThroughShortlist'
    $stage = 'campaign_packet'
    $candidate = Get-Content -Raw -LiteralPath $binding | ConvertFrom-Json
    Open-ExpectedCandidate $candidate.candidateTitle $caseData.sourceUrl
    Observe-Heading 'Campaign document packet'
    $openDocuments = 'Review documents for this vacancy'
    $reviewAdoption = 'Review adoption of this vacancy'
    if ($domActive) {
        $needsAdoption = (Invoke-DomControl 'choice' $openDocuments $reviewAdoption) -eq 2
    } else {
        $trace = Start-ControlTrace 'PACKET_ACTION' 'Button' 'INVOKE'
        $packetAction = Find-Control @($openDocuments,$reviewAdoption) Button -Trace $trace
        $needsAdoption = $packetAction.Current.Name -ceq $reviewAdoption
        Invoke-Control $packetAction $trace
    }
    if ($needsAdoption) {
        Press 'Approve adoption'
        Press 'Review documents for this vacancy'
    }
    Observe-Heading 'Prepare documents'
    $stage = 'select_packet_originals'
    $formats = @('PDF','DOCX')
    $roles = @('CV','Cover letter')
    for ($i = 0; $i -lt 2; $i++) {
        $name = $caseData.documents[$i]
        Check ($name + ' · ' + $formats[$i])
        Select-Option ("Use $name as") $roles[$i]
    }
    $stage = 'review_packet'
    Press 'Review selected documents'; Observe-Heading 'Review your packet'
    Observe ("Verified source: greenhouse · $tenant · Posting reference: $postingId")
    $stage = 'save_packet'
    Press 'Save this packet'; Observe-Heading 'Saved packet'
    & $python -B $caseHelper packet --case $CaseFile --binding $binding --packet-database (Join-Path $localData 'campaign-document-packets.sqlite3') --resolved-case $resolved
    if ($LASTEXITCODE) { throw 'Could not confirm the saved packet and publication.' }
    Record 'savedPacket'
    $stage = 'application_channels'
    Press 'Review application channels'; Press 'Review with Gmail'
    $stage = 'gmail_form'
    Select-Option 'Gmail account' $caseData.sender
    Fill 'Application email published on the vacancy' $caseData.recipient
    Fill 'Subject' $caseData.subject; Fill 'Message' $caseData.body
    $stage = 'review_application'
    Press 'Review application'; Observe 'Ready for review'
    Capture 'review'
    $stage = 'individual_approval'
    Press 'Approve this application'; Observe 'Approved to send'
    Capture 'approved'
    if (!$SendToOwnedReceiver) { throw 'Execution ended after individual approval.' }
    $stage = 'send_once'
    Press 'Send approved application'
    Observe 'Gmail accepted the application' 45
    if (!$GuiTestImage) { $null = Read-Host 'Wait for the independent dedicated receiver sync to complete, then press Enter' }
    Capture 'sent'
    $stage = 'close_delivery_window'
    Close-OwnedWindow
    $stage = 'launch_cold'
    Launch
    Goal-Session 'cold'
    $stage = 'cold_readback'
    Observe 'Gmail accepted the application'; Capture 'cold'
    $outcome = 'PASS'
} catch {
    $driverFailed = $true
    throw
} finally {
    try {
        if ($confirmedClose) { $cleanup = 'NORMAL_CLOSE' }
        elseif ($closeRequested) { $cleanup = 'CLOSE_UNCONFIRMED' }
        elseif ($proc -and $mainHwnd -ne [IntPtr]::Zero -and $processes.Count -and $processes[$processes.Count - 1].desktopPid -eq $proc.Id) {
            Close-OwnedWindow
            $cleanup = 'NORMAL_CLOSE'
        } elseif ($launches.Count) { $cleanup = 'NO_BOUND_WINDOW' }
    } catch {
        $cleanup = 'CLOSE_UNCONFIRMED'
        $outcome = 'INCOMPLETE'
        if (!$driverFailed) { throw }
    } finally {
        Write-Receipt 'installed-ui.json' ([ordered]@{
            qualification=$qualification;outcome=$outcome;stage=$stage;observed=$observed;processes=$processes.ToArray()
            runnerToken=@{elevated=$seat.runnerElevated;integrityRid=$seat.runnerIntegrityRid}
            seat=$seatEvidence; launches=$launches.ToArray(); choosers=$choosers.ToArray(); imports=$imports.ToArray()
            controls=$controlTrace.ToArray(); cleanup=$cleanup
            controlMode=$(if ($DomControls) { 'uia_then_dom' } else { 'uia' }); domControls=$domTrace.ToArray()
        })
    }
}
