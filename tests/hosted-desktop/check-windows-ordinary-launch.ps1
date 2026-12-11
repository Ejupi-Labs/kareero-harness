# The workflow calls this file with no arguments. Dot-sourcing defines the route for local fixtures.
$script:ordinaryOperation = 'archive-ordinary-user-launch'
$script:ordinaryWorkflow = '.github/workflows/hosted-desktop.yml'
$script:ordinaryRepository = 'Ejupi-Labs/kareero-harness'
$script:ordinaryImagePattern = '^(?:win(?:19|22|25|11(?:-?arm64)?)|windows-(?:2019|2022|2025|11-arm(?:64)?)|(?:windows-11|win11)-vs2026-arm64)\z'
$script:ordinaryImageVersionPattern = '^[0-9]{8}\.[0-9]{1,4}(?:\.[0-9]{1,4})?\z'
$script:ordinaryPins = @{
    runId = '47550045879'; workflowRevision = '730cd59c08cd6bf83f3446fab2ed2f338d34fe77'
    attempt = '1'; jobId = '145767411893'; artifactId = '15946396181'
    productRevision = '9810d2cfde1c73dedca38a13ea274c8025544bb6'
    outerSha256 = 'bfea76d05340efd21eef94026133fa65f44c31ff2291675f6e084bfd918f81b0'
    zipSha256 = '14fda408ae62f7384e82422219dcf2472d452b8149fd663aad4cce4cd1c20abc'
}
$script:ordinaryStageLimits = [ordered]@{
    'source binding' = 60; 'initial eligibility' = 10; 'package verification' = 180
    'pre-Setup eligibility' = 10; 'verified Setup' = 120; 'pre-launch eligibility' = 10
    'launch and child binding' = 25; 'child rights' = 25; foreground = 25
    'normal close' = 20; cleanup = 30
}
$script:ordinaryReasons = @{
    architecture_unknown = 'native Windows and verifier architecture'
    architecture_mismatch = 'native Windows and verifier architecture'
    runner_image_unknown = 'hosted Windows image and build'
    runner_token_unknown = 'ordinary primary token and effective context'
    runner_identity_mismatch = 'ordinary primary token and effective context'
    runner_elevated = 'non-elevated token'
    runner_integrity_mismatch = 'medium integrity token'
    runner_administrator_enabled = 'disabled Administrators membership'
    profile_owner_unknown = 'token-owned profile mapping'
    profile_owner_mismatch = 'token-owned profile mapping'
    profile_loaded_unknown = 'already loaded profile'
    profile_not_loaded = 'already loaded profile'
    local_app_data_unknown = 'resolved LocalApplicationData binding'
    local_app_data_mismatch = 'resolved LocalApplicationData binding'
    context_continuity_unknown = 'initial user, console and profile binding'
    context_continuity_mismatch = 'initial user, console and profile binding'
    console_binding_unknown = 'connected active console'
    console_binding_mismatch = 'connected active console'
    desktop_binding_unknown = 'interactive station and actual Default desktop binding'
    desktop_binding_mismatch = 'interactive station and actual Default desktop binding'
    default_roots_unknown = 'absence of default program and application-data roots'
    default_roots_present = 'absence of default program and application-data roots'
    app_data_unknown = 'absence of default application-data root'
    app_data_present = 'absence of default application-data root'
    package_metadata_unknown = 'verified official package metadata'
    package_run_mismatch = 'approved successful package run and attempt'
    package_job_unknown = 'verified official package job'
    package_job_mismatch = 'approved successful package job'
    package_artifact_mismatch = 'approved artifact metadata'
    package_missing = 'available pinned artifact'
    package_expired = 'unexpired pinned artifact'
    published_digest_unknown = 'published outer artifact digest'
    published_digest_mismatch = 'approved published outer artifact digest'
    outer_digest_unknown = 'downloaded outer artifact digest'
    outer_digest_mismatch = 'approved downloaded outer artifact digest'
    outer_contents_mismatch = 'approved outer artifact members'
    inner_digest_unknown = 'extracted Windows ZIP digest'
    inner_digest_mismatch = 'approved extracted Windows ZIP digest'
    package_members_unknown = 'verified package receipt, manifest and ARM64 members'
    package_members_mismatch = 'approved package receipt, manifest and ARM64 members'
    setup_unconfirmed = 'verified default install and status readback'
    launch_inputs_unknown = 'verified installed stock launcher and desktop image'
    child_binding_unknown = 'single live child and stock launcher binding'
    child_token_unknown = 'independent live child rights'
    child_rights_disqualified = 'ordinary live child rights'
    foreground_unknown = 'conclusive native foreground and owner observation'
    foreground_not_observed = 'native foreground window'
    close_unconfirmed = 'normal close, exit and window release'
    cleanup_unconfirmed = 'accounted-for cleanup'
    none = 'none'
}
$script:ordinaryComparisons = @(
    'windows','primaryIdentity','effectiveContext','elevated','administratorEnabled',
    'profileOwner','profileLoaded','localAppData','userContinuity','sessionContinuity',
    'profileContinuity','folderContinuity','activeConsole','consoleConnected','consoleSession',
    'interactiveStation','defaultDesktop','threadDesktop','installationAbsent','appDataAbsent','launchInputs',
    'launcherExited','singleChild','parent','start','user','session','image','nativeImage',
    'childElevated','childAdministratorEnabled','owned','visible','nonMinimized','uncloaked',
    'topLevel','foreground','coverageComplete','requested','normalExit','released','resourcesReleased'
)

function Test-OrdinaryValue($Value, [string]$Pattern) {
    $Value -is [string] -and $Value -cmatch $Pattern
}

function Select-OrdinaryEnum($Value, [string[]]$Allowed) {
    if ($Value -is [string] -and $Value -cin $Allowed) { $Value } else { 'unknown' }
}

function Select-OrdinaryCount($Value) {
    if ($Value -is [int] -and $Value -in @(0, 1)) { $Value }
}

function Get-OrdinaryDecision([string]$State, [string]$Reason, [string]$Basis) {
    @{state = $State; reason = $Reason; basis = $Basis}
}

function Get-OrdinaryContextDecision($Fact, $Initial, [string]$Stage) {
    if ($Fact.windows -is [bool] -and !$Fact.windows -or
        (Select-OrdinaryEnum $Fact.osArchitecture @('X86','X64','Arm','Arm64')) -in @('X86','X64','Arm') -or
        (Select-OrdinaryEnum $Fact.verifierArchitecture @('X86','X64','Arm','Arm64')) -in @('X86','X64','Arm')) {
        return Get-OrdinaryDecision REFUSED architecture_mismatch runner
    }
    if ($Fact.windows -ne $true -or $Fact.osArchitecture -cne 'Arm64' -or $Fact.verifierArchitecture -cne 'Arm64') {
        return Get-OrdinaryDecision UNKNOWN architecture_unknown runner
    }
    if (!(Test-OrdinaryValue $Fact.image $script:ordinaryImagePattern) -or
        !(Test-OrdinaryValue $Fact.imageVersion $script:ordinaryImageVersionPattern) -or
        !(Test-OrdinaryValue $Fact.windowsBuild '^10\.0\.[0-9]{4,6}(?:\.[0-9]{1,6})?\z')) {
        return Get-OrdinaryDecision UNKNOWN runner_image_unknown runner
    }
    if ($Fact.elevated -is [bool] -and $Fact.elevated) { return Get-OrdinaryDecision REFUSED runner_elevated runner }
    if ($Fact.administratorEnabled -is [bool] -and $Fact.administratorEnabled) {
        return Get-OrdinaryDecision REFUSED runner_administrator_enabled runner
    }
    if ($Fact.integrity -cin @('untrusted','low','high','system','protected','other')) {
        return Get-OrdinaryDecision REFUSED runner_integrity_mismatch runner
    }
    if ($Fact.elevated -isnot [bool] -or $Fact.administratorEnabled -isnot [bool] -or $Fact.integrity -cne 'medium') {
        return Get-OrdinaryDecision UNKNOWN runner_token_unknown runner
    }
    if ($null -ne $Initial) {
        foreach ($pair in @(@('userKey','userContinuity'), @('sessionKey','sessionContinuity'),
                         @('profileKey','profileContinuity'), @('folderKey','folderContinuity'))) {
            if ($null -ne $Fact[$pair[0]] -and $null -ne $Initial[$pair[0]]) {
                $Fact[$pair[1]] = $Fact[$pair[0]] -ceq $Initial[$pair[0]]
            }
        }
    }
    $checks = [ordered]@{
        runner_identity = @('primaryIdentity','effectiveContext')
        profile_owner = @('profileOwner'); profile_loaded = @('profileLoaded')
        local_app_data = @('localAppData')
        console_binding = @('activeConsole','consoleConnected','consoleSession')
        desktop_binding = @('interactiveStation','defaultDesktop','threadDesktop')
    }
    if ($Stage -cne 'initial eligibility') {
        $checks.local_app_data += 'folderContinuity'
        $checks.context_continuity = @('userContinuity','sessionContinuity','profileContinuity')
        if ($Stage -ceq 'pre-Setup eligibility') {
            $checks.default_roots = @('installationAbsent','appDataAbsent')
        } else { $checks.app_data = @('appDataAbsent') }
    }
    foreach ($check in $checks.GetEnumerator()) {
        $unknown = $false
        foreach ($key in $check.Value) {
            if ($Fact[$key] -isnot [bool]) { $unknown = $true }
            elseif (!$Fact[$key]) {
                $reason = switch ($check.Key) {
                    'profile_loaded' { 'profile_not_loaded' }
                    'default_roots' { 'default_roots_present' }
                    'app_data' { 'app_data_present' }
                    default { $check.Key + '_mismatch' }
                }
                return Get-OrdinaryDecision REFUSED $reason runner
            }
        }
        if ($unknown) {
            $reason = if ($check.Key -eq 'runner_identity') { 'runner_token_unknown' } else { $check.Key + '_unknown' }
            return Get-OrdinaryDecision UNKNOWN $reason runner
        }
    }
    if ($Stage -ceq 'pre-launch eligibility' -and ($Fact.launchInputs -isnot [bool] -or !$Fact.launchInputs)) {
        return Get-OrdinaryDecision UNKNOWN launch_inputs_unknown runner
    }
    if ($null -eq $Initial -and ($null -eq $Fact.userKey -or $null -eq $Fact.sessionKey -or
        $null -eq $Fact.profileKey -or $null -eq $Fact.folderKey)) {
        return Get-OrdinaryDecision UNKNOWN context_continuity_unknown runner
    }
}

function Test-OrdinaryNumber($Value, [long]$Minimum = 1) {
    ($Value -is [int] -or $Value -is [long]) -and $Value -ge $Minimum
}

