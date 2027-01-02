# Our own versions of the apps that come with Windows: that each does its work, that they open where the
# originals would, and that what System Settings says and changes is really so.
param([string]$Exe, [string]$Out = "shots")
. "$PSScriptRoot/lib.ps1"
$env:WAPPLES_MOTION = "1"
$docs = "$([Environment]::GetFolderPath('MyDocuments'))\Tests"; Remove-Item $docs -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $docs | Out-Null
$desk = [Environment]::GetFolderPath("Desktop")
function App($id) { [U]::Find("WapplesApp.$id") }
function Ask-For($id, $what = "") { $a = @("--app", $id); if ($what) { $a += "`"$what`"" }; Start-Process $Exe -ArgumentList $a }
function Open-App($id, $what = "") {
  Ask-For $id $what
  if (-not (Until { (App $id) -ne [IntPtr]::Zero } 15)) { Write-Host "no window of $id" }
  Start-Sleep -Milliseconds 900; App $id
}
function Hit($title, $name, $dx = 0) { $x = Place "window ${title}:" $name; Click ($x[0] + $dx) $x[1]; Start-Sleep -Milliseconds 350 }
# A page of System Settings, as soon as it has settled
function Go($page, $has) { Ask-For "settings" $page; if (-not (Until { "$(Last-Log 'window System Settings:')".Contains("; $has=") } 8)) { Write-Host "no $has on $page" }; Start-Sleep -Milliseconds 300 }
function Shut($id) { if ((App $id) -ne [IntPtr]::Zero) { Close-It (App $id) }; Until { (App $id) -eq [IntPtr]::Zero } 5 | Out-Null }
function Pid-Of($h) { $q = 0; [U]::GetWindowThreadProcessId($h, [ref]$q) | Out-Null; $q }
function Reg($path, $name) { (Get-ItemProperty "HKCU:/$path" -ErrorAction SilentlyContinue).$name }
# Close to a color, as far as a film or a photo can be
function Like($is, $want, $by = 45) { $a = [int[]]$is.Split(","); $b = [int[]]$want.Split(","); -not (0..2 | Where-Object { [math]::Abs($a[$_] - $b[$_]) -gt $by }) }
function Middle($h, $x = 0.5, $y = 0.5) { $f = [int[]]([U]::Inside($h).Split(",")); Pixel ([int]($f[0] + ($f[2] - $f[0]) * $x)) ([int]($f[1] + ($f[3] - $f[1]) * $y)) }
# Many windows on one picture
$script:cells = @()
function Keep($h, $label) {
  $f = [int[]]([U]::Inside($h).Split(",")); $w = $f[2] - $f[0]; $t = $f[3] - $f[1]
  $b = New-Object System.Drawing.Bitmap $w, $t; $g = [System.Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($f[0], $f[1], 0, 0, $b.Size); $g.Dispose(); $script:cells += $b
}
function Sheet($name, $cols = 4, $w = 560) {
  if (-not $script:cells) { return }
  $r = $script:cells[0].Height / $script:cells[0].Width; $h = [int]($w * $r); $rows = [math]::Ceiling($script:cells.Count / $cols)
  $s = New-Object System.Drawing.Bitmap ($cols * ($w + 6)), ($rows * ($h + 6)); $g = [System.Drawing.Graphics]::FromImage($s); $g.InterpolationMode = "HighQualityBicubic"
  $i = 0; foreach ($c in $script:cells) { $g.DrawImage($c, ($i % $cols) * ($w + 6), [math]::Floor($i / $cols) * ($h + 6), $w, $h); $c.Dispose(); $i++ }
  $g.Dispose(); $s.Save("$Out/$name.png"); $s.Dispose(); $script:cells = @()
}

# ---- What it finds out about this PC, next to what Windows' own tools say
$t0 = Get-Date; Start-Process $Exe -ArgumentList "--facts" -Wait -RedirectStandardOutput "$Out/facts.txt"; $ms = [int]((Get-Date) - $t0).TotalMilliseconds
$facts = Get-Content "$Out/facts.txt" -Raw; "facts in $ms ms"; $facts
$up = Start-Process $Exe -ArgumentList "--facts", "updates" -PassThru -RedirectStandardOutput "$Out/updates.txt"
function Fact($n) { if ($facts -match "(?ms)^$n \(\d+ ms\): (.*?)(?=^\w+ \(\d+ ms\): |\z)") { $Matches[1] } else { "" } }
Check "about: the name of this PC" ((Fact "about").Contains("`"$env:COMPUTERNAME`""))
Check "about: its memory" ((Fact "about") -match "memory: (\d+)" -and [math]::Abs([double]$Matches[1] / (Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory - 1) -lt 0.1)
$ip = (Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.IPAddress -notlike "127.*" -and $_.AddressState -eq "Preferred" } | Select-Object -First 1).IPAddress
Check "network: the address of this PC" ((Fact "network").Contains("`"$ip`"")); "address $ip"
Check "displays: size and place" ((Fact "displays") -match "w: $W,\s+h: $H," -and (Fact "displays") -match "main: true")
Check "clock: the time zone" ((Fact "clock").Contains("`"$((Get-TimeZone).Id)`"")); Check "clock: every city has its zone" ((Fact "clock") -match "without a zone: \[\]")
Check "people: who is using it" ((Fact "people") -match "login: `"$env:USERNAME`"" -and (Fact "people") -match "admin: true")
Check "disks: how full they are" ((Fact "disks") -match "main: true"); Check "programs: what is installed" (([regex]::Matches((Fact "programs"), "name: ")).Count -gt 10)
Check "printers: those that Windows has" (-not (Get-Printer -ErrorAction SilentlyContinue) -or (Fact "printers").Contains((Get-Printer)[0].Name))

# ---- First start, and every page of System Settings. What the machine itself has open would only show through the glass
foreach ($c in "CASCADIA_HOSTING_WINDOW_CLASS", "ConsoleWindowClass") { $win = [U]::Find($c); if ($win -ne [IntPtr]::Zero) { [U]::ShowWindow($win, 6) | Out-Null } }
$p = Start-Process $Exe -PassThru; $ok = Until { (App "settings") -ne [IntPtr]::Zero } 20; Start-Sleep 2; Shot "01-welcome"
Check "the first start says hello" ($ok -and [U]::Text((App "settings")) -eq "System Settings")
Key 0x1B; Check "and Esc ends that" (Until { (App "settings") -eq [IntPtr]::Zero }); Start-Sleep 1
$t0 = Get-Date; & $Exe --settings | Out-Null; $ok = Until { (App "settings") -ne [IntPtr]::Zero } 10; "System Settings after $([int]((Get-Date) - $t0).TotalMilliseconds) ms"; Start-Sleep 1
$s = App "settings"; $sp = Get-Process -Id (Pid-Of $s)
Check "System Settings opens, in a process of its own" ($ok -and $sp.Id -ne $p.Id); Check "and in front" ([U]::GetForegroundWindow() -eq $s)
$pages = "wifi", "bluetooth", "network", "energy", "general", "access", "appearance", "menubar", "desktop", "displays", "saver", "search", "wallpaper", "notices", "sound", "lock", "privacy", "users", "account", "keyboard", "mouse", "trackpad", "printers", "about", "update", "storage", "login", "programs", "time", "zones", "region", "wapples", "windows"
$i = 0; foreach ($g in $pages) { Ask-For "settings" $g; Start-Sleep -Milliseconds $(if ($g -in "programs", "notices", "login", "privacy", "displays") { 2200 } else { 1100 }); Keep $s $g; $i++; if ($i % 12 -eq 0) { Sheet "02-pages-$($i / 12)" } }; Sheet "02-pages-3"
$sp.Refresh(); Check "every page opens" (-not $sp.HasExited)
Ask-For "settings" "ms-settings:display"; Start-Sleep 1.5; Check "a link of Windows' leads to the same page here" ((Last-Log "window System Settings:") -match "Resolution=")

# ---- It changes what it says it changes
function Speed { $r = New-Object U+RECT; [U]::SystemParametersInfo(0x70, 0, [ref]$r, 0) | Out-Null; $r.L }
function Motion { $r = New-Object U+RECT; [U]::SystemParametersInfo(0x1042, 0, [ref]$r, 0) | Out-Null; $r.L }
Go "mouse" "Tracking speed"; $v0 = Speed; Hit "System Settings" "Tracking speed" 70; Start-Sleep 1; $v1 = Speed; "pointer speed $v0, then $v1"
Check "the speed of the pointer" ($v1 -gt $v0); [U]::SpiSet(0x71, 0, [IntPtr]$v0, 3) | Out-Null
Go "access" "Reduce motion"; Hit "System Settings" "Reduce motion"; Check "less motion" (Until { (Motion) -eq 0 } 3); Hit "System Settings" "Reduce motion"; Check "and more again" (Until { (Motion) -eq 1 } 3)
$intl = "Control Panel/International"; $t1 = Reg $intl "sShortTime"
Go "time" "24-hour time"; Hit "System Settings" "24-hour time"; Start-Sleep 1.5; "time written as $t1, then $(Reg $intl 'sShortTime'); the bar says $(Last-Log 'bar cells:')"
Check "24-hour time" ((Reg $intl "sShortTime") -cmatch "H" -and (pwsh -NoProfile -Command "(Get-Date -Hour 15 -Minute 5).ToShortTimeString()") -match "15"); Shot "03-time"
Hit "System Settings" "24-hour time"; Start-Sleep 1; Check "and back" ((Reg $intl "sShortTime") -ceq $t1)
$z0 = tzutil /g; Go "zones" "City or region"; Hit "System Settings" "City or region"; Write-Keys "tokyo"; Start-Sleep 1; Shot "04-zones"
$l = "$(Last-Log 'window System Settings:')"; if ($l -match "; (\([^;]*Tokyo[^;]*)=(-?\d+),(-?\d+)") { Click ([int]$Matches[2]) ([int]$Matches[3]) }; Start-Sleep 1.5; "zone $z0, then $(tzutil /g)"
Check "the time zone" ((tzutil /g) -eq "Tokyo Standard Time"); tzutil /s $z0
$k = "Software/Microsoft/Windows/CurrentVersion/PushNotifications"; Go "notices" "Allow notifications"; Hit "System Settings" "Allow notifications"; Check "no notifications" (Until { (Reg $k "ToastEnabled") -eq 0 } 3); Hit "System Settings" "Allow notifications"; Check "and some again" (Until { (Reg $k "ToastEnabled") -eq 1 } 3)
$k = "Software/Microsoft/Windows/CurrentVersion/Themes/Personalize"; Go "appearance" "Dark"; Hit "System Settings" "Dark"; Check "dark mode" (Until { (Reg $k "AppsUseLightTheme") -eq 0 } 3); Start-Sleep 1.5; Shot "05-dark"; Hit "System Settings" "Light"; Check "and light mode" (Until { (Reg $k "AppsUseLightTheme") -eq 1 } 3); Start-Sleep 1
function Idle { (powercfg /query SCHEME_CURRENT SUB_VIDEO VIDEOIDLE | Select-String "AC Power Setting Index: (0x\w+)").Matches[0].Groups[1].Value }
Go "energy" "Turn display off"; $e0 = Idle; Hit "System Settings" "Turn display off"; Start-Sleep 0.6; Shot "06-energy"; Key 0x26; Start-Sleep 0.1; Key 0x0D; Start-Sleep 1.5; "display off after $e0, then $(Idle)"
Check "when the display turns off" ((Idle) -ne $e0)
Go "desktop" "Hide until needed"; $w0 = [U]::Work(); Hit "System Settings" "Hide until needed"; Check "our own settings reach the dock" (Until { [U]::Work() -eq "0,$Top,$W,$H" } 5); "work area $w0, then $([U]::Work())"; Hit "System Settings" "Hide until needed"; Check "and back" (Until { [U]::Work() -eq $w0 } 5)
$run = "HKCU:/Software/Microsoft/Windows/CurrentVersion/Run"; if (-not (Test-Path $run)) { New-Item $run -Force | Out-Null }; Set-ItemProperty $run "WapplesTest" "`"$env:SystemRoot\System32\charmap.exe`""
Go "login" "Character Map"; Hit "System Settings" "Character Map"; Start-Sleep 1.2; $b = Reg "Software/Microsoft/Windows/CurrentVersion/Explorer/StartupApproved/Run" "WapplesTest"; "marked $b"; Shot "07-login"
Check "what opens at login" ($b -and $b[0] -eq 3); Remove-ItemProperty $run "WapplesTest"; Remove-ItemProperty "HKCU:/Software/Microsoft/Windows/CurrentVersion/Explorer/StartupApproved/Run" "WapplesTest" -ErrorAction SilentlyContinue
function Wide { [System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Width }
function Real-Width { (Get-CimInstance Win32_VideoController | Where-Object CurrentHorizontalResolution | Select-Object -First 1).CurrentHorizontalResolution }
Go "displays" "Resolution"; $x0 = Real-Width; Hit "System Settings" "Resolution"; Start-Sleep 0.6; Key 0x28; Start-Sleep 0.1; Key 0x0D; $ok = Until { (Real-Width) -ne $x0 } 8; "display $x0 wide, then $(Real-Width)"; Start-Sleep 1.5; Shot "08-keep"
if ($ok) { Check "the resolution, and back by itself if nobody can see it" (Until { (Real-Width) -eq $x0 } 22) } else { "the display has no other size to offer" }; Start-Sleep 2
Go "displays" "Size of text and apps"; $d0 = [U]::GetDpiForWindow((App "settings")); Hit "System Settings" "Size of text and apps"; Start-Sleep 0.6; Key 0x28; Start-Sleep 0.1; Key 0x0D; $ok = Until { [U]::GetDpiForWindow((App "settings")) -ne $d0 } 6; "scale $d0, then $([U]::GetDpiForWindow((App 'settings')))"; Start-Sleep 2; Shot "09-scale"
if ($ok) { Hit "System Settings" "Size of text and apps"; Start-Sleep 0.8; Key 0x26; Start-Sleep 0.1; Key 0x0D; Check "the size of everything, and back" (Until { [U]::GetDpiForWindow((App "settings")) -eq $d0 } 8); Start-Sleep 2 } else { "Windows offers no other size here"; Key 0x1B }
Go "general" "About"; Start-Sleep 3; $sp.Refresh(); $c = Spent $sp; Start-Sleep 5; $c = Since $sp $c; "System Settings: $(Memory $sp); $c ms of CPU in 5 s"; Check "at rest, it does nothing" ($c -lt 25); Check "still there after all that" (-not $sp.HasExited); Shut "settings"

# ---- TextEdit: what is saved is what was there, and nothing that was typed is lost
$f = "$docs\letter.txt"; [IO.File]::WriteAllBytes($f, [byte[]](0xEF, 0xBB, 0xBF) + [Text.Encoding]::UTF8.GetBytes("Dear größe,`r`nsecond line`r`n"))
$t = Open-App "textedit" $f; Check "TextEdit opens a file" ([U]::Text($t) -eq "letter.txt"); Chord 0x11, 0x23; Write-Keys "third line"; Start-Sleep 0.4; Chord 0x11, 0x53; Start-Sleep 1; Shot "10-textedit"
$b = [IO.File]::ReadAllBytes($f); Check "and saves it in the same encoding, with the same line ends" ([Text.Encoding]::UTF8.GetString($b, 3, $b.Length - 3) -ceq "Dear größe,`r`nsecond line`r`nthird line" -and $b[0] -eq 0xEF)
Check "the menu bar has its menus" ((Cell "File") -gt 0 -and (Cell "Format") -gt 0)
Chord 0x11, 0x46; Start-Sleep 0.3; Write-Keys "line"; Start-Sleep 0.6; Shot "11-find"; Key 0x1B; Start-Sleep 0.2
Write-Keys "unsaved"; Start-Sleep 2.2; $tp = Get-Process -Id (Pid-Of $t); "TextEdit: $(Memory $tp)"; $c = Spent $tp; Start-Sleep 4; "$(Since $tp $c) ms of CPU in 4 s with a blinking caret"
$tp | Stop-Process -Force; Start-Sleep 1; "hello" | Set-Content "$docs\other.txt"; Ask-For "textedit" "$docs\other.txt"
$ok = Until { @([U]::All("WapplesApp.textedit")).Count -eq 2 -and [U]::Text([U]::GetForegroundWindow()) -eq "other.txt" } 10; Start-Sleep 0.7; Shot "11b-other"; $n = [U]::Text([U]::GetForegroundWindow()); "in front of $(@([U]::All("WapplesApp.textedit")).Count) windows: $n"
Check "what is opened after a crash is in front of what was not saved" ($ok -and $n -eq "other.txt"); Get-Process -Id (Pid-Of (App "textedit")) | Stop-Process -Force; Start-Sleep 1; $t = Open-App "textedit"; Start-Sleep 0.5; Shot "12-draft"
Check "after a crash, what was not saved is back" ([U]::Text($t) -eq "letter.txt" -and (Get-ChildItem "$env:APPDATA/Wapples/TextEdit").Count -eq 1)
Close-It $t; Shot "13-save-question"; Check "it asks before closing" ((App "textedit") -ne [IntPtr]::Zero); Hit "letter.txt" "Don’t Save"; Check "and then closes" (Until { (App "textedit") -eq [IntPtr]::Zero } 4)
Check "without touching the file, or leaving anything behind" ([IO.File]::ReadAllText($f).EndsWith("third line") -and -not (Get-ChildItem "$env:APPDATA/Wapples/TextEdit" -ErrorAction SilentlyContinue))

# ---- Calculator
$t = Open-App "calculator"; Write-Keys "{(}12{+}34{)}*5="; Start-Sleep 0.5; Chord 0x11, 0x43; Start-Sleep 0.5; "calculated $(Get-Clipboard)"; Shot "14-calculator"; Check "Calculator calculates, and copies" ((Get-Clipboard) -eq "230"); Shut "calculator"

# ---- Preview: pictures, and what is done to them
$pic = New-Object System.Drawing.Bitmap 900, 600; $g = [System.Drawing.Graphics]::FromImage($pic); $g.Clear([System.Drawing.Color]::FromArgb(40, 90, 200)); $g.FillRectangle([System.Drawing.Brushes]::Gold, 0, 0, 900, 200)
$g.DrawString("HELLO ORANGE", (New-Object System.Drawing.Font "Arial", 60), [System.Drawing.Brushes]::White, 130, 330); $g.Dispose(); $pic.Save("$docs/one.png"); $pic.Save("$docs/two.jpg", [System.Drawing.Imaging.ImageFormat]::Jpeg); $pic.Dispose()
$t = Open-App "preview" "$docs\one.png"; Start-Sleep 1; Shot "15-preview"; "colors $(Middle $t 0.5 0.3), $(Middle $t 0.1 0.9)"; Check "Preview shows a picture" ((Like (Middle $t 0.5 0.25) "255,215,0") -and (Like (Middle $t 0.1 0.9) "40,90,200"))
Chord 0x11, 0x42; Start-Sleep 1.5; Chord 0x11, 0x49; Start-Sleep 1.5; Shot "16-preview-sides"; Chord 0x11, 0x49; Chord 0x11, 0x42; Start-Sleep 0.5
Chord 0x11, 0x54; Start-Sleep 3; $f = [int[]]([U]::Bounds("", $t).Split(",")); $y = [int]($f[1] + ($f[3] - $f[1]) * 0.68); Drag ($f[0] + 40) $y ($f[2] - 40) ($y + 20) 12; Start-Sleep 0.5; Shot "17-words"; Set-Clipboard "-"; Chord 0x11, 0x43; Start-Sleep 0.6; "words in the picture: $(Get-Clipboard)"; Key 0x1B
Chord 0x11, 0x52; Start-Sleep 0.5; Chord 0x11, 0x53; Start-Sleep 1.5; $i = [System.Drawing.Image]::FromFile("$docs/one.png"); "after turning: $($i.Width) x $($i.Height)"; Check "it turns a picture, and saves that" ($i.Width -eq 600 -and $i.Height -eq 900); $i.Dispose()
Key 0x27; Start-Sleep 1.2; Check "the next one in the folder" ([U]::Text($t) -eq "two.jpg"); Shut "preview"
# Two pages: the first red in its upper half, the second blue
function New-Pdf($file, $colors) {
  $o = @("<</Type/Catalog/Pages 2 0 R>>", "<</Type/Pages/Kids[$((0..($colors.Count - 1) | ForEach-Object { "$(3 + 2 * $_) 0 R" }) -join ' ')]/Count $($colors.Count)>>"); $n = 4
  foreach ($c in $colors) { $t = "$c rg 0 250 400 250 re f"; $o += "<</Type/Page/Parent 2 0 R/MediaBox[0 0 400 500]/Contents $n 0 R/Resources<<>>>>", "<</Length $($t.Length)>>stream`n$t`nendstream"; $n += 2 }
  $s = "%PDF-1.4`n"; $at = @(); foreach ($x in $o) { $at += $s.Length; $s += "$($at.Count) 0 obj`n$x`nendobj`n" }
  $x0 = $s.Length; $s += "xref`n0 $($o.Count + 1)`n0000000000 65535 f `n"; foreach ($a in $at) { $s += "{0:d10} 00000 n `n" -f $a }
  [IO.File]::WriteAllText($file, $s + "trailer`n<</Size $($o.Count + 1)/Root 1 0 R>>`nstartxref`n$x0`n%%EOF`n")
}
New-Pdf "$docs/paper.pdf" "0.9 0.2 0.2", "0.1 0.3 0.8"; $t = Open-App "preview" "$docs\paper.pdf"; $ok = Until { Like (Middle $t 0.6 0.3) "230,51,51" } 8; Start-Sleep 1; Shot "18-pdf"; "page $(Middle $t 0.6 0.3)"; Check "and PDF files" $ok; Shut "preview"
"not a picture" | Set-Content "$docs/odd.pdf"; $t = Open-App "preview" "$docs\odd.pdf"; Start-Sleep 1; Shot "18b-not-a-pdf"; Shut "preview"; Remove-Item "$docs/odd.pdf"

# ---- The player. The film is orange for four seconds, and blue for another four
function Plays($color, $secs = 15) { $t0 = Get-Date; $ok = Until { Like (Middle (App "player") 0.9 0.3) $color } $secs; Write-Host "$color after $([int]((Get-Date) - $t0).TotalMilliseconds) ms"; $ok }
$t = Open-App "player" "$PSScriptRoot\film.mp4"; $ok = Plays "240,138,46"; Shot "19-film"; $q = Get-Process -Id (Pid-Of $t); $c = Spent $q; Start-Sleep 2; "player: $(Memory $q); $(Since $q $c) ms of CPU in 2 s"; Check "the player plays a film" ($ok -and (Plays "29,78,216" 8)); "in $([U]::Inside($t))"; Shut "player"
$env:WAPPLES_FILM = "card"; $t = Open-App "player" "$PSScriptRoot\film.mp4"; $ok = Plays "240,138,46"; Shot "19b-film-on-card"; Check "and by way of the graphics card" $ok; Shut "player"; $env:WAPPLES_FILM = ""
$t = Open-App "player" "$PSScriptRoot\turned.mp4"; $ok = Plays "224,32,32"; Start-Sleep 0.5; Shot "20-film-turned"; $f = [int[]]([U]::Inside($t).Split(",")); $low = Pixel ([int](($f[0] + $f[2]) / 2)) ($f[3] - 7); "turned film in $($f -join ','): top $(Middle $t 0.5 0.35), bottom $(Middle $t 0.5 0.6), edge $low"
Check "one that was taken sideways stands upright" ($ok -and (Like (Middle $t 0.5 0.6) "32,160,32")); Check "and fills its window" (Like $low "32,160,32"); Shut "player"

# ---- Clock: a timer rings, also while the window is closed
function Set-Timer($name) { Ask-For "clock" "timers"; Until { (App "clock") -ne [IntPtr]::Zero } 10 | Out-Null; Start-Sleep 1.2; foreach ($i in 1..5) { Hit "Clock" "Less min" }; Hit "Clock" "More sec"; Hit "Clock" "Name"; Write-Keys $name; Hit "Clock" "Start" }
Ask-For "clock"; Start-Sleep 2; Shot "21-clock"; Set-Timer "Tea"; Shot "22-timer"; Shut "clock"; Check "nothing runs while it waits" (-not (Get-Process wapples | Where-Object { $_.Id -notin $p.Id, $up.Id } | Where-Object MainWindowHandle -ne 0))
Check "a timer rings with the window closed" (Until { [U]::Titled("Tea") -ne [IntPtr]::Zero } 9); Start-Sleep 0.5; Shot "23-ring"; Hit "Tea" "Stop"; Check "until it is stopped" (Until { [U]::Titled("Tea") -eq [IntPtr]::Zero } 4)

# ---- Calendar: it keeps events, and reminds of them with its window closed
function Events($title) { @(@((Get-Content "$env:APPDATA/Wapples/calendar.json" -Raw -ErrorAction SilentlyContinue | ConvertFrom-Json -ErrorAction SilentlyContinue).events) | Where-Object { $_.title -eq $title }) }
function New-Event($title, $day, $from, $to) { Chord 0x11, 0x4E; Start-Sleep 0.6; Write-Keys $title; foreach ($f in @("Date", $day), @("From", $from), @("Until", $to)) { Hit "Calendar" $f[0]; Chord 0x11, 0x41; Write-Keys $f[1] }; Start-Sleep 0.4 }
$t = Open-App "calendar"; Start-Sleep 0.6; New-Event "Tea with Ada" "tomorrow" "15:00" "16:30"; Shot "23b-event"; Hit "Calendar" "Save"
$tomorrow = [int]((Get-Date).Date.AddDays(1) - [datetime]"1970-01-01").TotalDays; $ok = Until { (Events "Tea with Ada").Count -eq 1 } 6; $e = Events "Tea with Ada" | Select-Object -First 1; "an event on day $($e.day) of $tomorrow, from $($e.start) for $($e.long) minutes"
Check "Calendar keeps an event, on its day" ($ok -and $e.day -eq $tomorrow -and $e.start -eq 900 -and $e.long -eq 90)
# It is reminded of ten minutes before, unless somebody wants it otherwise
if ((Get-Date).Second -gt 40) { Start-Sleep (61 - (Get-Date).Second) }
$at = (Get-Date).AddMinutes(11); New-Event "Stand up" $at.ToString("MMMM d") $at.ToString("HH:mm") $at.AddMinutes(5).ToString("HH:mm"); Hit "Calendar" "Save"; $ok = Until { (Events "Stand up").Count -eq 1 } 6; Start-Sleep 0.5; Shot "23c-calendar"; $q = Get-Process -Id (Pid-Of $t); "Calendar: $(Memory $q)"; Shut "calendar"
Check "and reminds of one with its window closed" ($ok -and (Until { [U]::Titled("Stand up") -ne [IntPtr]::Zero } 75)); Start-Sleep 0.6; Shot "23d-reminder"; Hit "Stand up" "Show"; Check "which leads to it" (Until { (App "calendar") -ne [IntPtr]::Zero -and [U]::Titled("Stand up") -eq [IntPtr]::Zero } 8); Start-Sleep 1
Hit "Calendar" "Stand up"; Start-Sleep 0.5; Hit "Calendar" "Delete"; Check "and deletes it" (Until { (Events "Stand up").Count -eq 0 -and (Events "Tea with Ada").Count -eq 1 } 6); Shut "calendar"

# ---- Shortcuts of Windows' own
Chord 0x5B, 0x49; Check "Win+I opens System Settings" (Until { (App "settings") -ne [IntPtr]::Zero } 8); Start-Sleep 1; "in front: $([U]::Class([U]::GetForegroundWindow()))"; Check "in front, without the Start menu" ([U]::GetForegroundWindow() -eq (App "settings")); Shut "settings"
Chord 0x11, 0x10, 0x1B; Check "Ctrl+Shift+Esc opens Activity Monitor" (Until { (App "activity") -ne [IntPtr]::Zero } 8); Start-Sleep 3.5; Shot "24-activity"
$cm = Start-Process charmap.exe -PassThru; Start-Sleep 3; [U]::SetForegroundWindow((App "activity")) | Out-Null; Start-Sleep 0.5; Hit "Activity Monitor" "Search"; Write-Keys "character"; Start-Sleep 1; Hit "Activity Monitor" "Character Map"; Key 0x0D; Start-Sleep 0.8; Shot "25-activity-info"; Key 0x1B; Start-Sleep 0.4; Hit "Activity Monitor" "Quit Process"; Start-Sleep 0.5; Shot "26-activity-quit"; Key 0x0D
Check "it ends a program" (Until { $cm.HasExited } 6); $ap = Get-Process -Id (Pid-Of (App "activity")); $c = Spent $ap; Start-Sleep 6; "Activity Monitor: $(Memory $ap); $(Since $ap $c) ms of CPU in 6 s"
# While it looks again every two seconds, a menu keeps the line that was reached with the keys
Move-To 960 700; Click 24 14; Start-Sleep 0.8; foreach ($i in 1..3) { Key 0x28; Start-Sleep 1 }; Shot "26b-menu-by-keys"; Key 0x0D; Check "a line reached with the keys stays lit" (Until { "$(Last-Log 'window System Settings:')" -match "; Hide the Windows taskbar=" } 6); Shut "settings"; Shut "activity"
# Results that appear under a pointer at rest do not take its side
Move-To 960 420; Start-Sleep 0.3; & $Exe --search | Out-Null; Start-Sleep 1; Write-Keys "calcu"; Start-Sleep 1.5; Shot "26c-search-under-pointer"; Key 0x0D; Check "Enter opens the first result, wherever the pointer rests" (Until { (App "calculator") -ne [IntPtr]::Zero } 8); Shut "calculator"; Move-To 960 900
Get-ChildItem $desk -Filter "Screenshot*" | Remove-Item; Set-Clipboard "-"; Chord 0x5B, 0x10, 0x53; Check "Win+Shift+S opens Screenshot" (Until { [U]::Titled("Screenshot") -ne [IntPtr]::Zero } 8); Start-Sleep 0.8
Check "over the whole screen" ([U]::Bounds("", [U]::Titled("Screenshot")) -eq "0,0,$W,$H"); Key 0x1B; Check "and Esc ends it" (Until { [U]::Titled("Screenshot") -eq [IntPtr]::Zero } 4)
Chord 0x5B, 0x10, 0x53; Until { [U]::Titled("Screenshot") -ne [IntPtr]::Zero } 8 | Out-Null; Start-Sleep 0.8; Drag 500 300 900 600 12 -Hold; Shot "27-screenshot"; [U]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
$ok = Until { (Get-ChildItem $desk -Filter "Screenshot*.png").Count -eq 1 } 6; Start-Sleep 0.8; Shot "28-thumbnail"; $n = Get-ChildItem $desk -Filter "Screenshot*.png" | Select-Object -First 1
if ($n) { $i = [System.Drawing.Image]::FromFile($n.FullName); "$($n.Name): $($i.Width) x $($i.Height)"; $size = "$($i.Width)x$($i.Height)"; $i.Dispose() }
Check "and keeps the part that was marked" ($ok -and $size -eq "400x300"); Check "on the clipboard as well" ([System.Windows.Forms.Clipboard]::ContainsImage())

# ---- Voice Memos, which hears a tone here
$env:WAPPLES_MIC = "tone"; $t = Open-App "recorder"; Hit "Voice Memos" "Record"; Start-Sleep 3; Shot "34-recording"; Hit "Voice Memos" "Done"
$sounds = "$([Environment]::GetFolderPath('MyDocuments'))\Sound Recordings"; $memo = "$sounds\New Recording.m4a"; $ok = Until { (Test-Path $memo) -and (Get-Item $memo).Length -gt 8000 } 8; Start-Sleep 1.5; Shot "35-memo"
$long = if ($ok) { (New-Object -ComObject Shell.Application).NameSpace($sounds).ParseName("New Recording.m4a").ExtendedProperty("System.Media.Duration") / 1e7 }; "recorded $long s, $((Get-Item $memo -ErrorAction SilentlyContinue).Length) bytes"
Check "Voice Memos records" ($ok -and $long -gt 2.5 -and $long -lt 8); Hit "Voice Memos" "Play"; Start-Sleep 4; Shot "36-memo-played"; Key 0x0D; Start-Sleep 0.5
Hit "Voice Memos" "Name"; Chord 0x11, 0x41; Write-Keys "Idea{ENTER}"; Check "and renames" (Until { (Test-Path "$sounds\Idea.m4a") -and -not (Test-Path $memo) } 6); Start-Sleep 0.5; Hit "Voice Memos" "Move to Trash"; Check "and throws away" (Until { -not (Test-Path "$sounds\Idea.m4a") } 6); Shut "recorder"

# ---- Photo Booth, which sees the film
$env:WAPPLES_CAMERA = "$PSScriptRoot\film.mp4"; $roll = "$([Environment]::GetFolderPath('MyPictures'))\Camera Roll"; $t = Open-App "camera"
$ok = Until { Like (Middle $t 0.9 0.3) "240,138,46" } 12; Shot "37-photo-booth"; Check "Photo Booth shows what the camera sees" $ok; $cp = Get-Process -Id (Pid-Of $t); $c = Spent $cp; Start-Sleep 2; "Photo Booth: $(Memory $cp); $(Since $cp $c) ms of CPU in 2 s"
Hit "Photo Booth" "Take Photo"; Start-Sleep 1; Shot "38-countdown"; $ok = Until { @(Get-ChildItem $roll -Filter "Photo on*.jpg" -ErrorAction SilentlyContinue).Count -eq 1 } 8; Start-Sleep 1
$n = Get-ChildItem $roll -Filter "Photo on*.jpg" -ErrorAction SilentlyContinue | Select-Object -First 1; if ($n) { $i = [System.Drawing.Bitmap]::FromFile($n.FullName); $c = $i.GetPixel(20, 20); "$($n.Name): $($i.Width) x $($i.Height), $($c.R),$($c.G),$($c.B)"; $i.Dispose() }; Check "and takes a photo" ($ok -and ((Like "$($c.R),$($c.G),$($c.B)" "240,138,46") -or (Like "$($c.R),$($c.G),$($c.B)" "29,78,216")))
Hit "Photo Booth" "Movie"; Hit "Photo Booth" "Countdown"; Hit "Photo Booth" "Start Movie"; $ok = Until { "$(Last-Log 'window Photo Booth:')" -match "End Movie=" } 10; "rolling: $ok"; Start-Sleep 3; Shot "39-movie"; Hit "Photo Booth" "End Movie"; $ok = Until { @(Get-ChildItem $roll -Filter "Movie on*.mp4" -ErrorAction SilentlyContinue | Where-Object Length -gt 5000).Count -ge 1 } 10; Start-Sleep 1
$n = Get-ChildItem $roll -Filter "Movie on*.mp4" -ErrorAction SilentlyContinue | Select-Object -First 1; $d = if ($n) { (New-Object -ComObject Shell.Application).NameSpace($roll).ParseName($n.Name).ExtendedProperty("System.Media.Duration") / 1e7 }; "$($n.Name): $($n.Length) bytes, $d s"; Check "and a movie" ($ok -and $d -gt 2); Shut "camera"
if ($n) { $t = Open-App "player" $n.FullName; $ok = Until { $c = Middle $t 0.9 0.3; (Like $c "240,138,46") -or (Like $c "29,78,216") } 12; Shot "40-movie-played"; Check "that plays, the right way up" $ok; Shut "player" }

# ---- Stickies
Ask-For "stickies"; Until { (App "stickies") -ne [IntPtr]::Zero } 10 | Out-Null; Start-Sleep 1; Write-Keys "Water the orange tree"; Start-Sleep 1.5; Shot "29-stickies"
Check "a note saves itself" ((Get-Content "$env:APPDATA/Wapples/stickies.json" -Raw) -match "Water the orange tree")
$b0 = [U]::Bounds("", (App "stickies")); Get-Process -Id (Pid-Of (App "stickies")) | Stop-Process -Force; Start-Sleep 1; Ask-For "stickies"; Until { (App "stickies") -ne [IntPtr]::Zero } 10 | Out-Null; Start-Sleep 1
$b1 = [U]::Bounds("", (App "stickies")); "note at $b0, then $b1"; Check "and comes back where it was, as large as it was" ($b0 -eq $b1)

# ---- In place of the originals
"first line" | Set-Content "$docs/plain.txt"; Start-Process $Exe -ArgumentList "--files", "`"$docs`""; Until { [U]::Find("WapplesFinder") -ne [IntPtr]::Zero } 12 | Out-Null; Start-Sleep 2.5
$x = Place "finder at" $(if ("$(Last-Log 'finder at')" -match "plain\.txt=") { "plain.txt" } else { "plain" }); Double $x[0] $x[1]; Check "a text file opens in TextEdit" (Until { (App "textedit") -ne [IntPtr]::Zero } 10); Start-Sleep 1; Shot "30-from-finder"
Check "and the dock knows it" ((Slot "TextEdit") -gt 0); "$(Last-Log 'dock slots:')"
[U]::SetForegroundWindow([U]::Find("WapplesFinder")) | Out-Null; Start-Sleep 0.8; $x = Place "finder at" $(if ("$(Last-Log 'finder at')" -match "letter\.txt=") { "letter.txt" } else { "letter" }); Drag $x[0] $x[1] (Slot "TextEdit") ($H - 40) 30
Check "a file dropped on its icon opens in it" (Until { [U]::Titled("letter.txt") -ne [IntPtr]::Zero } 8); Shot "30b-dropped-on-dock"
& $Exe --library | Out-Null; Start-Sleep 3.5; Shot "31-launchpad"; Key 0x1B; Start-Sleep 0.5; & $Exe --search | Out-Null; Start-Sleep 1; Write-Keys "display"; Start-Sleep 1.2; Shot "32-search"; Key 0x1B; Key 0x1B; Start-Sleep 0.5

# ---- Terminal is offered colors for as long as we are here
$wt = "$env:LOCALAPPDATA/Microsoft/Windows Terminal/Fragments/Wapples/wapples.json"; $has = $null -ne (Get-Command wt.exe -ErrorAction SilentlyContinue); "Terminal: $has; its key: $(Test-Path 'HKCU:/Software/Microsoft/Windows/CurrentVersion/App Paths/wt.exe')"
Check "colors for Terminal, if there is one" ((Test-Path $wt) -eq $has); if ($has) { Start-Process wt.exe -ArgumentList "-w", "new", "cmd.exe", "/k", "title", "Wapples colors"; Start-Sleep 5; Shot "33-terminal"; Get-CimInstance Win32_Process -Filter "Name='cmd.exe'" | Where-Object CommandLine -like "*Wapples colors*" | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }; Start-Sleep 1 }

# ---- All of it goes when it is asked to
"updates: $(Get-Content "$Out/updates.txt" -Raw -ErrorAction SilentlyContinue)"; $up.Refresh(); "looking for updates: $(if ($up.HasExited) { 'done' } else { 'still at it' })"; if (-not $up.HasExited) { $up | Stop-Process -Force }
& $Exe --quit | Out-Null; $ok = Until { $p.HasExited } 12; Start-Sleep 2; $left = Get-Process wapples -ErrorAction SilentlyContinue; Check "everything ends together" ($ok -and -not $left); "left: $($left.MainWindowTitle -join '; ')"
Check "and nothing stays behind" (-not (Test-Path $wt)); Check "no error was noted" (-not (Select-String -Path $Log -Pattern "panicked|fatal" -Quiet))
Finish
if ($script:fail) { exit 1 }
