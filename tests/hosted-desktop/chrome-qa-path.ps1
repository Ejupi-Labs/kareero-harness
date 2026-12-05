function Get-ChromeQaInputDirectory([string]$RunnerTemp, [string]$InputRoot) {
  if (![IO.Path]::IsPathFullyQualified($RunnerTemp) -or ![IO.Path]::IsPathFullyQualified($InputRoot)) {
    throw 'Fixture trust inputs must use absolute paths.'
  }
  $temp = [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetFullPath($RunnerTemp))
  $path = [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetFullPath($InputRoot))
  if ([IO.Path]::GetDirectoryName($path) -ine $temp) {
    throw 'Fixture trust inputs must be a direct child of runner temporary storage.'
  }
  foreach ($directory in @($temp, $path)) {
    $item = Get-Item -LiteralPath $directory -Force -ErrorAction Stop
    if (!$item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
      throw 'Fixture trust inputs require ordinary directories.'
    }
  }
  $item
}

function Get-ChromeQaIssuerFile([string]$RunnerTemp, [string]$InputRoot) {
  $root = Get-ChromeQaInputDirectory $RunnerTemp $InputRoot
  $file = Get-Item -LiteralPath (Join-Path $root.FullName 'fixture-issuer.pem') -Force -ErrorAction Stop
  if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw 'Fixture issuer must be an ordinary file.'
  }
  $file
}
