$ErrorActionPreference = 'Stop'
$file = Join-Path $PSScriptRoot '../src/task_scheduler.ps1'
$errors = $null
$ast = [Management.Automation.Language.Parser]::ParseFile((Resolve-Path $file), [ref]$null, [ref]$errors)
if ($errors) { throw 'Invalid scheduler script' }
# Load only the actual function definitions. No scheduler object is created.
foreach ($fn in $ast.FindAll({param($n) $n -is [Management.Automation.Language.FunctionDefinitionAst]}, $false)) {
    . ([ScriptBlock]::Create($fn.Extent.Text))
}

$sid = 'S-1-5-18'
$alias = [Security.Principal.SecurityIdentifier]::new($sid).Translate([Security.Principal.NTAccount]).Value
$payload = 'C:\Synthetic\kareero.exe'
$request = @{marker='01234567-89ab-cdef-0123-456789abcdef';executable=$payload;workerArgument='--campaign-sign-in-worker'}
$ns = 'http://schemas.microsoft.com/windows/2004/02/mit/task'
function Collection($item) {
    $collection = [pscustomobject]@{Count=1;Value=$item}
    $collection | Add-Member ScriptMethod Item { param($index) if ($index -ne 1) {throw 'index'}; $this.Value }
    return $collection
}
function TaskXml($Principal, $Context='run-as') {
    return "<Task xmlns='$ns'><Principals>$Principal</Principals><Actions Context='$Context'/></Task>"
}
function SyntheticTask {
    $principal = @{UserId=$sid;LogonType=3;RunLevel=0}
    $trigger = @{Type=9;Enabled=$true;UserId=$sid;Repetition=@{}}
    $action = @{Type=0;Path=$payload;Arguments=$request.workerArgument;WorkingDirectory=[IO.Path]::GetDirectoryName($payload)}
    return @{Xml=(TaskXml "<Principal id='run-as'><UserId>$sid</UserId></Principal>");Definition=@{
        RegistrationInfo=@{Source="urn:kareero:campaign-worker:$($request.marker)"};Principal=$principal
        Triggers=(Collection $trigger);Actions=(Collection $action)
        Settings=@{MultipleInstances=2;ExecutionTimeLimit='PT0S'}
    }}
}
function Expect($task,$expected,$label) {
    if ((Test-OwnedTask $task $request $sid) -ne $expected) { throw "Unexpected ownership: $label" }
}
$task = SyntheticTask
Expect $task $true 'two explicit SIDs'
$task.Definition.Principal.UserId = $alias
$task.Definition.Triggers.Value.UserId = $alias
Expect $task $true 'two independently resolved account names'
$task.Definition.Principal.UserId = $null
Expect $task $true 'registered principal XML plus named trigger'
$task.Definition.Principal.UserId = 'S-1-5-19'
Expect $task $false 'foreign COM principal despite matching XML'
$task.Definition.Principal.UserId = $sid
$task.Definition.Triggers.Value.UserId = ''
Expect $task $false 'all-users trigger'
$task.Definition.Triggers.Value.UserId = 'S-1-5-19'
Expect $task $false 'foreign trigger'
$task = SyntheticTask
$task.Definition.Principal.UserId = ''
foreach ($principal in @("<Principal id='run-as'><UserId>S-1-5-19</UserId></Principal>",
        "<Principal id='run-as'><GroupId>$sid</GroupId></Principal>",
        "<Principal id='run-as'><UserId>$sid</UserId><GroupId>$sid</GroupId></Principal>",
        "<Principal id='run-as'><UserId>$sid</UserId><UserId>$sid</UserId></Principal>",
        "<Principal id='run-as'><UserId>$sid</UserId></Principal><Principal id='other'><UserId>$sid</UserId></Principal>",
        "<Principal id='run-as'/>")) {
    $task.Xml = TaskXml $principal
    Expect $task $false 'ambiguous, foreign or missing registered principal'
}
$task.Xml = TaskXml "<Principal id='other'><UserId>$sid</UserId></Principal>"
Expect $task $false 'action context'
$task.Xml = "<!DOCTYPE Task [<!ENTITY local 'value'>]>" + (TaskXml "<Principal id='run-as'><UserId>$sid</UserId></Principal>")
Expect $task $false 'DTD'
$task.Xml = '<Task/>'
Expect $task $false 'missing registered identity'
$task = SyntheticTask
$task.Definition.Principal.UserId = $alias
$task.Definition.Principal.LogonType = 5
Expect $task $false 'service-account logon'
$task.Definition.Principal.LogonType = 3
$task.Definition.RegistrationInfo.Source = 'other'
Expect $task $false 'unrelated source marker'
Write-Output 'Scheduler identity cases passed'