function Get-OrdinaryPackageDecision($Fact, $Pins, [string]$Through = 'members') {
    Set-StrictMode -Off
    $repository = 'Ejupi-Labs/kareero-harness'
    $workflow = '.github/workflows/hosted-desktop.yml'
    $run = $Fact.metadata
    if ($run -isnot [System.Collections.IDictionary]) {
        return Get-OrdinaryDecision UNKNOWN package_metadata_unknown package
    }
    if (!(Test-OrdinaryNumber $run.id) -or !(Test-OrdinaryNumber $run.run_attempt) -or
        $run.repository.private -isnot [bool] -or $run.head_repository.private -isnot [bool] -or
        @($run.repository.full_name, $run.head_repository.full_name, $run.event, $run.path,
          $run.status, $run.conclusion) -contains $null -or
        !(Test-OrdinaryValue $run.head_sha '^[a-f0-9]{40}\z')) {
        return Get-OrdinaryDecision UNKNOWN package_metadata_unknown package
    }
    if ($run.id -ne [long]$Pins.runId -or $run.repository.full_name -cne $repository -or
        $run.head_repository.full_name -cne $repository -or
        $run.repository.private -ne $false -or $run.head_repository.private -ne $false -or
        $run.event -cne 'workflow_dispatch' -or $run.path -cne $workflow -or
        $run.status -cne 'completed' -or $run.conclusion -cne 'success' -or
        $run.head_sha -cne $Pins.workflowRevision -or $run.run_attempt -ne [int]$Pins.attempt) {
        return Get-OrdinaryDecision REFUSED package_run_mismatch package
    }
    if ($Through -ceq 'run') { return }
    $jobs = $Fact.jobs
    if ($jobs -isnot [System.Collections.IDictionary] -or $null -eq $jobs.jobs -or !(Test-OrdinaryNumber $jobs.total_count 0) -or
        $jobs.total_count -ne @($jobs.jobs).Count) { return Get-OrdinaryDecision UNKNOWN package_job_unknown package }
    $selected = @($jobs.jobs | Where-Object { $_.name -ceq 'Reviewed Windows ARM64 package' })
    if (@($jobs.jobs | Where-Object { !$_.name }).Count) {
        return Get-OrdinaryDecision UNKNOWN package_job_unknown package
    }
    if ($selected.Count -ne 1) { return Get-OrdinaryDecision REFUSED package_job_mismatch package }
    $job = $selected[0]
    if (!(Test-OrdinaryNumber $job.id) -or !(Test-OrdinaryNumber $job.run_id) -or
        !(Test-OrdinaryNumber $job.run_attempt) -or $job.status -isnot [string] -or $job.conclusion -isnot [string]) {
        return Get-OrdinaryDecision UNKNOWN package_job_unknown package
    }
    if ($job.id -ne [long]$Pins.jobId -or $job.run_id -ne [long]$Pins.runId -or
        $job.run_attempt -ne [int]$Pins.attempt -or $job.status -cne 'completed' -or $job.conclusion -cne 'success') {
        return Get-OrdinaryDecision REFUSED package_job_mismatch package
    }
    if ($Through -ceq 'job') { return }
    if ($Fact.artifactFound -is [bool] -and !$Fact.artifactFound -and $null -eq $Fact.artifact) {
        return Get-OrdinaryDecision REFUSED package_missing package
    }
    $artifact = $Fact.artifact
    if ($artifact -isnot [System.Collections.IDictionary] -or
        !(Test-OrdinaryNumber $artifact.id) -or !(Test-OrdinaryNumber $artifact.workflow_run.id) -or
        !(Test-OrdinaryNumber $artifact.size_in_bytes 0) -or $artifact.name -isnot [string] -or
        $artifact.expired -isnot [bool]) { return Get-OrdinaryDecision UNKNOWN package_metadata_unknown package }
    if ($artifact.id -ne [long]$Pins.artifactId -or $artifact.workflow_run.id -ne [long]$Pins.runId -or
        $artifact.name -cne "kareero-windows-arm64-$($Pins.productRevision)-$($Pins.attempt)" -or
        $artifact.size_in_bytes -lt 1 -or $artifact.size_in_bytes -gt 500MB) {
        return Get-OrdinaryDecision REFUSED package_artifact_mismatch package
    }
    if ($Through -ceq 'artifact identity') { return }
    if ($artifact.expired) { return Get-OrdinaryDecision REFUSED package_expired package }
    if (!(Test-OrdinaryValue $artifact.digest '^sha256:[a-f0-9]{64}\z')) {
        return Get-OrdinaryDecision UNKNOWN published_digest_unknown package
    }
    if ($artifact.digest -cne "sha256:$($Pins.outerSha256)") {
        return Get-OrdinaryDecision REFUSED published_digest_mismatch package
    }
    if ($Through -ceq 'artifact') { return }
    if (!(Test-OrdinaryValue $Fact.outerSha256 '^[a-f0-9]{64}\z')) {
        return Get-OrdinaryDecision UNKNOWN outer_digest_unknown package
    }
    if ($Fact.outerSha256 -cne $Pins.outerSha256) { return Get-OrdinaryDecision REFUSED outer_digest_mismatch package }
    if ($Through -ceq 'outer') { return }
    if ($Fact.outerContents -eq $false) { return Get-OrdinaryDecision REFUSED outer_contents_mismatch package }
    if (!(Test-OrdinaryValue $Fact.zipSha256 '^[a-f0-9]{64}\z')) {
        return Get-OrdinaryDecision UNKNOWN inner_digest_unknown package
    }
    if ($Fact.zipSha256 -cne $Pins.zipSha256) { return Get-OrdinaryDecision REFUSED inner_digest_mismatch package }
    if ($Through -ceq 'zip') { return }
    if ($Fact.membersRejected -eq $true) {
        return Get-OrdinaryDecision REFUSED package_members_mismatch package
    }
    $members = $Fact.members
    if ($members.archiveIntegrity -cne 'PASS' -or $members.sourceRevision -cne $Pins.productRevision -or
        $members.carrierRevision -cne $Pins.workflowRevision -or $members.archiveSha256 -cne $Pins.zipSha256) {
        return Get-OrdinaryDecision UNKNOWN package_members_unknown package
    }
    foreach ($name in @('setupSha256','manifestSha256','desktopSha256','cliSha256')) {
        if (!(Test-OrdinaryValue $members[$name] '^[a-f0-9]{64}\z')) {
            return Get-OrdinaryDecision UNKNOWN package_members_unknown package
        }
    }
}

function Publish-OrdinaryRecord($State, [scriptblock]$Publish, [string]$Kind, [string]$Stage, [string]$StageState, $Decision, $Fact) {
    $state.sequence++
    if ($Kind -ceq 'checkpoint') {
        $State.stages[$Stage] = $StageState
        if (!$State.stop -and $StageState -cin @('CONFIRMED','REFUSED')) { $State.lastCompleted = $Stage }
        $State.reason = if ($Decision) { $Decision.reason } else { 'none' }
    }
    $record = [ordered]@{
        schema = 'windows-ordinary-launch-v1'; operation = $script:ordinaryOperation
        workflowPath = $script:ordinaryWorkflow
        workflowRevision = $State.identity.workflowRevision
        runId = $State.identity.runId; attempt = $State.identity.attempt
        kind = $Kind; sequence = $State.sequence; stage = $Stage; state = $StageState
        lastCompleted = $State.lastCompleted; stages = [ordered]@{}
        reason = $State.reason
        nextPrerequisite = if ($Decision) { $script:ordinaryReasons[$Decision.reason] }
                           elseif ($State.stop) { $script:ordinaryReasons[$State.stop.reason] }
                           elseif ($Kind -ceq 'result') { 'none' } else { $State.nextStage }
        setupCount = Select-OrdinaryCount $State.setupCount
        setupInstallCount = Select-OrdinaryCount $State.installCalls
        setupStatusCount = Select-OrdinaryCount $State.statusCalls
        launcherCount = Select-OrdinaryCount $State.launcherCount
        installedRoot = Select-OrdinaryEnum $State.installedRoot @('not installed','runner disposal pending')
        installedProcess = Select-OrdinaryEnum $State.installedProcess @('unobserved','bound','exited')
        staging = Select-OrdinaryEnum $State.staging @('not needed','removed')
        comparisons = [ordered]@{}
    }
    foreach ($key in $script:ordinaryStageLimits.Keys) { $record.stages[$key] = $State.stages[$key] }
    foreach ($key in $script:ordinaryComparisons) {
        if ($Fact -and $Fact.Contains($key)) { $record.comparisons[$key] = if ($Fact[$key] -is [bool]) { $Fact[$key] } }
    }
    foreach ($key in @('integrity','childIntegrity')) {
        if ($Fact -and $Fact.Contains($key)) {
            $record.comparisons[$key] = Select-OrdinaryEnum $Fact[$key] @('untrusted','low','medium','high','system','protected','other')
        }
    }
    if (!$State.image -and $Fact -and $Stage -eq 'initial eligibility') {
        $State.image = [ordered]@{
            image = if (Test-OrdinaryValue $Fact.image $script:ordinaryImagePattern) { $Fact.image }
            imageVersion = if (Test-OrdinaryValue $Fact.imageVersion $script:ordinaryImageVersionPattern) { $Fact.imageVersion }
            windowsBuild = if (Test-OrdinaryValue $Fact.windowsBuild '^10\.0\.[0-9]{4,6}(?:\.[0-9]{1,6})?\z') { $Fact.windowsBuild }
            osArchitecture = Select-OrdinaryEnum $Fact.osArchitecture @('X86','X64','Arm','Arm64')
            verifierArchitecture = Select-OrdinaryEnum $Fact.verifierArchitecture @('X86','X64','Arm','Arm64')
        }
    }
    if ($State.image) { $record.runner = $State.image }
    if ($State.stop) { $record.stopReason = $State.stop.reason }
    if ($State.packageEvidence.Count) { $record.package = [ordered]@{} + $State.packageEvidence }
    if ($State.liveImage) { $record.liveImageSha256 = $State.liveImage }
    if ($Kind -ceq 'result') {
        $record.result = $State.result
        if ($State.refusalBasis) { $record.refusalBasis = $State.refusalBasis }
        foreach ($key in @('foreground','released','normalExit','resourcesReleased')) {
            if ($State.finalComparisons.Contains($key)) { $record.comparisons[$key] = $State.finalComparisons[$key] }
        }
        if ($State.teardownReason) { $record.teardownReason = $State.teardownReason }
        if ($State.cleanupReason) { $record.cleanupReason = $State.cleanupReason }
    }
    & $Publish $record
}

function Invoke-OrdinaryObservation([scriptblock]$Probe, [string]$Stage, $Context, $Deadline) {
    # Box a single structured observation and capture every redirectable stream from the probe.
    try {
        $captured = @(& $Probe $Stage $Context $Deadline *>&1)
        $facts = @($captured | Where-Object { $_ -is [System.Collections.IDictionary] })
        if ($facts.Count -eq 1) { return $facts[0] }
    } catch {
        if ($_.Exception -is [OperationCanceledException] -or $_.Exception -is [System.Management.Automation.PipelineStoppedException]) {
            throw [OperationCanceledException]::new()
        }
    }
    @{}
}

function New-OrdinaryDeadline([int]$Seconds) {
    [Diagnostics.Stopwatch]::GetTimestamp() + [long]$Seconds * [Diagnostics.Stopwatch]::Frequency
}

function Get-OrdinaryRemaining([long]$Deadline) {
    [int][Math]::Clamp([Math]::Floor(1000.0 * ($Deadline - [Diagnostics.Stopwatch]::GetTimestamp()) /
        [Diagnostics.Stopwatch]::Frequency), 0, [int]::MaxValue)
}

function Update-OrdinaryPackageEvidence($Record, $Fact, $Pins) {
    if ($null -eq (Get-OrdinaryPackageDecision $Fact $Pins run)) {
        $Record.runId = $Pins.runId
        $Record.workflowRevision = $Pins.workflowRevision
        $Record.attempt = $Pins.attempt
    }
    if ($null -eq (Get-OrdinaryPackageDecision $Fact $Pins job)) { $Record.jobId = $Pins.jobId }
    if ($null -eq (Get-OrdinaryPackageDecision $Fact $Pins 'artifact identity')) {
        $Record.artifactId = $Pins.artifactId
    }
    if ($null -eq (Get-OrdinaryPackageDecision $Fact $Pins outer)) { $Record.outerSha256 = $Pins.outerSha256 }
    if ($null -eq (Get-OrdinaryPackageDecision $Fact $Pins zip)) { $Record.zipSha256 = $Pins.zipSha256 }
    if ($null -eq (Get-OrdinaryPackageDecision $Fact $Pins)) {
        $Record.productRevision = $Pins.productRevision
        $Record.setupSha256 = $Fact.members.setupSha256
        $Record.launcherSha256 = $Fact.members.setupSha256
        $Record.manifestSha256 = $Fact.members.manifestSha256
    }
}

