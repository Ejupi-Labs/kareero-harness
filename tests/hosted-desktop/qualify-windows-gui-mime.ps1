[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$FixtureSource,
    [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{40}$')][string]$SourceRevision,
    [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{40}$')][string]$SourceTree,
    [switch]$DomControls
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$PSNativeCommandUseErrorActionPreference = $true

if ($env:GITHUB_REPOSITORY -cne 'Ejupi-Labs/kareero-harness' -or
    $env:GITHUB_ACTIONS -cne 'true' -or $env:GITHUB_EVENT_NAME -cne 'workflow_dispatch' -or
    $env:GITHUB_RUN_ATTEMPT -cne '1' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or $env:RUNNER_ARCH -cne 'ARM64' -or
    [Environment]::OSVersion.Platform -ne 'Win32NT' -or
    [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'Arm64') {
    throw 'The verified GUI journey requires one official hosted Windows ARM64 attempt.'
}

$source = (Resolve-Path -LiteralPath $FixtureSource).Path
$scratch = (Resolve-Path -LiteralPath $env:RUNNER_TEMP).Path
$work = Join-Path $scratch 'kareero-gui-mime-qualification'
if (Test-Path -LiteralPath $work) { throw 'Qualification directory is already in use.' }
[void][IO.Directory]::CreateDirectory($work)
$report = [ordered]@{
    schema = 'hosted-windows-gui-mime-v1'; outcome = 'INCOMPLETE'; stage = 'source'
    sourceRevision = $SourceRevision; sourceTree = $SourceTree
    runner = 'windows-arm64-hosted'; scope = 'gui_with_synthetic_transport'
    selectedControlMode = if ($DomControls) { 'uia_then_dom' } else { 'uia' }
}

if ($DomControls) { $report.domCheckpoint = $null }

function Select-DomCheckpoint($Row) {
    $stages = @('return_to_today', 'research_today', 'research_open_goal', 'research_open_agent',
        'choose_search_source', 'open_online_search', 'campaign_search', 'review_search', 'authorize_search',
        'run_search_once', 'campaign_packet', 'select_packet_originals', 'review_packet', 'save_packet',
        'application_channels', 'gmail_form', 'review_application', 'individual_approval', 'send_once',
        'close_delivery_window', 'launch_cold', 'cold_today', 'cold_open_goal', 'cold_open_agent', 'cold_readback')
    $actions = @('press', 'heading', 'goal_detail', 'text', 'fill', 'select', 'check', 'candidate', 'choice')
    $pages = @('today', 'loading', 'missing', 'unavailable', 'detail-ready')
    $statuses = @('requested', 'done', 'ambiguous', 'unavailable', 'uncertain', 'invalid')
    if ($Row -isnot [System.Collections.IDictionary]) { return }
    $seq = $Row['seq']
    if (($seq -isnot [int] -and $seq -isnot [long]) -or $seq -lt 1 -or $seq -gt 256 -or
        $Row['instance'] -cnotin @('first', 'cold') -or $Row['stage'] -cnotin $stages -or
        $Row['action'] -cnotin $actions -or $Row['status'] -cnotin $statuses) { return }
    $item = [ordered]@{
        instance = $Row['instance']; seq = $seq; stage = $Row['stage']
        action = $Row['action']; status = $Row['status']
    }
    if ($Row['action'] -ceq 'goal_detail' -and $Row['page'] -cin $pages) { $item.page = $Row['page'] }
    return $item
}

function Select-MailComparison($Row) {
    $stages = @('review', 'approved', 'sent', 'cold')
    $comparisons = @('resolved_case', 'native_database', 'native_review', 'recipient_mime', 'prior_stage', 'save_receipt')
    if ($Row -is [System.Collections.IDictionary] -and $Row['stage'] -cin $stages -and
        $Row['comparison'] -cin $comparisons -and $Row['status'] -cin @('started', 'failed', 'passed')) {
        return [ordered]@{ stage = $Row['stage']; comparison = $Row['comparison']; status = $Row['status'] }
    }
}

function Confirm-Checkout {
    if ((git -C $source rev-parse HEAD).Trim() -cne $SourceRevision -or
        (git -C $source rev-parse 'HEAD^{tree}').Trim() -cne $SourceTree -or
        (git -C $source status --porcelain --untracked-files=all)) {
        throw 'Reviewed fixture checkout does not match.'
    }
}

function Confirm-Program([string]$Path, $Pin) {
    $file = Get-Item -LiteralPath $Path
    if ($file.Length -ne $Pin.bytes -or (Get-FileHash -LiteralPath $Path).Hash -ine $Pin.sha256) {
        throw 'Program does not match the fixture package report.'
    }
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($Path))
    try {
        if ($file.Length -lt 70 -or $reader.ReadUInt16() -ne 0x5a4d) { throw 'Expected a PE executable.' }
        $reader.BaseStream.Position = 60
        $offset = $reader.ReadUInt32()
        if ($offset -lt 64 -or $offset -gt $file.Length - 6) { throw 'Invalid PE offset.' }
        $reader.BaseStream.Position = $offset
        if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0xaa64) { throw 'Expected ARM64 executable.' }
    } finally { $reader.Dispose() }
}

function Read-Digest([string]$Path) {
    (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Read-PayloadEvidence([string]$Path,[bool]$AllowVisibleUia) {
    if (!(Test-Path -LiteralPath $Path -PathType Leaf)) { return }
    $receipt = Get-Content -Raw -LiteralPath $Path | ConvertFrom-Json -AsHashtable
    if ($receipt.qualification -cne 'gui_with_synthetic_transport') { throw 'Unexpected GUI process receipt.' }
    $processes = @($receipt.processes)
    if ($processes.Count -gt 2) { throw 'Unexpected number of GUI payloads.' }
    $payloads = @(foreach ($process in $processes) {
        $close = $process['normalClose']
        @{
            foreground = $process.foregroundOwner -eq $true; sameUser = $process.sameUser -eq $true
            visibleUia = $process['visibleUiaBound'] -eq $true
            elevated = $process.elevated; integrityRid = $process.integrityRid
            normalClose = ($null -ne $close -and $close.requested -eq $true -and
                $close.exitCode -eq 0 -and $close.windowReleased -eq $true)
        }
    })
    @{
        payloads = $payloads
        distinct = ($processes.Count -eq 2 -and $processes[0].desktopPid -ne $processes[1].desktopPid)
        closed = ($payloads.Count -eq 2 -and
            @($payloads | Where-Object {
                (!$_.foreground -and !($AllowVisibleUia -and $_.visibleUia)) -or !$_.sameUser -or !$_.normalClose
            }).Count -eq 0)
    }
}

try {
    Confirm-Checkout
    $report.stage = 'seat'
    $local = [Environment]::GetFolderPath('LocalApplicationData')
    if (!$local) { throw 'Windows Known Folder unavailable.' }
    $installedRoot = Join-Path $local 'Programs/Kareero'
    $profile = Join-Path $local 'com.ejupilabs.kareero'
    $config = Get-Content -Raw -LiteralPath (Join-Path $source 'src-tauri/tauri.conf.json') | ConvertFrom-Json
    if ($config.identifier -cne 'com.ejupilabs.kareero' -or $env:TAURI_CONFIG -or
        (Test-Path -LiteralPath $installedRoot) -or (Test-Path -LiteralPath $profile) -or
        (Get-UICulture).TwoLetterISOLanguageName -ne 'en' -or ![Environment]::UserInteractive) {
        throw 'Fresh standard profile and an English interactive desktop are required.'
    }
    $report.stage = 'build_fixture_package'
    $env:CARGO_TARGET_DIR = Join-Path $work 'target'
    $packager = Join-Path $source 'tools/package-windows.ps1'
    $package = & $packager -ProductRoot $source -OutputDirectory (Join-Path $work 'distribution') |
        Select-Object -Last 1 | ConvertFrom-Json
    if ($package.productRevision -cne $SourceRevision -or $package.builderRevision -cne $SourceRevision -or
        $package.signing -cne 'unsigned' -or $package.manifest.revision -cne $SourceRevision -or
        $package.manifest.platform -cne 'windows-arm64' -or (Read-Digest $package.archive) -cne $package.sha256 -or
        !(Test-Path -LiteralPath (Join-Path $source 'dist/index.html') -PathType Leaf)) {
        throw 'Same-source ordinary fixture package or production frontend unavailable.'
    }
    $report.packageSha256 = $package.sha256
    $unpacked = Join-Path $work 'package'
    Expand-Archive -LiteralPath $package.archive -DestinationPath $unpacked
    $manifestPath = Join-Path $unpacked 'release.json'
    $manifest = Get-Content -Raw -LiteralPath $manifestPath | ConvertFrom-Json
    if ($manifest.format -ne 1 -or $manifest.revision -cne $SourceRevision -or $manifest.platform -cne 'windows-arm64' -or
        $manifest.desktop.sha256 -cne $package.manifest.desktop.sha256 -or $manifest.cli.sha256 -cne $package.manifest.cli.sha256) {
        throw 'Fixture release manifest differs from the packaging report.'
    }
    $setup = Join-Path $unpacked 'Kareero Setup.exe'
    Confirm-Program $setup $package.setup
    $report.setupSha256 = $package.setup.sha256
    $report.manifestSha256 = Read-Digest $manifestPath
    $report.cliSha256 = $manifest.cli.sha256

    $report.stage = 'build_gui_test'
    $env:KAREERO_QA_GUI_SOURCE_REVISION = $SourceRevision
    $env:CARGO_PROFILE_DEV_DEBUG = '0'
    $env:CARGO_INCREMENTAL = '0'
    $cargoManifest = Join-Path $source 'src-tauri/Cargo.toml'
    $messages = Join-Path $work 'cargo-messages.jsonl'
    cargo test --locked --manifest-path $cargoManifest --features gui-network-qualification --lib --no-run --message-format=json > $messages
    $images = @(Get-Content -LiteralPath $messages | ForEach-Object {
        $message = $_ | ConvertFrom-Json -AsHashtable
        if ($message.reason -ceq 'compiler-artifact' -and $message.target.name -ceq 'kareero_lib' -and
            $message.profile.test -eq $true -and $message.executable) { $message.executable }
    } | Sort-Object -Unique)
    if ($images.Count -ne 1 -or [IO.Path]::GetExtension($images[0]) -ine '.exe') { throw 'Expected one native library test executable.' }
    $buildImage = Get-Item -LiteralPath $images[0]
    $target = (Resolve-Path -LiteralPath $env:CARGO_TARGET_DIR).Path + [IO.Path]::DirectorySeparatorChar
    if (!$buildImage.FullName.StartsWith($target,[StringComparison]::OrdinalIgnoreCase)) { throw 'Test executable escaped the owned Cargo target.' }
    $report.guiInputSha256 = Read-Digest $buildImage.FullName

    $report.stage = 'stage_gui_image'
    $imageDirectory = Join-Path $work 'gui-image'
    $guiTests = Join-Path $source 'tests/application-delivery'
    $staged = python -B (Join-Path $guiTests 'stage_gui_image.py') --cargo-report $messages --source-revision $SourceRevision --out $imageDirectory |
        ConvertFrom-Json -AsHashtable
    $image = Get-Item -LiteralPath (Join-Path $imageDirectory 'kareero-gui-libtest.exe')
    if ($staged.sourceRevision -cne $SourceRevision -or $staged.inputSha256 -cne $report.guiInputSha256 -or
        $staged.resourceId -ne 1 -or $staged.listedTest -cne 'gui_network_qualification::desktop: test' -or
        $staged.manifestSha256 -cne (Read-Digest (Join-Path $guiTests 'windows-gui-test.manifest')) -or
        $staged.embeddedManifestSha256 -cne (Read-Digest (Join-Path $imageDirectory 'embedded-manifest.xml'))) {
        throw 'Staged GUI image has inconsistent source or activation evidence.'
    }
    Confirm-Program $image.FullName @{bytes = $image.Length; sha256 = $staged.stagedSha256}
    $report.guiImageSha256 = $staged.stagedSha256
    $report.guiManifestSha256 = $staged.manifestSha256
    $report.guiEmbeddedManifestSha256 = $staged.embeddedManifestSha256
    Confirm-Checkout

    $report.stage = 'install_fixture_package'
    $installed = & $setup install | ConvertFrom-Json
    $cli = Join-Path $installedRoot 'kareero-cli.exe'
    $desktop = Join-Path $installedRoot 'Kareero.exe'
    if ($installed.state -cne 'ready' -or $installed.revision -cne $SourceRevision -or $installed.applicationData -ine $profile -or
        $installed.cli -ine $cli -or $installed.desktop -ine $desktop -or (Test-Path -LiteralPath $profile)) {
        throw 'Default fixture installation differs from its manifest.'
    }
    Confirm-Program $cli $package.setup
    Confirm-Program $desktop $package.setup
    $active = Join-Path $installedRoot "releases/$SourceRevision"
    Confirm-Program (Join-Path $active 'kareero-cli.exe') $manifest.cli
    $desktopPayload = Join-Path $active 'kareero.exe'
    Confirm-Program $desktopPayload $manifest.desktop
    $report.stage = 'observe_runner_seat'
    $probe = Join-Path $source 'tests/hosted-desktop/runner-preflight.ps1'
    $seat = & { Set-StrictMode -Off; & $probe -Artifact $desktopPayload -UserNonce ([Guid]::NewGuid().ToString()) } | ConvertFrom-Json
    $report.runnerSeat = @{
        inputDesktop = ($seat.sessionKnown -and $seat.inputDesktopOpened -and $seat.inputDesktopDefault -and $seat.sameThreadDesktop)
        sameActiveConsole=$seat.sameActiveConsole; webViewRegistered = @($seat.registeredWebViewVersions).Count -gt 0
        elevated = $seat.runnerElevated; integrityRid = $seat.runnerIntegrityRid
    }

    $report.stage = 'gui_to_receiver'
    $guiResultDir = Join-Path $work 'gui'
    $driver = Join-Path $source 'tests/application-delivery/run_gui_network.py'
    $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    $PSNativeCommandUseErrorActionPreference = $false
    try {
        $driverArgs = @('-B', $driver, '--installed-root', $installedRoot, '--release-manifest', $manifestPath,
            '--source-revision', $SourceRevision, '--launcher-sha256', $report.setupSha256, '--disposable-sid', $sid,
            '--gui-test-image', $image.FullName, '--gui-test-sha256', $report.guiImageSha256, '--evidence', $guiResultDir)
        if ($DomControls) { $driverArgs += '--dom-controls' }
        python @driverArgs > (Join-Path $work 'gui-driver.log') 2>&1
        $report.driverExitCode = $LASTEXITCODE
    } finally { $PSNativeCommandUseErrorActionPreference = $true }
    $resultPath = Join-Path $guiResultDir 'gui-network.json'
    $allowVisibleUia = $false
    if (Test-Path -LiteralPath $resultPath -PathType Leaf) {
        $result = Get-Content -Raw -LiteralPath $resultPath | ConvertFrom-Json -AsHashtable
        if ($result.qualification -cne $report.scope -or $result.sourceRevision -cne $SourceRevision -or
            $result.guiImageSha256 -cne $report.guiImageSha256) { throw 'Fixture GUI receipt has another build identity.' }
        $report.guiReceiptSha256 = Read-Digest $resultPath
        $report.launchDiagnostics = $result.launchDiagnostics
        if ($result.Contains('controlMode')) {
            if ($result.controlMode -cne $report.selectedControlMode) { throw 'Fixture GUI receipt has another control mode.' }
            $report.controlMode = $result.controlMode
        } elseif ($DomControls) {
            throw 'The fixture GUI receipt did not confirm the requested control mode.'
        }
        if ($DomControls -and $result.Contains('domCheckpoint')) {
            $report.domCheckpoint = Select-DomCheckpoint $result.domCheckpoint
        }
        if ($result.Contains('mailComparison')) {
            $report.mailComparison = Select-MailComparison $result.mailComparison
        }
        $report.uiControllerExitCode = $result.driverExitCode
        $report.uiControllerTimedOut = $result.driverTimeout
        $allowVisibleUia = $report.runnerSeat.inputDesktop -and $result.launchDiagnostics.seat['hostedUia'] -eq $true
        if ($result.stage -cmatch '^[A-Za-z0-9_-]{1,60}$') { $report.guiStage = $result.stage }
        $report.checkpoints = @($result.observed.Keys | Where-Object { $_ -cmatch '^[A-Za-z0-9_-]{1,60}$' -and $result.observed[$_] -ceq 'PASS' } | Sort-Object)
        $report.requests = [ordered]@{}
        foreach ($route in @('POST /v1/responses','GET /v1/boards/synthetic/jobs/42','POST /token','GET /userinfo','POST /gmail/v1/users/me/messages/send')) {
            if ($result.requests.Contains($route)) { $report.requests[$route] = [int]$result.requests[$route] }
        }
        if ($result.receivedMimeSha256 -cmatch '^[a-f0-9]{64}$') { $report.receivedMimeSha256 = $result.receivedMimeSha256 }
    }
    $processEvidence = Read-PayloadEvidence (Join-Path $guiResultDir 'ui/installed-ui.json') $allowVisibleUia
    if ($processEvidence) { $report.guiProcesses = $processEvidence }
    if ((Test-Path -LiteralPath $resultPath -PathType Leaf) -and $report.driverExitCode -eq 0 -and
        $result.outcome -ceq 'PASS' -and $processEvidence -and $processEvidence.distinct -and $processEvidence.closed) {
        $report.outcome = 'PASS'
    }
    if ($report.outcome -cne 'PASS') { throw 'The controlled GUI-to-MIME journey did not qualify.' }
} finally {
    $json = $report | ConvertTo-Json -Depth 6 -Compress
    [IO.File]::WriteAllText((Join-Path $work 'qualification.json'), $json)
    if ($env:GITHUB_STEP_SUMMARY) {
        @('### Windows GUI and controlled MIME qualification', '', '```json', $json, '```') |
            Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY -Encoding utf8
    }
    Write-Output $json
}
