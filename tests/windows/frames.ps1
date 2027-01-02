# Mac-style window frames around real programs: that the buttons are where they belong and work, that dragging
# and snapping are still Windows' own, and that a strip stays with its window.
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
foreach ($k in "chatter", "roomy", "named") { $null = Start-Process powershell -ArgumentList "-STA", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "$PSScriptRoot\own-buttons.ps1", $k -WindowStyle Hidden }
Start-Sleep 16
$wins["Notepad"] = Window-Of $np; $wins["Registry Editor"] = Window-Of $rg
# Browsers can take a while to open on a busy machine, and a while more to answer
function Seen($app) { $own = [IO.Path]::GetFileNameWithoutExtension($app.exe); $x = [U]::Find($app.class); while ($x -ne [IntPtr]::Zero -and -not ([U]::IsWindowVisible($x) -and [U]::Owner($x) -eq $own)) { $x = [U]::FindWindowEx([IntPtr]::Zero, $x, $app.class, [NullString]::Value) }; $x }
foreach ($app in $web) { if (Test-Path $app.exe) { $null = Until { (Seen $app) -ne [IntPtr]::Zero } 45; $x = Seen $app; Check "$($app.n) opens" ($x -ne [IntPtr]::Zero); if ($x -ne [IntPtr]::Zero) { $wins[$app.n] = $x } } }
$x = [U]::Find("CabinetWClass"); if ($x -ne [IntPtr]::Zero) { $wins["Explorer"] = $x }
$x = [U]::FindWindowEx([IntPtr]::Zero, [IntPtr]::Zero, "ApplicationFrameWindow", "Settings"); if ($x -ne [IntPtr]::Zero -and [U]::IsWindowVisible($x)) { $wins["Settings"] = $x } else { "no Settings window here" }
foreach ($t in @("Chatter", "Own Buttons"), @("Roomy", "Roomy"), @("Named", "Good Shop")) { $null = Until { [U]::Titled($t[1]) -ne [IntPtr]::Zero } 15; $x = [U]::Titled($t[1]); if ($x -ne [IntPtr]::Zero) { $wins[$t[0]] = $x } else { "no $($t[0]) here" } }
$wins.GetEnumerator() | ForEach-Object { "$($_.Key): $($_.Value) $([U]::Class($_.Value)) '$([U]::Text($_.Value))'" }
$i = 0; foreach ($win in $wins.Values) { [U]::ShowWindow($win, 9) | Out-Null; [U]::MoveWindow($win, 40 + 100 * $i, 90 + 52 * $i, 900, 520, $true) | Out-Null; $i++ }
Start-Sleep 1; Shot "00-before"
# One browser fills the screen already, all the way to the top
if ($wins.Contains("Edge")) { [U]::ShowWindow($wins["Edge"], 3) | Out-Null; Start-Sleep 1; "Edge fills the screen: $([U]::Frame($wins["Edge"]))" }

