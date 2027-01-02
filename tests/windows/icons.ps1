# Mac-style icons on the desktop: that they do everything Explorer's do, stay put behind other windows,
# and that Explorer has its own back afterwards, however Wapples ends.
param([string]$Exe, [string]$Out = "shots")
. "$PSScriptRoot/lib.ps1"
$env:WAPPLES_MOTION = "1"
$desk = [Environment]::GetFolderPath("Desktop"); $shared = [Environment]::GetFolderPath("CommonDesktopDirectory")
New-Item -ItemType Directory -Force "$desk/Box" | Out-Null
foreach ($n in "alpha", "beta", "gamma") { $n | Set-Content "$desk/$n.txt" }
$pic = New-Object System.Drawing.Bitmap 600, 400; $g = [System.Drawing.Graphics]::FromImage($pic); $g.Clear([System.Drawing.Color]::SteelBlue)
$g.FillEllipse([System.Drawing.Brushes]::Gold, 380, 40, 140, 140); $g.FillRectangle([System.Drawing.Brushes]::SeaGreen, 0, 280, 600, 120); $g.Dispose(); $pic.Save("$desk/Holiday.png"); $pic.Dispose()
function Spot($n) { Place "desktop icons:" $n }
function Ground($x, $y) { [U]::Class([U]::At($x, $y)) -eq "WapplesDesktop" }
Start-Sleep 2; Shot "00-before"
$list = [U]::DeskList(); "Explorer's list: $list visible $([U]::IsWindowVisible($list))"

$p = Start-Process $Exe -PassThru; Start-Sleep 9; Key 0x1B; Start-Sleep 1; Shot "01-icons"
Check "still running" (-not $p.HasExited)
Check "Explorer's icons are out of sight" (-not [U]::IsWindowVisible([U]::DeskList()))
# Shown names leave out extensions that Windows hides, so look things up under the name that is there
$txt = if ("$(Last-Log 'desktop icons:')" -match "alpha\.txt=") { ".txt" } else { "" }
$png = if ($txt) { ".png" } else { "" }
$all = @(Get-ChildItem $desk, $shared | Where-Object { -not ($_.Attributes -band 2) }).Count
"on disk: $all; on screen: $([U]::Surfaces('Icon')); $(Last-Log 'desktop icons:')"
Check "everything on the desktop has an icon" ([U]::Surfaces("Icon") -eq $all)
$a = Spot "alpha$txt"; $b = Spot "beta$txt"; $x = Spot "Box"; $c = Spot "gamma$txt"; $photo = Spot "Holiday$png"
Check "they start at the top right" ((@($a, $b, $x, $c, $photo) | ForEach-Object { $_[0] } | Measure-Object -Maximum).Maximum -gt $W - 90)
Check "the desktop takes the pointer" ((Ground $a[0] $a[1]) -and (Ground 1300 640))

# ---- Picking and opening
Click $a[0] $a[1]; Start-Sleep -Milliseconds 600; Shot "02-picked"
"in front after a click: $([U]::Class([U]::GetForegroundWindow()))"
Check "a click gives the desktop the keyboard" ([U]::Class([U]::GetForegroundWindow()) -eq "WapplesDesktop")
$r = [int[]]([U]::Bounds("", [U]::GetForegroundWindow()).Split(",")); "the window with the keyboard: $($r -join ',')"
Check "and wallpaper programs cannot take it for one that fills the screen" (($r[2] - $r[0]) * ($r[3] - $r[1]) -lt 100)
Check "the dock and menu bar stay" ([U]::Shown("Dock") -and [U]::Shown("Menu Bar"))
Check "the menu bar says Finder" ((Cell "Finder") -gt 0)
Double $x[0] $x[1]
Check "a folder opens in the Finder" (Until { [U]::Find("WapplesFinder") -ne [IntPtr]::Zero } 12); Start-Sleep 2; Shot "03-folder"
$f = [U]::Find("WapplesFinder"); "opened: '$([U]::Text($f))' $([U]::Frame($f))"
Check "the right folder" ([U]::Text($f) -eq "Box")
Check "the icons stay behind it" ([U]::At(([int[]][U]::Frame($f).Split(","))[0] + 300, ([int[]][U]::Frame($f).Split(","))[1] + 200) -eq $f)
Close-It $f
Double $b[0] $b[1]
Check "a file opens in TextEdit, in place of Notepad" (Until { [U]::Find("WapplesApp.textedit") -ne [IntPtr]::Zero } 10); Start-Sleep 1; Close-It ([U]::Find("WapplesApp.textedit"))

