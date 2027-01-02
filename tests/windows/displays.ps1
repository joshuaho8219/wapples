# Several displays, at different scales, that come and go. Needs a virtual display driver whose
# control program is given as -Plug: running means plugged in.
param([string]$Exe, [string]$Plug, [string]$Out = "shots")
. "$PSScriptRoot/lib.ps1"
Add-Type -TypeDefinition @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class D {
  [StructLayout(LayoutKind.Sequential)] public struct LUID { public uint Lo; public int Hi; }
  [StructLayout(LayoutKind.Sequential)] public struct SRC { public LUID a; public uint id, mode, status; }
  [StructLayout(LayoutKind.Sequential)] public struct DST { public LUID a; public uint id, mode, tech, rot, scale, num, den, order; public int avail; public uint status; }
  [StructLayout(LayoutKind.Sequential)] public struct PATH { public SRC s; public DST t; public uint flags; }
  [StructLayout(LayoutKind.Sequential, Size=64)] public struct MODE { public uint type, id; public LUID a; }
  [StructLayout(LayoutKind.Sequential)] public struct SCALE { public int type, size; public LUID a; public uint id; public int rel; }
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] public struct NAME { public int type, size; public LUID a; public uint id; [MarshalAs(UnmanagedType.ByValTStr, SizeConst=32)] public string gdi; }
  [DllImport("user32.dll")] static extern int GetDisplayConfigBufferSizes(uint f, out uint p, out uint m);
  [DllImport("user32.dll")] static extern int QueryDisplayConfig(uint f, ref uint p, [Out] PATH[] ps, ref uint m, [Out] MODE[] ms, IntPtr t);
  [DllImport("user32.dll")] static extern int DisplayConfigSetDeviceInfo(ref SCALE s);
  [DllImport("user32.dll")] static extern int DisplayConfigGetDeviceInfo(ref NAME n);
  [DllImport("user32.dll")] public static extern IntPtr MonitorFromPoint(long pt, uint f);
  [DllImport("shcore.dll")] public static extern int GetDpiForMonitor(IntPtr m, int t, out uint x, out uint y);
  public static uint Dpi(int x, int y) { uint a, b; GetDpiForMonitor(MonitorFromPoint(((long)y << 32) | (uint)x, 2), 0, out a, out b); return a; }
  // Change one display's scale, in steps away from what Windows recommends for it.
  public static string Scale(string gdi, int steps) {
    uint p, m; GetDisplayConfigBufferSizes(2, out p, out m); var ps = new PATH[p]; var ms = new MODE[m]; QueryDisplayConfig(2, ref p, ps, ref m, ms, IntPtr.Zero);
    for (int i = 0; i < p; i++) {
      NAME n = new NAME(); n.type = 1; n.size = Marshal.SizeOf(typeof(NAME)); n.a = ps[i].s.a; n.id = ps[i].s.id; DisplayConfigGetDeviceInfo(ref n);
      if (n.gdi == gdi) { SCALE s = new SCALE(); s.type = -4; s.size = Marshal.SizeOf(typeof(SCALE)); s.a = n.a; s.id = n.id; s.rel = steps; return gdi + ": " + DisplayConfigSetDeviceInfo(ref s); }
    }
    return gdi + ": not found";
  }
}
"@
function Screens { [System.Windows.Forms.Screen]::AllScreens | Sort-Object { $_.Bounds.X }, { $_.Bounds.Y } }
function Describe { Screens | ForEach-Object { "  $($_.DeviceName) bounds $($_.Bounds) work $($_.WorkingArea) dpi $([D]::Dpi($_.Bounds.X + 5, $_.Bounds.Y + 5)) primary $($_.Primary)" } }
function Shot-All($n) {
  $v = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $bmp = New-Object System.Drawing.Bitmap $v.Width, $v.Height; $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($v.X, $v.Y, 0, 0, $bmp.Size); $g.Dispose()
  $k = 2400 / $v.Width; if ($k -lt 1) { $small = New-Object System.Drawing.Bitmap $bmp, ([int]($v.Width * $k)), ([int]($v.Height * $k)); $bmp.Dispose(); $bmp = $small }
  $bmp.Save("$Out/$n.png"); $bmp.Dispose()
}
function Plug-In { $script:plugged = Start-Process $Plug -PassThru -WindowStyle Minimized; Start-Sleep 6; DisplaySwitch.exe /extend; Start-Sleep 6 }

