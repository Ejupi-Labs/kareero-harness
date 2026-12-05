[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$EarlierArchive,
    [Parameter(Mandatory)][string]$LaterArchive,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-fA-F]{64}$')][string]$EarlierSha256,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-fA-F]{64}$')][string]$LaterSha256,
    [switch]$DisposableRunnerUser,
    [switch]$DefaultProgramRoot,
    [System.Collections.IDictionary]$Evidence=@{}
)
# PowerShell 7 acceptance driver. The distribution itself needs no PowerShell.
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
if ([Environment]::OSVersion.Platform -ne 'Win32NT' -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'Arm64') { throw 'Windows ARM64 required.' }
$local=[Environment]::GetFolderPath('LocalApplicationData')
$data=Join-Path $local 'com.ejupilabs.kareero'
$defaultPrograms=Join-Path $local 'Programs/Kareero'
if($DefaultProgramRoot -and !$DisposableRunnerUser){throw 'DefaultProgramRoot requires an explicitly disposable hosted Windows user.'}
. (Join-Path $PSScriptRoot 'installed-data.ps1')
if($DisposableRunnerUser){
    if($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
       $env:RUNNER_OS -cne 'Windows' -or $env:RUNNER_ARCH -cne 'ARM64' -or (Test-Path -LiteralPath $data)){
        throw 'A fresh hosted Windows ARM64 user with absent real data is required.'
    }
}
foreach($entry in @(@($EarlierArchive,$EarlierSha256),@($LaterArchive,$LaterSha256))){
    if((Get-FileHash -LiteralPath $entry[0] -Algorithm SHA256).Hash -ine $entry[1]){throw 'Wrong archive.'}
}
$nonce=[guid]::NewGuid().ToString('N')
$temp=Join-Path $local 'Temp'
$owned=Join-Path $temp ("KareeroDistribution-"+$nonce)
if(Test-Path -LiteralPath $owned){throw 'Fresh directory unavailable.'}
[void][IO.Directory]::CreateDirectory($owned)
$marker=Join-Path $owned '.journey-owner'
[IO.File]::WriteAllText($marker,$nonce)

