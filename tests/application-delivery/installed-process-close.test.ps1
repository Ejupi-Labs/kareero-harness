$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot 'installed-process-close.ps1')
function Expect-Missing([scriptblock]$Action, [string]$Expected) {
    try { & $Action | Out-Null }
    catch {
        if ($_.Exception.Message -like "$Expected*") { return }
        throw
    }
    throw "Accepted an invalid close transition: $Expected"
}
function New-Sample {
    $item = [pscustomobject]@{Id=42;HasExited=$false;MainWindowHandle=[IntPtr]9;ExitCode=0;allowClose=$true;willExit=$true;requested=0}
    $item | Add-Member ScriptMethod CloseMainWindow { $this.requested++; return $this.allowClose }
    $item | Add-Member ScriptMethod WaitForExit { param($timeout) $this.HasExited = $this.willExit; return $this.willExit }
    return $item
}
$exited = Start-Process -FilePath (Get-Process -Id $PID).Path -ArgumentList @('-NoProfile','-NonInteractive','-Command','exit 7') -WindowStyle Hidden -PassThru
try {
    if (!$exited.WaitForExit(10000) -or $exited.ExitCode -ne 7) { throw 'Synthetic process did not terminate as expected.' }
    Expect-Missing { Confirm-OwnedWindowClose $exited ([IntPtr]9) { throw 'Probed a dead payload.' } } 'Payload exited before'
} finally { $exited.Dispose() }
$case = New-Sample
$result = Confirm-OwnedWindowClose $case ([IntPtr]9) { !$case.HasExited }
if ($case.requested -ne 1 -or !$result.requested -or $result.exitCode -ne 0 -or !$result.windowReleased) { throw 'Missing normal exit evidence.' }
$case = New-Sample
Expect-Missing { Confirm-OwnedWindowClose $case ([IntPtr]9) { $false } } 'Bound window'
if ($case.requested -ne 0) { throw 'Issued a close to the wrong window.' }
$case = New-Sample; $case.allowClose=$false
Expect-Missing { Confirm-OwnedWindowClose $case ([IntPtr]9) { $true } } 'Normal close request was rejected'
$case = New-Sample; $case.willExit=$false
Expect-Missing { Confirm-OwnedWindowClose $case ([IntPtr]9) { $true } } 'Normal close did not terminate'
$case = New-Sample; $case.ExitCode=7
Expect-Missing { Confirm-OwnedWindowClose $case ([IntPtr]9) { !$case.HasExited } } 'Normal close outcome unconfirmed'
$case = New-Sample
Expect-Missing { Confirm-OwnedWindowClose $case ([IntPtr]9) { $true } } 'Normal close outcome unconfirmed'
'Seven close transition checks passed.'
