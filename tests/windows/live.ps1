# Glass over things that move: a wallpaper that is alive, other windows, and Rainmeter's widgets. Checks that
# every kind of glass shows what is behind it now, that screenshots still show the glass, and what it costs.
param([string]$Exe, [string]$Out = "shots", [switch]$Quick)
. "$PSScriptRoot/lib.ps1"

$colors = "$env:TEMP\live-colors.txt"
function Wall($one, $two = $one, $speed = 0) { "$one $two $speed" | Set-Content $colors }
$red = "210,40,40"; $blue = "40,60,210"
function Is-Red($c) { $v = [int[]]$c.Split(","); $v[0] - $v[2] -gt 25 }
function Is-Blue($c) { $v = [int[]]$c.Split(","); $v[2] - $v[0] -gt 25 }
# Whether the glass at a point follows the wallpaper from red to blue and back, and how soon
function Follows($what, $x, $y) {
  Wall $red; $a = Until { Is-Red (Pixel $x $y) } 4; $c1 = Pixel $x $y
  $t = [Diagnostics.Stopwatch]::StartNew(); Wall $blue; $b = Until { Is-Blue (Pixel $x $y) } 4; $ms = $t.ElapsedMilliseconds; $c2 = Pixel $x $y
  Write-Host "${what} at $x,${y}: $c1 over red, $c2 over blue, after $ms ms"
  $a -and $b
}
function Window-Mid($name) { $r = [int[]]([U]::Bounds($name).Split(",")); , $r }

foreach ($pr in Get-Process | Where-Object { $_.MainWindowHandle -ne 0 -and $_.ProcessName -ne "explorer" }) { [U]::ShowWindow($pr.MainWindowHandle, 6) | Out-Null }

# Nobody is welcomed twice; the welcome would come up in front of everything
$sf = "$env:APPDATA/Wapples/settings.json"; New-Item -ItemType Directory -Force (Split-Path $sf) | Out-Null; '{ "welcomed": true }' | Set-Content $sf -Encoding utf8

if (-not $Quick) {
# ---- Started while something fills the screen, such as a game
$code = "Add-Type -AssemblyName System.Windows.Forms; `$f = New-Object Windows.Forms.Form; `$f.Text = 'Game'; `$f.FormBorderStyle = 'None'; `$f.StartPosition = 'Manual'; `$f.Bounds = [Windows.Forms.Screen]::PrimaryScreen.Bounds; `$f.BackColor = 'Black'; `$f.Add_Shown({ `$f.Activate() }); [Windows.Forms.Application]::Run(`$f)"
$game = Start-Process powershell -ArgumentList "-STA", "-NoProfile", "-EncodedCommand", ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code))) -PassThru -WindowStyle Hidden
$null = Until { [U]::Titled("Game") -ne [IntPtr]::Zero } 15; Start-Sleep 1; "in front: $([U]::Class([U]::GetForegroundWindow()))"
$p = Start-Process $Exe -PassThru; Start-Sleep 8; $c0 = Spent $p; Start-Sleep 3; $t = Since $p $c0
"started behind a full screen: $t ms of CPU in 3 s, dock $([U]::Shown('Dock')), menu bar $([U]::Shown('Menu Bar')); $(Memory $p)"; Shot "00-game"
Check "stays out of the way of something that fills the screen" (-not ([U]::Shown("Dock") -or [U]::Shown("Menu Bar")))
Check "and quiet" ($t -lt 600)
Stop-Process $game -Force; Check "comes up once that has gone" (Until { [U]::Shown("Dock") -and [U]::Shown("Menu Bar") } 10)
& $Exe --quit | Out-Null; $null = Until { $p.HasExited } 10; if (-not $p.HasExited) { Check "exits when asked, the first time" $false; Stop-Process $p -Force }
Close-Settings
}

