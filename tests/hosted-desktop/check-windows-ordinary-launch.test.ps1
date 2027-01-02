param([switch]$WorkflowOnly, [ValidateSet('Action','Window','Resources','Deadline','Foreground','SetupMarker','LaunchSelector','InputChanges','ActionDeadline','LiveBinding','ReceiptRecovery','ActionContinuity','CloseDisposition','PartialObservation','TeardownReporting','CloseTargetBinding','FinalForegroundEvidence','ActionContextEvidence')][string]$Regression)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$script:checks = 0
function Assert-Equal($Actual, $Expected, [string]$Case) {
    $left = ConvertTo-Json -InputObject $Actual -Compress -Depth 20
    $right = ConvertTo-Json -InputObject $Expected -Compress -Depth 20
    if ($left -cne $right) { throw "Assertion failed: $Case (expected $right, observed $left)" }
    $script:checks++
}

$workflowFixtures = @'
import base64
import json
import re
import subprocess
import yaml

class WorkflowLoader(yaml.SafeLoader):
    pass
WorkflowLoader.yaml_implicit_resolvers = {
    key: [pair for pair in rules if pair[0] != "tag:yaml.org,2002:bool"]
    for key, rules in yaml.SafeLoader.yaml_implicit_resolvers.items()
}
WorkflowLoader.add_implicit_resolver("tag:yaml.org,2002:bool", re.compile(r"^(true|false)$"), list("tf"))
path = ".github/workflows/hosted-desktop.yml"
base = yaml.load(subprocess.check_output(["git", "show", "f3d398eed54caf92e1146893743696077ea8c55e:" + path]), Loader=WorkflowLoader)
with open(path, encoding="utf-8") as file:
    candidate = yaml.load(file, Loader=WorkflowLoader)
archive = "archive-installed-documents"
ordinary = "archive-ordinary-user-launch"
old_inputs = base["on"]["workflow_dispatch"]["inputs"]
inputs = candidate["on"]["workflow_dispatch"]["inputs"]
old_options = old_inputs["operation"]["options"]
assert inputs["operation"]["options"].count(ordinary) == 1
assert [x for x in inputs["operation"]["options"] if x != ordinary] == old_options
assert inputs["operation"]["default"] == old_inputs["operation"]["default"] == "standard"
assert inputs["fixture_revision"]["default"] == old_inputs["fixture_revision"]["default"]
assert candidate["on"]["pull_request"] == base["on"]["pull_request"]
assert candidate["permissions"] == base["permissions"]
# The historical job is now left out only for a pull request which changes none of its files. Check
# that one addition exactly, then compare everything else with it taken away.
choice = candidate["jobs"].pop("historical-windows-files")
historical = candidate["jobs"]["hosted-desktop"]
before_choice = base["jobs"]["hosted-desktop"]["if"]
assert choice["if"] == before_choice
assert historical.pop("needs") == "historical-windows-files"
assert historical["if"] == ("!cancelled() && needs.historical-windows-files.outputs.needed != 'false' && "
                            "(" + " ".join(before_choice.split()) + ")")
historical["if"] = before_choice
assert candidate["jobs"].keys() == base["jobs"].keys()
for name, job in base["jobs"].items():
    if name != archive:
        assert candidate["jobs"][name] == job, name
for key in ("permissions", "runs-on", "timeout-minutes"):
    assert candidate["jobs"][archive][key] == base["jobs"][archive][key], key

def evaluate(expr, values):
    def folded(value):
        return value.lower() if isinstance(value, str) else value
    def resolve(token):
        return folded(values[token] if token in values else token)
    def replace(match):
        if match[1] is not None:
            return repr(str(resolve(match[1])).startswith(str(resolve(match[2]))))
        if match[3] is not None:
            return repr(match[3].lower())
        if match[4].isdigit():
            return match[4]
        value = resolve(match[4])
        return repr(value) if isinstance(value, str) else str(value)
    expr = re.sub(r"startsWith\(([\w.]+), '([^']*)'\)|'([^']*)'|([\w.]+)", replace, expr)
    return bool(eval(expr.replace("&&", " and ").replace("||", " or ").replace("!=", "<>").replace("!", " not ").replace("<>", "!=").strip(), {"__builtins__": {}}))

def steps(job, values):
    return [step for step in job["steps"] if evaluate(step.get("if", "true").replace("always()", "true"), values)]

for event in ("pull_request", "workflow_dispatch"):
    for repo in ("ejupi-labs/kareero-harness", "synthetic/fork"):
        for head in ("ejupi-labs/kareero-harness", "synthetic/fork"):
            for attempt in (1, 2):
                for revision in ("", "b" * 40):
                    for op in old_options + [ordinary]:
                        values = {"github.event_name": event, "github.repository": repo, "github.event.repository.private": False,
                                  "github.event.pull_request.head.repo.full_name": head, "github.run_attempt": attempt,
                                  "inputs.operation": op, "inputs.package_revision": revision, "true": True, "false": False}
                        before = [name for name, job in base["jobs"].items() if evaluate(job["if"], values)]
                        after = [name for name, job in candidate["jobs"].items() if evaluate(job["if"], values)]
                        if op != ordinary or event == "pull_request":
                            assert before == after, (event, op, before, after)
                            if archive in before:
                                old = steps(base["jobs"][archive], values)
                                new = steps(candidate["jobs"][archive], values)
                                assert len(new) == len(old)
                                for left, right in zip(old, new):
                                    assert {k:v for k,v in left.items() if k != "if"} == {k:v for k,v in right.items() if k != "if"}
                        elif repo == "ejupi-labs/kareero-harness" and attempt == 1:
                            assert after == [archive], (event, op, after, values, candidate["jobs"][archive]["if"])
                            selected = steps(candidate["jobs"][archive], values)
                            assert len(selected) == 1 and not selected[0].get("uses")
                            assert "check-windows-ordinary-launch.ps1" in selected[0]["run"]
                            assert "${{ inputs.fixture_revision" not in json.dumps(selected)
                            assert not any("inputs." in str(v) and ordinary not in str(v) for v in candidate["jobs"][archive]["env"].values())
                        else:
                            assert not after, after
run = next(step["run"] for step in candidate["jobs"][archive]["steps"] if step.get("name") == "Check the ordinary-user Windows launch")
guard = run[run.index("function Get-ReviewedSource"):run.index("function Invoke-SourceGit")]
encoded = base64.b64encode(run.encode()).decode()
parse = (
    "$tokens=$errors=$null; "
    "$source=[Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('" + encoded + "')); "
    "$null=[Management.Automation.Language.Parser]::ParseInput($source,[ref]$tokens,[ref]$errors); "
    "if ($errors.Count) { exit 1 }"
)
assert subprocess.run(["pwsh", "-NoLogo", "-NoProfile", "-NonInteractive", "-Command", parse], capture_output=True).returncode == 0
script = r'''
$ErrorActionPreference = 'Stop'
$repository = 'Ejupi-Labs/kareero-harness'
$workflow = '.github/workflows/hosted-desktop.yml'
$operation = 'archive-ordinary-user-launch'
$env:GITHUB_EVENT_NAME = 'workflow_dispatch'
$env:GITHUB_REPOSITORY = $repository
$env:RUNNER_ENVIRONMENT = 'github-hosted'
$env:GITHUB_REF = 'refs/heads/synthetic'
$env:GITHUB_WORKFLOW_REF = "$repository/$workflow@${env:GITHUB_REF}"
$sha = 'b' * 40
$env:GITHUB_WORKFLOW_SHA = $env:GITHUB_SHA = $sha
$runId = '123'
$attempt = '1'
$event = @{ repository = @{full_name = $repository; private = $false}; inputs = @{operation = $operation; fixture_revision = $sha} }
function Expect-Source($reason) {
    $observed = Get-ReviewedSource $event
    if ($observed.reason -cne $reason) { throw 'Synthetic source predicate disagreed.' }
    if (!$reason -and $observed.revision -cne $sha) { throw 'Verified source SHA did not bind.' }
}
Expect-Source $null
$event.inputs.fixture_revision = 'SYNTHETIC_UNTRUSTED_SOURCE'
Expect-Source 'source_revision_mismatch'
$event.inputs.fixture_revision = $sha
$env:GITHUB_SHA = 'c' * 40
Expect-Source 'source_revision_mismatch'
$env:GITHUB_SHA = $sha
$env:GITHUB_WORKFLOW_SHA = ''
Expect-Source 'source_provenance_unknown'
$env:GITHUB_WORKFLOW_SHA = $sha
$env:GITHUB_WORKFLOW_REF = "$repository/.github/workflows/other.yml@${env:GITHUB_REF}"
Expect-Source 'source_workflow_mismatch'
$env:GITHUB_WORKFLOW_REF = "$repository/$workflow@${env:GITHUB_REF}"
$event.inputs.operation = $operation.ToUpperInvariant()
Expect-Source 'source_selection_refused'
$event.inputs.operation = $operation
$event.repository.private = $true
Expect-Source 'source_selection_refused'
$event.repository.private = $false
$env:GITHUB_REPOSITORY = 'synthetic/fork'
Expect-Source 'source_selection_refused'
$env:GITHUB_REPOSITORY = $repository
$attempt = '2'
Expect-Source 'source_selection_refused'
'''
checked = subprocess.run(["pwsh", "-NoLogo", "-NoProfile", "-NonInteractive", "-Command", guard + script], text=True, capture_output=True)
assert checked.returncode == 0, "source predicate fixture failed"
assert not checked.stdout and not checked.stderr, "source predicate emitted unprojected output"
assert run.index("Get-ReviewedSource $event") < run.index("Invoke-SourceGit @('init'")
assert run.index("rev-parse','HEAD") < run.index("check-windows-ordinary-launch.ps1")
assert "actions/checkout" not in run
assert "GIT_TERMINAL_PROMPT" in run and "credential.helper=" in run
print("Workflow matrix passed.")
'@
Push-Location (Join-Path $PSScriptRoot '../..')
try {
    $workflowFixtures | python -
    if ($LASTEXITCODE -ne 0) { throw 'Workflow fixture failed.' }
} finally { Pop-Location }

if ($WorkflowOnly) { return }

function Get-SyntheticHash([string]$Text) {
    [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($Text))).ToLowerInvariant()
}

$verifier = Join-Path $PSScriptRoot 'check-windows-ordinary-launch.ps1'
if (!(Test-Path -LiteralPath $verifier)) { throw 'RED: the ordinary launch route is missing.' }
. $verifier

$identity = @{workflowRevision = 'a' * 40; runId = '123'; attempt = '1'}
$pins = @{
    runId = '234'; workflowRevision = 'b' * 40; attempt = '1'; jobId = '345'
    artifactId = '456'; productRevision = 'c' * 40; outerSha256 = Get-SyntheticHash 'synthetic outer bytes'; zipSha256 = Get-SyntheticHash 'synthetic inner bytes'
}
$source = 'source binding'
$initial = 'initial eligibility'
$package = 'package verification'
$preSetup = 'pre-Setup eligibility'
$setup = 'verified Setup'
$preLaunch = 'pre-launch eligibility'
$launch = 'launch and child binding'
$rights = 'child rights'
$foreground = 'foreground'
$close = 'normal close'
$cleanup = 'cleanup'

$canary = 'SYNTHETIC_PRIVATE_ACCOUNT_SID_PROCESS_MACHINE_PATH_TOKEN'
function New-Measurements {
    $context = @{
        image = 'windows-11-arm'; imageVersion = '20261201.1.0'; windowsBuild = '10.0.26100'
        windows = $true; osArchitecture = 'Arm64'; verifierArchitecture = 'Arm64'
        primaryIdentity = $true; effectiveContext = $true; elevated = $false
        integrity = 'medium'; administratorEnabled = $false
        profileOwner = $true; profileLoaded = $true; localAppData = $true
        activeConsole = $true; consoleConnected = $true; consoleSession = $true
        interactiveStation = $true; defaultDesktop = $true; threadDesktop = $true
        userKey = 'synthetic-user'; sessionKey = 12; profileKey = 'synthetic-profile'
        folderKey = 'synthetic-folder'; installationAbsent = $true; appDataAbsent = $true; launchInputs = $true
    }
    @{
        'initial eligibility' = $context
        'package verification' = @{
            metadata = @{
                id = 234; repository = @{full_name = 'Ejupi-Labs/kareero-harness'; private = $false}
                head_repository = @{full_name = 'Ejupi-Labs/kareero-harness'; private = $false}
                event = 'workflow_dispatch'; path = '.github/workflows/hosted-desktop.yml'
                status = 'completed'; conclusion = 'success'; head_sha = $pins.workflowRevision; run_attempt = 1
            }
            jobs = @{total_count = 1; jobs = @(@{name = 'Reviewed Windows ARM64 package'; id = 345; conclusion = 'success'; status = 'completed'; run_id = 234; run_attempt = 1})}
            artifact = @{id = 456; workflow_run = @{id = 234}; name = "kareero-windows-arm64-$($pins.productRevision)-1"; expired = $false; size_in_bytes = 123; digest = "sha256:$($pins.outerSha256)"}
            artifactFound = $true; outerSha256 = $pins.outerSha256; zipSha256 = $pins.zipSha256
            members = @{archiveIntegrity = 'PASS'; sourceRevision = $pins.productRevision; productVersion = '1.0.0'
                carrierRevision = $pins.workflowRevision; archiveSha256 = $pins.zipSha256
                setupSha256 = '1' * 64; desktopSha256 = '2' * 64; manifestSha256 = '3' * 64; cliSha256 = '4' * 64}
        }
        'pre-Setup eligibility' = $context.Clone()
        'verified Setup' = @{installCalls = 1; statusCalls = 1; defaultInstallation = 'PASS'; installedRootVerified = $true
            sourceRevision = $pins.productRevision; carrierRevision = $pins.workflowRevision; archiveSha256 = $pins.zipSha256; productVersion = '1.0.0'
            setupSha256 = '1' * 64; desktopSha256 = '2' * 64; manifestSha256 = '3' * 64; cliSha256 = '4' * 64}
        'pre-launch eligibility' = $context.Clone()
        'launch and child binding' = @{launcherCount = 1; singleChild = $true; parent = $true; start = $true; user = $true
            session = $true; image = $true; nativeImage = $true; imageSha256 = '2' * 64; launcherExited = $true}
        'child rights' = @{elevated = $false; administratorEnabled = $false; integrity = 'medium'}
        foreground = @{owned = $true; visible = $true; nonMinimized = $true; uncloaked = $true; topLevel = $true
            onMonitor = $true; unowned = $true; expectedMain = $true; foreground = $true; coverageComplete = $true}
        'normal close' = @{requested = $true; normalExit = $true; released = $true; resourcesReleased = $true}
        cleanup = @{staging = 'removed'}
    }
}

function Invoke-SyntheticAttempt([scriptblock]$Change = {}, [string]$InterruptAt = '', $RunIdentity = $identity, $PackagePins = $pins, [switch]$StockObservation) {
    $measurements = New-Measurements
    & $Change $measurements
    $calls = [Collections.Generic.List[string]]::new()
    $records = [Collections.Generic.List[object]]::new()
    $probe = {
        param($stage, $privateContext, $deadline)
        $calls.Add($stage)
        if ($stage -ceq $InterruptAt) { throw [OperationCanceledException]::new($canary) }
        $fact = $measurements[$stage]
        if ($fact -eq 'throw') { throw $canary }
        if ($null -ne $fact) {
            $fact['private'] = $canary
            Write-Output $canary
            Write-Error $canary -ErrorAction Continue
            Write-Warning $canary
            Write-Verbose $canary -Verbose
            Write-Debug $canary -Debug
            Write-Information $canary -InformationAction Continue
            Write-Host $canary
            $fact
        }
    }
    $publish = {
        param($record)
        if ($InterruptAt -ceq "publish/$($record.kind)/$($record.stage)") {
            throw [OperationCanceledException]::new($canary)
        }
        $records.Add($record)
    }
    $output = @(Invoke-OrdinaryLaunchAttempt -Identity $RunIdentity -Pins $PackagePins -Probe $probe -Publish $publish -StockObservation:$StockObservation *>&1)
    Assert-Equal $output.Count 0 'all probe streams are private'
    Assert-Equal ((ConvertTo-Json -InputObject $records -Depth 20 -Compress) -match $canary) $false 'projected records'
    @{calls = $calls.ToArray(); records = $records.ToArray(); final = @($records | Where-Object kind -CEQ 'result' | Select-Object -Last 1)}
}

function Confirm-Case($Case, [string]$Outcome, [string]$Reason, [string]$Checkpoint, [int]$SetupCalls, [int]$LauncherCalls) {
    Assert-Equal $Case.final.Count 1 "$Reason final receipt count"
    $record = $Case.final[0]
    Assert-Equal $record.result $Outcome "$Reason outcome"
    Assert-Equal $record.reason $Reason "$Reason stop reason"
    Assert-Equal $record.lastCompleted $Checkpoint "$Reason last checkpoint"
    Assert-Equal $record.setupCount $SetupCalls "$Reason confirmed Setup count"
    Assert-Equal $record.launcherCount $LauncherCalls "$Reason launcher count"
    Assert-Equal @($Case.calls | Where-Object { $_ -ceq $setup }).Count $SetupCalls "$Reason Setup stage calls"
    Assert-Equal @($Case.calls | Where-Object { $_ -ceq $launch }).Count $LauncherCalls "$Reason launch stage calls"
    Assert-Equal ($record.nextPrerequisite -eq 'none') ($Outcome -eq 'PASS') "$Reason next prerequisite"
    if ($SetupCalls) {
        Assert-Equal $record.setupStatusCount 1 "$Reason status readback"
        Assert-Equal $record.installedRoot 'runner disposal pending' "$Reason verified installed root"
        Assert-Equal $record.staging 'removed' "$Reason recorded staging cleanup"
    }
    if (!$LauncherCalls) { Assert-Equal $record.installedProcess 'unobserved' "$Reason installed process" }
}