function Invoke-OrdinaryLaunchAttempt($Identity, $Pins, [scriptblock]$Probe, [scriptblock]$Publish) {
    Set-StrictMode -Off
    if (!(Test-OrdinaryValue $Identity.workflowRevision '^[a-f0-9]{40}\z') -or
        !(Test-OrdinaryValue $Identity.runId '^[1-9][0-9]{0,17}\z') -or $Identity.attempt -cne '1') { return }
    $State = @{
        identity = $Identity; stages = @{}; sequence = [int]$Identity.firstSequence; lastCompleted = $null; stop = $null
        setupCount = 0; installCalls = 0; statusCalls = 0; launcherCount = 0
        installedRoot = 'not installed'; installedProcess = 'unobserved'; staging = 'not needed'
        packageEvidence = [ordered]@{}; finalComparisons = @{}; reason = 'none'
    }
    $context = @{pins = $Pins}
    $stages = @($script:ordinaryStageLimits.Keys)
    foreach ($stage in $stages) { $State.stages[$stage] = 'NOT_RUN' }
    try {
        $State.nextStage = 'initial eligibility'
        Publish-OrdinaryRecord $State $Publish checkpoint 'source binding' CONFIRMED $null $null
        for ($index = 1; $index -lt $stages.Count; $index++) {
            $stage = $stages[$index]
            # Teardown can continue after a blocked observation, while the stopping checkpoint stays fixed.
            if ($stage -eq 'normal close' -and !$context.bound) { continue }
            if ($State.stop -and $stage -notin @('normal close','cleanup') -and
                !($stage -eq 'foreground' -and $context.bound)) { continue }
            $State.nextStage = $stage
            if ($stage -eq 'package verification') { $State.staging = 'unknown' }
            if ($stage -eq 'verified Setup') {
                $State.setupCount = $State.installCalls = $State.statusCalls = $null
                $State.installedRoot = 'unknown'
            }
            if ($stage -eq 'launch and child binding') {
                $State.launcherCount = $null
                $State.installedProcess = 'unknown'
                $launchDeadline = New-OrdinaryDeadline 25
            }
            $deadline = if ($stage -in @('launch and child binding','child rights','foreground')) { $launchDeadline }
                        else { New-OrdinaryDeadline $script:ordinaryStageLimits[$stage] }
            Publish-OrdinaryRecord $State $Publish checkpoint $stage STARTED $null $null
            $fact = Invoke-OrdinaryObservation $Probe $stage $context $deadline
            $decision = $null
            switch ($stage) {
                { $_ -in @('initial eligibility','pre-Setup eligibility','pre-launch eligibility') } {
                    $decision = Get-OrdinaryContextDecision $fact $context.initial $stage
                    if (!$decision -and $stage -eq 'initial eligibility') { $context.initial = $fact }
                }
                'package verification' {
                    $decision = Get-OrdinaryPackageDecision $fact $Pins
                    Update-OrdinaryPackageEvidence $State.packageEvidence $fact $Pins
                    if (!$decision) { $context.members = $fact.members }
                }
                'verified Setup' {
                    $State.installCalls = Select-OrdinaryCount $fact.installCalls
                    $State.statusCalls = Select-OrdinaryCount $fact.statusCalls
                    $same = $true
                    foreach ($key in @('sourceRevision','carrierRevision','archiveSha256','setupSha256','manifestSha256','desktopSha256','cliSha256')) {
                        if ($fact[$key] -cne $context.members[$key]) { $same = $false }
                    }
                    if ($fact.installedRootVerified -eq $true -and $fact.defaultInstallation -ceq 'PASS' -and
                        $same -and $State.installCalls -eq 1 -and $State.statusCalls -eq 1) {
                        $State.setupCount = 1
                        $State.installedRoot = 'runner disposal pending'
                    } elseif ($State.installCalls -eq 0 -and $State.statusCalls -eq 0) {
                        $State.setupCount = 0
                        $State.installedRoot = 'not installed'
                        $decision = Get-OrdinaryDecision UNKNOWN setup_unconfirmed runner
                    } else { $decision = Get-OrdinaryDecision UNKNOWN setup_unconfirmed runner }
                }
                'launch and child binding' {
                    $State.launcherCount = Select-OrdinaryCount $fact.launcherCount
                    $context.bound = $State.launcherCount -eq 1 -and $fact.imageSha256 -ceq $context.members.desktopSha256
                    foreach ($key in @('singleChild','parent','start','user','session','image','nativeImage','launcherExited')) {
                        $context.bound = $context.bound -and $fact[$key] -is [bool] -and $fact[$key]
                    }
                    if ($context.bound) {
                        $State.installedProcess = 'bound'
                        $State.liveImage = $fact.imageSha256
                    } else {
                        if ($State.launcherCount -eq 0) { $State.installedProcess = 'unobserved' }
                        $decision = Get-OrdinaryDecision UNKNOWN child_binding_unknown 'stock launch' }
                }
                'child rights' {
                    $fact.childElevated = $fact.elevated
                    $fact.childIntegrity = $fact.integrity
                    $fact.childAdministratorEnabled = $fact.administratorEnabled
                    foreach ($key in @('elevated','integrity','administratorEnabled')) { $fact.Remove($key) }
                    if ($fact.childElevated -isnot [bool] -or $fact.childAdministratorEnabled -isnot [bool] -or
                        $fact.childIntegrity -cnotin @('untrusted','low','medium','high','system','protected','other')) {
                        $decision = Get-OrdinaryDecision UNKNOWN child_token_unknown 'stock launch'
                    } elseif ($fact.childElevated -or $fact.childAdministratorEnabled -or $fact.childIntegrity -cne 'medium') {
                        $decision = Get-OrdinaryDecision REFUSED child_rights_disqualified 'stock launch'
                    }
                }
                foreground {
                    $qualified = $true
                    foreach ($key in @('owned','visible','nonMinimized','uncloaked','topLevel')) {
                        $qualified = $qualified -and $fact[$key] -is [bool] -and $fact[$key]
                    }
                    $State.finalComparisons.foreground = if ($qualified -and $fact.foreground -is [bool]) { $fact.foreground }
                    if (!$qualified -or $fact.foreground -isnot [bool] -or (!$fact.foreground -and $fact.coverageComplete -ne $true)) {
                        $decision = Get-OrdinaryDecision UNKNOWN foreground_unknown 'stock launch'
                    } elseif (!$fact.foreground) {
                        # Keep observing teardown. This refusal is conclusive only when teardown completes.
                        $State.background = $true
                        $decision = Get-OrdinaryDecision REFUSED foreground_not_observed 'stock launch'
                    }
                }
                'normal close' {
                    $settled = $true
                    foreach ($key in @('requested','normalExit','released','resourcesReleased')) {
                        $settled = $settled -and $fact[$key] -is [bool] -and $fact[$key]
                        if ($fact[$key] -is [bool]) { $State.finalComparisons[$key] = $fact[$key] }
                    }
                    if ($fact.normalExit -eq $true) { $State.installedProcess = 'exited' }
                    if (!$settled) {
                        $State.teardownReason = 'close_unconfirmed'
                        $decision = Get-OrdinaryDecision UNKNOWN close_unconfirmed 'stock launch'
                    }
                }
                cleanup {
                    $State.staging = $fact.staging
                    if ($State.staging -cnotin @('removed','not needed') -or
                        ($State.staging -ceq 'not needed' -and $context.members)) {
                        $State.cleanupReason = 'cleanup_unconfirmed'
                        $decision = Get-OrdinaryDecision UNKNOWN cleanup_unconfirmed runner
                    }
                }
            }
            $stageState = if ($decision) { $decision.state } else { 'CONFIRMED' }
            if ($index + 1 -lt $stages.Count) { $State.nextStage = $stages[$index + 1] }
            Publish-OrdinaryRecord $State $Publish checkpoint $stage $stageState $decision $fact
            if (!$State.stop -and $decision -and $decision.reason -ne 'foreground_not_observed') { $State.stop = $decision }
        }
        $final = $State.stop
        if (!$final -and $State.background) { $final = Get-OrdinaryDecision REFUSED foreground_not_observed 'stock launch' }
        $State.reason = if ($final) { $final.reason } else { 'none' }
        $State.result = if (!$final) { 'PASS' }
                        elseif ($final.state -eq 'REFUSED' -and !$State.teardownReason -and !$State.cleanupReason) { 'HOLD' }
                        else { 'INCOMPLETE' }
        if ($State.result -ceq 'HOLD') { $State.refusalBasis = $final.basis }
        Publish-OrdinaryRecord $State $Publish result cleanup $State.stages.cleanup $final $null
    } catch {
        if ($_.Exception -isnot [OperationCanceledException] -and $_.Exception -isnot [System.Management.Automation.PipelineStoppedException]) { throw }
    }
}

