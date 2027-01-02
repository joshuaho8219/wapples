# Runs Wapples on a real Windows desktop: drives it, takes screenshots, measures idle cost,
# and checks that the taskbar comes back after a clean quit and after a forced kill.
param([string]$Exe, [string]$Out = "shots")
. "$PSScriptRoot/lib.ps1"

$work0 = [U]::Work()
"taskbar visible before: $([U]::Taskbar())  work area: $work0"
$tb0 = [U]::Taskbar()
$apps = @()
foreach ($a in "regedit.exe", "charmap.exe", "notepad.exe", "taskmgr.exe") { try { $apps += Start-Process $a -PassThru } catch { "start ${a}: $_" } }
Start-Sleep 3
foreach ($i in 0..($apps.Count - 1)) {
  $p = $apps[$i]; $p.Refresh()
  if ($p.MainWindowHandle -ne 0) { [U]::MoveWindow($p.MainWindowHandle, 160 + 260 * $i, 120 + 90 * $i, 900, 560, $true) | Out-Null }
}
Shot "00-before"

# The first-run welcome is covered by its own screenshot; the rest of the tour starts from a set-up desktop.
# Animation is off by default without a graphics card, but it is part of what this tests.
$env:WAPPLES_MOTION = "1"
$p = Start-Process $Exe -PassThru
Start-Sleep 7
Check "still running after start" (-not $p.HasExited)
Shot "01-desktop"
Key 0x1B; Start-Sleep -Milliseconds 600
Check "taskbar hidden" (-not [U]::Taskbar())
"work area now: $([U]::Work())"
Check "both edges reserved" ([U]::Work() -eq "0,$Top,$W,$($H - 81)")
$form = New-Object System.Windows.Forms.Form; $fh = $form.Handle
$strip = [U]::LeftBar($fh, 120, $H); Start-Sleep 1; [System.Windows.Forms.Application]::DoEvents()
"another program's bar: got $strip, work area $([U]::Work()), taskbar reported at $([U]::TaskbarPos())"
Check "another program can reserve an edge" ([U]::Work() -eq "120,$Top,$W,$($H - 81)")
Check "its answer comes back" ($strip.StartsWith("0,") -and $strip -like "*,120,*")
Check "programs are pointed at the menu bar" ([U]::TaskbarPos() -eq "1:0,0,$W,30")
[U]::Remove($fh); Start-Sleep 1
Check "and give it back" ([U]::Work() -eq "0,$Top,$W,$($H - 81)")

