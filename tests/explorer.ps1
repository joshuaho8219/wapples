# Temporary: from when on a new Explorer stands it that its taskbar is hidden, and how that can be told.
Add-Type -TypeDefinition @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text; using System.Threading;
public static class W {
  // A window of our own that goes by the name of the taskbar, in front of Explorer's, as Wapples has one
  delegate IntPtr P(IntPtr h, uint m, IntPtr w, IntPtr l);
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] struct WC { public uint style; public P proc; public int a, b; public IntPtr inst, icon, cur, br; public string menu, name; }
  [StructLayout(LayoutKind.Sequential)] struct MSG { public IntPtr h; public uint m; public IntPtr w, l; public uint t; public int x, y; }
  [DllImport("user32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern ushort RegisterClass(ref WC c);
  [DllImport("user32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern IntPtr CreateWindowEx(uint ex, string c, string t, uint s, int x, int y, int w, int h, IntPtr p, IntPtr m, IntPtr i, IntPtr z);
  [DllImport("user32.dll")] static extern IntPtr DefWindowProc(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern int GetMessage(out MSG m, IntPtr h, uint a, uint b);
  [DllImport("user32.dll")] static extern IntPtr DispatchMessage(ref MSG m);
  [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int t, uint f);
  static P keep = (h, m, w, l) => DefWindowProc(h, m, w, l); public static IntPtr Ours; public static volatile bool First;
  public static void Stand() {
    var t = new Thread(() => { var c = new WC(); c.proc = keep; c.name = "Shell_TrayWnd"; RegisterClass(ref c);
      Ours = CreateWindowEx(0x88, "Shell_TrayWnd", "", 0x80000000, 0, 0, 100, 40, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero); MSG m; while (GetMessage(out m, IntPtr.Zero, 0, 0) > 0) DispatchMessage(ref m); });
    t.IsBackground = true; t.SetApartmentState(ApartmentState.STA); t.Start(); while (Ours == IntPtr.Zero) Thread.Sleep(10);
    var k = new Thread(() => { while (true) { if (First && FindWindow("Shell_TrayWnd", null) != Ours) SetWindowPos(Ours, (IntPtr)(-1), 0, 0, 0, 0, 0x13); Thread.Sleep(10); } }); k.IsBackground = true; k.Start();
  }
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string t);
  public static IntPtr Theirs() { IntPtr h = IntPtr.Zero; while ((h = FindWindowEx(IntPtr.Zero, h, "Shell_TrayWnd", null)) != IntPtr.Zero) if (h != Ours) return h; return IntPtr.Zero; }
  public static void Last() { SetWindowPos(Ours, (IntPtr)(-2), 0, 0, 0, 0, 0x13); SetWindowPos(Ours, (IntPtr)1, 0, 0, 0, 0, 0x13); }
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
  while ([W]::Theirs() -eq [IntPtr]::Zero) { Start-Sleep -Milliseconds 20; if ($sw.ElapsedMilliseconds -gt 4000) { Start-Process explorer.exe; $sw.Restart() } }
  [W]::Theirs()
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

[W]::Stand()
foreach ($k in 1..3) { [W]::First = $true; $h = Fresh; $id = [W]::Pid($h); $began = Get-Date; Start-Sleep 7; "another window by that name in front all the time: $(if (Get-Process -Id $id -ErrorAction SilentlyContinue) { 'alive' } else { 'GONE' }), crashes $(Crashes $began)" }
foreach ($wait in 0.3, 1, 2, 3, 4, 6) { [W]::First = $false; [W]::Last(); $h = Fresh; $id = [W]::Pid($h); $began = Get-Date; Start-Sleep -Milliseconds ($wait * 1000); $b = Age $id; [W]::First = $true; Start-Sleep 6
  "in front from {0:0.00} s on: {1}, crashes {2}" -f $b, $(if (Get-Process -Id $id -ErrorAction SilentlyContinue) { "alive" } else { "GONE" }), (Crashes $began) }
