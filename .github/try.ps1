# For now: what is at the left end of browsers' title rows, how to get at it while something covers it, and whether a click can be handed on.
param([string]$Out = "shots", [string]$Part = ""); $Exe = "$PSScriptRoot/try.ps1"
. "$PSScriptRoot/../tests/windows/lib.ps1"
Add-Type @"
using System; using System.Runtime.InteropServices;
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
# The row at the top of a window, as the window itself has it, without losing anything: 260 pixels at the left, 160 at the right
function Row-Of($h, $name, $k = 1) {
  $r = New-Object V+RECT; [V]::GetWindowRect($h, [ref]$r) | Out-Null; $b = New-Object System.Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T); $g = [System.Drawing.Graphics]::FromImage($b); $dc = $g.GetHdc(); $ok = [V]::PrintWindow($h, $dc, 2); $g.ReleaseHdc($dc); $g.Dispose()
  $f = [int[]][U]::Frame($h).Split(","); $dx = $f[0] - $r.L; $dy = $f[1] - $r.T; $a = [int](260 * $k); $e = [int](160 * $k); $t = [int](60 * $k); $o = New-Object System.Drawing.Bitmap ($a + $e), $t; $g = [System.Drawing.Graphics]::FromImage($o)
  $g.DrawImage($b, (New-Object System.Drawing.Rectangle 0, 0, $a, $t), (New-Object System.Drawing.Rectangle $dx, $dy, $a, $t), [System.Drawing.GraphicsUnit]::Pixel); $g.DrawImage($b, (New-Object System.Drawing.Rectangle $a, 0, $e, $t), (New-Object System.Drawing.Rectangle ($f[2] - $r.L - $e), $dy, $e, $t), [System.Drawing.GraphicsUnit]::Pixel); $g.Dispose(); $b.Dispose()
  $m = New-Object System.IO.MemoryStream; $o.Save($m, [System.Drawing.Imaging.ImageFormat]::Png); $o.Dispose(); $x = [Convert]::ToBase64String($m.ToArray()); "@@IMG $name"; for ($q = 0; $q -lt $x.Length; $q += 6000) { "@@ " + $x.Substring($q, [math]::Min(6000, $x.Length - $q)) }
  "$name printed $ok, frame $($f -join ','); hits $((4, 12, 20, 30, 38, 44, 52, 60, 70 | ForEach-Object { [V]::Hit($h, $f[0] + [int]($_ * $k), $f[1] + [int](18 * $k)) }) -join ' ')"
}
function Pin($h) { $f = [int[]][U]::Frame($h).Split(","); Click ($f[0] + 90) ($f[1] + 20) -Right; Start-Sleep 1.2; Write-Keys "p"; Start-Sleep 1.5 }
function Front($h) { [U]::SetForegroundWindow($h) | Out-Null; Start-Sleep 1; Move-To 1500 900; Start-Sleep -Milliseconds 400 }
function Away { [U]::SetForegroundWindow([U]::Find("Progman")) | Out-Null; $null = Start-Process notepad; Start-Sleep 2 }
function Any-Top { $x = [IntPtr]::Zero; while (($x = [U]::FindWindowEx([IntPtr]::Zero, $x, [NullString]::Value, [NullString]::Value)) -ne [IntPtr]::Zero) { if ([U]::IsWindowVisible($x)) { $f = [int[]][U]::Frame($x).Split(","); if ($f[2] - $f[0] -gt 420 -and $f[3] - $f[1] -gt 250) { $x } } } }
function Small($h, $name, $w, $d) {
  $r = New-Object V+RECT; [V]::GetWindowRect($h, [ref]$r) | Out-Null; $f = [int[]][U]::Frame($h).Split(","); $dx = $f[0] - $r.L; $dy = $f[1] - $r.T; $t = [Diagnostics.Stopwatch]::StartNew()
  $b = New-Object System.Drawing.Bitmap ($dx + $w), ($dy + $d); $g = [System.Drawing.Graphics]::FromImage($b); $dc = $g.GetHdc(); $ok = [V]::PrintWindow($h, $dc, 2); $g.ReleaseHdc($dc); $g.Dispose(); $ms = $t.ElapsedMilliseconds; $hash = 0; for ($x = $dx + 2; $x -lt $dx + $w; $x += 7) { $hash = ($hash * 31 + $b.GetPixel($x, $dy + 20).ToArgb()) -band 0xffffff }
  "$name ${w}x$d of a window of $($f[2] - $f[0])x$($f[3] - $f[1]): $ok in $ms ms, sum $hash, at 2: $($b.GetPixel($dx + 2, $dy + 20).Name), at 10: $($b.GetPixel($dx + 10, $dy + 20).Name), at 45: $($b.GetPixel($dx + 45, $dy + 20).Name)"; $b.Dispose()
}
if ($Part -eq "small") {
  foreach ($n in "chrome", "edge", "firefox") {
    $a = Open-It $n "a" @((Page "First"), (Page "Second")); Front $a
    foreach ($q in 1..3) { Small $a "$n" 130 40; Small $a "$n" 1100 500 }
    Away; Small $a "$n, covered" 130 40; Small $a "$n, covered" 1100 500; Front $a; [U]::ShowWindow($a, 3) | Out-Null; Start-Sleep 2; foreach ($q in 1..3) { Small $a "$n, zoomed" 130 40; Small $a "$n, zoomed" 1920 1000 }
    [U]::ShowWindow($a, 6) | Out-Null; Start-Sleep 2; Small $a "$n, minimized" 130 40; [U]::ShowWindow($a, 9) | Out-Null; Start-Sleep 1
    Get-Process $(if ($n -eq "edge") { "msedge" } else { $n }) -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
  }
} else {
  foreach ($n in $Part.Split(",")) {
    $null = choco install $n -y --no-progress --limit-output --ignore-checksums 2>&1 | Out-String; "choco $n gave $LASTEXITCODE"; Get-Process | Where-Object { $_.ProcessName -match "^($n|code|chrome)" -and $_.MainWindowHandle -ne 0 } | ForEach-Object { "already there: $($_.ProcessName)" }
    $key = @{ vscode = "Visual Studio Code"; "opera" = "Opera"; "github-desktop" = "GitHub Desktop" }[$n]; if (!$key) { $key = $n }
    $lnk = Get-ChildItem "$env:ProgramData\Microsoft\Windows\Start Menu", "$env:APPDATA\Microsoft\Windows\Start Menu", "$env:USERPROFILE\Desktop", "$env:PUBLIC\Desktop" -Recurse -Filter "*.lnk" -ErrorAction SilentlyContinue | Where-Object { $_.BaseName -match [regex]::Escape($key) } | Select-Object -First 1
    if (!$lnk) { "no shortcut for $n"; continue }
    $was = Any-Top; Start-Process $lnk.FullName; $null = Until { (Any-Top | Where-Object { $_ -notin $was }).Count -gt 0 } 60; Start-Sleep 12
    $i = 0; foreach ($x in (Any-Top | Where-Object { $_ -notin $was } | Select-Object -First 2)) { $i++; "$n ${i}: class $([U]::Class($x)), title '$([U]::Text($x))'"; Front $x; Row-Of $x "$n-$i"; [U]::ShowWindow($x, 3) | Out-Null; Start-Sleep 2; Row-Of $x "$n-$i-zoomed"; [U]::ShowWindow($x, 9) | Out-Null; Start-Sleep 1 }
    Shot "$n-all"; foreach ($x in (Any-Top | Where-Object { $_ -notin $was })) { [U]::PostMessage($x, 0x10, 0, 0) | Out-Null }; Start-Sleep 2
  }
}
Shot "all"; Finish
