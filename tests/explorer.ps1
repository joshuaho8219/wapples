# Temporary: from when on a new Explorer stands it that its taskbar is hidden, and how that can be told.
Add-Type -TypeDefinition @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class W {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int n);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out int pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  delegate bool E(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(E e, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, E e, IntPtr l);
  static string C(IntPtr h) { var s = new StringBuilder(200); GetClassName(h, s, 200); return s.ToString() + (IsWindowVisible(h) ? "+" : "-"); }
  public static List<string> All(int pid) { var v = new List<string>(); EnumWindows((h, l) => { int p; GetWindowThreadProcessId(h, out p); if (p == pid) { v.Add(C(h)); if (C(h).StartsWith("Shell_TrayWnd")) EnumChildWindows(h, (c, m) => { v.Add("  " + C(c)); return true; }, IntPtr.Zero); } return true; }, IntPtr.Zero); return v; }
  public static int Pid(IntPtr h) { int p; GetWindowThreadProcessId(h, out p); return p; }
}
"@
function Crashes($since) { @(Get-WinEvent -FilterHashtable @{ LogName = "Application"; Id = 1000; StartTime = $since } -ErrorAction SilentlyContinue | Where-Object { $_.Message -match "explorer" }).Count }
function Fresh {
  # A new Explorer, as soon as it has a taskbar
  Get-Process explorer -ErrorAction SilentlyContinue | Stop-Process -Force; $sw = [Diagnostics.Stopwatch]::StartNew(); Start-Sleep -Milliseconds 300
  while ([W]::FindWindow("Shell_TrayWnd", [NullString]::Value) -eq [IntPtr]::Zero) { Start-Sleep -Milliseconds 20; if ($sw.ElapsedMilliseconds -gt 4000) { Start-Process explorer.exe; $sw.Restart() } }
  [W]::FindWindow("Shell_TrayWnd", [NullString]::Value)
}
function Age($id) { ((Get-Date) - (Get-Process -Id $id).StartTime).TotalSeconds }
"build $([Environment]::OSVersion.Version)"; Start-Sleep 5
$h = Fresh; $id = [W]::Pid($h); $seen = @{}; $t = [Diagnostics.Stopwatch]::StartNew()
while ($t.ElapsedMilliseconds -lt 9000) { $a = Age $id; foreach ($w in [W]::All($id)) { if (-not $seen[$w]) { $seen[$w] = 1; "{0:0.00} s  {1}" -f $a, $w } }; Start-Sleep -Milliseconds 25 }
foreach ($wait in 0, 0.3, 0.6, 1, 1.5, 2, 3, 4, 6) {
  $h = Fresh; $id = [W]::Pid($h); $began = Get-Date; $a = Age $id; Start-Sleep -Milliseconds ($wait * 1000); $b = Age $id; [W]::ShowWindow($h, 0) | Out-Null; $alive = $true; $t = [Diagnostics.Stopwatch]::StartNew()
  while ($alive -and $t.ElapsedMilliseconds -lt 7000) { Start-Sleep -Milliseconds 50; $alive = [bool](Get-Process -Id $id -ErrorAction SilentlyContinue) }
  "a taskbar at {0:0.00} s, hidden at {1:0.00} s: {2} after {3:0.0} s; visible again {4}; crashes {5}" -f $a, $b, $(if ($alive) { "alive" } else { "GONE" }), ($t.ElapsedMilliseconds / 1000), $(if ($alive) { [W]::IsWindowVisible($h) }), (Crashes $began)
}
