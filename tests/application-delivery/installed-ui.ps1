[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$InstalledRoot,
    [Parameter(Mandatory)][string]$CaseFile,
    [Parameter(Mandatory)][string]$Evidence,
    [string]$Maildir,
    [switch]$FirstRunOnly,
    [switch]$SendToOwnedReceiver
)
# Interactive acceptance on an ordinary, isolated installation. Passwords and OAuth never enter this driver.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (-not [Environment]::UserInteractive -or [Environment]::OSVersion.Platform -ne 'Win32NT') { throw 'Interactive disposable Windows account required.' }
$caseData = Get-Content -Raw -LiteralPath $CaseFile | ConvertFrom-Json
$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
if ($sid -cne $caseData.disposableUserSid) { throw 'Wrong disposable account.' }
if ($FirstRunOnly -and $SendToOwnedReceiver) { throw 'First launch has no delivery operation.' }
$localData = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'com.ejupilabs.kareero'
if (Test-Path -LiteralPath $localData) { throw 'A fresh standard profile is required.' }
if (Test-Path -LiteralPath $Evidence) { throw 'The evidence directory must be new.' }
if (!$FirstRunOnly) {
    if (!$Maildir -or $caseData.controlledPosting -isnot [bool] -or !$caseData.controlledPosting -or
        $caseData.controlledRecipient -isnot [bool] -or !$caseData.controlledRecipient) { throw 'An owned posting and independent receiving mailbox are required.' }
    if ($caseData.sourceUrl -cnotmatch '^https://(job-)?boards\.greenhouse\.io/([A-Za-z0-9_-]+)/jobs/([1-9][0-9]{0,19})$' -or
        $caseData.sender -eq $caseData.recipient -or @($caseData.documents).Count -ne 2) { throw 'Case scope is invalid.' }
    $publicationHost = ([uri]$caseData.sourceUrl).Host
    $tenant, $postingId = $Matches[2], $Matches[3]
}
$desktop = Join-Path $InstalledRoot 'Kareero.exe'
$cli = Join-Path $InstalledRoot 'kareero-cli.exe'
if ((Get-FileHash -LiteralPath $desktop).Hash -ine $caseData.desktopSha256 -or (Get-FileHash -LiteralPath $cli).Hash -ine $caseData.cliSha256) { throw 'Installed binary digest mismatch.' }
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
$ui = [System.Windows.Automation.AutomationElement]
$types = [System.Windows.Automation.ControlType]
$proc = $null
$observed = [ordered]@{}
$stage = 'first_launch'
function Launch {
    $script:proc = Start-Process -FilePath $desktop -WorkingDirectory $InstalledRoot -PassThru
    $deadline = [DateTime]::UtcNow.AddSeconds(25)
    while (!$proc.HasExited -and $proc.MainWindowHandle -eq 0 -and [DateTime]::UtcNow -lt $deadline) {
        Start-Sleep -Milliseconds 125
        $proc.Refresh()
    }
    if ($proc.HasExited -or !$proc.MainWindowHandle -or $proc.Path -ine $desktop) { throw 'Installed application window unavailable.' }
}
function Close-OwnedWindow {
    if ($proc -and !$proc.HasExited) {
        if (!$proc.CloseMainWindow() -or !$proc.WaitForExit(20000)) { throw 'Normal process exit unconfirmed.' }
    }
}
function Find-Control([string]$Name,[string]$Kind,[int]$Timeout = 12) {
    $deadline = [DateTime]::UtcNow.AddSeconds($Timeout)
    $nameCondition = [System.Windows.Automation.PropertyCondition]::new($ui::NameProperty,$Name)
    $typeCondition = [System.Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,$types::$Kind)
    $condition = [System.Windows.Automation.AndCondition]::new($nameCondition,$typeCondition)
    do {
        $root = $ui::FromHandle($proc.MainWindowHandle)
        $found = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants,$condition)
        $active = @($found | Where-Object { $_.Current.IsEnabled })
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
function Choose-Original([string]$Path) {
    $scope = [System.Windows.Automation.TreeScope]
    $owner = [System.Windows.Automation.PropertyCondition]::new($ui::ProcessIdProperty,$proc.Id)
    $class = [System.Windows.Automation.PropertyCondition]::new($ui::ClassNameProperty,'#32770')
    $condition = [System.Windows.Automation.AndCondition]::new($owner,$class)
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    do {
        $dialogs = $ui::RootElement.FindAll($scope::Children,$condition)
        if ($dialogs.Count -eq 1) { break }
        Start-Sleep -Milliseconds 125
    } while ([DateTime]::UtcNow -lt $deadline)
    if ($dialogs.Count -ne 1) { throw 'Expected one native file chooser owned by the installed app.' }
    $dialog = $dialogs[0]
    $edits = $dialog.FindAll($scope::Descendants, [System.Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,$types::Edit))
    $field = @($edits | Where-Object { $_.Current.Name.TrimEnd(':') -ceq 'File name' })
    if ($field.Count -ne 1) { throw 'File name field unavailable in the English QA account.' }
    $field[0].GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($Path)
    $buttons = $dialog.FindAll($scope::Descendants, [System.Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,$types::Button))
    $confirm = @($buttons | Where-Object { $_.Current.AutomationId -ceq '1' -and $_.Current.IsEnabled })
    if ($confirm.Count -ne 1) { throw 'Native file-open control unavailable.' }
    $confirm[0].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}
function Capture([string]$Point) {
    & $python -B $comparator $Point --case $resolved --originals (Split-Path -LiteralPath $CaseFile) --database (Join-Path $localData 'goal-agent.sqlite3') --maildir $Maildir --evidence $Evidence
    if ($LASTEXITCODE) { throw "Independent receiver/native comparison failed at $Point." }
    $observed[$Point] = 'PASS'
}
function Goal-Session { Press 'Open goal'; Press 'Open agent session' }
$outcome = 'INCOMPLETE'
try {
    Launch
    Press 'Create a goal'
    Fill 'Goal title' $caseData.goalTitle
    Fill 'Aim (optional)' $caseData.aim
    Press 'Save goal'
    Press 'Open goal'
    $observed.firstLaunchAndGoal = 'PASS'
    if ($FirstRunOnly) {
        $stage = 'reopen_goal'
        Close-OwnedWindow; Launch; Press 'Open goal'
        Observe $caseData.goalTitle
        $observed.reopenedGoal = 'PASS'
        $outcome = 'PASS'
        return
    }
    $stage = 'connections'
    Press 'Settings'; Press 'Connections'
    $null = Read-Host 'Connect the dedicated test Gmail and API accounts using their normal prompts, remain in Connections, then press Enter'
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
    Select-Option 'Compare' 'Weekly hours'
    Fill 'Weekly hours or range (for example 18–24)' $caseData.weeklyHours
    Press 'Review search'
    Observe 'Review online search'
    Press 'Authorize campaign'
    Press 'Run due search'
    $null = Find-Control 'Assessment complete' Text 100
    & $python -B $caseHelper campaign --case $CaseFile --cli $cli --binding $binding
    if ($LASTEXITCODE) { throw 'The native result did not have the one expected eligible source and published recipient.' }
    $observed.discoveryThroughShortlist = 'PASS'
    Press 'Back to campaigns'; Press 'Back to agent session'; Press 'Back to goal'; Press 'Back to Today'
    $stage = 'import_originals'
    Press 'Settings'; Press 'Career documents'
    foreach ($name in $caseData.documents) {
        Press 'Choose a file'
        Choose-Original (Join-Path (Split-Path -LiteralPath $CaseFile) $name)
        Observe 'Review selected file'
        Press 'Import this file'
        Observe 'Imported and saved on this device. Nothing has been sent.'
    }
    Press 'Back'; Press 'Today'; Goal-Session
    $stage = 'campaign_packet'
    Press 'Review campaign documents'
    Press ($caseData.pickerLabel + ' · Publication greenhouse / ' + $tenant + ' / ' + $postingId)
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
    $observed.savedPacket = 'PASS'
    $stage = 'individual_approval'
    Press 'Use packet for Gmail review'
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
    $null = Read-Host 'Wait for the independent dedicated receiver sync to complete, then press Enter'
    Capture 'sent'
    $stage = 'cold_readback'
    Close-OwnedWindow; Launch; Goal-Session
    Observe 'Gmail accepted the application'; Capture 'cold'
    $outcome = 'PASS'
} finally {
    try { Close-OwnedWindow } finally {
        $qualification = if ($FirstRunOnly) { 'first_launch' } else { 'campaign_application' }
        [ordered]@{qualification=$qualification;outcome=$outcome;stage=$stage;observed=$observed} | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $Evidence 'installed-ui.json')
    }
}
