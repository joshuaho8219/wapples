# Temporary: with whose rights, and next to what kind of Explorer, views from the compositor can be had.
param([string]$Exe)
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
function Try-It($when) {
  foreach ($who in "admin", "user") {
    $n = (Get-Content $Log -ErrorAction SilentlyContinue).Count; $t = [Diagnostics.Stopwatch]::StartNew()
    if ($who -eq "admin") { $q = Start-Process $Exe -ArgumentList "--check-glass" -PassThru; $null = $q.Handle } else { $q = Get-Process -Id ([User]::Start("`"$Exe`" --check-glass")); $null = $q.Handle }
    $done = $q.WaitForExit(9000); $ms = $t.ElapsedMilliseconds; $c = if ($done) { $q.ExitCode } else { "hangs" }; if (-not $done) { Stop-Process $q -Force }
    $l = @(Get-Content $Log -ErrorAction SilentlyContinue | Select-Object -Skip $n) -join " // "
    "$when, ${who}: $(if ($c -eq 0) { 'works' } else { "no ($c)" }) after $ms ms  $l"
  }
}
function Shell { $x = Get-Process explorer -ErrorAction SilentlyContinue | Select-Object -First 1; if ($x) { "Explorer $([User]::Level($x.Id)), taskbar $([U]::Tray() -ne [IntPtr]::Zero); capture service: $((Get-Service 'CaptureService*' | ForEach-Object { "$($_.Name) $($_.Status)" }) -join ', ')" } else { "no Explorer" } }
"---- as it is"; Shell; Try-It "as it is"; Try-It "again"
"---- without Explorer"; Get-Process explorer -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1; Shell; Try-It "none"
Start-Sleep 3; if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { Start-Process explorer.exe }
"---- a new one with an administrator's rights"; $t0 = Get-Date; foreach ($s in 1, 4, 8, 15, 25) { while (((Get-Date) - $t0).TotalSeconds -lt $s) { Start-Sleep -Milliseconds 100 }; Shell; Try-It "$s s after its start" }
"---- a new one with a user's rights"; Get-Process explorer -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 3; Get-Process explorer -ErrorAction SilentlyContinue | Stop-Process -Force; [User]::Start("$env:SystemRoot\explorer.exe") | Out-Null
$t0 = Get-Date; foreach ($s in 2, 6, 12, 20, 40) { while (((Get-Date) - $t0).TotalSeconds -lt $s) { Start-Sleep -Milliseconds 100 }; if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { "gone again"; [User]::Start("$env:SystemRoot\explorer.exe") | Out-Null; Start-Sleep 3 }; Shell; Try-It "$s s after its start" }
Get-Service 'Capture*' | Format-Table Name, Status, StartType | Out-String
"finished"
