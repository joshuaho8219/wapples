# Temporary: how the windows of other widget programs can be told from the rest.
$ErrorActionPreference = "Continue"; $ProgressPreference = "SilentlyContinue"
Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices; using System.Collections.Generic;
public static class W {
  delegate bool P(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(P p, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint c);
  [DllImport("user32.dll", EntryPoint="GetWindowLongPtrW")] static extern IntPtr Get(IntPtr h, int i);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out int v, int n);
  struct R { public int L, T, Ri, B; }
  public static string[] All() {
    var o = new List<string>();
    EnumWindows((h, l) => {
      if (!IsWindowVisible(h)) return true;
      R r; GetWindowRect(h, out r); uint pid; GetWindowThreadProcessId(h, out pid); int c; DwmGetWindowAttribute(h, 14, out c, 4);
      string exe = "?"; try { exe = System.Diagnostics.Process.GetProcessById((int)pid).ProcessName; } catch { }
      var a = new StringBuilder(200); GetClassName(h, a, 200); var t = new StringBuilder(200); GetWindowText(h, t, 200); long x = (long)Get(h, -20);
      string f = ((x & 8) != 0 ? "topmost " : "") + ((x & 0x80) != 0 ? "tool " : "") + ((x & 0x80000) != 0 ? "layered " : "") + ((x & 0x20) != 0 ? "see-through " : "") + ((x & 0x8000000) != 0 ? "noactivate " : "") + ((x & 0x40000) != 0 ? "appwindow " : "") + (GetWindow(h, 4) != IntPtr.Zero ? "owned " : "") + (c != 0 ? "cloaked " : "");
      o.Add(exe + " | " + a + " | " + t + " | " + r.L + "," + r.T + " " + (r.Ri - r.L) + "x" + (r.B - r.T) + " | " + f); return true; }, IntPtr.Zero);
    return o.ToArray();
  }
}
"@
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
New-Item -ItemType Directory -Force shots | Out-Null
function Shot($n) { $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $i = New-Object System.Drawing.Bitmap $b.Width, $b.Height; $g = [System.Drawing.Graphics]::FromImage($i); $g.CopyFromScreen(0, 0, 0, 0, $i.Size); $i.Save("shots/$n.png"); $g.Dispose(); $i.Dispose() }
$before = [W]::All(); "---- before, front to back"; $before
"---- what there is to install"
choco search gadget --limit-output | Select-Object -First 12; choco search widget --limit-output | Select-Object -First 30
foreach ($n in "8gadgetpack", "xwidget", "bewidgets") {
  "---- $n"
  $t0 = Get-Date; choco install $n -y --no-progress --limit-output 2>&1 | Select-Object -Last 6
  Start-Sleep 4; Get-Process | Where-Object { $_.StartTime -gt $t0 } -ErrorAction SilentlyContinue | ForEach-Object { "  running: $($_.ProcessName) $($_.Path)" } | Sort-Object -Unique | Select-Object -First 20
}
"---- programs on the disk"
$exes = Get-ChildItem "C:\Program Files", "C:\Program Files (x86)", $env:LOCALAPPDATA, $env:ProgramData -Recurse -Depth 4 -Include "*gadget*.exe", "sidebar.exe", "*widget*.exe" -ErrorAction SilentlyContinue; $exes | ForEach-Object { "$($_.FullName) $($_.Length)" }
foreach ($x in $exes | Where-Object { $_.Name -in "sidebar.exe", "xwidget.exe", "BeWidgets.exe" -or $_.Name -like "8GadgetPack.exe" }) { "start $($x.FullName)"; try { Start-Process $x.FullName } catch { "$_" }; Start-Sleep 6 }
Start-Sleep 8; Shot "widgets"
"---- after"; [W]::All() | Where-Object { $_ -notin $before }
"finished"
$jpg = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object MimeType -eq "image/jpeg"; $q = New-Object System.Drawing.Imaging.EncoderParameters 1; $q.Param[0] = New-Object System.Drawing.Imaging.EncoderParameter ([System.Drawing.Imaging.Encoder]::Quality), 72L
foreach ($f in Get-ChildItem "shots/*.png") { $i = [System.Drawing.Image]::FromFile($f.FullName); $m = New-Object System.IO.MemoryStream; $i.Save($m, $jpg, $q); $i.Dispose(); $s = [Convert]::ToBase64String($m.ToArray()); "@@IMG $($f.BaseName)"; for ($o = 0; $o -lt $s.Length; $o += 6000) { "@@ " + $s.Substring($o, [Math]::Min(6000, $s.Length - $o)) } }
