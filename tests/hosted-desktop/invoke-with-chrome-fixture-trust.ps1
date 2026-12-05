using namespace System.Security.Cryptography
using namespace System.Security.Cryptography.X509Certificates

[CmdletBinding()]
param(
  [Parameter(Mandatory)][string]$InputRoot,
  [Parameter(Mandatory)][scriptblock]$Action,
  [Parameter(Mandatory)][ref]$CleanupStatus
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
. (Join-Path $PSScriptRoot 'chrome-qa-process.ps1')

function Confirm-FixtureTls([X509Certificate2]$Certificate) {
  $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
  $client = [Net.Sockets.TcpClient]::new()
  $deadline = [Threading.CancellationTokenSource]::new(10000)
  $server = $null
  $clientTls = $null
  $serverTls = $null
  try {
    $listener.Start()
    [void]$client.ConnectAsync([Net.IPAddress]::Loopback, $listener.LocalEndpoint.Port).WaitAsync($deadline.Token).GetAwaiter().GetResult()
    $server = $listener.AcceptTcpClientAsync().WaitAsync($deadline.Token).GetAwaiter().GetResult()
    $serverTls = [Net.Security.SslStream]::new($server.GetStream(), $false)
    $clientTls = [Net.Security.SslStream]::new($client.GetStream(), $false)
    $handshakes = [Threading.Tasks.Task]::WhenAll([Threading.Tasks.Task[]]@(
      $serverTls.AuthenticateAsServerAsync($Certificate),
      $clientTls.AuthenticateAsClientAsync('workshop.example')
    ))
    [void]$handshakes.WaitAsync($deadline.Token).GetAwaiter().GetResult()
    if (!$clientTls.IsAuthenticated -or $clientTls.RemoteCertificate.GetCertHashString() -cne $Certificate.Thumbprint) {
      throw 'Fixture TLS peer validation failed.'
    }
  } catch [OperationCanceledException] {
    throw [TimeoutException]::new('fixture_tls_timeout')
  } finally {
    if ($clientTls) { $clientTls.Dispose() }
    if ($serverTls) { $serverTls.Dispose() }
    if ($server) { $server.Dispose() }
    $client.Dispose()
    $listener.Stop()
    $deadline.Dispose()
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
$issuerPath = Join-Path $root.FullName 'fixture-issuer.pem'
if ((Test-Path -LiteralPath $certPath) -or (Test-Path -LiteralPath $keyPath) -or (Test-Path -LiteralPath $issuerPath)) {
  throw 'Fixture PEM destinations already exist.'
}
Write-Host '[chrome-qa] fixture_tls start'
$store = [X509Store]::new([StoreName]::Root, [StoreLocation]::CurrentUser)
$caKey = [RSA]::Create(2048)
$leafKey = [RSA]::Create(2048)
$issuer = $null
$leaf = $null
$leafWithKey = $null
$ownsIssuer = $false
$ownsCert = $false
$ownsKey = $false
$issuerCleanup = 'NOT_RUN'
try {
  $now = [DateTimeOffset]::UtcNow
  $padding = [RSASignaturePadding]::Pkcs1
  $algorithm = [HashAlgorithmName]::SHA256
  $id = [guid]::NewGuid().ToString('N')
  $caRequest = [CertificateRequest]::new("CN=Kareero synthetic QA $id", $caKey, $algorithm, $padding)
  $caRequest.CertificateExtensions.Add([X509BasicConstraintsExtension]::new($true, $true, 0, $true))
  $caRequest.CertificateExtensions.Add([X509KeyUsageExtension]::new([X509KeyUsageFlags]::KeyCertSign, $true))
  $issuer = $caRequest.CreateSelfSigned($now.AddMinutes(-5), $now.AddHours(2))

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

  $store.Open([OpenFlags]::ReadOnly)
  $thumbprint = $issuer.Thumbprint
  if ($store.Certificates.Find([X509FindType]::FindByThumbprint, $thumbprint, $false).Count) {
    throw 'The generated fixture issuer unexpectedly exists.'
  }
  $store.Close()
  Write-FixturePem $issuerPath ($issuer.ExportCertificatePem()) ([ref]$ownsIssuer)
  $shell = Join-Path $PSHOME 'pwsh.exe'
  $issuerArgs = @('-NoLogo', '-NoProfile', '-File', (Join-Path $PSScriptRoot 'update-chrome-fixture-issuer.ps1'),
                  '-IssuerPath', $issuerPath, '-Thumbprint', $thumbprint, '-Operation')
  Invoke-ChromeQaIssuerScope -File $shell -Arguments $issuerArgs -IssuerCleanupStatus ([ref]$issuerCleanup) -OnTrusted {
    Confirm-FixtureTls $leafWithKey
    Write-FixturePem $certPath ($leaf.ExportCertificatePem()) ([ref]$ownsCert)
    Write-FixturePem $keyPath ($leafKey.ExportPkcs8PrivateKeyPem()) ([ref]$ownsKey)
    Write-Host '[chrome-qa] fixture_tls complete'
    & $Action
  }
} finally {
  $cleanupFailed = $issuerCleanup -ceq 'INCOMPLETE'
  foreach ($owned in @(@{created = $ownsKey; path = $keyPath}, @{created = $ownsCert; path = $certPath},
                       @{created = $ownsIssuer; path = $issuerPath})) {
    if ($owned.created) {
      try { Remove-Item -LiteralPath $owned.path -Force } catch { $cleanupFailed = $true }
      if (Test-Path -LiteralPath $owned.path) { $cleanupFailed = $true }
    }
  }
  foreach ($disposable in @($leafWithKey, $leaf, $issuer, $caKey, $leafKey, $store)) {
    if ($disposable) { $disposable.Dispose() }
  }
  $CleanupStatus.Value = if ($cleanupFailed) { 'INCOMPLETE' } else { 'PASS' }
  Write-Host "[chrome-qa] fixture_tls_cleanup $($CleanupStatus.Value)"
}