$p = Start-Process $Exe -PassThru; Start-Sleep 9; Key 0x1B; Start-Sleep 1; Shot "01-framed"
Check "still running" (-not $p.HasExited)
"work area $([U]::Work())"; [U]::Ours()
# How many colours there are along a line, which tells whether anything is written there
function Colours($x0, $x1, $y) { $b = New-Object System.Drawing.Bitmap ($x1 - $x0), 1; $g = [System.Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($x0, $y, 0, 0, $b.Size); $g.Dispose(); $s = @{}; foreach ($i in 0..($b.Width - 1)) { $s[$b.GetPixel($i, 0).ToArgb()] = 1 }; $b.Dispose(); $s.Count }
# How hard the hardest step between neighbours along a line is. A gradient has none, and letters do
function Steps($x0, $x1, $y) { $b = New-Object System.Drawing.Bitmap ($x1 - $x0), 1; $g = [System.Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($x0, $y, 0, 0, $b.Size); $g.Dispose(); $m = 0; $p = $null
  foreach ($i in 0..($b.Width - 1)) { $c = $b.GetPixel($i, 0); if ($p) { $m = [math]::Max($m, [math]::Max([math]::Abs($c.R - $p.R), [math]::Max([math]::Abs($c.G - $p.G), [math]::Abs($c.B - $p.B)))) }; $p = $c }; $b.Dispose(); $m }
# Red, yellow and green, where the three are on a window
function Lit($x) { $c = 0..2 | ForEach-Object { $d = Dot $x $_; Pixel $d[0] $d[1] }; $v = $c | ForEach-Object { , [int[]]$_.Split(",") }; "  round buttons: $($c -join ' ')" | Write-Host
  $v[0][0] -gt 200 -and $v[0][1] -lt 140 -and $v[1][0] -gt 200 -and $v[1][1] -gt 140 -and $v[1][2] -lt 120 -and $v[2][0] -lt 110 -and $v[2][1] -gt 150 }
# How many colours there are at most where a window had its own buttons, next to the round ones
function Traces($x, $wide, $to = 72) { $f = Rect $x; (8, 12, 15, 18, 22 | ForEach-Object { Colours ($f[2] - $wide) ($f[2] - $to) ($f[1] + $_) } | Measure-Object -Maximum).Maximum }
$wide = @{ Chrome = 136; Edge = 136; Firefox = 136; Explorer = 136; Chatter = 82; Roomy = 136; Named = 136 }
if ($wins.Contains("Edge")) {
  $e = $wins["Edge"]; $null = Until { (Rect $e)[1] -eq $Top -and [U]::Strip($e) -ne [IntPtr]::Zero } 10; [U]::SetForegroundWindow($e) | Out-Null; Start-Sleep 1
  "Edge, which filled the screen first: $([U]::Frame($e)) strip $([U]::Bounds('', [U]::Strip($e)))"; Shot "01b-edge-zoomed"
  Check "a browser that filled the screen before makes room for the menu bar, and for a bar with its buttons" ([U]::Frame($e) -eq "0,$Top,$W,$($H - 81)" -and [U]::Bounds("", [U]::Strip($e)).StartsWith("0,$Bar,$W,"))
  Check "and its own buttons are covered there" ([U]::At($W - 20, $Top + 12) -ne $e -and (Lit $e))
  [U]::ShowWindow($e, 9) | Out-Null; Start-Sleep 2
  # It covered everything else when Wapples first looked at the others, which have not been touched since
  $n = foreach ($n in $wins.Keys) { $x = $wins[$n]; $f = Rect $x; $s = [U]::Strip($x); $v = 20; if ($n -in "Edge", "Notepad", "Registry Editor", "Settings") { continue }
    # Only as far as no other window is in front of it
    while ($v -lt $wide[$n] -and [U]::At($f[2] - $v - 4, $f[1] + 12) -eq $s -and [U]::At($f[2] - $v - 4, $f[1] + 22) -eq $s) { $v += 4 }; if ($v -lt 84) { continue }; "${n}: $(Traces $x ($v - 2)) in $($v - 74) pixels" }
  "windows that were behind it, and the colours where their buttons were: $($n -join '; ')"; Shot "01c-uncovered"
  Check "windows that were hidden at first show none of their own buttons either" (@($n).Count -gt 0 -and @($n | Where-Object { [int]($_ -split ": | in ")[1] -gt 2 }).Count -eq 0)
}
foreach ($n in $wins.Keys) {
  [U]::SetForegroundWindow($wins[$n]) | Out-Null; $null = Until { [U]::Strip($wins[$n]) -ne [IntPtr]::Zero } 20; $s = [U]::Strip($wins[$n]); "${n}: window $([U]::Frame($wins[$n])) strip $([U]::Bounds('', $s))"
  Check "a strip for $n" ($s -ne [IntPtr]::Zero)
}
# ---- The round buttons are on the left everywhere. Windows that keep tabs or tools there get a bar on top for them, and
# the others have them in their own title row
foreach ($n in "Chrome", "Edge", "Firefox", "Explorer", "Chatter", "Roomy", "Named") {
  if (-not $wins.Contains($n)) { continue }
  $hw = $wins[$n]; [U]::SetForegroundWindow($hw) | Out-Null; Move-To 960 1060; Start-Sleep -Milliseconds 900
  $f = Rect $hw; $s = [int[]]([U]::Bounds('', [U]::Strip($hw)).Split(",")); $inside = $n -in "Roomy", "Named"; $d = Dot $hw 0; $mid = [int](($f[0] + $f[2]) / 2)
  "${n}: window $($f -join ',') strip $($s -join ',') red at $($d -join ',')"; Shot "02-$($n.ToLower())"
  if ($inside) { Check "${n}: no bar on top of it, because there is room in its own row" ($s[1] -eq $f[1] -and $d[1] -gt $f[1]) } else { Check "${n}: a bar on top of it" ($s[1] -eq $f[1] - 28 -and $d[1] -lt $f[1]) }
  Check "${n}: the round ones are at the left, and lit" ((Lit $hw) -and $d[0] -eq $f[0] + 21)
  # Everything that it has in its title row is there, from one end to where its own buttons were
  $free = if ($inside) { , $mid } else { 12, 30, 60, 200, ($f[2] - $f[0] - $wide[$n] - 30) | ForEach-Object { $f[0] + $_ } }
  Check "${n}: nothing else in its title row is covered" (@($free | Where-Object { [U]::At($_, $f[1] + 20) -ne $hw }).Count -eq 0)
  Check "${n}: its own buttons cannot be clicked" ([U]::At($f[2] - 20, $f[1] + 12) -ne $hw)
  $c = Traces $hw $wide[$n] 4; $t = if ($inside) { 0 } else { (-19, -14, -9 | ForEach-Object { Steps ($f[0] + 120) ($f[2] - 40) ($f[1] + $_) } | Measure-Object -Maximum).Maximum }
  "${n}: $c colours where its buttons were, and steps of $t along the bar"; Check "${n}: nothing of them shows, and no title either" ($c -le 2 -and $t -le 12)
}
if ($wins.Contains("Named")) {
  $hw = $wins["Named"]; $f = Rect $hw; function Name-Seen { (12, 16, 20, 24 | ForEach-Object { Colours ($f[0] + 78) ($f[0] + 330) ($f[1] + $_) } | Measure-Object -Maximum).Maximum }
  Check "an icon and a name make way for them" ((Name-Seen) -le 2); [U]::SetWindowText($hw, "A Good Shop with a longer name") | Out-Null; Start-Sleep 2; "after it got a longer name: $(Name-Seen) colours"; Shot "02b-longer-name"
  Check "and so does a longer name later on" ((Name-Seen) -le 2)
  Click-Dot $hw 0; Check "red closes, at the left of a row as well" (Until { -not [U]::IsWindow($hw) } 5); $wins.Remove("Named")
}
if ($wins.Contains("Roomy")) {
  # A program that is still loading has nothing in its title row yet
  $hw = $wins["Roomy"]; [U]::SetForegroundWindow($hw) | Out-Null; Start-Sleep 1; $d = Dot $hw 0; $f = Rect $hw; [U]::PostMessage($hw, 0x8001, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 300
  Move-To $d[0] $d[1]; Start-Sleep -Milliseconds 900; $e = Dot $hw 0; "red at $($d -join ','), and at $($e -join ',') once the program had put something there"; Shot "02c-filled"
  Check "the buttons step aside for what a program puts in their place, onto a bar" ([U]::At($d[0], $d[1]) -eq $hw -and $e[0] -eq $d[0] -and $e[1] -eq $f[1] - 14 -and (Lit $hw))
}
# The same buttons do the same things there
function Wait-Here($ms) { foreach ($i in 1..($ms / 50)) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 50 } }
if ($wins.Contains("Chrome")) {
  $c = $wins["Chrome"]; [U]::SetForegroundWindow($c) | Out-Null; [U]::MoveWindow($c, 300, 200, 900, 560, $true) | Out-Null; Start-Sleep 1.5
  $d = Dot $c 2; Move-To $d[0] $d[1]; $t = [Diagnostics.Stopwatch]::StartNew(); $ok = Until { [U]::Shown("Menu") } 4; "offered after $($t.ElapsedMilliseconds) ms"; Start-Sleep -Milliseconds 400; Shot "06-chrome-tile"
  Check "Chrome: resting on green offers places to go" $ok; Key 0x1B; $null = Until { -not [U]::Shown("Menu") } 4; Move-To 960 1060; Start-Sleep 0.5
  # The bar moves the window, and so does the place where its own buttons were
  $f = Rect $c; Drag ($f[0] + 400) ($f[1] - 14) ($f[0] + 440) ($f[1] + 16) 30; Start-Sleep 1; $g = Rect $c; Drag ($g[2] - 60) ($g[1] + 20) ($g[2] - 20) ($g[1] + 50) 30; Start-Sleep 1; $e = Rect $c
  "Chrome dragged from $($f -join ',') to $($g -join ',') and $($e -join ',')"; Shot "06b-chrome-dragged"
  Check "Chrome: its bar moves it, and so does the blank part of its row" ([math]::Abs($g[0] - $f[0] - 40) -le 6 -and [math]::Abs($g[1] - $f[1] - 30) -le 6 -and [math]::Abs($e[0] - $g[0] - 40) -le 6 -and [math]::Abs($e[1] - $g[1] - 30) -le 6)
  # Its upper corners are as round as the lower ones
  $back = New-Object System.Windows.Forms.Form; $back.FormBorderStyle = "None"; $back.StartPosition = "Manual"; $back.ShowInTaskbar = $false; $back.BackColor = "Lime"
  $f = Rect $c; $f[1] -= 28; $back.SetBounds($f[0] - 200, $f[1] - 100, 1300, 300); $back.Show(); Wait-Here 300; [U]::SetForegroundWindow($c) | Out-Null; Wait-Here 1600
  $a = Pixel ($f[0] + 2) ($f[1] + 2); $b = Pixel ($f[2] - 3) ($f[1] + 2); "its upper corners over green: $a, $b"; Shot "06c-chrome-corners"; $back.Close(); Wait-Here 200
  Check "Chrome: its upper corners are round" (@($a, $b | Where-Object { $v = [int[]]$_.Split(","); $v[1] -gt 130 -and $v[0] -lt 90 }).Count -eq 2)
  Click-Dot $c 1; Start-Sleep 1; Check "Chrome: yellow minimises" ([U]::IsIconic($c)); [U]::ShowWindow($c, 9) | Out-Null; [U]::SetForegroundWindow($c) | Out-Null; Start-Sleep 1.5
}
if ($wins.Contains("Roomy")) { $hw = $wins["Roomy"]; [U]::SetForegroundWindow($hw) | Out-Null; Start-Sleep 1; Click-Dot $hw 0; Check "red closes, on a bar" (Until { -not [U]::IsWindow($hw) } 5); $wins.Remove("Roomy") }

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
$back = New-Object System.Windows.Forms.Form; $back.FormBorderStyle = "None"; $back.StartPosition = "Manual"; $back.ShowInTaskbar = $false; $back.BackColor = "White"
$f = Rect $n1; $back.SetBounds($f[0] + 300, $f[3] - 150, 800, 300); $back.Show(); Wait-Here 300; [U]::SetForegroundWindow($n1) | Out-Null; Wait-Here 1500
$light = Pixel ($f[2] - 2) ($f[3] - 2); $back.BackColor = "Black"; Wait-Here 5500; $dark = Pixel ($f[2] - 2) ($f[3] - 2); "behind the corner: $light, then $dark"; Shot "03b-corner"
Check "corners show what is behind them" ([int]$light.Split(",")[0] -gt 200 -and [int]$dark.Split(",")[0] -lt 60); $back.Close(); Wait-Here 300
$was = [U]::Frame($n1)
Click-Dot $n1 2; Move-To 900 900; Start-Sleep 1.5
"zoomed: $([U]::Frame($n1)) strip $([U]::Bounds('', [U]::Strip($n1)))"
Check "green zooms" ([U]::IsZoomed($n1))
Check "the strip sits under the menu bar" ([U]::Bounds('', [U]::Strip($n1)).StartsWith("0,$Bar,$W,"))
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
  "chrome zoomed: $([U]::Frame($c)) strip $([U]::Bounds('', [U]::Strip($c)))"; Shot "06d-chrome-zoomed"
  Check "a zoomed browser has all the room below its bar" ([U]::IsZoomed($c) -and [U]::Frame($c) -eq "0,$Top,$W,$($H - 81)" -and [U]::Bounds("", [U]::Strip($c)).StartsWith("0,$Bar,$W,") -and (Lit $c))
  Click-Dot $c 2; Start-Sleep 1.5; Check "and goes back to its size" (-not [U]::IsZoomed($c)); $f = Rect $c
  Chord 0x5B, 0x25; Start-Sleep 1.5; Key 0x1B; Start-Sleep -Milliseconds 500; [U]::SetForegroundWindow($c) | Out-Null; Move-To 1500 1060; Start-Sleep 1; "chrome snapped: $([U]::Frame($c)) strip $([U]::Bounds('', [U]::Strip($c)))"; Shot "06e-chrome-snapped"
  Check "snapped to a side, it has the same bar" ([U]::IsWindowArranged($c) -and [U]::Frame($c) -eq "0,$Top,$($W / 2),$($H - 81)" -and [U]::Bounds("", [U]::Strip($c)).StartsWith("0,$Bar,") -and (Lit $c))
  # At the very top there is no room for a bar, so it comes down
  [U]::MoveWindow($c, 300, 5, 900, 560, $true) | Out-Null; [U]::ShowWindow($c, 6) | Out-Null; Start-Sleep 1; [U]::ShowWindow($c, 9) | Out-Null; Start-Sleep 2; "chrome moved to the top: $([U]::Frame($c))"; Check "a browser at the very top comes down far enough for its bar" ((Rect $c)[1] -eq $Top)
  [U]::MoveWindow($c, $f[0] - 7, $f[1], $f[2] - $f[0] + 14, $f[3] - $f[1] + 7, $true) | Out-Null; Start-Sleep 1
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
Check "a snapped window keeps its strip, which reaches up to the menu bar" ([U]::Bounds('', [U]::Strip($n1)).StartsWith("0,$Bar,"))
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

# ---- The Finder has buttons of its own, which go onto the same kind of bar when it fills the screen
# This may become the Finder itself, so there is no waiting for it to end
Start-Process $Exe -ArgumentList "--files", "`"$env:USERPROFILE`""; $null = Until { [U]::Find("WapplesFinder") -ne [IntPtr]::Zero } 15; Start-Sleep 1.5; $x = [U]::Find("WapplesFinder")
if ($x -ne [IntPtr]::Zero) { [U]::ShowWindow($x, 3) | Out-Null; Start-Sleep 2; "the Finder zoomed: $([U]::Inside($x)), above it $([U]::Owner([U]::At(300, 44))) '$([U]::Text([U]::At(300, 44)))'"; Shot "17-finder"; Check "the Finder's buttons are on a bar too when it fills the screen" ([U]::Text([U]::At(300, 44)) -eq "Title Bar Buttons" -and [U]::Bounds("", [U]::At(300, 44)) -eq "0,$Bar,$W,$Top") }

# ---- The other way, by choice in System Settings: no bars, and the buttons at the right where there is no room at the left
Start-Process $Exe -ArgumentList "--app", "settings", "desktop"; $null = Until { [U]::Find("WapplesApp.settings") -ne [IntPtr]::Zero } 12; Start-Sleep 2
$at = Row "Windows with tabs or tools at the top"; Click $at[0] $at[1]; Start-Sleep 0.6; Shot "14-choice"; Key 0x28; Start-Sleep 0.1; Key 0x0D
Check "without bars, windows have all the room below the menu bar" (Until { [U]::Work() -eq "0,$Bar,$W,$($H - 81)" } 8); "work area $([U]::Work())"; Close-Settings; Start-Sleep 2
foreach ($n in "Chrome", "Edge", "Firefox", "Chatter") {
  if (-not $wins.Contains($n)) { continue }
  $hw = $wins[$n]; [U]::SetForegroundWindow($hw) | Out-Null; Move-To 960 1060; Start-Sleep -Milliseconds 900; $f = Rect $hw; $s = [int[]]([U]::Bounds('', [U]::Strip($hw)).Split(",")); $d = Dot $hw 0
  $c = Traces $hw $wide[$n]; "${n}: window $($f -join ',') strip $($s -join ','); red at $($d -join ','); colours where its buttons were: $c"; Shot "15-right-$($n.ToLower())"
  Check "without bars, ${n}: the round ones are in its own row, at the right, and lit" ($s[1] -eq $f[1] -and [math]::Abs($d[0] - $f[2] + 21) -le 2 -and (Lit $hw))
  Check "without bars, ${n}: its tabs are free, and its own buttons hidden" ([U]::At($f[0] + 200, $f[1] + 20) -eq $hw -and [U]::At($f[2] - 20, $f[1] + 12) -ne $hw -and $c -le 2)
}
if ($wins.Contains("Chrome")) { $c = $wins["Chrome"]; [U]::SetForegroundWindow($c) | Out-Null; Start-Sleep 0.6; Click-Dot $c 2; Move-To 960 1060; Start-Sleep 2; "chrome zoomed without a bar: $([U]::Frame($c))"; Shot "16-right-zoomed"; Check "without bars, a zoomed browser begins below the menu bar" ((Rect $c)[1] -eq $Bar -and (Lit $c)); Click-Dot $c 2; Start-Sleep 1.5 }
if ($x -ne [IntPtr]::Zero) { "the Finder, which still fills the screen: $([U]::Inside($x))"; Check "and the Finder fills it, with its buttons inside" ([U]::Inside($x) -match "^0,$Bar,$W,($($H - 81)|$($H - 82))$" -and [U]::At(300, 44) -eq $x); Close-It $x }

& $Exe --quit | Out-Null; Start-Sleep 3
Check "nothing is left behind" ($p.HasExited -and [U]::Strip($n1) -eq [IntPtr]::Zero); Shot "13-after"
Get-Process chrome, msedge, firefox, notepad, powershell -ErrorAction SilentlyContinue | Stop-Process -Force
Finish
exit $script:fail
