[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$EarlierArchive,
    [Parameter(Mandatory)][string]$LaterArchive,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-fA-F]{64}$')][string]$EarlierSha256,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-fA-F]{64}$')][string]$LaterSha256,
    [switch]$DisposableRunnerUser
)
# PowerShell 7 acceptance driver. The distribution itself needs no PowerShell.
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
if ([Environment]::OSVersion.Platform -ne 'Win32NT' -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'Arm64') { throw 'Windows ARM64 required.' }
$local=[Environment]::GetFolderPath('LocalApplicationData')
$data=Join-Path $local 'com.ejupilabs.kareero'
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
function Invoke-Installed([string]$Path,[string[]]$Arguments,[int]$ExitCode=0,[string]$InputText=''){
    $start=[Diagnostics.ProcessStartInfo]::new()
    $start.FileName=$Path;$start.WorkingDirectory=$owned;$start.UseShellExecute=$false
    $start.CreateNoWindow=$true;$start.RedirectStandardOutput=$true;$start.RedirectStandardError=$true;$start.RedirectStandardInput=$true
    foreach($arg in $Arguments){$start.ArgumentList.Add($arg)}
    $process=[Diagnostics.Process]::Start($start)
    try{
        $stdout=$process.StandardOutput.ReadToEndAsync();$stderr=$process.StandardError.ReadToEndAsync()
        if($InputText){$process.StandardInput.WriteLine($InputText)}
        $process.StandardInput.Close()
        if(!$process.WaitForExit(30000)){$process.Kill($true);if(!$process.WaitForExit(5000)){throw 'Owned process did not return.'};throw 'Program timed out.'}
        $out=$stdout.GetAwaiter().GetResult();$errorText=$stderr.GetAwaiter().GetResult()
        if($process.ExitCode -ne $ExitCode){throw "Unexpected process exit $($process.ExitCode). $errorText"}
        $out.Trim()
    }finally{$process.Dispose()}
}
try{
    $root=Join-Path $owned 'Installed programs'
    $earlier=Join-Path $owned 'Earlier';$later=Join-Path $owned 'Later'
    Expand-Archive -LiteralPath $EarlierArchive -DestinationPath $earlier
    Expand-Archive -LiteralPath $LaterArchive -DestinationPath $later
    $a=Get-Content -Raw -LiteralPath (Join-Path $earlier 'release.json')|ConvertFrom-Json
    $b=Get-Content -Raw -LiteralPath (Join-Path $later 'release.json')|ConvertFrom-Json
    if($a.revision -ceq $b.revision){throw 'Two distinct product revisions are required.'}
    $installed=Invoke-Installed (Join-Path $earlier 'Kareero Setup.exe') @('install','--root',$root) | ConvertFrom-Json
    $cli=Join-Path $root 'kareero-cli.exe';$desktop=Join-Path $root 'Kareero.exe';$setup=Join-Path $root 'Kareero Setup.exe'
    if($installed.revision -cne $a.revision -or $installed.cli -ine $cli -or $installed.desktop -ine $desktop -or $installed.applicationData -ine $data -or
       !(Test-Path -LiteralPath $desktop -PathType Leaf)){throw 'Installed entry point mismatch.'}
    $invalid=Invoke-Installed $cli @('setup','draft-goal') 2 '{}' | ConvertFrom-Json
    if($invalid.status -cne 'invalid_request'){throw 'Earlier installed CLI unavailable.'}
    $dataJourney='NOT_RUN'
    if($DisposableRunnerUser){
        $intent=@{version=1;requestId=[guid]::NewGuid().ToString();title='Synthetic water monitoring goal';aim='Review local data'}|ConvertTo-Json -Compress
        $first=Invoke-Installed $cli @('setup','draft-goal') 0 $intent|ConvertFrom-Json
        if($first.status -cne 'pending' -or $first.title -cne 'Synthetic water monitoring goal' -or !$first.goalId){throw 'Synthetic draft did not stage.'}
        $database=Join-Path $data 'goal-drafts.sqlite3'
        $originalHash=(Get-FileHash -LiteralPath $database -Algorithm SHA256).Hash
    }
    $up=Invoke-Installed (Join-Path $later 'Kareero Setup.exe') @('install','--root',$root)|ConvertFrom-Json
    if($up.revision -cne $b.revision -or $up.previousRevision -cne $a.revision -or $up.cli -ine $cli){throw 'Upgrade did not activate an intact pair.'}
    $help=Invoke-Installed $cli @('--help');$version=Invoke-Installed $cli @('--version')
    if(!$help.Contains('setup draft-goal') -or !$version.Contains($b.productVersion)){throw 'CLI discovery unavailable.'}
    if($DisposableRunnerUser){
        if((Get-FileHash -LiteralPath $database).Hash -cne $originalHash){throw 'Upgrade changed the draft database.'}
        $second=Invoke-Installed $cli @('setup','draft-goal') 0 $intent|ConvertFrom-Json
        foreach($key in @('requestId','goalId','title','aim','status')){if($second.$key -cne $first.$key){throw 'Upgraded CLI did not return the same draft.'}}
        $beforeRollback=(Get-FileHash -LiteralPath $database).Hash
    }
    # Damage only the newly installed child in the owned test root.
    if($b.revision -cnotmatch '^[a-f0-9]{40}$'){throw 'Invalid revision.'}
    $damaged=Join-Path (Join-Path (Join-Path $root 'releases') $b.revision) 'kareero-cli.exe'
    $write=[IO.File]::Open($damaged,'Open','Write','None')
    try{$write.Position=$write.Length-1;$last=[byte]0;$write.WriteByte($last);$write.SetLength($write.Length-1);$write.Flush($true)}finally{$write.Dispose()}
    [void](Invoke-Installed $setup @('status') 1)
    $restored=Invoke-Installed $setup @('rollback')|ConvertFrom-Json
    if($restored.revision -cne $a.revision -or $null -ne $restored.previousRevision -or $restored.cli -ine $cli){throw 'Healthy previous pair was not restored.'}
    $again=Invoke-Installed $cli @('setup','draft-goal') 2 '{}'|ConvertFrom-Json
    if($again.status -cne 'invalid_request'){throw 'Recovered CLI failed.'}
    if($DisposableRunnerUser){
        if((Get-FileHash -LiteralPath $database).Hash -cne $beforeRollback){throw 'Recovery changed the draft database.'}
        $cold=Invoke-Installed $cli @('setup','draft-goal') 0 $intent|ConvertFrom-Json
        foreach($key in @('requestId','goalId','title','aim','status')){if($cold.$key -cne $first.$key){throw 'Recovered CLI did not return the same draft.'}}
        $dataJourney='SAME_DRAFT_THROUGH_UPGRADE_AND_ROLLBACK'
    }
    $row=[ordered]@{earlierRevision=$a.revision;laterRevision=$b.revision;earlierArchiveSha256=$EarlierSha256;laterArchiveSha256=$LaterSha256;installed='PASS';pairedProgramsVerified='PASS';installedCliHelp=$version;damagedUpgradeDetected='PASS';previousPairRestored='PASS';syntheticData=$dataJourney;desktopWindow='NOT_RUN';windowsBrowserPairing='UNSUPPORTED';signing='UNSIGNED'}
}finally{
    $resolved=(Resolve-Path -LiteralPath $owned).Path
    if([IO.Path]::GetDirectoryName($resolved) -ine $temp -or [IO.Path]::GetFileName($resolved) -cne ("KareeroDistribution-"+$nonce) -or [IO.File]::ReadAllText($marker) -cne $nonce){throw 'Test directory ownership unavailable.'}
    Remove-Item -LiteralPath $resolved -Recurse -Force
    if(Test-Path -LiteralPath $resolved){throw 'Test files still present.'}
}
$row.programRootHandback='CLOSED'
$row|ConvertTo-Json -Compress
