param([switch]$WorkflowOnly)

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
            members = @{archiveIntegrity = 'PASS'; sourceRevision = $pins.productRevision
                carrierRevision = $pins.workflowRevision; archiveSha256 = $pins.zipSha256
                setupSha256 = '1' * 64; desktopSha256 = '2' * 64; manifestSha256 = '3' * 64; cliSha256 = '4' * 64}
        }
        'pre-Setup eligibility' = $context.Clone()
        'verified Setup' = @{installCalls = 1; statusCalls = 1; defaultInstallation = 'PASS'; installedRootVerified = $true
            sourceRevision = $pins.productRevision; carrierRevision = $pins.workflowRevision; archiveSha256 = $pins.zipSha256
            setupSha256 = '1' * 64; desktopSha256 = '2' * 64; manifestSha256 = '3' * 64; cliSha256 = '4' * 64}
        'pre-launch eligibility' = $context.Clone()
        'launch and child binding' = @{launcherCount = 1; singleChild = $true; parent = $true; start = $true; user = $true
            session = $true; image = $true; nativeImage = $true; imageSha256 = '2' * 64; launcherExited = $true}
        'child rights' = @{elevated = $false; administratorEnabled = $false; integrity = 'medium'}
        foreground = @{owned = $true; visible = $true; nonMinimized = $true; uncloaked = $true; topLevel = $true
            foreground = $true; coverageComplete = $true}
        'normal close' = @{requested = $true; normalExit = $true; released = $true; resourcesReleased = $true}
        cleanup = @{staging = 'removed'}
    }
}

function Invoke-SyntheticAttempt([scriptblock]$Change = {}, [string]$InterruptAt = '', $RunIdentity = $identity) {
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
            $fact.private = $canary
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
    $output = @(Invoke-OrdinaryLaunchAttempt -Identity $RunIdentity -Pins $pins -Probe $probe -Publish $publish *>&1)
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

. (Join-Path $PSScriptRoot '../application-delivery/installed-process-close.ps1')
$closed = @{calls=0}
$closeProof = @{
    request = { $closed.calls++; $true }; exit = { $true }
    release = { throw 'A synthetic owner lookup failed.' }
    resources = { $true }; remaining = { 100 }
}
$observed = Confirm-OwnedWindowClose @{Id=4} ([IntPtr]3) { $true } -Observation $closeProof
Assert-Equal $closed.calls 1 'owned window receives one close'
Assert-Equal $observed.requested $true 'close request preserved after owner query failure'
Assert-Equal $observed.normalExit $true 'normal exit preserved after owner query failure'
Assert-Equal $observed.released $null 'failed owner query cannot establish release'
$closed.calls = 0
$observed = Confirm-OwnedWindowClose @{Id=4} ([IntPtr]3) { $null } -Observation $closeProof
Assert-Equal $closed.calls 0 'unreadable owner never receives close'
$closeProof.release = {$true}
$observed = Confirm-OwnedWindowClose @{Id=4} ([IntPtr]3) { $true } -Observation $closeProof
Assert-Equal $observed.released $true 'independent positive release is required'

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
