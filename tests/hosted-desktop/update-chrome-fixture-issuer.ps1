using namespace System.Security.Cryptography.X509Certificates

[CmdletBinding()]
param(
  [Parameter(Mandatory)][string]$IssuerPath,
  [Parameter(Mandatory)][ValidatePattern('^[0-9A-F]{40}\z')][string]$Thumbprint,
  [Parameter(Mandatory)][ValidateSet('Add', 'Remove')][string]$Operation
)

$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or $env:RUNNER_ARCH -cne 'ARM64' -or !$env:RUNNER_TEMP) {
  throw 'Disposable hosted Windows ARM64 required.'
}
$temp = (Resolve-Path -LiteralPath $env:RUNNER_TEMP).Path
$file = Get-Item -LiteralPath $IssuerPath
$relative = [IO.Path]::GetRelativePath($temp, $file.FullName)
if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
    ($file.Directory.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
    $relative -eq '..' -or $relative.StartsWith('..\') -or [IO.Path]::IsPathRooted($relative) -or
    $file.Directory.FullName -eq $temp -or $file.Name -cne 'fixture-issuer.pem') {
  throw 'Fixture issuer must be in dedicated runner temporary storage.'
}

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
