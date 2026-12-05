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
    [switch]$SendToOwnedReceiver
)
# Interactive acceptance on an ordinary, isolated installation. Passwords and OAuth never enter this driver.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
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
Add-Type -Namespace KareeroAcceptance -Name Dialog -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("user32")] public static extern System.IntPtr GetForegroundWindow();
[System.Runtime.InteropServices.DllImport("user32")] public static extern System.IntPtr GetWindow(System.IntPtr hwnd, uint command);
'@
$probe = Join-Path $PSScriptRoot '../hosted-desktop/runner-preflight.ps1'
$seat = & { Set-StrictMode -Off; & $probe -Artifact $desktopPayload -UserNonce ([Guid]::NewGuid().ToString()) } | ConvertFrom-Json
$processes = [Collections.Generic.List[object]]::new()
$ui = [System.Windows.Automation.AutomationElement]
$types = [System.Windows.Automation.ControlType]
$proc = $null
$confirmedClose = $false
. (Join-Path $PSScriptRoot 'installed-process-close.ps1')
$observed = [ordered]@{}
$stage = 'first_launch'
$qualification = if ($FirstRunWithDocuments) { 'installed_documents' } elseif ($FirstRunOnly) { 'first_launch' } elseif ($GuiTestImage) { 'gui_with_synthetic_transport' } else { 'campaign_application' }
function Write-Receipt([string]$Name, $Receipt) {
    $destination = Join-Path $Evidence $Name
    $temporary = $destination + '.new'
    [IO.File]::WriteAllText($temporary, ($Receipt | ConvertTo-Json -Depth 5))
    if ([IO.File]::Exists($destination)) { [IO.File]::Replace($temporary,$destination,$destination + '.bak') } else { [IO.File]::Move($temporary,$destination) }
}
function Record([string]$Point) {
    $observed[$Point] = 'PASS'
    Write-Receipt 'last-checkpoint.json' ([ordered]@{stage=$Point;observed=$observed})
}
function Launch {
    $script:proc = $null
    $script:confirmedClose = $false
    $script:mainHwnd = [IntPtr]::Zero
    $born = [DateTime]::UtcNow
    $launcher = $null
    if ($GuiTestImage) {
        $env:KAREERO_QA_GUI_STAGE = if ($processes.Count -eq 0) { 'first' } else { 'cold' }
        $start = [Diagnostics.ProcessStartInfo]::new($GuiTestImage)
        $start.WorkingDirectory = $InstalledRoot
        $start.Arguments = '--ignored --exact gui_network_qualification::desktop --test-threads=1 --nocapture'
        $start.UseShellExecute = $false
        $start.CreateNoWindow = $true
        $script:proc = [Diagnostics.Process]::Start($start)
        [void]$proc.Handle
        if ($proc.Path -ine $GuiTestImage -or $proc.SessionId -ne [Diagnostics.Process]::GetCurrentProcess().SessionId) { throw 'Unexpected GUI test image.' }
    } else {
        $launcher = Start-Process -FilePath $desktop -WorkingDirectory $InstalledRoot -PassThru
        [void]$launcher.Handle
    }
    $deadline = [DateTime]::UtcNow.AddSeconds(25)
    try {
        while ([DateTime]::UtcNow -lt $deadline) {
            if (!$proc) {
                $children = @(Get-CimInstance Win32_Process -Filter "ParentProcessId = $($launcher.Id)" -OperationTimeoutSec 3 | Where-Object { $_.ExecutablePath -ieq $desktopPayload })
                if ($children.Count -gt 1) { throw 'Multiple installed desktop payloads.' }
                if ($children.Count -eq 1) {
                    $candidate = [Diagnostics.Process]::GetProcessById($children[0].ProcessId)
                    [void]$candidate.Handle
                    $identity = Get-CimInstance Win32_Process -Filter "ProcessId = $($candidate.Id)" -OperationTimeoutSec 3
                    if ($null -eq $identity -or (Invoke-CimMethod -InputObject $identity -MethodName GetOwnerSid -OperationTimeoutSec 3).Sid -cne $sid -or
                        $candidate.SessionId -ne [Diagnostics.Process]::GetCurrentProcess().SessionId -or
                        $identity.ParentProcessId -ne $launcher.Id -or $candidate.Path -ine $desktopPayload -or
                        $candidate.StartTime.ToUniversalTime() -lt $born) { throw 'Unexpected desktop payload owner.' }
                    $script:proc = $candidate
                }
            }
            if ($proc) {
                $proc.Refresh()
                if ($proc.HasExited) { throw 'Desktop payload exited early.' }
                $script:mainHwnd = [InstalledWindow]::ForegroundMain($proc)
                if ($mainHwnd -ne [IntPtr]::Zero) { break }
            }
            Start-Sleep -Milliseconds 125
        }
        if (!$proc -or $mainHwnd -eq [IntPtr]::Zero -or ($launcher -and (!$launcher.WaitForExit(5000) -or $launcher.ExitCode -ne 0))) { throw 'Foreground desktop window unavailable.' }
        $token = [InstalledWindow]::ReadToken($proc)
        try {
            $identity = [Security.Principal.WindowsIdentity]::new($token.DangerousGetHandle())
            try {
                if ($identity.User.Value -cne $sid) { throw 'Desktop token owner differs.' }
                $launcherId = if ($launcher) { $launcher.Id } else { $null }
                $processes.Add([ordered]@{launcherPid=$launcherId;desktopPid=$proc.Id;desktopSession=$proc.SessionId;
                    sameUser=$true;foregroundOwner=$true;elevated=([HostedDesktopProbe]::TokenNumber($identity.Token,20) -ne 0);
                    integrityRid=[HostedDesktopProbe]::TokenNumber($identity.Token,25)})
            } finally { $identity.Dispose() }
        } finally { $token.Dispose() }
    } finally {
        if ($launcher) { $launcher.Dispose() }
    }
}
function Close-OwnedWindow {
    if (!$processes.Count -or $processes[$processes.Count - 1].desktopPid -ne $proc.Id) { throw 'Desktop payload binding unavailable.' }
    $close = Confirm-OwnedWindowClose $proc $mainHwnd { param($handle,$id) [InstalledWindow]::HasOwner($handle,$id) }
    $processes[$processes.Count - 1]['normalClose'] = $close
    $script:confirmedClose = $true
}
function Find-Control([string]$Name,[string]$Kind,[int]$Timeout = 12) {
    $deadline = [DateTime]::UtcNow.AddSeconds($Timeout)
    $nameCondition = [System.Windows.Automation.PropertyCondition]::new($ui::NameProperty,$Name)
    $typeCondition = [System.Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,$types::$Kind)
    $condition = [System.Windows.Automation.AndCondition]::new($nameCondition,$typeCondition)
    do {
        $root = $ui::FromHandle($mainHwnd)
        $found = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants,$condition)
        $active = @($found | Where-Object { $_.Current.IsEnabled })
        if ($active.Count -gt 1 -and $Kind -eq 'Text') {
            # The polite announcer may repeat the exact visible feedback.
            $onscreen = @($active | Where-Object { !$_.Current.IsOffscreen })
            if ($onscreen.Count) { return $onscreen[0] }
        }
        if ($active.Count -eq 1) {
            $item = $active[0]
            if ($item.Current.IsOffscreen) {
                $scroll = $null
                if ($item.TryGetCurrentPattern([System.Windows.Automation.ScrollItemPattern]::Pattern, [ref]$scroll)) { $scroll.ScrollIntoView() }
            }
            return $item
        }
        if ($active.Count -gt 1) { throw "Ambiguous $Kind control at $stage." }
        Start-Sleep -Milliseconds 175
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Required $Kind control missing at $stage."
}
function Press([string]$Name) {
    $item = Find-Control $Name Button
    $item.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}