Wall $red
$live = Start-Process powershell -ArgumentList "-STA", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "$PSScriptRoot\live-wallpaper.ps1", "-Colors", $colors -PassThru -WindowStyle Hidden
Check "the stand-in wallpaper shows" (Until { Is-Red (Pixel 1000 700) } 15)
$p = Start-Process $Exe -PassThru
if (-not (Until { [U]::Shown("Dock") } 20)) { Check "starts over a live wallpaper" $false; Shot "00-stuck"; Finish; exit 1 }
Start-Sleep 6
Key 0x1B; Close-Settings; Start-Sleep 1; Shot "01-live-desktop"
Check "the live wallpaper is still there" (Is-Red (Pixel 1000 700))

# ---- Each kind of glass
$d = Window-Mid "Dock"; $dx = [int](($d[0] + $d[2]) / 2); $dy = $d[1] + 92
Check "the dock follows a live wallpaper" (Follows "dock" $dx $dy)
Shot "02-dock-blue"
Wall "250,250,240"; Start-Sleep 2; Shot "03-bright"; $ink = [Math]::Min([int](Pixel (Cell "File") 14).Split(",")[0], [int](Pixel ((Cell "File") + 1) 15).Split(",")[0])
function Ink { $l = 255; $h = 0; foreach ($x in -8..8) { foreach ($y in 11..18) { $v = [int](Pixel ((Cell "File") + $x) $y).Split(",")[1]; $l = [Math]::Min($l, $v); $h = [Math]::Max($h, $v) } }; , @($l, $h) }
$i1 = Ink; Wall "20,20,30"; Start-Sleep 2; $i2 = Ink; "menu bar over bright: $($i1 -join '..'), over dark: $($i2 -join '..')"
Check "the menu bar's text turns dark over a bright wallpaper, and white over a dark one" ($i1[0] -lt 110 -and $i2[1] -gt 190)

Click 24 14; Start-Sleep 1; $m = Window-Mid "Menu"; Check "an open menu follows it" (Follows "menu" ($m[0] + 94) ($m[1] + 37)); Shot "04-menu"; Key 0x1B; Start-Sleep -Milliseconds 400
& $Exe --control | Out-Null; Start-Sleep 1; $m = Window-Mid "Control Center"; Check "Control Center follows it" (Follows "control" ([int](($m[0] + $m[2]) / 2)) ($m[1] + 41)); Shot "05-control"; Key 0x1B; Start-Sleep -Milliseconds 400
& $Exe --search | Out-Null; Start-Sleep 1; $m = Window-Mid "Search"; "search: $($m -join ',')"; Check "Search follows it" (Follows "search" ($m[0] + 344) ($m[1] + 52)); Shot "06-search"; Key 0x1B; Start-Sleep -Milliseconds 400
& $Exe --library | Out-Null; Start-Sleep 2; $m = Window-Mid "Launchpad"; Check "Launchpad follows it" (Follows "launchpad" ($m[0] + 50) ($m[1] + 200)); Key 0x1B; Start-Sleep -Milliseconds 400

