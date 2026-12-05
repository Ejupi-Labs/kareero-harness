[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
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
$outer = [IO.Compression.ZipFile]::OpenRead($file)
try {
  $archive = @($outer.Entries | Where-Object FullName -cmatch '^Kareero-[0-9]+\.[0-9]+\.[0-9]+-windows-arm64-[a-f0-9]{12}\.zip\z')
  if ($archive.Count -ne 1) { throw 'Expected one standard Windows ZIP.' }
  $names = @($archive[0].FullName, 'archive.sha256', 'release.json', 'package-receipt.json')
  if ($outer.Entries.Count -ne $names.Count -or (Compare-Object $names @($outer.Entries.FullName) -CaseSensitive) -or
      @($outer.Entries | Where-Object { $_.Length -lt 1 -or $_.Length -gt 450MB }).Count) {
    throw 'Unexpected outer artifact contents.'
  }
} finally { $outer.Dispose() }
[IO.Compression.ZipFile]::ExtractToDirectory($file, $package)

$inner = Join-Path $package $names[0]
$receipt = Get-Content -Raw -LiteralPath (Join-Path $package 'package-receipt.json') | ConvertFrom-Json -AsHashtable
if ((Get-FileHash -LiteralPath $inner).Hash.ToLowerInvariant() -cne $env:ARCHIVE_SHA256 -or
    $receipt.schema -cne 'hosted-windows-package-v1' -or
    $receipt.sourceRevision -cne $env:PACKAGE_REVISION -or $receipt.builderRevision -cne $env:PACKAGE_REVISION -or
    $receipt.carrierRevision -cne $run.head_sha -or $receipt.archive -cne $names[0] -or
    $receipt.sha256 -cne $env:ARCHIVE_SHA256 -or $receipt.signing -cne 'unsigned' -or
    $receipt.integrationChecks -cne 'passed' -or $receipt.installedSmoke -cne 'passed') {
  throw 'The original ZIP or package receipt does not match.'
}
"carrier_revision=$($run.head_sha)" >> $env:GITHUB_OUTPUT
