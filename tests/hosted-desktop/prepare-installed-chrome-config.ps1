[CmdletBinding()]
param(
  [Parameter(Mandatory)][string]$InputRoot,
  [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{64}\z')][string]$SeederSha256
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or $env:RUNNER_ARCH -cne 'ARM64' -or !$env:RUNNER_TEMP) {
  throw 'Disposable hosted Windows ARM64 required.'
}

$temp = (Resolve-Path -LiteralPath $env:RUNNER_TEMP).Path
$root = Get-Item -LiteralPath $InputRoot
$relative = [IO.Path]::GetRelativePath($temp, $root.FullName)
if (!$root.PSIsContainer -or ($root.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
    $relative -eq '.' -or $relative -eq '..' -or $relative.StartsWith('..\') -or
    [IO.Path]::IsPathRooted($relative)) {
  throw 'QA inputs must be in a dedicated directory inside runner temporary storage.'
}

function Require-Input([string]$Name, [string]$Sha256) {
  $item = Get-Item -LiteralPath (Join-Path $root.FullName $Name)
  if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw "Invalid QA input $Name."
  }
  if ($Sha256 -and (Get-FileHash -LiteralPath $item.FullName).Hash.ToLowerInvariant() -cne $Sha256) {
    throw "QA input digest mismatch for $Name."
  }
  $item.FullName
}

$chromeSha = 'e9cd3956ba93f37bd2f552cedd16ebcb9ef2d2260bae3ab22015aa51f25665f8'
$puppeteerSha = '059b251260c5499581d308029e4a207102624d35f1390b6b0fdad6563f5d186d'
$lockSha = '146aa385d5ab2014b46fa5e62d4650f38b58072a39244333ba8e76d81b5cf44e'
$companionSha = 'c12d791ffec8c934fcacef4f72f901b16cbab0dc81cfc7601a27a611e2e690a8'
$chrome = Require-Input 'chrome-win64/chrome.exe' $chromeSha
[void](Require-Input 'puppeteer/package-lock.json' $lockSha)
$puppeteer = Require-Input 'puppeteer/node_modules/puppeteer-core/lib/puppeteer/puppeteer-core.js' $puppeteerSha
$companion = Require-Input 'companion.zip' $companionSha
$seeder = Require-Input 'kareero_lib.exe' $SeederSha256
$tlsCert = Require-Input 'fixture-cert.pem'
$tlsKey = Require-Input 'fixture-key.pem'

$machine = [System.IO.BinaryReader]::new([IO.File]::OpenRead($seeder))
try {
  if ($machine.ReadUInt16() -ne 0x5A4D) { throw 'Seeder is not a PE file.' }
  $machine.BaseStream.Position = 60
  $offset = $machine.ReadInt32()
  if ($offset -lt 64 -or $offset -gt $machine.BaseStream.Length - 6) { throw 'Invalid seeder PE header.' }
  $machine.BaseStream.Position = $offset
  if ($machine.ReadUInt32() -ne 0x4550 -or $machine.ReadUInt16() -ne 0xAA64) {
    throw 'The test seeder must be ARM64.'
  }
} finally { $machine.Dispose() }
$test = 'campaign::retained_browser::tests::export_hosted_reader_fixture'
$listed = @(& $seeder --ignored --exact --list $test)
if (@($listed | Where-Object { $_ -ceq "${test}: test" }).Count -ne 1) {
  throw 'The exact ignored fixture exporter is unavailable.'
}

$leaf = [Security.Cryptography.X509Certificates.X509Certificate2]::CreateFromPemFile($tlsCert, $tlsKey)
$chain = [Security.Cryptography.X509Certificates.X509Chain]::new()
try {
  # This is an offline trust preflight. Chrome independently checks the HTTPS connection.
  $chain.ChainPolicy.DisableCertificateDownloads = $true
  $chain.ChainPolicy.RevocationMode = 'NoCheck'
  if ($leaf.GetNameInfo('DnsName', $false) -cne 'workshop.example' -or !$chain.Build($leaf)) {
    throw 'The runner does not trust the synthetic HTTPS fixture certificate.'
  }
} finally {
  $chain.Dispose()
  $leaf.Dispose()
}

$config = Join-Path $root.FullName ('chrome-reader-config-' + [guid]::NewGuid().ToString('N') + '.json')
@{
  version = 1
  origin = 'https://workshop.example'
  chrome = @{ path = $chrome; sha256 = $chromeSha }
  puppeteer = @{ path = $puppeteer; sha256 = $puppeteerSha }
  companionZip = $companion
  tlsCert = $tlsCert
  tlsKey = $tlsKey
  seeder = @{ path = $seeder; sha256 = $SeederSha256 }
} | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath $config -Encoding utf8NoBOM
$config