# ---- Other windows
$tf = New-Object System.Windows.Forms.Form; $tf.Text = "Behind"; $tf.StartPosition = "Manual"; $tf.ShowInTaskbar = $true; $tf.BackColor = [System.Drawing.Color]::FromArgb(40, 190, 60); $tf.SetBounds(300, 200, 900, 560); $tf.Show()
function Wait-Form($n) { foreach ($i in 1..$n) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 50 } }
function Is-Green($c) { $v = [int[]]$c.Split(","); $v[1] - [Math]::Max($v[0], $v[2]) -gt 12 }
Wait-Form 20; Wall $red
Start-Process $Exe -ArgumentList "--app", "settings", "general"; $null = Until { [U]::Find("WapplesApp.settings") -ne [IntPtr]::Zero } 12; Wait-Form 40
$s = [U]::Find("WapplesApp.settings"); [U]::MoveWindow($s, 420, 240, 900, 640, $true) | Out-Null; Wait-Form 50
$f = [int[]]([U]::Inside($s).Split(",")); $sx = $f[0] + 5; $sy = $f[1] + 200; $c1 = Pixel $sx $sy; Shot "07-settings-over-window"
# Without a graphics card the compositor cannot do it, and there is a new picture whenever something happens to the window
function Nudge($dx) { [U]::MoveWindow($s, 420 + $dx, 240, 900, 640, $true) | Out-Null; Wait-Form 30 }
$tf.BackColor = [System.Drawing.Color]::FromArgb(40, 60, 220); Wait-Form 20; Nudge 2; $c2 = Pixel $sx $sy
$tf.Hide(); Wait-Form 20; Nudge 0; $c3 = Pixel $sx $sy; "System Settings' glass over a green window: $c1, once that is blue: $c2, and over the red wallpaper: $c3"; Shot "08-settings-over-wallpaper"
Check "System Settings shows the window behind it" ([U]::IsWindowVisible($s) -and (Is-Green $c1))
Check "and its changes" (Is-Blue $c2)
Check "and the live wallpaper" (Is-Red $c3)
$q = Get-Process wapples | Where-Object Id -ne $p.Id | Sort-Object StartTime | Select-Object -Last 1; $c0 = Spent $q; Start-Sleep 8; $t = Since $q $c0; "System Settings at rest: $t ms in 8 s; $(Memory $q)"
Check "System Settings sleeps while nothing happens to it" ([U]::IsWindowVisible($s) -and $t -lt 20)
Close-Settings
# Have it try the compositor all the same, which shows nothing here
$tf.BackColor = [System.Drawing.Color]::FromArgb(40, 190, 60); $tf.Show(); Wait-Form 20
$env:WAPPLES_TRY_COMPOSITOR = "1"; Start-Process $Exe -ArgumentList "--app", "settings", "general"; $env:WAPPLES_TRY_COMPOSITOR = $null
$null = Until { [U]::Find("WapplesApp.settings") -ne [IntPtr]::Zero } 12; Wait-Form 50; $s = [U]::Find("WapplesApp.settings"); Nudge 0; $null = Until { Last-Log "compositor does not show" } 5; $c1 = Pixel $sx $sy
"with the compositor: $c1; $(Last-Log 'the compositor')"; Shot "08b-settings-compositor"
# In a session from afar the compositor does show it
$afar = [System.Windows.Forms.SystemInformation]::TerminalServerSession
Check "a window notices when the compositor shows nothing, and takes pictures" ((Is-Green $c1) -and ($afar -or (Last-Log "compositor does not show")))
Close-Settings
# A window under the dock that changes what it shows
$tf.BackColor = [System.Drawing.Color]::FromArgb(40, 190, 60); $tf.SetBounds($dx - 380, 700, 760, 360); $tf.Show(); Wait-Form 40; $c1 = Pixel $dx $dy
$tf.BackColor = [System.Drawing.Color]::FromArgb(40, 60, 220); Wait-Form 30; $c2 = Pixel $dx $dy; "the dock over a green window: $c1, once that is blue: $c2"; Shot "09-dock-over-window"
Check "the dock shows a window under it, and its changes" ((Is-Green $c1) -and (Is-Blue $c2))
# Another one that opens right there, and then goes away without anybody using either of them
$tn = New-Object System.Windows.Forms.Form; $tn.FormBorderStyle = "None"; $tn.StartPosition = "Manual"; $tn.ShowInTaskbar = $false; $tn.BackColor = [System.Drawing.Color]::FromArgb(40, 190, 60); $tn.SetBounds($dx - 300, 720, 600, 340)
$tn.Show(); $a = Until { Wait-Form 4; Is-Green (Pixel $dx $dy) } 6; $c1 = Pixel $dx $dy; $tn.Activate(); Wait-Form 10
[U]::MoveWindow($tn.Handle, 300, 100, 400, 300, $true) | Out-Null; $b = Until { Wait-Form 4; Is-Blue (Pixel $dx $dy) } 6; "a new window under it: $c1, and once that is elsewhere: $(Pixel $dx $dy)"
Check "and one that opens under it, until that goes" ($a -and $b); $tn.Close()
$tf.SetBounds(300, 200, 900, 560); Wait-Form 30
Check "no frozen corners over a live wallpaper" ([U]::Surfaces("Corner") -eq 0)

