[CmdletBinding()]
param([hashtable]$OrdinaryLaunch)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
function Expand-WindowsPackageArtifact([string]$File, [string]$Package, [switch]$TypedRefusal, [IO.Stream]$Verified, $Files) {
    $outer = if ($Verified) { [IO.Compression.ZipArchive]::new($Verified, 'Read', $true) }
             else { [IO.Compression.ZipFile]::OpenRead($File) }
    try {
        $archive = @($outer.Entries | Where-Object FullName -cmatch '^Kareero-[0-9]+\.[0-9]+\.[0-9]+-windows-arm64-[a-f0-9]{12}\.zip\z')
        if ($archive.Count -ne 1) {
            if ($TypedRefusal) { throw [IO.InvalidDataException]::new('Expected one standard Windows ZIP.') }
            throw 'Expected one standard Windows ZIP.'
        }
        $names = @($archive[0].FullName, 'archive.sha256', 'release.json', 'package-receipt.json')
        if ($outer.Entries.Count -ne $names.Count -or (Compare-Object $names @($outer.Entries.FullName) -CaseSensitive) -or
            @($outer.Entries | Where-Object { $_.Length -lt 1 -or $_.Length -gt 450MB }).Count) {
            if ($TypedRefusal) { throw [IO.InvalidDataException]::new('Unexpected outer artifact contents.') }
            throw 'Unexpected outer artifact contents.'
        }
        if ($Verified) { & $Files.expand $outer $Package $Files }
    } finally { $outer.Dispose() }
    if (!$Verified) { [IO.Compression.ZipFile]::ExtractToDirectory($File, $Package) }
    Join-Path $Package $names[0]
}

if ($OrdinaryLaunch) {
    # The caller supplies the approved fixed pins, monotonic deadline and a receiver-only transport.
    $pins = $OrdinaryLaunch.pins
    $query = $OrdinaryLaunch.query
    $decision = $OrdinaryLaunch.decision
    $checkpoint = $OrdinaryLaunch.checkpoint
    $files = $OrdinaryLaunch['files']
    $endpoint = 'repos/Ejupi-Labs/kareero-harness/actions'
    $result = @{}
    $outerBytes = $innerBytes = $null
    try {
        $run = "$endpoint/runs/$($pins.runId)"
        $artifact = "$endpoint/artifacts/$($pins.artifactId)"
        $result.metadata = & $query $run
        & $checkpoint $result
        if (& $decision $result $pins run) { return }
        $result.jobs = & $query "$run/attempts/$($pins.attempt)/jobs?per_page=100"
        & $checkpoint $result
        if (& $decision $result $pins job) { return }
        $result.artifact = & $query $artifact
        & $checkpoint $result
        if ($null -eq $result.artifact) {
            # A failed direct query alone cannot establish absence. Require a complete official listing.
            $found = $false
            $seen = [Collections.Generic.HashSet[long]]::new()
            $total = $null
            for ($page = 1; $page -le 10; $page++) {
                $list = & $query "$run/artifacts?per_page=100&page=$page"
                if ($null -eq $list.total_count -or $list.total_count -gt 1000 -or
                    $list.total_count -lt 0 -or $null -eq $list.artifacts) { return }
                if ($null -eq $total) { $total = $list.total_count }
                if ($total -ne $list.total_count) { return }
                foreach ($entry in $list.artifacts) {
                    if ($entry.id -le 0 -or !$seen.Add([long]$entry.id)) { return }
                    if ($entry.id -eq [long]$pins.artifactId) { $found = $true }
                }
                if ($found) { return }
                if ($seen.Count -eq $total) { $result.artifactFound = $false; return }
                if (@($list.artifacts).Count -ne 100 -or $seen.Count -gt $total) { return }
            }
            return
        }
        if (& $decision $result $pins artifact) { return }
        $result.artifactFound = $true
        $file = Join-Path $OrdinaryLaunch.staging 'artifact.zip'
        $directory = Join-Path $OrdinaryLaunch.staging 'package'
        Assert-OrdinaryTime $files.deadline
        if (!(& $query "$artifact/zip" $file)) { return }
        Assert-OrdinaryTime $files.deadline
        try { $outerBytes = & $files.openFile $file $files }
        catch [IO.InvalidDataException] { $result.outerFileMatches = $false; return }
        catch { return }
        if ($outerBytes.Length -gt 500MB) {
            $result.outerSizeAllowed = $false
            return
        }
        $result.outerSha256 = Get-OrdinaryStreamDigest $outerBytes $files.deadline
        & $checkpoint $result
        if (& $decision $result $pins outer) { return }
        Assert-OrdinaryTime $files.deadline
        try { $inner = Expand-WindowsPackageArtifact $file $directory -TypedRefusal -Verified $outerBytes -Files $files }
        catch [IO.InvalidDataException] { $result.outerContents = $false; return }
        $result.outerContents = $true
        Assert-OrdinaryTime $files.deadline
        try { $innerBytes = & $files.openFile $inner $files }
        catch [IO.InvalidDataException] { $result.innerFileMatches = $false; return }
        catch { return }
        $result.zipSha256 = Get-OrdinaryStreamDigest $innerBytes $files.deadline
        & $checkpoint $result
    } finally {
        if ($outerBytes) { $outerBytes.Dispose() }
        if ($innerBytes) { $innerBytes.Dispose() }
        & $checkpoint $result
        # The private observation is consumed by the orchestrator and never written to Actions outputs.
        $result
    }
    return
}

