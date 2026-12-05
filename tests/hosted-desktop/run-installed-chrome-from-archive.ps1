[CmdletBinding(DefaultParameterSetName = 'Reader')]
param(
  [Parameter(Mandatory)][string]$PackageDirectory,
  [Parameter(Mandatory)][string]$InputRoot,
  [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}\z')][string]$SourceRevision,
  [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}\z')][string]$CarrierRevision,
  [Parameter(ParameterSetName = 'Pairing')][switch]$PairingOnly,
  [Parameter(ParameterSetName = 'HostChannel')][switch]$HostChannelOnly
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or $env:RUNNER_ARCH -cne 'ARM64' -or !$env:RUNNER_TEMP) {
  throw 'Disposable hosted Windows ARM64 required.'
}
$fixtureScripts = Join-Path (Get-Location).Path 'tests/hosted-desktop'
. (Join-Path $fixtureScripts 'chrome-qa-process.ps1')
. (Join-Path $fixtureScripts 'chrome-qa-driver-output.ps1')
. (Join-Path $fixtureScripts 'chrome-qa-path.ps1')
$inputDirectory = Get-ChromeQaInputDirectory $env:RUNNER_TEMP $InputRoot
$temp = $inputDirectory.Parent.FullName
$inputs = $inputDirectory.FullName
$package = (Resolve-Path -LiteralPath $PackageDirectory).Path
$relative = [IO.Path]::GetRelativePath($temp, $package)
if ($relative -eq '.' -or $relative -eq '..' -or $relative.StartsWith('..\') -or
    [IO.Path]::IsPathRooted($relative) -or
    ((Get-Item -LiteralPath $package).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
  throw 'Package must live in runner temporary storage.'
}
foreach ($member in @('chrome-win64/chrome.exe', 'puppeteer/package-lock.json',
                      'puppeteer/node_modules/puppeteer-core/lib/puppeteer/puppeteer-core.js', 'companion.zip')) {
  if (!(Test-Path -LiteralPath (Join-Path $inputs $member) -PathType Leaf)) {
    throw "Required installed Chrome input is missing: $member."
  }
}

$local = [Environment]::GetFolderPath('LocalApplicationData')
$data = Join-Path $local 'com.ejupilabs.kareero'
$roaming = Join-Path ([Environment]::GetFolderPath('ApplicationData')) 'com.ejupilabs.kareero'
if ((Test-Path -LiteralPath $data) -or (Test-Path -LiteralPath $roaming)) {
  throw 'The runner app profile must be unused.'
}
if (git status --porcelain --untracked-files=all) { throw 'The QA checkout must be clean.' }
git merge-base --is-ancestor $SourceRevision HEAD
$qaRevision = (git rev-parse HEAD).Trim()

function Read-Json([string]$Path) {
  Get-Content -Raw -LiteralPath $Path | ConvertFrom-Json -AsHashtable
}
function Digest([string]$Path) {
  (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}
function Confirm-Binary([string]$Path, $Pin) {
  if ((Get-Item -LiteralPath $Path).Length -ne $Pin.bytes -or (Digest $Path) -cne $Pin.sha256) {
    throw 'Installed binary does not match the reviewed package.'
  }
}

$receipt = Read-Json (Join-Path $package 'package-receipt.json')
$manifestPath = Join-Path $package 'release.json'
$manifest = Read-Json $manifestPath
if ($receipt.schema -cne 'hosted-windows-package-v1' -or $receipt.sourceRevision -cne $SourceRevision -or
    $receipt.builderRevision -cne $SourceRevision -or $receipt.carrierRevision -cne $CarrierRevision -or
    $receipt.installedSmoke -cne 'passed' -or $receipt.integrationChecks -cne 'passed' -or $receipt.signing -cne 'unsigned' -or
    $manifest.format -ne 1 -or $manifest.revision -cne $SourceRevision -or $manifest.platform -cne 'windows-arm64' -or
    $manifest.productVersion -cnotmatch '^[0-9]+\.[0-9]+\.[0-9]+\z') {
  throw 'Package provenance differs from the reviewed inputs.'
}
$archiveName = "Kareero-$($manifest.productVersion)-windows-arm64-$($SourceRevision.Substring(0,12)).zip"
$expectedFiles = @($archiveName, 'release.json', 'archive.sha256', 'package-receipt.json')
$files = @(Get-ChildItem -LiteralPath $package -Force)
if ($files.Count -ne $expectedFiles.Count -or (Compare-Object $expectedFiles $files.Name -CaseSensitive) -or
    @($files | Where-Object { $_.PSIsContainer -or ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) }).Count) {
  throw 'The downloaded product artifact must contain exactly four regular files.'
}
$archive = Join-Path $package $archiveName
$archiveSha = Digest $archive
if ($receipt.archive -cne $archiveName -or $archiveSha -cne $receipt.sha256 -or
    (Get-Content -Raw -LiteralPath (Join-Path $package 'archive.sha256')).Trim() -cne "$archiveSha  $archiveName" -or
    (Digest $manifestPath) -cne $receipt.manifestSha256) {
  throw 'Package digest or manifest sidecar mismatch.'
}

$nonce = [guid]::NewGuid().ToString('N')
$stage = Join-Path $temp "kareero-installed-qa-$nonce"
$installRoot = Join-Path $local "KareeroPackageTest-$nonce"
$seeder = Join-Path $inputs 'kareero_lib.exe'
if ((Test-Path -LiteralPath $installRoot) -or (Test-Path -LiteralPath $seeder)) {
  throw 'Use an empty QA installation and a fresh seeder destination.'
}
$zip = [IO.Compression.ZipFile]::OpenRead($archive)
try {
  $members = @($zip.Entries | ForEach-Object FullName)
  $expected = @('Installation.txt', 'Kareero Setup.exe', 'payload/kareero.exe',
                'payload/kareero-cli.exe', 'release.json')
  if ($members.Count -ne $expected.Count -or (Compare-Object $expected $members -CaseSensitive)) {
    throw 'Unexpected installation package members.'
  }
} finally { $zip.Dispose() }
Expand-Archive -LiteralPath $archive -DestinationPath $stage
if ((Digest (Join-Path $stage 'release.json')) -cne $receipt.manifestSha256) {
  throw 'Embedded manifest differs from the verified sidecar.'
}
$setup = Join-Path $stage 'Kareero Setup.exe'
Confirm-Binary $setup $receipt.setup
Confirm-Binary (Join-Path $stage 'payload/kareero.exe') $manifest.desktop
Confirm-Binary (Join-Path $stage 'payload/kareero-cli.exe') $manifest.cli

$seederSha = $null
if (!$PairingOnly) {
  # The only native build in reader mode is the libtest executable. Setup always uses the original ZIP.
  $env:RUSTUP_TOOLCHAIN = '1.96.0'
  npm.cmd ci --no-audit --no-fund | Out-Host
  npm.cmd run build | Out-Host
  $target = Join-Path $temp "kareero-reader-seeder-$nonce"
  $cargoArgs = @('test', '--manifest-path', 'src-tauri/Cargo.toml', '--locked', '-p', 'kareero',
                 '--lib', '--no-run', '--target-dir', $target, '--message-format=json-render-diagnostics')
  Write-Host '[chrome-qa] seeder_build start'
  $cargoMessages = @(& cargo @cargoArgs)
  Write-Host '[chrome-qa] seeder_selection start'
  $executables = @($cargoMessages | ForEach-Object {
    $message = $_ | ConvertFrom-Json
    if ($message.reason -ceq 'compiler-artifact' -and $message.target.name -ceq 'kareero_lib' -and
        $message.profile.test -and $message.executable) { $message.executable }
  })
  if ($executables.Count -ne 1) { throw 'Expected one kareero_lib test executable from Cargo.' }
  Copy-Item -LiteralPath $executables[0] -Destination $seeder
  $seederSha = Digest $seeder
  Write-Host '[chrome-qa] seeder_selection complete'
}

$fixtureTrustCleanup = 'NOT_RUN'
$driverConfigCleanup = 'NOT_RUN'
$setupVerification = 'NOT_RUN'
try {
  $installed = Invoke-ChromeQaProcess -File $setup -Arguments @('install', '--root', $installRoot) -Phase 'setup' `
    -TimeoutMilliseconds 90000 | ConvertFrom-Json -AsHashtable
  if ($installed.state -cne 'ready' -or $installed.revision -cne $SourceRevision -or $installed.applicationData -ine $data -or
      $installed.cli -ine (Join-Path $installRoot 'kareero-cli.exe') -or
      $installed.desktop -ine (Join-Path $installRoot 'Kareero.exe')) { throw 'Setup installed an unexpected program or profile.' }
  $release = Join-Path $installRoot "releases/$SourceRevision"
  Confirm-Binary (Join-Path $release 'kareero.exe') $manifest.desktop
  Confirm-Binary (Join-Path $release 'kareero-cli.exe') $manifest.cli
  $setupVerification = 'PASS'
  Write-Host '[chrome-qa] setup_verification complete'

  $runDriver = {
    $configArgs = @{ InputRoot = $inputs }
    if ($PairingOnly) { $configArgs['PairingOnly'] = $true }
    else {
      $configArgs['SeederSha256'] = $seederSha
      if ($HostChannelOnly) { $configArgs['HostChannelOnly'] = $true }
    }
    $config = & (Join-Path $fixtureScripts 'prepare-installed-chrome-config.ps1') @configArgs
    Invoke-ChromeQaDriverConfig -Config $config -CleanupStatus ([ref]$driverConfigCleanup) -Action {
      $browserArgs = @{ InstalledRoot = $installRoot; SourceRevision = $SourceRevision; ArchiveSha256 = $archiveSha }
      & (Join-Path $fixtureScripts 'installed-chrome-reader.ps1') @browserArgs
    }
  }
  $browserOutput = if ($PairingOnly -or $HostChannelOnly) { & $runDriver }
  else {
    & (Join-Path $fixtureScripts 'invoke-with-chrome-fixture-trust.ps1') `
      -InputRoot $inputs -CleanupStatus ([ref]$fixtureTrustCleanup) -Action $runDriver
  }
  $browser = ConvertFrom-ChromeQaJson $browserOutput
} catch [TimeoutException] {
  $reason = $_.Exception.Message
  if ($reason -cnotin @('setup_timeout', 'fixture_trust_add_timeout', 'fixture_tls_timeout',
                       'seeder_verification_timeout')) { throw }
  $browser = New-ChromeQaReceipt $SourceRevision $archiveSha $reason
}
if ($browser -isnot [System.Collections.IDictionary] -or $browser.schema -cne 'installed-chrome-reader-v1' -or
    $browser.sourceRevision -cne $SourceRevision -or
    $browser.archiveSha256 -cne $archiveSha) { throw 'Chrome receipt is not bound to the installed package.' }
$outcome = Get-ChromeQaOutcome $browser $fixtureTrustCleanup $driverConfigCleanup -PairingOnly:$PairingOnly -HostChannelOnly:$HostChannelOnly
$report = @{
  qaRevision = $qaRevision
  qualification = if ($PairingOnly) { 'pairing' } elseif ($HostChannelOnly) { 'host_channel' } else { 'reader' }
  outcome = $outcome
  setupVerification = $setupVerification
  fixtureTrustCleanup = $fixtureTrustCleanup
  driverConfigCleanup = $driverConfigCleanup
  browser = $browser
}
if ($seederSha) { $report['seederSha256'] = $seederSha }
$report | ConvertTo-Json -Compress -Depth 6
if ($outcome -ceq 'FAIL') { exit 1 }
