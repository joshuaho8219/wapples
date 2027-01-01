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
# Red, yellow and green, where the three are on a window
function Lit($x) { $c = 0..2 | ForEach-Object { $d = Dot $x $_; Pixel $d[0] $d[1] }; $v = $c | ForEach-Object { , [int[]]$_.Split(",") }; "  round buttons: $($c -join ' ')" | Write-Host
  $v[0][0] -gt 200 -and $v[0][1] -lt 140 -and $v[1][0] -gt 200 -and $v[1][1] -gt 140 -and $v[1][2] -lt 120 -and $v[2][0] -lt 110 -and $v[2][1] -gt 150 }
# How many colours there are at most where a window had its own buttons, next to the round ones
function Traces($x, $wide, $to = 72) { $f = Rect $x; (8, 12, 15, 18, 22 | ForEach-Object { Colours ($f[2] - $wide) ($f[2] - $to) ($f[1] + $_) } | Measure-Object -Maximum).Maximum }
$wide = @{ Chrome = 136; Edge = 136; Firefox = 136; Explorer = 136; Chatter = 82; Roomy = 136; Named = 136 }
if ($wins.Contains("Edge")) {
  $e = $wins["Edge"]; $null = Until { (Rect $e)[1] -eq $Top -and [U]::Strip($e) -ne [IntPtr]::Zero } 10; [U]::SetForegroundWindow($e) | Out-Null; Start-Sleep 1
  "Edge, which filled the screen first: $([U]::Frame($e)) strip $([U]::Bounds('', [U]::Strip($e)))"; Shot "01b-edge-zoomed"
  Check "a browser that filled the screen before makes room for the menu bar, and for nothing else" ([U]::Frame($e) -eq "0,$Top,$W,$($H - 81)" -and [U]::Strip($e) -ne [IntPtr]::Zero)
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
# ---- Windows that keep tabs or tools in their title row have the round buttons in there as well: at the right,
# where their own were, or at the left if nothing is there to click on
foreach ($n in "Chrome", "Edge", "Firefox", "Explorer", "Chatter", "Roomy", "Named") {
  if (-not $wins.Contains($n)) { continue }
  $hw = $wins[$n]; [U]::SetForegroundWindow($hw) | Out-Null; Move-To 960 1060; Start-Sleep -Milliseconds 900
  $f = Rect $hw; $s = [int[]]([U]::Bounds('', [U]::Strip($hw)).Split(",")); $left = $n -in "Roomy", "Named"; $d = Dot $hw 0; $mid = [int](($f[0] + $f[2]) / 2)
  Check "${n}: no bar on top of it" ($s[1] -eq $f[1])
  Check "${n}: what is in its title row can still be clicked" ([U]::At($(if ($left) { $mid } else { $f[0] + 200 }), $f[1] + 20) -eq $hw)
  Check "${n}: its own buttons cannot" ([U]::At($f[2] - 20, $f[1] + 12) -ne $hw)
  $c = Traces $hw $wide[$n] $(if ($left) { 4 } else { 72 }); "${n}: $c colours where its buttons were"; Check "${n}: nothing of them shows" ($c -le 2)
  Check "${n}: the round ones are at the $(if ($left) { 'left' } else { 'right' }), and lit" ((Lit $hw) -and $(if ($left) { $d[0] -eq $f[0] + 21 } else { [math]::Abs($d[0] - $f[2] + 21) -le 2 }))
  Shot "02-$($n.ToLower())"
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
  Move-To $d[0] $d[1]; Start-Sleep -Milliseconds 500; $e = Dot $hw 0; "red at $($d -join ','), and at $($e -join ',') once the program had put something there"; Shot "02c-filled"
  Check "the buttons step aside for what a program puts in their place" ([U]::At($d[0], $d[1]) -eq $hw -and [math]::Abs($e[0] - $f[2] + 21) -le 2 -and (Lit $hw))
}
# The same buttons do the same things there
function Wait-Here($ms) { foreach ($i in 1..($ms / 50)) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 50 } }
if ($wins.Contains("Chrome")) {
  $c = $wins["Chrome"]; [U]::SetForegroundWindow($c) | Out-Null; [U]::MoveWindow($c, 300, 200, 900, 560, $true) | Out-Null; Start-Sleep 1.5
  $d = Dot $c 2; Move-To $d[0] $d[1]; $t = [Diagnostics.Stopwatch]::StartNew(); $ok = Until { [U]::Shown("Menu") } 4; "offered after $($t.ElapsedMilliseconds) ms"; Start-Sleep -Milliseconds 400; Shot "06-chrome-tile"
  Check "Chrome: resting on green offers places to go" $ok; Key 0x1B; $null = Until { -not [U]::Shown("Menu") } 4; Move-To 960 1060; Start-Sleep 0.5
  # The blank part beside them moves the window, and so does what is left of the row
  $f = Rect $c; Drag ($f[2] - 100) ($f[1] + 20) ($f[2] - 20) ($f[1] + 80) 30; Start-Sleep 1; $g = Rect $c; "Chrome dragged from $($f -join ',') to $($g -join ',')"; Shot "06b-chrome-dragged"
  Check "Chrome: the blank part beside them moves it" ([math]::Abs($g[0] - $f[0] - 80) -le 6 -and [math]::Abs($g[1] - $f[1] - 60) -le 6)
  # Its upper corners are as round as the lower ones
  $back = New-Object System.Windows.Forms.Form; $back.FormBorderStyle = "None"; $back.StartPosition = "Manual"; $back.ShowInTaskbar = $false; $back.BackColor = "Lime"
  $f = Rect $c; $back.SetBounds($f[0] - 200, $f[1] - 100, 1300, 300); $back.Show(); Wait-Here 300; [U]::SetForegroundWindow($c) | Out-Null; Wait-Here 1600
  $a = Pixel ($f[0] + 2) ($f[1] + 2); $b = Pixel ($f[2] - 3) ($f[1] + 2); "its upper corners over green: $a, $b"; Shot "06c-chrome-corners"; $back.Close(); Wait-Here 200
  Check "Chrome: its upper corners are round" (@($a, $b | Where-Object { $v = [int[]]$_.Split(","); $v[1] -gt 130 -and $v[0] -lt 90 }).Count -eq 2)
  Click-Dot $c 1; Start-Sleep 1; Check "Chrome: yellow minimises" ([U]::IsIconic($c)); [U]::ShowWindow($c, 9) | Out-Null; [U]::SetForegroundWindow($c) | Out-Null; Start-Sleep 1.5
}
if ($wins.Contains("Roomy")) { $hw = $wins["Roomy"]; [U]::SetForegroundWindow($hw) | Out-Null; Start-Sleep 1; Click-Dot $hw 0; Check "red closes, at the right of a row" (Until { -not [U]::IsWindow($hw) } 5); $wins.Remove("Roomy") }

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
Check "the strip sits under the menu bar" ([U]::Bounds('', [U]::Strip($n1)).StartsWith("0,$Top,$W,"))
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
  Check "a zoomed browser has all the room below the menu bar" ([U]::IsZoomed($c) -and [U]::Frame($c) -eq "0,$Top,$W,$($H - 81)" -and (Lit $c))
  Click-Dot $c 2; Start-Sleep 1.5; Check "and goes back to its size" (-not [U]::IsZoomed($c))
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

