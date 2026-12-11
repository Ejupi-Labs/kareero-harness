[CmdletBinding(DefaultParameterSetName = 'Hosted')]
param(
    [Parameter(Mandatory)][string]$PackageDirectory,
    [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{40}$')][string]$SourceRevision,
    [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{40}$')][string]$CarrierRevision,
    [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{64}$')][string]$ArchiveSha256,
    [Parameter(Mandatory, ParameterSetName = 'Hosted')][string]$EvidenceDirectory,
    [Parameter(ParameterSetName = 'Hosted')][switch]$SetupOnly,
    [Parameter(Mandatory, ParameterSetName = 'Inspect')][switch]$VerifyOnly,
    [hashtable]$OrdinaryLaunch
)

# The hosted carrier verifies the successful run/artifact and its outer digest
# before supplying the four files and the independently read inner ZIP digest.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$ArchiveSha256 = $ArchiveSha256.ToLowerInvariant()

# Opt-in callbacks keep the hosted ordinary-user measurement under its own deadline and process environment.
function Reject-StockArchive([string]$Message) {
    if ($OrdinaryLaunch) { throw [IO.InvalidDataException]::new($Message) }
    throw $Message
}

function Confirm-Member($Entry, $Pin) {
    if ($Entry.Length -ne $Pin.bytes -or $Entry.Length -lt 70 -or $Entry.Length -gt 150MB -or
        $Pin.sha256 -cnotmatch '^[a-f0-9]{64}$') { Reject-StockArchive 'Unexpected program length or digest.' }
    $stream = $Entry.Open()
    try {
        if ($OrdinaryLaunch) {
            $digest = Get-OrdinaryStreamDigest $stream $OrdinaryLaunch.files.deadline
        } else {
            $digest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream)).ToLowerInvariant()
        }
    } finally { $stream.Dispose() }
    if ($digest -cne $Pin.sha256) { Reject-StockArchive 'Archive program digest mismatch.' }
    $reader = [IO.BinaryReader]::new($Entry.Open())
    try {
        $header = $reader.ReadBytes(64)
        if ($header.Length -ne 64 -or [BitConverter]::ToUInt16($header, 0) -ne 0x5a4d) { Reject-StockArchive 'Expected a PE program.' }
        $offset = [BitConverter]::ToUInt32($header, 60)
        if ($offset -lt 64 -or $offset -gt [Math]::Min(65536, $Entry.Length - 6) -or
            $reader.ReadBytes($offset - 64).Length -ne $offset - 64 -or
            $reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0xaa64) {
            Reject-StockArchive 'Expected an ARM64 PE program.'
        }
    } finally { $reader.Dispose() }
    if ($OrdinaryLaunch) { Assert-OrdinaryTime $OrdinaryLaunch.files.deadline }
}

function Confirm-InstalledFile([string]$Path, [string]$Digest) {
    if ($OrdinaryLaunch) {
        & $OrdinaryLaunch.confirmInstalled $Path $Digest
        return
    }
    $actual = (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash
    if ($actual -ine $Digest) { throw 'Installed file digest mismatch.' }
}

function Invoke-VerifiedSetup(
    [string]$Program,
    [ValidateSet('install','status')][string]$Operation,
    [string]$Evidence,
    [int]$TimeoutMs = 45000
) {
    if ($OrdinaryLaunch) {
        return & $OrdinaryLaunch.invokeSetup $Program $Operation $report
    }
    $stdout = Join-Path $Evidence "setup-$Operation.stdout"
    $processArgs = @{
        FilePath = $Program
        ArgumentList = $Operation
        WorkingDirectory = [IO.Path]::GetDirectoryName($Program)
        RedirectStandardOutput = $stdout
        RedirectStandardError = (Join-Path $Evidence "setup-$Operation.stderr")
        WindowStyle = 'Hidden'
        PassThru = $true
    }
    $process = Start-Process @processArgs
    try {
        if (!$process.WaitForExit($TimeoutMs)) {
            if (!$process.HasExited) { $process.Kill() }
            if (!$process.WaitForExit(5000)) { throw 'Setup process termination was not observed.' }
            throw 'Setup exceeded the operation deadline.'
        }
        if ($process.ExitCode -ne 0) { throw 'Setup did not complete successfully.' }
        Get-Content -Raw -LiteralPath $stdout | ConvertFrom-Json -AsHashtable
    } finally { $process.Dispose() }
}

if (!$VerifyOnly -and (
    [Environment]::OSVersion.Platform -ne 'Win32NT' -or
    [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'Arm64' -or
    $env:GITHUB_REPOSITORY -cne 'Ejupi-Labs/kareero-harness' -or $env:GITHUB_ACTIONS -cne 'true' -or
    $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or $env:RUNNER_OS -cne 'Windows' -or $env:RUNNER_ARCH -cne 'ARM64'
)) { throw 'Installation requires the official disposable Windows ARM64 runner.' }

$opened = [Collections.Generic.List[IDisposable]]::new()
try {
    $items = @(Get-ChildItem -LiteralPath $PackageDirectory -Force)
    if ($OrdinaryLaunch -and $items.Count -lt 4) { throw [IO.IOException]::new() }
    if ($items.Count -ne 4 -or @($items | Where-Object {
        $_.PSIsContainer -or $_.Attributes.HasFlag([IO.FileAttributes]::ReparsePoint)
    }).Count) { Reject-StockArchive 'Expected exactly four ordinary package files.' }
    $archive = @($items | Where-Object Extension -CEQ '.zip')
    if ($archive.Count -ne 1 -or $archive[0].Length -gt 450MB) { Reject-StockArchive 'Expected one bounded Windows archive.' }

    $manifestFile = Join-Path $PackageDirectory 'release.json'
    $receiptFile = Join-Path $PackageDirectory 'package-receipt.json'
    $shaFile = Join-Path $PackageDirectory 'archive.sha256'
    $sidecarText = @{}
    foreach ($path in @($manifestFile, $receiptFile, $shaFile)) {
        if ($OrdinaryLaunch) {
            $file = & $OrdinaryLaunch.files.openFile $path $OrdinaryLaunch.files
            $opened.Add($file)
            if ($file.Length -gt 32768) { Reject-StockArchive 'Invalid package sidecar.' }
            $reader = [IO.StreamReader]::new($file, [Text.Encoding]::UTF8, $true, 1024, $true)
            try { $sidecarText[$path] = $reader.ReadToEnd() }
            finally { $reader.Dispose() }
            Assert-OrdinaryTime $OrdinaryLaunch.files.deadline
        } else {
            if ((Get-Item -LiteralPath $path).Length -gt 32768) { Reject-StockArchive 'Invalid package sidecar.' }
            $sidecarText[$path] = Get-Content -Raw -LiteralPath $path
        }
    }
    $manifest = $sidecarText[$manifestFile] | ConvertFrom-Json -AsHashtable
    $receipt = $sidecarText[$receiptFile] | ConvertFrom-Json -AsHashtable
    $archiveName = $archive[0].Name
    if ($manifest.format -ne 1 -or $manifest.revision -cne $SourceRevision -or
        $manifest.platform -cne 'windows-arm64' -or $manifest.productVersion -cnotmatch '^[0-9]+.[0-9]+.[0-9]+$' -or
        $archiveName -cne "Kareero-$($manifest.productVersion)-windows-arm64-$($SourceRevision.Substring(0,12)).zip" -or
        $receipt.schema -cne 'hosted-windows-package-v1' -or $receipt.archive -cne $archiveName -or
        $receipt.sourceRevision -cne $SourceRevision -or $receipt.builderRevision -cne $SourceRevision -or
        $receipt.carrierRevision -cne $CarrierRevision -or $receipt.sha256 -cne $ArchiveSha256 -or
        $receipt.signing -cne 'unsigned' -or $receipt.integrationChecks -cne 'passed' -or $receipt.installedSmoke -cne 'passed' -or
        $sidecarText[$shaFile].TrimEnd([char]13, [char]10) -cne "$ArchiveSha256  $archiveName") {
        Reject-StockArchive 'Package manifest, receipt or carrier provenance mismatch.'
    }
    if ($OrdinaryLaunch) {
        $archiveBytes = & $OrdinaryLaunch.files.openFile $archive[0].FullName $OrdinaryLaunch.files
        $opened.Add($archiveBytes)
        if ($archiveBytes.Length -gt 450MB -or
            (Get-OrdinaryStreamDigest $archiveBytes $OrdinaryLaunch.files.deadline) -cne $ArchiveSha256 -or
            (Get-OrdinaryStreamDigest $opened[0] $OrdinaryLaunch.files.deadline) -cne $receipt.manifestSha256) {
            Reject-StockArchive 'Archive or manifest digest mismatch.'
        }
        $zip = [IO.Compression.ZipArchive]::new($archiveBytes, 'Read', $true)
    } else {
        Confirm-InstalledFile $archive[0].FullName $ArchiveSha256
        Confirm-InstalledFile $manifestFile $receipt.manifestSha256
        $zip = [IO.Compression.ZipFile]::OpenRead($archive[0].FullName)
    }
    $opened.Add($zip)

    $expected = @('Installation.txt', 'Kareero Setup.exe', 'payload/kareero.exe', 'payload/kareero-cli.exe', 'release.json')
    if ($zip.Entries.Count -ne $expected.Count -or (Compare-Object $expected @($zip.Entries.FullName) -CaseSensitive)) {
        Reject-StockArchive 'Unexpected distribution member names.'
    }
    $embedded = $zip.GetEntry('release.json')
    $manifestLength = if ($OrdinaryLaunch) { $opened[0].Length } else { (Get-Item -LiteralPath $manifestFile).Length }
    if ($embedded.Length -ne $manifestLength) { Reject-StockArchive 'Embedded manifest length mismatch.' }
    $stream = $embedded.Open()
    try {
        if ($OrdinaryLaunch) {
            $digest = Get-OrdinaryStreamDigest $stream $OrdinaryLaunch.files.deadline
        } else {
            $digest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream)).ToLowerInvariant()
        }
        if ($digest -cne $receipt.manifestSha256) { Reject-StockArchive 'Embedded manifest digest mismatch.' }
    } finally { $stream.Dispose() }

    Confirm-Member $zip.GetEntry('Kareero Setup.exe') $receipt.setup
    Confirm-Member $zip.GetEntry('payload/kareero.exe') $manifest.desktop
    Confirm-Member $zip.GetEntry('payload/kareero-cli.exe') $manifest.cli

    $report = [ordered]@{
        schema = 'stock-windows-document-import-adapter-v1'
        sourceRevision = $SourceRevision; carrierRevision = $CarrierRevision; archiveSha256 = $ArchiveSha256
        manifestSha256 = $receipt.manifestSha256; setupSha256 = $receipt.setup.sha256
        desktopSha256 = $manifest.desktop.sha256; cliSha256 = $manifest.cli.sha256
        archiveIntegrity = 'PASS'; defaultInstallation = 'NOT_RUN'; documentImport = 'NOT_RUN'
    }
    if ($OrdinaryLaunch) { $report.productVersion = $manifest.productVersion }
    if ($VerifyOnly) { $report | ConvertTo-Json -Compress; return }
    if ($OrdinaryLaunch) {
        if (!$SetupOnly -or [IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($EvidenceDirectory)) -ine $OrdinaryLaunch.staging) {
            throw 'Ordinary launch requires a new Setup-only staging directory.'
        }
        Assert-OrdinaryTime $OrdinaryLaunch.files.deadline
        & $OrdinaryLaunch.files.createDirectory $EvidenceDirectory $OrdinaryLaunch.files
        Assert-OrdinaryTime $OrdinaryLaunch.files.deadline
        & $OrdinaryLaunch.files.expand $zip (Join-Path $EvidenceDirectory 'unpacked') $OrdinaryLaunch.files
    }
} finally {
    for ($index = $opened.Count - 1; $index -ge 0; $index--) { $opened[$index].Dispose() }
}

$evidence = [IO.Path]::GetFullPath($EvidenceDirectory)
$temp = if ($OrdinaryLaunch) { $OrdinaryLaunch.staging }
        else { (Resolve-Path -LiteralPath $env:RUNNER_TEMP).Path }
if ([IO.Path]::GetDirectoryName($evidence) -ine $temp -or
    (!$OrdinaryLaunch -and (Test-Path -LiteralPath $evidence))) {
    throw 'Expected a new evidence directory directly under the runner temporary directory.'
}
$local = if ($OrdinaryLaunch) { $OrdinaryLaunch.localPath }
         else { [Environment]::GetFolderPath('LocalApplicationData') }
$installedRoot = Join-Path $local 'Programs/Kareero'
$profile = Join-Path $local 'com.ejupilabs.kareero'
if (!$local -or (!$OrdinaryLaunch -and
    ((Test-Path -LiteralPath $installedRoot) -or (Test-Path -LiteralPath $profile)))) {
    throw 'Default installation and application-data roots must be absent.'
}
if (!$OrdinaryLaunch) { [void][IO.Directory]::CreateDirectory($evidence) }
$reportPath = Join-Path $evidence 'archive-qualification.json'
try {
    $report.defaultInstallation = 'INCOMPLETE'
    $unpacked = Join-Path $evidence 'unpacked'
    if (!$OrdinaryLaunch) { [IO.Compression.ZipFile]::ExtractToDirectory($archive[0].FullName, $unpacked) }
    $setup = Join-Path $unpacked 'Kareero Setup.exe'
    if (!$OrdinaryLaunch) { Confirm-InstalledFile $setup $receipt.setup.sha256 }
    $report.stage = 'setup_install'
    $installed = Invoke-VerifiedSetup $setup install $evidence
    $desktop = Join-Path $installedRoot 'Kareero.exe'
    $cli = Join-Path $installedRoot 'kareero-cli.exe'
    if ($installed.state -cne 'ready' -or $installed.revision -cne $SourceRevision -or
        $installed.applicationData -ine $profile -or $installed.desktop -ine $desktop -or $installed.cli -ine $cli -or
        (!$OrdinaryLaunch -and (Test-Path -LiteralPath $profile))) { throw 'Default installed entry points or profile mismatch.' }

    $installedSetup = Join-Path $installedRoot 'Kareero Setup.exe'
    foreach ($path in @($desktop, $cli, $installedSetup)) {
        Confirm-InstalledFile $path $receipt.setup.sha256
    }
    $report.stage = 'setup_status'
    $status = Invoke-VerifiedSetup $installedSetup status $evidence
    if ($status.state -cne 'ready' -or $status.revision -cne $SourceRevision -or
        $status.applicationData -ine $profile -or $status.desktop -ine $desktop -or $status.cli -ine $cli) {
        throw 'Installed Setup status did not identify the active program pair.'
    }
    $release = Join-Path $installedRoot "releases/$SourceRevision"
    Confirm-InstalledFile (Join-Path $release 'kareero.exe') $manifest.desktop.sha256
    Confirm-InstalledFile (Join-Path $release 'kareero-cli.exe') $manifest.cli.sha256
    $report.defaultInstallation = 'PASS'
    if ($SetupOnly) {
        $report.stage = 'setup_complete'
        return
    }

    $report.documentImport = 'INCOMPLETE'
    $report.stage = 'installed_documents'
    $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    $controllerEvidence = Join-Path $evidence 'documents'
    $python = (Get-Command python -CommandType Application | Select-Object -First 1).Source
    & $python -B (Join-Path $PSScriptRoot 'run_installed_documents.py') --installed-root $installedRoot --release-manifest $manifestFile --source-revision $SourceRevision --launcher-sha256 $receipt.setup.sha256 --disposable-sid $sid --evidence $controllerEvidence > (Join-Path $evidence 'controller-output.log') 2>&1
    $report.controllerExitCode = $LASTEXITCODE
    if ($LASTEXITCODE -ne 0) { throw 'The installed document controller did not confirm the journey.' }
    $result = Get-Content -Raw -LiteralPath (Join-Path $controllerEvidence 'installed-documents.json') | ConvertFrom-Json -AsHashtable
    if ($result.outcome -cne 'PASS' -or $result.sourceRevision -cne $SourceRevision -or
        $result.desktopSha256 -cne $manifest.desktop.sha256 -or $result.cliSha256 -cne $manifest.cli.sha256 -or
        $result.launcherSha256 -cne $receipt.setup.sha256) { throw 'Installed document receipt provenance mismatch.' }
    $report.documentImport = 'PASS'
    $report.stage = 'complete'
} finally {
    $summary = $report | ConvertTo-Json -Compress
    if (!$OrdinaryLaunch) { [IO.File]::WriteAllText($reportPath, $summary) }
    Write-Output $summary
}
