[CmdletBinding()]
param([string]$EarlierProduct,[string]$LaterProduct)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
$earlierRevision='5d12b0439c704991ef7956d3885c5d006e4016b6'
$laterRevision='d89209adace8bef5b192953571f5c98a33bc076a'
if($env:GITHUB_REPOSITORY -cne 'Ejupi-Labs/kareero-harness' -or
   $env:KAREERO_HISTORICAL_CHECK -cne 'windows-installed-data' -or $env:GITHUB_EVENT_NAME -cne 'workflow_dispatch' -or
   $env:GITHUB_RUN_ATTEMPT -cne '1' -or $env:GITHUB_ACTIONS -cne 'true' -or
   $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or $env:RUNNER_OS -cne 'Windows' -or
   $env:RUNNER_ARCH -cne 'ARM64' -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'Arm64'){
    throw 'Only the initial designated disposable hosted Windows ARM64 job may run this verifier.'
}
function Assert-Revision([string]$Directory,[string]$Revision){
    if ((git -C $Directory rev-parse HEAD) -cne $Revision -or $LASTEXITCODE -ne 0){throw 'Wrong checkout.'}
    if (@(git -C $Directory status --porcelain --untracked-files=normal).Count -or $LASTEXITCODE -ne 0){throw 'Checkout is dirty.'}
}
$verify=Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
Assert-Revision $verify $env:GITHUB_SHA
Assert-Revision $EarlierProduct $earlierRevision
Assert-Revision $LaterProduct $laterRevision
if((git -C $LaterProduct rev-parse 'HEAD^') -cne $earlierRevision -or $LASTEXITCODE -ne 0){throw 'The package revisions must be adjacent.'}
$nonce=[guid]::NewGuid().ToString('N')
$userName='kw'+$nonce.Substring(0,12)
$stage=Join-Path ([Environment]::GetFolderPath('CommonApplicationData')) ('KareeroInstallVerification-'+$nonce)
$pwsh=[Diagnostics.Process]::GetCurrentProcess().MainModule.FileName
$parent=[Security.Principal.WindowsIdentity]::GetCurrent().User
$ownerFacts=& (Join-Path $PSScriptRoot '../hosted-desktop/runner-preflight.ps1') -Artifact $pwsh -UserNonce $nonce -AccountOnly |ConvertFrom-Json
Write-Host (@{controller=$ownerFacts}|ConvertTo-Json -Compress)
# Plaintext is never passed in process arguments, written to disk or printed.
$secret=[Security.SecureString]::new()
foreach($ch in ('Aa9!'+[Convert]::ToHexString([Security.Cryptography.RandomNumberGenerator]::GetBytes(32))).ToCharArray()){$secret.AppendChar($ch)}
$secret.MakeReadOnly()
$stageName='ACCOUNT_CREATION'
try{
    $user=New-LocalUser -Name $userName -Password $secret -Description 'Disposable Kareero installation test user'
    $child=$user.SID
    if($child.Equals($parent)){throw 'Invalid independent user.'}
    $usersGroup=[Security.Principal.SecurityIdentifier]::new('S-1-5-32-545')
    if(!@(Get-LocalGroupMember -SID $usersGroup | Where-Object {$_.SID.Equals($child)}).Count){
        Add-LocalGroupMember -SID $usersGroup -Member $user
    }
    # Permissions apply only to this new verifier-input folder. The secondary
    # user receives no write permission in it. The OS desktop ACLs are unchanged.
    $stageName='INPUT_STAGING'
    if(Test-Path -LiteralPath $stage){throw 'Staging collision.'}
    $acl=[Security.AccessControl.DirectorySecurity]::new()
    $acl.SetAccessRuleProtection($true,$false)
    foreach($sid in @($parent,[Security.Principal.SecurityIdentifier]::new('S-1-5-18'),[Security.Principal.SecurityIdentifier]::new('S-1-5-32-544'))){
        $acl.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new($sid,'FullControl','ContainerInherit,ObjectInherit','None','Allow'))
    }
    $acl.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new($child,'ReadAndExecute','ContainerInherit,ObjectInherit','None','Allow'))
    [IO.FileSystemAclExtensions]::Create([IO.DirectoryInfo]::new($stage),$acl)
    foreach($dir in @('windows-distribution','hosted-desktop')){
        [void][IO.Directory]::CreateDirectory((Join-Path $stage "tests/$dir"))
    }
    foreach($file in @('windows-distribution/standard-user.ps1','windows-distribution/installed-journey.ps1','windows-distribution/installed-data.ps1','hosted-desktop/runner-preflight.ps1')){
        [IO.File]::Copy((Join-Path $verify "tests/$file"),(Join-Path $stage "tests/$file"),$false)
    }
    $context=@{repository=$env:GITHUB_REPOSITORY;check=$env:KAREERO_HISTORICAL_CHECK;event=$env:GITHUB_EVENT_NAME;attempt=$env:GITHUB_RUN_ATTEMPT;actions=$env:GITHUB_ACTIONS
        environment=$env:RUNNER_ENVIRONMENT;os=$env:RUNNER_OS;arch=$env:RUNNER_ARCH;nonce=$nonce;parentSid=$parent.Value;childSid=$child.Value}
    [IO.File]::WriteAllText((Join-Path $stage 'host.json'),($context|ConvertTo-Json -Compress))
    function Invoke-StandardUser([string]$Mode,[int]$Seconds){
        $start=[Diagnostics.ProcessStartInfo]::new($pwsh)
        $start.UserName=$userName
        $start.Domain=$env:COMPUTERNAME
        $start.Password=$secret
        $start.LoadUserProfile=$true
        $start.UseShellExecute=$false
        $start.CreateNoWindow=$true
        $start.WorkingDirectory=$stage
        $start.RedirectStandardOutput=$true
        $start.RedirectStandardError=$true
        foreach($arg in @('-NoLogo','-NoProfile','-NonInteractive','-File',(Join-Path $stage 'tests/windows-distribution/standard-user.ps1'),'-Mode',$Mode)){$start.ArgumentList.Add($arg)}
        # Do not populate ProcessStartInfo.Environment with the elevated runner's
        # environment. Use the secondary user's ordinary loaded profile.
        try{$process=[Diagnostics.Process]::Start($start)}
        catch{
            $cause=$_.Exception.GetBaseException()
            $nativeCode=if($cause -is [ComponentModel.Win32Exception]){$cause.NativeErrorCode}else{$null}
            Write-Host (@{mode=$Mode;status='INCOMPLETE';reason='SECONDARY_PROCESS_START_FAILED';win32=$nativeCode}|ConvertTo-Json -Compress)
            throw 'Secondary logon unavailable.'
        }
        try{
            $stdout=$process.StandardOutput.ReadToEndAsync()
            $stderr=$process.StandardError.ReadToEndAsync()
            if(!$process.WaitForExit($Seconds*1000)){
                $process.Kill($true)
                if(!$process.WaitForExit(5000)){throw 'Secondary process handback unconfirmed.'}
                throw 'Secondary process timed out.'
            }
            if(!$stdout.Wait(5000) -or !$stderr.Wait(5000)){throw 'Secondary output unconfirmed.'}
            if($stdout.Result.Length -gt 16384 -or $stderr.Result.Length -gt 4096){throw 'Invalid secondary response.'}
            if([string]::IsNullOrWhiteSpace($stdout.Result)){
                Write-Host (@{mode=$Mode;status='INCOMPLETE';reason='NO_CHILD_RECEIPT';processExit=$process.ExitCode}|ConvertTo-Json -Compress)
                throw 'No verifier response.'
            }
            $row=$stdout.Result.Trim()|ConvertFrom-Json
            if($row.mode -cne $Mode -or $row.status -notin @('PASS','INCOMPLETE')){throw 'Invalid secondary receipt.'}
            # Forward the fixed verifier's own structured observation only.
            Write-Host ($row|ConvertTo-Json -Compress -Depth 8)
            Write-Host (@{mode=$Mode;directChildExit=$process.ExitCode;directChildClosed=$process.HasExited;stdoutEof=$true;stderrEof=$true}|ConvertTo-Json -Compress)
            if($process.ExitCode -ne 0 -or $row.status -cne 'PASS'){throw 'Secondary user did not qualify.'}
        }finally{$process.Dispose()}
    }
    $stageName='SECONDARY_PREFLIGHT'
    Invoke-StandardUser 'preflight' 40
    $stageName='ARCHIVE_BUILD'
    rustup toolchain install 1.96.0 --profile minimal
    if($LASTEXITCODE -ne 0){throw 'Pinned toolchain unavailable.'}
    $pins=@{}
    foreach($item in @(@('earlier',$EarlierProduct,$earlierRevision),@('later',$LaterProduct,$laterRevision))){
        $label,$product,$rev=$item
        $output=Join-Path $env:RUNNER_TEMP ("KareeroPackage-"+$nonce+"-"+$label)
        # Keep the source checkout and temporary build logs inaccessible to the
        # later app. The verifier uses only the finished read-only ZIPs.
        $log=Join-Path $env:RUNNER_TEMP ("KareeroBuild-"+$nonce+"-"+$label+".log")
        & (Join-Path $product 'tools/package-windows.ps1') -OutputDirectory $output *> $log
        $zip=Join-Path $output ('Kareero-0.1.0-windows-arm64-'+$rev.Substring(0,12)+'.zip')
        $pins[$label]=(Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
        [IO.File]::Copy($zip,(Join-Path $stage "$label.zip"),$false)
        Write-Host (@{package=$label;revision=$rev;sha256=$pins[$label]}|ConvertTo-Json -Compress)
    }
    [IO.File]::WriteAllText((Join-Path $stage 'archives.json'),($pins|ConvertTo-Json -Compress))
    $stageName='SECONDARY_INSTALL_AND_RECOVERY'
    Invoke-StandardUser 'journey' 240
} catch {
    Write-Host (@{result='INCOMPLETE';stage=$stageName;runnerReclamation='REQUIRED'}|ConvertTo-Json -Compress)
    throw 'The installed Windows journey did not complete.'
} finally {
    $secret.Dispose()
    # The disposable hosted VM owns the short-lived account, profile and program
    # files. Do not remove any account or home by name or alter OS desktop policy.
}