try{
    $root=Join-Path $owned 'Installed programs'
    $earlier=Join-Path $owned 'Earlier';$later=Join-Path $owned 'Later'
    Expand-Archive -LiteralPath $EarlierArchive -DestinationPath $earlier
    Expand-Archive -LiteralPath $LaterArchive -DestinationPath $later
    $a=Get-Content -Raw -LiteralPath (Join-Path $earlier 'release.json')|ConvertFrom-Json
    $b=Get-Content -Raw -LiteralPath (Join-Path $later 'release.json')|ConvertFrom-Json
    if($a.revision -ceq $b.revision){throw 'Two distinct product revisions are required.'}
    $installArgs=@('install','--root',$root)
    if($DefaultProgramRoot){
        $root=$defaultPrograms
        $installArgs=@('install')
        if((Test-Path -LiteralPath $root) -or (Test-Path -LiteralPath $data)){throw 'Default program or data already exists.'}
    }
    $Evidence.stage='EARLIER_DEFAULT_INSTALL'
    $installed=Invoke-Installed (Join-Path $earlier 'Kareero Setup.exe') $installArgs | ConvertFrom-Json
    $cli=Join-Path $root 'kareero-cli.exe';$desktop=Join-Path $root 'Kareero.exe';$setup=Join-Path $root 'Kareero Setup.exe'
    if($installed.revision -cne $a.revision -or $installed.cli -ine $cli -or $installed.desktop -ine $desktop -or $installed.applicationData -ine $data -or
       $installed.runtime -cne 'Microsoft Edge WebView2' -or $installed.state -cne 'ready' -or
       $installed.version -cne $a.productVersion -or !(Test-Path -LiteralPath $desktop -PathType Leaf)){throw 'Installed entry point mismatch.'}
    $Evidence.stage='EARLIER_DRAFT'
    $invalid=Invoke-Installed $cli @('setup','draft-goal') 2 '{}' | ConvertFrom-Json
    if($invalid.status -cne 'invalid_request'){throw 'Earlier installed CLI unavailable.'}
    $dataJourney='NOT_RUN'
    if($DisposableRunnerUser){
        $request=@{version=1;requestId=[guid]::NewGuid().ToString();title='Synthetic water monitoring goal';aim='Review local data'}
        $intent=$request|ConvertTo-Json -Compress
        $first=Invoke-Installed $cli @('setup','draft-goal') 0 $intent|ConvertFrom-Json
        Assert-DraftReadback $first $request ''
        $database=Join-Path $data 'goal-drafts.sqlite3'
        $originalHash=(Get-FileHash -LiteralPath $database -Algorithm SHA256).Hash
    }
    $Evidence.stage='ADJACENT_UPGRADE'
    $up=Invoke-Installed (Join-Path $later 'Kareero Setup.exe') $installArgs|ConvertFrom-Json
    if($up.revision -cne $b.revision -or $up.previousRevision -cne $a.revision -or $up.cli -ine $cli -or $up.desktop -ine $desktop -or $up.applicationData -ine $data){throw 'Upgrade did not activate an intact pair.'}
    $help=Invoke-Installed $cli @('--help');$version=Invoke-Installed $cli @('--version')
    if(!$help.Contains('setup draft-goal') -or !$version.Contains($b.productVersion)){throw 'CLI discovery unavailable.'}
    if($DisposableRunnerUser){
        $Evidence.stage='UPGRADED_REPLAY'
        if((Get-FileHash -LiteralPath $database).Hash -cne $originalHash){throw 'Upgrade changed the draft database.'}
        $second=Invoke-Installed $cli @('setup','draft-goal') 0 $intent|ConvertFrom-Json
        Assert-DraftReadback $second $request $first.goalId
        if((Get-FileHash -LiteralPath $database).Hash -cne $originalHash){throw 'Upgraded replay changed the original draft database.'}
        $beforeRollback=(Get-FileHash -LiteralPath $database).Hash
    }
    # Damage only the newly installed child in the owned test root.
    $Evidence.stage='DETECT_OWNED_DAMAGE'
    if($b.revision -cnotmatch '^[a-f0-9]{40}$'){throw 'Invalid revision.'}
    $damaged=Join-Path (Join-Path (Join-Path $root 'releases') $b.revision) 'kareero-cli.exe'
    $write=[IO.File]::Open($damaged,'Open','Write','None')
    try{$write.Position=$write.Length-1;$last=[byte]0;$write.WriteByte($last);$write.SetLength($write.Length-1);$write.Flush($true)}finally{$write.Dispose()}
    $damageDiagnostic="Kareero Setup: Invalid or damaged ARM64 program: $damaged"
    [void](Invoke-Installed $setup @('status') 1 -ExpectedError $damageDiagnostic)
    $Evidence.stage='PREVIOUS_PAIR_ROLLBACK'
    $restored=Invoke-Installed $setup @('rollback')|ConvertFrom-Json
    if($restored.revision -cne $a.revision -or $null -ne $restored.previousRevision -or $restored.cli -ine $cli){throw 'Healthy previous pair was not restored.'}
    $again=Invoke-Installed $cli @('setup','draft-goal') 2 '{}'|ConvertFrom-Json
    if($again.status -cne 'invalid_request'){throw 'Recovered CLI failed.'}
    if($DisposableRunnerUser){
        $Evidence.stage='RESTORED_REPLAY'
        if((Get-FileHash -LiteralPath $database).Hash -cne $beforeRollback){throw 'Recovery changed the draft database.'}
        $cold=Invoke-Installed $cli @('setup','draft-goal') 0 $intent|ConvertFrom-Json
        Assert-DraftReadback $cold $request $first.goalId
        if((Get-FileHash -LiteralPath $database).Hash -cne $originalHash){throw 'Restored replay changed the original database.'}
        $dataJourney='SAME_DRAFT_THROUGH_UPGRADE_AND_ROLLBACK'
    }
    $row=[ordered]@{earlierRevision=$a.revision;laterRevision=$b.revision;earlierArchiveSha256=$EarlierSha256;laterArchiveSha256=$LaterSha256;installed='PASS';pairedProgramsVerified='PASS';installedCliHelp=$version;damagedUpgradeDetected='PASS';previousPairRestored='PASS';syntheticData=$dataJourney;desktopWindow='NOT_RUN';windowsBrowserPairing='UNSUPPORTED';signing='UNSIGNED'}
    $row.defaultProgramRoot=[bool]$DefaultProgramRoot
    $row.damageClass='OWNED_UPDATED_CLI_DAMAGED'
    $row.databaseBytes=if($DisposableRunnerUser){'UNCHANGED_THROUGH_ALL_REPLAYS'}else{'NOT_RUN'}
    $row.runtimePrerequisite=$installed.runtime
    $Evidence.stage='ARTIFACT_CLEANUP'
}finally{
    $resolved=(Resolve-Path -LiteralPath $owned).Path
    if([IO.Path]::GetDirectoryName($resolved) -ine $temp -or [IO.Path]::GetFileName($resolved) -cne ("KareeroDistribution-"+$nonce) -or [IO.File]::ReadAllText($marker) -cne $nonce){throw 'Test directory ownership unavailable.'}
    Remove-Item -LiteralPath $resolved -Recurse -Force
    if(Test-Path -LiteralPath $resolved){throw 'Test files still present.'}
}
$row.programRootHandback=if($DefaultProgramRoot){'DISPOSABLE_RUNNER_DISPOSAL_REQUIRED'}else{'CLOSED'}
$Evidence.stage='COMPLETE'
$row|ConvertTo-Json -Compress
