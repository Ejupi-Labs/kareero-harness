$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$baseline = '4a8b6e2eed1e9a575887f2d0ea774b2a64f31bc0'
$entry = 'src-tauri/src/main.rs'
$entryOld = '5346e161ed66808a8c2daf8ea56fc291c477ed04'
$entryNew = '36199d80aeeae70c39d156197eedb21edac10ce1'
$entrySha = '3e012dda5cd6d15c475ae0bda8e9f9a4569a527cc1718bec57e724c364f8e227'
$governance = '.specify/memory/constitution.md'
$checkout = (Get-Location).Path
$exclude = @(':(exclude).specify/memory/constitution.md',':(exclude)specs/001-local-career-goal/quickstart.md',':(exclude)specs/001-local-career-goal/hosted-desktop-verification.md',':(exclude).github/workflows/hosted-desktop.yml',':(exclude)tests/hosted-desktop/build.ps1',':(exclude)tests/hosted-desktop/runner-preflight.ps1',
  ':(exclude).github/workflows/linux-desktop.yml',':(exclude)specs/001-local-career-goal/linux-webkit-verification.md',
  ':(exclude)tests/linux-desktop/postcommit-replay.py',':(exclude)tests/linux-desktop/display-checks/README.md',':(exclude)tests/linux-desktop/display-checks/alignment.mjs',':(exclude)tests/linux-desktop/display-checks/create-review.mjs',':(exclude)tests/linux-desktop/display-checks/diagnostic.mjs',':(exclude)tests/linux-desktop/display-checks/index.mjs',':(exclude)tests/linux-desktop/display-checks/index.seam.mjs',':(exclude)tests/linux-desktop/display-checks/logo-review.mjs',':(exclude)tests/linux-desktop/display-checks/pixels.mjs',':(exclude)tests/linux-desktop/display-checks/reference.mjs',
  ':(exclude)tests/linux-desktop/baseline.py',':(exclude)tests/linux-desktop/binding.mjs',':(exclude)tests/linux-desktop/build.py',':(exclude)tests/linux-desktop/capability-close.seam.mjs',':(exclude)tests/linux-desktop/cases.mjs',':(exclude)tests/linux-desktop/db.py',':(exclude)tests/linux-desktop/driver.mjs',':(exclude)tests/linux-desktop/driver-settle.py',':(exclude)tests/linux-desktop/isolated.mjs',':(exclude)tests/linux-desktop/media.mjs',':(exclude)tests/linux-desktop/offline-observer.py',':(exclude)tests/linux-desktop/ordinary-receipt.seam.py',':(exclude)tests/linux-desktop/owner.mjs',':(exclude)tests/linux-desktop/progress.mjs',':(exclude)tests/linux-desktop/progress.py',':(exclude)tests/linux-desktop/recorder.mjs',':(exclude)tests/linux-desktop/scope.sh',':(exclude)tests/linux-desktop/supervisor.py',':(exclude)tests/linux-desktop/x11-proof.py',':(exclude)tests/linux-desktop/stock-control.c',':(exclude)tests/linux-desktop/stock-supervisor.py',':(exclude)src-tauri/src/main.rs')
