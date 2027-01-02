# The Finder: that it opens from everywhere it should, does to files what File Explorer would, and that
# nothing that happens to it touches the dock.
param([string]$Exe, [string]$Out = "shots")
. "$PSScriptRoot/lib.ps1"
$env:WAPPLES_MOTION = "1"
$docs = "$([Environment]::GetFolderPath('MyDocuments'))\Tests"; Remove-Item $docs -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$docs/Inside", "$docs/Photos", "$docs/Work in progress" | Out-Null
foreach ($n in "apple", "banana", "cherry") { $n * 400 | Set-Content "$docs/$n.txt" }
"{}" | Set-Content "$docs/notes.json"; "a,b" | Set-Content "$docs/Budget 2026.csv"; Compress-Archive "$docs/apple.txt" "$docs/bundle.zip"
foreach ($i in 1, 2) {
  $pic = New-Object System.Drawing.Bitmap 900, 600; $g = [System.Drawing.Graphics]::FromImage($pic); $g.Clear([System.Drawing.Color]::FromArgb(40 * $i, 90 + 50 * $i, 200))
  $g.FillEllipse([System.Drawing.Brushes]::Gold, 160 * $i, 60, 180, 180); $g.FillRectangle([System.Drawing.Brushes]::SeaGreen, 0, 420, 900, 180); $g.Dispose(); $pic.Save("$docs/View $i.png"); $pic.Dispose()
}
function Window { [U]::Find("WapplesFinder") }
# It may have left and come back since it was last looked at
function Its-Process { $q = 0; [U]::GetWindowThreadProcessId((Window), [ref]$q) | Out-Null; if ($q) { Get-Process -Id $q } }
# The first one started is the Finder, and stays. Later ones only pass the word on
function Open-Here($path, $title = (Split-Path $path -Leaf)) { Start-Process $Exe -ArgumentList "--files", "`"$path`"" | Out-Null; Until { [U]::Text((Window)) -eq $title } 12 | Out-Null; Start-Sleep 1; Window }
function Spot($n) { Place "finder at" $n }

$p = Start-Process $Exe -PassThru; Start-Sleep 9; Key 0x1B; Start-Sleep 1
Check "still running" (-not $p.HasExited)

# ---- Ways in
Click (Slot "Finder") 1038; Check "the dock opens the Finder" (Until { (Window) -ne [IntPtr]::Zero } 12); Start-Sleep 2; Shot "01-from-dock"
$f = Window; "window $([U]::Frame($f)) '$([U]::Text($f))' by $([U]::Owner($f))"
$fp = Its-Process; "its process: $($fp.Id), ours: $($p.Id)"
Check "in a process of its own" ($null -ne $fp)
Check "and in front" ([U]::GetForegroundWindow() -eq $f)
Check "the menu bar shows its menus" ((Cell "File") -gt 0 -and (Cell "Go") -gt 0 -and (Cell "View") -gt 0)
Close-It $f; Check "it closes" ((Window) -eq [IntPtr]::Zero)
$t0 = Get-Date; Chord 0x5B, 0x45; Check "Win+E opens it" (Until { (Window) -ne [IntPtr]::Zero } 12); "after $([int]((Get-Date) - $t0).TotalMilliseconds) ms; File Explorer windows: $([U]::Find('CabinetWClass'))"
if ((Window) -ne [IntPtr]::Zero) { Close-It (Window) }

# ---- Places that are not folders
# It says that it is loading for as long as Windows takes to list them
function Listed($title, $like) { $t = [Diagnostics.Stopwatch]::StartNew(); $ok = Until { "$(Last-Log "finder at $title")" -match $like } 20; Write-Host "listed after another $($t.ElapsedMilliseconds) ms"; Start-Sleep -Milliseconds 500; $ok }
$f = Open-Here "shell:AppsFolder" "Applications"; $ok = Listed "Applications" "=.*;.*;.*;"; Shot "01a-applications"; "$(Last-Log 'finder at')"; Check "Applications lists what is installed" $ok; Close-It $f
$f = Open-Here "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}" "This PC"; $ok = Listed "This PC" "\(C:\)"; Shot "01b-this-pc"; Check "This PC lists the drives" $ok; Close-It $f

# ---- Looking
$f = Open-Here $docs; "window $([U]::Frame($f)) '$([U]::Text($f))'"; Shot "02-icons"; "$(Last-Log 'finder at')"
Check "the folder asked for" ([U]::Text($f) -eq "Tests")
$txt = if ("$(Last-Log 'finder at')" -match "apple\.txt=") { ".txt" } else { "" }
Chord 0x11, 0x32; Start-Sleep 1; Shot "03-list"; Chord 0x11, 0x33; Start-Sleep 1; $x = Spot "Photos"; Click $x[0] $x[1]; Start-Sleep 1; Shot "04-columns"
$x = Spot "View 1$(if ($txt) { '.png' })"; Click $x[0] $x[1]; Start-Sleep 1.5; Shot "05-column-details"; Chord 0x11, 0x34; Start-Sleep 1.5; Shot "06-gallery"; Chord 0x11, 0x31; Start-Sleep 1

# ---- A second request goes to the same window, and at once
$t0 = Get-Date; Start-Process $Exe -ArgumentList "--select", "`"$docs\cherry.txt`""; $ok = Until { "$(Last-Log 'finder picked')" -match "cherry" } 6; $ms = [int]((Get-Date) - $t0).TotalMilliseconds
Check "a file shown in its folder is picked" $ok; "it took $ms ms"; Check "without delay" ($ms -lt 2500)
Check "in the window that is open already" ([U]::Text([U]::FindWindowEx([IntPtr]::Zero, $f, "WapplesFinder", [NullString]::Value)) -eq "")

# ---- Changing things
$x = Spot "apple$txt"; Click $x[0] $x[1]; Start-Sleep -Milliseconds 300; Key 0x71; Start-Sleep -Milliseconds 500; Shot "07-rename"; Write-Keys "apricot{ENTER}"
Check "F2 renames" (Until { (Test-Path "$docs/apricot.txt") -and -not (Test-Path "$docs/apple.txt") }); Start-Sleep 1
Chord 0x11, 0x10, 0x4E; Check "a new folder" (Until { Test-Path "$docs/untitled folder" }); Start-Sleep 1; Write-Keys "Fresh{ENTER}"; Check "named as it is made" (Until { Test-Path "$docs/Fresh" }); Start-Sleep 1
$x = Spot "banana$txt"; $y = Spot "Inside"; Drag $x[0] $x[1] $y[0] $y[1] 30
Check "a file dragged onto a folder goes into it" (Until { (Test-Path "$docs/Inside/banana.txt") -and -not (Test-Path "$docs/banana.txt") }); Start-Sleep 1
$x = Spot "cherry$txt"; Drag $x[0] $x[1] ($x[0] + 30) ($x[1] + 46) 12; Start-Sleep 1; Shot "08-dropped-here"
Check "dropped where it came from, nothing happens" ((Test-Path "$docs/cherry.txt") -and @(Get-ChildItem $docs -Filter "cherry*").Count -eq 1 -and [U]::GetForegroundWindow() -eq $f)
$x = Spot "cherry$txt"; Click $x[0] $x[1]; Start-Sleep -Milliseconds 300; Chord 0x11, 0x43; Start-Sleep 1.5; $y = Spot "Inside"; Double $y[0] $y[1]; Start-Sleep 1.5
Check "a folder opens in place" ([U]::Text($f) -eq "Inside"); Chord 0x11, 0x56
Check "copy and paste" (Until { (Test-Path "$docs/Inside/cherry.txt") -and (Test-Path "$docs/cherry.txt") } 10); Shot "09-pasted"
Until { [U]::GetForegroundWindow() -eq $f } 8 | Out-Null; Start-Sleep -Milliseconds 300; Chord 0x12, 0x25; Start-Sleep 1.5; Check "Alt+Left goes back" ([U]::Text($f) -eq "Tests")
$x = Spot "cherry$txt"; Click $x[0] $x[1]; Start-Sleep -Milliseconds 300; Key 0x2E; Check "Delete moves to the Trash" (Until { -not (Test-Path "$docs/cherry.txt") }); Start-Sleep 1
Chord 0x11, 0x5A; Check "Ctrl+Z brings it back" (Until { Test-Path "$docs/cherry.txt" } 12); Start-Sleep 1
$x = Spot "apricot$txt"; Click $x[0] $x[1]; Start-Sleep -Milliseconds 300; Chord 0x11, 0x44; Check "duplicate" (Until { Test-Path "$docs/apricot copy.txt" }); Start-Sleep 1

# ---- Menus
$x = Spot "Inside"; Click $x[0] $x[1] -Right; Start-Sleep 1; Shot "10-menu"; Check "a glass menu" ([U]::Shown("Menu"))
Key 0x26; Start-Sleep -Milliseconds 200; Key 0x0D; $ok = Until { [U]::Find("#32768") -ne [IntPtr]::Zero } 10; Start-Sleep -Milliseconds 500; Shot "11-full-menu"
Check "and the full one behind More Options" $ok; Key 0x1B; Start-Sleep -Milliseconds 400; Key 0x1B; Start-Sleep -Milliseconds 400
[U]::SetForegroundWindow($f) | Out-Null; Start-Sleep 1; Click (Cell "Go") 14; Start-Sleep 1; Shot "12-bar-menu"; Check "its menus open in the bar" ([U]::Shown("Menu")); Key 0x1B; Start-Sleep -Milliseconds 400

# ---- Searching
[U]::SetForegroundWindow($f) | Out-Null; Chord 0x11, 0x46; Start-Sleep -Milliseconds 400; Write-Keys "banana"; Start-Sleep 2; Shot "13-search"
Check "search looks in folders below" ("$(Last-Log 'finder at')" -match "banana"); Key 0x1B; Start-Sleep 1

# ---- As a window
# Maximized windows leave room for a bar, which has its buttons then. That goes on with its glass, from left to right
$w0 = [U]::Frame($f); $y = 44; Chord 0x5B, 0x26; Start-Sleep 1.5; Shot "14-zoomed"; $s = [U]::At(300, 44); "zoomed: $([U]::Inside($f)) work area $([U]::Work()), above it '$([U]::Text($s))' $([U]::Bounds('', $s))"
function Fills { $s = [U]::At(300, 44); [U]::Inside($f) -match "^0,$Top,$W,($($H - 81)|$($H - 82))$" -and [U]::Text($s) -eq "Title Bar Buttons" -and [U]::Bounds("", $s) -eq "0,$Bar,$W,$Top" }
$off = foreach ($x in 120, 190, 600, 1200, 1850) { $a = [int[]](Pixel $x ($Top - 3)).Split(","); $b = [int[]](Pixel $x ($Top + 3)).Split(","); (0..2 | ForEach-Object { [math]::Abs($a[$_] - $b[$_]) } | Measure-Object -Maximum).Maximum }; "from the bar to the window, colours change by $($off -join ', ')"
Check "its bar looks like a part of it" (($off | Measure-Object -Maximum).Maximum -le 14)
Check "Win+Up fills the screen" ([U]::IsZoomed($f)); Check "up to the menu bar, with its buttons at the left" (Fills); $c = (Pixel 21 $y).Split(","); "the red one: $c"; Check "and lit, since it is the window in use" ([int]$c[0] -gt 200 -and [int]$c[1] -lt 140 -and [int]$c[2] -lt 140)
Click 42 $y; Move-To 960 900; Start-Sleep 1.5; $ok = [U]::IsIconic($f); [U]::ShowWindow($f, 9) | Out-Null; [U]::SetForegroundWindow($f) | Out-Null; Start-Sleep 1.5; "minimized $ok, and back: $([U]::Inside($f))"; Check "minimized and back, it still does" ($ok -and [U]::IsZoomed($f) -and (Fills))
Chord 0x5B, 0x28; Start-Sleep 1.5; Check "Win+Down puts it back" ([U]::Frame($f) -eq $w0 -and [U]::Bounds("", [U]::At(300, 44)) -ne "0,$Bar,$W,$Top")
Chord 0x5B, 0x26; Start-Sleep 1.5; Click 63 $y; Move-To 960 900; Start-Sleep 1.5; Shot "14b-restored"; Check "and so does the green button up there" (-not [U]::IsZoomed($f) -and [U]::Frame($f) -eq $w0)
Chord 0x5B, 0x25; Start-Sleep 1.5; Key 0x1B; Start-Sleep 1; Shot "15-snapped"; "snapped: $([U]::Frame($f)) arranged $([U]::IsWindowArranged($f))"
Check "Win+Left snaps" ([U]::IsWindowArranged($f)); Check "all the way up to the menu bar, with its buttons inside" ([U]::Frame($f) -eq "0,$Bar,$($W / 2),$($H - 81)" -and [U]::At(21, ($Bar + 25)) -eq $f)
$f0 = Rect $f; $was = [int[]]$w0.Split(","); Drag ($f0[0] + 420) ($f0[1] + 12) 900 420 30; Start-Sleep 1; $f1 = Rect $f; "pulled away: $($f1 -join ',')"; Check "and pulled away from there, it has its own size again" ($f1[2] - $f1[0] -eq $was[2] - $was[0] -and $f1[3] - $f1[1] -eq $was[3] - $was[1])
[U]::SetForegroundWindow($f) | Out-Null; Start-Sleep 1; Click (Cell "Window") 14; Start-Sleep 1; Key 0x4C; Start-Sleep -Milliseconds 300; Key 0x0D; Start-Sleep 1.5; Shot "15b-left-half"; "after Left Half: $([U]::Inside($f))"; Check "Window > Left Half, found by its first letter, leaves no gap either" ([U]::Inside($f) -eq "0,$Bar,$($W / 2),$($H - 81)")
[U]::MoveWindow($f, $was[0], $was[1], $was[2] - $was[0], $was[3] - $was[1], $true) | Out-Null; [U]::SetForegroundWindow($f) | Out-Null; Start-Sleep 1
Set-Theme 0; Start-Sleep 3; Shot "16-dark"; Set-Theme 1; Start-Sleep 2

# ---- A large folder that never stops changing, as when an archive is being unpacked into it. The
# slash the other way round is how some programs would ask for it
$big = "$docs/Big"; New-Item -ItemType Directory -Force $big | Out-Null; foreach ($i in 1..3000) { [IO.File]::WriteAllText("$big/file $i.txt", "") }
$f = Open-Here $big; Check "a path with other slashes works" ([U]::Text($f) -eq "Big"); Start-Sleep 1; $q = Its-Process; $c0 = Spent $q; $seen = $false
foreach ($i in 1..100) { [IO.File]::WriteAllText("$big/a new one $i.txt", "$i"); if ($i -eq 75) { $seen = "$(Last-Log 'finder at Big')" -match "a new one"; Shot "18-busy" }; Start-Sleep -Milliseconds 75 }
$t = Since $q $c0; [IO.File]::WriteAllText("$big/a last one.txt", ""); "3000 files and counting: $t ms CPU in 8 s"
Check "a busy folder shows what is new meanwhile" $seen; Check "without taking up half a core" ($t -lt 4000)
Check "and the last of it in the end" (Until { "$(Last-Log 'finder at Big')" -match "a last one" } 8)
$f = Open-Here $docs; Remove-Item -Recurse -Force $big; Start-Sleep 4

# ---- Apart from the rest
Move-To 960 20; Start-Sleep 5; $q = Its-Process
$c0 = Spent $q; Start-Sleep 10; $t = Since $q $c0
"idle with a window open: $t ms CPU in 10 s; $(Memory $q)"; Check "idle CPU under 0.5% of a core" ($t -lt 50)
Stop-Process $q -Force; Start-Sleep 2; Check "if it crashes, the dock does not notice" (-not $p.HasExited -and [U]::Shown("Dock"))
$f = Open-Here $docs; Check "and it opens again" ($f -ne [IntPtr]::Zero)
# The shell may hold on to a process that has taken something back
$x = Spot "cherry$txt"; Click $x[0] $x[1]; Start-Sleep -Milliseconds 300; Key 0x71; Start-Sleep -Milliseconds 500; Write-Keys "plum{ENTER}"; Until { Test-Path "$docs/plum.txt" } | Out-Null; Start-Sleep 1
Chord 0x11, 0x5A; Check "a name is taken back" (Until { Test-Path "$docs/cherry.txt" } 12); Start-Sleep 1
& $Exe --quit; Check "quitting closes it as well" (Until { (Window) -eq [IntPtr]::Zero -and -not (Get-Process wapples -ErrorAction SilentlyContinue) } 15); Get-CimInstance Win32_Process -Filter "Name='wapples.exe'" | ForEach-Object { "left: $($_.CommandLine)" }
Chord 0x5B, 0x45; Start-Sleep 4; Shot "17-explorer-again"; Check "and Win+E is File Explorer's again" ([U]::Find("CabinetWClass") -ne [IntPtr]::Zero)
Finish
if ($script:fail) { exit 1 }