$repository = 'Ejupi-Labs/kareero-harness'
if ($env:GITHUB_REPOSITORY -cne $repository -or $env:REPOSITORY_PRIVATE -cne 'false' -or
    $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or $env:RUNNER_OS -cne 'Windows' -or
    $env:RUNNER_ARCH -cne 'ARM64' -or $env:PACKAGE_REVISION -cnotmatch '^[a-f0-9]{40}\z' -or
    $env:PACKAGE_RUN_ID -cnotmatch '^[1-9][0-9]{0,17}\z' -or
    $env:PACKAGE_ARTIFACT_ID -cnotmatch '^[1-9][0-9]{0,17}\z' -or
    $env:ARTIFACT_SHA256 -cnotmatch '^[a-f0-9]{64}\z' -or $env:ARCHIVE_SHA256 -cnotmatch '^[a-f0-9]{64}\z' -or
    (git rev-parse HEAD).Trim() -cne $env:GITHUB_SHA -or (git status --porcelain --untracked-files=all)) {
  throw 'A pinned archive and clean hosted Windows ARM64 carrier are required.'
}

$endpoint = "repos/$repository/actions"
$run = gh api "$endpoint/runs/$env:PACKAGE_RUN_ID" | ConvertFrom-Json -AsHashtable
if ($run.id -ne [long]$env:PACKAGE_RUN_ID -or $run.repository.full_name -cne $repository -or
    $run.head_repository.full_name -cne $repository -or $run.event -cne 'workflow_dispatch' -or
    $run.path -cne '.github/workflows/hosted-desktop.yml' -or
    $run.status -cne 'completed' -or $run.conclusion -cne 'success' -or
    $run.head_sha -cnotmatch '^[a-f0-9]{40}\z' -or $run.run_attempt -lt 1) {
  throw 'Expected a successful official Windows package workflow run.'
}
$legacy = $run.head_branch -ceq 'prepare/windows-arm64-package-carrier' -and
          $run.head_sha -ceq '730cd59c08cd6bf83f3446fab2ed2f338d34fe77'
if (!$legacy -and $run.head_branch -cne 'main') { throw 'Unexpected package carrier ref.' }
$attempt = gh api "$endpoint/runs/$($run.id)/attempts/$($run.run_attempt)/jobs?per_page=100" | ConvertFrom-Json
$packaging = @($attempt.jobs | Where-Object name -CEQ 'Reviewed Windows ARM64 package')
if ($packaging.Count -ne 1 -or $packaging[0].conclusion -cne 'success') {
  throw 'The selected run attempt did not build the standard package.'
}

$artifact = gh api "$endpoint/artifacts/$env:PACKAGE_ARTIFACT_ID" | ConvertFrom-Json -AsHashtable
$expected = "kareero-windows-arm64-$env:PACKAGE_REVISION-$($run.run_attempt)"
if ($artifact.id -ne [long]$env:PACKAGE_ARTIFACT_ID -or $artifact.workflow_run.id -ne $run.id -or
    $artifact.expired -or $artifact.name -cne $expected -or $artifact.size_in_bytes -lt 1 -or
    $artifact.size_in_bytes -gt 500MB -or $artifact.digest -cne "sha256:$env:ARTIFACT_SHA256") {
  throw 'The official package artifact does not match the reviewed inputs.'
}

$file = Join-Path $env:RUNNER_TEMP 'kareero-installer-artifact.zip'
$package = Join-Path $env:RUNNER_TEMP 'kareero-package-input'
if ((Test-Path -LiteralPath $file) -or (Test-Path -LiteralPath $package)) {
  throw 'The package paths must be unused.'
}
gh api "$endpoint/artifacts/$env:PACKAGE_ARTIFACT_ID/zip" > $file
if ((Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant() -cne $env:ARTIFACT_SHA256) {
  throw 'Downloaded artifact digest mismatch.'
}
$inner = Expand-WindowsPackageArtifact $file $package
$receipt = Get-Content -Raw -LiteralPath (Join-Path $package 'package-receipt.json') | ConvertFrom-Json -AsHashtable
if ((Get-FileHash -LiteralPath $inner).Hash.ToLowerInvariant() -cne $env:ARCHIVE_SHA256 -or
    $receipt.schema -cne 'hosted-windows-package-v1' -or
    $receipt.sourceRevision -cne $env:PACKAGE_REVISION -or $receipt.builderRevision -cne $env:PACKAGE_REVISION -or
    $receipt.carrierRevision -cne $run.head_sha -or $receipt.archive -cne [IO.Path]::GetFileName($inner) -or
    $receipt.sha256 -cne $env:ARCHIVE_SHA256 -or $receipt.signing -cne 'unsigned' -or
    $receipt.integrationChecks -cne 'passed' -or $receipt.installedSmoke -cne 'passed') {
  throw 'The original ZIP or package receipt does not match.'
}
"carrier_revision=$($run.head_sha)" >> $env:GITHUB_OUTPUT
