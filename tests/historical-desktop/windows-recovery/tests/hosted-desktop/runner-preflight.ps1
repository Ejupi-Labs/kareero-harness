param([Parameter(Mandatory=$true)][string]$Artifact, [Parameter(Mandatory=$true)][string]$UserNonce, [switch]$AccountOnly)
$ErrorActionPreference = 'Stop'
# This measures this process and input desktop, not a launched app or a driver.
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class HostedDesktopProbe {
 [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
 [DllImport("kernel32.dll", SetLastError=true)] public static extern bool ProcessIdToSessionId(uint p,out uint s);
 [DllImport("kernel32.dll")] public static extern uint WTSGetActiveConsoleSessionId();
 [DllImport("user32.dll",SetLastError=true)] public static extern IntPtr GetThreadDesktop(uint t);
 [DllImport("user32.dll",SetLastError=true)] public static extern IntPtr OpenInputDesktop(uint f,bool i,uint a);
 [DllImport("user32.dll",SetLastError=true)] public static extern bool CloseDesktop(IntPtr h);
 [DllImport("user32.dll",SetLastError=true,CharSet=CharSet.Unicode)] public static extern bool GetUserObjectInformation(IntPtr h,int i,StringBuilder v,uint n,out uint l);
 [DllImport("advapi32.dll",SetLastError=true)] public static extern bool GetTokenInformation(IntPtr t,int c,IntPtr b,int n,out int l);
 [DllImport("advapi32.dll")] public static extern IntPtr GetSidSubAuthorityCount(IntPtr sid);
 [DllImport("advapi32.dll")] public static extern IntPtr GetSidSubAuthority(IntPtr sid,uint i);
 public static string Name(IntPtr h) { if(h==IntPtr.Zero)return null; var b=new StringBuilder(256);uint n;return GetUserObjectInformation(h,2,b,512,out n)?b.ToString():null; }
 public static int TokenNumber(IntPtr token,int type) {int n;GetTokenInformation(token,type,IntPtr.Zero,0,out n);if(n<=0)throw new InvalidOperationException("Token query size");IntPtr p=Marshal.AllocHGlobal(n);try{if(!GetTokenInformation(token,type,p,n,out n))throw new InvalidOperationException("Token query");if(type==20)return Marshal.ReadInt32(p);IntPtr sid=Marshal.ReadIntPtr(p);byte count=Marshal.ReadByte(GetSidSubAuthorityCount(sid));if(count==0)throw new InvalidOperationException("Integrity SID");return Marshal.ReadInt32(GetSidSubAuthority(sid,(uint)(count-1)));}finally{Marshal.FreeHGlobal(p);}}
}
"@
if ($AccountOnly) {
  $token = [Security.Principal.WindowsIdentity]::GetCurrent().Token
  [ordered]@{
    elevated=([HostedDesktopProbe]::TokenNumber($token,20) -ne 0)
    integrity=[HostedDesktopProbe]::TokenNumber($token,25)
    architecture=[Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture.ToString()
  } | ConvertTo-Json -Compress
  return
}
$desktop = [HostedDesktopProbe]::OpenInputDesktop(0,$false,1)
try {
  $inputName = [HostedDesktopProbe]::Name($desktop)
  $threadName = [HostedDesktopProbe]::Name([HostedDesktopProbe]::GetThreadDesktop([HostedDesktopProbe]::GetCurrentThreadId()))
  [uint32]$session = 0
  $sessionKnown = [HostedDesktopProbe]::ProcessIdToSessionId([uint32]$PID,[ref]$session)
  $console = [HostedDesktopProbe]::WTSGetActiveConsoleSessionId()
  $token = [Security.Principal.WindowsIdentity]::GetCurrent().Token
  $elevated = [HostedDesktopProbe]::TokenNumber($token,20) -ne 0
  $integrity = [HostedDesktopProbe]::TokenNumber($token,25)
  $item = Get-Item -LiteralPath $Artifact
  $f = [IO.File]::Open($item.FullName,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
  try { $reader = [IO.BinaryReader]::new($f); if($reader.ReadUInt16() -ne 0x5A4D){throw 'ARTIFACT_NOT_PE'};$f.Position=0x3c;$offset=$reader.ReadInt32();if($offset -lt 64 -or $offset -gt ($f.Length-6)){throw 'ARTIFACT_NOT_PE'};$f.Position=$offset;if($reader.ReadUInt32() -ne 0x4550){throw 'ARTIFACT_NOT_PE'};$machine=$reader.ReadUInt16() } finally {$f.Dispose()}
  $versions = @(); foreach($key in @('HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}','HKCU:\Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}')) { $v=(Get-ItemProperty -LiteralPath $key -Name pv -ErrorAction SilentlyContinue).pv; if($v -match '^\d+\.\d+\.\d+\.\d+$' -and $v -ne '0.0.0.0'){$versions += $v} }
  $result = [ordered]@{
    schema='windows-desktop-preflight-v1'; userProof=[Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($UserNonce + ':' + [Security.Principal.WindowsIdentity]::GetCurrent().User.Value))).ToLowerInvariant(); machine=('{0:X4}' -f $machine); artifactSha256=(Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash.ToLowerInvariant(); artifactBytes=$item.Length
    osArchitecture=[Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString(); processArchitecture=[Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture.ToString()
    sessionKnown=$sessionKnown; sameActiveConsole=($sessionKnown -and $console -ne [uint32]::MaxValue -and $session -eq $console)
    inputDesktopOpened=($desktop -ne [IntPtr]::Zero); inputDesktopDefault=($inputName -eq 'Default'); sameThreadDesktop=($null -ne $inputName -and $inputName -eq $threadName)
    runnerElevated=$elevated; runnerIntegrityRid=$integrity; registeredWebViewVersions=@($versions | Sort-Object -Unique)
    actualAppToken='UNMEASURED'; actualWebViewPath='UNMEASURED'; interactiveInput='UNMEASURED'; supportedOwner='NOT_IMPLEMENTED'; coldReopen='INCOMPLETE'; displayChecks='INCOMPLETE'
  }
  $result | ConvertTo-Json -Compress
  if($machine -ne 0xAA64){throw 'ARTIFACT_NOT_ARM64'}
} finally { if($desktop -ne [IntPtr]::Zero){[void][HostedDesktopProbe]::CloseDesktop($desktop)} }