# ---- Overview, with the desktop as it is
Wall $red; & $Exe --overview | Out-Null; Start-Sleep 2; $c1 = Pixel 40 600; Wall $blue; Start-Sleep 1; $c2 = Pixel 40 600; Shot "10-overview"; Key 0x1B; Start-Sleep 1
"overview: $c1 over red, $c2 over blue"; Check "the overview shows the live wallpaper" ((Is-Red $c1) -and (Is-Blue $c2))
$tf.Close()

# ---- Screenshots: whoever presses Print Screen wants the dock on it
Wall $red; Start-Sleep 1; [System.Windows.Forms.Clipboard]::Clear(); Set-ItemProperty "HKCU:/Control Panel/Keyboard" PrintScreenKeyForSnippingEnabled 0 -ErrorAction SilentlyContinue
# Windows can take a moment to put it there, and may not have heard of the setting above yet
$i = $null; foreach ($n in 1..3) { if (-not $i) { Key 0x2C; $null = Until { $script:i = [System.Windows.Forms.Clipboard]::GetImage(); $null -ne $script:i } 3 } }
if ($i) { $x = Slot "Finder"; $c = ([System.Drawing.Bitmap]$i).GetPixel($x, $H - 40); "Print Screen over the Finder's icon: $($c.R),$($c.G),$($c.B)"; $i.Save("$Out/11-print-screen.png"); $good = $c.B -gt 150 } else { "Print Screen gave no picture"; $good = $false }
Check "Print Screen shows the dock" $good

# ---- Recorders: many duplicate the desktop, which used to leave the glass out
Check "the glass gets its pictures from the compositor" ([bool](Last-Log "the compositor provides glass")); Last-Log "the compositor"
$rec = Join-Path (Split-Path $Exe) "recorder.exe"
# The average of the differences between two pictures of a place, step by step
function Apart($a, $b, $r) { $n = 0; $sum = 0; for ($x = $r[0]; $x -lt $r[2]; $x += 7) { for ($y = $r[1]; $y -lt $r[3]; $y += 7) { $p = $a.GetPixel($x, $y); $q = $b.GetPixel($x, $y); $sum += [Math]::Abs($p.R - $q.R) + [Math]::Abs($p.G - $q.G) + [Math]::Abs($p.B - $q.B); $n++ } }; [Math]::Round($sum / 3 / [Math]::Max($n, 1), 1) }
function Record($name) { $f = "$Out/$name.bmp"; Write-Host (& $rec $f); $i = [System.Drawing.Image]::FromFile($f); $c = New-Object System.Drawing.Bitmap $i; $i.Dispose(); Remove-Item $f; $c.Save("$Out/$name.png"); $c }
Click 24 14; Start-Sleep 2; $m = Window-Mid "Menu"; $seen = Record "15-recording-menu"; Shot "16-screen-menu"; $shown = [System.Drawing.Bitmap]::FromFile("$Out/16-screen-menu.png")
$bar = @(0, 0, $W, 28); $low = @(($d[0] + 40), ($d[1] + 60), ($d[2] - 40), ($d[3] - 10)); $pane = @(($m[0] + 40), ($m[1] + 40), ($m[2] - 40), ($m[3] - 40))
$x = Slot "Finder"; $c = $seen.GetPixel($x, $H - 40); $gaps = (Apart $seen $shown $bar), (Apart $seen $shown $low), (Apart $seen $shown $pane)
"recorded over the Finder's icon: $($c.R),$($c.G),$($c.B); difference to the screen in the menu bar, the dock and the menu: $($gaps -join ', ')"
Check "a recorder that duplicates the desktop sees the dock" ($c.B -gt 150 -and $gaps[1] -lt 4); Check "and the menu bar" ($gaps[0] -lt 4); Check "and an open menu" ($gaps[2] -lt 4)
Check "while the glass goes on following what is behind it" (Follows "menu" ($m[0] + 94) ($m[1] + 37)); $seen.Dispose(); $shown.Dispose(); Key 0x1B; Start-Sleep 1