function Initialize-OrdinaryWindowsProbe {
    if ('OrdinaryWindowsProbe' -as [type]) { return }
    Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Text;
using Microsoft.Win32.SafeHandles;

public static class OrdinaryWindowsProbe
{
    const uint QueryAndSynchronize = 0x101000;
    [DllImport("kernel32", SetLastError = true)]
    static extern SafeProcessHandle OpenProcess(uint access, bool inherit, int id);
    [DllImport("kernel32", SetLastError = true)]
    static extern bool GetProcessTimes(SafeProcessHandle process, out long created, out long exited, out long kernel, out long user);
    [DllImport("kernel32", SetLastError = true)]
    static extern bool GetExitCodeProcess(SafeProcessHandle process, out uint exit);
    [DllImport("kernel32", SetLastError = true)]
    static extern uint WaitForSingleObject(SafeProcessHandle process, uint milliseconds);
    [DllImport("kernel32", SetLastError = true)]
    static extern bool IsWow64Process2(SafeProcessHandle process, out ushort machine, out ushort native);
    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool QueryFullProcessImageName(SafeProcessHandle process, uint flags, StringBuilder image, ref uint length);
    [DllImport("kernel32", SetLastError = true)]
    static extern bool ProcessIdToSessionId(int pid, out uint session);
    [DllImport("kernel32")] static extern uint GetCurrentThreadId();
    [DllImport("kernel32")] static extern uint WTSGetActiveConsoleSessionId();
    [DllImport("kernel32", SetLastError = true)]
    static extern bool CompareObjectHandles(IntPtr first, IntPtr second);
    [DllImport("ntdll")]
    static extern int NtQueryObject(IntPtr handle, int kind, IntPtr data, int bytes, out int needed);

    [DllImport("advapi32", SetLastError = true)]
    static extern bool OpenProcessToken(SafeProcessHandle process, uint access, out SafeAccessTokenHandle token);
    [DllImport("advapi32", SetLastError = true)]
    static extern bool GetTokenInformation(SafeAccessTokenHandle token, int kind, IntPtr data, int size, out int needed);
    [DllImport("userenv", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool GetUserProfileDirectory(SafeAccessTokenHandle token, StringBuilder path, ref uint size);
    [DllImport("shell32")]
    static extern int SHGetKnownFolderPath(ref Guid folder, uint flags, IntPtr token, out IntPtr path);

    [DllImport("wtsapi32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool WTSQuerySessionInformation(IntPtr server, uint session, int kind, out IntPtr buffer, out uint bytes);
    [DllImport("wtsapi32")] static extern void WTSFreeMemory(IntPtr buffer);
    [DllImport("user32")] static extern IntPtr GetProcessWindowStation();
    [DllImport("user32", SetLastError = true)] static extern IntPtr GetThreadDesktop(uint thread);
    [DllImport("user32", SetLastError = true)] static extern IntPtr OpenInputDesktop(uint flags, bool inherit, uint access);
    [DllImport("user32", SetLastError = true)] static extern bool CloseDesktop(IntPtr desktop);
    [DllImport("user32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool GetUserObjectInformation(IntPtr handle, int kind, IntPtr data, uint length, out uint needed);

    [DllImport("kernel32", SetLastError = true)]
    static extern SafeFileHandle CreateToolhelp32Snapshot(uint flags, uint process);
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct ProcessRow
    {
        public uint Size, Usage, Pid;
        public IntPtr Heap;
        public uint Module, Threads, Parent;
        public int Priority;
        public uint Flags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)] public string Name;
    }
    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool Process32First(SafeFileHandle snapshot, ref ProcessRow row);
    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern bool Process32Next(SafeFileHandle snapshot, ref ProcessRow row);

    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern SafeFileHandle CreateFile(string path, uint access, uint share, IntPtr security, uint mode, uint flags, IntPtr template);
    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern uint GetFinalPathNameByHandle(SafeFileHandle file, StringBuilder path, uint capacity, uint flags);
    [StructLayout(LayoutKind.Sequential)]
    struct FileIdentity
    {
        public ulong Volume, First, Second;
    }
    [DllImport("kernel32", SetLastError = true)]
    static extern bool GetFileInformationByHandleEx(SafeFileHandle file, int kind, out FileIdentity data, uint bytes);
    [DllImport("advapi32")]
    static extern uint GetSecurityInfo(SafeFileHandle file, int type, uint request, out IntPtr owner,
        IntPtr group, IntPtr dacl, IntPtr sacl, out IntPtr descriptor);
    [DllImport("kernel32")] static extern IntPtr LocalFree(IntPtr memory);

    [DllImport("user32")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32")] static extern bool IsWindow(IntPtr window);
    [DllImport("user32")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32")] static extern bool IsIconic(IntPtr window);
    [DllImport("user32")] static extern IntPtr GetAncestor(IntPtr window, uint kind);
    [DllImport("dwmapi")] static extern int DwmGetWindowAttribute(IntPtr window, int kind, out int value, int bytes);
    [DllImport("user32", SetLastError = true)]
    static extern uint GetWindowThreadProcessId(IntPtr window, out int pid);
    [DllImport("user32", SetLastError = true)]
    static extern bool PostMessage(IntPtr window, uint message, IntPtr wparam, IntPtr lparam);
    delegate bool WindowVisitor(IntPtr window, IntPtr state);
    [DllImport("user32", SetLastError = true)]
    static extern bool EnumWindows(WindowVisitor visitor, IntPtr state);
    delegate void WindowEvent(IntPtr hook, uint type, IntPtr window, int objectId, int childId, uint thread, uint time);
    [DllImport("user32", SetLastError = true)]
    static extern IntPtr SetWinEventHook(uint first, uint last, IntPtr module, WindowEvent callback,
        uint process, uint thread, uint flags);
    [DllImport("user32", SetLastError = true)] static extern bool UnhookWinEvent(IntPtr hook);
    [StructLayout(LayoutKind.Sequential)]
    struct Message
    {
        public IntPtr Window;
        public uint Id;
        public UIntPtr WParam;
        public IntPtr LParam;
        public uint Time, X, Y, Private;
    }
    [DllImport("user32")] static extern bool PeekMessage(out Message message, IntPtr window, uint min, uint max, uint flags);
    [DllImport("user32")] static extern IntPtr DispatchMessage(ref Message message);

    static Win32Exception NativeError() { return new Win32Exception(Marshal.GetLastWin32Error()); }

    public static SafeProcessHandle ReadProcess(int id)
    {
        var handle = OpenProcess(QueryAndSynchronize, false, id);
        if (!handle.IsInvalid) return handle;
        int error = Marshal.GetLastWin32Error();
        handle.Dispose();
        throw new Win32Exception(error);
    }

    public static long Started(SafeProcessHandle handle)
    {
        long created, exited, kernel, user;
        if (!GetProcessTimes(handle, out created, out exited, out kernel, out user)) throw NativeError();
        return created;
    }

    public static bool Alive(SafeProcessHandle handle)
    {
        uint state = WaitForSingleObject(handle, 0);
        if (state == 0) return false;
        if (state == 258) return true;
        throw NativeError();
    }

    public static uint ExitCode(SafeProcessHandle handle)
    {
        uint exit;
        if (Alive(handle) || !GetExitCodeProcess(handle, out exit)) throw NativeError();
        return exit;
    }

    public static uint Session(int id)
    {
        uint value;
        if (!ProcessIdToSessionId(id, out value)) throw NativeError();
        return value;
    }

    public static bool NativeArm64(SafeProcessHandle handle)
    {
        ushort machine, native;
        if (!IsWow64Process2(handle, out machine, out native)) throw NativeError();
        return machine == 0 && native == 0xAA64;
    }

    public static string Image(SafeProcessHandle handle)
    {
        var path = new StringBuilder(32768);
        uint length = (uint)path.Capacity;
        if (!QueryFullProcessImageName(handle, 0, path, ref length)) throw NativeError();
        return path.ToString();
    }

    public static SafeAccessTokenHandle Token(SafeProcessHandle handle)
    {
        SafeAccessTokenHandle token;
        if (!OpenProcessToken(handle, 8, out token)) throw NativeError();
        return token;
    }

    static T TokenInfo<T>(SafeAccessTokenHandle token, int kind, Func<IntPtr, T> convert)
    {
        int needed;
        GetTokenInformation(token, kind, IntPtr.Zero, 0, out needed);
        if (needed <= 0 || needed > 65536) throw NativeError();
        var data = Marshal.AllocHGlobal(needed);
        try
        {
            if (!GetTokenInformation(token, kind, data, needed, out needed)) throw NativeError();
            return convert(data);
        }
        finally { Marshal.FreeHGlobal(data); }
    }

    public static string User(SafeAccessTokenHandle token)
    {
        return TokenInfo(token, 1, data => new SecurityIdentifier(Marshal.ReadIntPtr(data)).Value);
    }

    public static uint TokenSession(SafeAccessTokenHandle token)
    {
        return TokenInfo(token, 12, data => unchecked((uint)Marshal.ReadInt32(data)));
    }

    public static bool Elevated(SafeAccessTokenHandle token)
    {
        return TokenInfo(token, 20, data => Marshal.ReadInt32(data) != 0);
    }

    public static string Integrity(SafeAccessTokenHandle token)
    {
        return TokenInfo(token, 25, data => {
            var sid = new SecurityIdentifier(Marshal.ReadIntPtr(data)).Value;
            if (!sid.StartsWith("S-1-16-", StringComparison.Ordinal)) throw new InvalidDataException();
            int rid = Int32.Parse(sid.Substring(7), System.Globalization.CultureInfo.InvariantCulture);
            switch (rid)
            {
                case 0: return "untrusted";
                case 4096: return "low";
                case 8192: return "medium";
                case 12288: return "high";
                case 16384: return "system";
                case 20480: return "protected";
                default: return "other";
            }
        });
    }

    public static bool AdministratorEnabled(SafeAccessTokenHandle token)
    {
        return TokenInfo(token, 2, data => {
            int count = Marshal.ReadInt32(data);
            if (count < 0 || count > 2048) throw new InvalidDataException();
            int offset = IntPtr.Size;
            for (int i = 0; i < count; i++, offset += 2 * IntPtr.Size)
            {
                var sid = new SecurityIdentifier(Marshal.ReadIntPtr(data, offset));
                if (!sid.IsWellKnown(WellKnownSidType.BuiltinAdministratorsSid)) continue;
                int flags = Marshal.ReadInt32(data, offset + IntPtr.Size);
                return (flags & 4) != 0 && (flags & 16) == 0;
            }
            return false;
        });
    }

    public static string Profile(SafeAccessTokenHandle token)
    {
        var path = new StringBuilder(32768);
        uint capacity = (uint)path.Capacity;
        if (!GetUserProfileDirectory(token, path, ref capacity)) throw NativeError();
        return path.ToString();
    }

    public static string CurrentLocalAppData()
    {
        Guid folder = new Guid("F1B32785-6FBA-4FCF-9D55-7B8E7F157091");
        IntPtr path;
        int result = SHGetKnownFolderPath(ref folder, 0x4000, IntPtr.Zero, out path);
        try
        {
            Marshal.ThrowExceptionForHR(result);
            return Marshal.PtrToStringUni(path);
        }
        finally { Marshal.FreeCoTaskMem(path); }
    }

    public sealed class FileBinding
    {
        public string Path, Identity, Owner;
    }

    public static FileBinding Resolve(string path, bool owner)
    {
        if (!Path.IsPathFullyQualified(path)) throw new InvalidDataException();
        using (var file = CreateFile(path, owner ? 0x20080u : 0x80u, 7, IntPtr.Zero, 3, 0x02000000, IntPtr.Zero))
        {
            if (file.IsInvalid) throw NativeError();
            return BindFile(file, owner);
        }
    }

    public static FileBinding BindFile(SafeFileHandle file, bool owner = false)
    {
        if (file.IsInvalid) throw new InvalidDataException();
        // Require a resolved volume GUID path. Unavailable or remote mappings stay unknown.
        var name = new StringBuilder(32768);
        uint length = GetFinalPathNameByHandle(file, name, (uint)name.Capacity, 1);
        if (length == 0 || length >= name.Capacity || !name.ToString().StartsWith(@"\\?\Volume{", StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException();
        FileIdentity id;
        if (!GetFileInformationByHandleEx(file, 18, out id, 24)) throw NativeError();
        var binding = new FileBinding { Path = name.ToString().TrimEnd('\\').ToUpperInvariant(),
            Identity = id.Volume.ToString("X16") + id.First.ToString("X16") + id.Second.ToString("X16") };
        if (owner)
        {
            IntPtr sid, descriptor;
            uint error = GetSecurityInfo(file, 1, 1, out sid, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, out descriptor);
            try
            {
                if (error != 0 || sid == IntPtr.Zero) throw new Win32Exception((int)error);
                binding.Owner = new SecurityIdentifier(sid).Value;
            }
            finally { if (descriptor != IntPtr.Zero) LocalFree(descriptor); }
        }
        return binding;
    }

    public sealed class ConsoleBinding
    {
        public uint ActiveId;
        public bool? Active, Connected, SameSession, Station, DefaultDesktop, Thread;
        public uint ThreadId;
    }

    static T ReadSession<T>(uint session, int info, uint minimum, Func<IntPtr, T> read)
    {
        IntPtr buffer;
        uint length;
        if (!WTSQuerySessionInformation(IntPtr.Zero, session, info, out buffer, out length)) throw NativeError();
        try
        {
            if (length < minimum || buffer == IntPtr.Zero) throw new InvalidDataException();
            return read(buffer);
        }
        finally { WTSFreeMemory(buffer); }
    }

    static string UserObjectName(IntPtr handle)
    {
        string name = ReadUserObject(handle, 2, 1024, data => Marshal.PtrToStringUni(data));
        if (String.IsNullOrEmpty(name)) throw new InvalidDataException();
        return name;
    }

    static T ReadUserObject<T>(IntPtr handle, int kind, uint bytes, Func<IntPtr, T> read)
    {
        if (handle == IntPtr.Zero) throw new InvalidDataException();
        var data = Marshal.AllocHGlobal((int)bytes);
        try
        {
            uint needed;
            if (!GetUserObjectInformation(handle, kind, data, bytes, out needed) || needed > bytes) throw NativeError();
            return read(data);
        }
        finally { Marshal.FreeHGlobal(data); }
    }

    static string KernelObjectName(IntPtr handle)
    {
        var data = Marshal.AllocHGlobal(4096);
        try
        {
            int needed;
            if (NtQueryObject(handle, 1, data, 4096, out needed) != 0) return null;
            int length = Marshal.ReadInt16(data);
            IntPtr name = Marshal.ReadIntPtr(data, IntPtr.Size);
            long offset = name.ToInt64() - data.ToInt64();
            if (length <= 0 || length % 2 != 0 || offset < 0 || offset + length > 4096) return null;
            return Marshal.PtrToStringUni(name, length / 2);
        }
        finally { Marshal.FreeHGlobal(data); }
    }

    public static bool? SameDesktop(uint session, string inputName, string threadName,
        bool sameObject, string inputObject, string threadObject)
    {
        if (String.IsNullOrEmpty(inputName) || String.IsNullOrEmpty(threadName)) return null;
        if (!String.Equals(threadName, inputName, StringComparison.OrdinalIgnoreCase)) return sameObject ? (bool?)null : false;
        if (sameObject) return true;
        string separator = ((char)92).ToString();
        string station = String.Join(separator, "", "Windows", "WindowStations", "WinSta0", inputName);
        string expected = String.Join(separator, "", "Sessions", session.ToString(System.Globalization.CultureInfo.InvariantCulture)) + station;
        bool inputQualified = String.Equals(inputObject, expected, StringComparison.OrdinalIgnoreCase) ||
            (session == 0 && String.Equals(inputObject, station, StringComparison.OrdinalIgnoreCase));
        if (!inputQualified || !QualifiedDesktopName(threadObject)) return null;
        return String.Equals(inputObject, threadObject, StringComparison.OrdinalIgnoreCase);
    }

    static bool QualifiedDesktopName(string value)
    {
        if (value == null) return false;
        string[] fields = value.Split((char)92);
        if (fields[0].Length != 0) return false;
        uint session;
        int offset = fields.Length == 5 ? 1 :
            (fields.Length == 7 && fields[1].Equals("Sessions", StringComparison.OrdinalIgnoreCase) &&
             UInt32.TryParse(fields[2], out session) ? 3 : 0);
        return offset != 0 && fields[offset].Equals("Windows", StringComparison.OrdinalIgnoreCase) &&
            fields[offset + 1].Equals("WindowStations", StringComparison.OrdinalIgnoreCase) &&
            fields[offset + 2].Length != 0 && fields[offset + 3].Length != 0;
    }

    public static ConsoleBinding ReadConsole(int pid, uint tokenSession)
    {
        var result = new ConsoleBinding { ActiveId = WTSGetActiveConsoleSessionId(), ThreadId = GetCurrentThreadId() };
        result.Active = result.ActiveId != UInt32.MaxValue;
        if (result.Active != true) return result;
        try
        {
            result.SameSession = Session(pid) == result.ActiveId && tokenSession == result.ActiveId;
            int connected = ReadSession(result.ActiveId, 8, 4, data => Marshal.ReadInt32(data));
            short protocol = ReadSession(result.ActiveId, 16, 2, data => Marshal.ReadInt16(data));
            string console = ReadSession(result.ActiveId, 6, 2, Marshal.PtrToStringUni);
            if (connected < 0 || connected > 9 || (connected == 0 && String.IsNullOrEmpty(console))) return result;
            result.Connected = connected == 0 && protocol == 0 && String.Equals(console, "Console", StringComparison.OrdinalIgnoreCase);
            if (result.Connected != true || result.SameSession != true) return result;
            IntPtr station = GetProcessWindowStation();
            string stationName = UserObjectName(station);
            bool visible = ReadUserObject(station, 1, 12, data => (Marshal.ReadInt32(data, 8) & 1) != 0);
            result.Station = visible && String.Equals(stationName, "WinSta0", StringComparison.OrdinalIgnoreCase);
            if (result.Station != true) return result;

            // Both handles come from the already attached station. Verify active input and object identity.
            IntPtr input = OpenInputDesktop(0, false, 1);
            if (input == IntPtr.Zero) return result;
            try
            {
                string inputName = UserObjectName(input);
                if (!ReadUserObject(input, 6, 4, data => Marshal.ReadInt32(data) != 0)) return result;
                result.DefaultDesktop = String.Equals(inputName, "Default", StringComparison.OrdinalIgnoreCase);
                IntPtr thread = GetThreadDesktop(result.ThreadId);
                string threadName = UserObjectName(thread);
                bool sameObject = CompareObjectHandles(input, thread);
                string inputObject = null, threadObject = null;
                if (!sameObject)
                {
                    inputObject = KernelObjectName(input);
                    threadObject = KernelObjectName(thread);
                }
                result.Thread = SameDesktop(result.ActiveId, inputName, threadName, sameObject, inputObject, threadObject);
                if (!ReadUserObject(input, 6, 4, data => Marshal.ReadInt32(data) != 0))
                    result.DefaultDesktop = result.Thread = null;
            }
            finally { CloseDesktop(input); }
            if (WTSGetActiveConsoleSessionId() != result.ActiveId ||
                ReadSession(result.ActiveId, 8, 4, data => Marshal.ReadInt32(data)) != connected ||
                GetProcessWindowStation() != station)
            {
                result.Connected = null;
                result.Station = result.DefaultDesktop = result.Thread = null;
            }
        }
        catch (Win32Exception) { result.Station = result.DefaultDesktop = result.Thread = null; }
        catch (InvalidDataException) { result.Station = result.DefaultDesktop = result.Thread = null; }
        return result;
    }

    public sealed class ProcessEntry
    {
        public int Id, Parent;
        public string Name;
    }

    public static ProcessEntry[] Processes()
    {
        using (var snapshot = CreateToolhelp32Snapshot(2, 0))
        {
            var row = new ProcessRow { Size = (uint)Marshal.SizeOf<ProcessRow>() };
            if (snapshot.IsInvalid || !Process32First(snapshot, ref row)) throw NativeError();
            var list = new List<ProcessEntry>();
            do { list.Add(new ProcessEntry { Id = (int)row.Pid, Parent = (int)row.Parent, Name = row.Name }); }
            while (Process32Next(snapshot, ref row));
            if (Marshal.GetLastWin32Error() != 18) throw NativeError();
            return list.ToArray();
        }
    }

    public sealed class WindowBinding
    {
        public IntPtr Handle;
        public uint Thread;
        public bool SearchComplete;
        public int Candidates;
        public bool? Owned, Visible, NonMinimized, Uncloaked, TopLevel, Foreground;
    }

    public static WindowBinding ReadWindow(int pid)
    {
        var windows = new List<IntPtr>();
        bool uncertain = false;
        if (!EnumWindows((window, ignored) => {
            int owner;
            uint thread = GetWindowThreadProcessId(window, out owner);
            if (thread == 0) { uncertain = true; return true; }
            if (owner == pid && IsWindowVisible(window) && GetAncestor(window, 2) == window) windows.Add(window);
            return true;
        }, IntPtr.Zero) || uncertain) return new WindowBinding();
        var result = new WindowBinding { SearchComplete = true, Candidates = windows.Count };
        if (windows.Count != 1) return result;

        IntPtr handle = windows[0];
        int before, after, foregroundOwner;
        result.Handle = handle;
        result.Thread = GetWindowThreadProcessId(handle, out before);
        if (result.Thread == 0 || before != pid) return result;
        result.Visible = IsWindowVisible(handle);
        result.NonMinimized = !IsIconic(handle);
        result.TopLevel = GetAncestor(handle, 2) == handle;
        int cloaked;
        if (DwmGetWindowAttribute(handle, 14, out cloaked, 4) == 0) result.Uncloaked = cloaked == 0;
        IntPtr foreground = GetForegroundWindow();
        if (foreground != IntPtr.Zero && GetWindowThreadProcessId(foreground, out foregroundOwner) != 0 &&
            GetForegroundWindow() == foreground)
            result.Foreground = foreground == handle && foregroundOwner == pid;
        uint threadAfter = GetWindowThreadProcessId(handle, out after);
        if (threadAfter != 0) result.Owned = after == pid && threadAfter == result.Thread;
        return result;
    }

    public static bool? ReadOwner(IntPtr window, uint originalThread, int originalPid)
    {
        int owner;
        uint thread = GetWindowThreadProcessId(window, out owner);
        if (thread == 0) return null;
        return owner == originalPid && thread == originalThread;
    }

    public static bool Released(IntPtr window, uint originalThread, int originalPid)
    {
        if (ReadOwner(window, originalThread, originalPid) == false) return true;
        // An invalid HWND on two independent API reads is positive lifetime evidence.
        return !IsWindow(window) && ReadOwner(window, originalThread, originalPid) == null && !IsWindow(window);
    }

    public static bool RequestClose(IntPtr window, uint thread, int pid, SafeProcessHandle process)
    {
        return Alive(process) && ReadOwner(window, thread, pid) == true &&
            PostMessage(window, 0x0010, IntPtr.Zero, IntPtr.Zero);
    }

    public sealed class ForegroundWatch : IDisposable
    {
        readonly WindowEvent callback;
        readonly List<IntPtr> windows = new List<IntPtr>();
        readonly HashSet<int> owners = new HashSet<int>();
        readonly HashSet<IntPtr> destroyed = new HashSet<IntPtr>();
        IntPtr foregroundHook, switchHook, destroyHook;
        bool lost, lifetimeUnknown, desktopChanged;

        public ForegroundWatch()
        {
            callback = Observe;
            foregroundHook = SetWinEventHook(3, 3, IntPtr.Zero, callback, 0, 0, 0);
            switchHook = SetWinEventHook(0x20, 0x20, IntPtr.Zero, callback, 0, 0, 0);
            destroyHook = SetWinEventHook(0x8001, 0x8001, IntPtr.Zero, callback, 0, 0, 0);
            if (foregroundHook == IntPtr.Zero || switchHook == IntPtr.Zero) lost = true;
            if (destroyHook == IntPtr.Zero) lifetimeUnknown = true;
        }

        void Observe(IntPtr hook, uint type, IntPtr window, int objectId, int childId, uint thread, uint time)
        {
            if (type == 0x20) { desktopChanged = true; return; }
            if (type == 0x8001)
            {
                if (objectId == 0 && childId == 0 && window != IntPtr.Zero)
                {
                    if (destroyed.Count >= 4096) lifetimeUnknown = true;
                    else destroyed.Add(window);
                }
                return;
            }
            int owner;
            if (type != 3 || objectId != 0 || childId != 0 || windows.Count >= 4096 ||
                window == IntPtr.Zero || GetWindowThreadProcessId(window, out owner) == 0)
            {
                lost = true;
                return;
            }
            windows.Add(window);
            owners.Add(owner);
        }

        void Pump()
        {
            Message message;
            for (int i = 0; i < 4096; i++)
            {
                if (!PeekMessage(out message, IntPtr.Zero, 0, 0, 1)) return;
                DispatchMessage(ref message);
            }
            lost = lifetimeUnknown = true;
        }

        public bool SameLifetime(IntPtr window)
        {
            Pump();
            return !desktopChanged && !lifetimeUnknown && !destroyed.Contains(window);
        }

        public bool CoversBackground(IntPtr window, int pid)
        {
            return SameLifetime(window) && !lost && !windows.Contains(window) && !owners.Contains(pid);
        }

        public void Dispose()
        {
            if (foregroundHook != IntPtr.Zero) UnhookWinEvent(foregroundHook);
            if (switchHook != IntPtr.Zero) UnhookWinEvent(switchHook);
            if (destroyHook != IntPtr.Zero) UnhookWinEvent(destroyHook);
            foregroundHook = switchHook = destroyHook = IntPtr.Zero;
            GC.KeepAlive(callback);
        }
    }
}
'@ -ErrorAction Stop
}

function Read-OrdinaryAbsent([string]$Path) {
    try { $null = [IO.File]::GetAttributes($Path); $false }
    catch [IO.FileNotFoundException] { $true }
    catch [IO.DirectoryNotFoundException] { $true }
    catch { $null }
}

function Read-OrdinaryProfile($Fact, $Token) {
    $sid = $Fact.userKey
    $mapping = $loadedHive = $shellFolders = $null
    try {
        $mapping = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey(
            "SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\$sid", $false)
        if ($null -eq $mapping) { return }
        $profilePath = $mapping.GetValue('ProfileImagePath', $null)
        if (!$profilePath -or ![IO.Path]::IsPathFullyQualified($profilePath)) { return }
        $profile = [OrdinaryWindowsProbe]::Resolve([OrdinaryWindowsProbe]::Profile($Token), $false)
        $registered = [OrdinaryWindowsProbe]::Resolve($profilePath, $false)
        $Fact.profileOwner = $registered.Identity -ceq $profile.Identity -and $registered.Path -ceq $profile.Path
        if (!$Fact.profileOwner) { return }
        $Fact.profileKey = $profile.Identity + ':' + $profile.Path
        $loadedHive = [Microsoft.Win32.Registry]::Users.OpenSubKey($sid, $false)
        $Fact.profileLoaded = $null -ne $loadedHive
        if (!$Fact.profileLoaded) { return }

        # The effective token is already proved to be this primary token. Use the current-user
        # known-folder API under that identity and independently inspect the loaded SID's mapping.
        $knownPath = [OrdinaryWindowsProbe]::CurrentLocalAppData()
        $stockPath = [Environment]::GetFolderPath('LocalApplicationData')
        $shellFolders = $loadedHive.OpenSubKey('Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders', $false)
        if ($null -eq $shellFolders) { return }
        $mapValues = @($shellFolders.GetValue('Local AppData', $null),
                       $shellFolders.GetValue('{F1B32785-6FBA-4FCF-9D55-7B8E7F157091}', $null) |
                      Where-Object { $_ -is [string] -and $_.Length } | Select-Object -Unique)
        if (!$mapValues.Count -or !$knownPath -or !$stockPath) { return }
        $known = [OrdinaryWindowsProbe]::Resolve($knownPath, $true)
        $stock = [OrdinaryWindowsProbe]::Resolve($stockPath, $false)
        $mappings = @($mapValues | ForEach-Object { [OrdinaryWindowsProbe]::Resolve($_, $false) })
        if ($mappings.Count -gt 1 -and ($mappings[0].Identity -cne $mappings[1].Identity -or
            $mappings[0].Path -cne $mappings[1].Path)) { return }
        $userBinding = $mappings[0]
        $Fact.localAppData = $known.Identity -ceq $stock.Identity -and $known.Path -ceq $stock.Path -and
            $known.Identity -ceq $userBinding.Identity -and $known.Path -ceq $userBinding.Path -and $known.Owner -ceq $sid
        if ($Fact.localAppData) {
            $Fact.folderKey = $known.Identity + ':' + $known.Path
            $Fact.localPath = $stockPath
            $Fact.resolvedLocalPath = $known.Path
        }
    } catch { }
    finally {
        if ($shellFolders) { $shellFolders.Dispose() }
        if ($loadedHive) { $loadedHive.Dispose() }
        if ($mapping) { $mapping.Dispose() }
    }
}

function Read-OrdinaryContext([string]$Stage, [long]$Deadline) {
    $fact = @{
        image = $env:ImageOS; imageVersion = $env:ImageVersion
        windows = [Environment]::OSVersion.Platform -eq 'Win32NT'
        windowsBuild = [Environment]::OSVersion.Version.ToString()
        osArchitecture = [Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
        verifierArchitecture = [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture.ToString()
    }
    if (!$fact.windows -or $fact.osArchitecture -cne 'Arm64' -or $fact.verifierArchitecture -cne 'Arm64') { return $fact }
    $process = $primary = $effective = $null
    try {
        Initialize-OrdinaryWindowsProbe
        $process = [OrdinaryWindowsProbe]::ReadProcess($PID)
        $primary = [OrdinaryWindowsProbe]::Token($process)
        if (![OrdinaryWindowsProbe]::NativeArm64($process)) { $fact.verifierArchitecture = $null; return $fact }
        $fact.elevated = [OrdinaryWindowsProbe]::Elevated($primary)
        $fact.integrity = [OrdinaryWindowsProbe]::Integrity($primary)
        $fact.administratorEnabled = [OrdinaryWindowsProbe]::AdministratorEnabled($primary)
        if ($fact.elevated -or $fact.administratorEnabled -or $fact.integrity -cne 'medium') { return $fact }
        $fact.userKey = [OrdinaryWindowsProbe]::User($primary)
        $session = [OrdinaryWindowsProbe]::TokenSession($primary)
        $effective = [Security.Principal.WindowsIdentity]::GetCurrent()
        if ($null -eq $effective.User) { return $fact }
        $fact.primaryIdentity = $effective.User.Value -ceq $fact.userKey
        $fact.effectiveContext = $fact.primaryIdentity -and $effective.ImpersonationLevel -eq 'None'
        if (!$fact.effectiveContext -or (Get-OrdinaryRemaining $Deadline) -le 0) { return $fact }
        Read-OrdinaryProfile $fact $primary

        if ((Get-OrdinaryRemaining $Deadline) -le 0) { return $fact }
        $console = [OrdinaryWindowsProbe]::ReadConsole($PID, $session)
        $fact.activeConsole = $console.Active
        $fact.consoleConnected = $console.Connected
        $fact.consoleSession = $console.SameSession
        $fact.interactiveStation = $console.Station
        $fact.defaultDesktop = $console.DefaultDesktop
        $fact.threadDesktop = $console.Thread
        $fact.threadId = $console.ThreadId
        if ($console.SameSession -eq $true) { $fact.sessionKey = $console.ActiveId }
        if ($Stage -cne 'initial eligibility' -and $fact.localAppData -eq $true) {
            $fact.appDataAbsent = Read-OrdinaryAbsent (Join-Path $fact.localPath 'com.ejupilabs.kareero')
            $programs = Join-Path $fact.localPath 'Programs'
            if ($Stage -ceq 'pre-Setup eligibility') {
                $absent = Read-OrdinaryAbsent $programs
                if ($absent -eq $true) { $fact.installationAbsent = $true }
                elseif ($absent -eq $false) {
                    $resolved = [OrdinaryWindowsProbe]::Resolve($programs, $false)
                    if ($resolved.Path -ceq ($fact.resolvedLocalPath + '\PROGRAMS') -and [IO.Directory]::Exists($programs)) {
                        $fact.installationAbsent = Read-OrdinaryAbsent (Join-Path $programs 'Kareero')
                    }
                }
            }
        }
    } catch { }
    finally {
        if ($effective) { $effective.Dispose() }
        if ($primary) { $primary.Dispose() }
        if ($process) { $process.Dispose() }
    }
    $fact
}

function New-OrdinaryProcessInfo([string]$Program, [string]$Directory, [string[]]$Arguments) {
    $info = [Diagnostics.ProcessStartInfo]::new($Program)
    $info.WorkingDirectory = $Directory
    $info.UseShellExecute = $false
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.StandardOutputEncoding = [Text.UTF8Encoding]::new($false, $true)
    $info.Environment.Clear()
    foreach ($key in @('SystemRoot','windir','SystemDrive','TEMP','TMP','PATH','PATHEXT','ComSpec','USERPROFILE',
                       'HOMEDRIVE','HOMEPATH','APPDATA','LOCALAPPDATA','ProgramData','ProgramFiles',
                       'ProgramFiles(x86)','ProgramW6432','CommonProgramFiles','CommonProgramFiles(x86)',
                       'CommonProgramW6432','OS','NUMBER_OF_PROCESSORS','PROCESSOR_ARCHITECTURE')) {
        $value = [Environment]::GetEnvironmentVariable($key)
        if ($null -ne $value) { $info.Environment[$key] = $value }
    }
    foreach ($argument in $Arguments) { $info.ArgumentList.Add($argument) }
    $info
}

function Invoke-OrdinaryReceiverQuery([string]$Endpoint, [string]$Destination) {
    if ((Get-OrdinaryRemaining $operationDeadline) -le 20 -or !$receiverToken) { return }
    $info = New-OrdinaryProcessInfo $gh $live.staging @('api', '--method', 'GET', $Endpoint)
    $info.CreateNoWindow = $true
    $info.Environment['GH_TOKEN'] = $receiverToken
    $info.Environment['GH_HOST'] = 'github.com'
    $info.Environment['GH_CONFIG_DIR'] = $live.staging
    $info.Environment['GH_PROMPT_DISABLED'] = '1'
    $info.Environment['GH_NO_UPDATE_NOTIFIER'] = '1'
    $info.Environment['GH_NO_EXTENSION_UPDATE_NOTIFIER'] = '1'
    $config = $null
    $process = [Diagnostics.Process]::Start($info)
    [void]$info.Environment.Remove('GH_TOKEN')
    try {
        $process.StandardInput.Close()
        $stderr = $process.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
        if ($Destination) {
            $config = [IO.File]::Open($Destination, 'CreateNew', 'Write', 'None')
            $stdout = $process.StandardOutput.BaseStream.CopyToAsync($config)
        } else { $stdout = $process.StandardOutput.ReadToEndAsync() }
        if (!$process.WaitForExit([Math]::Max(0, (Get-OrdinaryRemaining $operationDeadline) - 25)) -or
            $process.ExitCode -ne 0 -or ![Threading.Tasks.Task]::WaitAll(
                [Threading.Tasks.Task[]]@($stdout,$stderr), (Get-OrdinaryRemaining $operationDeadline))) { return }
        if ($Destination) { return $true }
        if ($stdout.Result.Length -le 2MB) { $stdout.Result | ConvertFrom-Json -AsHashtable -Depth 20 -ErrorAction Stop }
    } catch { }
    finally {
        if ($config) { $config.Dispose() }
        try { if (!$process.HasExited) { $process.Kill($true) } } catch { }
        $process.Dispose()
    }
}

function Read-OrdinaryPackage($Live, $Pins, [long]$OperationDeadline) {
    $result = @{}
    $live.packageProgress = @{}
    # Remove the receiver's credential from shared attempt state before any trusted or installed subprocess.
    $receiverToken = $Live.receiverToken
    $Live.receiverToken = $null
    try {
        if (!$receiverToken) { return $result }
        $temp = [OrdinaryWindowsProbe]::Resolve($env:RUNNER_TEMP, $false)
        $live.staging = Join-Path ([IO.Path]::GetFullPath($env:RUNNER_TEMP)) ('ordinary-launch-' + [Guid]::NewGuid().ToString('N'))
        $live.stagingIdentity = $null
        if ((Read-OrdinaryAbsent $live.staging) -ne $true) { return $result }
        $null = [IO.Directory]::CreateDirectory($live.staging)
        $root = [OrdinaryWindowsProbe]::Resolve($live.staging, $false)
        if ($root.Path -cne ($temp.Path + '\' + [IO.Path]::GetFileName($live.staging).ToUpperInvariant())) { return $result }
        $live.stagingIdentity = $root.Identity
        $live.stagingPath = $root.Path
        $gh = (Get-Command gh -CommandType Application | Select-Object -First 1).Source
        $receiverOptions = @{
            pins = $Pins; staging = $live.staging
            query = { param($endpoint, $destination) Invoke-OrdinaryReceiverQuery $endpoint $destination }
            decision = { param($observations, $fixed, $boundary) Get-OrdinaryPackageDecision $observations $fixed $boundary }
            checkpoint = { param($observations) $live.packageProgress = $observations.Clone() }
        }
        try {
            & (Join-Path $PSScriptRoot 'receive-windows-package.ps1') -OrdinaryLaunch $receiverOptions 3>&1 4>&1 5>&1 6>&1 |
                ForEach-Object { if ($_ -is [System.Collections.IDictionary]) { $result = $_ } }
        } catch { }
        $receiverToken = $null
        if (Get-OrdinaryPackageDecision $result $Pins zip) { return $result }
        try {
            $raw = & (Join-Path $PSScriptRoot '../application-delivery/qualify-stock-windows-archive.ps1') -VerifyOnly `
                -PackageDirectory (Join-Path $live.staging 'package') -SourceRevision $Pins.productRevision `
                -CarrierRevision $Pins.workflowRevision -ArchiveSha256 $Pins.zipSha256 -OrdinaryLaunch @{staging=$live.staging}
            $result.members = $raw | ConvertFrom-Json -AsHashtable
        } catch [IO.InvalidDataException] { $result.membersRejected = $true }
        catch { }
        $result
    } catch { $result }
    finally { $receiverToken = $null }
}

function Invoke-OrdinarySetupProgram([string]$Program, [string]$Operation) {
    $left = [Math]::Min(45000, (Get-OrdinaryRemaining $operationDeadline) - 100)
    if ($left -le 0) { throw 'setup_deadline' }
    $info = New-OrdinaryProcessInfo $Program ([IO.Path]::GetDirectoryName($Program)) @($Operation)
    $info.CreateNoWindow = $true
    $live.setupActive = $true
    $live.setupProgress[$Operation] = $null
    $process = [Diagnostics.Process]::Start($info)
    $live.setupProgress[$Operation] = 1
    $stdout = $stderr = $null
    try {
        $process.StandardInput.Close()
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
        if (!$process.WaitForExit([Math]::Max(0, [Math]::Min($left, (Get-OrdinaryRemaining $operationDeadline) - 75)))) {
            # Apply the adapter's existing timeout disposition only to this owned Setup process.
            if (!$process.HasExited) { $process.Kill() }
            $null = $process.WaitForExit([Math]::Min(5000, (Get-OrdinaryRemaining $operationDeadline)))
            throw 'setup_deadline'
        }
        if ($process.ExitCode -ne 0 -or ![Threading.Tasks.Task]::WaitAll(
                [Threading.Tasks.Task[]]@($stdout,$stderr), (Get-OrdinaryRemaining $operationDeadline))) {
            throw 'setup_unconfirmed'
        }
        if ($stdout.Result.Length -gt 32768) { throw 'setup_receipt_unconfirmed' }
        $stdout.Result | ConvertFrom-Json -AsHashtable -Depth 10 -ErrorAction Stop
    } finally {
        if ($process.HasExited -and $stdout -and $stderr -and $stdout.IsCompleted -and $stderr.IsCompleted) {
            $live.setupActive = $false
        }
        $process.Dispose()
    }
}

function Invoke-OrdinaryDefaultSetup($Live, $Context, [long]$OperationDeadline) {
    $result = @{}
    $live.setupProgress = [hashtable]::Synchronized(@{install=0;status=0})
    try {
        $pins = $context.pins
        $options = @{
            staging = $live.staging
            confirmLocal = {
                param($path)
                $binding = [OrdinaryWindowsProbe]::Resolve($path, $false)
                ($binding.Identity + ':' + $binding.Path) -ceq $context.initial.folderKey
            }
            invokeSetup = {
                param($program, $verb)
                $local = $context.initial.localPath
                $binding = [OrdinaryWindowsProbe]::Resolve($local, $false)
                if (($binding.Identity + ':' + $binding.Path) -cne $context.initial.folderKey -or
                    ($verb -ceq 'install' -and (
                        (Read-OrdinaryAbsent (Join-Path $local 'Programs/Kareero')) -ne $true -or
                        (Read-OrdinaryAbsent (Join-Path $local 'com.ejupilabs.kareero')) -ne $true))) {
                    throw 'setup_roots_unconfirmed'
                }
                Invoke-OrdinarySetupProgram $program $verb
            }
        }
        $arguments = @{
            SetupOnly = $true; PackageDirectory = Join-Path $live.staging 'package'
            EvidenceDirectory = Join-Path $live.staging 'setup'
            SourceRevision = $pins.productRevision; CarrierRevision = $pins.workflowRevision
            ArchiveSha256 = $pins.zipSha256; OrdinaryLaunch = $options
        }
        $raw = & (Join-Path $PSScriptRoot '../application-delivery/qualify-stock-windows-archive.ps1') @arguments
        $result = $raw | ConvertFrom-Json -AsHashtable
        $local = $context.initial.localPath
        $installed = Join-Path $local 'Programs/Kareero'
        $binding = [OrdinaryWindowsProbe]::Resolve($installed, $false)
        if ($binding.Path -ceq ($context.initial.resolvedLocalPath + '\PROGRAMS\KAREERO') -and
            $result.defaultInstallation -ceq 'PASS' -and $result.stage -ceq 'setup_complete') {
            $result.installedRootVerified = $true
            $live.installedPath = $installed
            $live.installedKey = $binding.Identity
        }
    } catch { }
    $result.installCalls = $live.setupProgress.install
    $result.statusCalls = $live.setupProgress.status
    $result
}

function Get-OrdinaryBoundProcess($Live) {
    if (!$live.child -or ![OrdinaryWindowsProbe]::Alive($live.child)) { return $false }
    $entries = @([OrdinaryWindowsProbe]::Processes() | Where-Object {
        $_.Parent -eq $live.launcher.Id -or $_.Name -ieq 'kareero.exe'
    })
    $matching = @($entries | Where-Object Id -EQ $live.childId)
    if ($matching.Count -ne 1 -or $matching[0].Parent -ne $live.launcher.Id) { return $false }
    foreach ($entry in $entries) {
        if ($entry.Id -eq $live.childId) { continue }
        if ($entry.Id -eq $live.launcher.Id) { continue }
        return $false
    }
    [OrdinaryWindowsProbe]::Started($live.child) -eq $live.childStart -and [OrdinaryWindowsProbe]::Alive($live.child)
}

function Read-OrdinaryLaunchResources($Live) {
    $rows = [OrdinaryWindowsProbe]::Processes()
    $pending = [Collections.Generic.HashSet[int]]::new()
    foreach ($row in $rows) {
        if ($row.Parent -eq $live.launcher.Id -and $row.Id -ne $live.childId) { return $null }
        if ($row.Id -eq $live.launcher.Id -and $row.Name -ine 'Kareero.exe') { return $null }
        if ($row.Id -eq $live.childId -and ($row.Name -ine 'kareero.exe' -or $row.Parent -ne $live.launcher.Id)) { return $null }
        if ($row.Name -ieq 'kareero.exe' -and $row.Id -notin @($live.childId, $live.launcher.Id)) { return $null }
    }
    # Parent IDs in a Toolhelp snapshot refer to creators, including creators that have exited.
    # Retain attributed identities for the lifetime check across snapshots and parent exit.
    $changed = $true
    while ($changed) {
        $changed = $false
        foreach ($row in $rows) {
            if ($row.Id -le 0 -or $row.Id -in @($live.childId, $live.launcher.Id) -or $pending.Contains($row.Id)) { continue }
            if ($row.Parent -ne $live.childId -and !$live.descendants.ContainsKey($row.Parent)) { continue }
            $handle = [OrdinaryWindowsProbe]::ReadProcess($row.Id)
            try {
                $started = [OrdinaryWindowsProbe]::Started($handle)
                $parentStart = if ($row.Parent -eq $live.childId) { $live.childStart } else { $live.descendants[$row.Parent] }
                if ($started -lt $parentStart) { return $null }
                if ($live.descendants.ContainsKey($row.Id) -and $live.descendants[$row.Id] -ne $started) { return $null }
                $live.descendants[$row.Id] = $started
                $null = $pending.Add($row.Id)
                $changed = $true
            } finally { $handle.Dispose() }
        }
    }
    foreach ($row in $rows) {
        if ($live.descendants.ContainsKey($row.Id) -and !$pending.Contains($row.Id)) {
            # A retained PID with changed ancestry needs a conclusive fresh identity check.
            return $null
        }
    }
    $pending.Count -eq 0
}

function Open-OrdinaryLaunchInputs($Live, $Context) {
    $root = [OrdinaryWindowsProbe]::Resolve($live.installedPath, $false)
    if ($root.Identity -cne $live.installedKey -or $root.Path -cne ($context.initial.resolvedLocalPath + '\PROGRAMS\KAREERO')) {
        return $false
    }
    $revision = $context.pins.productRevision
    $live.launcherPath = Join-Path $live.installedPath 'Kareero.exe'
    $live.productPath = Join-Path $live.installedPath "releases/$revision/kareero.exe"
    # Retain read-only file handles through the launch and observation to hold the verified images stable.
    $live.launcherFile = [IO.File]::Open($live.launcherPath, 'Open', 'Read', 'Read')
    $live.productFile = [IO.File]::Open($live.productPath, 'Open', 'Read', 'Read')
    $live.expectedLauncher = [OrdinaryWindowsProbe]::BindFile($live.launcherFile.SafeFileHandle)
    $live.expectedImage = [OrdinaryWindowsProbe]::BindFile($live.productFile.SafeFileHandle)
    if ($live.expectedLauncher.Path -cne ($root.Path + '\KAREERO.EXE') -or
        $live.expectedImage.Path -cne ($root.Path + '\RELEASES\' + $revision.ToUpperInvariant() + '\KAREERO.EXE')) { return $false }
    $launcherHash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($live.launcherFile)).ToLowerInvariant()
    $live.productHash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($live.productFile)).ToLowerInvariant()
    if ($launcherHash -cne $context.members.setupSha256 -or $live.productHash -cne $context.members.desktopSha256) { return $false }
    $live.foregroundWatch = [OrdinaryWindowsProbe+ForegroundWatch]::new()
    $true
}

function Start-OrdinaryStockLauncher($Live, $Context, [long]$Deadline) {
    $fact = @{launcherCount = 0}
    $token = $null
    try {
        if (!$live.readyForLaunch -or !$live.installedPath -or (Get-OrdinaryRemaining $Deadline) -le 75) { return $fact }
        if (@([OrdinaryWindowsProbe]::Processes() | Where-Object Name -IEQ 'kareero.exe').Count) { return $fact }
        $live.descendants = @{}
        $info = New-OrdinaryProcessInfo $live.launcherPath $live.installedPath @()
        $launcher = [OrdinaryWindowsProbe]::Resolve($live.launcherPath, $false)
        $product = [OrdinaryWindowsProbe]::Resolve($live.productPath, $false)
        $console = [OrdinaryWindowsProbe]::ReadConsole($PID, $context.initial.sessionKey)
        if ($launcher.Identity -cne $live.expectedLauncher.Identity -or $launcher.Path -cne $live.expectedLauncher.Path -or
            $product.Identity -cne $live.expectedImage.Identity -or $product.Path -cne $live.expectedImage.Path -or
            $console.Active -ne $true -or $console.Connected -ne $true -or $console.SameSession -ne $true -or
            $console.Station -ne $true -or $console.DefaultDesktop -ne $true -or $console.Thread -ne $true -or
            $console.ThreadId -ne $live.launchThread -or (Get-OrdinaryRemaining $Deadline) -le 20) { return $fact }
        # The single stock invocation inherits the already attached desktop and primary token.
        $fact.launcherCount = $null
        $live.launcherCount = $null
        $live.launcher = [Diagnostics.Process]::Start($info)
        $fact.launcherCount = 1
        $live.launcherCount = 1
        $live.launcher.StandardInput.Close()
        $live.launcherStdout = $live.launcher.StandardOutput.BaseStream.CopyToAsync([IO.Stream]::Null)
        $live.launcherStderr = $live.launcher.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
        $launcherStart = [OrdinaryWindowsProbe]::Started($live.launcher.SafeHandle)
        $launcherExitTime = $null
        while ((Get-OrdinaryRemaining $Deadline) -gt 100) {
            $candidates = @([OrdinaryWindowsProbe]::Processes() | Where-Object {
                $_.Id -ne $live.launcher.Id -and ($_.Parent -eq $live.launcher.Id -or $_.Name -ieq 'kareero.exe')
            })
            if ($candidates.Count -gt 1) { return $fact }
            if ($live.launcher.HasExited) {
                if ($live.launcher.ExitCode -ne 0) { return $fact }
                $fact.launcherExited = $true
                $launcherExitTime = $live.launcher.ExitTime.ToUniversalTime().ToFileTimeUtc()
            }
            if ($candidates.Count -eq 1) {
                $candidate = $candidates[0]
                $fact.singleChild = $true
                $fact.parent = $candidate.Parent -eq $live.launcher.Id
                if (!$fact.parent -or $live.childId -and $live.childId -ne $candidate.Id) { return $fact }
                if (!$live.child) {
                    $live.child = [OrdinaryWindowsProbe]::ReadProcess($candidate.Id)
                    $live.childId = $candidate.Id
                    $live.childStart = [OrdinaryWindowsProbe]::Started($live.child)
                }
                $fact.start = $live.childStart -gt $launcherStart -and
                    ($null -eq $launcherExitTime -or $live.childStart -le $launcherExitTime)
                if (!$fact.start -or ![OrdinaryWindowsProbe]::Alive($live.child)) { return $fact }
                if ($fact.launcherExited) { break }
            } elseif ($live.child) { return $fact }
            Start-Sleep -Milliseconds 50
        }
        if (!$live.child -or !$fact.launcherExited -or (Get-OrdinaryRemaining $Deadline) -le 80) { return $fact }
        $image = [OrdinaryWindowsProbe]::Resolve([OrdinaryWindowsProbe]::Image($live.child), $false)
        $fact.image = $image.Path -ceq $live.expectedImage.Path -and $image.Identity -ceq $live.expectedImage.Identity
        $fact.nativeImage = [OrdinaryWindowsProbe]::NativeArm64($live.child)
        if ($fact.image -and $fact.nativeImage) {
            $fact.imageSha256 = $live.productHash
        }
        $token = [OrdinaryWindowsProbe]::Token($live.child)
        $fact.user = [OrdinaryWindowsProbe]::User($token) -ceq $context.initial.userKey
        $fact.session = [OrdinaryWindowsProbe]::TokenSession($token) -eq $context.initial.sessionKey -and
            [OrdinaryWindowsProbe]::Session($live.childId) -eq $context.initial.sessionKey
        if (!(Get-OrdinaryBoundProcess $live)) { $fact.singleChild = $null }
    } catch { }
    finally { if ($token) { $token.Dispose() } }
    $fact
}

function Read-OrdinaryChildRights($Live, $Context) {
    $result = @{}
    $token = $null
    try {
        if (!(Get-OrdinaryBoundProcess $live)) { return $result }
        $token = [OrdinaryWindowsProbe]::Token($live.child)
        if ([OrdinaryWindowsProbe]::User($token) -cne $context.initial.userKey -or
            [OrdinaryWindowsProbe]::TokenSession($token) -ne $context.initial.sessionKey) { return $result }
        $result.elevated = [OrdinaryWindowsProbe]::Elevated($token)
        $result.integrity = [OrdinaryWindowsProbe]::Integrity($token)
        $result.administratorEnabled = [OrdinaryWindowsProbe]::AdministratorEnabled($token)
        if (!(Get-OrdinaryBoundProcess $live)) { return @{} }
    } catch { return @{} }
    finally { if ($token) { $token.Dispose() } }
    $result
}

function Read-OrdinaryWindowForeground($Live, $Context, $Window) {
    $console = [OrdinaryWindowsProbe]::ReadConsole($PID, $context.initial.sessionKey)
    if ($console.Connected -ne $true -or $console.SameSession -ne $true -or $console.Station -ne $true -or
        $console.DefaultDesktop -ne $true -or $console.Thread -ne $true -or $console.ThreadId -ne $live.launchThread -or
        !(Get-OrdinaryBoundProcess $live) -or !$live.foregroundWatch.SameLifetime($window.Handle)) { return }
    $readback = [OrdinaryWindowsProbe]::ReadWindow($live.childId)
    if ($window.Handle -ne $readback.Handle -or $window.Thread -ne $readback.Thread -or
        $readback.Owned -ne $true -or $readback.Visible -ne $true -or $readback.NonMinimized -ne $true -or
        $readback.Uncloaked -ne $true -or $readback.TopLevel -ne $true -or $null -eq $readback.Foreground) { return }
    if ($readback.Foreground -and ![InstalledWindow]::IsForeground($window.Handle)) { return }
    $readback.Foreground
}

function Read-OrdinaryForeground($Live, $Context, [long]$Deadline) {
    $fact = @{}
    $stable = $null
    $stableSamples = 0
    try {
        if (!('InstalledWindow' -as [type])) {
            Add-Type -Path (Join-Path $PSScriptRoot '../windows-distribution/InstalledWindow.cs') -ErrorAction Stop
        }
        while ((Get-OrdinaryRemaining $Deadline) -gt 150) {
            if (!(Get-OrdinaryBoundProcess $live)) { return @{} }
            $window = [OrdinaryWindowsProbe]::ReadWindow($live.childId)
            if (!$window.SearchComplete -or $window.Candidates -gt 1) {
                $live.window = $null
                return @{}
            }
            if ($window.Handle -eq [IntPtr]::Zero) {
                if ($stable) { $live.window = $null; return @{} }
                Start-Sleep -Milliseconds 40
                continue
            }
            $fact = @{
                owned = $window.Owned; visible = $window.Visible; nonMinimized = $window.NonMinimized
                uncloaked = $window.Uncloaked; topLevel = $window.TopLevel; foreground = $window.Foreground
            }
            if ($window.Owned -ne $true -or ![InstalledWindow]::HasOwner($window.Handle, $live.childId) -or
                !$live.foregroundWatch.SameLifetime($window.Handle) -or
                ($stable -and ($window.Handle -ne $stable.Handle -or $window.Thread -ne $stable.Thread))) {
                $live.window = $null
                $fact.owned = $null
                return $fact
            }
            if ($window.Visible -ne $true -or $window.NonMinimized -ne $true -or
                $window.Uncloaked -ne $true -or $window.TopLevel -ne $true) {
                if ($stable -or $null -eq $window.Uncloaked) { return $fact }
                Start-Sleep -Milliseconds 40
                continue
            }
            $live.window = $stable = $window
            $stableSamples++
            $resources = Read-OrdinaryLaunchResources $live
            if ($null -eq $resources -or !(Get-OrdinaryBoundProcess $live) -or
                [OrdinaryWindowsProbe]::ReadOwner($window.Handle, $window.Thread, $live.childId) -ne $true) {
                $live.window = $null
                return @{}
            }
            $fact.coverageComplete = $live.foregroundWatch.CoversBackground($window.Handle, $live.childId)
            if ($window.Foreground -eq $true) {
                if ((Read-OrdinaryWindowForeground $live $context $window) -ne $true) { $fact.foreground = $null }
                return $fact
            }
            if ($null -eq $window.Foreground -or !$fact.coverageComplete) { return $fact }
            Start-Sleep -Milliseconds 40
        }
        if ($stableSamples -ge 2 -and (Get-OrdinaryRemaining $Deadline) -gt 50) {
            $fact.foreground = Read-OrdinaryWindowForeground $live $context $stable
            $fact.coverageComplete = $live.foregroundWatch.CoversBackground($stable.Handle, $live.childId)
            return $fact
        }
    } catch { }
    @{}
}

function Close-OrdinaryDesktop($Live, [long]$Deadline) {
    if (!$live.window -or !(Get-OrdinaryBoundProcess $live)) { return @{} }
    $window = $live.window
    if (!$live.foregroundWatch.SameLifetime($window.Handle)) { return @{} }
    $resources = Read-OrdinaryLaunchResources $live
    if ($null -eq $resources) { return @{} }
    . (Join-Path $PSScriptRoot '../application-delivery/installed-process-close.ps1')
    $observation = @{
        remaining = { Get-OrdinaryRemaining $deadline }
        request = { [OrdinaryWindowsProbe]::RequestClose($window.Handle, $window.Thread, $live.childId, $live.child) }
        exit = {
            if (![OrdinaryWindowsProbe]::Alive($live.child)) { [OrdinaryWindowsProbe]::ExitCode($live.child) -eq 0 }
        }
        release = {
            if ([OrdinaryWindowsProbe]::Released($window.Handle, $window.Thread, $live.childId)) { $true }
        }
        resources = {
            (Read-OrdinaryLaunchResources $live) -eq $true -and $live.launcher.HasExited -and
                $live.launcher.ExitCode -eq 0 -and $live.launcherStdout.IsCompletedSuccessfully -and
                $live.launcherStderr.IsCompletedSuccessfully
        }
    }
    Confirm-OwnedWindowClose @{Id=$live.childId} $window.Handle {
        param($handle, $ownerId)
        $live.foregroundWatch.SameLifetime($handle) -and [InstalledWindow]::HasOwner($handle, $ownerId) -and
            [OrdinaryWindowsProbe]::ReadOwner($handle, $window.Thread, $ownerId) -eq $true
    } -Observation $observation
}

function Clear-OrdinaryStaging($Live) {
    if ($live.foregroundWatch -and !$live.detachedObserver) {
        try { $live.foregroundWatch.Dispose() } catch { }
    }
    if ($live.launcherFile -and !$live.detachedObserver) { $live.launcherFile.Dispose() }
    if ($live.productFile -and !$live.detachedObserver) { $live.productFile.Dispose() }
    if ($live.child -and !$live.detachedObserver) { $live.child.Dispose() }
    if ($live.launcher -and !$live.detachedObserver) { $live.launcher.Dispose() }
    if (!$live.staging) {
        return @{staging = if ($live.stagingBusy) { 'unknown' } else { 'not needed' }}
    }
    if ($live.stagingBusy -or $live.setupActive -or !$live.stagingIdentity) { return @{staging='unknown'} }
    $root = [OrdinaryWindowsProbe]::Resolve($live.staging, $false)
    if ($root.Identity -cne $live.stagingIdentity -or $root.Path -cne $live.stagingPath -or
        [IO.File]::GetAttributes($live.staging).HasFlag([IO.FileAttributes]::ReparsePoint)) {
        return @{staging='unknown'}
    }
    # Verify the bounded tree before removal. A redirection leaves its disposition unresolved.
    $directories = [Collections.Generic.Stack[string]]::new()
    $directories.Push($live.staging)
    $entries = 0
    while ($directories.Count) {
        foreach ($item in Get-ChildItem -LiteralPath $directories.Pop() -Force) {
            if (++$entries -gt 64 -or $item.Attributes.HasFlag([IO.FileAttributes]::ReparsePoint)) {
                return @{staging='unknown'}
            }
            if ($item.PSIsContainer) { $directories.Push($item.FullName) }
        }
    }
    Remove-Item -LiteralPath $live.staging -Recurse -Force -ErrorAction Stop
    @{staging = if ((Read-OrdinaryAbsent $live.staging) -eq $true) { 'removed' } else { 'unknown' }}
}

function Invoke-OrdinaryLiveStage([string]$Stage, $Context, [long]$Deadline, $Live) {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    switch ($Stage) {
        'initial eligibility' { Read-OrdinaryContext $Stage $Deadline }
        'package verification' {
            Read-OrdinaryPackage $Live $Context.pins $Deadline
        }
        'pre-Setup eligibility' { Read-OrdinaryContext $Stage $Deadline }
        'verified Setup' { Invoke-OrdinaryDefaultSetup $Live $Context $Deadline }
        'pre-launch eligibility' {
            # Read back installed launch inputs before taking the final eligibility sample.
            $live.readyForLaunch = $false
            try { $live.readyForLaunch = Open-OrdinaryLaunchInputs $Live $Context } catch { }
            $fact = Read-OrdinaryContext $Stage $Deadline
            $fact.launchInputs = $live.readyForLaunch
            $live.launchThread = $fact.threadId
            $fact
        }
        'launch and child binding' { Start-OrdinaryStockLauncher $Live $Context $Deadline }
        'child rights' { Read-OrdinaryChildRights $Live $Context }
        foreground { Read-OrdinaryForeground $Live $Context $Deadline }
        'normal close' { Close-OrdinaryDesktop $Live $Deadline }
        cleanup { Clear-OrdinaryStaging $Live }
    }
}

function Invoke-OrdinaryBoundedStage([string]$Stage, $Context, [long]$Deadline, $Live, [string]$Entry) {
    Set-StrictMode -Off
    if ((Get-OrdinaryRemaining $Deadline) -le 0) { return @{} }
    $cleanupOnly = $live.detachedObserver
    if ($cleanupOnly -and $Stage -cne 'cleanup') { return @{} }
    $observer = if (!$cleanupOnly) { $live.observer }
    if (!$observer) {
        $observer = [runspacefactory]::CreateRunspace()
        $observer.ThreadOptions = 'ReuseThread'
        $observer.ApartmentState = 'MTA'
        if (!$cleanupOnly) { $live.observer = $observer }
        $observer.OpenAsync()
        while ($observer.RunspaceStateInfo.State -eq 'Opening' -and ($left = Get-OrdinaryRemaining $Deadline) -gt 0) {
            Start-Sleep -Milliseconds ([Math]::Min(10, $left))
        }
        if ($observer.RunspaceStateInfo.State -ne 'Opened') {
            $live.detachedObserver = $true
            try { $observer.CloseAsync() } catch { }
            return @{}
        }
    }
    $pipeline = [powershell]::Create()
    $pipeline.Runspace = $observer
    $null = $pipeline.AddScript({
        param($entry, $stage, $context, $deadline, $live)
        . $entry
        Invoke-OrdinaryLiveStage $stage $context $deadline $live
    }.ToString()).AddArgument($Entry).AddArgument($Stage).AddArgument($Context).AddArgument($Deadline).AddArgument($Live)
    $finished = $false
    try {
        $pending = $pipeline.BeginInvoke()
        $finished = $pending.AsyncWaitHandle.WaitOne((Get-OrdinaryRemaining $Deadline))
        if ($finished) {
            $rows = @($pipeline.EndInvoke($pending) | Where-Object { $_ -is [System.Collections.IDictionary] })
            if ($rows.Count -eq 1) { return $rows[0] }
        }
    } finally {
        if ($finished) {
            $pipeline.Dispose()
            if ($cleanupOnly) { $observer.Dispose() }
        } else {
            if ($Stage -in @('package verification','verified Setup','cleanup')) { $live.stagingBusy = $true }
            $live.detachedObserver = $true
            try { $null = $pipeline.BeginStop($null, $null) } catch { }
        }
    }
    if ($Stage -eq 'package verification' -and $live.packageProgress) { return $live.packageProgress }
    if ($Stage -eq 'verified Setup' -and $live.setupProgress) {
        return @{installCalls=$live.setupProgress.install; statusCalls=$live.setupProgress.status}
    }
    if ($Stage -eq 'launch and child binding') { return @{launcherCount=$live.launcherCount} }
    @{}
}

function Format-OrdinaryLaunchSummary([string]$Json) {
    @('', '```json', $Json, '```', '') -join [Environment]::NewLine
}

if ($MyInvocation.InvocationName -ne '.') {
    $entry = $PSCommandPath
    $live = [hashtable]::Synchronized(@{receiverToken = $env:ORDINARY_RECEIVER_TOKEN})
    $env:ORDINARY_RECEIVER_TOKEN = $null
    if ($env:GITHUB_REPOSITORY -cne $script:ordinaryRepository -or $env:GITHUB_ACTIONS -cne 'true' -or
        $env:GITHUB_EVENT_NAME -cne 'workflow_dispatch' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
        $env:GITHUB_WORKFLOW_REF -cne "$script:ordinaryRepository/$script:ordinaryWorkflow@${env:GITHUB_REF}" -or
        $env:GITHUB_WORKFLOW_SHA -cne $env:GITHUB_SHA -or $env:ORDINARY_SOURCE_SEQUENCE -cne '1') { return }
    $identity = @{
        workflowRevision = $env:GITHUB_WORKFLOW_SHA; runId = $env:GITHUB_RUN_ID
        attempt = $env:GITHUB_RUN_ATTEMPT; firstSequence = 1
    }
    $result = @{outcome = 'INCOMPLETE'}
    try {
        Invoke-OrdinaryLaunchAttempt -Identity $identity -Pins $script:ordinaryPins -Probe {
            param($stage, $context, $deadline)
            Invoke-OrdinaryBoundedStage $stage $context $deadline $live $entry
        } -Publish {
            param($record)
            $json = ConvertTo-Json -InputObject $record -Compress -Depth 8
            if ($record.kind -ceq 'result') {
                [IO.File]::AppendAllText($env:GITHUB_STEP_SUMMARY, (Format-OrdinaryLaunchSummary $json))
                $result.outcome = $record.result
            }
            [Console]::WriteLine($json)
        }
    } catch { }
    finally {
        $live.receiverToken = $null
        if ($live.observer -and !$live.detachedObserver) { $live.observer.Dispose() }
    }
    $result.outcome
}