# ---- Changing files. All of it is done by the Finder's process
Click $a[0] $a[1]; Start-Sleep -Milliseconds 300; Key 0x71; Start-Sleep -Milliseconds 700; Shot "04-rename"
Write-Keys "first{ENTER}"
Check "F2 renames" (Until { (Test-Path "$desk/first.txt") -and -not (Test-Path "$desk/alpha.txt") }); Start-Sleep 1
$n = Spot "first$txt"; "was at $($a -join ','), now at $($n -join ',')"
Check "a renamed file stays where it was" ($n[0] -eq $a[0] -and $n[1] -eq $a[1])
Click 1300 640; Start-Sleep -Milliseconds 300; Chord 0x11, 0x10, 0x4E
Check "Ctrl+Shift+N makes a folder" (Until { Test-Path "$desk/untitled folder" }); Start-Sleep 1.5; Shot "05-new-folder"
Write-Keys "Plans{ENTER}"
Check "and its name can be typed at once" (Until { Test-Path "$desk/Plans" }); Start-Sleep 1

# ---- Dragging
$n = Spot "first$txt"; Drag $n[0] $n[1] 1400 420 30; Start-Sleep 1.5; Shot "06-moved"
$m = Spot "first$txt"; "dragged to $($m -join ',')"
Check "an icon goes where it is dragged" ([math]::Abs($m[0] - 1400) -lt 70 -and [math]::Abs($m[1] - 420) -lt 70)
Check "without the file going anywhere" (Test-Path "$desk/first.txt")
$c = Spot "gamma$txt"; $x = Spot "Box"; Drag $c[0] $c[1] $x[0] $x[1] 30
Check "dropped on a folder, a file goes into it" (Until { (Test-Path "$desk/Box/gamma.txt") -and -not (Test-Path "$desk/gamma.txt") })
Start-Sleep 1; $c = Spot "beta$txt"; Click 1300 640; Start-Sleep -Milliseconds 200; Drag ($c[0] - 300) ($c[1] - 40) ($c[0] + 10) ($c[1] + 10) 20 -Hold; Shot "07-box"; [U]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
Start-Sleep -Milliseconds 300; Click 1300 640; Start-Sleep -Milliseconds 200; Click $c[0] $c[1]; Start-Sleep -Milliseconds 300; Key 0x2E
Check "Delete moves to the Trash" (Until { -not (Test-Path "$desk/beta.txt") }); Start-Sleep 1
Chord 0x11, 0x5A; Check "Ctrl+Z brings it back" (Until { Test-Path "$desk/beta.txt" } 12)

# ---- Menus
Click 1300 640 -Right; Start-Sleep 1; Shot "08-menu"
Check "a glass menu for the desktop" ([U]::Shown("Menu"))
$was = [U]::Windows(); Key 0x26; Start-Sleep -Milliseconds 200; Key 0x0D
$ok = Until { [bool](([U]::Windows() | Where-Object { $_ -notin $was }) -match "explorer/|#32768") } 10; Start-Sleep -Milliseconds 500; Shot "09-explorers-menu"
Check "More Options brings up Explorer's own" $ok; Key 0x1B; Start-Sleep -Milliseconds 500; Key 0x1B
$photo = Spot "Holiday$png"; Click $photo[0] $photo[1] -Right; Start-Sleep 1; Shot "10-file-menu"
$was = [U]::Windows(); Key 0x26; Start-Sleep -Milliseconds 200; Key 0x0D; $ok = Until { [U]::Find("#32768") -ne [IntPtr]::Zero } 10; Start-Sleep -Milliseconds 500; Shot "11-full-menu"
Check "and for a file, the full menu" $ok; Key 0x1B; Start-Sleep -Milliseconds 500; Key 0x1B; Start-Sleep -Milliseconds 300
Click $photo[0] $photo[1]; Start-Sleep -Milliseconds 300; Key 0x20; Start-Sleep 2; Shot "12-look"
Check "Space looks at a file" ([U]::Shown("Peek")); Key 0x20; Start-Sleep 1

