[CmdletBinding(DefaultParameterSetName = 'Reader')]
param(
  [Parameter(Mandatory)][string]$InputRoot,
  [Parameter(Mandatory, ParameterSetName = 'Reader')]
  [Parameter(Mandatory, ParameterSetName = 'HostChannel')]
  [ValidatePattern('^[a-f0-9]{64}\z')][string]$SeederSha256,
  [Parameter(Mandatory, ParameterSetName = 'Pairing')][switch]$PairingOnly,
  [Parameter(Mandatory, ParameterSetName = 'HostChannel')][switch]$HostChannelOnly
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or $env:RUNNER_ARCH -cne 'ARM64' -or !$env:RUNNER_TEMP) {
  throw 'Disposable hosted Windows ARM64 required.'
}
. (Join-Path $PSScriptRoot 'chrome-qa-process.ps1')
. (Join-Path $PSScriptRoot 'chrome-qa-path.ps1')
$root = Get-ChromeQaInputDirectory $env:RUNNER_TEMP $InputRoot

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
$companionSha = 'b98de439ed17074dbdcb068a382ee31d288379d8fa82d76a0cc1511dde7ee93f'
$chrome = Require-Input 'chrome-win64/chrome.exe' $chromeSha
[void](Require-Input 'puppeteer/package-lock.json' $lockSha)
$puppeteer = Require-Input 'puppeteer/node_modules/puppeteer-core/lib/puppeteer/puppeteer-core.js' $puppeteerSha
$companion = Require-Input 'companion.zip' $companionSha
$contents = @{
  version = 1
  chrome = @{ path = $chrome; sha256 = $chromeSha }
  puppeteer = @{ path = $puppeteer; sha256 = $puppeteerSha }
  companionZip = $companion
}
if ($PSCmdlet.ParameterSetName -ceq 'Pairing') {
  $contents['qualification'] = 'pairing'
} else {
  $seeder = Require-Input 'kareero_lib.exe' $SeederSha256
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
  $listing = Invoke-ChromeQaProcess -File $seeder -Arguments @('--ignored', '--exact', '--list', $test) `
    -Phase 'seeder_verification' -TimeoutMilliseconds 15000
  $listed = $listing -split '\r?\n'
  if (@($listed | Where-Object { $_ -ceq "${test}: test" }).Count -ne 1) {
    throw 'The exact ignored fixture exporter is unavailable.'
  }

  $contents['origin'] = 'https://workshop.example'
  $contents['seeder'] = @{ path = $seeder; sha256 = $SeederSha256 }
  if ($PSCmdlet.ParameterSetName -ceq 'HostChannel') {
    $contents['qualification'] = 'host_channel'
  } else {
    $tlsCert = Require-Input 'fixture-cert.pem'
    $tlsKey = Require-Input 'fixture-key.pem'
    $leaf = [Security.Cryptography.X509Certificates.X509Certificate2]::CreateFromPemFile($tlsCert, $tlsKey)
    try {
      if ($leaf.GetNameInfo('DnsName', $false) -cne 'workshop.example') {
        throw 'The fixture certificate does not name the synthetic origin.'
      }
    } finally { $leaf.Dispose() }
    $contents['tlsCert'] = $tlsCert
    $contents['tlsKey'] = $tlsKey
  }
}

$config = Join-Path $root.FullName ('chrome-reader-config-' + [guid]::NewGuid().ToString('N') + '.json')
$contents | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath $config -Encoding utf8NoBOM
$config
