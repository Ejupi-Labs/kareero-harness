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
    programs_parent_unknown = 'bound default Programs directory'
    programs_parent_mismatch = 'bound default Programs directory'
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
    outer_size_mismatch = 'bounded downloaded outer artifact'
    outer_identity_mismatch = 'approved downloaded outer artifact binding'
    outer_digest_unknown = 'downloaded outer artifact digest'
    outer_digest_mismatch = 'approved downloaded outer artifact digest'
    outer_contents_mismatch = 'approved outer artifact members'
    inner_identity_mismatch = 'approved extracted Windows ZIP binding'
    inner_digest_unknown = 'extracted Windows ZIP digest'
    inner_digest_mismatch = 'approved extracted Windows ZIP digest'
    package_members_unknown = 'verified package receipt, manifest and ARM64 members'
    package_members_mismatch = 'approved package receipt, manifest and ARM64 members'
    setup_unconfirmed = 'verified default install and status readback'
    staged_package_mismatch = 'approved package at Setup preparation'
    staged_package_unknown = 'verified package at Setup preparation'
    staged_input_mismatch = 'approved extracted Setup and release members'
    staged_input_unknown = 'verified extracted Setup and release members'
    staged_marker_present = 'absence of the installation marker beside staged Setup'
    staged_marker_unknown = 'absence of the installation marker beside staged Setup'
    setup_root_continuity_unknown = 'continued absence of the staged marker through stock Setup root selection'
    installed_input_mismatch = 'approved installed Setup, launcher and release members'
    installed_input_unknown = 'verified installed Setup, launcher and release members'
    installed_status_mismatch = 'approved default installation status'
    installed_status_unknown = 'verified default installation status'
    install_readback_mismatch = 'verified default installation after conflicting install readback'
    launch_inputs_unknown = 'verified installed stock launcher and release programs'
    launch_inputs_mismatch = 'approved installed stock launcher and release programs'
    launch_marker_unknown = 'verified installed ownership marker'
    launch_marker_mismatch = 'approved installed ownership marker'
    launch_selector_unknown = 'verified active release selection'
    launch_selector_mismatch = 'approved active release selection'
    app_data_continuity_unknown = 'continued absence of the default application-data root through stock launch'
    child_binding_unknown = 'single live child and stock launcher binding'
    child_token_unknown = 'independent live child rights'
    child_rights_disqualified = 'ordinary live child rights'
    foreground_unknown = 'conclusive native foreground and owner observation'
    foreground_not_observed = 'native foreground window'
    close_unconfirmed = 'normal close, exit and window release'
    launch_resources_unconfirmed = 'complete launch-resource release evidence'
    cleanup_unconfirmed = 'accounted-for cleanup'
    none = 'none'
}
$script:ordinaryComparisons = @(
    'windows','primaryIdentity','effectiveContext','elevated','administratorEnabled',
    'profileOwner','profileLoaded','localAppData','userContinuity','sessionContinuity',
    'profileContinuity','folderContinuity','activeConsole','consoleConnected','consoleSession',
    'interactiveStation','defaultDesktop','threadDesktop','programsParent','programsAbsent','installationAbsent','appDataAbsent','stagedMarkerAbsent','launchInputs',
    'launcherExited','singleChild','parent','start','user','session','image','nativeImage',
    'childElevated','childAdministratorEnabled','owned','visible','nonMinimized','uncloaked',
    'topLevel','onMonitor','unowned','expectedMain','foreground','coverageComplete','requested','normalExit','released','resourcesReleased'
)

function Test-OrdinaryValue($Value, [string]$Pattern) {
    $Value -is [string] -and $Value -cmatch $Pattern
}

function Select-OrdinaryEnum($Value, [string[]]$Allowed) {
    if ($Value -is [string] -and $Value -cin $Allowed) { $Value } else { 'unknown' }
}

function Select-OrdinaryCount($Value) {
    if (($Value -is [int] -or $Value -is [long]) -and $Value -in @(0, 1)) { [int]$Value }
}

function Get-OrdinaryDecision([string]$State, [string]$Reason, [string]$Basis) {
    @{state = $State; reason = $Reason; basis = $Basis}
}

function Get-OrdinaryContextDecision($Fact, $Initial, [string]$Stage, [switch]$ContextOnly, [switch]$RequireAppDataContinuity) {
    Set-StrictMode -Off
    if ($Fact -isnot [System.Collections.IDictionary]) { return Get-OrdinaryDecision UNKNOWN context_continuity_unknown runner }
    if ($Fact.Contains('contextTimedOut') -or $Fact.Contains('contextUnavailable')) {
        return Get-OrdinaryDecision UNKNOWN context_continuity_unknown runner
    }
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
        if (!$ContextOnly) {
            if ($Stage -ceq 'pre-Setup eligibility') {
                if ($Fact.Contains('programsParent')) { $checks.programs_parent = @('programsParent') }
                $checks.default_roots = @('installationAbsent','appDataAbsent')
            } else { $checks.app_data = @('appDataAbsent') }
        }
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
    if (!$ContextOnly -and $Stage -ceq 'pre-launch eligibility' -and ($Fact.launchInputs -isnot [bool] -or !$Fact.launchInputs)) {
        switch -CaseSensitive ($Fact.launchInputReason) {
            { $_ -cin @('launch_inputs_mismatch','launch_marker_mismatch','launch_selector_mismatch') } {
                if ($Fact.launchInputs -is [bool]) { return Get-OrdinaryDecision REFUSED $_ package }
            }
            { $_ -cin @('launch_marker_unknown','launch_selector_unknown') } {
                return Get-OrdinaryDecision UNKNOWN $_ package
            }
        }
        return Get-OrdinaryDecision UNKNOWN launch_inputs_unknown package
    }
    if ($RequireAppDataContinuity -and
        ($Fact['appDataContinuityUnproved'] -isnot [bool] -or $Fact.appDataContinuityUnproved)) {
        return Get-OrdinaryDecision UNKNOWN app_data_continuity_unknown runner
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
    if ($Fact.outerFileMatches -is [bool] -and !$Fact.outerFileMatches) {
        return Get-OrdinaryDecision REFUSED outer_identity_mismatch package
    }
    if ($Fact.outerSizeAllowed -is [bool] -and !$Fact.outerSizeAllowed) {
        return Get-OrdinaryDecision REFUSED outer_size_mismatch package
    }
    if (!(Test-OrdinaryValue $Fact.outerSha256 '^[a-f0-9]{64}\z')) {
        return Get-OrdinaryDecision UNKNOWN outer_digest_unknown package
    }
    if ($Fact.outerSha256 -cne $Pins.outerSha256) { return Get-OrdinaryDecision REFUSED outer_digest_mismatch package }
    if ($Through -ceq 'outer') { return }
    if ($Fact.outerContents -eq $false) { return Get-OrdinaryDecision REFUSED outer_contents_mismatch package }
    if ($Fact.innerFileMatches -is [bool] -and !$Fact.innerFileMatches) {
        return Get-OrdinaryDecision REFUSED inner_identity_mismatch package
    }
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
        $members.carrierRevision -cne $Pins.workflowRevision -or $members.archiveSha256 -cne $Pins.zipSha256 -or
        !(Test-OrdinaryValue $members.productVersion '^[0-9]+\.[0-9]+\.[0-9]+\z')) {
        return Get-OrdinaryDecision UNKNOWN package_members_unknown package
    }
    foreach ($name in @('setupSha256','manifestSha256','desktopSha256','cliSha256')) {
        if (!(Test-OrdinaryValue $members[$name] '^[a-f0-9]{64}\z')) {
            return Get-OrdinaryDecision UNKNOWN package_members_unknown package
        }
    }
}

function Get-OrdinarySetupDecision($Fact, $InstallCalls, $StatusCalls) {
    $reason = $Fact['setupInputReason']
    if ($reason -isnot [string]) { return Get-OrdinaryDecision UNKNOWN setup_unconfirmed runner }
    if ($InstallCalls -eq 0 -and $StatusCalls -eq 0) {
        switch -CaseSensitive ($reason) {
            { $_ -cin @('staged_package_mismatch','staged_input_mismatch','staged_marker_present') } {
                return Get-OrdinaryDecision REFUSED $_ package
            }
            { $_ -cin @('staged_package_unknown','staged_input_unknown','staged_marker_unknown') } {
                return Get-OrdinaryDecision UNKNOWN $_ package
            }
            'setup_root_continuity_unknown' { return Get-OrdinaryDecision UNKNOWN $_ runner }
        }
    }
    if ($InstallCalls -eq 1) {
        if (($reason -ceq 'installed_input_mismatch' -and $null -ne $StatusCalls) -or
            ($reason -ceq 'installed_status_mismatch' -and $StatusCalls -eq 1)) {
            return Get-OrdinaryDecision REFUSED $reason package
        }
        if ($reason -cin @('installed_input_unknown','installed_status_unknown','install_readback_mismatch')) {
            return Get-OrdinaryDecision UNKNOWN $reason package
        }
    }
    Get-OrdinaryDecision UNKNOWN setup_unconfirmed runner
}

