$ErrorActionPreference = "Continue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing, System.ComponentModel.Primitives, System.Drawing.Primitives, System.Windows.Forms.Primitives @"
using System; using System.Runtime.InteropServices; using System.Text; using System.Windows.Forms;
public struct RECT { public int L, T, R, B; public override string ToString() { return L+","+T+","+R+","+B; } }
[StructLayout(LayoutKind.Sequential)] public struct ABD { public int cb; public IntPtr hWnd; public uint cbk; public uint edge; public RECT rc; public IntPtr lp; }
public static class P {
  [DllImport("shell32.dll")] public static extern IntPtr SHAppBarMessage(uint m, ref ABD d);
  [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint a, uint b, ref RECT r, uint c);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int n);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern int GetSystemMetrics(int i);
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out RECT r, int cb);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  public static string Work() { RECT r = new RECT(); SystemParametersInfo(0x30, 0, ref r, 0); return r.ToString(); }
  public static ABD D(IntPtr h, uint edge, int l, int t, int r, int b) { ABD d = new ABD(); d.cb = Marshal.SizeOf(typeof(ABD)); d.hWnd = h; d.edge = edge; d.rc.L=l; d.rc.T=t; d.rc.R=r; d.rc.B=b; d.cbk = 0x8000+40; return d; }
  public static void Pump(int ms) { var e = Environment.TickCount + ms; while (Environment.TickCount < e) { Application.DoEvents(); System.Threading.Thread.Sleep(10); } }
  public static string Try(bool visible, bool full, bool tool) {
    var f = new Form { FormBorderStyle = FormBorderStyle.None, ShowInTaskbar = false, StartPosition = FormStartPosition.Manual, TopMost = true };
    f.Bounds = full ? new System.Drawing.Rectangle(0,0,1920,30) : new System.Drawing.Rectangle(0,0,1,1);
    var h = f.Handle; if (visible) f.Show(); Pump(200);
    var d = D(h, 1, 0, 0, 1920, 30); var a = SHAppBarMessage(0, ref d);
    d = D(h, 1, 0, 0, 1920, 30); var q = SHAppBarMessage(2, ref d); d.rc.B = d.rc.T + 30; var s = SHAppBarMessage(3, ref d);
    Pump(900); string w = Work();
    d = D(h, 1, 0, 0, 0, 0); SHAppBarMessage(1, ref d); f.Close(); Pump(500);
    return "new=" + a + " query=" + q + " set=" + s + " -> " + w + "   (after remove " + Work() + ")";
  }
}
"@
try { Set-DisplayResolution -Width 1920 -Height 1080 -Force | Out-Null } catch {}
[P]::Pump(1500)
$tray = [P]::FindWindow("Shell_TrayWnd", $null)
"start $([P]::Work())"
"taskbar shown:"
"  visible bar      $([P]::Try($true, $true, $false))"
"  hidden bar       $([P]::Try($false, $true, $false))"
"  hidden 1x1       $([P]::Try($false, $false, $false))"
[P]::ShowWindow($tray, 0) | Out-Null; [P]::Pump(500)
"taskbar SW_HIDE only: $([P]::Work())"
"  visible bar      $([P]::Try($true, $true, $false))"
"  hidden bar       $([P]::Try($false, $true, $false))"
$d = [P]::D($tray, 0, 0, 0, 0, 0); $d.lp = [IntPtr]1; [P]::SHAppBarMessage(10, [ref]$d) | Out-Null; [P]::Pump(900)
"taskbar SW_HIDE + autohide: $([P]::Work())"
"  visible bar      $([P]::Try($true, $true, $false))"
"  hidden bar       $([P]::Try($false, $true, $false))"
[P]::ShowWindow($tray, 5) | Out-Null; [P]::Pump(900)
"taskbar autohide, shown: $([P]::Work())"
"  visible bar      $([P]::Try($true, $true, $false))"
"  hidden bar       $([P]::Try($false, $true, $false))"
$d.lp = [IntPtr]0; [P]::SHAppBarMessage(10, [ref]$d) | Out-Null; [P]::Pump(900)
"restored: $([P]::Work())"

"---- caption buttons.  SM_CXSIZE $([P]::GetSystemMetrics(30)) SM_CYCAPTION $([P]::GetSystemMetrics(4))"
$ps = @("regedit.exe", "charmap.exe", "notepad.exe", "winver.exe", "explorer.exe") | ForEach-Object { Start-Process $_ -PassThru }
Start-Sleep 4
Get-Process | Where-Object { $_.MainWindowHandle -ne 0 } | ForEach-Object {
  $h = $_.MainWindowHandle; $r = New-Object RECT; $f = New-Object RECT; $b = New-Object RECT
  [P]::GetWindowRect($h, [ref]$r) | Out-Null
  [P]::DwmGetWindowAttribute($h, 9, [ref]$f, 16) | Out-Null
  $hr = [P]::DwmGetWindowAttribute($h, 5, [ref]$b, 16)
  $c = New-Object System.Text.StringBuilder 100; [P]::GetClassName($h, $c, 100) | Out-Null
  $hits = ""; $last = -99
  for ($x = $f.R - 2; $x -gt $f.R - 220; $x -= 3) {
    $y = $f.T + 14; $code = [P]::SendMessage($h, 0x84, [IntPtr]::Zero, [IntPtr](($y -shl 16) -bor ($x -band 0xffff))).ToInt64()
    if ($code -ne $last) { $hits += " $($r.R - $x):$code"; $last = $code }
  }
  "$($_.ProcessName) [$c] window $r frame $f  caption-bounds hr=$hr $b  (window-relative; width $($r.R - $r.L))  hits from right:$hits"
}