function Sheets { $c = 0; $h = [IntPtr]::Zero; while (($h = [U]::FindWindowEx([IntPtr]::Zero, $h, "WapplesDesktop", [NullString]::Value)) -ne [IntPtr]::Zero) { if ([U]::IsWindowVisible($h) -and [U]::Text($h) -eq "Desktop") { $c++ } }; $c }
function On($b, $at) { $b.Contains($at[0], $at[1]) }

"one display:"; Describe
$file = "$([Environment]::GetFolderPath('Desktop'))\traveller.zz9"; "on the move" | Set-Content $file
Plug-In; "plugged in:"; Describe
$all = @(Screens); $n = $all.Count
Check "the virtual displays are there" ($n -gt 1)
$side = $all | Where-Object { -not $_.Primary } | Select-Object -First 1
[D]::Scale($side.DeviceName, 2); Start-Sleep 4; Describe

$np = Start-Process notepad.exe -PassThru; Start-Sleep 2; $nh = Window-Of $np
$s0 = $side.Bounds; [U]::MoveWindow($nh, $s0.X + 200, $s0.Y + 200, 900, 500, $true) | Out-Null; [U]::SetForegroundWindow($nh) | Out-Null
$p = Start-Process $Exe -PassThru; Start-Sleep 8; Key 0x1B; Start-Sleep 1
"running:"; Describe; Shot-All "50-displays"
Check "displays: a menu bar on each" ([U]::Surfaces("Menu Bar") -eq $n)
Check "displays: one dock" ([U]::Surfaces("Dock") -eq 1)
Check "displays: a desktop on each" ((Sheets) -eq $n)
$t = Place "desktop icons:" "traveller.zz9"; $icons = [U]::Surfaces("Icon"); "an icon at $($t -join ','), $icons in all"
[U]::ShowWindow($nh, 6) | Out-Null; Start-Sleep 1; Drag $t[0] $t[1] ($s0.Right - 200) ($s0.Y + 400) 30; Start-Sleep 1.5; $t = Place "desktop icons:" "traveller.zz9"; "dragged to $($t -join ',')"; Shot-All "50-icon-moved"
Check "displays: an icon can go to another" ((On $s0 $t) -and (Test-Path $file)); [U]::ShowWindow($nh, 9) | Out-Null; Start-Sleep 1
$now = Screens | Where-Object DeviceName -eq $side.DeviceName
"side display work area: $($now.WorkingArea)"
Check "displays: the bar on the scaled one is scaled" ($now.WorkingArea.Y - $now.Bounds.Y -eq [int](30 * [D]::Dpi($s0.X + 5, $s0.Y + 5) / 96) + [int](28 * [D]::Dpi($s0.X + 5, $s0.Y + 5) / 96))

[U]::SetForegroundWindow($nh) | Out-Null; Start-Sleep 1
$k = [U]::GetDpiForWindow($nh) / 96; $f = [U]::Frame($nh).Split(","); "notepad on the side display: $([U]::Frame($nh)) at $k"
Click-Dot $nh 1; Start-Sleep 1
Check "displays: window buttons work there" ([U]::IsIconic($nh))
[U]::ShowWindow($nh, 9) | Out-Null; Start-Sleep 0.5; [U]::ShowWindow($nh, 3) | Out-Null; Start-Sleep 1.5
$w2 = $now.WorkingArea; "maximised: $([U]::Frame($nh)) in $w2"
Check "displays: maximising there leaves room for the bar" ([U]::Frame($nh) -eq "$($w2.X),$($w2.Y),$($w2.Right),$($w2.Bottom)")
Shot-All "51-maximised"; [U]::ShowWindow($nh, 9) | Out-Null; Start-Sleep 1
& $Exe --overview | Out-Null; Start-Sleep 2; Shot-All "52-overview"
Check "displays: Overview covers each" ([U]::Surfaces("Overview") -eq $n)
Check "displays: with the pictures in front" ([U]::InFront("Overview Windows", "Overview")); Key 0x1B; Start-Sleep 1
Check "displays: and closes" ([U]::Surfaces("Overview") -eq 0)
[U]::SetForegroundWindow($nh) | Out-Null; Start-Sleep 0.5; & $Exe --search | Out-Null; Start-Sleep 1.2; Shot-All "53-search"; Key 0x1B; Start-Sleep 0.2; Key 0x1B; Start-Sleep 0.5
Click ($s0.X + 60) ($s0.Y + 20); Start-Sleep 1.2; Shot-All "54-menu"; Key 0x1B; Start-Sleep 0.5