function Assert-OrdinaryRegression([string]$Name) {
    switch ($Name) {
        Action {
            $case = Invoke-SyntheticAttempt {
                $late = $args[0][$initial].Clone()
                $late.consoleConnected = $false
                $args[0][$launch] = @{launcherCount = 0; eligibility = $late}
            }
            Assert-Equal $case.final[0].reason 'console_binding_mismatch' 'action context refused after verified Setup'
            Assert-Equal $case.final[0].lastCompleted $preLaunch 'refusal at the final launch gate'
            Assert-Equal $case.final[0].result 'HOLD' 'measured action refusal with settled staging'
            Assert-Equal $case.final[0].setupCount 1 'late launch refusal preserves verified Setup'
            Assert-Equal $case.final[0].launcherCount 0 'late launch refusal prevents the stock invocation'
        }
        Window {
            foreach ($field in @('onMonitor','unowned','expectedMain')) {
                $case = Invoke-SyntheticAttempt {
                    $args[0][$foreground][$field] = if ($field -ne 'expectedMain') { $false }
                }
                Assert-Equal $case.final[0].reason 'foreground_unknown' "$field must positively corroborate the main window"
            }
        }
        Resources {
            . (Join-Path $PSScriptRoot '../application-delivery/installed-process-close.ps1')
            $target = @{calls = 0}
            $clock = [Diagnostics.Stopwatch]::StartNew()
            $observed = Confirm-OwnedWindowClose @{Id=4} ([IntPtr]3) { $true } -Observation @{
                remaining = { [Math]::Max(0, 100 - $clock.ElapsedMilliseconds) }
                request = { $target.calls++; $true }
                exit = { $true }
                release = { throw 'Synthetic window release query unavailable.' }
                resources = { $false }
            }
            Assert-Equal $target.calls 1 'resource uncertainty preserves one normal request'
            Assert-Equal $observed.normalExit $true 'resource uncertainty preserves normal exit'
            Assert-Equal $observed.resourcesReleased $false 'independent surviving resource evidence survives a failed window read'
        }
        Deadline {
            $entry = Join-Path ([IO.Path]::GetTempPath()) ([IO.Path]::GetRandomFileName() + '.ps1')
            $bounded = [hashtable]::Synchronized(@{})
            try {
                [IO.File]::WriteAllText($entry, @'
function Invoke-OrdinaryLiveStage($stage, $context, $deadline, $live) {
    $live.packageProgress = @{outerSha256 = 'f' * 64}
    Start-Sleep -Seconds 3
}
'@)
                $observed = Invoke-OrdinaryBoundedStage 'package verification' @{} (New-OrdinaryDeadline 1) $bounded $entry
                Assert-Equal ($observed.Contains('outerSha256')) $false 'untimed shared package fields are ineligible on expiry'
            } finally {
                if ($bounded.observer) { $bounded.observer.Dispose() }
                [IO.File]::Delete($entry)
            }
        }
        Foreground {
            $case = Invoke-SyntheticAttempt {$args[0][$foreground].foreground = $false}
            Assert-Equal $case.final[0].lastCompleted $cleanup 'accounted background teardown reaches cleanup'
            Assert-Equal $case.final[0].stages[$cleanup] 'CONFIRMED' 'cleanup completes after the foreground stop'
        }
    }
}

function Confirm-SetupInputReceipt([string]$Case) {
    function Read-OrdinaryStockAbsenceContinuity($Action) { $true }
    $initialFact = (New-Measurements)[$initial]
    $initialFact.localPath = [IO.Path]::GetTempPath()
    $report = (New-Measurements)[$package].members
    $unpacked = Join-Path $initialFact.localPath 'unpacked'
    $program = Join-Path $unpacked 'Kareero Setup.exe'
    $approvedBytes = 'synthetic Setup inputs'
    foreach ($key in @('setupSha256','manifestSha256','desktopSha256','cliSha256')) {
        $report[$key] = Get-SyntheticHash $approvedBytes
    }
    $parent = @{path = $unpacked; binding = @{Path = 'unpacked'; Identity = 'staged directory'}}
    $live = @{tree = @{entries = @{$unpacked = @{guard = $parent; binding = $parent.binding}}}
        programsDirectory = @{path = Join-Path $initialFact.localPath 'Programs'}
        installDirectories = [Collections.Generic.List[object]]::new()}
    foreach ($member in @('Kareero Setup.exe','release.json','payload/kareero.exe','payload/kareero-cli.exe')) {
        $live.tree.entries[(Join-Path $unpacked $member)] = @{binding = @{Path = $member; Identity = 'staged file'}}
    }
    $context = @{initial = $initialFact; members = $report; pins = $pins}
    $verb = if ($Case -like 'status_*') { 'status' } else { 'install' }
    $setupFacts = @{installCalls = 0; statusCalls = 0}
    $observations = @{invocations = 0; markerReads = 0}
    function Open-OrdinaryStageFile($Tree, $Path, $Deadline) {
        if ($Case -ceq 'staged_input_unknown') { throw [IO.IOException]::new() }
        $bytes = if ($Case -ceq 'staged_input_mismatch') { 'changed bytes' } else { $approvedBytes }
        [IO.MemoryStream]::new([Text.Encoding]::UTF8.GetBytes($bytes))
    }
    function Open-OrdinaryVerifiedImage($Path, $Directory, $Digest, $Deadline) {
        @{file = Open-OrdinaryStageFile $live.tree $Path $Deadline; path = $Path; binding = $null; installed = $true}
    }
    function Test-OrdinaryImagePath($Image) {
        if ($Case -ceq 'staged_identity_mismatch') { return $false }
        if ($Case -ceq 'status_input_mismatch' -and $Image['installed']) { return $false }
        if ($Case -ceq 'status_input_unknown' -and $Image['installed']) { throw [IO.IOException]::new() }
        $true
    }
    function Test-OrdinaryDirectoryPath($Directory) { $true }
    function Read-OrdinaryContext($Stage, $Deadline, [switch]$ContextOnly) { $initialFact.Clone() }
    function Read-OrdinaryInstallParents($Live, $Context, $Fact, $Deadline) { }
    function Open-OrdinaryBoundDirectory($Path, $Parent) { @{path = $Path} }
    function Read-OrdinaryBoundAbsent($Directory, $Leaf) {
        if ($Leaf -ceq '.kareero-installation') {
            $observations.markerReads++
            if ($Case -ceq 'staged_marker_present') { return $false }
            if ($Case -ceq 'staged_marker_unknown') { return }
        }
        $true
    }
    function Invoke-OrdinarySetupProgram($Info, $Operation) {
        $observations.invocations++
        $key = if ($Operation -ceq 'install') { 'installCalls' } else { 'statusCalls' }
        $setupFacts[$key] = 1
        if ($Operation -ceq 'status' -and $Case -ceq 'status_unknown') { throw [IO.IOException]::new() }
        $root = Join-Path $initialFact.localPath 'Programs/Kareero'
        @{
            state = 'ready'; revision = if ($Operation -ceq 'status' -and $Case -ceq 'status_mismatch') { 'd' * 40 } else { $pins.productRevision }
            desktop = Join-Path $root 'Kareero.exe'; cli = Join-Path $root 'kareero-cli.exe'
            applicationData = Join-Path $initialFact.localPath 'com.ejupilabs.kareero'
            version = $report.productVersion
        }
    }
    $limit = New-OrdinaryDeadline 10
    $journal = [hashtable]::Synchronized(@{deadline = $limit; closed = $false; snapshot = $null})
    if ($verb -eq 'status') { $null = Invoke-OrdinarySetupCall $program install $report $live $context $limit }
    try { $null = Invoke-OrdinarySetupCall $program $verb $report $live $context $limit } catch { }
    $result = (Invoke-SyntheticAttempt { $args[0][$setup] = $setupFacts.Clone() }).final[0]
    if ($Case -like 'staged_marker_*') { Assert-Equal $observations.markerReads 1 "$Case measured against the staged parent" }
    $unknown = $Case.EndsWith('_unknown')
    $reason = if ($Case -ceq 'staged_identity_mismatch') { 'staged_input_mismatch' }
              elseif ($Case -like 'status_input_*') { 'installed_' + $Case.Substring(7) }
              elseif ($Case -like 'status_*') { 'installed_status_' + $Case.Substring(7) } else { $Case }
    $statusCalls = [int]($verb -eq 'status' -and $Case -cnotlike 'status_input_*')
    Assert-Equal $result.reason $reason "$Case public reason"
    Assert-Equal $result.result $(if ($unknown) { 'INCOMPLETE' } else { 'HOLD' }) "$Case public verdict"
    Assert-Equal $result.lastCompleted $(if ($unknown) { $preSetup } else { $setup }) "$Case checkpoint"
    Assert-Equal $observations.invocations ([int]($verb -eq 'status') + $statusCalls) "$Case observed stock calls"
    Assert-Equal $result.setupInstallCount ([int]($verb -eq 'status')) "$Case install count"
    Assert-Equal $result.setupStatusCount $statusCalls "$Case status count"
    Assert-Equal $result.setupCount $(if ($verb -eq 'install') { 0 }) "$Case confirmed Setup count"
    Assert-Equal $result.launcherCount 0 "$Case launcher count"
    Assert-Equal $result.staging 'removed' "$Case staging disposition"
    Assert-Equal $result.installedRoot $(if ($verb -eq 'status') { 'runner disposal pending' } else { 'not installed' }) "$Case installed root disposition"
    Assert-Equal $result.package.Contains('launcherSha256') $false "$Case cannot publish an unconfirmed installed launcher digest"
    if (!$unknown) {
        Assert-Equal $result.refusalBasis 'package' "$Case refusal basis"
    }
}

function Confirm-LateSelectionReceipt([bool]$Readable) {
    $initialFact = (New-Measurements)[$initial]
    $initialFact.folderKey = 'held:local'
    $initialFact.threadId = 12
    $local = @{binding = @{Identity = 'held'; Path = 'local'}}
    $lifetime = @{calls = 0}
    $live = @{
        localDirectory = $local; installDirectories = @($local); launchThread = 12
        launcherImage = @{name = 'launcher'}; productImage = @{name = 'desktop'}
        cliImage = @{name = 'cli'}; installationMarker = @{name = 'marker'}; activeSelection = @{name = 'active.json'}
    }
    $context = @{initial = $initialFact}
    function Test-OrdinaryDirectoryPath($Directory) { $true }
    function Test-OrdinaryImagePath($Image) {
        if ($Image.name -ceq 'active.json') {
            if (!$Readable) { throw [IO.IOException]::new() }
            return $false
        }
        $true
    }
    function Read-OrdinaryBoundAbsent($Directory, $Leaf) { $true }
    $limit = New-OrdinaryDeadline 10
    $journal = [hashtable]::Synchronized(@{deadline = $limit; closed = $false; snapshot = $null})
    $observed = Invoke-OrdinaryLaunchCall $live $context $limit @{
        prepare = { New-OrdinaryProcessInfo 'synthetic.exe' 'synthetic' @() }
        context = { $initialFact.Clone() }
        roots = { param($fact, $deadline) Read-OrdinaryLaunchParents $live $fact $deadline }
        start = { $lifetime.calls++; @{synthetic = $true} }
    }
    Assert-Equal $lifetime.calls 0 'late active selection prevents the stock call with unchanged images'
    $result = (Invoke-SyntheticAttempt {
        foreach ($gate in @($initial, $preSetup, $preLaunch)) { $args[0][$gate].folderKey = $initialFact.folderKey }
        $args[0][$launch] = $observed
    }).final[0]
    Assert-Equal $result.reason $(if ($Readable) { 'launch_selector_mismatch' } else { 'launch_selector_unknown' }) 'active selection public reason'
    Assert-Equal $result.result $(if ($Readable) { 'HOLD' } else { 'INCOMPLETE' }) 'active selection public verdict'
    Assert-Equal $result.lastCompleted $(if ($Readable) { $preLaunch } else { $setup }) 'active selection checkpoint'
    Assert-Equal $result.setupCount 1 'late selection preserves confirmed Setup'
    Assert-Equal $result.launcherCount 0 'late selection preserves zero launcher calls'
    Assert-Equal $result.installedRoot 'runner disposal pending' 'late selection preserves installed root'
    Assert-Equal $result.staging 'removed' 'late selection preserves staging disposition'
    if ($Readable) { Assert-Equal $result.refusalBasis 'package' 'late selection refusal basis' }
}

function New-SyntheticSelection($Members, [int]$DesktopBytes, [int]$CliBytes) {
    [ordered]@{
        format = 1; launcherSha256 = $Members.setupSha256
        active = [ordered]@{
            format = 1; revision = $Members.sourceRevision; platform = 'windows-arm64'; productVersion = $Members.productVersion
            desktop = [ordered]@{bytes = $DesktopBytes; sha256 = $Members.desktopSha256}
            cli = [ordered]@{bytes = $CliBytes; sha256 = $Members.cliSha256}
        }
        previous = $null
    }
}

function Confirm-StockSelectionParser {
    $members = (New-Measurements)[$package].members
    $state = New-SyntheticSelection $members 72 73
    $json = ConvertTo-Json -InputObject $state -Compress -Depth 6
    $selection = Read-OrdinaryStockSelection ([Text.Encoding]::UTF8.GetBytes($json))
    Assert-Equal $selection.active.revision $pins.productRevision 'stock state selects the exact active revision'
    Assert-Equal $selection.active.desktop.bytes 72 'stock state reads the unsigned payload length'
    Assert-Equal $selection.active.cli.sha256 $members.cliSha256 'stock state binds the installed CLI'
    $state.Remove('previous')
    $withoutPrevious = ConvertTo-Json -InputObject $state -Compress -Depth 6
    Assert-Equal (Read-OrdinaryStockSelection ([Text.Encoding]::UTF8.GetBytes($withoutPrevious))).active.revision $pins.productRevision 'stock previous release may be absent'
    $previous = [ordered]@{} + $state.active
    $previous.revision = 'd' * 40
    $state.previous = $previous
    $withPrevious = ConvertTo-Json -InputObject $state -Compress -Depth 6
    Assert-Equal (Read-OrdinaryStockSelection ([Text.Encoding]::UTF8.GetBytes($withPrevious))).active.revision $pins.productRevision 'valid distinct previous release cannot select a different active one'
    $malformed = [ordered]@{
        'duplicate field' = $json.Insert(1, '"format":1,')
        'case different field' = $json.Replace('"launcherSha256"', '"LauncherSha256"')
        'unknown field' = $json.Insert(1, '"extra":null,')
        'quoted format' = $json.Replace('"format":1', '"format":"1"')
        'fractional format' = $json.Replace('"format":1', '"format":1.0')
        'exponent length' = $json.Replace('"bytes":72', '"bytes":72e0')
        'negative length' = $json.Replace('"bytes":72', '"bytes":-1')
        'invalid platform' = $json.Replace('windows-arm64', 'Windows-Arm64')
        'case different revision' = $json.Replace($pins.productRevision, $pins.productRevision.ToUpperInvariant())
        'same previous revision' = $withPrevious.Replace($previous.revision, $pins.productRevision)
        'unknown previous field' = $withPrevious.Replace('"previous":{','"previous":{"extra":0,')
        'oversized UTF-8 product version' = $json.Replace('1.0.0', 'é' * 24)
        'invalid escaped surrogate' = $json.Replace('1.0.0', ([string][char]92 + 'uD800'))
        'leading byte order mark' = [string][char]0xfeff + $json
        'trailing data' = $json + '{}'
        'JSON comment' = $json.Insert(1, '/* synthetic */')
    }
    foreach ($case in $malformed.GetEnumerator()) {
        $rejected = $false
        try { $null = Read-OrdinaryStockSelection ([Text.Encoding]::UTF8.GetBytes($case.Value)) }
        catch [IO.InvalidDataException] { $rejected = $true }
        Assert-Equal $rejected $true "stock state rejects $($case.Key)"
    }
}

function Confirm-HeldStockSelection([string]$Case) {
    function Read-OrdinaryStockAbsenceContinuity($Action) { $true }
    $sandbox = Join-Path ([IO.Path]::GetTempPath()) ([IO.Path]::GetRandomFileName())
    $stateWatch = @{calls = 0}
    $sample = (New-Measurements)[$initial]
    $sample.folderKey = 'held:local'
    $sample.threadId = 12
    $members = (New-Measurements)[$package].members
    $release = Join-Path $sandbox "releases/$($pins.productRevision)"
    [void][IO.Directory]::CreateDirectory($release)
    $statePath = Join-Path $sandbox 'active.json'
    $markerPath = Join-Path $sandbox '.kareero-installation'
    $launcherPath = Join-Path $sandbox 'Kareero.exe'
    $desktopPath = Join-Path $release 'kareero.exe'
    $cliPath = Join-Path $release 'kareero-cli.exe'
    $fileIdentities = @{}
    $live = @{
        localDirectory = @{binding = @{Identity = 'held'; Path = 'local'}}
        installDirectories = [Collections.Generic.List[object]]::new()
        installedDirectory = @{path = $sandbox}; launchThread = 12
    }
    $context = @{initial = $sample; members = $members; pins = $pins}
    function Open-OrdinaryBoundDirectory($Path, $Parent) {
        @{path = $Path; handle = [IO.MemoryStream]::new()}
    }
    function Open-OrdinaryBoundFile($Path, $Directory, $Deadline) {
        @{file = [IO.File]::Open($Path, 'Open', 'Read', [IO.FileShare]'Read, Delete')
            path = $Path; binding = @{Identity = $fileIdentities[$Path]}}
    }
    function Test-OrdinaryDirectoryPath($Directory) { $true }
    function Test-OrdinaryImagePath($Image) {
        if (![IO.File]::Exists($Image.path)) { throw [IO.IOException]::new() }
        $fileIdentities[$Image.path] -ceq $Image.binding.Identity
    }
    function Read-OrdinaryBoundAbsent($Directory, $Leaf) { $true }
    try {
        $members.setupSha256 = Get-SyntheticHash 'launcher'
        $members.desktopSha256 = Get-SyntheticHash 'desktop'
        $members.cliSha256 = Get-SyntheticHash 'cli'
        $state = New-SyntheticSelection $members 7 3
        [IO.File]::WriteAllText($launcherPath, 'launcher')
        [IO.File]::WriteAllText($desktopPath, 'desktop')
        [IO.File]::WriteAllText($cliPath, 'cli')
        [IO.File]::WriteAllText($markerPath, "Kareero Windows installation v1`n")
        foreach ($path in @($statePath,$markerPath,$launcherPath,$desktopPath,$cliPath)) {
            $fileIdentities[$path] = [Guid]::NewGuid().ToString()
        }
        switch ($Case) {
            'wrong active revision' { $state.active.revision = 'd' * 40 }
            'wrong active version' { $state.active.productVersion = '1.0.1' }
            'wrong active length' { $state.active.desktop.bytes = 8 }
            'wrong launcher digest' { $state.launcherSha256 = 'f' * 64 }
            'wrong CLI digest' { $state.active.cli.sha256 = 'f' * 64 }
            'wrong marker' { [IO.File]::WriteAllText($markerPath, 'synthetic replacement') }
            'missing marker' { [IO.File]::Delete($markerPath) }
            'changed launch image' { [IO.File]::WriteAllText($launcherPath, 'synthetic replacement') }
            'missing launch image' { [IO.File]::Delete($launcherPath) }
        }
        if ($Case -cne 'missing selector') {
            [IO.File]::WriteAllText($statePath, (ConvertTo-Json -InputObject $state -Compress -Depth 6))
        }
        $limit = New-OrdinaryDeadline 10
        $selectionGate = Open-OrdinaryLaunchInputs $live $context $limit
        if ($Case -cin @('valid','replaced selector')) {
            Assert-Equal $selectionGate.launchInputs $true "$Case begins with the pinned stock selection and images"
            $journal = [hashtable]::Synchronized(@{deadline = $limit; closed = $false; snapshot = $null})
            $action = Invoke-OrdinaryLaunchCall $live $context $limit @{
                prepare = {
                    if ($Case -ceq 'replaced selector') {
                        [IO.File]::Move($statePath, (Join-Path $sandbox 'earlier-selection.json'))
                        $state.active.revision = 'd' * 40
                        [IO.File]::WriteAllText($statePath, (ConvertTo-Json -InputObject $state -Compress -Depth 6))
                        $fileIdentities[$statePath] = 'replacement selector identity'
                    }
                    New-OrdinaryProcessInfo 'synthetic.exe' 'synthetic' @()
                }
                context = { $sample.Clone() }
                roots = { param($fact, $deadline) Read-OrdinaryLaunchParents $live $fact $deadline }
                start = {
                    foreach ($key in @('launcherImage','productImage','cliImage','installationMarker','activeSelection')) {
                        Assert-Equal $live[$key].file.CanRead $true "$key held through the launcher call"
                    }
                    $stateWatch.calls++
                    @{synthetic = $true; HasExited = $false}
                }
            }
            if ($Case -ceq 'valid') {
                Assert-Equal $stateWatch.calls 1 'approved stock selection permits one launch'
                Assert-Equal $action.launcherCount 1 'approved launcher invocation is recorded'
                & { Set-StrictMode -Off; $null = Clear-OrdinaryStaging $live $limit }
                Assert-Equal $live.activeSelection.file.CanRead $true 'unexited launcher keeps its active selection held'
                Assert-Equal $live.installationMarker.file.CanRead $true 'unexited launcher keeps its installed marker held'
                $live.launcher.HasExited = $true
                return
            }
            Assert-Equal $stateWatch.calls 0 'substituted selector blocks the actual launch decision'
            Assert-Equal (Read-OrdinaryStockSelection ([IO.File]::ReadAllBytes($statePath))).active.revision ('d' * 40) 'replacement really selects a different revision'
            foreach ($key in @('launcherImage','productImage','cliImage')) {
                Assert-Equal (Test-OrdinaryImagePath $live[$key]) $true "selector substitution leaves $key unchanged"
            }
        }
        $reason = switch ($Case) {
            'missing selector' { 'launch_selector_unknown' }
            'missing marker' { 'launch_marker_unknown' }
            'wrong marker' { 'launch_marker_mismatch' }
            'changed launch image' { 'launch_inputs_mismatch' }
            'missing launch image' { 'launch_inputs_unknown' }
            default { 'launch_selector_mismatch' }
        }
        $result = (Invoke-SyntheticAttempt {
            foreach ($gate in @($initial, $preSetup, $preLaunch)) { $args[0][$gate].folderKey = $sample.folderKey }
            if ($Case -ceq 'replaced selector') { $args[0][$launch] = $action }
            else {
                foreach ($key in $selectionGate.Keys) { $args[0][$preLaunch][$key] = $selectionGate[$key] }
            }
        }).final[0]
        $unknown = $reason.EndsWith('_unknown')
        Assert-Equal $result.reason $reason "$Case public launch-input reason"
        Assert-Equal $result.result $(if ($unknown) { 'INCOMPLETE' } else { 'HOLD' }) "$Case public launch-input outcome"
        Assert-Equal $result.lastCompleted $(if ($unknown) { $setup } else { $preLaunch }) "$Case public launch checkpoint"
        Assert-Equal $result.setupCount 1 "$Case preserves confirmed Setup"
        Assert-Equal $result.setupInstallCount 1 "$Case preserves confirmed install"
        Assert-Equal $result.setupStatusCount 1 "$Case preserves confirmed status"
        Assert-Equal $result.launcherCount 0 "$Case prevents launch"
        Assert-Equal $result.installedProcess 'unobserved' "$Case has no installed process evidence"
        Assert-Equal $result.staging 'removed' "$Case has settled staging"
    } finally {
        & { Set-StrictMode -Off; $null = Clear-OrdinaryStaging $live (New-OrdinaryDeadline 1) }
        [IO.Directory]::Delete($sandbox, $true)
    }
}

function Confirm-ChangedDownloadReceipt([string]$Case) {
    $facts = (New-Measurements)[$package]
    $received = & (Join-Path $PSScriptRoot 'receive-windows-package.ps1') -OrdinaryLaunch @{
        pins = $pins; staging = [IO.Path]::GetTempPath(); checkpoint = {}
        decision = { param($row, $fixed, $boundary) Get-OrdinaryPackageDecision $row $fixed $boundary }
        query = {
            param($endpoint, $destination)
            if ($destination) { return $true }
            if ($endpoint -cmatch '/artifacts/[0-9]+\z') { return $facts.artifact }
            if ($endpoint -cmatch '/jobs\?') { return $facts.jobs }
            $facts.metadata
        }
        files = @{
            deadline = New-OrdinaryDeadline 5
            openFile = {
                if ($Case -ceq 'outer identity') { throw [IO.InvalidDataException]::new() }
                if ($Case -ceq 'outer unavailable') { throw [IO.FileNotFoundException]::new() }
                [IO.MemoryStream]::new()
            }
        }
    }
    $result = (Invoke-SyntheticAttempt { $args[0][$package] = $received }).final[0]
    $reason = switch ($Case) {
        'outer identity' { 'outer_identity_mismatch' }
        'outer unavailable' { 'outer_digest_unknown' }
        default { 'outer_digest_mismatch' }
    }
    $unknown = $Case -ceq 'outer unavailable'
    Assert-Equal $result.reason $reason "$Case public package reason"
    Assert-Equal $result.lastCompleted $(if ($unknown) { $initial } else { $package }) "$Case checkpoint"
    Assert-Equal $result.result $(if ($unknown) { 'INCOMPLETE' } else { 'HOLD' }) "$Case verdict"
    if (!$unknown) { Assert-Equal $result.refusalBasis 'package' "$Case refusal basis" }
    Assert-Equal $result.setupCount 0 'changed download cannot start Setup'
    Assert-Equal $result.launcherCount 0 'changed download cannot launch'
}

function Confirm-SetupReceiptParser {
    $json = '{"state":"ready","revision":"synthetic-revision","version":"1.0.0","previousRevision":null,' +
        '"desktop":"synthetic-desktop","cli":"synthetic-cli","applicationData":"synthetic-data",' +
        '"runtime":"Microsoft Edge WebView2","browserPairing":"unavailable_on_windows"}'
    Assert-Equal (Read-OrdinarySetupReceipt $json).state 'ready' 'stock Setup receipt has an exact ready field'
    foreach ($candidate in @($json.Insert(1, '"revision":"conflicting-revision",'),
        $json.Replace('"revision":"synthetic-revision",',''), $json.Replace('"1.0.0"','1'))) {
        $rejected = $false
        try { $null = Read-OrdinarySetupReceipt $candidate }
        catch { $rejected = $true }
        Assert-Equal $rejected $true 'conflicting, missing or incorrectly typed Setup receipt is unavailable'
    }
}

function Confirm-ActionDeadlineRegression([string]$Case) {
    if ($Case -ceq 'native close') {
        $cutoff = [Diagnostics.Stopwatch]::GetTimestamp()
        $fact = Read-OrdinaryWithheldClose @{child = 4} $cutoff
        Assert-Equal $fact.requested $false 'an expired stock stage still records zero requests'
        Assert-Equal $fact.normalExit $null 'an expired stock stage cannot credit exit'
        Assert-Equal $fact.released $null 'an expired stock stage cannot credit window release'
        return
    }
    if ($Case -ceq 'close') {
        . (Join-Path $PSScriptRoot '../application-delivery/installed-process-close.ps1')
        $clock = @{remaining = 100; requests = 0}
        $fact = Confirm-OwnedWindowClose @{Id=4} ([IntPtr]3) { $clock.remaining = 0; $true } -Observation @{
            remaining = { $clock.remaining }; request = { $clock.requests++; $true }
        }
        Assert-Equal $clock.requests 0 'ownership read that exhausts the original deadline cannot request close'
        Assert-Equal $fact.requested $null 'close remains unconfirmed at the expired boundary'
        return
    }
    if (!('DelayedPackageRead' -as [type])) {
        Add-Type -TypeDefinition @'
using System.IO;
using System.Threading;
using System.Threading.Tasks;
public sealed class DelayedPackageRead : MemoryStream {
    public int Reads;
    public DelayedPackageRead() : base(new byte[] { 1 }) {}
    public override int Read(byte[] buffer, int offset, int count) {
        Reads++;
        Thread.Sleep(500);
        return base.Read(buffer, offset, count);
    }
    public override Task<int> ReadAsync(byte[] buffer, int offset, int count, CancellationToken token) {
        return Task.Run(() => Read(buffer, offset, count), token);
    }
}
'@
    }
    $inputStream = [DelayedPackageRead]::new()
    $output = [IO.MemoryStream]::new()
    try {
        $cutoff = [Diagnostics.Stopwatch]::GetTimestamp() + [long]([Diagnostics.Stopwatch]::Frequency / 4)
        $expired = $false
        try {
            if ($Case -ceq 'receiver copy') {
                Initialize-OrdinaryWindowsProbe
                $cutoff = [Diagnostics.Stopwatch]::GetTimestamp() + [long]([Diagnostics.Stopwatch]::Frequency / 4)
                [OrdinaryWindowsProbe]::CopyReceiverOutput($inputStream, $output, $cutoff).GetAwaiter().GetResult()
            } else { Copy-OrdinaryPackageBytes $inputStream $output $cutoff }
        }
        catch [TimeoutException] { $expired = $true }
        Assert-Equal $expired $true 'package read exceeds the original deadline'
        Assert-Equal $inputStream.Reads 1 'late read reached the input'
        Assert-Equal $output.Length 0 'late read cannot cause a staging write'
    } finally { $inputStream.Dispose(); $output.Dispose() }
}

function Confirm-ReceiptRecoveryRegression([string]$Case) {
    if ($Case -eq 'count types') {
        foreach ($invalid in @([byte]1, [uint32]1, [bool]$true, '1', [double]1, [decimal]1, [long]2, [int]-1, [long]::MaxValue)) {
            $journal = [hashtable]::Synchronized(@{deadline = New-OrdinaryDeadline 2; closed = $false; snapshot = $null})
            $original = @{installCalls = [int]1; statusCalls = $invalid; launcherCount = [long]0}
            Assert-Equal (Select-OrdinaryCount $invalid) $null "public count rejects $($invalid.GetType().Name) $invalid"
            Assert-Equal (Save-OrdinaryStageFact $journal $original) $true 'bounded journal saves the rest of the observations'
            $recovered = Read-OrdinaryStageFact $journal
            Assert-Equal $recovered.statusCalls $null 'an invalid count cannot become a valid integer after JSON recovery'
            Assert-Equal $recovered.installCalls 1 'journal preserves the valid Int32 one'
            Assert-Equal $recovered.launcherCount 0 'journal preserves the valid Int64 zero'
            Assert-Equal $original.statusCalls.GetType().Name $invalid.GetType().Name 'journal projection leaves the original observation untouched'
        }
        return
    }
    if ($Case -like 'journal*') {
        $entry = Join-Path ([IO.Path]::GetTempPath()) ([IO.Path]::GetRandomFileName() + '.ps1')
        $observer = [hashtable]::Synchronized(@{})
        try {
            [IO.File]::WriteAllText($entry, @'
function Invoke-OrdinaryLiveStage($stage, $context, $deadline, $live, $journal) {
    . $context.verifier
    $null = Save-OrdinaryStageFact $journal $context.earlier
    [Threading.Thread]::Sleep(1600)
    @{installCalls = 1; statusCalls = 1}
}
'@)
            $stage, $earlier, $count = if ($Case -eq 'journal launch') {
                $launch, @{launcherCount = 1; private = $canary}, 'launcherCount'
            } else {
                $setup, @{installCalls = 1; statusCalls = 0; private = $canary}, 'installCalls'
            }
            $inputs = @{verifier = $verifier; earlier = $earlier}
            $partial = Invoke-OrdinaryBoundedStage $stage $inputs (New-OrdinaryDeadline 1) $observer $entry
            Assert-Equal $partial[$count].GetType().Name 'Int64' 'recovered count is restored from JSON'
            $result = (Invoke-SyntheticAttempt { $args[0][$stage] = $partial }).final[0]
            Assert-Equal $result.setupInstallCount 1 'recovered confirmed install survives public projection'
            if ($stage -eq $setup) {
                Assert-Equal $result.setupStatusCount 0 'recovered confirmed zero status survives public projection'
                Assert-Equal $result.setupCount $null 'partial Setup remains unconfirmed'
                Assert-Equal $result.launcherCount 0 'interrupted Setup leaves launch uncalled'
            } else {
                Assert-Equal $result.setupCount 1 'interrupted launch preserves verified Setup'
                Assert-Equal $result.launcherCount 1 'interrupted launch keeps the observed call'
                Assert-Equal $result.installedProcess 'unknown' 'interrupted launch leaves the child unconfirmed'
            }
            Assert-Equal $result.result 'INCOMPLETE' 'interrupted action stays incomplete'
            $json = ConvertTo-Json -InputObject $result -Depth 8 -Compress
            $summary = Format-OrdinaryLaunchSummary $json
            Assert-Equal ($summary -match $canary) $false 'recovery summary excludes private evidence'
            Assert-Equal (ConvertFrom-Json -InputObject ($summary.Split([Environment]::NewLine)[2]) -AsHashtable) $result 'recovered summary parses'
        } finally {
            if ($observer['observer']) { $observer.observer.Dispose() }
            [IO.File]::Delete($entry)
        }
        return
    }
    $record = (Invoke-SyntheticAttempt {
        $args[0][$foreground].foreground = $false
        switch ($Case) {
            uncovered { $args[0][$foreground].coverageComplete = $false }
            close { $args[0][$close].released = $null; $args[0][$close].resourcesReleased = $null }
            resources { $args[0][$close].resourcesReleased = $null }
            cleanup { $args[0][$cleanup].staging = 'unknown' }
        }
    }).final[0]
    if ($Case -eq 'uncovered') {
        Assert-Equal $record.reason 'foreground_unknown' 'negative foreground sample has incomplete coverage'
        Assert-Equal $record.comparisons.foreground $null 'negative foreground without coverage stays unknown publicly'
        return
    }
    $finalReason = switch ($Case) {
        close { 'close_unconfirmed' }
        resources { 'launch_resources_unconfirmed' }
        cleanup { 'cleanup_unconfirmed' }
        settled { 'foreground_not_observed' }
    }
    Assert-Equal $record.reason $finalReason 'covered background reports the applicable reason'
    Assert-Equal $record.lastCompleted $(switch ($Case) { settled { $cleanup } cleanup { $close } default { $foreground } }) 'covered background reports the last completed checkpoint'
    Assert-Equal $record.comparisons.foreground $false 'covered background is conclusive'
    $next = switch ($Case) {
        close { 'normal close, exit and window release' }
        resources { 'complete launch-resource release evidence' }
        cleanup { 'accounted-for cleanup' }
        settled { 'native foreground window' }
    }
    Assert-Equal $record.nextPrerequisite $next "$Case is the actual remaining prerequisite"
    Assert-Equal $record.result $(if ($Case -eq 'settled') { 'HOLD' } else { 'INCOMPLETE' }) "$Case final verdict"
}

function Assert-RegressionCases($Cases, [scriptblock]$Exercise) {
    $failures = [Collections.Generic.List[string]]::new()
    foreach ($case in $Cases) {
        try { & $Exercise $case }
        catch { $failures.Add("${case}: $($_.Exception.Message)") }
    }
    if ($failures.Count) { throw ($failures -join [Environment]::NewLine) }
}

function Initialize-PortableOrdinaryBindingProbe {
    # This type is used only in the separate portable process for the process and window cases.
    $source = @'
using System;
using System.IO;
using System.Diagnostics;
public static class OrdinaryWindowsProbe {
    public static int Census, WindowReads, Requests, FailAt, CompetitorAt, WindowCompetitorAt, FailWindowAt;
    public static int CompeteOnWindowRead, FailProcessOnWindowRead, FailProcessOnHistoryRead;
    public static int ChangeAtCensus, HistoryReads, FinalOwnerReads, ProcessCountAtPost, ExitStatus;
    public static long Deadline;
    public static string Change, WindowState;
    public static bool Closed, StartedInBackground, StartChanged, FinalOwnerUnavailable, DelayRelease;
    public static int ReleaseReads, ExitCodeReads;
    public static string UnavailableRead;
    public sealed class Entry {
        public int Id, Parent;
        public string Name;
    }
    public sealed class WindowBinding {
        public IntPtr Handle = new IntPtr(3);
        public uint Thread = 7;
        public long ForegroundObservedAt = Stopwatch.GetTimestamp();
        public bool SearchComplete = true;
        public int Candidates = 1;
        public bool? Owned = true, Visible = true, NonMinimized = true, Uncloaked = true, TopLevel = true,
            OnMonitor = true, Unowned = true, ExpectedMain = true, Foreground = true;
    }
    public sealed class ConsoleBinding {
        public bool Connected = true, SameSession = true, Station = true, DefaultDesktop = true, Thread = true;
        public int ThreadId = 12;
    }
    public sealed class ForegroundWatch {
        public bool SameLifetime(IntPtr window) {
            if (Change == "owner unavailable after final history" && Census >= ChangeAtCensus) FinalOwnerUnavailable = true;
            if (Change == "lose child after final history" && Census >= ChangeAtCensus) StartChanged = true;
            return WindowState != "destroyed" && WindowState != "reused";
        }
        public bool CoversBackground(IntPtr window, int pid) {
            HistoryReads++;
            if (WindowReads == FailProcessOnHistoryRead) FailAt = Census + 1;
            if (Change == "lose child after final history" && Census >= ChangeAtCensus) StartChanged = true;
            if (Change == "owner unavailable after final history" && Census >= ChangeAtCensus) FinalOwnerUnavailable = true;
            return Change != "background history unavailable" && WindowState != "background after foreground" &&
                WindowState != "foreground after background" && WindowState != "destroyed" && WindowState != "reused";
        }
    }
    public static Entry[] Processes() {
        Census++;
        if (Census == ChangeAtCensus)
        {
            if (Change == "census unavailable") throw new IOException();
            if (Change != "lose child after final history" && Change != "expire in final owner read") WindowState = Change;
        }
        if (FailAt > 0 && Census >= FailAt) throw new IOException();
        var child = new Entry { Id = 4, Parent = 2, Name = "kareero.exe" };
        if (CompetitorAt > 0 && Census >= CompetitorAt)
            return new[] {child, new Entry { Id = 5, Parent = 2, Name = "synthetic.exe" }};
        return new[] {child};
    }
    public static Entry[] ChildCandidates(int launcher) => Processes();
    public static bool Alive(int process) => !Closed;
    public static long Started(int process) => process == 2 ? 10 : StartChanged ? 21 : 20;
    public static int ReadProcess(int id) => id;
    public static string Image(int process) => "synthetic-image";
    public static string Resolve(string path, bool owner) => path;
    public static bool NativeArm64(int process) => true;
    public static MemoryStream Token(int process) => new MemoryStream();
    public static string User(MemoryStream token) => "synthetic-user";
    public static int TokenSession(MemoryStream token) => 12;
    public static int Session(int id) => 12;
    public static bool Elevated(MemoryStream token) => false;
    public static string Integrity(MemoryStream token) => "medium";
    public static bool AdministratorEnabled(MemoryStream token) => false;
    public static ConsoleBinding ReadConsole(int pid, int session) => new ConsoleBinding();
    public static WindowBinding ReadWindow(int pid) {
        WindowReads++;
        if (WindowReads == CompeteOnWindowRead) CompetitorAt = Census + 1;
        if (WindowReads == FailProcessOnWindowRead) FailAt = Census + 1;
        if (FailWindowAt > 0 && WindowReads >= FailWindowAt) return new WindowBinding { SearchComplete = false };
        if (WindowCompetitorAt > 0 && WindowReads >= WindowCompetitorAt) return new WindowBinding { Candidates = 2 };
        return ReadExpectedWindow(new IntPtr(3), pid);
    }
    public static WindowBinding ReadExpectedWindow(IntPtr handle, int pid) {
        var result = new WindowBinding { Foreground = !StartedInBackground };
        if (WindowState == "destroyed") return new WindowBinding { Handle = IntPtr.Zero, Candidates = 0 };
        if (WindowState == "replaced") result.Handle = new IntPtr(8);
        if (WindowState == "reassigned") result.Owned = false;
        if (WindowState == "owner unavailable") result.Owned = null;
        if (WindowState == "thread changed") result.Thread = 8;
        if (WindowState == "shape changed") result.Visible = false;
        if (WindowState == "background after foreground") result.Foreground = false;
        if (WindowState == "foreground after background") result.Foreground = true;
        return result;
    }
    public static bool? ReadOwner(IntPtr window, uint thread, int pid) {
        if (ChangeAtCensus > 0 && Census >= ChangeAtCensus) FinalOwnerReads++;
        if (Census >= ChangeAtCensus && Change == "child identity changed in final owner read") StartChanged = true;
        if (Census >= ChangeAtCensus && Change == "expire in final owner read") {
            while (Stopwatch.GetTimestamp() < Deadline) System.Threading.Thread.Sleep(5);
        }
        if (FinalOwnerUnavailable || WindowState == "destroyed" || WindowState == "owner unavailable") return null;
        return WindowState != "reassigned" && WindowState != "thread changed" && WindowState != "replaced";
    }
    static bool PostMessage(IntPtr window, uint message, IntPtr wparam, IntPtr lparam) {
        Requests++;
        ProcessCountAtPost = Census;
        Closed = true;
        return true;
    }
    // NATIVE_BINDING_METHODS
    public static int ExitCode(int process) {
        ExitCodeReads++;
        if (UnavailableRead == "exit code") throw new IOException();
        if (UnavailableRead == "late exit code")
            while (Stopwatch.GetTimestamp() < Deadline) System.Threading.Thread.Sleep(5);
        return ExitStatus;
    }
    public static bool Released(IntPtr window, uint thread, int pid) {
        ReleaseReads++;
        if (UnavailableRead == "release") throw new IOException();
        if (DelayRelease) while (Stopwatch.GetTimestamp() < Deadline) System.Threading.Thread.Sleep(5);
        return Closed;
    }
}
'@
    $native = [IO.File]::ReadAllText($verifier)
    $childBinding = [regex]::Match($native, '(?s)public static bool BindsChild\(.*?(?=public sealed class WindowBinding)').Value
    $windowBinding = [regex]::Match($native, '(?s)public static bool MatchesWindow\(.*?(?=public static async Task CopyReceiverOutput)').Value
    Assert-Equal ($childBinding.Length -gt 0 -and $windowBinding.Length -gt 0) $true 'native binding and window matching methods are present'
    # Compile the actual binding decisions over portable process and window reads.
    Add-Type -TypeDefinition $source.Replace('// NATIVE_BINDING_METHODS',
        ($childBinding + $windowBinding).Replace('SafeProcessHandle process', 'int process'))
}

function Assert-LiveBindingRegressions {
    Initialize-PortableOrdinaryBindingProbe
    Assert-RegressionCases @('final census unavailable','competing child at rights','competing child at foreground',
        'competing window at foreground','final window census unavailable','process census lost during final history',
        'window census recovered for close','competing child at close',
        'competing window at close','competing window at dispatch','late competing child at dispatch',
        'late process census unavailable at dispatch','unique target close') {
        $case = $args[0]
        [OrdinaryWindowsProbe]::Census = [OrdinaryWindowsProbe]::WindowReads = [OrdinaryWindowsProbe]::Requests = 0
        [OrdinaryWindowsProbe]::FailAt = [OrdinaryWindowsProbe]::FailWindowAt = 0
        [OrdinaryWindowsProbe]::CompetitorAt = [OrdinaryWindowsProbe]::WindowCompetitorAt = 0
        [OrdinaryWindowsProbe]::CompeteOnWindowRead = [OrdinaryWindowsProbe]::FailProcessOnWindowRead = 0
        [OrdinaryWindowsProbe]::FailProcessOnHistoryRead = 0
        [OrdinaryWindowsProbe]::Closed = $false
        $live = @{
            child = 4; childId = 4; childStart = 20; launchThread = 12
            launcher = @{Id = 2}; foregroundWatch = [OrdinaryWindowsProbe+ForegroundWatch]::new()
            window = [OrdinaryWindowsProbe+WindowBinding]::new()
        }
        $measurements = New-Measurements
        $context = @{initial = $measurements[$initial]; members = $measurements[$package].members}
        switch ($case) {
            'final census unavailable' {
                function Invoke-OrdinaryLaunchCall { @{launcherCount = 1} }
                function Test-OrdinaryFileBinding($Expected, $Actual) { $true }
                $live.child = 0
                $live.childId = $null
                $live.productImage = @{binding = 'synthetic-image'}
                $live.launcher = @{
                    Id = 2; StandardInput = [IO.MemoryStream]::new()
                    StandardOutput = @{BaseStream = [IO.MemoryStream]::new()}
                    StandardError = @{BaseStream = [IO.MemoryStream]::new()}
                    SafeHandle = 2; HasExited = $true; ExitCode = 0; ExitTime = [datetime]::UtcNow
                }
                [OrdinaryWindowsProbe]::FailAt = 2
                try { $fact = Start-OrdinaryStockLauncher $live $context (New-OrdinaryDeadline 2) }
                finally {
                    foreach ($stream in @($live.launcher.StandardInput,$live.launcher.StandardOutput.BaseStream,$live.launcher.StandardError.BaseStream)) {
                        $stream.Dispose()
                    }
                }
                Assert-Equal ([OrdinaryWindowsProbe]::Census) 2 'failed census follows an affirmative preliminary census'
                Assert-Equal $fact.image $true 'unchanged image was already verified before final census'
                Assert-Equal $fact['singleChild'] $null 'an exception cannot preserve earlier single-child evidence'
                $receipt = (Invoke-SyntheticAttempt { $args[0][$launch] = $fact }).final[0]
                Assert-Equal $receipt.reason 'child_binding_unknown' 'failed last census blocks public child binding'
                Assert-Equal $receipt.launcherCount 1 'failed last census preserves the actual launch call'
            }
            'competing child at rights' {
                Assert-Equal (Get-OrdinaryBoundProcess $live) $true 'child was unique initially'
                [OrdinaryWindowsProbe]::CompetitorAt = 3
                $fact = Read-OrdinaryChildRights $live $context
                Assert-Equal $fact @{} 'new competing direct child invalidates rights'
                Assert-Equal ([OrdinaryWindowsProbe]::Census) 3 'rights discard a token read after the competing child arrives'
            }
            { $_ -like '* at foreground' -or $_ -cin @('final window census unavailable','process census lost during final history','window census recovered for close') } {
                Assert-Equal (Get-OrdinaryBoundProcess $live) $true 'child was unique initially'
                if ($case -eq 'competing child at foreground') { [OrdinaryWindowsProbe]::CompetitorAt = 4 }
                if ($case -eq 'competing window at foreground') { [OrdinaryWindowsProbe]::WindowCompetitorAt = 2 }
                if ($case -cin @('final window census unavailable','window census recovered for close')) { [OrdinaryWindowsProbe]::FailWindowAt = 2 }
                if ($case -eq 'process census lost during final history') { [OrdinaryWindowsProbe]::FailProcessOnHistoryRead = 2 }
                $fact = Read-OrdinaryForeground $live $context (New-OrdinaryDeadline 2)
                Assert-Equal $fact['foreground'] $null "$case makes foreground unknown"
                $attempt = Invoke-SyntheticAttempt { $args[0][$foreground] = $fact }
                $record = $attempt.records | Where-Object { $_.stage -ceq $foreground -and $_.state -ceq 'UNKNOWN' }
                foreach ($key in @('owned','visible','nonMinimized','uncloaked','topLevel','onMonitor','unowned','expectedMain','coverageComplete')) {
                    Assert-Equal $record.comparisons[$key] $null "$case cannot publish previous $key as final"
                }
                if ($case -ceq 'window census recovered for close') {
                    [OrdinaryWindowsProbe]::FailWindowAt = 0
                    $limit = New-OrdinaryDeadline 2
                    $journal = [hashtable]::Synchronized(@{deadline = $limit; closed = $false; snapshot = $null})
                    $closeFact = Read-OrdinaryWithheldClose $live $limit $journal
                    Assert-Equal ([OrdinaryWindowsProbe]::Requests) 0 'fresh point observations cannot authorize stock close'
                    Assert-Equal $closeFact.normalExit $null 'no held-child exit was observed'
                    Assert-Equal $closeFact.released $null 'no original window release was observed'
                    Assert-Equal $closeFact.resourcesReleased $null 'the stock observation supplies no resource lifetime coverage'
                }
            }
            default {
                Assert-Equal (Get-OrdinaryBoundProcess $live) $true 'child was unique initially'
                if ($case -eq 'competing child at close') { [OrdinaryWindowsProbe]::CompetitorAt = 2 }
                if ($case -eq 'competing window at close') { [OrdinaryWindowsProbe]::WindowCompetitorAt = 1 }
                if ($case -eq 'competing window at dispatch') { [OrdinaryWindowsProbe]::WindowCompetitorAt = 2 }
                if ($case -eq 'late competing child at dispatch') { [OrdinaryWindowsProbe]::CompeteOnWindowRead = 2 }
                if ($case -eq 'late process census unavailable at dispatch') { [OrdinaryWindowsProbe]::FailProcessOnWindowRead = 2 }
                $limit = [Diagnostics.Stopwatch]::GetTimestamp() + [long]([Diagnostics.Stopwatch]::Frequency / 10)
                $journal = [hashtable]::Synchronized(@{deadline = $limit; closed = $false; snapshot = $null})
                $fact = Read-OrdinaryWithheldClose $live $limit $journal
                Assert-Equal ([OrdinaryWindowsProbe]::Requests) 0 "$case withholds a stock action"
                Assert-Equal $fact.requested $false "$case records zero requests"
            }
        }
    }
}

function New-PortableOrdinaryWindowTarget {
    [OrdinaryWindowsProbe]::Census = [OrdinaryWindowsProbe]::WindowReads = [OrdinaryWindowsProbe]::Requests = 0
    [OrdinaryWindowsProbe]::CompetitorAt = [OrdinaryWindowsProbe]::CompeteOnWindowRead = 0
    [OrdinaryWindowsProbe]::HistoryReads = [OrdinaryWindowsProbe]::FinalOwnerReads = 0
    [OrdinaryWindowsProbe]::ProcessCountAtPost = [OrdinaryWindowsProbe]::ExitStatus = 0
    [OrdinaryWindowsProbe]::Change = [OrdinaryWindowsProbe]::WindowState = ''
    [OrdinaryWindowsProbe]::Closed = [OrdinaryWindowsProbe]::StartChanged = [OrdinaryWindowsProbe]::StartedInBackground = $false
    [OrdinaryWindowsProbe]::FinalOwnerUnavailable = [OrdinaryWindowsProbe]::DelayRelease = $false
    [OrdinaryWindowsProbe]::ReleaseReads = [OrdinaryWindowsProbe]::ExitCodeReads = 0
    [OrdinaryWindowsProbe]::UnavailableRead = ''
    @{
        child = 4; childId = 4; childStart = 20; launchThread = 12; launcher = @{Id = 2}
        foregroundWatch = [OrdinaryWindowsProbe+ForegroundWatch]::new()
        window = [OrdinaryWindowsProbe+WindowBinding]::new()
    }
}

function Assert-StockCloseWithheld {
    Initialize-PortableOrdinaryBindingProbe
    Assert-RegressionCases @('stable window','stale window','unavailable window','expired observation',
        'spontaneous normal exit','spontaneous nonzero exit','release read beyond deadline',
        'exit code unavailable','exit code beyond deadline','window release unavailable',
        'earlier child-rights refusal','detached observation','unbound child') {
        $case = $args[0]
        $live = New-PortableOrdinaryWindowTarget
        $deadline = [Diagnostics.Stopwatch]::GetTimestamp() + [long]([Diagnostics.Stopwatch]::Frequency / 3)
        $signalled = $case -cin @('spontaneous normal exit','spontaneous nonzero exit','release read beyond deadline',
            'exit code unavailable','exit code beyond deadline','window release unavailable','earlier child-rights refusal')
        $classified = $case -cin @('spontaneous normal exit','spontaneous nonzero exit',
            'window release unavailable','earlier child-rights refusal')
        $releaseObserved = $signalled -and $case -cnotin @('release read beyond deadline','window release unavailable')
        [OrdinaryWindowsProbe]::Closed = $signalled
        [OrdinaryWindowsProbe]::Deadline = $deadline
        [OrdinaryWindowsProbe]::UnavailableRead = switch ($case) {
            'exit code unavailable' { 'exit code' }
            'exit code beyond deadline' { 'late exit code' }
            'window release unavailable' { 'release' }
            default { '' }
        }
        if ($case -ceq 'spontaneous nonzero exit') { [OrdinaryWindowsProbe]::ExitStatus = 3 }
        if ($case -ceq 'stale window') { [OrdinaryWindowsProbe]::WindowState = 'reused' }
        if ($case -ceq 'unavailable window') { $live.window = $null }
        if ($case -ceq 'expired observation') { $deadline = [Diagnostics.Stopwatch]::GetTimestamp() }
        if ($case -ceq 'detached observation') { $live.detachedObserver = $true }
        if ($case -ceq 'release read beyond deadline') {
            [OrdinaryWindowsProbe]::DelayRelease = $true
            [OrdinaryWindowsProbe]::Deadline = $deadline
        }
        $journal = [hashtable]::Synchronized(@{deadline = $deadline; closed = $false; snapshot = $null})
        $fact = if ($live['detachedObserver']) {
            Invoke-OrdinaryBoundedStage $close @{} $deadline $live $verifier
        } else {
            Read-OrdinaryWithheldClose $live $deadline $journal
        }
        $saved = Read-OrdinaryStageFact $journal
        $receipt = (Invoke-SyntheticAttempt -StockObservation -Change {
            $args[0][$close] = $fact
            if ($case -ceq 'unbound child') { $args[0][$launch].singleChild = $false }
            if ($case -ceq 'earlier child-rights refusal') { $args[0][$rights].elevated = $true }
        }).final[0]
        Assert-Equal ([OrdinaryWindowsProbe]::Requests) 0 "$case dispatches no stock action"
        Assert-Equal $receipt.normalCloseRequestCount 0 "$case publishes zero requests"
        Assert-Equal $receipt['normalCloseWithheld'] $(if ($case -cne 'unbound child') { $true }) "$case distinguishes withheld from unstarted closure"
        Assert-Equal $receipt['normalCloseObservationLimitMs'] $(if ($case -cne 'unbound child') { 20000 }) "$case keeps the original close budget"
        Assert-Equal $receipt.result 'INCOMPLETE' "$case cannot complete normal close"
        Assert-Equal $receipt.comparisons['requested'] $(if ($case -cne 'unbound child') { $false }) "$case records no positive request"
        Assert-Equal $receipt.comparisons['processExited'] $(if ($signalled) { $true }) "$case retains a signalled held process"
        Assert-Equal $receipt.comparisons['normalExit'] $(if ($classified) { $case -cne 'spontaneous nonzero exit' }) "$case separately records exit status"
        Assert-Equal $receipt.comparisons['released'] $(if ($releaseObserved) { $true }) "$case separately records observed original window release"
        Assert-Equal $receipt.comparisons['resourcesReleased'] $null "$case has no complete resource evidence"
        if ($case -cne 'unbound child') {
            Assert-Equal $receipt.nextPrerequisite 'action-bound normal close' 'unsupported stock close names the unproved action binding'
        }
        if ($case -ceq 'earlier child-rights refusal') {
            Assert-Equal $receipt.stopReason 'child_rights_disqualified' 'passive observations retain the earlier stopping decision'
        }
        if ($case -ceq 'release read beyond deadline') {
            Assert-Equal ([OrdinaryWindowsProbe]::ReleaseReads) 1 'late release cannot extend the original deadline'
        }
        if ($signalled) {
            Assert-Equal $receipt.installedProcess 'exited' "$case publishes signalled process exit independently"
            Assert-Equal $saved.processExited $true "$case journals observed exit before the cutoff"
            Assert-Equal $saved.normalExit $(if ($classified) { $case -cne 'spontaneous nonzero exit' }) "$case journals only in-time exit status"
            Assert-Equal $saved.released $(if ($releaseObserved) { $true }) "$case journals only in-time window release"
        }
    }
}

function Assert-FinalForegroundEvidence {
    Initialize-PortableOrdinaryBindingProbe
    Assert-RegressionCases @('destroyed','reused','replaced','reassigned','thread changed','shape changed','owner unavailable',
        'owner unavailable after final history','background after foreground','census unavailable','lose child after final history',
        'steady foreground','steady background','foreground after background','background history unavailable') {
        $case = $args[0]
        $live = New-PortableOrdinaryWindowTarget
        $context = @{initial = (New-Measurements)[$initial]}
        $background = $case -cin @('steady background','foreground after background')
        [OrdinaryWindowsProbe]::StartedInBackground = $background -or $case -ceq 'background history unavailable'
        [OrdinaryWindowsProbe]::ChangeAtCensus = if ($background) { 2 } else { 4 }
        [OrdinaryWindowsProbe]::Change = $case
        $deadline = New-OrdinaryDeadline 2
        if ($background) {
            $window = [OrdinaryWindowsProbe]::ReadWindow($live.childId)
            $fact = Read-OrdinaryWindowForeground $live $context $window $deadline
        } else {
            try { $fact = Invoke-OrdinaryBoundedStage $foreground $context $deadline $live $verifier }
            finally { if ($live['observer']) { $live.observer.Dispose() } }
        }
        Assert-Equal ([OrdinaryWindowsProbe]::Census) ([OrdinaryWindowsProbe]::ChangeAtCensus) "$case keeps the final child census"
        Assert-Equal ([OrdinaryWindowsProbe]::Requests) 0 "$case is read-only"
        $expectedForeground = switch ($case) {
            { $_ -cin @('steady foreground','foreground after background') } { $true }
        }
        $attempt = Invoke-SyntheticAttempt -StockObservation -Change { $args[0][$foreground] = $fact }
        $record = $attempt.records | Where-Object { $_.stage -ceq $foreground -and $_.state -cne 'STARTED' }
        $result = $attempt.final[0]
        Assert-Equal $record.comparisons['foreground'] $expectedForeground "$case projects only confirmed foreground evidence"
        Assert-Equal $result.comparisons['foreground'] $expectedForeground "$case preserves the foreground disposition in the result"
        $reason = if ($expectedForeground) { 'close_unconfirmed' } else { 'foreground_unknown' }
        Assert-Equal $result.reason $reason "$case final reason"
        Assert-Equal $result.lastCompleted $(if ($expectedForeground) { $foreground } else { $rights }) "$case completed checkpoint"
        $point = switch ($case) {
            { $_ -cin @('steady foreground','foreground after background') } { $true }
            { $_ -cin @('steady background','background after foreground','background history unavailable') } { $false }
        }
        Assert-Equal $record.comparisons.coverageComplete $false "$case cannot establish full interval coverage"
        $publishedPoint = $result['foregroundPoint']
        Assert-Equal $(if ($publishedPoint) { $publishedPoint.foreground }) $point "$case publishes separately measured point"
        if ($null -ne $point) {
            Assert-Equal ($result['foregroundPoint']['millisecondsBeforeLaunchDeadline'] -ge 0) $true "$case preserves bounded sample time"
            Assert-Equal $record.comparisons['owned'] $true "$case preserves freshly measured ownership"
        } else {
            Assert-Equal $result['foregroundPoint'] $null "$case does not credit an unbound point"
        }
    }
}

function Assert-RetainedStockForegroundPoint {
    $entry = Join-Path ([IO.Path]::GetTempPath()) ([IO.Path]::GetRandomFileName() + '.ps1')
    try {
        [IO.File]::WriteAllText($entry, @'
function Invoke-OrdinaryLiveStage($stage, $context, $deadline, $live, $journal) {
    . $context.verifier
    $null = Save-OrdinaryStageFact $journal $context.point
    if ($context.timeout) { Start-Sleep -Milliseconds 1400 }
    Write-Warning 'No complete observation result returned.'
}
'@)
        $cases = @(
            @{name = 'positive'; point = $true; remaining = 217; valid = $true; timeout = $true}
            @{name = 'background'; point = $false; remaining = 91; valid = $true}
            @{name = 'exact upper bound'; point = $true; remaining = 25000; valid = $true}
            @{name = 'past cutoff'; point = $true; remaining = -1; valid = $false}
            @{name = 'over budget'; point = $true; remaining = 25001; valid = $false}
            @{name = 'numeric string'; point = $true; remaining = '217'; valid = $false}
            @{name = 'fractional value'; point = $true; remaining = 217.25; valid = $false}
            @{name = 'non-Boolean point'; point = 'true'; remaining = 217; valid = $false}
        )
        Assert-RegressionCases $cases {
            $case = $args[0]
            $point = (New-Measurements)[$foreground]
            $point.foregroundPoint = $case.point
            $point.foregroundPointRemainingMs = $case.remaining
            $point.foreground = $null
            $point.coverageComplete = $false
            $live = [hashtable]::Synchronized(@{})
            $context = @{verifier = $verifier; point = $point; timeout = $case['timeout']}
            try {
                $saved = Invoke-OrdinaryBoundedStage $foreground $context (New-OrdinaryDeadline 1) $live $entry
                Assert-Equal $saved.foregroundPointRemainingMs $case.remaining 'timely checkpoint is recovered from the journal'
                if ($case.valid) {
                    Assert-Equal ($saved.foregroundPointRemainingMs -is [long]) $true 'journal JSON restores in-time integers as Int64'
                }
            } finally {
                if ($live['observer']) { $live.observer.Dispose() }
            }
            $result = (Invoke-SyntheticAttempt -StockObservation -Change {
                $args[0][$foreground] = $saved
                $args[0][$close] = @{}
            }).final[0]
            $published = $result['foregroundPoint']
            Assert-Equal $(if ($published) { $published.foreground }) $(if ($case.valid) { $case.point }) 'report keeps only valid exact points'
            Assert-Equal $(if ($published) { $published.millisecondsBeforeLaunchDeadline }) $(if ($case.valid) { $case.remaining }) 'report preserves original sample time'
            Assert-Equal $result.comparisons.foreground $(if ($case.valid -and $case.point) { $true }) 'a background point or missing proof holds foreground continuously unknown'
            Assert-Equal $result.comparisons.coverageComplete $false 'journal recovery establishes no continuous coverage'
            Assert-Equal $result.normalCloseRequestCount 0 'a retained point cannot authorize stock close'
            Assert-Equal $result.result 'INCOMPLETE' 'passive observation cannot qualify normal close'
        }
    } finally { [IO.File]::Delete($entry) }
}

function Read-SyntheticActionContext($Sample, $Observation, $Observed, $Journal) {
    if ($Observed.context -eq 2) {
        $Observed.beforeReadback = ConvertFrom-Json -InputObject $Journal.snapshot.Item2 -AsHashtable
    }
    if ($Sample -ceq 'unavailable') { return }
    if ($Sample -ceq 'unreadable') { throw [IO.IOException]::new() }
    $current = $Observation.Clone()
    foreach ($key in @('installationAbsent','appDataAbsent','launchInputs')) { [void]$current.Remove($key) }
    if ($Sample -ceq 'late sample') { [Threading.Thread]::Sleep(1150) }
    if ($Sample -is [hashtable]) {
        foreach ($key in $Sample.Keys) { $current[$key] = $Sample[$key] }
    }
    $current
}

function Confirm-ActionContextEvidence($Attempt, $Pair, $Observed, [bool]$IsSetup) {
    $gate = if ($IsSetup) { $preSetup } else { $preLaunch }
    $previous = if ($IsSetup) { $package } else { $setup }
    $receipt = $Attempt.final[0]
    $record = $Attempt.records | Where-Object { $_.stage -ceq $gate -and $_.reason -ceq $Pair.reason }
    Assert-Equal $Observed.context $Pair.reads 'both in-budget samples are attempted'
    Assert-Equal $Observed.continuity $Pair.continuity 'only a reached stock continuity observation is made'
    if ($IsSetup) { Assert-Equal $Observed.marker $Pair.continuity 'only a reached staged marker is read' }
    if ($Pair.continuity -eq 0 -and $Pair.reads -eq 2) {
        $countKey = if ($IsSetup) { 'installCalls' } else { 'launcherCount' }
        Assert-Equal $Observed.beforeReadback[$countKey] 0 'the failed context is journaled before later sampling can block'
        if ($Pair['key']) {
            Assert-Equal $Observed.beforeReadback.eligibility[$Pair.key] $Pair.value 'the earlier journal keeps the original measured comparison'
        }
    }
    Assert-Equal $receipt.reason $Pair.reason 'final reason comes from the actual failed execution context'
    Assert-Equal $receipt.nextPrerequisite $Pair.next 'next prerequisite concerns the failed execution context'
    Assert-Equal $receipt.result $Pair.outcome 'actual mismatch and unreadable context have distinct dispositions'
    Assert-Equal $receipt.lastCompleted $(if ($Pair.outcome -ceq 'HOLD') { $gate } else { $previous }) 'completed checkpoint follows the context disposition'
    Assert-Equal $receipt.installedProcess 'unobserved' 'failed action context leaves the process unobserved'
    Assert-Equal $receipt.staging 'removed' 'failed action context preserves staging cleanup'
    Assert-Equal $record.state $(if ($Pair.outcome -ceq 'HOLD') { 'REFUSED' } else { 'UNKNOWN' }) 'blocked gate records the measured disposition'
    if ($Pair['key']) { Assert-Equal $record.comparisons[$Pair.key] $Pair.value 'the measured comparison survives projection' }
}

function Confirm-SetupActionContinuity([string]$Case, $ContextPair) {
    Set-StrictMode -Off
    $measurements = New-Measurements
    $initialFact = $measurements[$initial]
    $localPath = [IO.Path]::GetTempPath().TrimEnd([IO.Path]::DirectorySeparatorChar)
    $syntheticProfile = if ($Case -ceq 'absent Programs') { Join-Path $localPath ([IO.Path]::GetRandomFileName()) }
    if ($syntheticProfile) { $localPath = $syntheticProfile }
    $initialFact.localPath = $localPath
    $initialFact.folderKey = 'held:local'
    $programsPath = Join-Path $localPath 'Programs'
    $unpacked = Join-Path $localPath 'unpacked'
    $setupProgram = Join-Path $unpacked 'Kareero Setup.exe'
    $programsBinding = @{Identity = 'created'; Path = 'programs'}
    $approvedBytes = 'synthetic Setup inputs'
    foreach ($key in @('setupSha256','manifestSha256','desktopSha256','cliSha256')) {
        $measurements[$package].members[$key] = Get-SyntheticHash $approvedBytes
    }
    $context = @{initial = $initialFact; members = $measurements[$package].members
        preSetup = @{programsAbsent = $true}}
    if ($Case -cnotin @('absent Programs','late Programs','unreadable Programs')) {
        $context.preSetup = @{programsAbsent = $false; programsBinding = $programsBinding}
    }
    if ($Case -ceq 'conflicting Programs') {
        $context.preSetup = @{programsAbsent = $false; programsBinding = @{Identity = 'previous'; Path = 'programs'}}
    }
    $stageGuard = [IO.MemoryStream]::new()
    $stageBinding = @{Path = 'unpacked'; Identity = 'staged directory'}
    $live = @{tree = @{entries = @{$unpacked = @{guard = $stageGuard; binding = $stageBinding}}}}
    foreach ($member in @('Kareero Setup.exe','release.json','payload/kareero.exe','payload/kareero-cli.exe')) {
        $live.tree.entries[(Join-Path $unpacked $member)] = @{binding = @{Path = $member; Identity = 'staged file'}}
    }
    $setupFacts = @{installCalls = 0; statusCalls = 0}
    $opened = [Collections.Generic.List[IO.Stream]]::new()
    $observed = @{intent = $false; install = 0; status = 0; marker = 0; programs = 0; context = 0; continuity = 0}
    $deadline = New-OrdinaryDeadline $(if ($Case -ceq 'expired intent') { 1 } else { 30 })
    $journal = [hashtable]::Synchronized(@{deadline = $deadline; closed = $false; snapshot = $null})
    $saveFact = ${function:Save-OrdinaryStageFact}
    $sample = $initialFact.Clone()
    function Save-OrdinaryStageFact($Journal, $Fact) {
        if ($null -eq $Fact.installCalls -and !$observed.intent) {
            $observed.intent = $true
            if ($Case -ceq 'expired intent') { [Threading.Thread]::Sleep(1200) }
        }
        & $saveFact $Journal $Fact
    }
    function Open-OrdinaryStageFile($Tree, $Path, $Deadline) {
        $file = [IO.MemoryStream]::new([Text.Encoding]::UTF8.GetBytes($approvedBytes))
        $opened.Add($file)
        $file
    }
    function Open-OrdinaryVerifiedImage($Path, $Directory, $Digest, $Deadline) {
        @{file = Open-OrdinaryStageFile $live.tree $Path $Deadline; path = $Path}
    }
    function Test-OrdinaryImagePath($Image) { $Image.file.CanRead }
    function Open-OrdinaryDirectoryChain($Path, $Deadline) {
        $local = @{path = $Path; binding = @{Identity = 'held'; Path = 'local'}; handle = [IO.MemoryStream]::new()}
        $directories = [Collections.Generic.List[object]]::new()
        $directories.Add($local)
        @{leaf = $local; directories = $directories}
    }
    function Test-OrdinaryDirectoryPath($Directory) {
        if ($Directory.path -ceq $unpacked -and $Case -ceq 'unreadable marker parent') { throw [IO.IOException]::new() }
        $true
    }
    function Open-OrdinaryBoundDirectory($Path, $Parent) {
        if ($syntheticProfile -and ![IO.Directory]::Exists($Path)) { return }
        if ($Path -ceq $programsPath) {
            if ($Case -ceq 'unreadable Programs') { throw [IO.IOException]::new() }
            if (!$observed.install -and $context.preSetup.programsAbsent -and
                !($Case -ceq 'late Programs' -and $observed.intent)) { return }
            $observed.programs++
            return @{path = $Path; binding = $programsBinding; handle = [IO.MemoryStream]::new()}
        }
        if (!(Test-OrdinaryFileBinding $programsBinding $Parent.binding)) { throw [IO.IOException]::new() }
        @{path = $Path; handle = [IO.MemoryStream]::new()}
    }
    function Read-OrdinaryBoundAbsent($Directory, $Leaf) {
        if ($Leaf -ceq 'Programs') {
            if ($syntheticProfile) { return ![IO.Directory]::Exists($programsPath) }
            if ($Case -ceq 'unreadable Programs' -and $observed.intent) { return }
            if ($Case -ceq 'late Programs' -and $observed.intent) { return $false }
        }
        if ($Leaf -ceq '.kareero-installation') {
            $observed.marker++
            Assert-Equal ($Directory.handle -eq $stageGuard) $true 'marker is read relative to the retained stage directory'
            Assert-Equal $Directory.binding $stageBinding 'marker read uses the extracted Setup parent identity'
            Assert-Equal @($opened | Where-Object CanRead).Count 4 'all approved package files stay held during the marker read'
            if ($Case -ceq 'late marker' -and $observed.intent) { return $false }
            if ($Case -ceq 'absent Programs') { Start-Sleep -Milliseconds 60 }
            if ($Case -ceq 'long console loss') { [Threading.Thread]::Sleep(10500); $sample.consoleConnected = $false }
            if ($Case -ceq 'short console loss') { Start-Sleep -Milliseconds 60; $sample.consoleConnected = $false }
            if ($Case -ceq 'short token loss') { Start-Sleep -Milliseconds 60; $sample.elevated = $true }
        }
        if ($Leaf -ceq 'com.ejupilabs.kareero' -and $observed.intent -and $Case -ceq 'late Setup data') { return $false }
        return $true
    }
    function Read-OrdinaryContext($Stage, $Deadline, [switch]$ContextOnly) {
        $observed.context++
        if ($ContextPair) { return Read-SyntheticActionContext $ContextPair.samples[$observed.context - 1] $sample $observed $journal }
        return $sample.Clone()
    }
    if ($Case -cne 'unproved stock continuity') {
        # A controlled Setup double can attest continuity at its own read boundary.
        function Read-OrdinaryStockAbsenceContinuity($Action) {
            $observed.continuity++
            if (!$ContextPair) { $true }
        }
    }
    function Invoke-OrdinarySetupProgram($Info, $Operation) {
        Assert-Equal @($Info.ArgumentList) @($Operation) 'the Setup double receives only the stock verb'
        $root = Join-Path $programsPath 'Kareero'
        if ($syntheticProfile -and $Operation -ceq 'install') {
            Assert-Equal ([IO.Directory]::Exists($programsPath)) $false 'Programs is still absent at the Setup double'
            [void][IO.Directory]::CreateDirectory($root)
        }
        $observed[$Operation]++
        $setupFacts[$Operation + 'Calls'] = 1
        $null = Save-OrdinaryStageFact $journal $setupFacts
        @{
            state = 'ready'; revision = $pins.productRevision; version = $context.members.productVersion
            applicationData = Join-Path $localPath 'com.ejupilabs.kareero'
            desktop = Join-Path $root 'Kareero.exe'; cli = Join-Path $root 'kareero-cli.exe'
        }
    }
    try {
        if ($syntheticProfile) { [void][IO.Directory]::CreateDirectory($syntheticProfile) }
        if ($context.preSetup.programsAbsent) {
            $pre = $initialFact.Clone()
            Read-OrdinaryInitialInstallRoots $pre $deadline
            Assert-Equal $pre.programsAbsent $true 'initial Programs absence is observed under the bound LocalApplicationData'
            Assert-Equal $pre.installationAbsent $true 'initial Programs absence proves the default installation is absent'
            $context.preSetup = $pre
        }
        $null = Save-OrdinaryStageFact $journal $setupFacts
        $actionDeadline = if ($ContextPair -and $ContextPair['deadline']) { New-OrdinaryDeadline 1 } else { $deadline }
        try {
            $null = Invoke-OrdinarySetupCall $setupProgram install $context.members $live $context $actionDeadline
            if ($Case -ceq 'absent Programs') {
                $null = Invoke-OrdinarySetupCall (Join-Path $programsPath 'Kareero/Kareero Setup.exe') status $context.members $live $context $deadline
            }
        } catch [IO.IOException] { }
        catch [TimeoutException] { }
        $fact = Read-OrdinaryStageFact $journal
        if ($Case -ceq 'absent Programs') {
            Assert-Equal $observed.install 1 'a continuously absent Programs parent permits the synthetic install'
            Assert-Equal $observed.status 1 'the created Programs directory is bound before installed status'
            Assert-Equal $observed.programs 1 'only the post-install directory was bound'
            Assert-Equal $live.programsDirectory.binding $programsBinding 'installed readback uses the created directory identity'
            Assert-Equal $live.programsDirectory.path $programsPath 'installed readback is under the newly created Programs directory'
            Assert-Equal $fact.installCalls 1 'journal preserves the synthetic install count'
            Assert-Equal $fact.statusCalls 1 'journal preserves the synthetic status count'
            Assert-Equal $fact.installedRootVerified $true 'installed root survives the journal roundtrip'
            return
        }
        Assert-Equal $observed.install 0 "$Case prevents all Setup calls"
        Assert-Equal $observed.status 0 "$Case prevents installed readback"
        Assert-Equal $fact.installCalls 0 "$Case retains measured zero install calls"
        Assert-Equal $fact.statusCalls 0 "$Case retains measured zero status calls"
        $attempt = Invoke-SyntheticAttempt {
            foreach ($gate in @($initial, $preSetup)) { $args[0][$gate].folderKey = $initialFact.folderKey }
            $args[0][$setup] = $fact
        }
        $record = $attempt.final[0]
        if ($ContextPair) {
            Assert-Equal $record.setupCount 0 'failed Setup context preserves zero Setup'
            Assert-Equal $record.launcherCount 0 'failed Setup context leaves launch uncalled'
            Confirm-ActionContextEvidence $attempt $ContextPair $observed $true
            if (!$observed.marker) { Assert-Equal $fact.Contains('stagedMarkerAbsent') $false 'skipped marker has no journal evidence' }
            if (!$observed.continuity) {
                Assert-Equal $fact.eligibility.Contains('setupRootContinuityUnproved') $false 'skipped Setup continuity has no journal evidence'
            }
            return
        }
        $reason = switch ($Case) {
            'late Programs' { 'programs_parent_mismatch' }
            'conflicting Programs' { 'programs_parent_mismatch' }
            'unreadable Programs' { 'programs_parent_unknown' }
            'late marker' { 'staged_marker_present' }
            'unreadable marker parent' { 'staged_marker_unknown' }
            'late Setup data' { 'default_roots_present' }
            'short console loss' { 'console_binding_mismatch' }
            'short token loss' { 'runner_elevated' }
            'long console loss' { 'context_continuity_unknown' }
            'unproved stock continuity' { 'setup_root_continuity_unknown' }
            'expired intent' { 'setup_unconfirmed' }
        }
        Assert-Equal $record.reason $reason "$Case public prerequisite"
        Assert-Equal $record.result $(if ($reason.EndsWith('_unknown') -or $Case -ceq 'expired intent') { 'INCOMPLETE' } else { 'HOLD' }) "$Case public outcome"
        Assert-Equal $record.setupCount 0 "$Case confirms zero Setup"
        Assert-Equal $record.launcherCount 0 "$Case confirms zero launcher calls"
        if ($Case -ceq 'long console loss') {
            Assert-Equal @($observed.marker,$observed.continuity) @(1,0) 'the marker crossed the ten-second cutoff before continuity'
            Assert-Equal ((Get-OrdinaryRemaining $deadline) -gt 1000) $true 'the larger Setup budget is still open'
            Assert-Equal $fact['stagedMarkerAbsent'] $null 'an out-of-budget marker read contributes no sample'
            Assert-Equal $fact.eligibility['consoleConnected'] $null 'expired context cannot project the prior console sample'
            $fresh = Read-OrdinaryContext $preSetup $deadline
            Assert-Equal (Get-OrdinaryContextDecision $fresh $initialFact $preSetup).reason 'console_binding_mismatch' 'a fresh sample independently observes the late console loss'
        }
        if ($Case -ceq 'unproved stock continuity') {
            Assert-Equal $fact.stagedMarkerAbsent $true 'point absence survived without authorizing live Setup'
        }
    } finally {
        $stageGuard.Dispose()
        Close-OrdinaryDirectories $live.installDirectories
        if ($syntheticProfile -and [IO.Directory]::Exists($syntheticProfile)) { [IO.Directory]::Delete($syntheticProfile, $true) }
    }
}

function Confirm-LaunchActionContinuity([string]$Case, $ContextPair) {
    Set-StrictMode -Off
    $initialFact = (New-Measurements)[$initial]
    $initialFact.folderKey = 'held:local'
    $initialFact.threadId = 12
    $local = @{binding = @{Identity = 'held'; Path = 'local'}}
    $live = @{localDirectory = $local; installDirectories = @($local); launchThread = 12
        launcherImage = @{}; productImage = @{}; cliImage = @{}; installationMarker = @{}; activeSelection = @{}}
    foreach ($name in @('launcherImage','productImage','cliImage','installationMarker','activeSelection')) {
        $live[$name].name = $name
    }
    $context = @{initial = $initialFact}
    $observed = @{intent = $false; calls = 0; dataReads = 0; context = 0; continuity = 0}
    $deadline = New-OrdinaryDeadline $(if ($Case -ceq 'expired intent') { 1 } else { 3 })
    $journal = [hashtable]::Synchronized(@{deadline = $deadline; closed = $false; snapshot = $null})
    $saveFact = ${function:Save-OrdinaryStageFact}
    $sample = $initialFact.Clone()
    if ($Case -ceq 'recovering console') { $sample.consoleConnected = $false }
    function Save-OrdinaryStageFact($Journal, $Fact) {
        if ($null -eq $Fact.launcherCount -and !$observed.intent) {
            $observed.intent = $true
            if ($Case -ceq 'expired intent') { [Threading.Thread]::Sleep(1200) }
        }
        & $saveFact $Journal $Fact
    }
    function Test-OrdinaryDirectoryPath($Directory) { $true }
    function Test-OrdinaryImagePath($Image) { $true }
    function Read-OrdinaryBoundAbsent($Directory, $Leaf) {
        $observed.dataReads++
        if ($Case -ceq 'late data' -and $observed.intent) { return $false }
        if ($Case -ceq 'unreadable data') { return }
        if ($Case -ceq 'late token') { Start-Sleep -Milliseconds 60; $sample.elevated = $true }
        if ($Case -ceq 'late console') { Start-Sleep -Milliseconds 60; $sample.consoleConnected = $false }
        if ($Case -ceq 'recovering console') { $sample.consoleConnected = $true }
        if ($Case -ceq 'expired token') { [Threading.Thread]::Sleep(1100); $sample.elevated = $true }
        return $true
    }
    if ($Case -cnotin @('unproved stock continuity','recovering console')) {
        function Read-OrdinaryStockAbsenceContinuity($Action) {
            $observed.continuity++
            if (!$ContextPair) { $true }
        }
    }
    $limit = if ($Case -ceq 'expired token' -or ($ContextPair -and $ContextPair['deadline'])) { New-OrdinaryDeadline 1 } else { $deadline }
    $fact = Invoke-OrdinaryLaunchCall $live $context $limit @{
        prepare = { New-OrdinaryProcessInfo 'synthetic.exe' 'synthetic' @() }
        context = {
            $observed.context++
            if ($ContextPair) { return Read-SyntheticActionContext $ContextPair.samples[$observed.context - 1] $sample $observed $journal }
            $sample.Clone()
        }
        roots = { param($fact, $cutoff) Read-OrdinaryLaunchParents $live $fact $cutoff }
        start = { $observed.calls++; @{synthetic = $true} }
    }
    $saved = Read-OrdinaryStageFact $journal
    Assert-Equal $observed.calls 0 "$Case prevents the stock launcher"
    Assert-Equal $fact.launcherCount 0 "$Case returns no start"
    Assert-Equal $saved.launcherCount 0 "$Case saves no start"
    $attempt = Invoke-SyntheticAttempt {
        foreach ($gate in @($initial, $preSetup, $preLaunch)) { $args[0][$gate].folderKey = $initialFact.folderKey }
        $args[0][$launch] = $saved
    }
    $record = $attempt.final[0]
    if ($ContextPair) {
        Assert-Equal $record.setupCount 1 'failed launch context preserves verified Setup'
        Assert-Equal $record.installedRoot 'runner disposal pending' 'failed launch context preserves the verified root'
        Assert-Equal $record.launcherCount 0 'failed launch context reports zero launch calls'
        Confirm-ActionContextEvidence $attempt $ContextPair $observed $false
        if (!$observed.continuity) {
            Assert-Equal $saved.eligibility.Contains('appDataContinuityUnproved') $false 'skipped launch continuity has no journal evidence'
        }
        return
    }
    $reason = switch ($Case) {
        'late data' { 'app_data_present' }
        'unreadable data' { 'app_data_unknown' }
        'late token' { 'runner_elevated' }
        'late console' { 'console_binding_mismatch' }
        'expired token' { 'context_continuity_unknown' }
        'unproved stock continuity' { 'app_data_continuity_unknown' }
        'recovering console' { 'console_binding_mismatch' }
        'expired intent' { 'child_binding_unknown' }
    }
    Assert-Equal $record.reason $reason "$Case public prerequisite"
    Assert-Equal $record.result $(if ($reason.EndsWith('_unknown')) { 'INCOMPLETE' } else { 'HOLD' }) "$Case public verdict"
    Assert-Equal $record.setupCount 1 "$Case preserves verified Setup"
    Assert-Equal $record.installedRoot 'runner disposal pending' "$Case preserves installed root"
    Assert-Equal $record.launcherCount 0 "$Case reports no launcher invocation"
    if ($Case -ceq 'expired intent') {
        Assert-Equal $observed.dataReads 0 'an expired intent cannot proceed to the action samples'
    }
}

function Assert-ActionContextEvidence {
    $console = @{consoleConnected = $false}
    $token = @{elevated = $true}
    $healthy = @{}
    $continuity = 'initial user, console and profile binding'
    $contextPairs = @{}
    foreach ($failure in @(
        @{name = 'console'; sample = $console; reason = 'console_binding_mismatch'; next = 'connected active console'; key = 'consoleConnected'; value = $false},
        @{name = 'token'; sample = $token; reason = 'runner_elevated'; next = 'non-elevated token'; key = 'elevated'; value = $true},
        @{name = 'identity'; sample = @{userKey = 'changed-user'}; reason = 'context_continuity_mismatch'; next = $continuity; key = 'userContinuity'; value = $false},
        @{name = 'profile'; sample = @{profileKey = 'changed-profile'}; reason = 'context_continuity_mismatch'; next = $continuity; key = 'profileContinuity'; value = $false},
        @{name = 'desktop'; sample = @{threadDesktop = $false}; reason = 'desktop_binding_mismatch'; next = 'interactive station and actual Default desktop binding'; key = 'threadDesktop'; value = $false},
        @{name = 'unknown profile'; sample = @{profileLoaded = $null}; reason = 'profile_loaded_unknown'; next = 'already loaded profile'; key = 'profileLoaded'; value = $null}
    )) {
        $outcome = if ($failure.reason.EndsWith('_unknown')) { 'INCOMPLETE' } else { 'HOLD' }
        $expected = @{reason = $failure.reason; next = $failure.next; key = $failure.key; value = $failure.value; outcome = $outcome; reads = 2}
        $contextPairs["$($failure.name) recovers"] = $expected + @{samples = @($failure.sample, $healthy); continuity = 0}
        $contextPairs["$($failure.name) lost"] = $expected + @{samples = @($healthy, $failure.sample); continuity = 1}
    }
    $consoleStop = @{reason = 'console_binding_mismatch'; next = 'connected active console'; key = 'consoleConnected'; value = $false; outcome = 'HOLD'; reads = 2; continuity = 0}
    $tokenStop = @{reason = 'runner_elevated'; next = 'non-elevated token'; key = 'elevated'; value = $true; outcome = 'HOLD'; reads = 2; continuity = 0}
    $unavailable = @{reason = 'context_continuity_unknown'; next = $continuity; outcome = 'INCOMPLETE'; reads = 2}
    $contextPairs['console then conflicting token'] = $consoleStop + @{samples = @($console,$token)}
    $contextPairs['token then conflicting console'] = $tokenStop + @{samples = @($token,$console)}
    $contextPairs['console then unavailable'] = $consoleStop + @{samples = @($console,'unavailable')}
    $contextPairs['console then unreadable'] = $consoleStop + @{samples = @($console,'unreadable')}
    $contextPairs['unavailable then healthy'] = $unavailable + @{samples = @('unavailable',$healthy); continuity = 0}
    $contextPairs['healthy then unavailable'] = $unavailable + @{samples = @($healthy,'unavailable'); continuity = 1}
    $contextPairs['unavailable then console'] = $unavailable + @{samples = @('unavailable',$console); continuity = 0}
    $contextPairs['console then cutoff'] = $consoleStop + @{samples = @($console,'late sample'); deadline = $true}
    $contextPairs['healthy then cutoff'] = $unavailable + @{samples = @($healthy,'late sample'); deadline = $true; continuity = 1}
    $contextPairs['cutoff before healthy'] = @{samples = @('late sample',$healthy); deadline = $true; continuity = 0
        reason = 'context_continuity_unknown'; next = $continuity; outcome = 'INCOMPLETE'; reads = 1}

    $scenarios = foreach ($action in @('Setup','Launch')) {
        foreach ($case in ($contextPairs.Keys | Sort-Object)) { "$action/$case" }
    }
    Assert-RegressionCases $scenarios {
        $action, $case = $args[0] -split '/'
        if ($action -ceq 'Setup') { Confirm-SetupActionContinuity $case $contextPairs[$case] }
        else { Confirm-LaunchActionContinuity $case $contextPairs[$case] }
    }
}

function Confirm-CloseDisposition([string]$Case) {
    . (Join-Path $PSScriptRoot '../application-delivery/installed-process-close.ps1')
    if ($Case -ceq 'nonzero exit' -or $Case -ceq 'unavailable exit') {
        $exit = if ($Case -ceq 'nonzero exit') { $false }
        $attempt = Invoke-SyntheticAttempt { $args[0][$close] = @{requested = $true; normalExit = $exit} }
        $record = $attempt.final[0]
        $disposition = if ($Case -ceq 'nonzero exit') { 'exited' } else { 'bound' }
        $checkpoint = $attempt.records | Where-Object { $_.kind -ceq 'checkpoint' -and $_.stage -ceq $close -and $_.state -ceq 'UNKNOWN' }
        Assert-Equal $checkpoint.installedProcess $disposition "$Case completion disposition"
        Assert-Equal $record.installedProcess $disposition "$Case final disposition"
        Assert-Equal $record.comparisons.normalExit $exit "$Case normal exit comparison"
        Assert-Equal $record.comparisons.released $null "$Case cannot presume window release"
        Assert-Equal $record.comparisons.resourcesReleased $null "$Case cannot presume resource release"
        Assert-Equal $record.result 'INCOMPLETE' "$Case is not normal close"
        return
    }
    foreach ($invalid in @(1, 'true', 'false', [double]1)) {
        $calls = @{exit = 0; release = 0}
        $observation = @{
            remaining = { if ($calls.exit -gt 0) { 0 } else { 100 } }
            request = { if ($Case -ceq 'requested') { $invalid } else { $true } }
            exit = { $calls.exit++; if ($Case -ceq 'normalExit') { $invalid } else { $true } }
            release = { $calls.release++; $invalid }
            resources = { $invalid }
        }
        if ($Case -cin @('released','resourcesReleased')) {
            $observation.remaining = { if ($calls.release -gt 1) { 0 } else { 100 } }
            $observation.release = { $calls.release++; if ($Case -ceq 'released') { $invalid } else { $true } }
            $observation.resources = { $calls.release++; if ($Case -ceq 'resourcesReleased') { $invalid } else { $true } }
        }
        $fact = Confirm-OwnedWindowClose @{Id=4} ([IntPtr]3) { $true } -Observation $observation
        Assert-Equal $fact[$Case] $null "helper rejects $Case $($invalid.GetType().Name)"
        if ($Case -ceq 'requested') { Assert-Equal $calls.exit 0 'an invalid request does not trigger exit sampling' }
        if ($Case -ceq 'normalExit') { Assert-Equal $calls.release 0 'an invalid exit does not trigger release sampling' }
        $record = (Invoke-SyntheticAttempt { $args[0][$close][$Case] = $invalid }).final[0]
        Assert-Equal $record.result 'INCOMPLETE' "final boundary rejects $Case $($invalid.GetType().Name)"
        Assert-Equal $record.comparisons[$Case] $null 'ill-typed final evidence stays unknown'
        if ($Case -ceq 'normalExit') { Assert-Equal $record.installedProcess 'bound' 'ill-typed exit leaves the process unmeasured' }
    }
}

function Confirm-PartialObservation([string]$Case) {
    Set-StrictMode -Off
    $stage, $failure = $Case -split '/'
    $entry = Join-Path ([IO.Path]::GetTempPath()) ([IO.Path]::GetRandomFileName() + '.ps1')
    $observer = [hashtable]::Synchronized(@{})
    $measurements = New-Measurements
    $earlier = switch ($stage) {
        'verified Setup' { @{installCalls = 1; statusCalls = 0; installedRootVerified = $true} }
        'launch and child binding' { @{launcherCount = 1} }
        'normal close' { @{requested = $true; normalExit = $true} }
    }
    if ($failure -ceq 'complete snapshot') { $earlier = $measurements[$stage].Clone() }
    $earlier.private = $canary
    try {
        [IO.File]::WriteAllText($entry, @'
function Invoke-OrdinaryLiveStage($stage, $context, $deadline, $live, $journal) {
    . $context.verifier
    $null = Save-OrdinaryStageFact $journal $context.earlier
    switch ($context.failure) {
        observer { throw [IO.IOException]::new($context.earlier.private) }
        canceled { throw [OperationCanceledException]::new($context.earlier.private) }
        { $_ -cin @('empty','complete snapshot') } { @{} }
        missing { Write-Warning $context.earlier.private }
        timeout {
            [Threading.Thread]::Sleep(1400)
            $null = Save-OrdinaryStageFact $journal $context.late
            $context.late
        }
    }
}
'@)
        $inputs = @{verifier = $verifier; earlier = $earlier; late = $measurements[$stage]; failure = $failure}
        $limit = New-OrdinaryDeadline $(if ($failure -ceq 'timeout') { 1 } else { 4 })
        $canceled = $false
        try { $fact = Invoke-OrdinaryBoundedStage $stage $inputs $limit $observer $entry }
        catch [OperationCanceledException] { $canceled = $true }
        catch { $fact = @{} }
        if ($failure -ceq 'canceled') {
            Assert-Equal $canceled $true "$Case propagates actual cancellation"
            if ($stage -eq $setup) { Assert-Equal $observer.stagingBusy $true 'canceled Setup preserves the cleanup hold' }
            return
        }
        Assert-Equal $canceled $false "$Case is not cancellation"
        foreach ($key in $earlier.Keys) { Assert-Equal $fact[$key] $earlier[$key] "$Case retains timely $key" }
        if ($stage -eq $setup) {
            Assert-Equal $observer.stagingBusy $true "$Case preserves the staging cleanup hold"
        }
        $attempt = Invoke-SyntheticAttempt { $args[0][$stage] = $fact }
        $completed = $attempt.records | Where-Object { $_.kind -ceq 'checkpoint' -and $_.stage -ceq $stage -and $_.state -ceq 'UNKNOWN' }
        $next = $attempt.records | Where-Object { $_.stage -ceq $cleanup -and $_.state -ceq 'STARTED' }
        $final = $attempt.final[0]
        Assert-Equal @($completed).Count 1 "$Case has one incomplete action observation"
        Assert-Equal $next.lastCompleted $completed.lastCompleted "$Case next checkpoint retains completion boundary"
        $summary = Format-OrdinaryLaunchSummary (ConvertTo-Json -InputObject $final -Depth 8 -Compress)
        Assert-Equal ($summary -match $canary) $false "$Case summary excludes private evidence"
        $public = ConvertFrom-Json -InputObject ($summary.Split([Environment]::NewLine)[2]) -AsHashtable
        Assert-Equal $public.result 'INCOMPLETE' "$Case summary reports no stage success"
        foreach ($row in @($completed, $next, $public)) {
            if ($stage -eq $setup) {
                Assert-Equal $row.setupInstallCount 1 "$Case preserves one install"
                Assert-Equal $row.setupStatusCount $earlier.statusCalls "$Case preserves the observed status count"
                Assert-Equal $row.installedRoot 'runner disposal pending' "$Case preserves the installed root"
                Assert-Equal $row.setupCount $null "$Case does not verify Setup"
            } elseif ($stage -eq $launch) {
                Assert-Equal $row.setupCount 1 "$Case preserves verified Setup"
                Assert-Equal $row.launcherCount 1 "$Case preserves one launcher call"
                Assert-Equal $row.installedProcess 'unknown' "$Case does not bind a child"
            } else {
                Assert-Equal $row.installedProcess 'exited' "$Case preserves a measured exit"
                Assert-Equal $row.comparisons.normalExit $true "$Case preserves a normal exit"
                Assert-Equal $row.comparisons.released $earlier['released'] "$Case reports window release only when observed"
            }
        }
    } finally {
        if ($observer.observer) { $observer.observer.Dispose() }
        [IO.File]::Delete($entry)
    }
}

function Confirm-TeardownReporting([string]$Case) {
    $change = {
        $args[0][$foreground].foreground = $false
        switch ($Case) {
            { $_ -cin @('close unknown','canceled cleanup after close unknown') } { $args[0][$close].released = $null }
            { $_ -cin @('resources unknown','canceled cleanup after resources unknown') } { $args[0][$close].resourcesReleased = $null }
            'staging unknown' { $args[0][$cleanup].staging = $null }
        }
    }
    $interruption = switch ($Case) {
        'canceled close' { $close }
        'canceled before cleanup checkpoint' { "publish/checkpoint/$cleanup" }
        { $_ -clike 'canceled cleanup*' } { $cleanup }
    }
    $attempt = Invoke-SyntheticAttempt $change -InterruptAt $interruption
    $record = $attempt.records[-1]
    $reason, $checkpoint, $prerequisite = switch ($Case) {
        'accounted' { 'foreground_not_observed', $cleanup, 'native foreground window' }
        { $_ -cin @('close unknown','canceled cleanup after close unknown') } {
            'close_unconfirmed', $foreground, 'normal close, exit and window release'
        }
        { $_ -cin @('resources unknown','canceled cleanup after resources unknown') } {
            'launch_resources_unconfirmed', $foreground, 'complete launch-resource release evidence'
        }
        'staging unknown' { 'cleanup_unconfirmed', $close, 'accounted-for cleanup' }
        'canceled close' { 'close_unconfirmed', $foreground, 'normal close, exit and window release' }
        'canceled cleanup' { 'cleanup_unconfirmed', $close, 'accounted-for cleanup' }
        'canceled before cleanup checkpoint' { 'none', $close, 'accounted-for cleanup' }
    }
    Assert-Equal $record.reason $reason "$Case reports the current reason"
    Assert-Equal $record.lastCompleted $checkpoint "$Case reports the completed checkpoint"
    Assert-Equal $record.nextPrerequisite $prerequisite "$Case names the outstanding prerequisite"
    Assert-Equal $record.stopReason 'foreground_not_observed' "$Case retains the measured stop"
    Assert-Equal $record['stopCheckpoint'] $foreground "$Case retains the measured foreground checkpoint"
    Assert-Equal $record['stopForeground'] $false "$Case retains the measured background comparison"
    $outstanding = switch ($reason) {
        { $_ -cin @('close_unconfirmed','launch_resources_unconfirmed') } { $close }
        'cleanup_unconfirmed' { $cleanup }
    }
    if ($Case -ceq 'canceled before cleanup checkpoint') { $outstanding = $cleanup }
    Assert-Equal $record['outstandingStage'] $outstanding "$Case attributes the outstanding prerequisite to its stage"
    if ($interruption) {
        if ($Case -ceq 'canceled before cleanup checkpoint') {
            Assert-Equal $record.stage $close 'the last emitted checkpoint is the completed close'
            Assert-Equal $record.state 'CONFIRMED' 'the last emitted close checkpoint stays confirmed'
        } else {
            Assert-Equal $record.stage $interruption 'canceled teardown checkpoint identifies the interrupted action'
            Assert-Equal $record.state 'STARTED' 'canceled teardown leaves an open checkpoint'
        }
        Assert-Equal $attempt.final.Count 0 'canceled teardown has no final record'
    } else {
        Assert-Equal $record.result $(if ($Case -ceq 'accounted') { 'HOLD' } else { 'INCOMPLETE' }) "$Case public outcome"
    }
}

$additionalRegressions = @{
    SetupMarker = { Assert-RegressionCases @('staged_marker_present','staged_marker_unknown') { Confirm-SetupInputReceipt $args[0] } }
    LaunchSelector = {
        Assert-RegressionCases @($true,$false) { Confirm-LateSelectionReceipt $args[0] }
        Confirm-StockSelectionParser
        Assert-RegressionCases @('valid','replaced selector','missing selector','wrong active revision','wrong active version',
            'wrong active length','wrong launcher digest','wrong CLI digest','wrong marker','missing marker',
            'changed launch image','missing launch image') { Confirm-HeldStockSelection $args[0] }
    }
    InputChanges = {
        Confirm-SetupReceiptParser
        Assert-RegressionCases @('download','outer identity','outer unavailable','staged_input_mismatch','staged_identity_mismatch','staged_input_unknown',
            'status_mismatch','status_unknown','status_input_mismatch','status_input_unknown') {
            if ($args[0] -ceq 'download' -or $args[0] -clike 'outer *') { Confirm-ChangedDownloadReceipt $args[0] }
            else { Confirm-SetupInputReceipt $args[0] }
        }
    }
    LiveBinding = { Assert-LiveBindingRegressions }
    CloseTargetBinding = { Assert-StockCloseWithheld }
    FinalForegroundEvidence = { Assert-FinalForegroundEvidence; Assert-RetainedStockForegroundPoint }
    ActionContextEvidence = { Assert-ActionContextEvidence }
    ActionDeadline = {
        Assert-RegressionCases @('copy','close','receiver copy','native close') { Confirm-ActionDeadlineRegression $args[0] }
    }
    ReceiptRecovery = {
        Assert-RegressionCases @('uncovered','close','resources','cleanup','settled','journal','journal launch','count types') {
            Confirm-ReceiptRecoveryRegression $args[0]
        }
    }
    ActionContinuity = {
        $setupCases = @('absent Programs','late Programs','unreadable Programs','conflicting Programs',
            'late marker','unreadable marker parent','late Setup data','short console loss','short token loss',
            'long console loss','unproved stock continuity','expired intent') | ForEach-Object { "Setup/$_" }
        $launchCases = @('late data','unreadable data','late token','late console','expired token','unproved stock continuity','recovering console',
            'expired intent') | ForEach-Object { "Launch/$_" }
        Assert-RegressionCases @($setupCases + $launchCases) {
            $action, $case = $args[0] -split '/'
            if ($action -ceq 'Setup') { Confirm-SetupActionContinuity $case } else { Confirm-LaunchActionContinuity $case }
        }
    }
    CloseDisposition = {
        Assert-RegressionCases @('requested','normalExit','released','resourcesReleased','nonzero exit','unavailable exit') {
            Confirm-CloseDisposition $args[0]
        }
    }
    PartialObservation = {
        $cases = foreach ($stage in @($setup, $launch, $close)) {
            foreach ($ending in @('observer','empty','missing','timeout','canceled','complete snapshot')) { "$stage/$ending" }
        }
        Assert-RegressionCases $cases { Confirm-PartialObservation $args[0] }
    }
    TeardownReporting = {
        Assert-RegressionCases @('accounted','close unknown','resources unknown','staging unknown','canceled close','canceled cleanup',
            'canceled cleanup after close unknown','canceled cleanup after resources unknown','canceled before cleanup checkpoint') {
            Confirm-TeardownReporting $args[0]
        }
    }
}

if ($Regression) {
    if ($additionalRegressions.ContainsKey($Regression)) { & $additionalRegressions[$Regression] }
    else { Assert-OrdinaryRegression $Regression }
    "$Regression regression passed ($script:checks assertions)."
    return
}
foreach ($group in @('Action','Window','Resources','Deadline','Foreground')) { Assert-OrdinaryRegression $group }
$isolatedBindingGroups = @('LiveBinding','CloseTargetBinding','FinalForegroundEvidence')
foreach ($name in $additionalRegressions.Keys) {
    if ($name -in $isolatedBindingGroups) { continue }
    & $additionalRegressions[$name]
}
foreach ($name in $isolatedBindingGroups) {
    $bindingResult = @(& (Get-Process -Id $PID).Path -NoLogo -NoProfile -File $PSCommandPath -Regression $name)
    if ($LASTEXITCODE -ne 0 -or $bindingResult[-1] -cnotmatch "^$name regression passed \(([0-9]+) assertions\)\.$") {
        throw "Portable $name fixture failed."
    }
    $script:checks += [int]$Matches[1]
}

$pass = Invoke-SyntheticAttempt
Confirm-Case $pass PASS none $cleanup 1 1
Assert-Equal $pass.calls @($initial,$package,$preSetup,$setup,$preLaunch,$launch,$rights,$foreground,$close,$cleanup) 'ordered positive route'
Assert-Equal $pass.final[0].comparisons.foreground $true 'native foreground evidence'
Assert-Equal $pass.final[0].comparisons.released $true 'window release evidence'

$receiptJson = ConvertTo-Json -InputObject $pass.final[0] -Compress -Depth 8
$earlierSummary = '# Earlier synthetic summary' + [Environment]::NewLine + 'Earlier synthetic result'
$summary = $earlierSummary + (Format-OrdinaryLaunchSummary $receiptJson)
Assert-Equal ($summary.Substring(0, $earlierSummary.Length)) $earlierSummary 'earlier summary content survives the append'
$appendedLines = $summary.Substring($earlierSummary.Length).Split([Environment]::NewLine)
Assert-Equal $appendedLines[0] '' 'summary starts on a new line'
Assert-Equal $appendedLines[1] '```json' 'summary opening fence'
Assert-Equal $appendedLines[2] $receiptJson 'summary JSON line is unchanged'
Assert-Equal (ConvertFrom-Json -InputObject $appendedLines[2] -AsHashtable) $pass.final[0] 'summary JSON line is parseable'
Assert-Equal $appendedLines[3] '```' 'summary closing fence'
Assert-Equal @($appendedLines | Select-Object -Skip 4) @('') 'summary ends with a real newline'

foreach ($image in @('windows-11-vs2026-arm64', 'win11-vs2026-arm64')) {
    $elevatedRunner = Invoke-SyntheticAttempt {
        $args[0][$initial].image = $image
        $args[0][$initial].imageVersion = '20261127.230.1'
        $args[0][$initial].elevated = $true
    }
    Confirm-Case $elevatedRunner HOLD runner_elevated $initial 0 0
    Assert-Equal $elevatedRunner.calls @($initial, $cleanup) "$image stops before package verification"
    $receipt = ConvertTo-Json -InputObject $elevatedRunner.final[0] -Compress -Depth 8 | ConvertFrom-Json -AsHashtable
    Assert-Equal $receipt.runner ([ordered]@{
        image = $image; imageVersion = '20261127.230.1'; windowsBuild = '10.0.26100'
        osArchitecture = 'Arm64'; verifierArchitecture = 'Arm64'
    }) "$image exact runner receipt"

    Confirm-Case (Invoke-SyntheticAttempt {
        $args[0][$initial].image = $image
        $args[0][$initial].verifierArchitecture = $null
    }) INCOMPLETE architecture_unknown $source 0 0
    Confirm-Case (Invoke-SyntheticAttempt {
        $args[0][$initial].image = $image
        $args[0][$initial].elevated = $null
    }) INCOMPLETE runner_token_unknown $source 0 0
}

$early = @(
    @{change = {$args[0][$initial].elevated = $true}; reason = 'runner_elevated'; stage = $initial; result = 'HOLD'},
    @{change = {$args[0][$initial].administratorEnabled = $true}; reason = 'runner_administrator_enabled'; stage = $initial; result = 'HOLD'},
    @{change = {$args[0][$initial].osArchitecture = 'X64'}; reason = 'architecture_mismatch'; stage = $initial; result = 'HOLD'},
    @{change = {$args[0][$initial].activeConsole = $false}; reason = 'console_binding_mismatch'; stage = $initial; result = 'HOLD'},
    @{change = {$args[0][$initial].consoleConnected = $false}; reason = 'console_binding_mismatch'; stage = $initial; result = 'HOLD'},
    @{change = {$args[0][$initial].consoleConnected = $null}; reason = 'console_binding_unknown'; stage = $source; result = 'INCOMPLETE'},
    @{change = {$args[0][$initial].profileOwner = $false}; reason = 'profile_owner_mismatch'; stage = $initial; result = 'HOLD'},
    @{change = {$args[0][$initial].profileOwner = $null}; reason = 'profile_owner_unknown'; stage = $source; result = 'INCOMPLETE'},
    @{change = {$args[0][$initial].profileLoaded = $null}; reason = 'profile_loaded_unknown'; stage = $source; result = 'INCOMPLETE'},
    @{change = {$args[0][$initial].elevated = $null}; reason = 'runner_token_unknown'; stage = $source; result = 'INCOMPLETE'},
    @{change = {$args[0][$initial].interactiveStation = $false}; reason = 'desktop_binding_mismatch'; stage = $initial; result = 'HOLD'},
    @{change = {$args[0][$initial].threadDesktop = $null}; reason = 'desktop_binding_unknown'; stage = $source; result = 'INCOMPLETE'},
    @{change = {$args[0][$package].artifact.expired = $true}; reason = 'package_expired'; stage = $package; result = 'HOLD'},
    @{change = {$args[0][$package].artifactFound = $false; $args[0][$package].artifact = $null}; reason = 'package_missing'; stage = $package; result = 'HOLD'},
    @{change = {$args[0][$package].metadata = $null}; reason = 'package_metadata_unknown'; stage = $initial; result = 'INCOMPLETE'},
    @{change = {$args[0][$package].metadata.run_attempt = 2}; reason = 'package_run_mismatch'; stage = $package; result = 'HOLD'},
    @{change = {$args[0][$package].jobs.jobs[0].id = 876}; reason = 'package_job_mismatch'; stage = $package; result = 'HOLD'},
    @{change = {$args[0][$package].artifact.digest = 'sha256:' + ('f' * 64)}; reason = 'published_digest_mismatch'; stage = $package; result = 'HOLD'},
    @{change = {$args[0][$package].outerSha256 = Get-SyntheticHash 'different outer bytes'}; reason = 'outer_digest_mismatch'; stage = $package; result = 'HOLD'},
    @{change = {$args[0][$package].outerSha256 = $null}; reason = 'outer_digest_unknown'; stage = $initial; result = 'INCOMPLETE'},
    @{change = {$args[0][$package].zipSha256 = Get-SyntheticHash 'different inner bytes'}; reason = 'inner_digest_mismatch'; stage = $package; result = 'HOLD'},
    @{change = {$args[0][$package].zipSha256 = $null}; reason = 'inner_digest_unknown'; stage = $initial; result = 'INCOMPLETE'},
    @{change = {$args[0][$preSetup].threadDesktop = $false}; reason = 'desktop_binding_mismatch'; stage = $preSetup; result = 'HOLD'},
    @{change = {$args[0][$preSetup].threadDesktop = $null}; reason = 'desktop_binding_unknown'; stage = $package; result = 'INCOMPLETE'},
    @{change = {$args[0][$preSetup].installationAbsent = $null}; reason = 'default_roots_unknown'; stage = $package; result = 'INCOMPLETE'}
)
foreach ($case in $early) {
    Confirm-Case (Invoke-SyntheticAttempt $case.change) $case.result $case.reason $case.stage 0 0
}
Confirm-Case (Invoke-SyntheticAttempt {$args[0][$preLaunch].folderKey = 'different-folder'}) HOLD local_app_data_mismatch $preLaunch 1 0
Confirm-Case (Invoke-SyntheticAttempt {$args[0][$preLaunch].localAppData = $null}) INCOMPLETE local_app_data_unknown $setup 1 0
Confirm-Case (Invoke-SyntheticAttempt {$args[0][$preLaunch].appDataAbsent = $false}) HOLD app_data_present $preLaunch 1 0
Confirm-Case (Invoke-SyntheticAttempt {$args[0][$rights].integrity = $null}) INCOMPLETE child_token_unknown $launch 1 1
Confirm-Case (Invoke-SyntheticAttempt {$args[0][$rights].elevated = $true}) HOLD child_rights_disqualified $rights 1 1
Confirm-Case (Invoke-SyntheticAttempt {$args[0][$foreground].foreground = $false}) HOLD foreground_not_observed $cleanup 1 1
Confirm-Case (Invoke-SyntheticAttempt {$args[0][$foreground].foreground = $false; $args[0][$close].released = $null}) INCOMPLETE close_unconfirmed $foreground 1 1
Confirm-Case (Invoke-SyntheticAttempt {$args[0][$foreground].foreground = $false; $args[0][$foreground].coverageComplete = $false}) INCOMPLETE foreground_unknown $rights 1 1
Confirm-Case (Invoke-SyntheticAttempt {$args[0][$foreground].owned = $false}) INCOMPLETE foreground_unknown $rights 1 1
Confirm-Case (Invoke-SyntheticAttempt {$args[0][$foreground] = 'throw'}) INCOMPLETE foreground_unknown $rights 1 1
Confirm-Case (Invoke-SyntheticAttempt {$args[0][$close].released = $null}) INCOMPLETE close_unconfirmed $foreground 1 1
Confirm-Case (Invoke-SyntheticAttempt {$args[0][$close].requested = $false}) INCOMPLETE close_unconfirmed $foreground 1 1
Confirm-Case (Invoke-SyntheticAttempt {$args[0][$close].normalExit = $null}) INCOMPLETE close_unconfirmed $foreground 1 1
foreach ($field in @('singleChild','parent','start','user','session','image','nativeImage','launcherExited')) {
    $failed = Invoke-SyntheticAttempt {$args[0][$launch][$field] = $false}
    Confirm-Case $failed INCOMPLETE child_binding_unknown $preLaunch 1 1
    Assert-Equal ($failed.calls -contains $close) $false "$field prohibits closing an unbound process"
}
Confirm-Case (Invoke-SyntheticAttempt {$args[0][$preLaunch].launchInputs = $false}) INCOMPLETE launch_inputs_unknown $setup 1 0
Confirm-Case (Invoke-SyntheticAttempt {$args[0][$package].membersRejected = $true}) HOLD package_members_mismatch $package 0 0
Confirm-Case (Invoke-SyntheticAttempt {$args[0][$package].outerContents = $false}) HOLD outer_contents_mismatch $package 0 0

foreach ($image in @('windows-11-vs2027-arm64', 'win11-vs2026-x64', 'windows-11-vs2026-arm64/extra',
                     "win11-vs2026-arm64`n", "windows-11-arm`n$canary")) {
    $unknownImage = Invoke-SyntheticAttempt { $args[0][$initial].image = $image }
    Confirm-Case $unknownImage INCOMPLETE runner_image_unknown $source 0 0
    Assert-Equal $unknownImage.final[0].runner.image $null 'image allowlist withholds unsupported or malformed labels'
}
$badDigest = Invoke-SyntheticAttempt {$args[0][$package].outerSha256 = Get-SyntheticHash 'unapproved digest'}
Assert-Equal ($badDigest.final[0].package.Contains('outerSha256')) $false 'mismatched hash withheld'
Assert-Equal $badDigest.final[0].package.jobId $pins.jobId 'earlier verified package identity retained'
$setupUnknown = Invoke-SyntheticAttempt {
    $args[0][$setup].defaultInstallation = 'INCOMPLETE'
    $args[0][$setup].statusCalls = $null
}
Assert-Equal $setupUnknown.final[0].setupCount $null 'install without verified status leaves Setup unknown'
Assert-Equal $setupUnknown.final[0].setupInstallCount 1 'successful Setup start remains confirmed'
Assert-Equal $setupUnknown.final[0].setupStatusCount $null 'unconfirmed status start stays unknown'
Assert-Equal $setupUnknown.final[0].launcherCount 0 'unconfirmed Setup prohibits launch'
Assert-Equal $setupUnknown.final[0].reason 'setup_unconfirmed' 'unconfirmed Setup reason'
Assert-Equal $setupUnknown.final[0].lastCompleted $preSetup 'unconfirmed Setup checkpoint'

$unknownCleanup = Invoke-SyntheticAttempt {$args[0][$cleanup].staging = $null}
Assert-Equal $unknownCleanup.final[0].result 'INCOMPLETE' 'unconfirmed cleanup outcome'
Assert-Equal $unknownCleanup.final[0].reason 'cleanup_unconfirmed' 'unconfirmed cleanup reason'
Assert-Equal $unknownCleanup.final[0].lastCompleted $close 'unconfirmed cleanup stopping checkpoint'

foreach ($secondary in @(
    @{stage = $close; field = 'released'; reason = 'close_unconfirmed'; key = 'teardownReason'},
    @{stage = $close; field = 'resourcesReleased'; reason = 'launch_resources_unconfirmed'; key = 'resourceReason'},
    @{stage = $cleanup; field = 'staging'; reason = 'cleanup_unconfirmed'; key = 'cleanupReason'}
)) {
    $case = Invoke-SyntheticAttempt {
        $args[0][$foreground].foreground = $false
        $args[0][$secondary.stage][$secondary.field] = $null
    }
    $result = $case.final[0]
    Assert-Equal $result.result 'INCOMPLETE' "$($secondary.reason) leaves the background observation incomplete"
    Assert-Equal $result.reason $secondary.reason 'the final reason names the unresolved observation'
    Assert-Equal $result.lastCompleted $(if ($secondary.stage -eq $cleanup) { $close } else { $foreground }) 'teardown uncertainty preserves the last completed checkpoint'
    Assert-Equal $result[$secondary.key] $secondary.reason 'secondary disposition remains explicit'
    Assert-Equal $result.Contains('refusalBasis') $false 'unsettled background observation has no conclusive refusal basis'
    Assert-Equal $result.comparisons.normalExit $true 'normal exit preserved independently'
}
$lateForeground = Invoke-SyntheticAttempt {$args[0][$foreground].foreground = $false} -InterruptAt $cleanup
$recoveredForeground = $lateForeground.records[-1]
Assert-Equal $lateForeground.final.Count 0 'interrupted cleanup leaves no final result'
Assert-Equal $recoveredForeground.lastCompleted $close 'interrupted cleanup preserves the completed close checkpoint'
Assert-Equal $recoveredForeground.stopReason 'foreground_not_observed' 'interrupted teardown preserves the primary observation'
Assert-Equal $recoveredForeground.comparisons.foreground $false 'interrupted teardown retains the negative observation'
Assert-Equal $recoveredForeground.stages[$close] 'CONFIRMED' 'interrupted teardown retains the completed close stage'

$publication = "publish/result/$cleanup"
$interruptions = @(
    @{where = "publish/checkpoint/$source"; last = $null; setup = $null; root = $null; launched = $null; staging = $null},
    @{where = $setup; last = $preSetup; setup = $null; root = 'unknown'; launched = 0; staging = 'unknown'},
    @{where = $preLaunch; last = $setup; setup = 1; root = 'runner disposal pending'; launched = 0; staging = 'unknown'},
    @{where = $launch; last = $preLaunch; setup = 1; root = 'runner disposal pending'; launched = $null; staging = 'unknown'},
    @{where = $close; last = $foreground; setup = 1; root = 'runner disposal pending'; launched = 1; staging = 'unknown'},
    @{where = $publication; last = $cleanup; setup = 1; root = 'runner disposal pending'; launched = 1; staging = 'removed'}
)
foreach ($case in $interruptions) {
    $interrupted = Invoke-SyntheticAttempt -InterruptAt $case.where
    Assert-Equal $interrupted.final.Count 0 "$($case.where) no final receipt"
    $last = @($interrupted.records | Select-Object -Last 1)
    if (!$last.Count) {
        Assert-Equal $case.last $null 'first checkpoint unavailable'
        continue
    }
    Assert-Equal $last[0].lastCompleted $case.last "$($case.where) recovery checkpoint"
    Assert-Equal $last[0].setupCount $case.setup "$($case.where) recovery Setup count"
    Assert-Equal $last[0].installedRoot $case.root "$($case.where) recovery installed root"
    Assert-Equal $last[0].launcherCount $case.launched "$($case.where) recovery launcher count"
    Assert-Equal $last[0].staging $case.staging "$($case.where) recovery cleanup"
    Assert-Equal @($last | Where-Object { $_.runId -cne $identity.runId -or $_.attempt -cne $identity.attempt }).Count 0 'recovery exact attempt'
}
$earlier = Invoke-SyntheticAttempt -RunIdentity @{workflowRevision = '9' * 40; runId = '122'; attempt = '1'}
Assert-Equal $earlier.final[0].result 'PASS' 'earlier attempt remains intact'
Assert-Equal $earlier.final[0].runId '122' 'earlier attempt identity'

# Exercise the official receiver's ordered opt-in queries without transmitting or creating packages.
$queries = [Collections.Generic.List[string]]::new()
$packageFacts = (New-Measurements)[$package]
$packageFacts.artifact.expired = $true
$receive = @{
    pins = $pins
    checkpoint = { param($observation) }
    decision = { param($observation, $approved, $boundary) Get-OrdinaryPackageDecision $observation $approved $boundary }
    query = {
        param($endpoint, $destination)
        $queries.Add($endpoint)
        if ($endpoint -cmatch '/artifacts/[0-9]+\z') { return $packageFacts.artifact }
        if ($endpoint -cmatch '/attempts/1/jobs\?per_page=100\z') { return $packageFacts.jobs }
        if ($endpoint -cmatch '/runs/[0-9]+\z') { return $packageFacts.metadata }
        throw 'Receiver contacted an unapproved endpoint.'
    }
}
$received = & (Join-Path $PSScriptRoot 'receive-windows-package.ps1') -OrdinaryLaunch $receive
Assert-Equal (Get-OrdinaryPackageDecision $received $pins).reason 'package_expired' 'receiver preserves verified expiry'
Assert-Equal $queries.Count 3 'expired artifact never downloads'
$queries.Clear()
$packageFacts.jobs.jobs[0].id = 999
$received = & (Join-Path $PSScriptRoot 'receive-windows-package.ps1') -OrdinaryLaunch $receive
Assert-Equal (Get-OrdinaryPackageDecision $received $pins).reason 'package_job_mismatch' 'receiver refuses wrong numeric job'
Assert-Equal $queries.Count 2 'wrong job never reads artifact'
$queries.Clear()
$packageFacts.jobs.jobs[0].id = 345
$receive.query = {
    param($endpoint)
    $queries.Add($endpoint)
    if ($endpoint -cmatch '/artifacts/[0-9]+\z') { return }
    if ($endpoint -cmatch '/artifacts\?per_page=100&page=1\z') { return @{total_count=0;artifacts=@()} }
    if ($endpoint -cmatch '/attempts/1/jobs\?per_page=100\z') { return $packageFacts.jobs }
    if ($endpoint -cmatch '/runs/[0-9]+\z') { return $packageFacts.metadata }
    throw 'Receiver contacted an unapproved endpoint.'
}
$received = & (Join-Path $PSScriptRoot 'receive-windows-package.ps1') -OrdinaryLaunch $receive
Assert-Equal (Get-OrdinaryPackageDecision $received $pins).reason 'package_missing' 'complete authorized listing proves absence'
Assert-Equal $queries.Count 4 'absence requires an independent complete listing'

function Write-SyntheticZip([string]$Path, $Members) {
    $zip = [IO.Compression.ZipFile]::Open($Path, 'Create')
    try {
        foreach ($member in $Members.GetEnumerator()) {
            $stream = $zip.CreateEntry($member.Key).Open()
            try { $stream.Write([byte[]]$member.Value) }
            finally { $stream.Dispose() }
        }
    } finally { $zip.Dispose() }
}

$sandbox = Join-Path ([IO.Path]::GetTempPath()) ([IO.Path]::GetRandomFileName())
[void][IO.Directory]::CreateDirectory($sandbox)
try {
    $carrier = (New-Measurements)[$package]
    $packagePins = $pins.Clone()
    $name = "Kareero-1.0.0-windows-arm64-$($packagePins.productRevision.Substring(0,12)).zip"
    $innerPath = Join-Path $sandbox $name
    $program = [byte[]]::new(72)
    @([byte]0x4d,[byte]0x5a).CopyTo($program, 0)
    ([BitConverter]::GetBytes([int]64)).CopyTo($program, 60)
    ([byte[]]@(0x50,0x45,0,0,0x64,0xaa)).CopyTo($program, 64)
    $programHash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($program)).ToLowerInvariant()
    $pin = @{bytes = $program.Length; sha256 = $programHash}
    $manifest = ConvertTo-Json -Compress -InputObject @{
        format = 1; revision = $packagePins.productRevision; platform = 'windows-arm64'; productVersion = '1.0.0'
        desktop = $pin; cli = $pin
    }
    $manifestBytes = [Text.Encoding]::UTF8.GetBytes($manifest)
    $entries = @{
        'Installation.txt' = [byte[]]@(1); 'release.json' = $manifestBytes
        'Kareero Setup.exe' = $program; 'payload/kareero.exe' = $program; 'payload/kareero-cli.exe' = $program
    }
    Write-SyntheticZip $innerPath $entries
    $packagePins.zipSha256 = (Get-FileHash -LiteralPath $innerPath).Hash.ToLowerInvariant()
    $manifestHash = Get-SyntheticHash $manifest
    $receipt = ConvertTo-Json -Compress -InputObject @{
        schema = 'hosted-windows-package-v1'; archive = $name; sourceRevision = $packagePins.productRevision
        builderRevision = $packagePins.productRevision; carrierRevision = $packagePins.workflowRevision
        sha256 = $packagePins.zipSha256; manifestSha256 = $manifestHash; setup = $pin
        signing = 'unsigned'; integrationChecks = 'passed'; installedSmoke = 'passed'
    }
    $outerPath = Join-Path $sandbox 'approved.zip'
    $outerEntries = @{
        $name = [IO.File]::ReadAllBytes($innerPath)
        'archive.sha256' = [Text.Encoding]::UTF8.GetBytes("$($packagePins.zipSha256)  $name")
        'package-receipt.json' = [Text.Encoding]::UTF8.GetBytes($receipt)
        'release.json' = $manifestBytes
    }
    Write-SyntheticZip $outerPath $outerEntries
    $packagePins.outerSha256 = (Get-FileHash -LiteralPath $outerPath).Hash.ToLowerInvariant()
    $carrier.artifact.digest = "sha256:$($packagePins.outerSha256)"
    $replacement = Join-Path $sandbox 'replacement.zip'
    $outerEntries[$name] = [byte[]]@(1, 2, 3)
    Write-SyntheticZip $replacement $outerEntries
    $replacementDigest = (Get-FileHash -LiteralPath $replacement).Hash

    $paths = @{download = Join-Path $sandbox 'artifact.zip'; changed = $false}
    $files = @{
        deadline = New-OrdinaryDeadline 10
        openFile = { param($path) [IO.File]::Open($path, 'Open', 'Read', [IO.FileShare]'Read, Delete') }
        createDirectory = { param($path) [void][IO.Directory]::CreateDirectory($path) }
        createFile = { param($path) [IO.File]::Open($path, 'CreateNew', 'ReadWrite', 'None') }
        expand = { param($zip, $destination) Expand-OrdinaryPackageEntries $zip $destination $files }
    }
    $receiver = @{
        pins = $packagePins; staging = $sandbox; files = $files; decision = $receive.decision
        checkpoint = {
            param($facts)
            if ($facts['outerSha256'] -and !$paths.changed) {
                [IO.File]::Move($paths.download, (Join-Path $sandbox 'earlier.zip'))
                [IO.File]::Copy($replacement, $paths.download)
                $paths.changed = $true
            }
        }
        query = {
            param($endpoint, $destination)
            if ($destination) { [IO.File]::Copy($outerPath, $destination); return $true }
            if ($endpoint -cmatch '/artifacts/[0-9]+\z') { return $carrier.artifact }
            if ($endpoint -cmatch '/attempts/1/jobs\?per_page=100\z') { return $carrier.jobs }
            $carrier.metadata
        }
    }
    $actual = & (Join-Path $PSScriptRoot 'receive-windows-package.ps1') -OrdinaryLaunch $receiver
    Assert-Equal $paths.changed $true 'outer path substituted after digest checkpoint'
    Assert-Equal (Get-OrdinaryPackageDecision $actual $packagePins zip) $null 'receiver extracts the same open outer bytes it hashed'
    Assert-Equal (Get-FileHash -LiteralPath $paths.download).Hash $replacementDigest 'receiver does not touch the replacement'

    foreach ($available in @($true,$false)) {
        $changedReceiver = $receiver.Clone()
        $changedReceiver.checkpoint = {}
        $changedReceiver.query = {
            param($endpoint, $destination)
            if ($destination) { return $true }
            if ($endpoint -cmatch '/artifacts/[0-9]+\z') { return $carrier.artifact }
            if ($endpoint -cmatch '/attempts/1/jobs\?per_page=100\z') { return $carrier.jobs }
            $carrier.metadata
        }
        $changedReceiver.files = @{
            deadline = New-OrdinaryDeadline 5; expand = {}
            openFile = {
                param($path)
                if ($path -ceq $paths.download) { return [IO.File]::OpenRead($outerPath) }
                if ($available) { throw [IO.InvalidDataException]::new() }
                throw [IO.FileNotFoundException]::new()
            }
        }
        $observed = & (Join-Path $PSScriptRoot 'receive-windows-package.ps1') -OrdinaryLaunch $changedReceiver
        $result = (Invoke-SyntheticAttempt { $args[0][$package] = $observed } -PackagePins $packagePins).final[0]
        Assert-Equal $result.reason $(if ($available) { 'inner_identity_mismatch' } else { 'inner_digest_unknown' }) 'inner package file replacement differs from unavailability'
        Assert-Equal $result.result $(if ($available) { 'HOLD' } else { 'INCOMPLETE' }) 'inner package file disposition'
        Assert-Equal $result.lastCompleted $(if ($available) { $package } else { $initial }) 'inner package file checkpoint'
        Assert-Equal $result.setupCount 0 'inner package binding blocks Setup'
        Assert-Equal $result.launcherCount 0 'inner package binding blocks the launcher'
    }

    $packagePath = Join-Path $sandbox 'package'
    $adapter = Join-Path $PSScriptRoot '../application-delivery/qualify-stock-windows-archive.ps1'
    $inputs = @{PackageDirectory = $packagePath; SourceRevision = $packagePins.productRevision
        CarrierRevision = $packagePins.workflowRevision; ArchiveSha256 = $packagePins.zipSha256; VerifyOnly = $true}
    $legacy = & $adapter @inputs | ConvertFrom-Json -AsHashtable
    Assert-Equal $legacy.archiveIntegrity 'PASS' 'legacy verifier reads the same synthetic distribution'
    $paths.innerChanged = $false
    $files.openFile = {
        param($path)
        $stream = [IO.File]::Open($path, 'Open', 'Read', [IO.FileShare]'Read, Delete')
        if ([IO.Path]::GetExtension($path) -ceq '.zip') {
            [IO.File]::Move($path, (Join-Path $sandbox 'original-inner.zip'))
            [IO.File]::WriteAllText($path, 'synthetic replacement')
            $paths.innerChanged = $true
        }
        $stream
    }
    $ordinary = & $adapter @inputs -OrdinaryLaunch @{files = $files} | ConvertFrom-Json -AsHashtable
    Assert-Equal $paths.innerChanged $true 'inner path substituted after the adapter acquires its stream'
    Assert-Equal $ordinary.productVersion '1.0.0' 'the verified manifest supplies the approved active product version'
    [void]$ordinary.Remove('productVersion')
    Assert-Equal $ordinary $legacy 'member checks use the same open inner archive as the digest'
    Assert-Equal ([IO.File]::ReadAllText((Join-Path $packagePath $name))) 'synthetic replacement' 'adapter leaves replacement untouched'
} finally { [IO.Directory]::Delete($sandbox, $true) }

. (Join-Path $PSScriptRoot '../application-delivery/installed-process-close.ps1')
$closed = @{calls=0}
$closeClock = [Diagnostics.Stopwatch]::StartNew()
$closeProof = @{
    request = { $closed.calls++; $true }; exit = { $true }
    release = { throw 'A synthetic owner lookup failed.' }
    resources = { $true }; remaining = { [Math]::Max(0, 150 - $closeClock.ElapsedMilliseconds) }
}
$observed = Confirm-OwnedWindowClose @{Id=4} ([IntPtr]3) { $true } -Observation $closeProof
Assert-Equal $closed.calls 1 'owned window receives one close'
Assert-Equal $observed.requested $true 'close request preserved after owner query failure'
Assert-Equal $observed.normalExit $true 'normal exit preserved after owner query failure'
Assert-Equal $observed.released $null 'failed owner query cannot establish release'
$closed.calls = 0
$closeClock.Restart()
$observed = Confirm-OwnedWindowClose @{Id=4} ([IntPtr]3) { $null } -Observation $closeProof
Assert-Equal $closed.calls 0 'unreadable owner never receives close'
$closeProof.release = {$true}
$closeClock.Restart()
$observed = Confirm-OwnedWindowClose @{Id=4} ([IntPtr]3) { $true } -Observation $closeProof
Assert-Equal $observed.released $true 'independent positive release is required'

# A descendant can survive its creator without a sampled path back to the launched child.
$processHistory = @(
    @{id = 4; parent = 2; started = 10; exited = 30},
    @{id = 5; parent = 4; started = 12; exited = 14},
    @{id = 6; parent = 5; started = 13; exited = 40}
)
$firstSample = @($processHistory | Where-Object { $_.started -le 11 -and $_.exited -gt 11 })
$lastSample = @($processHistory | Where-Object { $_.started -le 31 -and $_.exited -gt 31 })
Assert-Equal @($firstSample.id) @(4) 'first sample precedes the intermediary'
Assert-Equal @($lastSample.id) @(6) 'last sample contains a survivor with an unobserved creator'
$closed.calls = 0
$closeClock.Restart()
$closeProof.Remove('resources')
$observed = Confirm-OwnedWindowClose @{Id=4} ([IntPtr]3) { $true } -Observation $closeProof
Assert-Equal $closed.calls 1 'normal close is independent of descendant coverage'
Assert-Equal $observed.normalExit $true 'normal child exit with a missed intermediary'
Assert-Equal $observed.released $true 'window released with a missed intermediary'
Assert-Equal $observed.resourcesReleased $null 'snapshots without lifecycle coverage leave resources unknown'
$unsettled = Invoke-SyntheticAttempt { $args[0][$close] = $observed }
Assert-Equal $unsettled.final[0].reason 'launch_resources_unconfirmed' 'surviving resources prevent qualification'
Assert-Equal $unsettled.final[0].installedProcess 'exited' 'resource uncertainty preserves conclusive child exit'
Assert-Equal $unsettled.final[0].comparisons.released $true 'resource uncertainty preserves conclusive window release'

& {
    function Test-OrdinaryDirectoryPath($Directory) { $Directory.stable }
    function Test-OrdinaryImagePath($Image) { $order.Add($Image.name); $Image.stable }
    function Read-OrdinaryBoundAbsent($Directory, [string]$Leaf) { $order.Add($Leaf); $appDataAbsent }
    function Read-OrdinaryStockAbsenceContinuity($Action) { $true }
    $initialFact = (New-Measurements)[$initial]
    $context = @{initial = $initialFact}
    $local = @{binding = @{Identity = 'folder'; Path = 'baseline'}; stable = $true}
    $initialFact.folderKey = 'folder:baseline'
    $live = @{
        localDirectory = $local; installDirectories = @($local); launchThread = 12
        launcherImage = @{name = 'launcher'; stable = $true}; productImage = @{name = 'payload'; stable = $true}
        cliImage = @{name = 'cli'; stable = $true}; installationMarker = @{name = 'marker'; stable = $true}
        activeSelection = @{name = 'active.json'; stable = $true}
    }
    $order = [Collections.Generic.List[string]]::new()
    $start = @{calls = 0}
    $operations = @{
        prepare = { $order.Add('prepare'); New-OrdinaryProcessInfo 'synthetic.exe' 'synthetic' @() }
        context = { $order.Add('context'); $sample.Clone() }
        roots = { param($fact, $limit) Read-OrdinaryLaunchParents $live $fact $limit }
        start = { $start.calls++; @{synthetic = $true} }
    }
    foreach ($case in @(
        @{property = 'consoleConnected'; value = $false; root = $true; reason = 'console_binding_mismatch'; verdict = 'HOLD'},
        @{property = 'profileLoaded'; value = $null; root = $true; reason = 'profile_loaded_unknown'; verdict = 'INCOMPLETE'},
        @{property = 'threadId'; value = 99; root = $true; reason = 'desktop_binding_mismatch'; verdict = 'HOLD'},
        @{property = 'appDataAbsent'; value = $true; root = $false; reason = 'app_data_present'; verdict = 'HOLD'},
        @{property = 'appDataAbsent'; value = $true; root = $null; reason = 'app_data_unknown'; verdict = 'INCOMPLETE'}
    )) {
        $sample = $initialFact.Clone()
        $sample.threadId = 12
        $sample[$case.property] = $case.value
        $appDataAbsent = $case.root
        $order.Clear()
        $deadline = New-OrdinaryDeadline 5
        $journal = [hashtable]::Synchronized(@{deadline = $deadline; closed = $false; snapshot = $null})
        $action = Invoke-OrdinaryLaunchCall $live $context $deadline $operations
        Assert-Equal $start.calls 0 "$($case.reason) blocks the actual launch adapter"
        Assert-Equal $order.ToArray() @('prepare','context','launcher','payload','cli','marker','active.json','com.ejupilabs.kareero','context') 'absence is the last filesystem observation before context readback'
        $receipt = (Invoke-SyntheticAttempt {
            foreach ($gate in @($initial, $preSetup, $preLaunch)) { $args[0][$gate].folderKey = $initialFact.folderKey }
            $args[0][$launch] = $action
        }).final[0]
        Assert-Equal $receipt.reason $case.reason 'launch boundary projects its measured reason'
        Assert-Equal $receipt.result $case.verdict 'launch boundary projects refusal or uncertainty'
        Assert-Equal $receipt.setupInstallCount 1 'launch gate preserves install'
        Assert-Equal $receipt.setupStatusCount 1 'launch gate preserves status'
        Assert-Equal $receipt.installedRoot 'runner disposal pending' 'launch gate preserves installed root'
        Assert-Equal $receipt.installedProcess 'unobserved' 'launch gate does not observe an installed process'
        Assert-Equal $receipt.staging 'removed' 'launch gate preserves cleanup'
        Assert-Equal $receipt.launcherCount 0 'launch gate records zero actual calls'
    }
    $sample = $initialFact.Clone()
    $sample.threadId = 12
    $appDataAbsent = $true
    $deadline = New-OrdinaryDeadline 3
    $journal = [hashtable]::Synchronized(@{deadline = $deadline; closed = $false; snapshot = $null})
    $action = Invoke-OrdinaryLaunchCall $live $context $deadline $operations
    Assert-Equal $action.launcherCount 1 'fully eligible launcher call is recorded'
    Assert-Equal $start.calls 1 'the stock launch adapter invokes the executable once'
    $journal = [hashtable]::Synchronized(@{deadline = $deadline; closed = $false; snapshot = $null})
    $operations.start = { $start.calls++; throw 'Synthetic start interrupted before returning a process.' }
    $action = Invoke-OrdinaryLaunchCall $live $context $deadline $operations
    Assert-Equal $action.launcherCount $null 'an interrupted start preserves side-effect uncertainty'
    Assert-Equal (Read-OrdinaryStageFact $journal).launcherCount $null 'interrupted start checkpoint leaves the invocation unknown'
}

& {
    $deadline = New-OrdinaryDeadline 6
    $journal = [hashtable]::Synchronized(@{deadline = $deadline; closed = $false; snapshot = $null})
    $report = (New-Measurements)[$package].members
    $fileText = 'synthetic verified member'
    $expectedDigest = Get-SyntheticHash $fileText
    foreach ($key in @('setupSha256','manifestSha256','desktopSha256','cliSha256')) { $report[$key] = $expectedDigest }
    $boundImage = @{Path = 'synthetic'; Identity = 'original image'}
    $replacementImage = @{Path = 'synthetic'; Identity = 'changed image'}
    $localPath = [IO.Path]::GetTempPath().TrimEnd([IO.Path]::DirectorySeparatorChar)
    $fixtureLocal = @{binding = @{Path = 'local'; Identity = 'original local'}; stable = $true; path = $localPath}
    $fixturePrograms = @{binding = @{Path = 'programs'; Identity = 'original programs'}; stable = $true
        path = Join-Path $localPath 'Programs'}
    $initialFact = (New-Measurements)[$initial]
    $initialFact.folderKey = 'original local:local'
    $initialFact.localPath = $localPath
    $setupContext = @{initial = $initialFact; members = $report; preSetup = @{programsAbsent = $false; programsBinding = $fixturePrograms.binding}}
    $unpacked = Join-Path $localPath 'unpacked'
    $setupPath = Join-Path $unpacked 'Kareero Setup.exe'
    $tree = @{entries = @{}}
    foreach ($member in @('Kareero Setup.exe','release.json','payload/kareero.exe','payload/kareero-cli.exe')) {
        $tree.entries[(Join-Path $unpacked $member)] = @{binding = $boundImage}
    }
    $open = [Collections.Generic.List[object]]::new()
    $setupFacts = @{installCalls = 0; statusCalls = 0}
    $attempt = @{actualCalls = 0}
    function Open-OrdinaryDirectoryChain($Path) {
        $fixtureLocal.handle = [IO.MemoryStream]::new()
        $list = [Collections.Generic.List[object]]::new()
        $list.Add($fixtureLocal)
        @{leaf = $fixtureLocal; directories = $list}
    }
    function Open-OrdinaryBoundDirectory($Path, $Parent) {
        if ($Path -ceq $fixturePrograms.path) { $directory = $currentPrograms }
        else { $directory = @{path = $Path; stable = $true} }
        $directory.handle = [IO.MemoryStream]::new()
        $directory
    }
    function Test-OrdinaryDirectoryPath($Directory) { $Directory.stable }
    function Read-OrdinaryBoundAbsent($Directory, $Leaf) { $true }
    function Read-OrdinaryContext($Stage, $Deadline, [switch]$ContextOnly) { $sample.Clone() }
    function Open-OrdinaryStageFile($Tree, $Path, $Deadline) {
        $stream = [IO.MemoryStream]::new([Text.Encoding]::UTF8.GetBytes($bytesToRead))
        $open.Add($stream)
        $stream
    }
    function Open-OrdinaryVerifiedImage($Path, $Directory, $Digest, $Deadline) {
        @{file = Open-OrdinaryStageFile $tree $Path $Deadline; path = $Path; binding = $boundImage}
    }
    function Test-OrdinaryImagePath($Image) { Test-OrdinaryFileBinding $Image.binding $currentImage }
    function Invoke-OrdinarySetupProgram($Info, $Verb) { $attempt.actualCalls++; @{state = 'ready'} }
    foreach ($case in @(
        @{bytes = 'replacement bytes'; expected = $null},
        @{substitutePath = $true; expected = $null},
        @{drift = $true; expected = 'programs_parent_mismatch'},
        @{desktop = $false; expected = 'desktop_binding_mismatch'},
        @{desktop = $null; expected = 'desktop_binding_unknown'}
    )) {
        $sample = $initialFact.Clone()
        if ($case.ContainsKey('desktop')) { $sample.defaultDesktop = $case.desktop }
        $currentImage = if ($case['substitutePath']) { $replacementImage } else { $boundImage }
        $bytesToRead = if ($case['bytes']) { $case.bytes } else { $fileText }
        $currentPrograms = $fixturePrograms.Clone()
        if ($case['drift']) { $currentPrograms.binding = @{Path = 'programs'; Identity = 'changed programs'} }
        $live = @{tree = $tree}
        $setupFacts.Remove('eligibility')
        try { $null = Invoke-OrdinarySetupCall $setupPath install $report $live $setupContext $deadline }
        catch [IO.IOException] { }
        $reason = if ($setupFacts.ContainsKey('eligibility')) {
            (Get-OrdinaryContextDecision $setupFacts.eligibility $initialFact $preSetup).reason
        }
        Assert-Equal $reason $case.expected 'actual setup adapter separates preparation from measured recheck'
        Assert-Equal $attempt.actualCalls 0 'no Setup execution after substitution or eligibility change'
        Assert-Equal $setupFacts.installCalls 0 'no install recorded on refusal'
        Assert-Equal $setupFacts.statusCalls 0 'no status recorded on refusal'
        Assert-Equal @($open | Where-Object CanRead).Count 0 'verified image streams released after refusal'
        if ($reason) {
            $receipt = (Invoke-SyntheticAttempt {
                foreach ($gate in @($initial, $preSetup, $preLaunch)) { $args[0][$gate].folderKey = $initialFact.folderKey }
                $args[0][$setup] = $setupFacts.Clone()
            }).final[0]
            $isUnknown = $reason.EndsWith('_unknown')
            Assert-Equal $receipt.reason $reason 'final preparation-time observation retains the runner reason'
            Assert-Equal $receipt.result $(if ($isUnknown) { 'INCOMPLETE' } else { 'HOLD' }) 'final Setup gate distinguishes unknown from refusal'
            Assert-Equal $receipt.lastCompleted $(if ($isUnknown) { $package } else { $preSetup }) 'the blocked Setup gate owns its stopping checkpoint'
            Assert-Equal $receipt.setupCount 0 'zero Setup calls on a late eligibility stop'
            Assert-Equal $receipt.launcherCount 0 'zero launcher calls on a late eligibility stop'
        }
        if ($live['installDirectories']) { Close-OrdinaryDirectories $live.installDirectories }
    }
    $currentImage = $replacementImage
    $live = @{tree = $tree; programsDirectory = $fixturePrograms; installedDirectory = @{path = $unpacked}
        installDirectories = [Collections.Generic.List[object]]::new()}
    $setupFacts.installCalls = 1
    try { $null = Invoke-OrdinarySetupCall $setupPath status $report $live $setupContext $deadline }
    catch [IO.IOException] { }
    Assert-Equal $attempt.actualCalls 0 'installed Setup substitution cannot receive status'
    Assert-Equal $setupFacts.installCalls 1 'status refusal preserves one earlier install'
    Assert-Equal $setupFacts.statusCalls 0 'status substitution records zero status attempts'
    Close-OrdinaryDirectories $live.installDirectories
}

# Compile the native declarations locally without invoking any Windows API.
Initialize-OrdinaryWindowsProbe
Assert-Equal ([bool]('OrdinaryWindowsProbe' -as [type])) $true 'native declaration compilation'
$desktopObject = @('','Sessions','7','Windows','WindowStations','WinSta0','Default') -join [char]92
$otherDesktop = @('','Sessions','7','Windows','WindowStations','SyntheticStation','Default') -join [char]92
Assert-Equal ([OrdinaryWindowsProbe]::SameDesktop(7,'Default','Default',$false,$desktopObject,$otherDesktop)) $false 'different objects with equal desktop names'
Assert-Equal ([OrdinaryWindowsProbe]::SameDesktop(7,'Default','Default',$false,$null,$null)) $null 'names alone do not prove binding'
Assert-Equal ([OrdinaryWindowsProbe]::SameDesktop(7,'Default','Default',$true,$null,$null)) $true 'native object equality can prove binding'
Assert-Equal ([OrdinaryWindowsProbe]::SameDesktop(7,'Default','Default',$false,$desktopObject,$desktopObject)) $true 'fully qualified object can prove binding'
Assert-Equal ([OrdinaryWindowsProbe]::SameDesktop(7,'Default','Other',$true,$null,$null)) $null 'conflicting desktop observations remain unknown'
$main = [OrdinaryWindowsProbe+WindowBinding]::new()
foreach ($key in @('Owned','Visible','NonMinimized','Uncloaked','TopLevel','OnMonitor','Unowned','ExpectedMain')) { $main.$key = $true }
Assert-Equal (Test-OrdinaryMainWindow $main) $true 'native main-window facts all corroborate the candidate'
$main.OnMonitor = $false
Assert-Equal (Test-OrdinaryMainWindow $main) $false 'native off-monitor candidate cannot bind'
$main.OnMonitor = $true
$main.Unowned = $false
Assert-Equal (Test-OrdinaryMainWindow $main) $false 'sole same-process owned dialog cannot bind'
$main.Unowned = $true
$main.ExpectedMain = $null
Assert-Equal (Test-OrdinaryMainWindow $main) $false 'unreadable expected-window evidence cannot bind'

$journal = [hashtable]::Synchronized(@{deadline = New-OrdinaryDeadline 2; closed = $false; snapshot = $null})
$earlyFact = (New-Measurements)[$package]
$earlyFact.Remove('zipSha256')
$earlyFact.Remove('members')
Assert-Equal (Save-OrdinaryStageFact $journal $earlyFact) $true 'in-time outer digest checkpoint saved'
$earlyFact.metadata.run_attempt = 2
Start-Sleep -Milliseconds ((Get-OrdinaryRemaining $journal.deadline) + 10)
$earlyFact.zipSha256 = $pins.zipSha256
$earlyFact.outerContents = $false
Assert-Equal (Save-OrdinaryStageFact $journal $earlyFact) $false 'late digest and contents refusal rejected together'
$known = Read-OrdinaryStageFact $journal
Assert-Equal $known.metadata.run_attempt 1 'nested checkpoint facts are immutable'
Assert-Equal $known.outerSha256 $pins.outerSha256 'expiry preserves the prior digest checkpoint'
Assert-Equal $known.Contains('zipSha256') $false 'expiry withholds late inner digest'
Assert-Equal $known.Contains('outerContents') $false 'expiry withholds late contents refusal'
Assert-Equal (Get-OrdinaryPackageDecision $known $pins).reason 'inner_digest_unknown' 'expiry does not promote a late refusal'

$entry = Join-Path ([IO.Path]::GetTempPath()) ([IO.Path]::GetRandomFileName() + '.ps1')
$blockedObserver = [hashtable]::Synchronized(@{})
try {
    [IO.File]::WriteAllText($entry, @'
function Invoke-OrdinaryLiveStage($stage, $context, $deadline, $live, $journal) {
    . $context.verifier
    $null = Save-OrdinaryStageFact $journal $context.earlier
    [Threading.Thread]::Sleep(1600)
    $late = $context.earlier.Clone()
    $late.outerContents = $false
    $null = Save-OrdinaryStageFact $journal $late
    $late
}
'@)
    $beforeDeadline = (New-Measurements)[$package]
    $beforeDeadline.Remove('zipSha256')
    $beforeDeadline.Remove('members')
    $inputs = @{verifier = $verifier; earlier = $beforeDeadline}
    $partial = Invoke-OrdinaryBoundedStage 'package verification' $inputs (New-OrdinaryDeadline 1) $blockedObserver $entry
    Assert-Equal $partial.outerSha256 $pins.outerSha256 'bounded timeout recovers the earlier package digest'
    Assert-Equal $partial.Contains('outerContents') $false 'bounded timeout discards refusal from delayed worker'
    Assert-Equal $blockedObserver.stagingBusy $true 'bounded package timeout leaves staging ownership unresolved'
} finally {
    if ($blockedObserver['observer']) { $blockedObserver.observer.Dispose() }
    [IO.File]::Delete($entry)
}

& {
    Set-StrictMode -Off
    $treePath = Join-Path ([IO.Path]::GetTempPath()) ([IO.Path]::GetRandomFileName())
    [void][IO.Directory]::CreateDirectory($treePath)
    $leaf = Join-Path $treePath 'stage-file'
    $identityByHandle = { param($stream) @{Path = 'stage-file'; Identity = [string]$stream.ReadByte()} }
    $successful = @{deletes = 0}
    $operations = @{
        open = {
            param($entry, $kind)
            if ([IO.File]::Exists($leaf)) { [IO.File]::Open($leaf, 'Open', 'Read', [IO.FileShare]'Read, Delete') }
        }
        bind = $identityByHandle
        delete = { param($stream) $successful.deletes++; [IO.File]::Delete($leaf) }
    }
    try {
        [IO.File]::WriteAllBytes($leaf, [byte[]]@(1))
        $reference = [IO.File]::Open($leaf, 'Open', 'Read', [IO.FileShare]'Read, Delete')
        $entry = @{reference = $reference; binding = & $identityByHandle $reference; guard = $null}
        [IO.File]::Move($leaf, (Join-Path $treePath 'displaced'))
        [IO.File]::WriteAllBytes($leaf, [byte[]]@(2))
        Assert-Equal (Remove-OrdinaryStageEntry $entry (New-OrdinaryDeadline 1) $operations) $false 'cleanup refuses a replaced descendant'
        Assert-Equal $successful.deletes 0 'cleanup never deletes the replacement'
        Assert-Equal ([IO.File]::ReadAllBytes($leaf)[0]) 2 'replacement survives cleanup'
        Assert-Equal $entry.reference.CanRead $true 'cleanup retained the original identity through comparison'
        $reference.Dispose()

        $entry.reference = [IO.File]::OpenRead($leaf)
        $entry.binding = & $identityByHandle $entry.reference
        $operations.bind = { param($stream) Start-Sleep -Milliseconds 60; & $identityByHandle $stream }
        $cutoff = [Diagnostics.Stopwatch]::GetTimestamp() + [long]([Diagnostics.Stopwatch]::Frequency / 30)
        $expired = $false
        try { $null = Remove-OrdinaryStageEntry $entry $cutoff $operations }
        catch [TimeoutException] { $expired = $true }
        Assert-Equal $expired $true 'a bound but late identity cannot start deletion'
        Assert-Equal $successful.deletes 0 'cleanup deadline prevents a late removal'
        $entry.reference.Dispose()

        $operations.bind = $identityByHandle
        $entry.reference = [IO.File]::OpenRead($leaf)
        $entry.binding = & $identityByHandle $entry.reference
        Assert-Equal (Remove-OrdinaryStageEntry $entry (New-OrdinaryDeadline 1) $operations) $true 'exact identity and absence after deletion establish disposition'
        Assert-Equal $successful.deletes 1 'exact entry removed once'
    } finally { [IO.Directory]::Delete($treePath, $true) }

    $node = (Get-Command node -CommandType Application | Select-Object -First 1).Source
    $processInfo = New-OrdinaryProcessInfo $node $PSScriptRoot @('-e', 'setTimeout(() => {}, 400)')
    $process = [Diagnostics.Process]::Start($processInfo)
    try {
        $done = [Threading.Tasks.Task]::CompletedTask
        $undrained = [Threading.Tasks.TaskCompletionSource[bool]]::new().Task
        $retired = Wait-OrdinaryHelperStreams $process $done $done (New-OrdinaryDeadline 1) 20
        Assert-Equal $retired $false 'receiver without observed exit is unsettled'
        Assert-Equal (Clear-OrdinaryStaging @{receiverUnsettled = !$retired} (New-OrdinaryDeadline 1)).staging 'unknown' 'exit timeout prohibits staging cleanup'
        Assert-Equal ($process.WaitForExit(3000)) $true 'synthetic receiver eventually exits'
        $retired = Wait-OrdinaryHelperStreams $process $done $undrained (New-OrdinaryDeadline 1) 20
        Assert-Equal $retired $false 'receiver exit without stream drain is unsettled'
        Assert-Equal (Clear-OrdinaryStaging @{receiverUnsettled = !$retired} (New-OrdinaryDeadline 1)).staging 'unknown' 'undrained stream prohibits staging cleanup'
        Assert-Equal (Wait-OrdinaryHelperStreams $process $done $done (New-OrdinaryDeadline 1) 20) $true 'observed exit plus both drained streams retires receiver'
    } finally { $process.Dispose() }
}

$bounded = [hashtable]::Synchronized(@{})
try {
    $done = Invoke-OrdinaryBoundedStage 'cleanup' @{} (New-OrdinaryDeadline 2) $bounded $verifier
    Assert-Equal $done.staging 'not needed' 'bounded observer returns only its structured stage fact'
} finally { if ($bounded.observer) { $bounded.observer.Dispose() } }
$env:ORDINARY_PRIVATE_FIXTURE_TOKEN = $canary
try {
    $childInfo = New-OrdinaryProcessInfo 'synthetic.exe' 'synthetic' @()
    Assert-Equal $childInfo.Environment.ContainsKey('ORDINARY_PRIVATE_FIXTURE_TOKEN') $false 'installed process environment is allowlisted'
    Assert-Equal $childInfo.Environment.ContainsKey('ORDINARY_RECEIVER_TOKEN') $false 'receiver credential excluded from installed processes'
    Assert-Equal $childInfo.RedirectStandardOutput $true 'installed stdout redirected'
    Assert-Equal $childInfo.RedirectStandardError $true 'installed stderr redirected'
} finally { $env:ORDINARY_PRIVATE_FIXTURE_TOKEN = $null }

"Ordinary launch assertions passed: $script:checks"
