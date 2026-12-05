function Test-LoadedUserHive([Security.Principal.SecurityIdentifier]$Sid) {
    $hive=[Microsoft.Win32.Registry]::Users.OpenSubKey($Sid.Value,$false)
    if ($null -eq $hive){return $false}
    try {return $true} finally {$hive.Dispose()}
}

function Get-StandardUserProfileChecks($State) {
    return [ordered]@{
        expectedUser=($State.actualSid -ceq $State.expectedSid)
        independentUser=($State.actualSid -cne $State.controllerSid)
        standardUser=($State.administrator -eq $false)
        loadedHive=($State.hiveLoaded -eq $true)
        registeredHomeMatches=($State.profileHome -and $State.profileHome -ieq $State.registeredHome)
        environmentHomeMatches=($State.profileHome -and $State.profileHome -ieq $State.environmentHome)
        knownLocalMatches=($State.profileHome -and $State.knownLocal -ieq (Join-Path $State.profileHome 'AppData/Local'))
        environmentLocalMatches=($State.knownLocal -and $State.environmentLocal -ieq $State.knownLocal)
        programsAbsent=($State.programsPresent -eq $false)
        dataAbsent=($State.dataPresent -eq $false)
        ordinaryWebView=($State.webviewOverride -eq $false)
    }
}

function Assert-StandardUserProfile($Checks) {
    if ($Checks.Count -ne 11 -or @($Checks.Values | Where-Object {$_ -isnot [bool] -or $_ -ne $true}).Count) {
        throw 'Independent standard user, default profile and empty install/data roots are required.'
    }
}

function Assert-DraftReadback($Receipt, $Request, [string]$ExpectedGoal) {
    if ($Receipt.version -ne $Request.version -or $Receipt.status -cne 'pending' -or
        $Receipt.requestId -cne $Request.requestId -or $Receipt.title -cne $Request.title -or
        $Receipt.aim -cne $Request.aim -or $Receipt.goalId -ceq $Request.requestId -or
        $Receipt.goalId -cnotmatch '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$' -or
        ($ExpectedGoal -and $Receipt.goalId -cne $ExpectedGoal)) {
        throw 'The installed CLI did not return this exact draft.'
    }
}

function Invoke-Installed([string]$Path,[string[]]$Arguments,[int]$ExitCode=0,[string]$InputText='',
    [string]$ExpectedError=''){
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
        if(!$stdout.Wait(5000) -or !$stderr.Wait(5000)){throw 'Installed program streams did not close.'}
        $out=$stdout.Result
        $errorText=$stderr.Result
        if($process.ExitCode -ne $ExitCode){throw "Unexpected process exit $($process.ExitCode). $errorText"}
        if($ExpectedError -and $errorText.Trim() -ine $ExpectedError){throw 'Expected installer diagnostic was not observed.'}
        $out.Trim()
    }finally{
        if(!$process.HasExited){$process.Kill($true);if(!$process.WaitForExit(5000)){throw 'Owned installer or CLI process handback unconfirmed.'}}
        $process.Dispose()
    }
}