function Observe([string]$Name) { $null = Find-Control $Name Text }
function Fill([string]$Name,[string]$Value,[string]$Kind = 'Edit') {
    $item = Find-Control $Name $Kind
    if ($Kind -eq 'Spinner') {
        $range = $null
        if ($item.TryGetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern,[ref]$range)) {
            $range.SetValue([double]$Value)
            return
        }
    }
    $item.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($Value)
}
function Select-Option([string]$Name,[string]$Option) {
    $control = Find-Control $Name ComboBox
    $control.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
    $item = Find-Control $Option ListItem
    $item.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
}
function Check([string]$Name) {
    $toggle = (Find-Control $Name CheckBox).GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern)
    if ($toggle.Current.ToggleState -ne 'Off') { throw 'Unexpected previous selection.' }
    $toggle.Toggle()
}
function Choose-Original([string]$Path,[switch]$Cancel) {
    $scope = [System.Windows.Automation.TreeScope]
    $owner = [System.Windows.Automation.PropertyCondition]::new($ui::ProcessIdProperty,$proc.Id)
    $class = [System.Windows.Automation.PropertyCondition]::new($ui::ClassNameProperty,'#32770')
    $title = [System.Windows.Automation.PropertyCondition]::new($ui::NameProperty,'Choose a career document')
    $condition = [System.Windows.Automation.AndCondition]::new($owner,[System.Windows.Automation.AndCondition]::new($class,$title))
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    do {
        $dialogs = $ui::RootElement.FindAll($scope::Children,$condition)
        if ($dialogs.Count -eq 1) {
            $hwnd = [IntPtr]$dialogs[0].Current.NativeWindowHandle
            if ([KareeroAcceptance.Dialog]::GetForegroundWindow() -eq $hwnd -and [KareeroAcceptance.Dialog]::GetWindow($hwnd,4) -eq $mainHwnd) { break }
        }
        Start-Sleep -Milliseconds 125
    } while ([DateTime]::UtcNow -lt $deadline)
    if ($dialogs.Count -ne 1 -or [KareeroAcceptance.Dialog]::GetForegroundWindow() -ne $hwnd -or
        [KareeroAcceptance.Dialog]::GetWindow($hwnd,4) -ne $mainHwnd) { throw 'Expected the foreground file chooser owned by the installed window.' }
    $dialog = $dialogs[0]
    $buttons = $dialog.FindAll($scope::Descendants, [System.Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,$types::Button))
    if ($Cancel) {
        $dismiss = @($buttons | Where-Object { $_.Current.AutomationId -ceq '2' -and $_.Current.Name -ceq 'Cancel' -and $_.Current.IsEnabled })
        if ($dismiss.Count -ne 1) { throw 'Native Cancel control unavailable.' }
        $dismiss[0].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
        return
    }
    $edits = $dialog.FindAll($scope::Descendants, [System.Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,$types::Edit))
    $field = @($edits | Where-Object { $_.Current.Name.TrimEnd(':') -ceq 'File name' })
    if ($field.Count -ne 1) { throw 'File name field unavailable in the English QA account.' }
    $field[0].GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($Path)
    $confirm = @($buttons | Where-Object { $_.Current.AutomationId -ceq '1' -and $_.Current.IsEnabled })
    if ($confirm.Count -ne 1) { throw 'Native file-open control unavailable.' }
    $confirm[0].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}