# ---- Where the icons are in the pile
$np = Start-Process notepad.exe -PassThru; Start-Sleep 3; $nw = Window-Of $np; [U]::MoveWindow($nw, 1300, 200, 600, 600, $true) | Out-Null; Start-Sleep 1
$photo = Spot "Holiday$png"; "Notepad at $([U]::Frame($nw)), a picture at $($photo -join ',')"
Check "a window covers the icons" ([U]::At(1500, 500) -eq $nw)
"before Win+D:`n  $([U]::Pile())"
Chord 0x5B, 0x44; Start-Sleep 2; Shot "13-show-desktop"; "after Win+D:`n  $([U]::Pile())"
Check "Win+D shows them" (Ground $photo[0] $photo[1]); "over the window: $([U]::Class([U]::At(1500, 500)))"
Check "and hides the window" ([U]::At(1500, 500) -ne $nw)
Chord 0x5B, 0x44; Start-Sleep 2; Shot "14-windows-back"
Check "again, and the window is back in front" ([U]::At(1500, 500) -eq $nw)
Stop-Process $np; Start-Sleep 1

# ---- "Show desktop icons", switched off and on the way Explorer's own menu does it
function Toggle-Icons { $r = [IntPtr]::Zero; $v = [U]::DeskView(); [U]::SendMessageTimeout($v, 0x111, [IntPtr]0x7402, $null, 2, 3000, [ref]$r) | Out-Null }
Toggle-Icons; Start-Sleep 1; Click 1300 900; $off = Until { [U]::Surfaces("Icon") -eq 0 } 6; Start-Sleep 1; Shot "14b-icons-off"
Check "switched off in Explorer, ours go as well" ($off -and -not [U]::IsWindowVisible([U]::DeskList()))
Toggle-Icons; Start-Sleep 1; Click 1300 900; Check "and come back when it is on again" (Until { [U]::Surfaces("Icon") -gt 0 -and -not [U]::IsWindowVisible([U]::DeskList()) } 8); Start-Sleep 1

# ---- Something new from elsewhere, and Explorer starting afresh
"new" | Set-Content "$desk/arrived.txt"
Check "a new file turns up by itself" (Until { "$(Last-Log 'desktop icons:')" -match "arrived" } 6)
Move-To 960 300; Start-Sleep 5; $b0 = By-Thread $p; $c0 = Spent $p; Start-Sleep 10; $t = Since $p $c0
"idle: $t ms CPU in 10 s; by thread: $(Who-Since $p $b0); $(Memory $p)"; Check "idle CPU under 0.5% of a core" ($t -lt 50)
# A file that never stops growing, as a download does, and one that turns up meanwhile
$b0 = By-Thread $p; $c0 = Spent $p; $late = $false
foreach ($i in 1..120) { [IO.File]::AppendAllText("$desk/growing.log", "line $i`n"); if ($i -eq 50) { "late" | Set-Content "$desk/latecomer.txt" }; if ($i -eq 110) { $late = "$(Last-Log 'desktop icons:')" -match "latecomer" }; Start-Sleep -Milliseconds 75 }
$t = Since $p $c0; "with a file being written: $t ms CPU in 10 s; by thread: $(Who-Since $p $b0)"
Check "a file being written costs under 10% of a core" ($t -lt 1000); Check "and does not hold up the others" $late
Remove-Item "$desk/growing.log", "$desk/latecomer.txt"; Start-Sleep 4

