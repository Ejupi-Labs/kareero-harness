function Confirm-OwnedWindowClose($Process, [IntPtr]$Hwnd, [scriptblock]$HasOwner) {
    if (!$Process -or $Process.HasExited) { throw 'Payload exited before a normal close request.' }
    if ($Hwnd -eq [IntPtr]::Zero -or $Process.MainWindowHandle -ne $Hwnd -or !(& $HasOwner $Hwnd $Process.Id)) {
        throw 'Bound window ownership changed before close.'
    }
    if (!$Process.CloseMainWindow()) { throw 'Normal close request was rejected.' }
    if (!$Process.WaitForExit(20000) -or !$Process.HasExited) { throw 'Normal close did not terminate the payload.' }
    if ($Process.ExitCode -ne 0 -or (& $HasOwner $Hwnd $Process.Id)) { throw 'Normal close outcome unconfirmed.' }
    return [ordered]@{requested=$true;exitCode=0;windowReleased=$true}
}
