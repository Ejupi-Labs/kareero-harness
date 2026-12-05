[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('preflight','journey')][string]$Mode
)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
# Only fixed, parent-protected inputs are read. The receipt contains no account names,
# passwords, local paths or raw exceptions. Keep the candidate's real user environment.
$root=Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$reason='HOSTED_CONTEXT_UNAVAILABLE'
$account=$null
$profile=$null
$progress=[ordered]@{}
try {
    $context=Get-Content -Raw -LiteralPath (Join-Path $root 'host.json')|ConvertFrom-Json
    if($context.repository -cne 'Ejupi-Labs/kareero-harness' -or
       $context.check -cne 'windows-installed-data' -or $context.event -cne 'workflow_dispatch' -or $context.attempt -cne '1' -or
       $context.environment -cne 'github-hosted' -or $context.actions -cne 'true' -or
       $context.os -cne 'Windows' -or $context.arch -cne 'ARM64'){throw 'scope'}
    # These four non-secret CI values came from the parent job. Windows created
    # the child's process environment with the logged-on user's loaded profile.
    $env:GITHUB_ACTIONS=$context.actions
    $env:RUNNER_ENVIRONMENT=$context.environment
    $env:RUNNER_OS=$context.os
    $env:RUNNER_ARCH=$context.arch
    $reason='STANDARD_USER_OR_PROFILE_UNAVAILABLE'
    . (Join-Path $PSScriptRoot 'installed-data.ps1')
    $id=[Security.Principal.WindowsIdentity]::GetCurrent()
    $current=$id.User.Value
    $principal=[Security.Principal.WindowsPrincipal]::new($id)
    $local=[Environment]::GetFolderPath('LocalApplicationData')
    $userHome=[Environment]::GetFolderPath('UserProfile')
    $registered=Get-ItemPropertyValue -LiteralPath ("HKLM:/SOFTWARE/Microsoft/Windows NT/CurrentVersion/ProfileList/"+$current) -Name ProfileImagePath -ErrorAction SilentlyContinue
    $profile=Get-StandardUserProfileChecks @{
        actualSid=$current; expectedSid=$context.childSid; controllerSid=$context.parentSid
        administrator=$principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
        hiveLoaded=(Test-LoadedUserHive $id.User)
        profileHome=$userHome; registeredHome=[Environment]::ExpandEnvironmentVariables([string]$registered);environmentHome=$env:USERPROFILE
        knownLocal=$local;environmentLocal=$env:LOCALAPPDATA
        programsPresent=(Test-Path -LiteralPath (Join-Path $local 'Programs/Kareero'))
        dataPresent=(Test-Path -LiteralPath (Join-Path $local 'com.ejupilabs.kareero'))
        webviewOverride=(@(Get-ChildItem Env: | Where-Object Name -like 'WEBVIEW2_*').Count -ne 0)
    }
    Assert-StandardUserProfile $profile
    $reason='STANDARD_TOKEN_UNAVAILABLE'
    $exe=[Diagnostics.Process]::GetCurrentProcess().MainModule.FileName
    $account=& (Join-Path $PSScriptRoot '../hosted-desktop/runner-preflight.ps1') -Artifact $exe -UserNonce $context.nonce -AccountOnly | ConvertFrom-Json
    if($account.elevated -ne $false -or $account.integrity -ne 8192 -or $account.architecture -cne 'Arm64'){throw 'token'}
    $journey=$null
    if($Mode -eq 'journey'){
        $reason='ARCHIVE_BINDING_UNAVAILABLE'
        $pair=Get-Content -Raw -LiteralPath (Join-Path $root 'archives.json')|ConvertFrom-Json
        $reason='INSTALLED_JOURNEY_INCOMPLETE'
        $journey=& (Join-Path $PSScriptRoot 'installed-journey.ps1') -EarlierArchive (Join-Path $root 'earlier.zip') -LaterArchive (Join-Path $root 'later.zip') -EarlierSha256 $pair.earlier -LaterSha256 $pair.later -DisposableRunnerUser -DefaultProgramRoot -Evidence $progress |ConvertFrom-Json
        if($journey.earlierRevision -cne '5d12b0439c704991ef7956d3885c5d006e4016b6' -or
           $journey.laterRevision -cne 'd89209adace8bef5b192953571f5c98a33bc076a' -or
           $journey.desktopWindow -cne 'NOT_RUN' -or
           $journey.damageClass -cne 'OWNED_UPDATED_CLI_DAMAGED' -or
           $journey.defaultProgramRoot -ne $true -or $journey.syntheticData -cne 'SAME_DRAFT_THROUGH_UPGRADE_AND_ROLLBACK' -or
           $journey.databaseBytes -cne 'UNCHANGED_THROUGH_ALL_REPLAYS'){throw 'incomplete'}
    }
    [ordered]@{mode=$Mode;status='PASS';profile=$profile;account=$account;journey=$journey}|ConvertTo-Json -Compress -Depth 8
    exit 0
} catch {
    [ordered]@{mode=$Mode;status='INCOMPLETE';reason=$reason;progress=$progress;profile=$profile;account=$account}|ConvertTo-Json -Compress -Depth 4
    exit 1
}
