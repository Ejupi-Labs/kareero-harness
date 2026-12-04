using namespace System.Security.Cryptography
using namespace System.Security.Cryptography.X509Certificates

[CmdletBinding()]
param(
  [Parameter(Mandatory)][string]$InputRoot,
  [Parameter(Mandatory)][scriptblock]$Action
)

$ErrorActionPreference = 'Stop'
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
  throw 'Fixture trust inputs must be in a dedicated directory inside runner temporary storage.'
}

function Confirm-FixtureTls([X509Certificate2]$Certificate) {
  $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
  $client = [Net.Sockets.TcpClient]::new()
  $server = $null
  $clientTls = $null
  $serverTls = $null
  try {
    $listener.Start()
    $client.Connect([Net.IPAddress]::Loopback, $listener.LocalEndpoint.Port)
    $server = $listener.AcceptTcpClient()
    $serverTls = [Net.Security.SslStream]::new($server.GetStream(), $false)
    $clientTls = [Net.Security.SslStream]::new($client.GetStream(), $false)
    $serverHandshake = $serverTls.AuthenticateAsServerAsync($Certificate)
    $limit = [TimeSpan]::FromSeconds(10)
    [void]$clientTls.AuthenticateAsClientAsync('workshop.example').WaitAsync($limit).GetAwaiter().GetResult()
    [void]$serverHandshake.WaitAsync($limit).GetAwaiter().GetResult()
    if (!$clientTls.IsAuthenticated -or $clientTls.RemoteCertificate.GetCertHashString() -cne $Certificate.Thumbprint) {
      throw 'Fixture TLS peer validation failed.'
    }
  } finally {
    if ($clientTls) { $clientTls.Dispose() }
    if ($serverTls) { $serverTls.Dispose() }
    if ($server) { $server.Dispose() }
    $client.Dispose()
    $listener.Stop()
  }
}

function Write-FixturePem([string]$Path, [string]$Content, [ref]$Created) {
  $file = [IO.File]::Open($Path, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
  $Created.Value = $true
  try {
    $bytes = [Text.Encoding]::ASCII.GetBytes($Content)
    try { $file.Write($bytes, 0, $bytes.Length) } finally { [Array]::Clear($bytes, 0, $bytes.Length) }
  } finally { $file.Dispose() }
}

$certPath = Join-Path $root.FullName 'fixture-cert.pem'
$keyPath = Join-Path $root.FullName 'fixture-key.pem'
if ((Test-Path -LiteralPath $certPath) -or (Test-Path -LiteralPath $keyPath)) {
  throw 'Fixture PEM destinations already exist.'
}
$store = [X509Store]::new([StoreName]::Root, [StoreLocation]::CurrentUser)
$caKey = [RSA]::Create(2048)
$leafKey = [RSA]::Create(2048)
$issuer = $null
$publicIssuer = $null
$leaf = $null
$leafWithKey = $null
$ownsTrust = $false
$ownsCert = $false
$ownsKey = $false
try {
  $now = [DateTimeOffset]::UtcNow
  $padding = [RSASignaturePadding]::Pkcs1
  $algorithm = [HashAlgorithmName]::SHA256
  $id = [guid]::NewGuid().ToString('N')
  $caRequest = [CertificateRequest]::new("CN=Kareero synthetic QA $id", $caKey, $algorithm, $padding)
  $caRequest.CertificateExtensions.Add([X509BasicConstraintsExtension]::new($true, $true, 0, $true))
  $caRequest.CertificateExtensions.Add([X509KeyUsageExtension]::new([X509KeyUsageFlags]::KeyCertSign, $true))
  $issuer = $caRequest.CreateSelfSigned($now.AddMinutes(-5), $now.AddHours(2))
  $publicIssuer = [X509Certificate2]::new($issuer.RawData)

  $request = [CertificateRequest]::new('CN=workshop.example', $leafKey, $algorithm, $padding)
  $names = [SubjectAlternativeNameBuilder]::new()
  $names.AddDnsName('workshop.example')
  $request.CertificateExtensions.Add($names.Build())
  $request.CertificateExtensions.Add([X509BasicConstraintsExtension]::new($false, $false, 0, $true))
  $usages = [OidCollection]::new()
  [void]$usages.Add([Oid]::new('1.3.6.1.5.5.7.3.1'))
  $request.CertificateExtensions.Add([X509EnhancedKeyUsageExtension]::new($usages, $true))
  $leaf = $request.Create($issuer, $now.AddMinutes(-5), $now.AddHours(1), [RandomNumberGenerator]::GetBytes(16))
  $leafWithKey = [RSACertificateExtensions]::CopyWithPrivateKey($leaf, $leafKey)

  $store.Open([OpenFlags]::ReadWrite)
  $thumbprint = $publicIssuer.Thumbprint
  if ($store.Certificates.Find([X509FindType]::FindByThumbprint, $thumbprint, $false).Count) {
    throw 'The generated fixture issuer unexpectedly exists.'
  }
  $ownsTrust = $true
  $store.Add($publicIssuer)
  Confirm-FixtureTls $leafWithKey
  Write-FixturePem $certPath ($leaf.ExportCertificatePem()) ([ref]$ownsCert)
  Write-FixturePem $keyPath ($leafKey.ExportPkcs8PrivateKeyPem()) ([ref]$ownsKey)
  & $Action
} finally {
  $cleanupFailed = $false
  if ($ownsTrust) {
    try {
      $store.Remove($publicIssuer)
      if ($store.Certificates.Find([X509FindType]::FindByThumbprint, $thumbprint, $false).Count) {
        $cleanupFailed = $true
      }
    } catch { $cleanupFailed = $true }
  }
  foreach ($owned in @(@{created = $ownsKey; path = $keyPath}, @{created = $ownsCert; path = $certPath})) {
    if ($owned.created) {
      try { Remove-Item -LiteralPath $owned.path -Force } catch { $cleanupFailed = $true }
      if (Test-Path -LiteralPath $owned.path) { $cleanupFailed = $true }
    }
  }
  foreach ($disposable in @($leafWithKey, $leaf, $publicIssuer, $issuer, $caKey, $leafKey, $store)) {
    if ($disposable) { $disposable.Dispose() }
  }
  if ($cleanupFailed) { throw 'Fixture trust cleanup could not be verified.' }
}