# ---- What it costs
Move-To 960 500; Start-Sleep 5; $b0 = By-Thread $p; $c0 = Spent $p; Start-Sleep 10; $t = Since $p $c0
"over a live wallpaper that is still: $t ms of CPU in 10 s; by thread: $(Who-Since $p $b0); $(Memory $p)"
Check "a wallpaper that could move but does not costs under 0.5% of a core" ($t -lt 50)
Wall "232,120,40" "30,70,190" 4; Start-Sleep 3; $b0 = By-Thread $p; $c0 = Spent $p; Start-Sleep 10; $t = Since $p $c0; Shot "12-moving"
"over one that moves all the time: $t ms of CPU in 10 s; by thread: $(Who-Since $p $b0)"
Wall $red; Start-Sleep 1

# ---- Nothing is left behind by panels that come and go
$p.Refresh(); $h0 = $p.HandleCount; $m0 = Memory $p
foreach ($i in 1..12) { Click 24 14; Start-Sleep -Milliseconds 450; Key 0x1B; Start-Sleep -Milliseconds 250 }
Start-Sleep 2; $p.Refresh(); "after opening a menu 12 times: $($p.HandleCount - $h0) handles more; $m0, then $(Memory $p)"
Check "menus that come and go leave nothing behind" ($p.HandleCount - $h0 -lt 30)

# ---- Rainmeter itself, if it can be had
if (-not $Quick) { $null = Start-Process choco -ArgumentList "install rainmeter -y --no-progress --limit-output" -PassThru -Wait -WindowStyle Hidden }
$r = "$env:ProgramFiles\Rainmeter\Rainmeter.exe"
if (Test-Path $r) {
  Start-Process $r; Start-Sleep 9
  # It opens with a welcome in the middle; the clock and the lists at the top right stay
  Chord 0x5B, 0x44; Start-Sleep 2; Shot "13-rainmeter"
  $skins = @([U]::All("RainmeterMeterWindow") | ForEach-Object { , ([int[]]([U]::Bounds("", $_).Split(","))) })
  "skins: $(($skins | ForEach-Object { $_ -join ',' }) -join '  ')"; $l = "$(Last-Log 'desktop icons:')"; $l
  $icons = [regex]::Matches($l, "=(-?\d+),(-?\d+)") | ForEach-Object { , @([int]$_.Groups[1].Value, [int]$_.Groups[2].Value) }
  $hit = foreach ($i in $icons) { foreach ($k in $skins) { if ($i[0] + 32 -gt $k[0] -and $i[0] - 32 -lt $k[2] -and $i[1] + 32 -gt $k[1] -and $i[1] - 32 -lt $k[3]) { "$($i -join ',') under $($k -join ',')" } } }
  "icons under skins: $($hit -join '; ')"; Check "icons make room for Rainmeter's skins" ($icons.Count -gt 0 -and $skins.Count -gt 0 -and -not $hit)
  $k = [int[]]("$($skins | ForEach-Object { "$($_ -join ',')" } | Sort-Object { $v = [int[]]$_.Split(","); ($v[2] - $v[0]) * ($v[3] - $v[1]) } | Select-Object -Last 1)".Split(",")); $at = [U]::At([int](($k[0] + $k[2]) / 2), [int](($k[1] + $k[3]) / 2))
  Check "skins stay in reach of the pointer" ([U]::Class($at) -eq "RainmeterMeterWindow")
  Click 900 760; Start-Sleep 1; $at = [U]::At([int](($k[0] + $k[2]) / 2), [int](($k[1] + $k[3]) / 2)); Check "also after a click on the desktop" ([U]::Class($at) -eq "RainmeterMeterWindow")
  # Icons go back to where they were once the skins have gone
  $was = "$(Get-Content $Log | Select-String 'desktop icons:' | Select-Object -First 1)" -replace "^.*icons: "
  & $r "!Quit"; Check "icons go back once the skins have gone" (Until { ("$(Last-Log 'desktop icons:')" -replace "^.*icons: ") -eq $was } 12)
  Get-Process Rainmeter -ErrorAction SilentlyContinue | Stop-Process -Force
} else { "Rainmeter is not to be had" }

