[CmdletBinding()]
param([switch]$Stage)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

# Each driver and Companion pair was reviewed against one installed product.
$fixtures = @{
  '6add65d53a5c334eaec46a7659473896bd846628' = @{
    qa_revision = 'c4f7c51529dc788bb70e73a654c2386ebf3e9e3f'
    qa_tree = '22da3bf25f84682e8d57623235673e72a195ea82'
    companion_revision = '773b16cfe8128c2d4133d0a33ef9aa014706514f'
    companion_tree = 'c62af83fc917eeda2f935751f8375cbd4fd6a889'
    companion_sha256 = '59d5d4f60933a11faeb9bc10cf812968753bd1ec5c1a9fe913e1f29e2bc6677f'
    companion_kind = 'approved-reader'
  }
  'dad07feedb547dddd882eeafd1c6bc0eadc4a7b4' = @{
    qa_revision = 'be7d77c8c6c2273e26f25d772381a92161f8acd4'
    qa_tree = '8b9ed43b00554b08795293571711c2d95fcae262'
    companion_revision = '1f69c785ff1e90c9923e1319f5a1bf1b32303d28'
    companion_tree = '1f34b5aa54445bb7baf67aeeeccdc356f87abf9b'
    companion_sha256 = 'b98de439ed17074dbdcb068a382ee31d288379d8fa82d76a0cc1511dde7ee93f'
    companion_kind = 'browser-session'
  }
}
$fixture = $null
if ($env:PACKAGE_REVISION -cmatch '^[a-f0-9]{40}\z') {
  $fixture = $fixtures[$env:PACKAGE_REVISION]
}
if (!$fixture) {
  throw 'Select one of the reviewed installed Chrome package and fixture combinations.'
}
if (!$Stage) {
  foreach ($name in @('qa_revision', 'companion_revision')) {
    "$name=$($fixture[$name])" >> $env:GITHUB_OUTPUT
  }
  return
}

if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:RUNNER_OS -cne 'Windows' -or $env:RUNNER_ARCH -cne 'ARM64' -or
    (git -C qa-source rev-parse HEAD).Trim() -cne $fixture.qa_revision -or
    (git -C qa-source rev-parse 'HEAD^{tree}').Trim() -cne $fixture.qa_tree -or
    (git -C carrier-inputs rev-parse HEAD).Trim() -cne $env:GITHUB_SHA -or
    (git -C companion-source rev-parse HEAD).Trim() -cne $fixture.companion_revision -or
    (git -C companion-source rev-parse 'HEAD^{tree}').Trim() -cne $fixture.companion_tree -or
    (git -C qa-source status --porcelain --untracked-files=all) -or
    (git -C carrier-inputs status --porcelain --untracked-files=all) -or
    (git -C companion-source status --porcelain --untracked-files=all)) {
  throw 'The reviewed browser inputs or QA checkout changed.'
}
git -C qa-source merge-base --is-ancestor $env:PACKAGE_REVISION HEAD

$inputs = Join-Path $env:RUNNER_TEMP 'installed-chrome-inputs'
[void](New-Item -ItemType Directory -Path $inputs)
$chrome = Join-Path $inputs 'chrome-win64.zip'
$chromeOrigin = 'https://storage.googleapis.com/chrome-for-testing-public/151.0.7922.47/win64/chrome-win64.zip'
curl.exe --fail --silent --show-error --location --max-time 180 --output $chrome $chromeOrigin
if ((Get-FileHash -LiteralPath $chrome).Hash.ToLowerInvariant() -cne 'fc77bb98b550b7da23b14edfa282b59a022e7fdb075ac7625d2a5152ceb22396') {
  throw 'Chrome for Testing archive digest mismatch.'
}
Expand-Archive -LiteralPath $chrome -DestinationPath $inputs
$dependencies = Join-Path $inputs 'puppeteer'
Copy-Item -LiteralPath 'carrier-inputs/tests/hosted-desktop/archive-browser-inputs' -Destination $dependencies -Recurse
if ((Get-FileHash -LiteralPath (Join-Path $dependencies 'package-lock.json')).Hash.ToLowerInvariant() -cne
    '146aa385d5ab2014b46fa5e62d4650f38b58072a39244333ba8e76d81b5cf44e') {
  throw 'Puppeteer lock digest mismatch.'
}
npm.cmd ci --prefix $dependencies --ignore-scripts --no-audit --no-fund

$companion = Join-Path $inputs 'companion.zip'
if ($fixture.companion_kind -ceq 'approved-reader') {
  python -B companion-source/verification/approved-listing-reader/package.py $companion --expected-sha256 $fixture.companion_sha256
} else {
  $built = @(& ./companion-source/tools/package.ps1 -OutputDirectory (Join-Path $inputs 'companion-build') -BrowserSession)
  if ($built.Count -ne 1) { throw 'Expected one Companion package.' }
  Copy-Item -LiteralPath $built[0] -Destination $companion
}
if ((Get-FileHash -LiteralPath $companion).Hash.ToLowerInvariant() -cne $fixture.companion_sha256) {
  throw 'The Companion package does not match the reviewed bytes.'
}
