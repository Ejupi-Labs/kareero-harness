function Confirm-OwnedWindowClose($Process, [IntPtr]$Hwnd, [scriptblock]$HasOwner, [hashtable]$Observation) {
    if ($Observation) {
        $result = @{requested = $null; normalExit = $null; released = $null; resourcesReleased = $null}
        try {
            if ($Hwnd -eq [IntPtr]::Zero -or (& $Observation.remaining) -le 0) { return $result }
            $owned = & $HasOwner $Hwnd $Process.Id
            if ($owned -isnot [bool] -or !$owned -or (& $Observation.remaining) -le 0) { return $result }
            $requested = & $Observation.request
            if ($requested -is [bool]) { $result.requested = $requested }
        } catch [OperationCanceledException], [System.Management.Automation.PipelineStoppedException] { throw }
        catch { return $result }
        if ($Observation['checkpoint']) { & $Observation['checkpoint'] $result }
        if ($result.requested -ne $true) { return $result }
        while ((& $Observation.remaining) -gt 20) {
            if ($null -eq $result.normalExit) {
                try {
                    # The callback reports false only for an observed nonzero exit.
                    $exit = & $Observation.exit
                    if ($exit -is [bool]) {
                        $result.normalExit = $exit
                        if ($Observation['checkpoint']) { & $Observation['checkpoint'] $result }
                    }
                } catch [OperationCanceledException], [System.Management.Automation.PipelineStoppedException] { throw }
                catch { }
            }
            if ($result.normalExit -eq $false) { break }
            if ($result.normalExit -eq $true) {
                if ($result.released -ne $true -and (& $Observation.remaining) -gt 20) {
                    try {
                        $released = & $Observation.release
                        if ($released -is [bool]) {
                            $result.released = $released
                            if ($Observation['checkpoint']) { & $Observation['checkpoint'] $result }
                        }
                    } catch [OperationCanceledException], [System.Management.Automation.PipelineStoppedException] { throw }
                    catch { }
                }
                if ($Observation['resources'] -and (& $Observation.remaining) -gt 20) {
                    try {
                        $resources = & $Observation['resources']
                        if ($resources -is [bool]) {
                            $result.resourcesReleased = $resources
                            if ($Observation['checkpoint']) { & $Observation['checkpoint'] $result }
                        }
                    } catch [OperationCanceledException], [System.Management.Automation.PipelineStoppedException] { throw }
                    catch { }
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
