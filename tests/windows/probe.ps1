# Temporary: whether glass gets its pictures from the compositor for an ordinary user, in a session of their own.
param([string]$Exe, [string]$Out = "shots")
. "$PSScriptRoot/lib.ps1"
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public static class User {
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool SaferCreateLevel(uint scope, uint level, uint open, out IntPtr h, IntPtr r);
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool SaferComputeTokenFromLevel(IntPtr level, IntPtr tok, out IntPtr res, uint flags, IntPtr r);
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool SetTokenInformation(IntPtr tok, int cls, ref LABEL l, int len);
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool GetTokenInformation(IntPtr tok, int cls, IntPtr p, int len, out int need);
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool OpenProcessToken(IntPtr p, uint access, out IntPtr tok);
  [DllImport("advapi32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern bool ConvertStringSidToSid(string s, out IntPtr sid);
  [DllImport("advapi32.dll")] static extern IntPtr GetSidSubAuthority(IntPtr sid, uint i);
  [DllImport("advapi32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern bool CreateProcessAsUser(IntPtr tok, string app, StringBuilder cmd, IntPtr a, IntPtr b, bool inherit, uint flags, IntPtr env, string dir, ref SI si, out PI pi);
  [StructLayout(LayoutKind.Sequential)] struct LABEL { public IntPtr Sid; public uint Attr; }
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] struct SI { public int cb; public string a, desktop, title; public int x, y, w, h, cx, cy, fill, flags; public short show, r2; public IntPtr r3, i, o, e; }
  [StructLayout(LayoutKind.Sequential)] struct PI { public IntPtr proc, thread; public int pid, tid; }
  static void Ok(bool b, string what) { if (!b) throw new Exception(what + ": " + Marshal.GetLastWin32Error()); }
  // Start a program with a standard user's rights.
  public static int Start(string cmd) {
    IntPtr level, tok, sid; SI si = new SI(); PI pi;
    Ok(SaferCreateLevel(2, 0x20000, 1, out level, IntPtr.Zero), "level");
    Ok(SaferComputeTokenFromLevel(level, IntPtr.Zero, out tok, 0, IntPtr.Zero), "token");
    Ok(ConvertStringSidToSid("S-1-16-8192", out sid), "sid");
    LABEL l = new LABEL(); l.Sid = sid; l.Attr = 0x20;
    Ok(SetTokenInformation(tok, 25, ref l, Marshal.SizeOf(typeof(LABEL)) + 12), "integrity");
    si.cb = Marshal.SizeOf(typeof(SI)); si.desktop = "winsta0\\default";
    Ok(CreateProcessAsUser(tok, null, new StringBuilder(cmd), IntPtr.Zero, IntPtr.Zero, false, 0, IntPtr.Zero, null, ref si, out pi), "start " + cmd);
    return pi.pid;
  }
  // 8192 is a standard user's, 12288 an administrator's.
  public static int Level(int pid) {
    IntPtr tok; int n; Ok(OpenProcessToken(System.Diagnostics.Process.GetProcessById(pid).Handle, 8, out tok), "open token");
    IntPtr p = Marshal.AllocHGlobal(256); Ok(GetTokenInformation(tok, 25, p, 256, out n), "read token");
    return Marshal.ReadInt32(GetSidSubAuthority(Marshal.ReadIntPtr(p), 0));
  }
}
"@
$env:WAPPLES_VERBOSE = "1"
$d = "C:\probe"; New-Item -ItemType Directory -Force $d | Out-Null
Copy-Item $Exe, (Join-Path (Split-Path $Exe) "recorder.exe") $d; Copy-Item "$PSScriptRoot/*.ps1" $d
icacls $d /grant "Everyone:(OI)(CI)F" /T | Out-Null
@'
$d = "C:\probe"; $env:WAPPLES_VERBOSE = "1"
& {
  "user $env:USERNAME, session $((Get-Process -Id $PID).SessionId); $((whoami /groups | Select-String 'Mandatory Label') -replace '\s+', ' ')"
  "services: $((Get-Service 'CaptureService*' | ForEach-Object { "$($_.Name) $($_.Status)" }) -join ', ')"
  Add-Type -AssemblyName System.Windows.Forms; "screen: $([System.Windows.Forms.Screen]::PrimaryScreen.Bounds)"
  foreach ($i in 1..3) { $t = [Diagnostics.Stopwatch]::StartNew(); $q = Start-Process "$d\wapples.exe" -ArgumentList "--check-glass" -PassThru; $null = $q.Handle; $null = $q.WaitForExit(9000); "check ${i}: exit $($q.ExitCode) after $($t.ElapsedMilliseconds) ms" }
  Get-Content "$env:LOCALAPPDATA\Wapples\wapples.log", "$env:APPDATA\Wapples\wapples.log" -ErrorAction SilentlyContinue
} *> "$d\inner.txt"
& "$d\live.ps1" -Exe "$d\wapples.exe" -Out "$d\shots" -Quick *> "$d\live.txt"
"done" | Set-Content "$d\done.txt"
'@ | Set-Content "$d\inner.ps1" -Encoding utf8

"==== An ordinary user"
$pw = "Wa1!" + [guid]::NewGuid().ToString("N").Substring(0, 10)
net user wtest $pw /add | Out-Null; net localgroup "Remote Desktop Users" wtest /add | Out-Null
$ts = "HKLM:\SYSTEM\CurrentControlSet\Control\Terminal Server"
Set-ItemProperty $ts fDenyTSConnections 0; Set-ItemProperty "HKLM:\SYSTEM\CurrentControlSet\Control\Lsa" DisableLoopbackCheck 1
New-Item -Force "HKLM:\SOFTWARE\Policies\Microsoft\Windows\OOBE" | Out-Null; Set-ItemProperty "HKLM:\SOFTWARE\Policies\Microsoft\Windows\OOBE" DisablePrivacyExperience 1
$sys = "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System"; Set-ItemProperty $sys EnableFirstLogonAnimation 0; Set-ItemProperty $sys dontdisplaylastusername 1
Enable-NetFirewallRule -DisplayGroup "Remote Desktop" -ErrorAction SilentlyContinue
New-Item -Force "HKCU:\Software\Microsoft\Terminal Server Client" | Out-Null; Set-ItemProperty "HKCU:\Software\Microsoft\Terminal Server Client" AuthenticationLevelOverride 0
cmdkey /generic:TERMSRV/127.0.0.2 "/user:$env:COMPUTERNAME\wtest" "/pass:$pw" | Out-Null
function Theirs { Get-Process explorer -IncludeUserName -ErrorAction SilentlyContinue | Where-Object { $_.UserName -like "*wtest" } }
function Connect($ssp) {
  Set-ItemProperty "$ts\WinStations\RDP-Tcp" UserAuthentication $ssp; Set-ItemProperty "$ts\WinStations\RDP-Tcp" SecurityLayer (2 * $ssp); Restart-Service TermService -Force; Start-Sleep 3
  "screen mode id:i:1","desktopwidth:i:1920","desktopheight:i:1080","session bpp:i:32","enablecredsspsupport:i:$ssp","authentication level:i:0","prompt for credentials:i:0","redirectclipboard:i:0","redirectprinters:i:0","redirectsmartcards:i:0","redirectdrives:i:0","audiomode:i:2","allow desktop composition:i:1","allow font smoothing:i:1","disable wallpaper:i:0" | Set-Content "$([Environment]::GetFolderPath('MyDocuments'))\Default.rdp" -Encoding unicode
  Start-Process mstsc "/v:127.0.0.2" -PassThru
}
$m = Connect 1; foreach ($i in 1..15) { Start-Sleep 2; if (Theirs) { break } }; Shot "a-outer"
if (-not (Theirs)) {
  "saved credentials did not do it"; Stop-Process $m -Force -ErrorAction SilentlyContinue; $m = Connect 0; Start-Sleep 9; $m.Refresh(); [U]::SetForegroundWindow($m.MainWindowHandle) | Out-Null; Start-Sleep 1; Shot "a2-outer"
  Write-Keys "wtest{TAB}"; Start-Sleep -Milliseconds 400; Write-Keys ($pw -replace '([+^%~(){}\[\]])', '{$1}'); Start-Sleep -Milliseconds 400; Shot "a3-outer"; Write-Keys "{ENTER}"
  foreach ($i in 1..25) { Start-Sleep 2; if (Theirs) { break } }; Shot "a4-outer"
}
"their Explorer: $((Theirs | ForEach-Object { "$($_.Id) in session $($_.SessionId), rights $([User]::Level($_.Id))" }) -join ', ')"; qwinsta
if (Theirs) {
  Start-Sleep 12; Shot "b-outer"
  $a = New-ScheduledTaskAction -Execute "C:\Program Files\PowerShell\7\pwsh.exe" -Argument "-NoProfile -ExecutionPolicy Bypass -File $d\inner.ps1"
  $who = New-ScheduledTaskPrincipal -UserId "$env:COMPUTERNAME\wtest" -LogonType Interactive -RunLevel Limited
  Register-ScheduledTask wprobe -Action $a -Principal $who -Settings (New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries) | Out-Null; Start-ScheduledTask wprobe
  foreach ($i in 1..130) { if (Test-Path "$d\done.txt") { break }; Start-Sleep 2; if ($i -eq 20) { Shot "c-outer" } }
  "finished: $(Test-Path "$d\done.txt"); task: $((Get-ScheduledTaskInfo wprobe).LastTaskResult)"; Shot "d-outer"
  "---- inner"; Get-Content "$d\inner.txt" -ErrorAction SilentlyContinue
  "---- live"; Get-Content "$d\live.txt" -ErrorAction SilentlyContinue
  $sid = (Theirs | Select-Object -First 1).SessionId; if ($sid) { logoff $sid }; Start-Sleep 3
}
Stop-Process $m -Force -ErrorAction SilentlyContinue

"finished"
Copy-Item "$d\shots\*.png" $Out -ErrorAction SilentlyContinue
Finish