# ---- Gadgets, which GadgetPack brings back from Windows 7
if (-not $Quick) { $null = Start-Process choco -ArgumentList "install 8gadgetpack -y --no-progress --limit-output" -PassThru -Wait -WindowStyle Hidden }
$r = "$env:ProgramFiles\Windows Sidebar\sidebar.exe"
if (Test-Path $r) {
  $was = "$(Last-Log 'desktop icons:')" -replace "^.*icons: "; Start-Process $r
  function Gadgets { @(@("BasicWindow", "7 Sidebar") | ForEach-Object { [U]::All($_) } | Where-Object { [U]::Owner($_) -eq "sidebar" } | ForEach-Object { , ([int[]]([U]::Bounds("", $_).Split(","))) } | Where-Object { $_[2] - $_[0] -ge 24 }) }
  $null = Until { (Gadgets).Count -gt 1 } 20; Start-Sleep 5; Shot "13b-gadgets"; $all = Gadgets
  "gadgets: $(($all | ForEach-Object { $_ -join ',' }) -join '  ')"; $l = "$(Last-Log 'desktop icons:')"; $l
  $hit = foreach ($i in [regex]::Matches($l, "=(-?\d+),(-?\d+)")) { $x = [int]$i.Groups[1].Value; $y = [int]$i.Groups[2].Value; foreach ($k in $all) { if ($x + 32 -gt $k[0] -and $x - 32 -lt $k[2] -and $y + 32 -gt $k[1] -and $y - 32 -lt $k[3]) { "$x,$y under $($k -join ',')" } } }
  "icons under gadgets: $($hit -join '; ')"; Check "icons make room for gadgets" ($all.Count -gt 1 -and -not $hit)
  Get-Process sidebar, 8GadgetPack -ErrorAction SilentlyContinue | Stop-Process -Force; Check "and go back once those have gone" (Until { ("$(Last-Log 'desktop icons:')" -replace "^.*icons: ") -eq $was } 75)
} else { "GadgetPack is not to be had" }

& $Exe --quit | Out-Null; Start-Sleep 3; Check "exits when asked" $p.HasExited
# ---- The other way, for where the compositor does not play along
Wall $red; $env:WAPPLES_NO_MIRROR = "1"; $p = Start-Process $Exe -PassThru; $env:WAPPLES_NO_MIRROR = $null; $null = Until { [U]::Shown("Dock") } 20; Start-Sleep 5; Close-Settings
$d = Window-Mid "Dock"; Check "the dock also follows it without the compositor's help" (Follows "dock" ([int](($d[0] + $d[2]) / 2)) ($d[1] + 92))
Wall $red; Start-Sleep 1; & $Exe --quit | Out-Null; $null = Until { $p.HasExited } 10; Check "exits when asked, the last time" $p.HasExited
Check "the live wallpaper stays when Wapples goes" (Is-Red (Pixel 1000 700)); Shot "14-after"
Stop-Process $live -Force; Get-Process wapples -ErrorAction SilentlyContinue | Stop-Process -Force

