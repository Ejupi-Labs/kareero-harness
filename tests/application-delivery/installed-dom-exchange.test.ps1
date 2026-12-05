$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. (Join-Path $PSScriptRoot 'installed-dom-exchange.ps1')

$root = Join-Path ([IO.Path]::GetTempPath()) ('kareero-dom-exchange-' + [guid]::NewGuid().ToString('N'))
$first = Join-Path $root 'dom-first'
$cold = Join-Path $root 'dom-cold'
$null = [IO.Directory]::CreateDirectory($first)
$null = [IO.Directory]::CreateDirectory($cold)
$worker = [powershell]::Create()
$null = $worker.AddScript({
    param($first,$cold)
    $ErrorActionPreference = 'Stop'
    foreach ($case in @(
        @{dir=$first;seq=1;action='press';choice=0;status='done'},
        @{dir=$first;seq=2;action='fill';choice=0;status='done'},
        @{dir=$first;seq=3;action='choice';choice=2;status='done'},
        @{dir=$first;seq=4;action='check';choice=0;status='ambiguous'},
        @{dir=$first;seq=5;action='text';choice=0;status='done'},
        @{dir=$cold;seq=1;action='heading';choice=0;status='done'},
        @{dir=$cold;seq=2;action='goal_detail';choice=0;status='unavailable';page='missing'},
        @{dir=$cold;seq=3;action='goal_detail';choice=0;status='done';page='today'},
        @{dir=$cold;seq=4;action='goal_detail';choice=0;status='done';page='detail-ready'}
    )) {
        $seq = $case.seq
        $path = Join-Path $case.dir "request-$seq.json"
        $watch = [Diagnostics.Stopwatch]::StartNew()
        while (![IO.File]::Exists($path)) {
            if ($watch.ElapsedMilliseconds -gt 3000) { throw 'Synthetic request missing.' }
            Start-Sleep -Milliseconds 10
        }
        $request = [IO.File]::ReadAllText($path) | ConvertFrom-Json
        if ($request.seq -ne $seq -or $request.action -cne $case.action -or $request.timeoutMs -ne 1000) { throw 'Different request.' }
        if ($request.action -ceq 'fill' -and $request.value -cne "sample `"line`"`n+") { throw 'Fill value differs.' }
        if ($request.action -ceq 'choice' -and ($request.name -cne 'First' -or $request.value -cne 'Second')) { throw 'Choice differs.' }
        if ($request.action -ceq 'press' -and 'value' -cin @($request.PSObject.Properties.Name)) { throw 'Unexpected value.' }
        $path = Join-Path $case.dir "reply-$seq.json"
        $responseSeq = if ($seq -eq 5) { $seq - 1 } else { $seq }
        $fields = @{seq=$responseSeq;choice=$case.choice;status=$case.status}
        if ($case.ContainsKey('page')) { $fields.page = $case.page }
        $reply = $fields | ConvertTo-Json -Compress
        [IO.File]::WriteAllText($path + '.tmp',$reply)
        [IO.File]::Move($path + '.tmp',$path)
    }
}).AddArgument($first).AddArgument($cold)
$task = $worker.BeginInvoke()
try {
    $reply = Invoke-InstalledDomRequest $first 1 press 'Today' -TimeoutMs 1000
    if ($reply.status -cne 'done' -or $reply.choice -ne 0) { throw 'Press not acknowledged.' }
    $null = Invoke-InstalledDomRequest $first 2 fill 'Message' "sample `"line`"`n+" -TimeoutMs 1000
    if ((Invoke-InstalledDomRequest $first 3 choice 'First' 'Second' -TimeoutMs 1000).choice -ne 2) { throw 'Wrong branch.' }
    if ((Invoke-InstalledDomRequest $first 4 check 'Fact' -TimeoutMs 1000).status -cne 'ambiguous') { throw 'Ambiguity lost.' }
    $rejected = $false
    try { $null = Invoke-InstalledDomRequest $first 5 text 'Status' -TimeoutMs 1000 } catch { $rejected = $true }
    if (!$rejected) { throw 'Accepted a mismatched reply sequence.' }
    $rejected = $false
    try { $null = Invoke-InstalledDomRequest $first 1 press 'Today' -TimeoutMs 1000 } catch { $rejected = $true }
    if (!$rejected) { throw 'Reused an existing action sequence.' }
    $null = Invoke-InstalledDomRequest $cold 1 heading 'Today' -TimeoutMs 1000
    if ((Invoke-InstalledDomRequest $cold 2 goal_detail 'Goal' -TimeoutMs 1000).page -cne 'missing') { throw 'Missing page evidence lost.' }
    $rejected = $false
    try { $null = Invoke-InstalledDomRequest $cold 3 goal_detail 'Goal' -TimeoutMs 1000 } catch { $rejected = $true }
    if (!$rejected) { throw 'A Today card was accepted as goal detail.' }
    if ((Invoke-InstalledDomRequest $cold 4 goal_detail 'Goal' -TimeoutMs 1000).page -cne 'detail-ready') { throw 'Goal detail missing.' }
    $null = $worker.EndInvoke($task)
    if ($worker.HadErrors) { throw 'Synthetic responder failed.' }
    Write-Output 'DOM exchange round-trip, correlated failure, single publication and cold sequence passed.'
} finally {
    $worker.Stop()
    $worker.Dispose()
    foreach ($dir in @($first,$cold)) {
        foreach ($seq in 1..5) {
            foreach ($leaf in @("request-$seq.json","reply-$seq.json","request-$seq.json.tmp","reply-$seq.json.tmp")) {
                [IO.File]::Delete((Join-Path $dir $leaf))
            }
        }
        [IO.Directory]::Delete($dir)
    }
    [IO.Directory]::Delete($root)
}
