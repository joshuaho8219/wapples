# Mac-style window frames around real programs: that the buttons work, that dragging and snapping are
# still Windows' own, and that a strip stays with its window.
param([string]$Exe, [string]$Out = "shots")
. "$PSScriptRoot/lib.ps1"
$env:WAPPLES_MOTION = "1"

$page = "data:text/html,<title>Frames</title><body style='font:20px sans-serif;padding:40px'><h1>Hello</h1><p>A page to look at.</p>"
$temp = "$env:TEMP/frames"; New-Item -ItemType Directory -Force $temp | Out-Null
$web = @(
  @{ n = "Chrome"; exe = "$env:ProgramFiles\Google\Chrome\Application\chrome.exe"; class = "Chrome_WidgetWin_1"; args = @("--user-data-dir=$temp/chrome", "--no-first-run", "--no-default-browser-check", "--window-size=900,560", $page) },
  @{ n = "Edge"; exe = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"; class = "Chrome_WidgetWin_1"; args = @("--user-data-dir=$temp/edge", "--no-first-run", "--window-size=900,560", $page) },
  @{ n = "Firefox"; exe = "$env:ProgramFiles\Mozilla Firefox\firefox.exe"; class = "MozillaWindowClass"; args = @("-profile", "$temp/firefox", "-no-remote", "-url", $page) }
)
New-Item -ItemType Directory -Force "$temp/firefox" | Out-Null
'user_pref("browser.aboutwelcome.enabled", false); user_pref("datareporting.policy.dataSubmissionEnabled", false); user_pref("browser.shell.checkDefaultBrowser", false);' | Set-Content "$temp/firefox/user.js"
$wins = [ordered]@{}
$np = Start-Process notepad.exe -PassThru; $rg = Start-Process regedit.exe -PassThru
foreach ($app in $web) { if (Test-Path $app.exe) { Start-Process $app.exe -ArgumentList ($app.args | ForEach-Object { if ($_ -match " ") { "`"$_`"" } else { $_ } }) } else { "no $($app.n) here" } }
Start-Process explorer.exe $env:USERPROFILE; Start-Process "ms-settings:about"
$null = Start-Process powershell -ArgumentList "-STA", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "$PSScriptRoot\own-buttons.ps1" -WindowStyle Hidden
Start-Sleep 16
$wins["Notepad"] = Window-Of $np; $wins["Registry Editor"] = Window-Of $rg
# Browsers can take a while to open on a busy machine, and a while more to answer
function Seen($app) { $own = [IO.Path]::GetFileNameWithoutExtension($app.exe); $x = [U]::Find($app.class); while ($x -ne [IntPtr]::Zero -and -not ([U]::IsWindowVisible($x) -and [U]::Owner($x) -eq $own)) { $x = [U]::FindWindowEx([IntPtr]::Zero, $x, $app.class, [NullString]::Value) }; $x }
foreach ($app in $web) { if (Test-Path $app.exe) { $null = Until { (Seen $app) -ne [IntPtr]::Zero } 45; $x = Seen $app; Check "$($app.n) opens" ($x -ne [IntPtr]::Zero); if ($x -ne [IntPtr]::Zero) { $wins[$app.n] = $x } } }
$x = [U]::Find("CabinetWClass"); if ($x -ne [IntPtr]::Zero) { $wins["Explorer"] = $x }
$x = [U]::FindWindowEx([IntPtr]::Zero, [IntPtr]::Zero, "ApplicationFrameWindow", "Settings"); if ($x -ne [IntPtr]::Zero -and [U]::IsWindowVisible($x)) { $wins["Settings"] = $x } else { "no Settings window here" }
$null = Until { [U]::Titled("Own Buttons") -ne [IntPtr]::Zero } 10; $x = [U]::Titled("Own Buttons"); if ($x -ne [IntPtr]::Zero) { $wins["Chatter"] = $x }
$wins.GetEnumerator() | ForEach-Object { "$($_.Key): $($_.Value) $([U]::Class($_.Value)) '$([U]::Text($_.Value))'" }
$i = 0; foreach ($win in $wins.Values) { [U]::ShowWindow($win, 9) | Out-Null; [U]::MoveWindow($win, 40 + 190 * $i, 110 + 95 * $i, 900, 520, $true) | Out-Null; $i++ }
Start-Sleep 1; Shot "00-before"
# One browser fills the screen already, all the way to the top
if ($wins.Contains("Edge")) { [U]::ShowWindow($wins["Edge"], 3) | Out-Null; Start-Sleep 1; "Edge fills the screen: $([U]::Frame($wins["Edge"]))" }

$p = Start-Process $Exe -PassThru; Start-Sleep 9; Key 0x1B; Start-Sleep 1; Shot "01-framed"
Check "still running" (-not $p.HasExited)
"work area $([U]::Work())"; [U]::Ours()
# How many colours there are along a line, which tells whether anything is written there
function Colours($x0, $x1, $y) { $b = New-Object System.Drawing.Bitmap ($x1 - $x0), 1; $g = [System.Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($x0, $y, 0, 0, $b.Size); $g.Dispose(); $s = @{}; foreach ($i in 0..($b.Width - 1)) { $s[$b.GetPixel($i, 0).ToArgb()] = 1 }; $b.Dispose(); $s.Count }
if ($wins.Contains("Edge")) {
  $e = $wins["Edge"]; $null = Until { (Rect $e)[1] -eq 58 -and [U]::Strip($e) -ne [IntPtr]::Zero } 10; [U]::SetForegroundWindow($e) | Out-Null; Start-Sleep 1
  "Edge, which filled the screen first: $([U]::Frame($e)) strip $([U]::Bounds('', [U]::Strip($e)))"; Shot "01b-edge-zoomed"
  Check "a browser that filled the screen before makes room" ((Rect $e)[1] -eq 58 -and [U]::Strip($e) -ne [IntPtr]::Zero)
  Check "and its own buttons are covered there" ([U]::At($W - 20, 70) -ne $e)
  [U]::ShowWindow($e, 9) | Out-Null; Start-Sleep 2
  # It covered everything else when Wapples first looked at the others, which have not been touched since
  $all = @($wins.Values) + @([U]::Find("CASCADIA_HOSTING_WINDOW_CLASS")) | Where-Object { $_ -ne [IntPtr]::Zero -and $_ -ne $e }
  $bare = @(foreach ($x in $all) {
    $f = Rect $x; if ([U]::Strip($x) -eq [IntPtr]::Zero -or [U]::At($f[2] - 20, $f[1] + 12) -ne [U]::Strip($x)) { continue }
    $n = foreach ($y in 12, 16, 20) { Colours ($f[2] - 120) ($f[2] - 4) ($f[1] + $y) }
    "$([U]::Class($x)): $(($n | Measure-Object -Maximum).Maximum)"
  })
  "windows that were behind it, and the colours where their buttons were: $($bare -join '; ')"; Shot "01c-uncovered"
  Check "windows that were hidden at first show none of their own buttons either" ($bare.Count -gt 0 -and @($bare | Where-Object { [int]($_ -split ": ")[1] -gt 2 }).Count -eq 0)
}
foreach ($n in $wins.Keys) {
  $null = Until { [U]::Strip($wins[$n]) -ne [IntPtr]::Zero } 20; $s = [U]::Strip($wins[$n]); "${n}: window $([U]::Frame($wins[$n])) strip $([U]::Bounds('', $s))"
  Check "a strip for $n" ($s -ne [IntPtr]::Zero)
}
# Windows that keep tabs up there are left whole: the strip goes on top, so their tabs stay clickable
foreach ($n in "Chrome", "Edge", "Firefox", "Explorer", "Chatter") {
  if (-not $wins.Contains($n)) { continue }
  $f = Rect $wins[$n]; [U]::SetForegroundWindow($wins[$n]) | Out-Null; Start-Sleep -Milliseconds 700
  Check "${n}: its own tabs are not covered" ([U]::At($f[0] + 200, $f[1] + 20) -eq $wins[$n])
  Check "${n}: its own buttons are" ([U]::At($f[2] - 20, $f[1] + 12) -ne $wins[$n])
  $c = foreach ($y in 8, 12, 15, 18, 22) { Colours ($f[2] - 92) ($f[2] - 4) ($f[1] + $y) }; $t = foreach ($y in -19, -14, -9) { Colours ($f[0] + 120) ($f[2] - 40) ($f[1] + $y) }
  "${n}: colours where its buttons were: $($c -join ' '), and along the strip: $($t -join ' ')"
  Check "${n}: nothing of them shows" (($c | Measure-Object -Maximum).Maximum -le 2)
  Check "${n}: no title above its tabs" (($t | Measure-Object -Maximum).Maximum -le 2)
  Shot "02-$($n.ToLower())"
}

# ---- Buttons
$n1 = $wins["Notepad"]; [U]::SetForegroundWindow($n1) | Out-Null; Start-Sleep 1
$d = Dot $n1 0; Move-To $d[0] $d[1]; Start-Sleep -Milliseconds 400; Shot "03-hover"
$f = Rect $n1; $t = foreach ($y in 8, 11, 14, 17) { Colours ($f[0] + 120) ($f[2] - 120) ($f[1] + $y) }; "Notepad's title: $($t -join ' ')"
Check "a window with nothing but a title keeps it" (($t | Measure-Object -Maximum).Maximum -gt 4)
Click-Dot $n1 1; Start-Sleep 1
Check "yellow minimises" ([U]::IsIconic($n1))
Check "and takes the strip away" ([U]::Strip($n1) -eq [IntPtr]::Zero)
[U]::ShowWindow($n1, 9) | Out-Null; [U]::SetForegroundWindow($n1) | Out-Null; Start-Sleep 1.5
Check "which comes back with the window" ([U]::Strip($n1) -ne [IntPtr]::Zero)
# What is behind a rounded corner shows there, and keeps up when that changes by itself
function Wait-Here($ms) { foreach ($i in 1..($ms / 50)) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 50 } }
$back = New-Object System.Windows.Forms.Form; $back.FormBorderStyle = "None"; $back.StartPosition = "Manual"; $back.ShowInTaskbar = $false; $back.BackColor = "White"
$f = Rect $n1; $back.SetBounds($f[0] + 300, $f[3] - 150, 800, 300); $back.Show(); Wait-Here 300; [U]::SetForegroundWindow($n1) | Out-Null; Wait-Here 1500
$light = Pixel ($f[2] - 2) ($f[3] - 2); $back.BackColor = "Black"; Wait-Here 5500; $dark = Pixel ($f[2] - 2) ($f[3] - 2); "behind the corner: $light, then $dark"; Shot "03b-corner"
Check "corners show what is behind them" ([int]$light.Split(",")[0] -gt 200 -and [int]$dark.Split(",")[0] -lt 60); $back.Close(); Wait-Here 300
$was = [U]::Frame($n1)
Click-Dot $n1 2; Move-To 900 900; Start-Sleep 1.5
"zoomed: $([U]::Frame($n1)) strip $([U]::Bounds('', [U]::Strip($n1)))"
Check "green zooms" ([U]::IsZoomed($n1))
Check "the strip sits under the menu bar" ([U]::Bounds('', [U]::Strip($n1)).StartsWith("0,30,$W,"))
Shot "04-zoomed"
Click-Dot $n1 2; Move-To 900 900; Start-Sleep 1.5
Check "green again puts it back" ((-not [U]::IsZoomed($n1)) -and [U]::Frame($n1) -eq $was)
$d = Dot $n1 2; Move-To $d[0] $d[1]; Start-Sleep 1.5; Shot "05-tile-menu"
Check "resting on green offers places to go" ([U]::Shown("Menu")); Key 0x1B; Start-Sleep 1.5
Check "Esc dismisses them for good" (-not [U]::Shown("Menu")); Move-To 900 900; Start-Sleep -Milliseconds 300
Move-To $d[0] $d[1]; Start-Sleep 1.5; $open = [U]::Shown("Menu"); $f = Rect $n1; Click ($f[0] + 450) ($f[1] + 4); Start-Sleep -Milliseconds 800
Check "a press on a title bar closes an open menu" ($open -and -not [U]::Shown("Menu")); Move-To 900 900; Start-Sleep -Milliseconds 300
if ($wins.Contains("Chrome")) {
  $c = $wins["Chrome"]; [U]::SetForegroundWindow($c) | Out-Null; Start-Sleep 1; Click-Dot $c 2; Move-To 900 900; Start-Sleep 2
  "chrome zoomed: $([U]::Frame($c)) strip $([U]::Bounds('', [U]::Strip($c)))"; Shot "06-chrome-zoomed"
  Check "a zoomed browser leaves its strip room" ([U]::IsZoomed($c) -and (Rect $c)[1] -eq 58 -and [U]::Strip($c) -ne [IntPtr]::Zero)
  Click-Dot $c 2; Start-Sleep 1.5
}

# ---- Moving, which Windows does itself once the drag has begun
[U]::SetForegroundWindow($n1) | Out-Null; Start-Sleep 1
$f = Rect $n1; $s = [U]::Strip($n1); $x0 = $f[0] + 450; $y0 = $f[1] + 4; $script:lags = @()
Drag $x0 $y0 ($x0 + 260) ($y0 + 130) 40 -Each { $script:lags += [U]::Lag($n1, $s) }
Start-Sleep 1; $g = Rect $n1; "dragged from $($f -join ',') to $($g -join ',')"
$sorted = $script:lags | Sort-Object; "strip behind its window by: median $($sorted[20]) px, worst $($sorted[-1]) px"
Check "dragging the strip moves the window" ([math]::Abs($g[0] - $f[0] - 260) -le 6 -and [math]::Abs($g[1] - $f[1] - 130) -le 6)
Check "the strip keeps up" ([U]::Strip($n1) -ne [IntPtr]::Zero -and $sorted[20] -le 8)
Shot "07-dragged"
# A quick press and release must not leave the window stuck to the pointer
$x0 = $g[0] + 450; $y0 = $g[1] + 4; Drag $x0 $y0 ($x0 + 14) $y0 2; Start-Sleep -Milliseconds 400; $a = [U]::Frame($n1); Move-To 300 900; Start-Sleep -Milliseconds 500
Check "a short drag ends when the button is let go" ([U]::Frame($n1) -eq $a)
# To the edge: Windows' own snapping
$f = Rect $n1; $wide = $f[2] - $f[0]; Drag ($f[0] + 450) ($f[1] + 4) 0 500 40 -Hold; Start-Sleep -Milliseconds 600; Shot "08-snap-preview"
[U]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero); Start-Sleep 1.5; Key 0x1B; Start-Sleep 1
"snapped: $([U]::Frame($n1)) arranged $([U]::IsWindowArranged($n1))"; Shot "09-snapped"
Check "dragging to the edge snaps" ((Rect $n1)[2] -eq $W / 2)
Check "a snapped window keeps its strip" ([U]::Strip($n1) -ne [IntPtr]::Zero)
$f = Rect $n1; Drag ($f[0] + 300) ($f[1] + 4) 800 400 30; Start-Sleep 1; "pulled away: $([U]::Frame($n1))"
Check "pulling it away restores its size" ((Rect $n1)[2] - (Rect $n1)[0] -eq $wide)
$f = Rect $n1; Drag ($f[0] + 300) ($f[1] + 4) 900 2 30; Start-Sleep 1.5; "filled: $([U]::Frame($n1))"
Check "dragging to the top fills the screen" ([U]::IsZoomed($n1) -and (Rect $n1)[0] -eq 0 -and (Rect $n1)[2] -eq $W)
$f = Rect $n1; Drag 900 50 1000 420 30; Start-Sleep 1; "pulled down: $([U]::Frame($n1))"
Check "pulling a zoomed window down restores it" ((-not [U]::IsZoomed($n1)) -and (Rect $n1)[2] - (Rect $n1)[0] -eq $wide)
# Keyboard and double click
Chord 0x5B, 0x27; Start-Sleep 1.5; Key 0x1B; Start-Sleep 1; Check "Win+Right still snaps" ((Rect $n1)[0] -eq $W / 2)
Check "with the strip along" ([U]::Strip($n1) -ne [IntPtr]::Zero)
$f = Rect $n1; $x0 = $f[0] + 300; $y0 = $f[1] + 4; Click $x0 $y0; Start-Sleep -Milliseconds 90; Click $x0 $y0; Start-Sleep 1.5
Check "double-clicking the strip zooms" ([U]::IsZoomed($n1)); [U]::ShowWindow($n1, 9) | Out-Null; Start-Sleep 1.5
[U]::MoveWindow($n1, 300, 260, 900, 520, $true) | Out-Null; Start-Sleep 1
$f = Rect $n1; $s = [int[]]([U]::Bounds('', [U]::Strip($n1)).Split(",")); Drag ($f[0] + 500) ($s[1] + 1) ($f[0] + 500) ($s[1] - 59) 20; Start-Sleep 1; $g = Rect $n1
"pulled the top edge: $($f -join ',') to $($g -join ',')"
Check "the top edge resizes" ([math]::Abs($f[1] - $g[1] - 60) -le 6 -and $g[3] -eq $f[3])
Click ($g[0] + 500) ($g[1] + 6) -Right; Start-Sleep 1; Shot "10-system-menu"
Check "right-clicking opens the window's own menu" ([U]::Find("#32768") -ne [IntPtr]::Zero); Key 0x1B; Start-Sleep -Milliseconds 400

# ---- Order: a strip belongs directly above its window, and under whatever covers that
$r1 = $wins["Registry Editor"]; [U]::MoveWindow($r1, 500, 330, 900, 520, $true) | Out-Null; [U]::SetForegroundWindow($n1) | Out-Null; Start-Sleep 1
$f = Rect $r1; "overlap: $([U]::Owner([U]::At($f[0] + 300, $f[1] + 8)))"
Check "a window in front covers the strip behind it" ([U]::At($f[0] + 300, $f[1] + 8) -eq $n1)
[U]::SetForegroundWindow($r1) | Out-Null; Start-Sleep -Milliseconds 600
Check "until that one comes forward" ([U]::At($f[0] + 300, $f[1] + 8) -eq [U]::Strip($r1)); Shot "11-order"
Click-Dot $r1 0; Start-Sleep 1.5; $rg.Refresh()
Check "red closes" $rg.HasExited
$left = @([U]::Windows() | Where-Object { $_ -match "wapples/WapplesSurface" }).Count; "$left surfaces on screen"
Set-Theme 0; Start-Sleep 2; Shot "12-dark"; Set-Theme 1; Start-Sleep 1

# ---- At rest, and gone again
Move-To 960 900; Start-Sleep 3; $b0 = By-Thread $p; $c0 = Spent $p; Start-Sleep 10; $t = Since $p $c0
"idle with $($wins.Count) windows: $t ms CPU in 10 s; by thread: $(Who-Since $p $b0); $(Memory $p)"
Check "idle CPU under 0.5% of a core" ($t -lt 50)
& $Exe --quit | Out-Null; Start-Sleep 3
Check "nothing is left behind" ($p.HasExited -and [U]::Strip($n1) -eq [IntPtr]::Zero); Shot "13-after"
Get-Process chrome, msedge, firefox, notepad, powershell -ErrorAction SilentlyContinue | Stop-Process -Force
Finish
exit $script:fail