# Idle cost
Move-To ([int]($W / 2)) ([int]($H / 2)); Start-Sleep 3
$b0 = By-Thread $p; $c0 = Spent $p; Start-Sleep 10; $t = Since $p $c0; "$([math]::Round([U]::Rate() / 1000)) cycles in a microsecond; by thread: $(Who-Since $p $b0)"
"idle: $t ms CPU in 10 s; private $([math]::Round($p.PrivateMemorySize64 / 1MB, 1)) MB; working set $([math]::Round($p.WorkingSet64 / 1MB, 1)) MB; threads $($p.Threads.Count); handles $($p.HandleCount)"
Check "idle CPU under 0.5% of a core" ($t -lt 50)
# Task Manager sends a new tray icon every second, which must not disturb anything else up there
$x = Cell "File"; $p0 = Pixel $x 6; Move-To $x 14; Start-Sleep -Milliseconds 500; $p1 = Pixel $x 6; Start-Sleep 3; $p2 = Pixel $x 6; "a menu title: $p0, under the pointer: $p1, 3 s later: $p2"
Check "a menu title stays lit while icons change" ($p1 -ne $p0 -and $p2 -eq $p1); Move-To ([int]($W / 2)) ([int]($H / 2)); Start-Sleep -Milliseconds 500
# A title that never stops changing, like that of a terminal at work
$tf = New-Object System.Windows.Forms.Form; $tf.Text = "Working"; $tf.StartPosition = "Manual"; $tf.SetBounds(1100, 150, 500, 200); $tf.Show()
function Wait-Busy($n, $ms) { foreach ($i in 1..$n) { if ($ms -gt 60) { $tf.Text = "Working $i" }; [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds $ms } }
Wait-Busy 60 50; $b0 = By-Thread $p; $c0 = Spent $p; Wait-Busy 100 95; $t = Since $p $c0; Shot "01b-busy-title"
"a title changing ten times a second: $t ms CPU in 10 s; by thread: $(Who-Since $p $b0)"; Check "a busy title costs under 3% of a core" ($t -lt 300); $tf.Close(); Wait-Busy 10 50

# ---- Does it behave? Outcomes, not pixels.
$np = $apps[2]; $nh = Window-Of $np; [U]::SetForegroundWindow($nh) | Out-Null; Start-Sleep 1
Click (Slot "Notepad") ($H - 40); Start-Sleep 1
Check "dock: clicking the active app minimises it" ([U]::IsIconic($nh))
Move-To 960 500; Start-Sleep 1; Click (Slot "Notepad") ($H - 40); Start-Sleep 1
Check "dock: clicking again brings it back" ((-not [U]::IsIconic($nh)) -and [U]::GetForegroundWindow() -eq $nh)
Move-To 960 500; Start-Sleep 1

Click-Dot $nh 1; Start-Sleep 1
Check "frames: the yellow button minimises" ([U]::IsIconic($nh))
[U]::ShowWindow($nh, 9) | Out-Null; [U]::SetForegroundWindow($nh) | Out-Null; Start-Sleep 1

# Window menu > Left Half, by keyboard: open the menu with the mouse, then walk down to it
Click (Cell "Window") 14; Start-Sleep 1; foreach ($i in 1..5) { Key 0x28; Start-Sleep -Milliseconds 60 }; Key 0x0D; Start-Sleep 1
"after Left Half: $([U]::Frame($nh))"
Check "menu bar: Window > Left Half" ([U]::Frame($nh) -eq "0,$Top,$($W / 2),$($H - 81)"); Start-Sleep 1; "its title bar: $([U]::Bounds('', [U]::Strip($nh)))"; Check "up to the menu bar" ([U]::Bounds("", [U]::Strip($nh)).StartsWith("0,$Bar,$($W / 2),"))
[U]::MoveWindow($nh, 680, 300, 900, 560, $true) | Out-Null

# A command from the app's own menu, run through ours: Character Map has none, Registry Editor has File > Exit
$rg = Start-Process regedit.exe "/m" -PassThru; Start-Sleep 2; [U]::SetForegroundWindow((Window-Of $rg)) | Out-Null; Start-Sleep 1
Click (Cell "File") 14; Start-Sleep 1; Shot "02a-native-menu"; Key 0x26; Start-Sleep -Milliseconds 100; Key 0x0D; Start-Sleep 2
$rg.Refresh(); Check "menu bar: the app's own File > Exit works" $rg.HasExited

# Search launches what it finds
Get-Process winver -ErrorAction SilentlyContinue | Stop-Process -Force
Get-Process charmap -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
& $Exe --search | Out-Null; Start-Sleep 1; [System.Windows.Forms.SendKeys]::SendWait("character map"); Start-Sleep 1; Key 0x0D; Start-Sleep 3
Check "search: Enter launches an app" ($null -ne (Get-Process charmap -ErrorAction SilentlyContinue))

Test-Tray

# Dock hover and its menu
$cx = [int]($W / 2)
foreach ($x in ($cx - 90), ($cx - 60), ($cx - 40), ($cx - 28)) { Move-To $x ($H - 40); Start-Sleep -Milliseconds 60 }
Start-Sleep 1; Shot "02-dock-hover"
Click ($cx - 28) ($H - 40) -Right; Start-Sleep 1; Shot "03-dock-menu"; Key 0x1B; Start-Sleep -Milliseconds 400

# The active app's own menus in the menu bar
$r = $apps[0]; $r.Refresh(); [U]::SetForegroundWindow($r.MainWindowHandle) | Out-Null; Start-Sleep 1
Click 150 14; Start-Sleep 1; Shot "04-app-menu"; Key 0x1B; Start-Sleep -Milliseconds 300
Click 24 14; Start-Sleep 1; Shot "05-system-menu"; Key 0x1B; Start-Sleep -Milliseconds 300

& $Exe --control | Out-Null; Start-Sleep 1.6; Shot "06-control"; Key 0x1B; Start-Sleep -Milliseconds 500
& $Exe --search | Out-Null; Start-Sleep 1; Shot "07-search-empty"
[System.Windows.Forms.SendKeys]::SendWait("reg"); Start-Sleep 1.5; Shot "08-search-results"
Key 0x1B; Start-Sleep -Milliseconds 200; Key 0x1B; Start-Sleep -Milliseconds 500
& $Exe --library | Out-Null; Start-Sleep 3; Shot "09-library"; Key 0x1B; Start-Sleep -Milliseconds 500
& $Exe --overview | Out-Null; Start-Sleep 1.6; Shot "10-overview"; Key 0x1B; Start-Sleep -Milliseconds 700
[U]::MoveWindow($nh, 60, 560, 440, 300, $true) | Out-Null; [U]::SetForegroundWindow($nh) | Out-Null; Start-Sleep 1; $d = Dot $nh 0
& $Exe --search | Out-Null; Start-Sleep 1; $c0 = Pixel $d[0] $d[1]; Key 0x1B; Start-Sleep -Milliseconds 500
& $Exe --settings | Out-Null; Start-Sleep 3; $c1 = Pixel $d[0] $d[1]; Shot "11-settings"; "Notepad's red button with Search open: $c0, with Settings open: $c1"
$a, $b = foreach ($c in $c0, $c1) { $v = $c.Split(","); [int]$v[0] - [int]$v[2] }; Check "one window looks active at a time" ($a -gt 80 -and [math]::Abs($b) -lt 30)
Close-Settings; [U]::MoveWindow($nh, 680, 300, 900, 560, $true) | Out-Null; Start-Sleep -Milliseconds 500

# Hover a running app for live previews
Move-To $cx ($H - 40); Start-Sleep -Milliseconds 200
foreach ($dx in 90, 110, 124, 130) { Move-To ($cx + $dx) ($H - 40); Start-Sleep -Milliseconds 70 }
Start-Sleep 1.6; Shot "12-previews"; Move-To ([int]($W / 2)) 400; Start-Sleep 1

# Peek at a file selected in File Explorer
$t = "$env:USERPROFILE\Documents\peek-test"; New-Item -ItemType Directory -Force $t | Out-Null
"Second file" | Set-Content "$t/second.txt"
"Peek test`r`n`r`nThis file is selected in File Explorer, and Space shows what is inside." | Set-Content "$t/notes.txt"
Start-Process explorer.exe "/select,`"$t\notes.txt`""; $sh = New-Object -ComObject Shell.Application
function Selected { foreach ($x in $sh.Windows()) { try { $x.Document.SelectedItems() | ForEach-Object { $_.Name } } catch { } } }
$null = Until { "$(Selected)" -match "notes" } 25; Start-Sleep 2; "selected in File Explorer: $(Selected)"
Key 0x20; Start-Sleep 1.5; Shot "13-peek"; Key 0x28; Start-Sleep 1.2; Shot "13b-peek-next"
function Peeked { (Get-Content $Log | Select-String " peek: " | ForEach-Object { ("$_" -split "peek: ")[1] }) -join "," }
Check "peek: shows the file, then follows the arrow keys" ((Peeked) -eq "notes.txt,second.txt"); "peeked at: $(Peeked)"
Key 0x1B; Start-Sleep -Milliseconds 500
$p.Refresh(); Check "still running after a tour" (-not $p.HasExited)
if (-not $p.HasExited) { "after tour: $(Memory $p)" }

Start-Sleep 2; Shot "14-explorer"

# A maximised window belongs between the bar and the dock
$n = $apps[2]; $n.Refresh(); [U]::SetForegroundWindow($n.MainWindowHandle) | Out-Null; [U]::ShowWindow($n.MainWindowHandle, 3) | Out-Null; Start-Sleep 2
"maximised: $([U]::Frame($n.MainWindowHandle))"
Check "maximised windows leave room" ([U]::Frame($n.MainWindowHandle) -eq "0,$Top,$W,$($H - 81)")
Shot "15-maximised"; [U]::ShowWindow($n.MainWindowHandle, 9) | Out-Null

# A window under the dock, which switches the glass to live screen content where that is supported
[U]::MoveWindow($n.MainWindowHandle, 620, 560, 760, 480, $true) | Out-Null; Start-Sleep 2; Shot "15b-under-dock"
# Notepad is pale and the wallpaper is deep blue, so the upper part of the glass says which one it shows
function Glass { $d = [int[]]([U]::Bounds("Dock").Split(",")); Pixel ([int](($d[0] + $d[2]) / 2)) ($d[1] + 90) }
$g1 = Glass; "live glass over a pale window: $g1"
Check "live glass shows the window beneath" ([int]$g1.Split(",")[0] -gt 215)
[U]::MoveWindow($n.MainWindowHandle, 620, 420, 760, 480, $true) | Out-Null; Start-Sleep -Milliseconds 450
[U]::MoveWindow($n.MainWindowHandle, 620, 620, 760, 380, $true) | Out-Null; Start-Sleep 1
$b0 = By-Thread $p; $c0 = Spent $p; Start-Sleep 5; $t = Since $p $c0; "live but still: $t ms CPU in 5 s; by thread: $(Who-Since $p $b0)"
Check "live glass rests when nothing moves" ($t -lt 250)
[U]::MoveWindow($n.MainWindowHandle, 680, 300, 760, 480, $true) | Out-Null; Start-Sleep 2; Shot "15d-dock-back"

# Dark mode, switched the way Windows Settings does it
Set-Theme 0; Start-Sleep 2; & $Exe --control | Out-Null; Start-Sleep 1.5; Shot "16-dark"; Key 0x1B; Start-Sleep -Milliseconds 500
$p.Refresh(); if (-not $p.HasExited) { "at the end: $(Memory $p)" }

# Clean quit
& $Exe --quit | Out-Null; Start-Sleep 3
Check "exits when asked" $p.HasExited
Check "taskbar back after quit" ([U]::Taskbar() -eq $tb0)
"work area after quit: $([U]::Work())"
Check "work area back after quit" ([U]::Work() -eq $work0)
Shot "17-after-quit"

# Second run: light mode, a built-in wallpaper, and a tidy desktop
Set-Theme 1; $apps | ForEach-Object { try { $_ | Stop-Process -Force } catch {} }
foreach ($pr in Get-Process | Where-Object { $_.MainWindowHandle -ne 0 -and $_.ProcessName -notin "explorer", "notepad", "wapples" }) { [U]::ShowWindow($pr.MainWindowHandle, 6) | Out-Null }
$sf = "$env:APPDATA/Wapples/settings.json"; $j = Get-Content $sf -Raw | ConvertFrom-Json
$j.wallpaper.theme = "orchard"
$j.dock.pins = @($j.dock.pins) + @(foreach ($a in "TextEdit/textedit", "Preview/preview", "QuickTime Player/player", "Photo Booth/camera", "Voice Memos/recorder", "Clock/clock", "Calculator/calculator", "System Settings/settings") { $q = $a.Split("/"); @{ name = $q[0]; path = $Exe; args = "--app $($q[1])"; aumid = "" } })
$j | ConvertTo-Json -Depth 8 | Set-Content $sf -Encoding utf8

# Something worth looking at, for the picture in the README
$x = [U]::Find("CabinetWClass"); if ($x -ne [IntPtr]::Zero) { Close-It $x }
$trip = "$([Environment]::GetFolderPath('MyPictures'))\Lake Garda"; New-Item -ItemType Directory -Force "$trip/Hiking", "$trip/Old town", "$([Environment]::GetFolderPath('Desktop'))/Holiday plans" | Out-Null
function Scene($file, $sky, $low, $sun, $land, $peak) {
  $bmp = New-Object System.Drawing.Bitmap 960, 640; $g = [System.Drawing.Graphics]::FromImage($bmp); $g.SmoothingMode = "AntiAlias"; $c = { param($v) [System.Drawing.ColorTranslator]::FromHtml($v) }
  $all = New-Object System.Drawing.Rectangle 0, 0, 960, 640
  $g.FillRectangle((New-Object System.Drawing.Drawing2D.LinearGradientBrush $all, (& $c $sky), (& $c $low), 90.0), $all)
  $g.FillEllipse((New-Object System.Drawing.SolidBrush (& $c "#FFF4D6")), $sun, 120, 90, 90)
  foreach ($i in 0..2) { $y = 300 + 80 * $i; $b = New-Object System.Drawing.SolidBrush ([System.Windows.Forms.ControlPaint]::Dark((& $c $land), 0.16 * $i))
    $g.FillPolygon($b, [System.Drawing.Point[]]@((New-Object System.Drawing.Point 0, ($y + 40)), (New-Object System.Drawing.Point ($peak - 120 * $i), ($y - 110)), (New-Object System.Drawing.Point 620, ($y + 30)), (New-Object System.Drawing.Point 800, ($y - 50)), (New-Object System.Drawing.Point 960, $y), (New-Object System.Drawing.Point 960, 640), (New-Object System.Drawing.Point 0, 640))) }
  $g.Dispose(); $bmp.Save("$trip/$file.jpg", [System.Drawing.Imaging.ImageFormat]::Jpeg); $bmp.Dispose()
}
Scene "Morning mist" "#F7C59F" "#EFEFD0" 640 "#4C7C8A" 300; Scene "Limone at noon" "#4EA5D9" "#D6F0FF" 180 "#3F8F5F" 420; Scene "Sunset" "#3B2C85" "#F98E6F" 560 "#5B3A6E" 260
Scene "Above the clouds" "#1B3A6B" "#9CC9F0" 700 "#5D7FA8" 480; Scene "Lemon garden" "#8FD3F4" "#F9F7D9" 300 "#8DB04A" 340
"Day 1,Riva" | Set-Content "$trip/Budget.csv"; "Boots, map, sun cream" | Set-Content "$trip/Packing list.txt"; Compress-Archive "$trip/Budget.csv" "$trip/Tickets.zip" -Force

# Forced kill: only the guardian can put things right
$p = Start-Process $Exe -PassThru; Start-Sleep 7
"Lake Garda`r`n`r`nFriday: train to Riva, dinner by the harbour`r`nSaturday: the path to Limone, back by boat`r`nSunday: lemon garden, old town, home" | Set-Content "$trip/Plan.txt"
Start-Process $Exe -ArgumentList "--files", "`"$trip`""; Until { [U]::Find("WapplesFinder") -ne [IntPtr]::Zero } 12 | Out-Null; Start-Sleep 2
$x = [U]::Find("WapplesFinder"); [U]::MoveWindow($x, 250, 76, 1010, 600, $true) | Out-Null
foreach ($a in @("preview", 70, 430, 860, 630, "$trip\Limone at noon.jpg"), @("settings", 810, 210, 890, 690, "appearance")) {
  Start-Process $Exe -ArgumentList "--app", $a[0], "`"$($a[5])`""; $c = "WapplesApp.$($a[0])"; Until { [U]::Find($c) -ne [IntPtr]::Zero } 12 | Out-Null; Start-Sleep 1.5
  [U]::MoveWindow([U]::Find($c), $a[1], $a[2], $a[3], $a[4], $true) | Out-Null; Start-Sleep 0.5
}
Check "apps of ours in the dock" ((Slot "System Settings") -gt 0 -and (Slot "Voice Memos") -gt 0)
Start-Sleep 2; foreach ($dx in 150, 90, 40, 6) { Move-To ($cx - $dx) ($H - 40); Start-Sleep -Milliseconds 70 }
Start-Sleep -Milliseconds 330; Shot "18-wallpaper"; Move-To 900 300; Start-Sleep 1
Check "taskbar hidden again" (-not [U]::Taskbar())
Stop-Process -Id $p.Id -Force; Start-Sleep 3
Check "taskbar back after a crash" ([U]::Taskbar() -eq $tb0)
"work area after a crash: $([U]::Work())"
Check "work area back after a crash" ([U]::Work() -eq $work0)
Shot "19-after-kill"

Get-Process wapples -ErrorAction SilentlyContinue | Stop-Process -Force
Finish
exit $script:fail
