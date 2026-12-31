$ErrorActionPreference = "Continue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing @"
using System; using System.Runtime.InteropServices; using System.Text; using System.Collections.Generic;
public struct RECT { public int L, T, R, B; public override string ToString() { return L+","+T+","+R+","+B; } }
public struct PT { public int X, Y; }
public static class P {
  public delegate bool Cb(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(Cb c, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern int GetWindowTextLength(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ScreenToClient(IntPtr h, ref PT p);
  [DllImport("user32.dll")] public static extern IntPtr ChildWindowFromPointEx(IntPtr h, PT p, uint f);
  [DllImport("user32.dll")] public static extern IntPtr SendMessageTimeout(IntPtr h, uint m, IntPtr w, IntPtr l, uint f, uint t, out IntPtr r);
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out RECT r, int cb);
  [DllImport("dwmapi.dll", EntryPoint="DwmGetWindowAttribute")] public static extern int Cloak(IntPtr h, int a, out int r, int cb);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int hh, bool r);
  public static string Cls(IntPtr h) { var s = new StringBuilder(120); GetClassName(h, s, 120); return s.ToString(); }
  static int Hit(IntPtr h, int x, int y) { IntPtr r; if (SendMessageTimeout(h, 0x84, IntPtr.Zero, (IntPtr)((y << 16) | (x & 0xffff)), 2, 200, out r) == IntPtr.Zero) return -99; return (int)r.ToInt64(); }
  static IntPtr Deep(IntPtr h, int x, int y) { for (int i = 0; i < 8; i++) { PT p; p.X = x; p.Y = y; ScreenToClient(h, ref p); var c = ChildWindowFromPointEx(h, p, 1); if (c == IntPtr.Zero || c == h) return h; h = c; } return h; }
  public static List<IntPtr> All() { var l = new List<IntPtr>(); EnumWindows((h, x) => { int c; Cloak(h, 14, out c, 4); if (IsWindowVisible(h) && GetWindowTextLength(h) > 0 && c == 0) l.Add(h); return true; }, IntPtr.Zero); return l; }
  public static string Scan(IntPtr h) {
    RECT r, f, b; GetWindowRect(h, out r); DwmGetWindowAttribute(h, 9, out f, 16); int hr = DwmGetWindowAttribute(h, 5, out b, 16);
    var s = new StringBuilder(); s.Append(Cls(h) + " win " + r + " frame " + f + " bounds " + b + " (w " + (r.R - r.L) + ")");
    foreach (int dy in new[] { 8, 14, 20, 26 }) {
      string a = "", d = ""; int la = -98, ld = -98; string lc = "";
      for (int x = f.R - 2; x > f.R - 200; x -= 3) {
        int y = f.T + dy; int c = Hit(h, x, y); if (c != la) { a += " " + (f.R - x) + ":" + c; la = c; }
        var k = Deep(h, x, y); int e = Hit(k, x, y); string kc = Cls(k); if (e != ld || kc != lc) { d += " " + (f.R - x) + ":" + e + "[" + kc + "]"; ld = e; lc = kc; }
      }
      s.Append("\n   y+" + dy + " top:" + a + "\n        child:" + d);
    }
    return s.ToString();
  }
}
"@
try { Set-DisplayResolution -Width 1920 -Height 1080 -Force | Out-Null } catch {}
Start-Sleep 1
Start-Process explorer.exe "C:\Windows"; Start-Process "msedge.exe" "--no-first-run about:blank"; Start-Process "chrome.exe" "--no-first-run about:blank"; Start-Process "ms-settings:display"; Start-Process taskmgr; Start-Process mmc.exe
Start-Sleep 9
"start"
$n = 0
foreach ($h in [P]::All()) {
  if ([P]::Cls($h) -match "Progman|Shell_") { continue }
  [P]::SetForegroundWindow($h) | Out-Null; [P]::MoveWindow($h, 200 + 40 * $n, 100 + 30 * $n, 1000, 700, $true) | Out-Null; Start-Sleep -Milliseconds 700
  [P]::Scan($h)
  $f = New-Object RECT; [P]::DwmGetWindowAttribute($h, 9, [ref]$f, 16) | Out-Null
  $bmp = New-Object System.Drawing.Bitmap 240, 60; $g = [System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen($f.R - 220, $f.T - 6, 0, 0, $bmp.Size); $g.Dispose()
  $m = New-Object System.IO.MemoryStream; $bmp.Save($m, [System.Drawing.Imaging.ImageFormat]::Png)
  "@@IMG cap-$n"; $s = [Convert]::ToBase64String($m.ToArray()); for ($o = 0; $o -lt $s.Length; $o += 6000) { "@@ " + $s.Substring($o, [Math]::Min(6000, $s.Length - $o)) }
  $n++
}
"end"
