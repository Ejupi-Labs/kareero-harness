function Confirm-OwnedWindowClose($Process, [IntPtr]$Hwnd, [scriptblock]$HasOwner, [hashtable]$Observation) {
    if ($Observation) {
        $result = @{requested = $null; normalExit = $null; released = $null; resourcesReleased = $null}
        try {
            if ($Hwnd -eq [IntPtr]::Zero -or (& $Observation.remaining) -le 0) { return $result }
            $owned = & $HasOwner $Hwnd $Process.Id
            if ($owned -isnot [bool] -or !$owned -or (& $Observation.remaining) -le 0) { return $result }
            $result.requested = & $Observation.request
        } catch { return $result }
        if ($Observation['checkpoint']) { & $Observation['checkpoint'] $result }
        if ($result.requested -ne $true) { return $result }
        while ((& $Observation.remaining) -gt 20) {
            if ($null -eq $result.normalExit) {
                try {
                    $result.normalExit = & $Observation.exit
                    if ($null -ne $result.normalExit -and $Observation['checkpoint']) { & $Observation['checkpoint'] $result }
                } catch { }
            }
            if ($result.normalExit -eq $false) { break }
            if ($result.normalExit -eq $true) {
                if ($result.released -ne $true -and (& $Observation.remaining) -gt 20) {
                    try {
                        $result.released = & $Observation.release
                        if ($null -ne $result.released -and $Observation['checkpoint']) { & $Observation['checkpoint'] $result }
                    } catch { }
                }
                if ($Observation['resources'] -and (& $Observation.remaining) -gt 20) {
                    try { $result.resourcesReleased = & $Observation['resources'] } catch { }
                }
                if ($result.released -eq $true -and (!$Observation['resources'] -or $result.resourcesReleased -eq $true)) { break }
            }
            $left = & $Observation.remaining
            if ($left -le 20) { break }
            Start-Sleep -Milliseconds ([Math]::Min(75, $left - 15))
        }
        return $result
    }
    if (!$Process -or $Process.HasExited) { throw 'Payload exited before a normal close request.' }
    if ($Hwnd -eq [IntPtr]::Zero -or $Process.MainWindowHandle -ne $Hwnd -or !(& $HasOwner $Hwnd $Process.Id)) {
        throw 'Bound window ownership changed before close.'
    }
    if (!$Process.CloseMainWindow()) { throw 'Normal close request was rejected.' }
    if (!$Process.WaitForExit(20000) -or !$Process.HasExited) { throw 'Normal close did not terminate the payload.' }
    if ($Process.ExitCode -ne 0 -or (& $HasOwner $Hwnd $Process.Id)) { throw 'Normal close outcome unconfirmed.' }
    return [ordered]@{requested=$true;exitCode=0;windowReleased=$true}
}
