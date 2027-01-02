# For now: what is at the left end of browsers' title rows, how to get at it while something covers it, and whether a click can be handed on.
param([string]$Out = "shots"); $Exe = "$PSScriptRoot/try.ps1"
. "$PSScriptRoot/../tests/windows/lib.ps1"
Add-Type -ReferencedAssemblies System.Drawing, System.Windows.Forms, System.Drawing.Common, System.Drawing.Primitives, System.Windows.Forms.Primitives, System.ComponentModel.Primitives, System.Collections @"
using System; using System.Drawing; using System.Runtime.InteropServices;
public static class V {
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool ScreenToClient(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern IntPtr SendMessageTimeout(IntPtr h, uint m, IntPtr w, IntPtr l, uint f, uint t, out IntPtr r);
  [DllImport("dwmapi.dll")] public static extern int DwmRegisterThumbnail(IntPtr d, IntPtr s, out IntPtr t);
  [DllImport("dwmapi.dll")] public static extern int DwmUpdateThumbnailProperties(IntPtr t, ref PROPS p);
  public struct RECT { public int L, T, R, B; } public struct POINT { public int X, Y; }
  [StructLayout(LayoutKind.Sequential)] public struct PROPS { public uint flags; public RECT dst, src; public byte opacity; [MarshalAs(UnmanagedType.Bool)] public bool visible; [MarshalAs(UnmanagedType.Bool)] public bool client; }
  public static Bitmap Print(IntPtr h, out double ms) { RECT r; GetWindowRect(h, out r); var b = new Bitmap(r.R - r.L, r.B - r.T); var w = System.Diagnostics.Stopwatch.StartNew(); using (var g = Graphics.FromImage(b)) { var dc = g.GetHdc(); PrintWindow(h, dc, 2); g.ReleaseHdc(dc); } ms = w.Elapsed.TotalMilliseconds; return b; }
  public static void Click(IntPtr h, int x, int y) { POINT p; p.X = x; p.Y = y; ScreenToClient(h, ref p); IntPtr l = (IntPtr)((p.Y << 16) | (p.X & 0xffff)); PostMessage(h, 0x200, IntPtr.Zero, l); PostMessage(h, 0x201, (IntPtr)1, l); PostMessage(h, 0x202, IntPtr.Zero, l); }
  public static int Hit(IntPtr h, int x, int y) { IntPtr r; SendMessageTimeout(h, 0x84, IntPtr.Zero, (IntPtr)((y << 16) | (x & 0xffff)), 2, 200, out r); return (int)r; }
}
"@
$temp = "$env:TEMP/try"; New-Item -ItemType Directory -Force $temp, "$temp/firefox" | Out-Null
'user_pref("browser.aboutwelcome.enabled", false); user_pref("datareporting.policy.dataSubmissionEnabled", false); user_pref("browser.shell.checkDefaultBrowser", false); user_pref("termsofuse.bypassNotification", true); user_pref("browser.preonboarding.enabled", false);' | Set-Content "$temp/firefox/user.js"
function Page($t) { "data:text/html,<title>$t</title><h1>$t</h1>" }
$exe = @{ chrome = "$env:ProgramFiles\Google\Chrome\Application\chrome.exe"; edge = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"; firefox = "$env:ProgramFiles\Mozilla Firefox\firefox.exe" }
function Open-It($n, $tag, $pages, $more = @()) {
  $c = if ($n -eq "firefox") { @("-profile", "$temp/firefox", "-no-remote", "-new-window") + $pages } else { @("--user-data-dir=$temp/$n-$tag", "--no-first-run", "--no-default-browser-check", "--window-position=60,60", "--window-size=1100,500") + $more + $pages }
  $was = Tops; Start-Process $exe[$n] -ArgumentList ($c | ForEach-Object { if ($_ -match " ") { "`"$_`"" } else { $_ } }); $null = Until { (Tops | Where-Object { $_ -notin $was }).Count -gt 0 } 30; Start-Sleep 5; Tops | Where-Object { $_ -notin $was } | Select-Object -First 1
}
function Tops { foreach ($cl in "Chrome_WidgetWin_1", "MozillaWindowClass", "Chrome_WidgetWin_2") { $x = [IntPtr]::Zero; while (($x = [U]::FindWindowEx([IntPtr]::Zero, $x, $cl, [NullString]::Value)) -ne [IntPtr]::Zero) { if ([U]::IsWindowVisible($x)) { $x } } } }
$rows = @()
# The row at the top of a window, as the window itself has it, whatever is in front of it
function Row-Of($h, $name) {
  $ms = 0.0; $b = [V]::Print($h, [ref]$ms); $f = [int[]][U]::Frame($h).Split(","); $r = New-Object V+RECT; [V]::GetWindowRect($h, [ref]$r) | Out-Null; $dx = $f[0] - $r.L; $dy = $f[1] - $r.T
  $w = [math]::Min(620, $f[2] - $f[0] - 300); $o = New-Object System.Drawing.Bitmap ($w + 300), 48; $g = [System.Drawing.Graphics]::FromImage($o)
  $g.DrawImage($b, (New-Object System.Drawing.Rectangle 0, 0, $w, 48), (New-Object System.Drawing.Rectangle $dx, $dy, $w, 48), [System.Drawing.GraphicsUnit]::Pixel); $g.DrawImage($b, (New-Object System.Drawing.Rectangle $w, 0, 300, 48), (New-Object System.Drawing.Rectangle ($f[2] - $r.L - 300), $dy, 300, 48), [System.Drawing.GraphicsUnit]::Pixel); $g.Dispose(); $b.Dispose()
  $script:rows += , @($name, $o); "$name frame $($f -join ',') printed in $([math]::Round($ms, 1)) ms; hits at 18: $([V]::Hit($h, $f[0] + 18, $f[1] + 18)), 42: $([V]::Hit($h, $f[0] + 42, $f[1] + 18)), 60: $([V]::Hit($h, $f[0] + 60, $f[1] + 18)), 100: $([V]::Hit($h, $f[0] + 100, $f[1] + 18))"
}
foreach ($n in "chrome", "edge") {
  $a = Open-It $n "a" @((Page "First page of all"), (Page "Second"), (Page "Third")); [U]::SetForegroundWindow($a) | Out-Null; Start-Sleep 1; Row-Of $a "$n third of 3 in use"
  Write-Keys "^1"; Start-Sleep 1; Row-Of $a "$n first of 3 in use"
  # A click handed on, while the pointer is elsewhere
  $f = [int[]][U]::Frame($a).Split(","); Move-To 1500 900; $was = Tops; [V]::Click($a, $f[0] + 18, $f[1] + 18); Start-Sleep 2; "$n after the click: new windows $((Tops | Where-Object { $_ -notin $was } | ForEach-Object { "$([U]::Class($_)) $([U]::Frame($_)) '$([U]::Text($_))'" }) -join '; ')"; Shot "$n-clicked"; Write-Keys "{ESC}"; Start-Sleep 1
  [V]::Click($a, $f[0] + 400, $f[1] + 18); Start-Sleep 1; "$n title after a click on another tab: $([U]::Text($a))"
  [U]::ShowWindow($a, 3) | Out-Null; Start-Sleep 1.5; Row-Of $a "$n maximized"; [U]::ShowWindow($a, 9) | Out-Null
  $b = Open-It $n "b" (1..24 | ForEach-Object { Page "Page number $_" }); Row-Of $b "$n 24 tabs"; Row-Of $a "$n not in front"
  $c = Open-It $n "c" @((Page "Pinned"), (Page "Second"), (Page "Third")) @("--pinned-tab-count=1"); [U]::SetForegroundWindow($c) | Out-Null; Start-Sleep 1; Row-Of $c "$n pinned by switch"
  # By hand: the menu of the first tab
  $f = [int[]][U]::Frame($c).Split(","); Click ($f[0] + 90) ($f[1] + 20) -Right; Start-Sleep 1.5; Shot "$n-tab-menu"; Write-Keys "p"; Start-Sleep 1.5; Row-Of $c "$n pinned by hand"
  $d = Open-It $n "d" @((Page "First page of all"), (Page "Second")) @("--force-dark-mode"); [U]::SetForegroundWindow($d) | Out-Null; Start-Sleep 1; Row-Of $d "$n dark"
  # A live copy of its left end in a window of ours
  $form = New-Object System.Windows.Forms.Form; $form.FormBorderStyle = "None"; $form.StartPosition = "Manual"; $form.TopMost = $true; $form.ShowInTaskbar = $false; $form.Bounds = New-Object System.Drawing.Rectangle 1500, 700, 72, 38; $form.Show()
  $t = [IntPtr]::Zero; $e = [V]::DwmRegisterThumbnail($form.Handle, $d, [ref]$t); $p = New-Object V+PROPS; $p.flags = 1 + 2 + 4 + 8; $p.dst.R = 72; $p.dst.B = 38; $r = New-Object V+RECT; [V]::GetWindowRect($d, [ref]$r) | Out-Null; $g = [int[]][U]::Frame($d).Split(","); $p.src.L = $g[0] - $r.L; $p.src.T = $g[1] - $r.T; $p.src.R = $p.src.L + 72; $p.src.B = $p.src.T + 38; $p.opacity = 255; $p.visible = $true
  "$n live copy: $e $([V]::DwmUpdateThumbnailProperties($t, [ref]$p))"; foreach ($i in 1..10) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 60 }; Shot "$n-copy"; $form.Close()
  Get-Process $(if ($n -eq "edge") { "msedge" } else { $n }) -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
}
$a = Open-It "firefox" "a" @((Page "First page of all"), (Page "Second"), (Page "Third")); if ($a) { [U]::SetForegroundWindow($a) | Out-Null; [U]::MoveWindow($a, 60, 60, 1100, 500, $true) | Out-Null; Start-Sleep 2; Row-Of $a "firefox"; Write-Keys "^1"; Start-Sleep 1; Row-Of $a "firefox first in use"; $f = [int[]][U]::Frame($a).Split(","); [V]::Click($a, $f[0] + 400, $f[1] + 18); Start-Sleep 1; "firefox title after a click on another tab: $([U]::Text($a))"; [U]::ShowWindow($a, 3) | Out-Null; Start-Sleep 1.5; Row-Of $a "firefox maximized" }
# All rows on one sheet, twice as large
$sheet = New-Object System.Drawing.Bitmap 1880, (128 * $rows.Count); $g = [System.Drawing.Graphics]::FromImage($sheet); $g.Clear([System.Drawing.Color]::SlateGray); $g.InterpolationMode = "NearestNeighbor"; $y = 0; $font = New-Object System.Drawing.Font "Segoe UI", 12
foreach ($r in $rows) { $g.DrawString($r[0], $font, [System.Drawing.Brushes]::White, 4, $y + 2); $g.DrawImage($r[1], 10, $y + 26, $r[1].Width * 2, 96); $y += 128 }
$g.Dispose(); $half = [int]($rows.Count / 2); foreach ($i in 0, 1) { $b = $sheet.Clone((New-Object System.Drawing.Rectangle 0, ($i * $half * 128), 1880, ([math]::Min($half, $rows.Count - $i * $half) * 128)), $sheet.PixelFormat); $b.Save("$Out/rows-$i.png"); $b.Dispose() }
Finish
