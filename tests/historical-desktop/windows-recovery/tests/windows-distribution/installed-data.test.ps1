$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot 'installed-data.ps1')
$request=@{version=1;requestId=[guid]::NewGuid().ToString();title='Synthetic goal';aim='Synthetic aim'}
$original=[guid]::NewGuid().ToString()
$receipt=$request.Clone()
$receipt.status='pending'
$receipt.goalId=$original
Assert-DraftReadback $receipt $request ''
Assert-DraftReadback $receipt $request $original
foreach($drift in @(@{version=2},@{requestId=[guid]::NewGuid().ToString()},@{title='other'},@{aim='other'},
    @{status='declined'},@{goalId=$request.requestId},@{goalId='invalid'},@{goalId=[guid]::NewGuid().ToString()})){
    $changed=$receipt.Clone()
    foreach($key in $drift.Keys){$changed[$key]=$drift[$key]}
    $rejected=$false
    try {Assert-DraftReadback $changed $request $original}catch{$rejected=$true}
    if(!$rejected){throw 'Changed draft accepted.'}
}
$owned=$PSScriptRoot
$pwsh=[Diagnostics.Process]::GetCurrentProcess().MainModule.FileName
$argsForChild=@('-NoLogo','-NoProfile','-NonInteractive','-Command','[Console]::Out.WriteLine("returned");[Console]::Error.WriteLine("synthetic");exit 7')
if((Invoke-Installed $pwsh $argsForChild 7) -cne 'returned'){throw 'Child handback or stdout missing.'}
$rejected=$false
try {[void](Invoke-Installed $pwsh $argsForChild 0)}catch{$rejected=$_.Exception.Message -like 'Unexpected process exit 7*'}
if(!$rejected){throw 'Unexpected child exit accepted.'}
$pin='a'*64
$rejected=$false
try {& (Join-Path $PSScriptRoot 'installed-journey.ps1') -EarlierArchive 'unused' -LaterArchive 'unused' -EarlierSha256 $pin -LaterSha256 $pin -DefaultProgramRoot}
catch {$rejected=$_.Exception.Message -like 'DefaultProgramRoot requires*'}
if(!$rejected){throw 'Non-disposable profile accepted.'}
'Exact draft and eight drifts, real child exit and EOF, unexpected exit and default-user refusal passed.'

$expectedDamage='Kareero Setup: Invalid or damaged ARM64 program: C:\Synthetic\releases\updated\kareero-cli.exe'
$damageArgs=@('-NoLogo','-NoProfile','-NonInteractive','-Command',('[Console]::Error.WriteLine("'+$expectedDamage+'");exit 1'))
[void](Invoke-Installed $pwsh $damageArgs 1 -ExpectedError $expectedDamage)
$unrelatedArgs=@('-NoLogo','-NoProfile','-NonInteractive','-Command','[Console]::Error.WriteLine("Another installer failure");exit 1')
$rejected=$false
try {[void](Invoke-Installed $pwsh $unrelatedArgs 1 -ExpectedError $expectedDamage)}
catch {$rejected=$_.Exception.Message -ceq 'Expected installer diagnostic was not observed.'}
if(!$rejected){throw 'An unrelated installer exit 1 was accepted as damage to the updated CLI.'}
'Exact damage attribution and unrelated exit-1 rejection passed.'