# A film that fills one display has it to itself, also while something else is in use on the other one
$code = "Add-Type -AssemblyName System.Windows.Forms; `$f = New-Object Windows.Forms.Form; `$f.Text = 'Film'; `$f.FormBorderStyle = 'None'; `$f.StartPosition = 'Manual'; `$f.Bounds = [Windows.Forms.Screen]::PrimaryScreen.Bounds; `$f.BackColor = 'Black'; `$f.Add_Shown({ `$f.Activate() }); [Windows.Forms.Application]::Run(`$f)"
$film = Start-Process powershell -ArgumentList "-STA", "-NoProfile", "-EncodedCommand", ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code))) -PassThru -WindowStyle Hidden
$null = Until { [U]::Titled("Film") -ne [IntPtr]::Zero } 15; [U]::SetForegroundWindow([U]::Titled("Film")) | Out-Null
Check "displays: a film that fills one has it to itself" (Until { -not [U]::Shown("Dock") -and [U]::Surfaces("Menu Bar") -eq $n - 1 } 6)
[U]::SetForegroundWindow($nh) | Out-Null; Click ($s0.X + 400) ($s0.Y + 420); Start-Sleep 4; Shot-All "54b-film"; "a film on the main display: dock $([U]::Shown('Dock')), $([U]::Surfaces('Menu Bar')) menu bars, in front: $([U]::Text([U]::GetForegroundWindow()))"
Check "displays: also while another is in use" (-not [U]::Shown("Dock") -and [U]::Surfaces("Menu Bar") -eq $n - 1)
Stop-Process $film -Force; Check "displays: and gives it back" (Until { [U]::Shown("Dock") -and [U]::Surfaces("Menu Bar") -eq $n } 8)

# Unplugged and plugged in again while running
Stop-Process -Id $plugged.Id -Force; Start-Sleep 7; $p.Refresh(); "unplugged:"; Describe; Shot "55-unplugged"
Check "displays: unplugging is survived" (-not $p.HasExited)
Check "displays: one bar left" ([U]::Surfaces("Menu Bar") -eq 1)
Check "displays: edges are right" ([U]::Work() -eq "0,$Top,$W,$($H - 81)")
$t = Place "desktop icons:" "traveller.zz9"; "the icon is at $($t -join ',')"
Check "displays: its icons move to the main one" ((On ([System.Windows.Forms.Screen]::PrimaryScreen.Bounds) $t) -and [U]::Surfaces("Icon") -eq $icons -and (Sheets) -eq 1)
Plug-In; "plugged in again:"; Describe; Shot-All "56-again"; $p.Refresh()
Check "displays: bars return" ((-not $p.HasExited) -and [U]::Surfaces("Menu Bar") -eq @(Screens).Count)
$t = Place "desktop icons:" "traveller.zz9"; "the icon is at $($t -join ',')"; Remove-Item $file
Check "displays: and back when it returns" (@(Screens | Where-Object { -not $_.Primary -and (On $_.Bounds $t) }).Count -eq 1)
& $Exe --quit | Out-Null; Start-Sleep 4; $p.Refresh(); "after quitting:"; Describe
Check "displays: every taskbar and edge is back" ($p.HasExited -and [U]::Taskbar() -and @(Screens | Where-Object { $_.WorkingArea.Y -ne $_.Bounds.Y }).Count -eq 0)
Shot-All "57-after-quit"; "memory: $(Memory $np)"
Finish
exit $script:fail