# ---- Widgets of other programs, which icons make room for if that is wanted. This one looks like a gadget
@"
using System; using System.Drawing; using System.Windows.Forms;
class Gadget : Form {
  protected override CreateParams CreateParams { get { var p = base.CreateParams; p.ExStyle |= 0x80; return p; } }
  [STAThread] static void Main(string[] a) {
    var f = new Gadget(); f.FormBorderStyle = FormBorderStyle.None; f.ShowInTaskbar = false; f.StartPosition = FormStartPosition.Manual; f.Opacity = 0.9; f.BackColor = Color.DarkSlateBlue;
    f.Bounds = new Rectangle(int.Parse(a[0]), int.Parse(a[1]), int.Parse(a[2]), int.Parse(a[3])); Application.Run(f);
  }
}
"@ | Set-Content "$env:TEMP\gadget.cs"
powershell.exe -NoProfile -Command "Add-Type -TypeDefinition (Get-Content '$env:TEMP\gadget.cs' -Raw) -ReferencedAssemblies System.Windows.Forms, System.Drawing -OutputAssembly '$env:TEMP\sidebar.exe' -OutputType WindowsApplication"
function Layout { "$(Last-Log 'desktop icons:')" -replace "^.*icons: " }
function Under($r) { @([regex]::Matches((Layout), "=(-?\d+),(-?\d+)") | Where-Object { $x = [int]$_.Groups[1].Value; $y = [int]$_.Groups[2].Value; $x + 32 -gt $r[0] -and $x - 32 -lt $r[2] -and $y + 32 -gt $r[1] -and $y - 32 -lt $r[3] }).Count }
$was = Layout; $r = @(($W - 270), 60, ($W - 10), 480); "before the gadget: $was"
$g = Start-Process "$env:TEMP\sidebar.exe" -ArgumentList $r[0], $r[1], ($r[2] - $r[0]), ($r[3] - $r[1]) -PassThru
Check "there are icons where the gadget goes" ((Under $r) -gt 0); Check "they make room for it" (Until { (Under $r) -eq 0 } 12); "with the gadget: $(Layout)"; Start-Sleep 1; Shot "14c-gadget"
Start-Process $Exe -ArgumentList "--app", "settings", "desktop"; $null = Until { [U]::Find("WapplesApp.settings") -ne [IntPtr]::Zero } 12; Start-Sleep 2
$at = Row "Make room for widgets"; Shot "14d-switch"; Click $at[0] $at[1]
Check "with the switch off, they go back to where they were" (Until { (Layout) -eq $was } 12); Start-Sleep 1; Shot "14e-switched-off"; "with the switch off: $(Layout)"
$j = Get-Content "$env:APPDATA/Wapples/settings.json" -Raw | ConvertFrom-Json; Check "the choice is kept" ($j.desktop.make_room -eq $false)
Click $at[0] $at[1]; Check "switched on again, they make room again" (Until { (Under $r) -eq 0 } 12); Close-Settings
Stop-Process $g; Check "once the gadget has gone, every icon is back in its place" (Until { (Layout) -eq $was } 75); "after the gadget: $(Layout)"

Stop-Process -Name explorer -Force; Start-Sleep 12; if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { Start-Process explorer.exe; Start-Sleep 8 }
Shot "15-new-explorer"
Check "a new Explorer's icons are put away too" (Until { $l = [U]::DeskList(); $l -ne [IntPtr]::Zero -and -not [U]::IsWindowVisible($l) } 15)
$photo = Spot "Holiday$png"; Check "and ours are in front of it" (Until { Ground $photo[0] $photo[1] } 6)

# ---- However it ends, Explorer's icons come back
Stop-Process $p -Force
Check "after a crash, Explorer's icons come back" (Until { [U]::IsWindowVisible([U]::DeskList()) } 15); Start-Sleep 1; Shot "16-after-crash"
$p = Start-Process $Exe -PassThru; Start-Sleep 8; $m2 = Spot "first$txt"; "first is at $($m2 -join ',')"
Check "places are remembered" ($m2[0] -eq $m[0] -and $m2[1] -eq $m[1])
& $Exe --quit; Check "it quits" (Until { $p.HasExited } 10); Start-Sleep 1; Shot "17-after"
Check "and they come back after quitting" ([U]::IsWindowVisible([U]::DeskList()))
Check "nothing is left behind" ([U]::Surfaces("Icon") -eq 0 -and [U]::Find("WapplesDesktop") -eq [IntPtr]::Zero)
Finish
if ($script:fail) { exit 1 }