# ---- The other way, by choice in System Settings: those windows get a bar on top, and all others below the menu bar
# leave room for one
Start-Process $Exe -ArgumentList "--app", "settings", "desktop"; $null = Until { [U]::Find("WapplesApp.settings") -ne [IntPtr]::Zero } 12; Start-Sleep 2
$at = Row "Windows with tabs or tools at the top"; Click $at[0] $at[1]; Start-Sleep 0.6; Shot "14-choice"; Key 0x28; Start-Sleep 0.1; Key 0x0D
Check "with bars, windows are kept that much lower" (Until { [U]::Work() -eq "0,58,$W,$($H - 81)" } 8); "work area $([U]::Work())"; Close-Settings; Start-Sleep 2
foreach ($n in "Chrome", "Edge", "Firefox", "Chatter") {
  if (-not $wins.Contains($n)) { continue }
  $hw = $wins[$n]; [U]::SetForegroundWindow($hw) | Out-Null; Move-To 960 1060; Start-Sleep -Milliseconds 900; $f = Rect $hw; $s = [int[]]([U]::Bounds('', [U]::Strip($hw)).Split(","))
  $c = Traces $hw $wide[$n] 4; $t = (-19, -14, -9 | ForEach-Object { Colours ($f[0] + 120) ($f[2] - 40) ($f[1] + $_) } | Measure-Object -Maximum).Maximum
  "${n}: window $($f -join ',') strip $($s -join ','); colours where its buttons were: $c, and along the bar: $t"; Shot "15-bar-$($n.ToLower())"
  Check "with bars, ${n}: one on top, with the round buttons at the left" ($s[1] -eq $f[1] - 28 -and (Dot $hw 0)[0] -eq $f[0] + 21 -and (Lit $hw))
  Check "with bars, ${n}: its tabs are free, its own buttons hidden, and there is no title" ([U]::At($f[0] + 200, $f[1] + 20) -eq $hw -and [U]::At($f[2] - 20, $f[1] + 12) -ne $hw -and $c -le 2 -and $t -le 2)
}
if ($wins.Contains("Chrome")) { $c = $wins["Chrome"]; [U]::SetForegroundWindow($c) | Out-Null; Start-Sleep 0.6; Click-Dot $c 2; Move-To 960 1060; Start-Sleep 2; "chrome zoomed below its bar: $([U]::Frame($c))"; Shot "16-bar-zoomed"; Check "with bars, a zoomed browser leaves it room" ((Rect $c)[1] -eq 58 -and [U]::Strip($c) -ne [IntPtr]::Zero); Click-Dot $c 2; Start-Sleep 1.5 }
# This may become the Finder itself, so there is no waiting for it to end
Start-Process $Exe -ArgumentList "--files", "`"$env:USERPROFILE`""; $null = Until { [U]::Find("WapplesFinder") -ne [IntPtr]::Zero } 15; Start-Sleep 1.5; $x = [U]::Find("WapplesFinder")
if ($x -ne [IntPtr]::Zero) { [U]::ShowWindow($x, 3) | Out-Null; Start-Sleep 2; $s = [U]::At(300, 44); "the Finder zoomed: above it '$([U]::Text($s))' $([U]::Bounds('', $s))"; Shot "17-bar-finder"; Check "with bars, the Finder's buttons are on one too when it fills the screen" ([U]::Text($s) -eq "Title Bar Buttons" -and [U]::Bounds("", $s) -eq "0,30,$W,58"); Close-It $x }

& $Exe --quit | Out-Null; Start-Sleep 3
Check "nothing is left behind" ($p.HasExited -and [U]::Strip($n1) -eq [IntPtr]::Zero); Shot "13-after"
Get-Process chrome, msedge, firefox, notepad, powershell -ErrorAction SilentlyContinue | Stop-Process -Force
Finish
exit $script:fail