$codes = [ordered]@{ gitBaseline=$null; gitTreeBefore=$null; gitWorktreeBefore=$null; gitIndexBefore=$null; gitUntrackedBefore=$null; gitManifest=$null; gitArchive=$null; rustupInstall=$null; rustupTarget=$null; nodeVersion=$null; npmVersion=$null; nodeArch=$null; rustVersion=$null; rustHost=$null; cargoVersion=$null; npmCi=$null; tauriBuild=$null; gitTreeAfter=$null; gitWorktreeAfter=$null; gitIndexAfter=$null; gitUntrackedAfter=$null }
$facts = [ordered]@{ schema='windows-desktop-build-v3'; baseline=$baseline; stage='initial'; outcome='INCOMPLETE'; reason=$null; commandExits=$codes; productInputsMatched=$false; archiveBlobsMatched=$false; archiveMismatch=$null; failurePostAudit='NOT_NEEDED'; cargoLockedForwarding=$false; artifactSha256=$null; artifactBytes=$null; node=$null; npm=$null; nodeArch=$null; rust=$null; rustHost=$null; cargo=$null }
$runRoot = $null
function Invoke-Tracked([string]$Name,[scriptblock]$Command) {
  $facts.stage=$Name
  $log=Join-Path $runRoot "$Name.log"
  & $Command *> $log
  $code=$LASTEXITCODE
  $facts.commandExits[$Name]=$code
  if($code -ne 0){throw "${Name}_FAILED"}
  return $log
}
function Assert-Checkout([string]$When) {
  $governanceTree=Get-Content -Raw -LiteralPath (Invoke-Tracked "governanceTree$When" { & git -C $checkout ls-tree HEAD -- $governance })
  $governanceIndex=Get-Content -Raw -LiteralPath (Invoke-Tracked "governanceEntry$When" { & git -C $checkout ls-files --stage -- $governance })
  $governanceFlags=Get-Content -Raw -LiteralPath (Invoke-Tracked "governanceFlags$When" { & git -C $checkout ls-files -v -- $governance })
  if($governanceFlags.Trim() -cne "H $governance"){throw 'GOVERNANCE_INDEX_FLAGS_UNSAFE'}
  $escaped=[regex]::Escape($governance)
  if($governanceTree.Trim() -cnotmatch "^100644 blob [0-9a-f]{40}`t$escaped$"){throw 'GOVERNANCE_HEAD_UNSAFE'}
  if($governanceIndex.Trim() -cnotmatch "^100644 [0-9a-f]{40} 0`t$escaped$"){throw 'GOVERNANCE_INDEX_UNSAFE'}
  $governancePath=Join-Path $checkout $governance
  $governanceItem=Get-Item -LiteralPath $governancePath -Force
  if($governanceItem.PSIsContainer -or ($governanceItem.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'GOVERNANCE_UNSAFE'}
  [void](Invoke-Tracked "governanceWorktree$When" { & git -C $checkout diff --quiet HEAD -- $governance })
  [void](Invoke-Tracked "governanceIndex$When" { & git -C $checkout diff --cached --quiet -- $governance })
  $entryPath=Join-Path $checkout $entry
  $item=Get-Item -LiteralPath $entryPath -Force
  if($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'ENTRY_UNSAFE'}
  $entryTree=Get-Content -Raw -LiteralPath (Invoke-Tracked "entryTree$When" { & git -C $checkout ls-tree HEAD -- $entry })
  if($entryTree.Trim() -cne "100644 blob $entryNew`t$entry"){throw 'ENTRY_COMMIT_MISMATCH'}
  [void](Invoke-Tracked "entryWorktree$When" { & git -C $checkout diff --quiet HEAD -- $entry })
  [void](Invoke-Tracked "entryIndex$When" { & git -C $checkout diff --cached --quiet -- $entry })
  if((Get-GitBlobHash $entryPath) -cne $entryNew -or (Get-FileHash -Algorithm SHA256 -LiteralPath $entryPath).Hash.ToLowerInvariant() -cne $entrySha){throw 'ENTRY_WORKTREE_MISMATCH'}
  [void](Invoke-Tracked "gitTree$When" { & git -C $checkout diff --quiet $baseline HEAD -- . @exclude })
  [void](Invoke-Tracked "gitWorktree$When" { & git -C $checkout diff --quiet -- . @exclude })
  [void](Invoke-Tracked "gitIndex$When" { & git -C $checkout diff --cached --quiet -- . @exclude })
  $log=Invoke-Tracked "gitUntracked$When" { & git -C $checkout ls-files --others --exclude-standard -- . @exclude }
  if((Get-Item -LiteralPath $log).Length -ne 0){throw 'CHECKOUT_UNTRACKED_OR_UNKNOWN'}
}
function Assert-NoAutomaticInputs([string]$Root) {
  $rootItem=Get-Item -LiteralPath $Root -Force
  if(-not $rootItem.PSIsContainer -or ($rootItem.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'INPUT_ROOT_UNSAFE'}
  foreach($entry in [IO.Directory]::EnumerateFileSystemEntries($Root)) {
    $name=[IO.Path]::GetFileName($entry)
    if($name -ieq 'public' -or $name -ieq '.cargo' -or $name -ieq '.npmrc' -or $name -match '^\.env(?:\..*)?$'){throw 'AUTOMATIC_INPUT_PRESENT'}
  }
  $tauri=Join-Path $Root 'src-tauri'
  $ti=Get-Item -LiteralPath $tauri -Force
  if(-not $ti.PSIsContainer -or ($ti.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'TAURI_INPUT_UNSAFE'}
  foreach($entry in [IO.Directory]::EnumerateFileSystemEntries($tauri)) {if([IO.Path]::GetFileName($entry) -ieq '.cargo'){throw 'AUTOMATIC_INPUT_PRESENT'}}
}
function Get-GitBlobHash([string]$Path) {
  $file=[IO.File]::Open($Path,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
  $hash=[Security.Cryptography.SHA1]::Create()
  try {
    $header=[Text.Encoding]::ASCII.GetBytes("blob $($file.Length)`0")
    [void]$hash.TransformBlock($header,0,$header.Length,$header,0)
    $buffer=[byte[]]::new(65536)
    while(($n=$file.Read($buffer,0,$buffer.Length)) -gt 0){[void]$hash.TransformBlock($buffer,0,$n,$buffer,0)}
    [void]$hash.TransformFinalBlock([byte[]]::new(0),0,0)
    return [Convert]::ToHexString($hash.Hash).ToLowerInvariant()
  }finally{$hash.Dispose();$file.Dispose()}
}
function Assert-Archive([string]$Root,[hashtable]$Entries) {
  foreach($relative in @($Entries.Keys | Sort-Object -CaseSensitive)) {
    $current=$Root
    foreach($part in $relative.Split('/')) {
      $current=Join-Path $current $part
      $item=Get-Item -LiteralPath $current -Force
      if($item.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'ARCHIVE_REPARSE'}
    }
    if($item.PSIsContainer){throw 'ARCHIVE_ENTRY_NOT_FILE'}
    $actual=Get-GitBlobHash $current
    if($actual -cne $Entries[$relative]) {
      if($null -eq $facts.archiveMismatch){$facts.archiveMismatch=[ordered]@{path=$relative;expectedBlob=$Entries[$relative];actualBlob=$actual}}
      throw 'ARCHIVE_BLOB_MISMATCH'
    }
  }
}
try {
  $runRoot=Join-Path $env:RUNNER_TEMP ('kareero-desktop-hosted-'+[guid]::NewGuid().ToString('N'))
  if(Test-Path -LiteralPath $runRoot){throw 'RUN_ROOT_EXISTS'}
  [void][IO.Directory]::CreateDirectory($runRoot)
  $env:CARGO_TARGET_DIR=Join-Path $runRoot 'target'
  [void](Invoke-Tracked 'gitBaseline' { & git -C $checkout cat-file -e "$baseline`^{commit}" })
  Assert-Checkout 'Before'
  $facts.stage='CHECKOUT_AUTOMATIC_INPUTS_BEFORE';Assert-NoAutomaticInputs $checkout
  $manifest=Invoke-Tracked 'gitManifest' { & git -C $checkout ls-tree -r --full-tree $baseline }
  $entries=@{}
  foreach($line in (Get-Content -LiteralPath $manifest)) {
    if($line -cnotmatch '^(100644|100755) blob ([0-9a-f]{40})\t([A-Za-z0-9_./-]+)$'){throw 'BASELINE_ENTRY_UNSUPPORTED'}
    $oid=$Matches[2];$name=$Matches[3]
    if($name.Split('/') -contains '..' -or $name.Split('/') -contains '.gitattributes' -or $entries.ContainsKey($name)){throw 'BASELINE_ENTRY_UNSAFE'}
    $entries[$name]=$oid
  }
  if($entries.Count -ne 70){throw 'BASELINE_MEMBERSHIP_UNEXPECTED'}
  $zip=Join-Path $runRoot 'baseline.zip'
  [void](Invoke-Tracked 'gitArchive' { & git -C $checkout -c core.autocrlf=false -c core.eol=lf -c core.attributesFile=NUL archive --format=zip "--output=$zip" $baseline })
  $source=Join-Path $runRoot 'source';Expand-Archive -LiteralPath $zip -DestinationPath $source
  $facts.stage='ARCHIVE_BEFORE';Assert-NoAutomaticInputs $source;Assert-Archive $source $entries
  if(@(Get-ChildItem -LiteralPath $source -Recurse -File -Force).Count -ne $entries.Count){throw 'ARCHIVE_MEMBERSHIP_UNEXPECTED'}
  if($entries[$entry] -cne $entryOld){throw 'BASELINE_ENTRY_MISMATCH'}
  $entryDest=Join-Path $source $entry
  if((Get-GitBlobHash $entryDest) -cne $entryOld){throw 'BASELINE_ENTRY_MISMATCH'}
  [IO.File]::WriteAllBytes($entryDest,[IO.File]::ReadAllBytes((Join-Path $checkout $entry)))
  $entries[$entry]=$entryNew
  Assert-Archive $source $entries
  if((Get-FileHash -Algorithm SHA256 -LiteralPath $entryDest).Hash.ToLowerInvariant() -cne $entrySha){throw 'ENTRY_SHA256_MISMATCH'}
  $facts.stage='LOCKFILE_BEFORE'
  $npmHash=(Get-FileHash -Algorithm SHA256 (Join-Path $source 'package-lock.json')).Hash
  $cargoHash=(Get-FileHash -Algorithm SHA256 (Join-Path $source 'src-tauri/Cargo.lock')).Hash
  if($npmHash -ne 'DB902FFC8E9954720E0C4AF181E53C90EF2E62A2532FD38135585E454159554B' -or $cargoHash -ne '1C691B421728DBECCD01DE01A286DA581EB9B0612139FC4A1890DD6EF3D0BBDE'){throw 'LOCKFILE_PIN_MISMATCH'}
  [void](Invoke-Tracked 'rustupInstall' { & rustup toolchain install 1.96.0 --profile minimal })
  [void](Invoke-Tracked 'rustupTarget' { & rustup target add aarch64-pc-windows-msvc --toolchain 1.96.0 })
  $facts.node=(Get-Content -Raw -LiteralPath (Invoke-Tracked 'nodeVersion' { & node.exe --version })).Trim()
  if($facts.node -ne 'v24.18.1'){throw 'NODE_VERSION_MISMATCH'}
  $facts.npm=(Get-Content -Raw -LiteralPath (Invoke-Tracked 'npmVersion' { & npm.cmd --version })).Trim()
  $facts.nodeArch=(Get-Content -Raw -LiteralPath (Invoke-Tracked 'nodeArch' { & node.exe -p 'process.arch' })).Trim()
  $facts.rust=(Get-Content -Raw -LiteralPath (Invoke-Tracked 'rustVersion' { & rustc.exe --version })).Trim()
  if($facts.rust -notmatch '^rustc 1\.96\.0 '){throw 'RUST_VERSION_MISMATCH'}
  $details=Get-Content -Raw -LiteralPath (Invoke-Tracked 'rustHost' { & rustc.exe -vV })
  if($details -notmatch '(?m)^host: ([^\r\n]+)'){throw 'RUST_HOST_UNAVAILABLE'}
  $facts.rustHost=$Matches[1].Trim()
  $facts.cargo=(Get-Content -Raw -LiteralPath (Invoke-Tracked 'cargoVersion' { & cargo.exe --version })).Trim()
  Push-Location -LiteralPath $source
  try {
    [void](Invoke-Tracked 'npmCi' { & npm.cmd ci --no-audit --no-fund })
    $buildLog=Invoke-Tracked 'tauriBuild' { & npm.cmd run tauri -- build --verbose --target aarch64-pc-windows-msvc -- --locked }
  }finally{Pop-Location}
  $facts.stage='CARGO_FORWARDING'
  if(-not (Select-String -LiteralPath $buildLog -Pattern 'cargo[^\r\n]*--locked' -Quiet)){throw 'CARGO_LOCKED_FORWARDING_UNPROVED'}
  $facts.cargoLockedForwarding=$true
  $facts.stage='ARCHIVE_AFTER';Assert-NoAutomaticInputs $source;Assert-Archive $source $entries;$facts.archiveBlobsMatched=$true
  Assert-Checkout 'After'
  $facts.stage='CHECKOUT_AUTOMATIC_INPUTS_AFTER';Assert-NoAutomaticInputs $checkout
  $facts.stage='LOCKFILE_AFTER'
  if((Get-FileHash -Algorithm SHA256 (Join-Path $source 'package-lock.json')).Hash -ne $npmHash -or (Get-FileHash -Algorithm SHA256 (Join-Path $source 'src-tauri/Cargo.lock')).Hash -ne $cargoHash){throw 'LOCKFILE_CHANGED'}
  $facts.productInputsMatched=$true
  $facts.stage='ARTIFACT'
  $artifact=Join-Path $env:CARGO_TARGET_DIR 'aarch64-pc-windows-msvc\release\kareero.exe'
  if(-not (Test-Path -LiteralPath $artifact -PathType Leaf)){throw 'RELEASE_ARTIFACT_MISSING'}
  $facts.artifactSha256=(Get-FileHash -Algorithm SHA256 $artifact).Hash.ToLowerInvariant()
  $facts.artifactBytes=(Get-Item -LiteralPath $artifact).Length
  "artifact=$artifact" | Out-File -LiteralPath $env:GITHUB_OUTPUT -Append -Encoding utf8
  $facts.stage='COMPLETE';$facts.outcome='PASS'
}catch{
  $message=$_.Exception.Message
  $facts.reason=if($message -cmatch '^[A-Za-z0-9_]+$'){$message}else{'UNCLASSIFIED_EXCEPTION'}
}finally{
  if($facts.outcome -ne 'PASS' -and ($null -ne $facts.commandExits.npmCi -or $null -ne $facts.commandExits.tauriBuild)) {
    $failedStage=$facts.stage
    try {
      Assert-NoAutomaticInputs $source
      Assert-Archive $source $entries
      Assert-Checkout 'After'
      Assert-NoAutomaticInputs $checkout
      $facts.failurePostAudit='MATCHED'
    }catch{$facts.failurePostAudit='MISMATCH_OR_UNKNOWN'}finally{$facts.stage=$failedStage}
  }
  $facts | ConvertTo-Json -Depth 5 -Compress
}
if($facts.outcome -ne 'PASS'){exit 1}