function Import-Originals {
    foreach ($name in $caseData.documents) {
        $file = Get-Item -LiteralPath (Join-Path (Split-Path -LiteralPath $CaseFile) $name)
        $format = $file.Extension.Substring(1).ToUpperInvariant()
        $script:stage = "choose_$format"
        Press 'Choose a file'
        Choose-Original $file.FullName
        $script:stage = "review_$format"
        Observe 'Review selected file'
        $separator = [char]0x00b7
        Observe "$name $separator $format $separator $($file.Length) bytes"
        $script:stage = "import_$format"
        Press 'Import this file'
        Observe 'Imported and saved on this device. Nothing has been sent.'
        Observe "$name $separator $format"
        Record "imported_$format"
    }
}
function Observe-Originals([string]$Point) {
    foreach ($name in $caseData.documents) {
        $format = [IO.Path]::GetExtension($name).Substring(1).ToUpperInvariant()
        Observe "$name $([char]0x00b7) $format"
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
function Goal-Session { Press 'Open goal'; Press 'Open agent session' }
$outcome = 'INCOMPLETE'
try {
    Launch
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
        Press 'Choose a file'; Choose-Original -Cancel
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
        Press 'Open goal'; Observe $caseData.goalTitle; Record 'reopenedGoal'
        $stage = 'reopen_library'
        Press 'Settings'; Press 'Career documents'
        Observe-Originals 'cold-originals'
        $outcome = 'PASS'
        return
    }
    if ($FirstRunOnly) {
        $stage = 'reopen_goal'
        Close-OwnedWindow; Launch; Press 'Open goal'
        Observe $caseData.goalTitle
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
    Press 'Settings'; Press 'Career documents'; Import-Originals; Press 'Back'
    $stage = 'connections'
    Press 'Connections'
    if (!$GuiTestImage) {
        $null = Read-Host 'Connect the dedicated test Gmail and API accounts using their normal prompts, remain in Connections, then press Enter'
    }
    Press 'Back to Settings'; Press 'Today'
    Goal-Session
    Press 'Choose a source'; Press 'Search online'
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
    Press 'Review search'
    Observe 'Review online search'
    Press 'Authorize campaign'
    Press 'Run due search'
    $null = Find-Control 'Assessment complete' Text 100
    & $python -B $caseHelper campaign --case $CaseFile --cli $cli --binding $binding
    if ($LASTEXITCODE) { throw 'The native result did not have the one expected eligible source and published recipient.' }
    Record 'discoveryThroughShortlist'
    $stage = 'campaign_packet'
    Press 'Prepare application'
    $null = Find-Control 'Campaign document packet' Text
    try { $null = Find-Control 'Review documents for this vacancy' Button 2 }
    catch {
        Press 'Review adoption of this vacancy'; Press 'Approve adoption'
    }
    Press 'Review documents for this vacancy'
    $formats = @('PDF','DOCX')
    $roles = @('CV','Cover letter')
    for ($i = 0; $i -lt 2; $i++) {
        $name = $caseData.documents[$i]
        Check ($name + ' · ' + $formats[$i])
        Select-Option ("Use $name as") $roles[$i]
    }
    Press 'Review selected documents'; Observe 'Review your packet'
    Observe ("Verified source: greenhouse · $tenant · Posting reference: $postingId")
    Press 'Save this packet'; Observe 'Saved packet'
    & $python -B $caseHelper packet --case $CaseFile --binding $binding --packet-database (Join-Path $localData 'campaign-document-packets.sqlite3') --resolved-case $resolved
    if ($LASTEXITCODE) { throw 'Could not confirm the saved packet and publication.' }
    Record 'savedPacket'
    $stage = 'individual_approval'
    Press 'Review application channels'; Press 'Review with Gmail'
    Select-Option 'Gmail account' $caseData.sender
    Fill 'Application email published on the vacancy' $caseData.recipient
    Fill 'Subject' $caseData.subject; Fill 'Message' $caseData.body
    Press 'Review application'; Observe 'Ready for review'
    Capture 'review'
    Press 'Approve this application'; Observe 'Approved to send'
    Capture 'approved'
    if (!$SendToOwnedReceiver) { throw 'Execution ended after individual approval.' }
    $stage = 'send_once'
    Press 'Send approved application'
    $null = Find-Control 'Gmail accepted the application' Text 45
    if (!$GuiTestImage) { $null = Read-Host 'Wait for the independent dedicated receiver sync to complete, then press Enter' }
    Capture 'sent'
    $stage = 'cold_readback'
    Close-OwnedWindow; Launch; Goal-Session
    Observe 'Gmail accepted the application'; Capture 'cold'
    $outcome = 'PASS'
} finally {
    try { if ($proc -and !$confirmedClose) { Close-OwnedWindow } } catch { $outcome = 'INCOMPLETE'; throw } finally {
        Write-Receipt 'installed-ui.json' ([ordered]@{
            qualification=$qualification;outcome=$outcome;stage=$stage;observed=$observed;processes=$processes.ToArray()
            runnerToken=@{elevated=$seat.runnerElevated;integrityRid=$seat.runnerIntegrityRid}
        })
    }
}
