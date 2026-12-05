using namespace System.Security.Cryptography.X509Certificates

[CmdletBinding()]
param(
  [Parameter(Mandatory)][string]$InputRoot,
  [Parameter(Mandatory)][ValidatePattern('^[0-9A-F]{40}\z')][string]$Thumbprint,
  [Parameter(Mandatory)][ValidateSet('Add', 'Remove')][string]$Operation
)

$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or $env:RUNNER_ARCH -cne 'ARM64' -or !$env:RUNNER_TEMP) {
  throw 'Disposable hosted Windows ARM64 required.'
}
. (Join-Path $PSScriptRoot 'chrome-qa-path.ps1')
$file = Get-ChromeQaIssuerFile $env:RUNNER_TEMP $InputRoot

$issuer = [X509Certificate2]::CreateFromPem([IO.File]::ReadAllText($file.FullName))
$store = [X509Store]::new([StoreName]::Root, [StoreLocation]::CurrentUser)
try {
  if ($issuer.Thumbprint -cne $Thumbprint -or $issuer.HasPrivateKey -or
      $issuer.Subject -cnotmatch '^CN=Kareero synthetic QA [a-f0-9]{32}\z' -or
      $issuer.Subject -cne $issuer.Issuer) { throw 'Unexpected synthetic fixture issuer.' }
  $store.Open([OpenFlags]::ReadWrite)
  $present = $store.Certificates.Find([X509FindType]::FindByThumbprint, $Thumbprint, $false).Count
  if ($Operation -eq 'Add') {
    if ($present) { throw 'The generated fixture issuer unexpectedly exists.' }
    $store.Add($issuer)
  } else {
    if ($present) { $store.Remove($issuer) }
    if ($store.Certificates.Find([X509FindType]::FindByThumbprint, $Thumbprint, $false).Count) {
      throw 'Fixture issuer is still present.'
    }
  }
} finally {
  $store.Dispose()
  $issuer.Dispose()
}