function Publish-OrdinaryRecord($State, [scriptblock]$Publish, [string]$Kind, [string]$Stage, [string]$StageState, $Decision, $Fact) {
    $state.sequence++
    $pendingReason = if ($State.teardownReason) { $State.teardownReason }
                     elseif ($State.resourceReason) { $State.resourceReason }
                     elseif ($State.cleanupReason) { $State.cleanupReason }
                     elseif ($StageState -ceq 'STARTED') {
                         if ($Stage -ceq 'normal close') { 'close_unconfirmed' }
                         if ($Stage -ceq 'cleanup') { 'cleanup_unconfirmed' }
                     }
    $background = $State.stop.reason -ceq 'foreground_not_observed'
    if ($Kind -ceq 'checkpoint') {
        $State.stages[$Stage] = $StageState
        if (!$State.stop -and $StageState -cin @('CONFIRMED','REFUSED')) { $State.lastCompleted = $Stage }
        if ($background -and $Stage -cin @('normal close','cleanup') -and $StageState -ceq 'CONFIRMED' -and !$pendingReason) {
            $State.lastCompleted = $Stage
        }
    }
    $reason = if ($pendingReason -and ($Kind -ceq 'checkpoint' -or $background)) { $pendingReason }
              elseif ($Decision) { $Decision.reason }
              else { 'none' }
    $nextReason = $pendingReason
    if (!$nextReason -and $Kind -ceq 'checkpoint') {
        if ($Stage -ceq 'foreground' -and $background) { $nextReason = 'close_unconfirmed' }
        if ($Stage -ceq 'normal close' -and $StageState -ceq 'CONFIRMED') { $nextReason = 'cleanup_unconfirmed' }
    }
    $outstandingStage = switch ($nextReason) {
        { $_ -cin @('close_unconfirmed','launch_resources_unconfirmed') } { 'normal close' }
        'cleanup_unconfirmed' { 'cleanup' }
    }
    $record = [ordered]@{
        schema = 'windows-ordinary-launch-v1'; operation = $script:ordinaryOperation
        workflowPath = $script:ordinaryWorkflow
        workflowRevision = $State.identity.workflowRevision
        runId = $State.identity.runId; attempt = $State.identity.attempt
        kind = $Kind; sequence = $State.sequence; stage = $Stage; state = $StageState
        lastCompleted = $State.lastCompleted; stages = [ordered]@{}
        reason = $reason
        nextPrerequisite = if ($nextReason) { $script:ordinaryReasons[$nextReason] }
                           elseif ($Decision) { $script:ordinaryReasons[$Decision.reason] }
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
    if ($State.stop) {
        $record.stopReason = $State.stop.reason
        $record.stopCheckpoint = $State.stopCheckpoint
    }
    if ($background) { $record.stopForeground = $false }
    if ($outstandingStage) { $record.outstandingStage = $outstandingStage }
    if ($State.stockObservation -and $State.closeObservationStarted -and $nextReason -ceq 'close_unconfirmed') {
        $record.nextPrerequisite = 'action-bound normal close'
    }
    if ($State.teardownReason) { $record.teardownReason = $State.teardownReason }
    if ($State.resourceReason) { $record.resourceReason = $State.resourceReason }
    if ($State.cleanupReason) { $record.cleanupReason = $State.cleanupReason }
    if ($State.packageEvidence.Count) { $record.package = [ordered]@{} + $State.packageEvidence }
    if ($State.liveImage) { $record.liveImageSha256 = $State.liveImage }
    if ($State.foregroundPoint) { $record.foregroundPoint = $State.foregroundPoint }
    if ($State.stockObservation) {
        $record.normalCloseRequestCount = 0
        if ($State.closeObservationStarted) {
            $record.normalCloseWithheld = $true
            $record.normalCloseObservationLimitMs = 1000 * $script:ordinaryStageLimits['normal close']
        }
    }
    if ($Kind -ceq 'result' -or $Stage -cin @('normal close','cleanup')) {
        foreach ($key in $State.finalComparisons.Keys) { $record.comparisons[$key] = $State.finalComparisons[$key] }
    }
    if ($Kind -ceq 'result') {
        $record.result = $State.result
        if ($State.refusalBasis) { $record.refusalBasis = $State.refusalBasis }
    }
    & $Publish $record
}

function Test-OrdinaryCancellation([Exception]$Exception) {
    for ($cause = $Exception; $cause; $cause = $cause.InnerException) {
        if ($cause -is [OperationCanceledException] -or $cause -is [System.Management.Automation.PipelineStoppedException]) {
            return $true
        }
    }
    $false
}

function Invoke-OrdinaryObservation([scriptblock]$Probe, [string]$Stage, $Context, $Deadline) {
    # Box a single structured observation and capture every redirectable stream from the probe.
    try {
        $captured = @(& $Probe $Stage $Context $Deadline *>&1)
        $facts = @($captured | Where-Object { $_ -is [System.Collections.IDictionary] })
        if ($facts.Count -eq 1) { return $facts[0] }
    } catch {
        if (Test-OrdinaryCancellation $_.Exception) {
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

function Assert-OrdinaryTime([long]$Deadline) {
    if ([Diagnostics.Stopwatch]::GetTimestamp() -ge $Deadline) { throw [TimeoutException]::new() }
}

function Save-OrdinaryStageFact($Journal, $Fact) {
    $snapshotFacts = [ordered]@{} + $Fact
    foreach ($key in @('installCalls','statusCalls','launcherCount')) {
        if ($snapshotFacts.Contains($key)) { $snapshotFacts[$key] = Select-OrdinaryCount $snapshotFacts[$key] }
    }
    $snapshot = ConvertTo-Json -InputObject $snapshotFacts -Depth 24 -Compress -WarningAction Stop
    [Threading.Monitor]::Enter($Journal.SyncRoot)
    try {
        $completed = [Diagnostics.Stopwatch]::GetTimestamp()
        if ($Journal.closed -or $completed -ge $Journal.deadline) { return $false }
        $Journal.snapshot = [Tuple[long,string]]::new($completed, $snapshot)
        $true
    } finally { [Threading.Monitor]::Exit($Journal.SyncRoot) }
}

function Read-OrdinaryStageFact($Journal) {
    [Threading.Monitor]::Enter($Journal.SyncRoot)
    try {
        $Journal.closed = $true
        $snapshot = $Journal.snapshot
    } finally { [Threading.Monitor]::Exit($Journal.SyncRoot) }
    if ($snapshot -and $snapshot.Item1 -lt $Journal.deadline) {
        return ConvertFrom-Json -InputObject $snapshot.Item2 -AsHashtable -Depth 24
    }
    @{}
}

function Get-OrdinaryStreamDigest([IO.Stream]$Stream, [long]$Deadline) {
    if ($Stream.CanSeek) { $Stream.Position = 0 }
    $hash = [Security.Cryptography.IncrementalHash]::CreateHash([Security.Cryptography.HashAlgorithmName]::SHA256)
    try {
        Copy-OrdinaryPackageBytes $Stream $null $Deadline $hash
        [Convert]::ToHexString($hash.GetHashAndReset()).ToLowerInvariant()
    } finally {
        $hash.Dispose()
        if ($Stream.CanSeek) { $Stream.Position = 0 }
    }
}

function Copy-OrdinaryPackageBytes([IO.Stream]$Source, [IO.Stream]$Destination, [long]$Deadline, $Hash) {
    $buffer = [byte[]]::new(65536)
    do {
        Assert-OrdinaryTime $Deadline
        $count = $Source.Read($buffer, 0, $buffer.Length)
        Assert-OrdinaryTime $Deadline
        if ($Destination -and $count -gt 0) { $Destination.Write($buffer, 0, $count) }
        if ($Hash) { $Hash.AppendData($buffer, 0, $count) }
    } while ($count -gt 0)
    Assert-OrdinaryTime $Deadline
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
        $Record.manifestSha256 = $Fact.members.manifestSha256
    }
}

function Invoke-OrdinaryLaunchAttempt($Identity, $Pins, [scriptblock]$Probe, [scriptblock]$Publish, [switch]$StockObservation) {
    Set-StrictMode -Off
    if (!(Test-OrdinaryValue $Identity.workflowRevision '^[a-f0-9]{40}\z') -or
        !(Test-OrdinaryValue $Identity.runId '^[1-9][0-9]{0,17}\z') -or $Identity.attempt -cne '1') { return }
    $State = @{
        identity = $Identity; stages = @{}; sequence = [int]$Identity.firstSequence; lastCompleted = $null; stop = $null
        setupCount = 0; installCalls = 0; statusCalls = 0; launcherCount = 0; stockObservation = [bool]$StockObservation
        installedRoot = 'not installed'; installedProcess = 'unobserved'; staging = 'not needed'
        packageEvidence = [ordered]@{}; finalComparisons = [ordered]@{}
    }
    $context = @{pins = $Pins; beforeEligibility = @{}}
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
            if ($stage -ceq 'normal close') { $State.closeObservationStarted = $true }
            Publish-OrdinaryRecord $State $Publish checkpoint $stage STARTED $null $null
            $fact = Invoke-OrdinaryObservation $Probe $stage $context $deadline
            $decision = $null
            $blockedGate = $null
            switch ($stage) {
                { $_ -in @('initial eligibility','pre-Setup eligibility','pre-launch eligibility') } {
                    $context.beforeEligibility[$stage] = $State.lastCompleted
                    $decision = Get-OrdinaryContextDecision $fact $context.initial $stage
                    if (!$decision -and $stage -eq 'initial eligibility') { $context.initial = $fact }
                    if (!$decision -and $stage -eq 'pre-Setup eligibility') { $context.preSetup = $fact }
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
                    if ($fact.installedRootVerified -is [bool] -and $fact.installedRootVerified -and $State.installCalls -eq 1) {
                        $State.installedRoot = 'runner disposal pending'
                    }
                    foreach ($key in @('sourceRevision','carrierRevision','archiveSha256','setupSha256','manifestSha256','desktopSha256','cliSha256','productVersion')) {
                        if ($fact[$key] -cne $context.members[$key]) { $same = $false }
                    }
                    if (!$fact.stageObservationIncomplete -and $State.installedRoot -ceq 'runner disposal pending' -and $fact.defaultInstallation -ceq 'PASS' -and
                        $same -and $State.installCalls -eq 1 -and $State.statusCalls -eq 1) {
                        $State.setupCount = 1
                        $State.packageEvidence.launcherSha256 = $context.members.setupSha256
                    } elseif ($State.installCalls -eq 0 -and $State.statusCalls -eq 0) {
                        $State.setupCount = 0
                        $State.installedRoot = 'not installed'
                        if ($fact.eligibility -is [System.Collections.IDictionary]) {
                            $decision = Get-OrdinaryContextDecision $fact.eligibility $context.initial 'pre-Setup eligibility'
                            if ($decision) { $blockedGate = 'pre-Setup eligibility' }
                        }
                    }
                    if (!$decision -and $State.setupCount -ne 1) {
                        $decision = Get-OrdinarySetupDecision $fact $State.installCalls $State.statusCalls
                    }
                }
                'launch and child binding' {
                    $State.launcherCount = Select-OrdinaryCount $fact.launcherCount
                    $context.bound = !$fact.stageObservationIncomplete -and $State.launcherCount -eq 1 -and
                        $fact.imageSha256 -ceq $context.members.desktopSha256
                    foreach ($key in @('singleChild','parent','start','user','session','image','nativeImage','launcherExited')) {
                        $context.bound = $context.bound -and $fact[$key] -is [bool] -and $fact[$key]
                    }
                    if ($context.bound) {
                        $State.installedProcess = 'bound'
                        $State.liveImage = $fact.imageSha256
                    } else {
                        if ($State.launcherCount -eq 0) {
                            $State.installedProcess = 'unobserved'
                            if ($fact.eligibility -is [System.Collections.IDictionary]) {
                                $decision = Get-OrdinaryContextDecision $fact.eligibility $context.initial 'pre-launch eligibility' -RequireAppDataContinuity
                                if ($decision) { $blockedGate = 'pre-launch eligibility' }
                            }
                        }
                        if (!$decision) { $decision = Get-OrdinaryDecision UNKNOWN child_binding_unknown 'stock launch' }
                    }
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
                    $qualified = Test-OrdinaryMainWindow $fact
                    if ($qualified -and $fact.foregroundPoint -is [bool] -and
                        ($fact.foregroundPointRemainingMs -is [int] -or $fact.foregroundPointRemainingMs -is [long]) -and
                        $fact.foregroundPointRemainingMs -ge 0 -and $fact.foregroundPointRemainingMs -le 25000) {
                        $State.foregroundPoint = [ordered]@{
                            foreground = $fact.foregroundPoint
                            millisecondsBeforeLaunchDeadline = [int]$fact.foregroundPointRemainingMs
                        }
                    }
                    if ($StockObservation) {
                        $fact.coverageComplete = $false
                        $fact.foreground = if ($State.foregroundPoint.foreground -eq $true) { $true }
                        $State.finalComparisons.coverageComplete = $false
                    }
                    $fact.foreground = if ($qualified -and $fact.foreground -is [bool] -and
                        ($fact.foreground -or ($fact.coverageComplete -is [bool] -and $fact.coverageComplete))) { $fact.foreground }
                    $State.finalComparisons.foreground = $fact.foreground
                    if ($null -eq $fact.foreground) {
                        $decision = Get-OrdinaryDecision UNKNOWN foreground_unknown 'stock launch'
                    } elseif (!$fact.foreground) {
                        $decision = Get-OrdinaryDecision REFUSED foreground_not_observed 'stock launch'
                    }
                }
                'normal close' {
                    foreach ($key in @('requested','normalExit','released','resourcesReleased')) {
                        $State.finalComparisons[$key] = if ($fact[$key] -is [bool]) { $fact[$key] }
                    }
                    $close = $State.finalComparisons
                    if ($StockObservation) {
                        $close.requested = $false
                        $close.processExited = if ($fact.processExited -is [bool] -and $fact.processExited) { $true }
                    }
                    $settled = !$fact.stageObservationIncomplete -and $close.requested -eq $true -and
                        $close.normalExit -eq $true -and $close.released -eq $true
                    if ($close.resourcesReleased -ne $true) { $State.resourceReason = 'launch_resources_unconfirmed' }
                    if ($close.processExited -eq $true -or $close.normalExit -is [bool]) {
                        $State.installedProcess = 'exited'
                    }
                    if (!$settled) {
                        $State.teardownReason = 'close_unconfirmed'
                        $decision = Get-OrdinaryDecision UNKNOWN close_unconfirmed 'stock launch'
                    } elseif ($State.resourceReason) {
                        $decision = Get-OrdinaryDecision UNKNOWN launch_resources_unconfirmed 'stock launch'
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
            if ($blockedGate) {
                $State.stages[$stage] = 'NOT_RUN'
                $State.lastCompleted = $context.beforeEligibility[$blockedGate]
                $State.stop = $decision
                if ($stageState -ceq 'REFUSED') { $State.lastCompleted = $blockedGate }
                $State.stopCheckpoint = $State.lastCompleted
                Publish-OrdinaryRecord $State $Publish checkpoint $blockedGate $stageState $decision $fact.eligibility
                continue
            }
            if (!$State.stop -and $decision) {
                if ($stageState -ceq 'REFUSED') { $State.lastCompleted = $stage }
                $State.stop = $decision
                $State.stopCheckpoint = $State.lastCompleted
            }
            Publish-OrdinaryRecord $State $Publish checkpoint $stage $stageState $decision $fact
        }
        $final = $State.stop
        $State.result = if (!$final) { 'PASS' }
                        elseif ($final.state -eq 'REFUSED' -and !$State.teardownReason -and !$State.resourceReason -and !$State.cleanupReason) { 'HOLD' }
                        else { 'INCOMPLETE' }
        if ($State.result -ceq 'HOLD') { $State.refusalBasis = $final.basis }
        $finalStage = if ($State.teardownReason -or $State.resourceReason) { 'normal close' } else { 'cleanup' }
        Publish-OrdinaryRecord $State $Publish result $finalStage $State.stages[$finalStage] $final $null
    } catch {
        if (!(Test-OrdinaryCancellation $_.Exception)) { throw }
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
using System.Threading.Tasks;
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
    [StructLayout(LayoutKind.Sequential)]
    struct AttributeTag { public uint Attributes, Tag; }
    [DllImport("kernel32", SetLastError = true)]
    static extern bool GetFileInformationByHandleEx(SafeFileHandle file, int kind, out AttributeTag data, uint bytes);
    [DllImport("kernel32", SetLastError = true)]
    static extern bool SetFileInformationByHandle(SafeFileHandle file, int kind, ref byte value, uint bytes);
    [StructLayout(LayoutKind.Sequential)]
    struct UnicodeString { public ushort Length, MaximumLength; public IntPtr Buffer; }
    [StructLayout(LayoutKind.Sequential)]
    struct ObjectAttributes
    {
        public int Length;
        public IntPtr Root, Name;
        public uint Attributes;
        public IntPtr Security, QualityOfService;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct IoStatusBlock { public IntPtr Status, Information; }
    [DllImport("ntdll")]
    static extern int NtCreateFile(out SafeFileHandle file, uint access, ref ObjectAttributes attributes,
        out IoStatusBlock status, IntPtr size, uint fileAttributes, uint share, uint disposition,
        uint options, IntPtr extendedAttributes, uint extendedLength);
    [DllImport("ntdll")]
    static extern int RtlNtStatusToDosError(int status);
    [DllImport("advapi32")]
    static extern uint GetSecurityInfo(SafeFileHandle file, int type, uint request, out IntPtr owner,
        IntPtr group, IntPtr dacl, IntPtr sacl, out IntPtr descriptor);
    [DllImport("kernel32")] static extern IntPtr LocalFree(IntPtr memory);

    [DllImport("user32")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32")] static extern bool IsWindow(IntPtr window);
    [DllImport("user32")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32")] static extern bool IsIconic(IntPtr window);
    [DllImport("user32")] static extern IntPtr GetAncestor(IntPtr window, uint kind);
    [DllImport("user32", SetLastError = true)] static extern IntPtr GetWindow(IntPtr window, uint kind);
    [DllImport("user32")] static extern IntPtr MonitorFromWindow(IntPtr window, uint flags);
    [DllImport("user32", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern int GetWindowText(IntPtr window, StringBuilder text, int capacity);
    [DllImport("dwmapi")] static extern int DwmGetWindowAttribute(IntPtr window, int kind, out int value, int bytes);
    [DllImport("user32", SetLastError = true)]
    static extern uint GetWindowThreadProcessId(IntPtr window, out int pid);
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

    public static bool IsPlain(SafeFileHandle file, bool directory)
    {
        AttributeTag tag;
        if (!GetFileInformationByHandleEx(file, 9, out tag, 8)) throw NativeError();
        return (tag.Attributes & 0x400) == 0 && ((tag.Attributes & 0x10) != 0) == directory;
    }

    public static SafeFileHandle HoldDirectory(string path)
    {
        if (!Path.IsPathFullyQualified(path)) throw new InvalidDataException();
        var file = CreateFile(path, 0xA1, 3, IntPtr.Zero, 3, 0x02200000, IntPtr.Zero);
        if (file.IsInvalid) { file.Dispose(); throw NativeError(); }
        try {
            if (!IsPlain(file, true)) throw new InvalidDataException();
            return file;
        }
        catch { file.Dispose(); throw; }
    }

    // Open one leaf relative to the retained directory. FILE_CREATE is exclusive, including directories.
    public static SafeFileHandle StageChild(SafeFileHandle parent, string leaf, bool directory, string operation)
    {
        if (leaf.Length == 0 || leaf.Length > 255 || leaf == "." || leaf == ".." ||
            leaf.IndexOfAny(new char[] { '\\', '/', ':', '\0' }) >= 0) throw new InvalidDataException();
        uint access = 0x80, share = 7, disposition = 1;
        switch (operation)
        {
            case "create-directory": disposition = 2; break;
            case "create-file": disposition = 2; access = 0xC0100080; share = 1; break;
            case "hold-directory": access = 0xA1; share = 3; break;
            case "read-file": access = 0x80100080; share = 1; break;
            case "delete": access = 0x10080; share = 3; break;
            case "reference": case "probe": break;
            default: throw new InvalidDataException();
        }
        uint options = 0x200000u;
        if (operation != "probe") options |= directory ? 1u : 0x40u;
        if ((access & 0x100000) != 0) options |= 0x20;
        var nameBuffer = Marshal.StringToHGlobalUni(leaf);
        var name = Marshal.AllocHGlobal(Marshal.SizeOf<UnicodeString>());
        try
        {
            Marshal.StructureToPtr(new UnicodeString { Buffer = nameBuffer, Length = (ushort)(leaf.Length * 2),
                MaximumLength = (ushort)((leaf.Length + 1) * 2) }, name, false);
            var attributes = new ObjectAttributes { Length = Marshal.SizeOf<ObjectAttributes>(),
                Root = parent.DangerousGetHandle(), Name = name, Attributes = 0x40 };
            IoStatusBlock io;
            SafeFileHandle file;
            int status = NtCreateFile(out file, access, ref attributes, out io, IntPtr.Zero, 0, share,
                disposition, options, IntPtr.Zero, 0);
            GC.KeepAlive(parent);
            if (status >= 0 && !file.IsInvalid)
            {
                try {
                    if (operation != "probe" && !IsPlain(file, directory)) throw new InvalidDataException();
                    return file;
                }
                catch { file.Dispose(); throw; }
            }
            file?.Dispose();
            int error = RtlNtStatusToDosError(status);
            if (disposition == 1 && (error == 2 || error == 3)) return null;
            throw new Win32Exception(error);
        }
        finally { Marshal.FreeHGlobal(name); Marshal.FreeHGlobal(nameBuffer); }
    }

    public static void DeleteStageHandle(SafeFileHandle file)
    {
        byte delete = 1;
        if (!SetFileInformationByHandle(file, 4, ref delete, 1)) throw NativeError();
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
            if (connected < 0 || connected > 9) return result;
            if (connected != 0) { result.Connected = false; return result; }
            short protocol = ReadSession(result.ActiveId, 16, 2, data => Marshal.ReadInt16(data));
            string console = ReadSession(result.ActiveId, 6, 2, Marshal.PtrToStringUni);
            if (String.IsNullOrEmpty(console)) return result;
            result.Connected = protocol == 0 && String.Equals(console, "Console", StringComparison.OrdinalIgnoreCase);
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

    public static ProcessEntry[] ChildCandidates(int launcher)
    {
        return Array.FindAll(Processes(), row => row.Id != launcher &&
            (row.Parent == launcher || string.Equals(row.Name, "kareero.exe", StringComparison.OrdinalIgnoreCase)));
    }

    public static bool BindsChild(int launcher, int pid, SafeProcessHandle process, long started)
    {
        if (!MatchesChildLifetime(process, started)) return false;
        var candidates = ChildCandidates(launcher);
        return candidates.Length == 1 && candidates[0].Id == pid && candidates[0].Parent == launcher &&
            MatchesChildLifetime(process, started);
    }

    public static bool MatchesChildLifetime(SafeProcessHandle process, long started)
    {
        return Alive(process) && Started(process) == started;
    }

    public sealed class WindowBinding
    {
        public IntPtr Handle;
        public uint Thread;
        public long ForegroundObservedAt;
        public bool SearchComplete;
        public int Candidates;
        public bool? Owned, Visible, NonMinimized, Uncloaked, TopLevel, OnMonitor, Unowned, ExpectedMain, Foreground;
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
        result = ReadExpectedWindow(windows[0], pid);
        result.SearchComplete = true;
        result.Candidates = 1;
        return result;
    }

    public static WindowBinding ReadExpectedWindow(IntPtr handle, int pid)
    {
        var result = new WindowBinding { Handle = handle };
        int before, after, foregroundOwner;
        result.Thread = GetWindowThreadProcessId(handle, out before);
        if (result.Thread == 0 || before != pid) return result;
        result.Visible = IsWindowVisible(handle);
        result.NonMinimized = !IsIconic(handle);
        result.TopLevel = GetAncestor(handle, 2) == handle;
        result.OnMonitor = MonitorFromWindow(handle, 0) != IntPtr.Zero;
        IntPtr owningWindow = GetWindow(handle, 4);
        if (owningWindow != IntPtr.Zero || Marshal.GetLastWin32Error() == 0) result.Unowned = owningWindow == IntPtr.Zero;
        var title = new StringBuilder(128);
        if (GetWindowText(handle, title, title.Capacity) > 0) result.ExpectedMain = title.ToString() == "Kareero";
        int cloaked;
        if (DwmGetWindowAttribute(handle, 14, out cloaked, 4) == 0) result.Uncloaked = cloaked == 0;
        IntPtr foreground = GetForegroundWindow();
        uint foregroundThread = GetWindowThreadProcessId(foreground, out foregroundOwner);
        if (foreground != IntPtr.Zero && foregroundThread != 0 && GetForegroundWindow() == foreground)
        {
            result.ForegroundObservedAt = Stopwatch.GetTimestamp();
            if (foreground != handle) result.Foreground = false;
            else if (foregroundOwner == pid && foregroundThread == result.Thread) result.Foreground = true;
        }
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

    public static bool MatchesWindow(WindowBinding sample, IntPtr window, uint thread)
    {
        return sample.SearchComplete && sample.Candidates == 1 && MatchesExpectedWindow(sample, window, thread);
    }

    public static bool MatchesExpectedWindow(WindowBinding sample, IntPtr window, uint thread)
    {
        return sample.Handle == window && sample.Thread == thread &&
            sample.Owned == true && sample.Visible == true && sample.NonMinimized == true && sample.Uncloaked == true &&
            sample.TopLevel == true && sample.OnMonitor == true && sample.Unowned == true && sample.ExpectedMain == true;
    }

    public static async Task CopyReceiverOutput(Stream source, Stream destination, long deadline)
    {
        var buffer = new byte[65536];
        while (Stopwatch.GetTimestamp() < deadline)
        {
            int count = await source.ReadAsync(buffer, 0, buffer.Length).ConfigureAwait(false);
            if (Stopwatch.GetTimestamp() >= deadline) throw new TimeoutException();
            if (count == 0) return;
            await destination.WriteAsync(buffer, 0, count).ConfigureAwait(false);
        }
        throw new TimeoutException();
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

function Read-OrdinaryContext([string]$Stage, [long]$Deadline, [switch]$ContextOnly) {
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
        if (!$ContextOnly -and $fact.localAppData -eq $true) {
            if ($Stage -ceq 'pre-Setup eligibility') { Read-OrdinaryInitialInstallRoots $fact $Deadline }
            if ($Stage -ceq 'pre-launch eligibility') {
                $fact.appDataAbsent = Read-OrdinaryAbsent (Join-Path $fact.localPath 'com.ejupilabs.kareero')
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

function Test-OrdinaryFileBinding($Expected, $Actual) {
    $Expected -and $Actual -and $Expected.Path -ceq $Actual.Path -and $Expected.Identity -ceq $Actual.Identity
}

function Read-OrdinaryBoundAbsent($Directory, [string]$Leaf) {
    try {
        $entry = [OrdinaryWindowsProbe]::StageChild($Directory.handle, $Leaf, $false, 'probe')
        if (!$entry) { return $true }
        $entry.Dispose()
        $false
    } catch { $null }
}

function Open-OrdinaryBoundDirectory([string]$Path, $Parent) {
    $handle = if ($Parent) {
        [OrdinaryWindowsProbe]::StageChild($Parent.handle, [IO.Path]::GetFileName($Path), $true, 'hold-directory')
    } else { [OrdinaryWindowsProbe]::HoldDirectory($Path) }
    if (!$handle) { return }
    try {
        $binding = [OrdinaryWindowsProbe]::BindFile($handle)
        if ($Parent -and $binding.Path -cne ($Parent.binding.Path + '\' + [IO.Path]::GetFileName($Path).ToUpperInvariant())) {
            throw [IO.IOException]::new()
        }
        @{handle = $handle; binding = $binding; path = $Path}
        $handle = $null
    } finally { if ($handle) { $handle.Dispose() } }
}

function Test-OrdinaryDirectoryPath($Directory) {
    [OrdinaryWindowsProbe]::IsPlain($Directory.handle, $true) -and
        (Test-OrdinaryFileBinding $Directory.binding ([OrdinaryWindowsProbe]::Resolve($Directory.path, $false)))
}

function Open-OrdinaryDirectoryChain([string]$Path, [long]$Deadline) {
    $directories = [Collections.Generic.List[object]]::new()
    $parent = $null
    try {
        $full = [IO.Path]::GetFullPath($Path)
        $root = [IO.Path]::GetPathRoot($full)
        Assert-OrdinaryTime $Deadline
        $parent = Open-OrdinaryBoundDirectory $root $null
        $directories.Add($parent)
        $current = $root
        foreach ($component in $full.Substring($root.Length).Split([IO.Path]::DirectorySeparatorChar, [StringSplitOptions]::RemoveEmptyEntries)) {
            Assert-OrdinaryTime $Deadline
            $current = Join-Path $current $component
            $parent = Open-OrdinaryBoundDirectory $current $parent
            if (!$parent) { throw [IO.IOException]::new() }
            $directories.Add($parent)
        }
        @{leaf = $parent; directories = $directories}
        $directories = $null
    } finally { Close-OrdinaryDirectories $directories }
}

function Close-OrdinaryDirectories($Directories) {
    if (!$Directories) { return }
    for ($index = $Directories.Count - 1; $index -ge 0; $index--) { $Directories[$index].handle.Dispose() }
}

function Read-OrdinaryInitialInstallRoots($Fact, [long]$Deadline) {
    $chain = $programs = $null
    try {
        $chain = Open-OrdinaryDirectoryChain $Fact.localPath $Deadline
        $local = $chain.leaf
        if (!(Test-OrdinaryDirectoryPath $local) -or
            ($local.binding.Identity + ':' + $local.binding.Path) -cne $Fact.folderKey) {
            $Fact.localAppData = $false
            return
        }
        Assert-OrdinaryTime $Deadline
        $Fact.programsAbsent = Read-OrdinaryBoundAbsent $local 'Programs'
        if ($Fact.programsAbsent -eq $true) {
            $Fact.installationAbsent = $true
        } elseif ($Fact.programsAbsent -eq $false) {
            $programs = Open-OrdinaryBoundDirectory (Join-Path $local.path 'Programs') $local
            if (!$programs -or !(Test-OrdinaryDirectoryPath $programs)) { return }
            $Fact.programsBinding = $programs.binding
            $Fact.installationAbsent = Read-OrdinaryBoundAbsent $programs 'Kareero'
        }
        Assert-OrdinaryTime $Deadline
        $Fact.appDataAbsent = Read-OrdinaryBoundAbsent $local 'com.ejupilabs.kareero'
    } finally {
        if ($programs) { $programs.handle.Dispose() }
        if ($chain) { Close-OrdinaryDirectories $chain.directories }
    }
}

function Read-OrdinaryInstallParents($Live, $Context, $Fact, [long]$Deadline) {
    $Fact.programsParent = $null
    $Fact.installationAbsent = $Fact.appDataAbsent = $null
    if ($Fact.localAppData -ne $true) { return }
    $chain = $programs = $null
    try {
        $chain = Open-OrdinaryDirectoryChain $Fact.localPath $Deadline
        $local = $chain.leaf
        if (!(Test-OrdinaryDirectoryPath $local) -or
            ($local.binding.Identity + ':' + $local.binding.Path) -cne $Fact.folderKey) {
            $Fact.localAppData = $false
            return
        }
        Assert-OrdinaryTime $Deadline
        if ($Context.preSetup.programsAbsent -eq $true) {
            $absent = Read-OrdinaryBoundAbsent $local 'Programs'
            $Fact.programsAbsent = $Fact.programsParent = $absent
            if ($absent -ne $true) { return }
            $Fact.installationAbsent = $true
        } else {
            if (!$Context.preSetup.programsBinding) { return }
            $programs = Open-OrdinaryBoundDirectory (Join-Path $local.path 'Programs') $local
            if (!$programs) {
                if ((Read-OrdinaryBoundAbsent $local 'Programs') -eq $true) { $Fact.programsParent = $false }
                return
            }
            $Fact.programsAbsent = $false
            $Fact.programsParent = (Test-OrdinaryFileBinding $Context.preSetup.programsBinding $programs.binding) -and
                (Test-OrdinaryDirectoryPath $programs)
            if (!$Fact.programsParent) { return }
            $Fact.installationAbsent = Read-OrdinaryBoundAbsent $programs 'Kareero'
        }
        Assert-OrdinaryTime $Deadline
        $Fact.appDataAbsent = Read-OrdinaryBoundAbsent $local 'com.ejupilabs.kareero'
        $Live.localDirectory = $local
        $Live.programsDirectory = $programs
        $Live.installDirectories = $chain.directories
        if ($programs) { $Live.installDirectories.Add($programs) }
        $chain = $programs = $null
    } finally {
        if ($programs) { $programs.handle.Dispose() }
        if ($chain) { Close-OrdinaryDirectories $chain.directories }
    }
}

function Read-OrdinaryActionContext([string]$Stage, [long]$Cutoff, [scriptblock]$Read) {
    if ((Get-OrdinaryRemaining $cutoff) -le 0) { return @{contextTimedOut = $true} }
    $contextReadback = $null
    try { $contextReadback = & $Read $Stage $cutoff }
    catch { if (Test-OrdinaryCancellation $_.Exception) { throw } }
    if ((Get-OrdinaryRemaining $cutoff) -le 0) { return @{contextTimedOut = $true} }
    if ($contextReadback -isnot [System.Collections.IDictionary]) { return @{contextUnavailable = $true} }
    $contextReadback
}

function Read-OrdinaryActionEligibility([string]$Stage, [long]$Cutoff, $Initial, $Checks) {
    $first = Read-OrdinaryActionContext $Stage $cutoff $Checks.context
    if ($first.Contains('contextTimedOut')) { return $first }
    $firstFailed = [bool](Get-OrdinaryContextDecision $first $Initial $Stage -ContextOnly)
    if ($firstFailed) { & $Checks.checkpoint $first }

    $inputs = @{} + $first
    if (!$first.Contains('contextUnavailable') -and (Get-OrdinaryRemaining $cutoff) -gt 0) {
        try { & $Checks.roots $inputs $cutoff }
        catch { if (Test-OrdinaryCancellation $_.Exception) { throw } }
    }
    if ((Get-OrdinaryRemaining $cutoff) -le 0) {
        if ($firstFailed) { return $first }
        return @{contextTimedOut = $true}
    }
    if (!$firstFailed -and (Get-OrdinaryContextDecision $inputs $Initial $Stage -ContextOnly)) {
        $first = $inputs
        $firstFailed = $true
        & $Checks.checkpoint $first
    }

    # Filesystem reads can block. Read back the context under the same cutoff and
    # retain the first failed context as the evidence for stopping.
    $current = Read-OrdinaryActionContext $Stage $cutoff $Checks.context
    if ($firstFailed) { $current = @{} + $first }
    elseif ($current.Contains('contextTimedOut') -or $current.Contains('contextUnavailable')) { return $current }
    elseif ($current['threadDesktop'] -eq $true -and $first['threadId'] -ne $current['threadId']) {
        $current.threadDesktop = if ($null -ne $first['threadId'] -and $null -ne $current['threadId']) { $false }
    }
    foreach ($key in @('programsParent','programsAbsent','installationAbsent','appDataAbsent','stagedMarkerAbsent',
        'setupRootContinuityUnproved','appDataContinuityUnproved','launchInputs','launchInputReason')) {
        if ($inputs.Contains($key)) { $current[$key] = $inputs[$key] }
    }
    $current
}

function Read-OrdinaryStockAbsenceContinuity([string]$Action) {
    # A held directory protects its identity. It does not prevent creation of an absent leaf.
    # Stock Setup and the desktop resolve their own paths. Under ordinary read-only access
    # neither provides an observation spanning the check through its use of the absent leaf.
    $null
}

function New-OrdinaryStageEntry($Tree, [string]$Path, [bool]$Directory, [long]$Deadline) {
    Assert-OrdinaryTime $Deadline
    $parent = $Tree.entries[[IO.Path]::GetDirectoryName($Path)]
    if (!$parent.guard -or $Tree.order.Count -ge 32) { throw [IO.IOException]::new() }
    $leaf = [IO.Path]::GetFileName($Path)
    $Tree.unresolvedCreation = $true
    $creator = $reference = $guard = $null
    try {
        $operation = if ($Directory) { 'create-directory' } else { 'create-file' }
        Assert-OrdinaryTime $Deadline
        $creator = [OrdinaryWindowsProbe]::StageChild($parent.guard, $leaf, $Directory, $operation)
        $binding = [OrdinaryWindowsProbe]::BindFile($creator)
        if ($binding.Path -cne ($parent.binding.Path + '\' + $leaf.ToUpperInvariant())) { throw [IO.IOException]::new() }
        if ($Directory) {
            $reference = $creator
            $creator = $null
            $guard = [OrdinaryWindowsProbe]::StageChild($parent.guard, $leaf, $true, 'hold-directory')
            if (!$guard -or !(Test-OrdinaryFileBinding $binding ([OrdinaryWindowsProbe]::BindFile($guard)))) {
                throw [IO.IOException]::new()
            }
        } else {
            $reference = [OrdinaryWindowsProbe]::StageChild($parent.guard, $leaf, $false, 'reference')
            if (!$reference -or !(Test-OrdinaryFileBinding $binding ([OrdinaryWindowsProbe]::BindFile($reference)))) {
                throw [IO.IOException]::new()
            }
        }
        $entry = @{parent = $parent; leaf = $leaf; directory = $Directory; binding = $binding; reference = $reference; guard = $guard}
        $Tree.entries.Add($Path, $entry)
        $Tree.order.Add($entry)
        $reference = $guard = $null
        $Tree.unresolvedCreation = $false
        Assert-OrdinaryTime $Deadline
        if (!$Directory) {
            $stream = [IO.FileStream]::new($creator, [IO.FileAccess]::ReadWrite)
            $creator = $null
            $stream
        }
    } finally {
        if ($creator) { $creator.Dispose() }
        if ($reference) { $reference.Dispose() }
        if ($guard) { $guard.Dispose() }
    }
}

function Open-OrdinaryStageFile($Tree, [string]$Path, [long]$Deadline) {
    Assert-OrdinaryTime $Deadline
    $entry = $Tree.entries[$Path]
    if (!$entry -or $entry.directory) { throw [IO.IOException]::new() }
    $file = [OrdinaryWindowsProbe]::StageChild($entry.parent.guard, $entry.leaf, $false, 'read-file')
    try {
        if (!$file) { throw [IO.FileNotFoundException]::new() }
        $binding = Read-OrdinaryFileBinding $file
        if (!(Test-OrdinaryFileBinding $entry.binding $binding)) { throw [IO.InvalidDataException]::new() }
        $stream = [IO.FileStream]::new($file, [IO.FileAccess]::Read)
        $file = $null
        $stream
    } finally { if ($file) { $file.Dispose() } }
}

function Expand-OrdinaryPackageEntries($Zip, [string]$Destination, $Options) {
    Assert-OrdinaryTime $Options.deadline
    & $Options.createDirectory $Destination $Options
    $payloadCreated = $false
    foreach ($entry in $Zip.Entries) {
        $path = Join-Path $Destination $entry.FullName
        if ($entry.FullName.StartsWith('payload/', [StringComparison]::Ordinal) -and !$payloadCreated) {
            Assert-OrdinaryTime $Options.deadline
            & $Options.createDirectory (Join-Path $Destination 'payload') $Options
            $payloadCreated = $true
        }
        $output = $inputStream = $null
        try {
            $inputStream = $entry.Open()
            Assert-OrdinaryTime $Options.deadline
            $output = & $Options.createFile $path $Options
            Copy-OrdinaryPackageBytes $inputStream $output $Options.deadline
            if ($output.Length -ne $entry.Length) { throw [IO.InvalidDataException]::new() }
        } finally {
            if ($inputStream) { $inputStream.Dispose() }
            if ($output) { $output.Dispose() }
        }
    }
    Assert-OrdinaryTime $Options.deadline
}

function New-OrdinaryStageOptions($Tree, [long]$Deadline) {
    @{
        tree = $Tree; deadline = $Deadline
        openFile = { param($path, $files) Open-OrdinaryStageFile $files.tree $path $files.deadline }
        createFile = { param($path, $files) New-OrdinaryStageEntry $files.tree $path $false $files.deadline }
        createDirectory = { param($path, $files) New-OrdinaryStageEntry $files.tree $path $true $files.deadline }
        expand = { param($zip, $destination, $files) Expand-OrdinaryPackageEntries $zip $destination $files }
    }
}

function Wait-OrdinaryHelperStreams($Process, $Stdout, $Stderr, [long]$Deadline, [int]$ExitBudget) {
    try {
        if (!$Process.WaitForExit([Math]::Min($ExitBudget, (Get-OrdinaryRemaining $Deadline)))) { return $false }
        if (!$Stdout -or !$Stderr) { return $false }
        if (![Threading.Tasks.Task]::WaitAll([Threading.Tasks.Task[]]@($Stdout, $Stderr), (Get-OrdinaryRemaining $Deadline))) {
            return $false
        }
        (Get-OrdinaryRemaining $Deadline) -gt 0 -and $Stdout.IsCompletedSuccessfully -and $Stderr.IsCompletedSuccessfully
    } catch { $false }
}

function Invoke-OrdinaryReceiverQuery([string]$Endpoint, [string]$Destination) {
    if ((Get-OrdinaryRemaining $operationDeadline) -le 1100 -or !$receiverToken -or $Live.receiverUnsettled) { return }
    $info = New-OrdinaryProcessInfo $gh $Live.staging @('api', '--method', 'GET', $Endpoint)
    $info.CreateNoWindow = $true
    $info.Environment['GH_TOKEN'] = $receiverToken
    $info.Environment['GH_HOST'] = 'github.com'
    $info.Environment['GH_CONFIG_DIR'] = $Live.staging
    $info.Environment['GH_PROMPT_DISABLED'] = '1'
    $info.Environment['GH_NO_UPDATE_NOTIFIER'] = '1'
    $info.Environment['GH_NO_EXTENSION_UPDATE_NOTIFIER'] = '1'
    $output = $process = $stdout = $stderr = $null
    $retired = $false
    try {
        if ($Destination) {
            Assert-OrdinaryTime $operationDeadline
            $output = & $stageFiles.createFile $Destination $stageFiles
        }
        $root = [OrdinaryWindowsProbe]::Resolve($Live.staging, $false)
        if (!(Test-OrdinaryFileBinding $Live.tree.entries[$Live.staging].binding $root)) { return }
        Assert-OrdinaryTime $operationDeadline
        $Live.receiverUnsettled = $true
        $process = [Diagnostics.Process]::Start($info)
        [void]$info.Environment.Remove('GH_TOKEN')
        $process.StandardInput.Close()
        # Reserve part of the same interval for retirement of the receiver and its streams.
        $retirementDeadline = $operationDeadline - [Diagnostics.Stopwatch]::Frequency
        $stderr = $process.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
        $stdout = if ($output) { [OrdinaryWindowsProbe]::CopyReceiverOutput($process.StandardOutput.BaseStream, $output, $retirementDeadline) }
                  else { $process.StandardOutput.ReadToEndAsync() }
        $retired = Wait-OrdinaryHelperStreams $process $stdout $stderr $retirementDeadline ([int]::MaxValue)
        if (!$retired -or $process.ExitCode -ne 0) { return }
        if ($Destination) { return $true }
        if ($stdout.Result.Length -le 2MB) { $stdout.Result | ConvertFrom-Json -AsHashtable -Depth 20 -ErrorAction Stop }
    } catch { }
    finally {
        if ($process) {
            if (!$retired -and (Get-OrdinaryRemaining $operationDeadline) -gt 0) {
                try {
                    if (!$process.HasExited) { Assert-OrdinaryTime $operationDeadline; $process.Kill() }
                } catch { }
                $retired = Wait-OrdinaryHelperStreams $process $stdout $stderr $operationDeadline ([int]::MaxValue)
            }
            $process.Dispose()
        }
        if ($output) { $output.Dispose() }
        if ($retired) { $Live.receiverUnsettled = $false }
        [void]$info.Environment.Remove('GH_TOKEN')
    }
}

function Read-OrdinaryPackage($Live, $Pins, [long]$OperationDeadline) {
    $result = @{}
    # Remove the receiver credential from shared state before any trusted or installed subprocess.
    $receiverToken = $Live.receiverToken
    $Live.receiverToken = $null
    try {
        if (!$receiverToken) { return $result }
        $tempPath = [IO.Path]::GetFullPath($env:RUNNER_TEMP).TrimEnd([IO.Path]::DirectorySeparatorChar)
        $temp = Open-OrdinaryDirectoryChain $tempPath $OperationDeadline
        $Live.tree = @{entries = @{}; order = [Collections.Generic.List[object]]::new(); ancestors = $temp.directories}
        $Live.tree.entries[$tempPath] = @{guard = $temp.leaf.handle; binding = $temp.leaf.binding}
        $Live.staging = Join-Path $tempPath ('ordinary-launch-' + [Guid]::NewGuid().ToString('N'))
        $stageFiles = New-OrdinaryStageOptions $Live.tree $OperationDeadline
        & $stageFiles.createDirectory $Live.staging $stageFiles
        $gh = (Get-Command gh -CommandType Application | Select-Object -First 1).Source
        $receiverOptions = @{
            pins = $Pins; staging = $Live.staging; files = $stageFiles
            query = { param($endpoint, $destination) Invoke-OrdinaryReceiverQuery $endpoint $destination }
            decision = { param($observations, $fixed, $boundary) Get-OrdinaryPackageDecision $observations $fixed $boundary }
            checkpoint = {
                param($observations)
                if (!(Save-OrdinaryStageFact $journal $observations)) { throw [TimeoutException]::new() }
            }
        }
        try {
            & (Join-Path $PSScriptRoot 'receive-windows-package.ps1') -OrdinaryLaunch $receiverOptions *>&1 |
                ForEach-Object { if ($_ -is [System.Collections.IDictionary]) { $result = $_ } }
        } catch { }
        $receiverToken = $null
        if ($Live.receiverUnsettled -or (Get-OrdinaryPackageDecision $result $Pins zip)) { return $result }
        Assert-OrdinaryTime $OperationDeadline
        try {
            $raw = & (Join-Path $PSScriptRoot '../application-delivery/qualify-stock-windows-archive.ps1') -VerifyOnly `
                -PackageDirectory (Join-Path $Live.staging 'package') -SourceRevision $Pins.productRevision `
                -CarrierRevision $Pins.workflowRevision -ArchiveSha256 $Pins.zipSha256 -OrdinaryLaunch @{files = $stageFiles}
            $result.members = $raw | ConvertFrom-Json -AsHashtable
        } catch [IO.InvalidDataException] { $result.membersRejected = $true }
        catch { }
        if (!(Save-OrdinaryStageFact $journal $result)) { throw [TimeoutException]::new() }
        $result
    } catch { $result }
    finally { $receiverToken = $null }
}

function Invoke-OrdinarySetupProgram($Info, [string]$Operation, [long]$ActionCutoff) {
    if ((Get-OrdinaryRemaining $operationDeadline) -le 100) { throw [TimeoutException]::new() }
    $callDeadline = [Math]::Min($operationDeadline - [Diagnostics.Stopwatch]::Frequency / 10, (New-OrdinaryDeadline 45))
    $count = if ($Operation -ceq 'install') { 'installCalls' } else { 'statusCalls' }
    Assert-OrdinaryTime ([Math]::Min($callDeadline, $ActionCutoff))
    $setupFacts[$count] = $null
    $live.setupActive = $true
    $process = [Diagnostics.Process]::Start($Info)
    $setupFacts[$count] = 1
    $null = Save-OrdinaryStageFact $journal $setupFacts
    $stdout = $stderr = $null
    $retired = $false
    try {
        $process.StandardInput.Close()
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
        $retired = Wait-OrdinaryHelperStreams $process $stdout $stderr $callDeadline ([int]::MaxValue)
        if (!$retired -or $process.ExitCode -ne 0 -or $stdout.Result.Length -gt 32768) {
            throw [IO.IOException]::new()
        }
        Assert-OrdinaryTime $callDeadline
        Read-OrdinarySetupReceipt $stdout.Result
    } finally {
        if (!$retired -and (Get-OrdinaryRemaining $operationDeadline) -gt 0) {
            # Apply the adapter's existing retirement only to this owned Setup process.
            try {
                if (!$process.HasExited) { Assert-OrdinaryTime $operationDeadline; $process.Kill() }
            } catch { }
            $retired = Wait-OrdinaryHelperStreams $process $stdout $stderr $operationDeadline 5000
        }
        if ($retired) { $live.setupActive = $false }
        $process.Dispose()
    }
}

function Read-OrdinaryFileBinding($Handle) {
    try { [OrdinaryWindowsProbe]::BindFile($Handle) }
    catch { throw [IO.IOException]::new() }
}

function Open-OrdinaryBoundFile([string]$Path, $Directory, [long]$Deadline) {
    Assert-OrdinaryTime $Deadline
    $handle = [OrdinaryWindowsProbe]::StageChild($Directory.handle, [IO.Path]::GetFileName($Path), $false, 'read-file')
    if (!$handle) { throw [IO.IOException]::new() }
    $file = $null
    try {
        $file = [IO.FileStream]::new($handle, [IO.FileAccess]::Read)
        $binding = Read-OrdinaryFileBinding $file.SafeFileHandle
        if ($binding.Path -cne ($Directory.binding.Path + '\' + [IO.Path]::GetFileName($Path).ToUpperInvariant())) {
            throw [IO.InvalidDataException]::new()
        }
        @{file = $file; binding = $binding; path = $Path}
        $file = $handle = $null
    } finally {
        if ($file) { $file.Dispose() }
        if ($handle) { $handle.Dispose() }
    }
}

function Open-OrdinaryVerifiedImage([string]$Path, $Directory, [string]$Digest, [long]$Deadline) {
    $image = Open-OrdinaryBoundFile $Path $Directory $Deadline
    try {
        if ((Get-OrdinaryStreamDigest $image.file $Deadline) -cne $Digest) { throw [IO.InvalidDataException]::new() }
        $image
        $image = $null
    } finally { if ($image) { $image.file.Dispose() } }
}

function Test-OrdinaryImagePath($Image) {
    if (!$Image.binding) { throw [IO.IOException]::new() }
    Test-OrdinaryFileBinding $Image.binding ([OrdinaryWindowsProbe]::Resolve($Image.path, $false))
}

function Open-OrdinarySetupInputs([string]$Program, [string]$Verb, $Live, $Context, [long]$Deadline, $Images) {
    if ($Verb -ceq 'install') {
        $directory = [IO.Path]::GetDirectoryName($Program)
        $members = [ordered]@{
            'Kareero Setup.exe' = $Context.members.setupSha256; 'release.json' = $Context.members.manifestSha256
            'payload/kareero.exe' = $Context.members.desktopSha256; 'payload/kareero-cli.exe' = $Context.members.cliSha256
        }
        foreach ($member in $members.GetEnumerator()) {
            $path = Join-Path $directory $member.Key
            $file = Open-OrdinaryStageFile $Live.tree $path $Deadline
            $image = @{file = $file; path = $path; binding = $Live.tree.entries[$path].binding}
            $Images.Add($image)
            if ((Get-OrdinaryStreamDigest $file $Deadline) -cne $member.Value) { throw [IO.InvalidDataException]::new() }
        }
    } else {
        $root = $Live.installedDirectory
        if (!$root) { throw [IO.IOException]::new() }
        $Images.Add((Open-OrdinaryVerifiedImage $Program $root $Context.members.setupSha256 $Deadline))
    }
}

function Stop-OrdinarySetupInput($Fact, [string]$Reason) {
    $Fact.setupInputReason = $Reason
    $null = Save-OrdinaryStageFact $journal $Fact
    throw [IO.IOException]::new()
}

function Read-OrdinaryStagedMarkerAbsent([string]$Program, $Live) {
    $path = [IO.Path]::GetDirectoryName($Program)
    $entry = $Live.tree.entries[$path]
    if (!$entry -or !$entry.guard) { return }
    $parent = @{path = $path; handle = $entry.guard; binding = $entry.binding}
    try {
        if (Test-OrdinaryDirectoryPath $parent) { Read-OrdinaryBoundAbsent $parent '.kareero-installation' }
    } catch { }
}

function Test-OrdinaryInstalledStatus($Receipt, $Context) {
    if ($Receipt -isnot [System.Collections.IDictionary]) { return }
    $local = $Context.initial.localPath
    $root = Join-Path $local 'Programs/Kareero'
    $expected = @{
        state = 'ready'; revision = $Context.members.sourceRevision
        applicationData = Join-Path $local 'com.ejupilabs.kareero'
        desktop = Join-Path $root 'Kareero.exe'; cli = Join-Path $root 'kareero-cli.exe'
    }
    if ($Context.members['productVersion']) { $expected.version = $Context.members.productVersion }
    foreach ($key in $expected.Keys) {
        if ($Receipt[$key] -isnot [string] -or !$Receipt[$key]) { return }
    }
    foreach ($key in $expected.Keys) {
        if ($key -cin @('applicationData','desktop','cli')) {
            if ($Receipt[$key] -ine $expected[$key]) { return $false }
        } elseif ($Receipt[$key] -cne $expected[$key]) { return $false }
    }
    $true
}

function Invoke-OrdinarySetupCall([string]$Program, [string]$Verb, $Report, $Live, $Context, [long]$Deadline) {
    $images = [Collections.Generic.List[object]]::new()
    $inputKind = if ($Verb -ceq 'install') { 'staged_input' } else { 'installed_input' }
    try {
        foreach ($key in @('sourceRevision','carrierRevision','archiveSha256','setupSha256','manifestSha256','desktopSha256','cliSha256','productVersion')) {
            if ($Report[$key] -cne $Context.members[$key]) { Stop-OrdinarySetupInput $setupFacts staged_package_mismatch }
        }
        [void]$setupFacts.Remove('setupInputReason')
        try {
            Open-OrdinarySetupInputs $Program $Verb $Live $Context $Deadline $images
            foreach ($image in $images) {
                if (!(Test-OrdinaryImagePath $image)) { throw [IO.InvalidDataException]::new() }
            }
        } catch [IO.InvalidDataException] { Stop-OrdinarySetupInput $setupFacts "${inputKind}_mismatch" }
        catch {
            if (Test-OrdinaryCancellation $_.Exception) { throw }
            Stop-OrdinarySetupInput $setupFacts "${inputKind}_unknown"
        }
        $info = New-OrdinaryProcessInfo $Program ([IO.Path]::GetDirectoryName($Program)) @($Verb)
        $info.CreateNoWindow = $true

        # Journal uncertain effects before taking the last observations. The live count changes at dispatch.
        $actionCutoff = if ($Verb -ceq 'install') { [Math]::Min($Deadline, (New-OrdinaryDeadline 10)) } else { $Deadline }
        $intent = $setupFacts.Clone()
        $intent[$Verb + 'Calls'] = $null
        if ($Verb -ceq 'status') { $intent.setupInputReason = 'installed_status_unknown' }
        if (!(Save-OrdinaryStageFact $journal $intent)) { throw [TimeoutException]::new() }
        if ($Verb -ceq 'install') {
            $eligibility = Read-OrdinaryActionEligibility 'pre-Setup eligibility' $actionCutoff $Context.initial @{
                context = { param($stage, $limit) Read-OrdinaryContext $stage $limit -ContextOnly }
                checkpoint = {
                    param($failedContext)
                    $setupFacts.eligibility = $failedContext
                    $null = Save-OrdinaryStageFact $journal $setupFacts
                }
                roots = {
                    param($fact, $limit)
                    Read-OrdinaryInstallParents $Live $Context $fact $limit
                    if (!(Get-OrdinaryContextDecision $fact $Context.initial 'pre-Setup eligibility')) {
                        Assert-OrdinaryTime $limit
                        $fact.stagedMarkerAbsent = Read-OrdinaryStagedMarkerAbsent $Program $Live
                        if ($fact.stagedMarkerAbsent -is [bool] -and $fact.stagedMarkerAbsent) {
                            Assert-OrdinaryTime $limit
                            $continuity = Read-OrdinaryStockAbsenceContinuity install
                            $fact.setupRootContinuityUnproved = $continuity -isnot [bool] -or !$continuity
                        }
                    }
                }
            }
            foreach ($key in $script:ordinaryComparisons) {
                if ($eligibility.Contains($key)) { $setupFacts[$key] = $eligibility[$key] }
            }
            if (Get-OrdinaryContextDecision $eligibility $Context.initial 'pre-Setup eligibility') {
                $setupFacts.eligibility = $eligibility
                $null = Save-OrdinaryStageFact $journal $setupFacts
                throw [IO.IOException]::new()
            }
            if ($eligibility['stagedMarkerAbsent'] -isnot [bool]) { Stop-OrdinarySetupInput $setupFacts staged_marker_unknown }
            if (!$eligibility.stagedMarkerAbsent) { Stop-OrdinarySetupInput $setupFacts staged_marker_present }
            if ($eligibility['setupRootContinuityUnproved'] -ne $false) { Stop-OrdinarySetupInput $setupFacts setup_root_continuity_unknown }
        } else {
            try {
                foreach ($directory in $Live.installDirectories) {
                    Assert-OrdinaryTime $Deadline
                    if (!(Test-OrdinaryDirectoryPath $directory)) { throw [IO.InvalidDataException]::new() }
                }
            } catch [IO.InvalidDataException] { Stop-OrdinarySetupInput $setupFacts installed_input_mismatch }
            catch {
                if (Test-OrdinaryCancellation $_.Exception) { throw }
                Stop-OrdinarySetupInput $setupFacts installed_input_unknown
            }
        }
        if ($Verb -ceq 'install' -and (Get-OrdinaryRemaining $actionCutoff) -le 0) {
            $setupFacts.eligibility = @{contextTimedOut = $true}
            $null = Save-OrdinaryStageFact $journal $setupFacts
            throw [TimeoutException]::new()
        }
        Assert-OrdinaryTime $actionCutoff
        try { $receipt = Invoke-OrdinarySetupProgram $info $Verb $actionCutoff }
        catch {
            if (Test-OrdinaryCancellation $_.Exception) { throw }
            if ($Verb -ceq 'status') { Stop-OrdinarySetupInput $setupFacts installed_status_unknown }
            throw
        }
        Assert-OrdinaryTime $Deadline
        $status = Test-OrdinaryInstalledStatus $receipt $Context
        if ($Verb -ceq 'status') {
            if ($status -eq $false) { Stop-OrdinarySetupInput $setupFacts installed_status_mismatch }
            if ($status -ne $true) { Stop-OrdinarySetupInput $setupFacts installed_status_unknown }
            [void]$setupFacts.Remove('setupInputReason')
        } else {
            if ($status -eq $false) { Stop-OrdinarySetupInput $setupFacts install_readback_mismatch }
            if ($status -ne $true) { throw [IO.IOException]::new() }
        }
        if ($Verb -ceq 'install') {
            try {
                Assert-OrdinaryTime $Deadline
                if (!$Live.programsDirectory) {
                    $local = $Live.localDirectory
                    if (!(Test-OrdinaryDirectoryPath $local)) { throw [IO.InvalidDataException]::new() }
                    $programs = Open-OrdinaryBoundDirectory (Join-Path $local.path 'Programs') $local
                    if (!$programs) { throw [IO.IOException]::new() }
                    $Live.installDirectories.Add($programs)
                    if (!(Test-OrdinaryDirectoryPath $programs)) { throw [IO.InvalidDataException]::new() }
                    $Live.programsDirectory = $programs
                }
                $root = Open-OrdinaryBoundDirectory (Join-Path $Live.programsDirectory.path 'Kareero') $Live.programsDirectory
                if (!$root) { throw [IO.IOException]::new() }
                $Live.installDirectories.Add($root)
                if (!(Test-OrdinaryDirectoryPath $root)) { throw [IO.InvalidDataException]::new() }
                $Live.installedDirectory = $root
                $setupFacts.installedRootVerified = $true
                $null = Save-OrdinaryStageFact $journal $setupFacts
            } catch [IO.InvalidDataException] { Stop-OrdinarySetupInput $setupFacts installed_input_mismatch }
            catch {
                if (Test-OrdinaryCancellation $_.Exception) { throw }
                Stop-OrdinarySetupInput $setupFacts installed_input_unknown
            }
        }
        $receipt
    } finally { foreach ($image in $images) { $image.file.Dispose() } }
}

function Open-OrdinaryReleaseDirectory($Root, [string]$Revision, $Directories, [long]$Deadline) {
    Assert-OrdinaryTime $Deadline
    $releases = Open-OrdinaryBoundDirectory (Join-Path $Root.path 'releases') $Root
    if (!$releases) { throw [IO.IOException]::new() }
    $Directories.Add($releases)
    Assert-OrdinaryTime $Deadline
    $release = Open-OrdinaryBoundDirectory (Join-Path $releases.path $Revision) $releases
    if (!$release) { throw [IO.IOException]::new() }
    $Directories.Add($release)
    $release
}

function Confirm-OrdinaryInstalledFile([string]$Path, [string]$Digest, $Live, $Context, [long]$Deadline) {
    $root = $Live.installedDirectory
    $directories = [Collections.Generic.List[object]]::new()
    $image = $null
    try {
        $directory = if ([IO.Path]::GetDirectoryName($Path) -ieq $root.path) { $root }
                     else { Open-OrdinaryReleaseDirectory $root $Context.pins.productRevision $directories $Deadline }
        if ([IO.Path]::GetDirectoryName($Path) -ine $directory.path) { throw [IO.IOException]::new() }
        $image = Open-OrdinaryVerifiedImage $Path $directory $Digest $Deadline
        if (!(Test-OrdinaryImagePath $image)) { throw [IO.InvalidDataException]::new() }
        Assert-OrdinaryTime $Deadline
    } catch [IO.InvalidDataException] { Stop-OrdinarySetupInput $setupFacts installed_input_mismatch }
    catch { Stop-OrdinarySetupInput $setupFacts installed_input_unknown }
    finally {
        if ($image) { $image.file.Dispose() }
        Close-OrdinaryDirectories $directories
    }
}

function Invoke-OrdinaryDefaultSetup($Live, $Context, [long]$OperationDeadline) {
    $setupFacts = @{installCalls = 0; statusCalls = 0; setupInputReason = 'staged_package_unknown'}
    $result = @{}
    try {
        if (!(Save-OrdinaryStageFact $journal $setupFacts)) { return @{} }
        $pins = $Context.pins
        $stageFiles = New-OrdinaryStageOptions $Live.tree $OperationDeadline
        $options = @{
            staging = $Live.staging; files = $stageFiles; localPath = $Context.initial.localPath
            invokeSetup = {
                param($program, $verb, $report)
                Invoke-OrdinarySetupCall $program $verb $report $Live $Context $OperationDeadline
            }
            confirmInstalled = {
                param($path, $digest)
                Confirm-OrdinaryInstalledFile $path $digest $Live $Context $OperationDeadline
            }
        }
        $arguments = @{
            SetupOnly = $true; PackageDirectory = Join-Path $Live.staging 'package'
            EvidenceDirectory = Join-Path $Live.staging 'setup'
            SourceRevision = $pins.productRevision; CarrierRevision = $pins.workflowRevision
            ArchiveSha256 = $pins.zipSha256; OrdinaryLaunch = $options
        }
        $raw = & (Join-Path $PSScriptRoot '../application-delivery/qualify-stock-windows-archive.ps1') @arguments
        $result = $raw | ConvertFrom-Json -AsHashtable
        if ($result.defaultInstallation -ceq 'PASS') {
            # Keep the earlier root observation if the final path readback fails.
            $result.defaultInstallation = 'INCOMPLETE'
            $setupFacts.setupInputReason = 'installed_input_unknown'
            if ($result.stage -ceq 'setup_complete' -and $Live.localDirectory -and $Live.programsDirectory -and
                $Live.installedDirectory -and $Live.installDirectories) {
                foreach ($directory in $Live.installDirectories) {
                    Assert-OrdinaryTime $OperationDeadline
                    if (!(Test-OrdinaryDirectoryPath $directory)) {
                        Stop-OrdinarySetupInput $setupFacts installed_input_mismatch
                    }
                }
                $setupFacts.installedRootVerified = $true
                [void]$setupFacts.Remove('setupInputReason')
                $result.defaultInstallation = 'PASS'
            }
        }
    } catch [IO.InvalidDataException] {
        if ($setupFacts.installCalls -eq 0 -and $setupFacts.statusCalls -eq 0) {
            $setupFacts.setupInputReason = 'staged_package_mismatch'
        }
    } catch { if (Test-OrdinaryCancellation $_.Exception) { throw } }
    foreach ($key in $setupFacts.Keys) { $result[$key] = $setupFacts[$key] }
    $null = Save-OrdinaryStageFact $journal $result
    $result
}

function Get-OrdinaryBoundProcess($Live) {
    $Live.child -and [OrdinaryWindowsProbe]::BindsChild(
        $Live.launcher.Id, $Live.childId, $Live.child, $Live.childStart)
}

function Read-OrdinaryBoundBytes([IO.Stream]$File, [int]$Limit, [long]$Deadline) {
    Assert-OrdinaryTime $Deadline
    $length = $File.Length
    if ($length -gt $Limit) { throw [IO.InvalidDataException]::new() }
    $bytes = [byte[]]::new($length)
    Assert-OrdinaryTime $Deadline
    $File.ReadExactly($bytes, 0, $bytes.Length)
    Assert-OrdinaryTime $Deadline
    ,$bytes
}

function Read-OrdinaryStockJsonObject([Text.Json.JsonElement]$Object, [string[]]$Required, [string[]]$Optional = @()) {
    if ($Object.ValueKind -ne 'Object') { throw [IO.InvalidDataException]::new() }
    $fields = [hashtable]::new([StringComparer]::Ordinal)
    foreach ($field in $Object.EnumerateObject()) {
        if ($field.Name -cnotin $Required -and $field.Name -cnotin $Optional -or $fields.ContainsKey($field.Name)) {
            throw [IO.InvalidDataException]::new()
        }
        $fields.Add($field.Name, $field.Value)
    }
    foreach ($key in $Required) {
        if (!$fields.ContainsKey($key)) { throw [IO.InvalidDataException]::new() }
    }
    $fields
}

function Read-OrdinarySetupReceipt([string]$Json) {
    $document = [Text.Json.JsonDocument]::Parse($Json)
    try {
        $fields = Read-OrdinaryStockJsonObject $document.RootElement @(
            'state','revision','version','previousRevision','desktop','cli','applicationData','runtime','browserPairing')
        $receipt = @{}
        foreach ($key in $fields.Keys) { $receipt[$key] = $fields[$key].GetString() }
        $receipt
    } finally { $document.Dispose() }
}

function Test-OrdinaryStockFormat([Text.Json.JsonElement]$Format) {
    $version = [uint32]0
    $Format.ValueKind -eq 'Number' -and $Format.TryGetUInt32([ref]$version) -and $version -eq 1
}

function Read-OrdinaryStockRelease([Text.Json.JsonElement]$Object, [Text.Encoding]$Utf8) {
    $release = Read-OrdinaryStockJsonObject $Object @('format','revision','productVersion','platform','desktop','cli')
    if (!(Test-OrdinaryStockFormat $release.format)) { throw [IO.InvalidDataException]::new() }
    $revision = $release.revision.GetString()
    $version = $release.productVersion.GetString()
    if (!(Test-OrdinaryValue $revision '^[a-f0-9]{40}\z') -or !$version -or
        $Utf8.GetByteCount($version) -ge 48 -or $release.platform.GetString() -cne 'windows-arm64') {
        throw [IO.InvalidDataException]::new()
    }
    $result = @{revision = $revision; productVersion = $version}
    foreach ($key in @('desktop','cli')) {
        $program = Read-OrdinaryStockJsonObject $release[$key] @('bytes','sha256')
        $bytes = [uint64]0
        $sha256 = $program.sha256.GetString()
        if ($program.bytes.ValueKind -ne 'Number' -or !$program.bytes.TryGetUInt64([ref]$bytes) -or
            $bytes -eq 0 -or $bytes -gt 150MB -or !(Test-OrdinaryValue $sha256 '^[a-f0-9]{64}\z')) {
            throw [IO.InvalidDataException]::new()
        }
        $result[$key] = @{bytes = $bytes; sha256 = $sha256}
    }
    $result
}

function Read-OrdinaryStockSelection([byte[]]$Bytes) {
    $utf8 = [Text.UTF8Encoding]::new($false, $true)
    $json = $null
    try {
        $json = [Text.Json.JsonDocument]::Parse($utf8.GetString($Bytes))
        $state = Read-OrdinaryStockJsonObject $json.RootElement @('format','launcherSha256','active') @('previous')
        $launcher = $state.launcherSha256.GetString()
        if (!(Test-OrdinaryStockFormat $state.format) -or !(Test-OrdinaryValue $launcher '^[a-f0-9]{64}\z')) {
            throw [IO.InvalidDataException]::new()
        }
        $active = Read-OrdinaryStockRelease $state.active $utf8
        if ($state.ContainsKey('previous') -and $state.previous.ValueKind -ne 'Null') {
            $previous = Read-OrdinaryStockRelease $state.previous $utf8
            if ($previous.revision -ceq $active.revision) { throw [IO.InvalidDataException]::new() }
        }
        @{launcherSha256 = $launcher; active = $active}
    } catch [Text.Json.JsonException], [Text.DecoderFallbackException], [Text.EncoderFallbackException], [InvalidOperationException] {
        throw [IO.InvalidDataException]::new()
    } finally { if ($json) { $json.Dispose() } }
}

function Read-OrdinaryLaunchInputPaths($Live, $Fact, [long]$Deadline) {
    $Fact.launchInputs = $null
    $Fact.launchInputReason = 'launch_inputs_unknown'
    $inputs = [ordered]@{
        launch_inputs = @('launcherImage','productImage','cliImage')
        launch_marker = @('installationMarker')
        launch_selector = @('activeSelection')
    }
    foreach ($group in $inputs.GetEnumerator()) {
        $Fact.launchInputReason = $group.Key + '_unknown'
        foreach ($name in $group.Value) {
            Assert-OrdinaryTime $Deadline
            if (!$Live[$name]) { return }
            $matched = Test-OrdinaryImagePath $Live[$name]
            Assert-OrdinaryTime $Deadline
            if ($matched -isnot [bool]) { return }
            if (!$matched) {
                $Fact.launchInputs = $false
                $Fact.launchInputReason = $group.Key + '_mismatch'
                return
            }
        }
    }
    Assert-OrdinaryTime $Deadline
    $Fact.launchInputs = $true
    [void]$Fact.Remove('launchInputReason')
}

function Open-OrdinaryLaunchInputs($Live, $Context, [long]$Deadline) {
    $fact = @{launchInputs = $null; launchInputReason = 'launch_inputs_unknown'}
    $group = 'launch_inputs'
    try {
        $root = $Live.installedDirectory
        if (!$root) { return $fact }
        if (!(Test-OrdinaryDirectoryPath $root)) { throw [IO.InvalidDataException]::new() }
        $revision = $Context.pins.productRevision
        $members = $Context.members
        $release = Open-OrdinaryReleaseDirectory $root $revision $Live.installDirectories $Deadline
        $Live.launcherImage = Open-OrdinaryVerifiedImage (Join-Path $root.path 'Kareero.exe') $root $members.setupSha256 $Deadline
        $Live.productImage = Open-OrdinaryVerifiedImage (Join-Path $release.path 'kareero.exe') $release $members.desktopSha256 $Deadline
        $Live.cliImage = Open-OrdinaryVerifiedImage (Join-Path $release.path 'kareero-cli.exe') $release $members.cliSha256 $Deadline
        $group = 'launch_marker'
        $Live.installationMarker = Open-OrdinaryBoundFile (Join-Path $root.path '.kareero-installation') $root $Deadline
        $marker = Read-OrdinaryBoundBytes $Live.installationMarker.file 128 $Deadline
        if ([Text.Encoding]::ASCII.GetString($marker) -cne "Kareero Windows installation v1`n") {
            throw [IO.InvalidDataException]::new()
        }
        $group = 'launch_selector'
        $Live.activeSelection = Open-OrdinaryBoundFile (Join-Path $root.path 'active.json') $root $Deadline
        $selection = Read-OrdinaryStockSelection (Read-OrdinaryBoundBytes $Live.activeSelection.file 12000 $Deadline)
        $active = $selection.active
        if ($selection.launcherSha256 -cne $members.setupSha256 -or $active.revision -cne $revision -or
            $active.productVersion -cne $members.productVersion -or $active.desktop.sha256 -cne $members.desktopSha256 -or
            $active.cli.sha256 -cne $members.cliSha256 -or $active.desktop.bytes -ne $Live.productImage.file.Length -or
            $active.cli.bytes -ne $Live.cliImage.file.Length) { throw [IO.InvalidDataException]::new() }
        try { Read-OrdinaryLaunchInputPaths $Live $fact $Deadline } catch { }
    } catch [IO.InvalidDataException] {
        $fact.launchInputs = $false
        $fact.launchInputReason = $group + '_mismatch'
    } catch {
        if ($fact.launchInputReason -eq 'launch_inputs_unknown') { $fact.launchInputReason = $group + '_unknown' }
    }
    Assert-OrdinaryTime $Deadline
    $fact
}

function Read-OrdinaryLaunchParents($Live, $Fact, [long]$Deadline) {
    $Fact.launchInputs = $null
    if ($Fact.threadDesktop -eq $true) {
        $Fact.threadDesktop = if ($null -ne $Live.launchThread -and $null -ne $Fact.threadId) { $Fact.threadId -eq $Live.launchThread }
    }
    if ($Fact.localAppData -ne $true) { return }
    $local = $Live.localDirectory
    try { $localMatches = Test-OrdinaryDirectoryPath $local } catch { $localMatches = $null }
    if ($localMatches -isnot [bool]) { $Fact.localAppData = $null; return }
    if (!$localMatches -or ($local.binding.Identity + ':' + $local.binding.Path) -cne $Fact.folderKey) {
        $Fact.localAppData = $false
        return
    }
    try {
        foreach ($directory in $Live.installDirectories) {
            Assert-OrdinaryTime $Deadline
            $matched = Test-OrdinaryDirectoryPath $directory
            if ($matched -isnot [bool]) { throw [IO.IOException]::new() }
            if (!$matched) {
                $Fact.launchInputs = $false
                $Fact.launchInputReason = 'launch_inputs_mismatch'
                break
            }
        }
        if ($Fact.launchInputs -ne $false) { Read-OrdinaryLaunchInputPaths $Live $Fact $Deadline }
    } catch { }
    # The last filesystem observation uses the same held LocalApplicationData directory as Setup.
    Assert-OrdinaryTime $Deadline
    $Fact.appDataAbsent = Read-OrdinaryBoundAbsent $local 'com.ejupilabs.kareero'
}

function Invoke-OrdinaryLaunchCall($Live, $Context, [long]$Deadline, $Operations) {
    $fact = @{launcherCount = 0}
    try {
        if (!(Save-OrdinaryStageFact $journal $fact)) { return @{} }
        $info = & $Operations.prepare
        if (!$info) { return $fact }
        $cutoff = [Math]::Min($Deadline, (New-OrdinaryDeadline 10))
        if (!(Save-OrdinaryStageFact $journal @{launcherCount = $null})) { return $fact }
        $eligibility = Read-OrdinaryActionEligibility 'pre-launch eligibility' $cutoff $Context.initial @{
            context = $Operations.context
            checkpoint = {
                param($failedContext)
                $fact.eligibility = $failedContext
                $null = Save-OrdinaryStageFact $journal $fact
            }
            roots = {
                param($rootFact, $limit)
                & $Operations.roots $rootFact $limit
                if (!(Get-OrdinaryContextDecision $rootFact $Context.initial 'pre-launch eligibility')) {
                    Assert-OrdinaryTime $limit
                    $continuity = Read-OrdinaryStockAbsenceContinuity launch
                    $rootFact.appDataContinuityUnproved = $continuity -isnot [bool] -or !$continuity
                }
            }
        }
        if (Get-OrdinaryContextDecision $eligibility $Context.initial 'pre-launch eligibility' -RequireAppDataContinuity) {
            $fact.eligibility = $eligibility
            $null = Save-OrdinaryStageFact $journal $fact
            return $fact
        }
        if ((Get-OrdinaryRemaining $cutoff) -le 0) {
            $fact.eligibility = @{contextTimedOut = $true}
            $null = Save-OrdinaryStageFact $journal $fact
            return $fact
        }
        $fact.launcherCount = $null
        $Live.launcherUnsettled = $true
        $Live.launcher = & $Operations.start $info
        if (!$Live.launcher) { return $fact }
        $fact.launcherCount = 1
        $null = Save-OrdinaryStageFact $journal $fact
    } catch {
        if (Test-OrdinaryCancellation $_.Exception) { throw }
        if ($fact.launcherCount -eq 0) { $null = Save-OrdinaryStageFact $journal $fact }
    }
    $fact
}

function Start-OrdinaryStockLauncher($Live, $Context, [long]$Deadline) {
    $fact = Invoke-OrdinaryLaunchCall $Live $Context $Deadline @{
        prepare = {
            if (!$Live.readyForLaunch -or !$Live.installedDirectory -or (Get-OrdinaryRemaining $Deadline) -le 75) { return }
            if (@([OrdinaryWindowsProbe]::Processes() | Where-Object Name -IEQ 'kareero.exe').Count) { return }
            Assert-OrdinaryTime $Deadline
            $Live.foregroundWatch = [OrdinaryWindowsProbe+ForegroundWatch]::new()
            New-OrdinaryProcessInfo $Live.launcherImage.path $Live.installedDirectory.path @()
        }
        context = { param($stage, $limit) Read-OrdinaryContext $stage $limit -ContextOnly }
        roots = { param($sample, $limit) Read-OrdinaryLaunchParents $Live $sample $limit }
        start = { param($info) [Diagnostics.Process]::Start($info) }
    }
    if ($fact.launcherCount -ne 1) { return $fact }
    $token = $null
    try {
        $live.launcher.StandardInput.Close()
        $live.launcherStdout = $live.launcher.StandardOutput.BaseStream.CopyToAsync([IO.Stream]::Null)
        $live.launcherStderr = $live.launcher.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
        $launcherStart = [OrdinaryWindowsProbe]::Started($live.launcher.SafeHandle)
        $launcherExitTime = $null
        while ((Get-OrdinaryRemaining $Deadline) -gt 100) {
            $candidates = @([OrdinaryWindowsProbe]::ChildCandidates($live.launcher.Id))
            if ($candidates.Count -gt 1) { return $fact }
            if ($live.launcher.HasExited) {
                $live.launcherUnsettled = $false
                if ($live.launcher.ExitCode -ne 0) { return $fact }
                $fact.launcherExited = $true
                $launcherExitTime = $live.launcher.ExitTime.ToUniversalTime().ToFileTimeUtc()
            }
            if ($candidates.Count -eq 1) {
                $candidate = $candidates[0]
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
        $fact.image = Test-OrdinaryFileBinding $Live.productImage.binding $image
        $fact.nativeImage = [OrdinaryWindowsProbe]::NativeArm64($live.child)
        if ($fact.image -and $fact.nativeImage) {
            $fact.imageSha256 = $Context.members.desktopSha256
        }
        $token = [OrdinaryWindowsProbe]::Token($live.child)
        $fact.user = [OrdinaryWindowsProbe]::User($token) -ceq $context.initial.userKey
        $fact.session = [OrdinaryWindowsProbe]::TokenSession($token) -eq $context.initial.sessionKey -and
            [OrdinaryWindowsProbe]::Session($live.childId) -eq $context.initial.sessionKey
        if (Get-OrdinaryBoundProcess $live) { $fact.singleChild = $true }
    } catch { }
    finally {
        if ($token) { $token.Dispose() }
        if ($Live['launcherUnsettled']) {
            # Keep the selection held if the launcher might still read it.
            try {
                if ($Live.launcher.HasExited -or $Live.launcher.WaitForExit((Get-OrdinaryRemaining $Deadline))) {
                    $Live.launcherUnsettled = $false
                }
            } catch { }
        }
    }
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

function Test-OrdinaryMainWindow($Window) {
    foreach ($key in @('owned','visible','nonMinimized','uncloaked','topLevel','onMonitor','unowned','expectedMain')) {
        $value = $Window.$key
        if ($value -isnot [bool] -or !$value) { return $false }
    }
    $true
}

function Read-OrdinaryWindowForeground($Live, $Context, $Window, [long]$Deadline) {
    if ((Get-OrdinaryRemaining $Deadline) -le 0) { return }
    $console = [OrdinaryWindowsProbe]::ReadConsole($PID, $context.initial.sessionKey)
    if ($console.Connected -ne $true -or $console.SameSession -ne $true -or $console.Station -ne $true -or
        $console.DefaultDesktop -ne $true -or $console.Thread -ne $true -or $console.ThreadId -ne $live.launchThread -or
        (Get-OrdinaryRemaining $Deadline) -le 0 -or
        !(Get-OrdinaryBoundProcess $live) -or !$live.foregroundWatch.SameLifetime($window.Handle)) { return }
    $readback = [OrdinaryWindowsProbe]::ReadWindow($live.childId)
    if (![OrdinaryWindowsProbe]::MatchesWindow($readback, $window.Handle, $window.Thread)) { return }
    $coverage = $Live.foregroundWatch.CoversBackground($readback.Handle, $Live.childId)
    if ((!$coverage -and !$Live.foregroundWatch.SameLifetime($Window.Handle)) -or
        (Get-OrdinaryRemaining $Deadline) -le 0 -or !(Get-OrdinaryBoundProcess $Live) -or
        (Get-OrdinaryRemaining $Deadline) -le 0) { return }

    # The child census and window census are separate samples. Refresh the window
    # and history after the child census, then check the exact target after history.
    $current = [OrdinaryWindowsProbe]::ReadWindow($Live.childId)
    if (![OrdinaryWindowsProbe]::MatchesWindow($current, $Window.Handle, $Window.Thread) -or
        (Get-OrdinaryRemaining $Deadline) -le 0) { return }
    if ((Get-OrdinaryRemaining $Deadline) -le 0) { return }
    $final = [OrdinaryWindowsProbe]::ReadExpectedWindow($Window.Handle, $Live.childId)
    if (![OrdinaryWindowsProbe]::MatchesExpectedWindow($final, $Window.Handle, $Window.Thread) -or
        !$Live.foregroundWatch.SameLifetime($Window.Handle) -or
        [OrdinaryWindowsProbe]::ReadOwner($Window.Handle, $Window.Thread, $Live.childId) -ne $true -or
        ![OrdinaryWindowsProbe]::MatchesChildLifetime($Live.child, $Live.childStart) -or
        (Get-OrdinaryRemaining $Deadline) -le 0) { return }

    # Asynchronous events cannot cover the full interval through the later point read.
    $fact = Get-OrdinaryWindowFact $final
    $fact.coverageComplete = $false
    $fact.foreground = $null
    if ($final.Foreground -is [bool] -and $final.ForegroundObservedAt -gt 0 -and
        $final.ForegroundObservedAt -lt $Deadline) {
        $fact.foregroundPoint = $final.Foreground
        $fact.foregroundPointRemainingMs = [int][Math]::Floor(1000.0 *
            ($Deadline - $final.ForegroundObservedAt) / [Diagnostics.Stopwatch]::Frequency)
        if ($final.Foreground) { $fact.foreground = $true }
    }
    $fact
}

function Get-OrdinaryWindowFact($Window) {
    @{
        owned = $Window.Owned; visible = $Window.Visible; nonMinimized = $Window.NonMinimized
        uncloaked = $Window.Uncloaked; topLevel = $Window.TopLevel; onMonitor = $Window.OnMonitor
        unowned = $Window.Unowned; expectedMain = $Window.ExpectedMain; foreground = $Window.Foreground
    }
}

function Read-OrdinaryForeground($Live, $Context, [long]$Deadline, $Journal) {
    $stable = $null
    $stableSamples = 0
    try {
        while ((Get-OrdinaryRemaining $Deadline) -gt 150) {
            if (!(Get-OrdinaryBoundProcess $live)) { return @{} }
            $window = [OrdinaryWindowsProbe]::ReadWindow($live.childId)
            if (!$window.SearchComplete) { return @{} }
            if ($window.Candidates -gt 1) {
                $live.window = $null
                return @{}
            }
            if ($window.Handle -eq [IntPtr]::Zero) {
                if ($stable) { $live.window = $null; return @{} }
                Start-Sleep -Milliseconds 40
                continue
            }
            if ($window.Owned -ne $true -or
                !$live.foregroundWatch.SameLifetime($window.Handle) -or
                ($stable -and ($window.Handle -ne $stable.Handle -or $window.Thread -ne $stable.Thread))) {
                $live.window = $null
                return @{}
            }
            if (!(Test-OrdinaryMainWindow $window)) {
                if ($stable) { $live.window = $null; return @{} }
                Start-Sleep -Milliseconds 40
                continue
            }
            $live.window = $stable = $window
            $stableSamples++
            if (!(Get-OrdinaryBoundProcess $live) -or
                [OrdinaryWindowsProbe]::ReadOwner($window.Handle, $window.Thread, $live.childId) -ne $true) {
                $live.window = $null
                return @{}
            }
            if ($window.Foreground -ne $false -or !$live.foregroundWatch.CoversBackground($window.Handle, $live.childId)) {
                $final = Read-OrdinaryWindowForeground $live $context $window $Deadline
                if (!$final -or (Get-OrdinaryRemaining $Deadline) -le 0) { return @{} }
                if ($Journal) { $null = Save-OrdinaryStageFact $Journal $final }
                return $final
            }
            Start-Sleep -Milliseconds 40
        }
        if ($stableSamples -ge 2 -and (Get-OrdinaryRemaining $Deadline) -gt 50) {
            $final = Read-OrdinaryWindowForeground $live $context $stable $Deadline
            if ($final -and (Get-OrdinaryRemaining $Deadline) -gt 0) {
                if ($Journal) { $null = Save-OrdinaryStageFact $Journal $final }
                return $final
            }
        }
    } catch { }
    @{}
}

function Read-OrdinaryCloseFact([long]$Deadline, [scriptblock]$Observe) {
    if ((Get-OrdinaryRemaining $Deadline) -le 0) { return }
    try {
        $measured = & $Observe
        if ((Get-OrdinaryRemaining $Deadline) -gt 0 -and $measured -is [bool]) { $measured }
    } catch {
        if (Test-OrdinaryCancellation $_.Exception) { throw [OperationCanceledException]::new() }
    }
}

function Read-OrdinaryWithheldClose($Live, [long]$Deadline, $Journal) {
    $fact = @{requested = $false; processExited = $null; normalExit = $null; released = $null; resourcesReleased = $null}
    if ($Journal) { $null = Save-OrdinaryStageFact $Journal $fact }
    $window = $Live['window']
    # Stock APIs cannot bind the same child and window at the action. Observe only.
    while ($Live.child -and (Get-OrdinaryRemaining $Deadline) -gt 20) {
        if (!$fact.processExited) {
            $fact.processExited = Read-OrdinaryCloseFact $Deadline {
                if (![OrdinaryWindowsProbe]::Alive($Live.child)) { $true }
            }
            if ($Journal -and $fact.processExited) { $null = Save-OrdinaryStageFact $Journal $fact }
        }
        if ($window -and !$fact.released) {
            $fact.released = Read-OrdinaryCloseFact $Deadline {
                if ([OrdinaryWindowsProbe]::Released($window.Handle, $window.Thread, $Live.childId)) { $true }
            }
            if ($Journal -and $fact.released) { $null = Save-OrdinaryStageFact $Journal $fact }
        }
        if ($fact.processExited -and $null -eq $fact.normalExit) {
            $fact.normalExit = Read-OrdinaryCloseFact $Deadline {
                [OrdinaryWindowsProbe]::ExitCode($Live.child) -eq 0
            }
            if ($Journal -and $null -ne $fact.normalExit) { $null = Save-OrdinaryStageFact $Journal $fact }
        }
        if ($null -ne $fact.normalExit -and (!$window -or $fact.released)) { break }
        $left = Get-OrdinaryRemaining $Deadline
        if ($left -le 20) { break }
        Start-Sleep -Milliseconds ([Math]::Min(75, $left - 15))
    }
    # Even known child exit and window release leave full resource lifetime unresolved.
    $fact
}

function Remove-OrdinaryStageEntry($Entry, [long]$Deadline, $Operations) {
    Assert-OrdinaryTime $Deadline
    if ($Entry.guard) {
        $Entry.guard.Dispose()
        $Entry.guard = $null
    }
    Assert-OrdinaryTime $Deadline
    # Keep the original identity reference until the deletion handle is bound. The parent stays held.
    $handle = & $Operations.open $Entry 'delete'
    try {
        if (!$handle -or !(Test-OrdinaryFileBinding $Entry.binding (& $Operations.bind $handle))) { return $false }
        Assert-OrdinaryTime $Deadline
        $Entry.reference.Dispose()
        $Entry.reference = $null
        Assert-OrdinaryTime $Deadline
        & $Operations.delete $handle
    } finally { if ($handle) { $handle.Dispose() } }
    Assert-OrdinaryTime $Deadline
    $remaining = & $Operations.open $Entry 'reference'
    if ($remaining) { $remaining.Dispose(); return $false }
    Assert-OrdinaryTime $Deadline
    $true
}

function Clear-OrdinaryStaging($Live, [long]$Deadline) {
    if (!$Live.detachedObserver) {
        if ($Live.launcherUnsettled -and $Live.launcher) {
            try { if ($Live.launcher.HasExited) { $Live.launcherUnsettled = $false } } catch { }
        }
        if (!$Live.launcherUnsettled) {
            foreach ($name in @('activeSelection','installationMarker','cliImage','productImage','launcherImage')) {
                $image = $Live[$name]
                if ($image) { try { $image.file.Dispose() } catch { } }
            }
            if ($Live.launcher) { try { $Live.launcher.Dispose() } catch { } }
            Close-OrdinaryDirectories $Live.installDirectories
        }
        foreach ($resource in @($Live.foregroundWatch, $Live.child)) {
            if ($resource) { try { $resource.Dispose() } catch { } }
        }
    }
    if ($Live.stagingBusy -or $Live.receiverUnsettled -or $Live.setupActive) { return @{staging = 'unknown'} }
    $tree = $Live.tree
    try {
        if (!$Live.staging) { return @{staging = 'not needed'} }
        if (!$tree -or $tree.unresolvedCreation -or !$tree.entries[$Live.staging]) { return @{staging = 'unknown'} }
        $operations = @{
            open = {
                param($entry, $operation)
                [OrdinaryWindowsProbe]::StageChild($entry.parent.guard, $entry.leaf, $entry.directory, $operation)
            }
            bind = { param($handle) [OrdinaryWindowsProbe]::BindFile($handle) }
            delete = { param($handle) [OrdinaryWindowsProbe]::DeleteStageHandle($handle) }
        }
        for ($index = $tree.order.Count - 1; $index -ge 0; $index--) {
            if (!(Remove-OrdinaryStageEntry $tree.order[$index] $Deadline $operations)) { return @{staging = 'unknown'} }
        }
        Assert-OrdinaryTime $Deadline
        @{staging = 'removed'}
    } catch { @{staging = 'unknown'} }
    finally {
        if ($tree) {
            foreach ($entry in $tree.order) {
                if ($entry.guard) { $entry.guard.Dispose() }
                if ($entry.reference) { $entry.reference.Dispose() }
            }
            Close-OrdinaryDirectories $tree.ancestors
        }
    }
}

function Invoke-OrdinaryLiveStage([string]$Stage, $Context, [long]$Deadline, $Live, $Journal) {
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
            $inputs = Open-OrdinaryLaunchInputs $Live $Context $Deadline
            $fact = Read-OrdinaryContext $Stage $Deadline
            foreach ($key in $inputs.Keys) { $fact[$key] = $inputs[$key] }
            $live.readyForLaunch = $inputs.launchInputs -eq $true
            $live.launchThread = $fact.threadId
            $fact
        }
        'launch and child binding' { Start-OrdinaryStockLauncher $Live $Context $Deadline }
        'child rights' { Read-OrdinaryChildRights $Live $Context }
        foreground { Read-OrdinaryForeground $Live $Context $Deadline $Journal }
        'normal close' { Read-OrdinaryWithheldClose $Live $Deadline $Journal }
        cleanup { Clear-OrdinaryStaging $Live $Deadline }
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
    $journal = [hashtable]::Synchronized(@{deadline = $Deadline; closed = $false; snapshot = $null})
    $pipeline = [powershell]::Create()
    $pipeline.Runspace = $observer
    $null = $pipeline.AddScript({
        param($entry, $stage, $context, $deadline, $live, $journal)
        . $entry
        $rows = @(Invoke-OrdinaryLiveStage $stage $context $deadline $live $journal *>&1 |
            Where-Object { $_ -is [System.Collections.IDictionary] })
        if ($rows.Count -eq 1) { @{fact = $rows[0]; completed = [Diagnostics.Stopwatch]::GetTimestamp()} }
    }.ToString()).AddArgument($Entry).AddArgument($Stage).AddArgument($Context).AddArgument($Deadline).AddArgument($Live).AddArgument($journal)
    $finished = $false
    $accepted = $false
    $partial = @{}
    try {
        $pending = $pipeline.BeginInvoke()
        $finished = $pending.AsyncWaitHandle.WaitOne((Get-OrdinaryRemaining $Deadline))
        if ($finished) {
            $rows = @($pipeline.EndInvoke($pending) | Where-Object { $_ -is [System.Collections.IDictionary] })
            if ($rows.Count -eq 1 -and $rows[0].completed -lt $Deadline -and $rows[0].fact.Count -gt 0) {
                $accepted = $true
                return $rows[0].fact
            }
        }
    } catch {
        if (Test-OrdinaryCancellation $_.Exception) { throw [OperationCanceledException]::new() }
    } finally {
        # Freeze the in-time partial results before asynchronous stop can resume or interrupt a writer.
        $partial = Read-OrdinaryStageFact $journal
        if (!$accepted -and $Stage -in @('package verification','verified Setup','cleanup')) { $live.stagingBusy = $true }
        if ($finished) {
            $pipeline.Dispose()
            if ($cleanupOnly) { $observer.Dispose() }
        } else {
            $live.detachedObserver = $true
            try { $null = $pipeline.BeginStop($null, $null) } catch { }
        }
    }
    if ($Stage -cin @('verified Setup','launch and child binding','normal close')) { $partial.stageObservationIncomplete = $true }
    $partial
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
        Invoke-OrdinaryLaunchAttempt -Identity $identity -Pins $script:ordinaryPins -StockObservation -Probe {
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
