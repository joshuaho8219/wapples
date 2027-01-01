# Temporary: asks a real Windows a few questions.
param([string]$Exe = "wapples.exe", [string]$Probe = "probe.exe", [string]$Out = "shots", [string]$Part = "glass")
. "$PSScriptRoot/lib.ps1"
$Probe = (Resolve-Path $Probe).Path; $temp = $env:TEMP
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text; using System.Collections.Generic;
public struct PT { public int X, Y; }
public static class P {
  [DllImport("user32.dll")] static extern IntPtr SendMessageTimeout(IntPtr h, uint m, IntPtr w, IntPtr l, uint f, uint t, out IntPtr r);
  [DllImport("user32.dll")] static extern IntPtr ChildWindowFromPointEx(IntPtr h, PT p, uint f);
  [DllImport("user32.dll")] static extern bool ScreenToClient(IntPtr h, ref PT p);
  [DllImport("user32.dll", EntryPoint="GetWindowLongPtrW")] public static extern IntPtr GetLong(IntPtr h, int i);
  public static int Hit(IntPtr h, int x, int y) { IntPtr r; if (SendMessageTimeout(h, 0x84, IntPtr.Zero, (IntPtr)((y << 16) | (x & 0xffff)), 2, 200, out r) == IntPtr.Zero) return -1; return (int)r; }
  public static IntPtr Child(IntPtr h, int x, int y) { for (int i = 0; i < 8; i++) { PT p; p.X = x; p.Y = y; ScreenToClient(h, ref p); IntPtr c = ChildWindowFromPointEx(h, p, 1); if (c == IntPtr.Zero || c == h) break; h = c; } return h; }
  // What a window says about the points along its top, from the right, as code*count
  public static string Row(IntPtr h, int r, int y, int n) { var s = new StringBuilder(); int last = -2, k = 0; for (int i = 0; i < n; i++) { int c = Hit(h, r - 2 - i * 4, y); if (c != last) { if (k > 0) s.Append(last + "*" + k + " "); last = c; k = 0; } k++; } s.Append(last + "*" + k); return s.ToString(); }
}
"@
function Crop($n, $x, $y, $w, $h) { $bmp = New-Object System.Drawing.Bitmap $w, $h; $g = [System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen($x, $y, 0, 0, $bmp.Size); $g.Dispose(); $bmp.Save("$Out/$n.png"); $bmp.Dispose() }
# The largest visible window of a program
function Main-Window($name) {
  $best = [IntPtr]::Zero; $size = 0
  foreach ($p in Get-Process $name -ErrorAction SilentlyContinue) {
    $h = $p.MainWindowHandle; if ($h -eq [IntPtr]::Zero) { continue }
    $r = Rect $h; $a = ($r[2] - $r[0]) * ($r[3] - $r[1]); if ($a -gt $size) { $best = $h; $size = $a }
  }
  $best
}
"start $Part"
if ($Part -eq "glass") {
  & $Probe tree
  & $Probe glass $Out
  $pic = New-Item -ItemType Directory -Force "$Out/a"; & $Probe desk $pic; Get-ChildItem $pic | ForEach-Object { Move-Item $_ "$Out/a-$($_.Name)" }
  $live = Start-Process powershell -ArgumentList "-STA", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "$PSScriptRoot\live-wallpaper.ps1" -PassThru -RedirectStandardOutput "$Out/live.txt"
  Start-Sleep 5; Get-Content "$Out/live.txt"
  & $Probe tree
  Shot "10-live"
  $pic = New-Item -ItemType Directory -Force "$Out/b"; & $Probe desk $pic; Get-ChildItem $pic | ForEach-Object { Move-Item $_ "$Out/b-$($_.Name)" }
  $rain = Start-Process choco -ArgumentList "install rainmeter -y --no-progress --limit-output" -PassThru -RedirectStandardOutput "$Out/choco.txt"
  Start-Process $Exe; $null = Until { [U]::Shown("Dock") } 20; Start-Sleep 5
  Shot "11-live-wapples"
  & $Probe tree
  $null = $rain.WaitForExit(120000); Get-Content "$Out/choco.txt" | Select-Object -Last 4
  $r = "$env:ProgramFiles\Rainmeter\Rainmeter.exe"
  if (Test-Path $r) {
    Start-Process $r; Start-Sleep 9; Shot "12-rainmeter"; [U]::Pile(); & $Probe tree
    # Restarted below and above
    Get-Process Rainmeter | ForEach-Object { "Rainmeter $($_.Id)" }
    Click 900 500; Start-Sleep 2; "after a click on the desktop"; [U]::Pile()
    Chord 0x5B, 0x44; Start-Sleep 2; Shot "13-show-desktop"; "after Win+D"; [U]::Pile()
    Chord 0x5B, 0x44; Start-Sleep 2; "after Win+D again"; [U]::Pile()
  }
  & $Exe --quit; Start-Sleep 3
  Shot "14-after"
}
else {
  $pf = $env:ProgramFiles; $x86 = ${env:ProgramFiles(x86)}; $la = $env:LOCALAPPDATA
  $apps = @(
    @{ n = "Edge"; p = "msedge"; exe = "$x86\Microsoft\Edge\Application\msedge.exe"; a = "--user-data-dir=$temp\edge --no-first-run --window-size=1000,600 about:blank" },
    @{ n = "Brave"; id = "Brave.Brave"; p = "brave"; exe = "$pf\BraveSoftware\Brave-Browser\Application\brave.exe"; a = "--user-data-dir=$temp\brave --no-first-run --window-size=1000,600 about:blank" },
    @{ n = "Opera"; id = "Opera.Opera"; p = "opera"; exe = "$la\Programs\Opera\opera.exe", "$pf\Opera\opera.exe"; a = "" },
    @{ n = "OperaGX"; id = "Opera.OperaGX"; p = "opera"; exe = "$la\Programs\Opera GX\opera.exe", "$pf\Opera GX\opera.exe"; a = "" },
    @{ n = "Vivaldi"; id = "Vivaldi.Vivaldi"; p = "vivaldi"; exe = "$pf\Vivaldi\Application\vivaldi.exe", "$la\Vivaldi\Application\vivaldi.exe"; a = "--user-data-dir=$temp\vivaldi --window-size=1000,600" },
    @{ n = "Zen"; id = "Zen-Team.Zen-Browser"; p = "zen"; exe = "$pf\Zen Browser\zen.exe"; a = "" },
    @{ n = "Discord"; id = "Discord.Discord"; p = "Discord"; exe = "$la\Discord\Update.exe"; a = "--processStart Discord.exe" },
    @{ n = "Steam"; id = "Valve.Steam"; p = "steamwebhelper"; exe = "$x86\Steam\steam.exe"; a = "" },
    @{ n = "Code"; id = "Microsoft.VisualStudioCode"; p = "Code"; exe = "$la\Programs\Microsoft VS Code\Code.exe", "$pf\Microsoft VS Code\Code.exe"; a = "--user-data-dir $temp\code --disable-workspace-trust" },
    @{ n = "Telegram"; id = "Telegram.TelegramDesktop"; p = "Telegram"; exe = "$env:APPDATA\Telegram Desktop\Telegram.exe"; a = "" },
    @{ n = "Slack"; id = "SlackTechnologies.Slack"; p = "slack"; exe = "$la\slack\slack.exe"; a = "" },
    @{ n = "Obsidian"; id = "Obsidian.Obsidian"; p = "Obsidian"; exe = "$la\Programs\Obsidian\Obsidian.exe", "$pf\Obsidian\Obsidian.exe"; a = "" }
  )
  "winget: $((Get-Command winget -ErrorAction SilentlyContinue).Source)"
  $t0 = Get-Date
  $jobs = foreach ($a in $apps | Where-Object id) {
    $p = Start-Process winget -ArgumentList "install --id $($a.id) -e --source winget --silent --accept-package-agreements --accept-source-agreements --disable-interactivity" -PassThru -WindowStyle Hidden -RedirectStandardOutput "$temp/get-$($a.n).txt"; $null = $p.Handle
    @{ n = $a.n; p = $p }
  }
  while (((Get-Date) - $t0).TotalSeconds -lt 270 -and ($jobs | Where-Object { -not $_.p.HasExited })) { Start-Sleep 2 }
  foreach ($j in $jobs) { "$($j.n): $(if ($j.p.HasExited) { "exit $($j.p.ExitCode)" } else { "still going" }) $((Get-Content "$temp/get-$($j.n).txt" -ErrorAction SilentlyContinue | Where-Object { $_ -match '\w{4}' } | Select-Object -Last 1))" }
  "installed after $([int]((Get-Date) - $t0).TotalSeconds) s"
  # Close what the installers opened by themselves
  foreach ($a in $apps) { Get-Process $a.p -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue }
  Start-Sleep 2
  $wins = [ordered]@{}
  foreach ($a in $apps) {
    $exe = @($a.exe) | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $exe) { "$($a.n): not there"; continue }
    if ($a.a) { Start-Process $exe -ArgumentList $a.a } else { Start-Process $exe }
  }
  Start-Sleep 25
  foreach ($a in $apps) {
    $h = Main-Window $a.p; if ($h -eq [IntPtr]::Zero) { "$($a.n): no window"; continue }
    $wins[$a.n] = $h; [U]::SetForegroundWindow($h) | Out-Null; Start-Sleep -Milliseconds 900
    $r = Rect $h; $w = $r[2] - $r[0]; $k = [P]::Child($h, $r[2] - 14, $r[1] + 14)
    "{0}: {1} '{2}' style {3:x8} ex {4:x8} at {5} zoomed {6}" -f $a.n, [U]::Class($h), [U]::Text($h), [long][P]::GetLong($h, -16), [long][P]::GetLong($h, -20), ($r -join ","), [U]::IsZoomed($h)
    foreach ($y in 6, 14, 22) { "  y $y window $([P]::Row($h, $r[2], $r[1] + $y, 64))" }
    if ($k -ne $h) { "  child $([U]::Class($k)) $([P]::Row($k, $r[2], $r[1] + 14, 64))" }
    Crop "top-$($a.n)" ([math]::Max(0, $r[2] - 420)) ([math]::Max(0, $r[1] - 4)) 424 72
  }
  Start-Process $Exe; $null = Until { [U]::Shown("Dock") } 20; Start-Sleep 8
  foreach ($n in $wins.Keys) {
    $h = $wins[$n]; [U]::SetForegroundWindow($h) | Out-Null; Start-Sleep 2; $r = Rect $h
    "$n framed: strip $([U]::Strip($h)) at $($r -join ',')"; Shot "app-$n"
  }
  Get-Content $Log | Select-String "frame: " | ForEach-Object { $_.Line.Substring(0, [math]::Min(220, $_.Line.Length)) } | Select-Object -Last 60
  & $Exe --quit
}
"end $Part"
Finish
