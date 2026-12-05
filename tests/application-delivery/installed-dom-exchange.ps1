# One command per sequence in the directory created by the bound qualification image.
function Invoke-InstalledDomRequest {
    param(
        [Parameter(Mandatory)][string]$Directory,
        [Parameter(Mandatory)][int]$Sequence,
        [Parameter(Mandatory)][ValidateSet('press','heading','goal_detail','text','fill','select','check','candidate','choice')][string]$Action,
        [Parameter(Mandatory)][string]$Name,
        [string]$Value,
        [ValidateRange(1000,100000)][int]$TimeoutMs = 12000
    )
    $hasValue = $PSBoundParameters.ContainsKey('Value')
    if ($Sequence -lt 1 -or $hasValue -ne ($Action -cin @('fill','select','candidate','choice'))) {
        throw 'Invalid DOM request.'
    }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while (![IO.Directory]::Exists($Directory) -and $clock.ElapsedMilliseconds -lt 3000) {
        Start-Sleep -Milliseconds 50
    }
    $folder = Get-Item -LiteralPath $Directory -ErrorAction Stop
    if (!$folder.PSIsContainer -or ($folder.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Test image exchange directory unavailable.'
    }
    $requestPath = Join-Path $Directory "request-$Sequence.json"
    $replyPath = Join-Path $Directory "reply-$Sequence.json"
    if ((Test-Path -LiteralPath $requestPath) -or (Test-Path -LiteralPath $replyPath)) {
        throw 'Test image sequence already used.'
    }
    $request = [ordered]@{seq=$Sequence;action=$Action;name=$Name;timeoutMs=$TimeoutMs}
    if ($hasValue) { $request.value = $Value }
    $data = [Text.Encoding]::UTF8.GetBytes(($request | ConvertTo-Json -Compress))
    $temporary = $requestPath + '.tmp'
    $writer = [IO.File]::Open($temporary,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
    try { $writer.Write($data,0,$data.Length) } finally { $writer.Dispose() }
    [IO.File]::Move($temporary,$requestPath)
    $clock.Restart()
    while (![IO.File]::Exists($replyPath)) {
        if ($clock.ElapsedMilliseconds -ge ($TimeoutMs + 3000)) { throw 'Test image reply not observed.' }
        Start-Sleep -Milliseconds 50
    }
    $replyFile = Get-Item -LiteralPath $replyPath -ErrorAction Stop
    if (($replyFile.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $replyFile.Length -gt 1024) {
        throw 'Invalid test image reply file.'
    }
    $reply = [IO.File]::ReadAllText($replyPath) | ConvertFrom-Json -ErrorAction Stop
    $keys = @($reply.PSObject.Properties.Name)
    $hasPage = 'page' -cin $keys
    if ($keys.Count -ne (3 + [int]$hasPage) -or 'seq' -cnotin $keys -or 'status' -cnotin $keys -or 'choice' -cnotin $keys -or
        ($reply.seq -isnot [int] -and $reply.seq -isnot [long]) -or $reply.seq -ne $Sequence -or
        ($reply.choice -isnot [int] -and $reply.choice -isnot [long]) -or
        $reply.status -isnot [string] -or $reply.status -cnotin @('done','ambiguous','unavailable','uncertain','invalid')) {
        throw 'Invalid test image reply.'
    }
    if ($hasPage -and ($Action -cne 'goal_detail' -or
        $reply.page -cnotin @('today','loading','missing','unavailable','detail-ready'))) {
        throw 'Invalid test image goal page.'
    }
    if ($Action -ceq 'goal_detail' -and $reply.status -ceq 'done' -and
        (!$hasPage -or $reply.page -cne 'detail-ready')) { throw 'The ready goal detail was not observed.' }
    if ($Action -ceq 'choice' -and $reply.status -ceq 'done') {
        if ($reply.choice -notin @(1,2)) { throw 'Invalid test image choice.' }
    } elseif ($reply.choice -ne 0) { throw 'Unexpected test image choice.' }
    return $reply
}