if (-not $Quick) {
# ---- Explorer comes later than Wapples, as it can at sign-in. Until it does, Windows lets nobody capture a window.
# Whenever it goes, Windows starts it again, so for a while it is made to go each time
$on = "$env:TEMP\explorer-may-come"; Remove-Item $on -ErrorAction SilentlyContinue; $n0 = @(Get-Content $Log).Count
$down = Start-Process pwsh -ArgumentList "-NoProfile", "-Command", "while (-not (Test-Path '$on')) { Get-Process explorer -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep -Milliseconds 100 }" -PassThru -WindowStyle Hidden; Start-Sleep 4
function News($what) { [bool](Get-Content $Log | Select-Object -Skip $n0 | Select-String $what -SimpleMatch) }
$p = Start-Process $Exe -PassThru; $null = Until { [U]::Shown("Dock") } 20; Start-Sleep 5; Close-Settings
$tf = New-Object System.Windows.Forms.Form; $tf.FormBorderStyle = "None"; $tf.StartPosition = "Manual"; $tf.ShowInTaskbar = $false; $tf.BackColor = [System.Drawing.Color]::FromArgb(40, 190, 60)
$d = Window-Mid "Dock"; $dx = [int](($d[0] + $d[2]) / 2); $dy = $d[1] + 92; $tf.Show(); $tf.SetBounds($dx - 380, 700, 760, 360)
# Whether the dock shows a window under it in green and, once that is blue, in blue
function Dock-Shows($when) {
  # Windows may have moved it, and it may not know of that
  [U]::MoveWindow($tf.Handle, $dx - 380, 700, 760, 360, $true) | Out-Null; $tf.BackColor = [System.Drawing.Color]::FromArgb(40, 190, 60); $a = Until { Wait-Form 4; Is-Green (Pixel $dx $dy) } 8; $c1 = Pixel $dx $dy
  $tf.BackColor = [System.Drawing.Color]::FromArgb(40, 60, 220); $b = Until { Wait-Form 4; Is-Blue (Pixel $dx $dy) } 8; Write-Host "${when}: the dock over a green window: $c1, once that is blue: $(Pixel $dx $dy)"; $a -and $b
}
$ok = Dock-Shows "without Explorer"; Check "without Explorer there are no views from the compositor" (News "no more views from the compositor"); Check "but the dock shows what is under it" $ok
"on" | Set-Content $on; $null = $down.WaitForExit(5000); $t = [Diagnostics.Stopwatch]::StartNew(); $null = Until { [U]::Tray() -ne [IntPtr]::Zero } 20; "Explorer is there after $($t.ElapsedMilliseconds) ms"
if ([U]::Tray() -eq [IntPtr]::Zero) { "nobody has started it again"; Start-Process explorer.exe }; Start-Sleep 10; "and stays: $([U]::Tray() -ne [IntPtr]::Zero)"
# On Windows 11 it once did not survive what Wapples told it while it was starting
$old = (Get-Process explorer -ErrorAction SilentlyContinue | ForEach-Object { ((Get-Date) - $_.StartTime).TotalSeconds } | Measure-Object -Maximum).Maximum
Check "a new Explorer gets along with Wapples" ($old -gt 8); "it has been running for $([int]$old) s"
# Windows has moved everything out from under the edges, which were free for a moment
$d = Window-Mid "Dock"; $dx = [int](($d[0] + $d[2]) / 2); $dy = $d[1] + 92; $x = Slot "Finder"; $c = $null
function Views { "$(Get-Content $Log | Select-Object -Skip $n0 | Select-String "views from the compositor:", "with views again" | Select-Object -Last 1)" }
Check "once Explorer is there, so are the views" (Until { (Views) -match "views again" } 60); Views
[U]::MoveWindow($tf.Handle, 300, 100, 400, 300, $true) | Out-Null; $null = Until { Wait-Form 4; -not (Is-Blue (Pixel $dx $dy)) } 6; "with nothing under the dock: $(Pixel $dx $dy)"; Shot "17b-nothing-under"
Check "the dock goes on showing what is under it" (Dock-Shows "with Explorer")
Check "and a recorder sees the dock again" (Until { $seen = Record "17-recording-back"; $script:c = $seen.GetPixel($x, $H - 40); $seen.Dispose(); $c.B -gt 150 -and $c.G -gt 90 } 20); "recorded over the Finder's icon: $($c.R),$($c.G),$($c.B)"; Shot "18-screen-back"
$tf.Close(); & $Exe --quit | Out-Null; $null = Until { $p.HasExited } 10; Check "exits when asked once more" $p.HasExited; Remove-Item $on -ErrorAction SilentlyContinue
Get-WinEvent -FilterHashtable @{ LogName = "Application"; Level = 2; StartTime = (Get-Date).AddMinutes(-4) } -ErrorAction SilentlyContinue | Where-Object { $_.Message -match "explorer|wapples" } | Select-Object -First 6 | ForEach-Object { "$($_.TimeCreated.ToString('HH:mm:ss')) $(($_.Message -replace '\s+', ' ').Substring(0, [Math]::Min(330, ($_.Message -replace '\s+', ' ').Length)))" }
}
Get-Content $Log | Select-String "live glass:", "view from the compositor", "no more views", "cannot be watched" | Select-Object -Last 12 | ForEach-Object { "$_" }
Finish
exit $script:fail
