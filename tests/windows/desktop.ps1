# Runs Wapples on a real Windows desktop: drives it, takes screenshots, measures idle cost,
# and checks that the taskbar comes back after a clean quit and after a forced kill.
param([string]$Exe, [string]$Out = "shots")
$ErrorActionPreference = "Continue"
New-Item -ItemType Directory -Force $Out | Out-Null
$Exe = (Resolve-Path $Exe).Path
Start-Transcript -Path "$Out/transcript.txt" | Out-Null

Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public static class U {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int d, IntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte sc, uint f, IntPtr e);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string t);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int hh, bool r);
  [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint a, uint b, ref RECT r, uint c);
  [DllImport("user32.dll", EntryPoint="SystemParametersInfoW")] public static extern bool SpiSet(uint a, uint b, IntPtr v, uint c);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageTimeout(IntPtr h, uint m, IntPtr w, string l, uint f, uint t, out IntPtr r);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int n);
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out RECT r, int cb);
  [DllImport("shell32.dll")] public static extern IntPtr SHAppBarMessage(uint m, ref ABD d);
  [StructLayout(LayoutKind.Sequential)] public struct ABD { public int cb; public IntPtr hWnd; public uint cbk; public uint edge; public RECT rc; public IntPtr lp; }
  public struct RECT { public int L, T, R, B; }
  static ABD Abd(IntPtr h, uint e, int l, int t, int r, int b) { ABD d = new ABD(); d.cb = Marshal.SizeOf(typeof(ABD)); d.hWnd = h; d.edge = e; d.cbk = 0x8005; d.rc.L = l; d.rc.T = t; d.rc.R = r; d.rc.B = b; return d; }
  // A strip on the left edge, as another dock or toolbar would ask for.
  public static string LeftBar(IntPtr h, int w, int sh) { ABD d = Abd(h, 0, 0, 0, w, sh); SHAppBarMessage(0, ref d); d = Abd(h, 0, 0, 0, w, sh); SHAppBarMessage(2, ref d); SHAppBarMessage(3, ref d); return d.rc.L + "," + d.rc.T + "," + d.rc.R + "," + d.rc.B; }
  public static void Remove(IntPtr h) { ABD d = Abd(h, 0, 0, 0, 0, 0); SHAppBarMessage(1, ref d); }
  public static string TaskbarPos() { ABD d = Abd(IntPtr.Zero, 9, 0, 0, 0, 0); SHAppBarMessage(5, ref d); return d.edge + ":" + d.rc.L + "," + d.rc.T + "," + d.rc.R + "," + d.rc.B; }
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [StructLayout(LayoutKind.Sequential)] public struct NII { public int cb; public IntPtr hWnd; public uint id; public Guid g; }
  [DllImport("shell32.dll")] public static extern int Shell_NotifyIconGetRect(ref NII i, out RECT r);
  public static int[] TrayAt(IntPtr h, uint id) { NII n = new NII(); n.cb = Marshal.SizeOf(typeof(NII)); n.hWnd = h; n.id = id; RECT r; int hr = Shell_NotifyIconGetRect(ref n, out r); return new[] { hr, (r.L + r.R) / 2, (r.T + r.B) / 2 }; }
  public static string Frame(IntPtr h) { RECT r; DwmGetWindowAttribute(h, 9, out r, 16); return r.L + "," + r.T + "," + r.R + "," + r.B; }
  public static bool Taskbar() {
    IntPtr h = IntPtr.Zero;
    while ((h = FindWindowEx(IntPtr.Zero, h, "Shell_TrayWnd", null)) != IntPtr.Zero) {
      uint pid; GetWindowThreadProcessId(h, out pid);
      if (System.Diagnostics.Process.GetProcessById((int)pid).ProcessName.ToLower() == "explorer") return IsWindowVisible(h);
    }
    return false;
  }
  public static string Work() { RECT r = new RECT(); SystemParametersInfo(0x30, 0, ref r, 0); return r.L + "," + r.T + "," + r.R + "," + r.B; }
}
"@
[U]::SetProcessDPIAware() | Out-Null
try { Set-DisplayResolution -Width 1920 -Height 1080 -Force -ErrorAction Stop } catch { "resolution: $_" }
# Server editions ship with animations off; a desktop PC has them on.
[U]::SpiSet(0x1043, 0, [IntPtr]1, 3) | Out-Null
Start-Sleep 1
$b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$W = $b.Width; $H = $b.Height
"screen ${W}x${H}  build $([Environment]::OSVersion.Version)  explorer: $((Get-Process explorer -ErrorAction SilentlyContinue).Count)"

function Shot($n) {
  try {
    $bmp = New-Object System.Drawing.Bitmap $W, $H
    $g = [System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen(0, 0, 0, 0, $bmp.Size); $g.Dispose()
    $bmp.Save("$((Resolve-Path $Out).Path)/$n.png"); $bmp.Dispose()
  } catch { "shot ${n}: $_" }
}
function Move-To($x, $y) { [U]::SetCursorPos($x, $y) | Out-Null; [U]::mouse_event(1, 0, 0, 0, [IntPtr]::Zero) }
function Click($x, $y, [switch]$Right) {
  Move-To $x $y; Start-Sleep -Milliseconds 80
  if ($Right) { [U]::mouse_event(8, 0, 0, 0, [IntPtr]::Zero); [U]::mouse_event(16, 0, 0, 0, [IntPtr]::Zero) }
  else { [U]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); [U]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero) }
}
function Key($vk) { [U]::keybd_event($vk, 0, 0, [IntPtr]::Zero); [U]::keybd_event($vk, 0, 2, [IntPtr]::Zero) }
$script:fail = 0
function Check($what, $ok) { if ($ok) { "PASS  $what" } else { "FAIL  $what"; $script:fail++ } }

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
$env:WAPPLES_VERBOSE = "1"
$env:WAPPLES_LIVE_PNG = "$((Resolve-Path $Out).Path)/15c-live-dock.png"
$p = Start-Process $Exe -PassThru
Start-Sleep 7
Check "still running after start" (-not $p.HasExited)
Shot "01-desktop"
Key 0x1B; Start-Sleep -Milliseconds 600
Check "taskbar hidden" (-not [U]::Taskbar())
"work area now: $([U]::Work())"
Check "both edges reserved" ([U]::Work() -eq "0,30,$W,$($H - 81)")
$form = New-Object System.Windows.Forms.Form; $fh = $form.Handle
$strip = [U]::LeftBar($fh, 120, $H); Start-Sleep 1; [System.Windows.Forms.Application]::DoEvents()
"another program's bar: got $strip, work area $([U]::Work()), taskbar reported at $([U]::TaskbarPos())"
Check "another program can reserve an edge" ([U]::Work() -eq "120,30,$W,$($H - 81)")
Check "its answer comes back" ($strip.StartsWith("0,") -and $strip -like "*,120,*")
Check "programs are pointed at the menu bar" ([U]::TaskbarPos() -eq "1:0,0,$W,30")
[U]::Remove($fh); Start-Sleep 1
Check "and give it back" ([U]::Work() -eq "0,30,$W,$($H - 81)")

# Idle cost
Move-To ([int]($W / 2)) ([int]($H / 2)); Start-Sleep 3
$p.Refresh(); $c0 = $p.TotalProcessorTime; Start-Sleep 10; $p.Refresh(); $c1 = $p.TotalProcessorTime
"idle: $([math]::Round(($c1 - $c0).TotalMilliseconds, 1)) ms CPU in 10 s; private $([math]::Round($p.PrivateMemorySize64 / 1MB, 1)) MB; working set $([math]::Round($p.WorkingSet64 / 1MB, 1)) MB; threads $($p.Threads.Count); handles $($p.HandleCount)"
Check "idle CPU under 0.5% of a core" (($c1 - $c0).TotalMilliseconds -lt 50)

# ---- Does it behave? Outcomes, not pixels.
function Slot($name) {
  $l = Get-Content "$env:LOCALAPPDATA/Wapples/wapples.log" | Select-String "dock slots:" | Select-Object -Last 1
  if ("$l" -match "(?:slots: |; )$([regex]::Escape($name))=(\d+)") { [int]$Matches[1] } else { "slot not found: $name in $l"; 0 }
}
$np = $apps[2]; $np.Refresh(); $nh = $np.MainWindowHandle; [U]::SetForegroundWindow($nh) | Out-Null; Start-Sleep 1
Click (Slot "Notepad") ($H - 40); Start-Sleep 1
Check "dock: clicking the active app minimises it" ([U]::IsIconic($nh))
Move-To 960 500; Start-Sleep 1; Click (Slot "Notepad") ($H - 40); Start-Sleep 1
Check "dock: clicking again brings it back" ((-not [U]::IsIconic($nh)) -and [U]::GetForegroundWindow() -eq $nh)
Move-To 960 500; Start-Sleep 1

# The amber bead is a picture; the click must reach the real button under it (centred 115.5 px from the edge)
$f = [U]::Frame($nh).Split(","); Click ([int]$f[2] - 115) ([int]$f[1] + 15); Start-Sleep 1
Check "beads: a click reaches the real minimise button" ([U]::IsIconic($nh))
[U]::ShowWindow($nh, 9) | Out-Null; [U]::SetForegroundWindow($nh) | Out-Null; Start-Sleep 1

# Window menu > Left Half, by keyboard: open the menu with the mouse, then walk down to it
$bar = Get-Content "$env:LOCALAPPDATA/Wapples/wapples.log" | Select-String "bar cells:" | Select-Object -Last 1
if ("$bar" -match "Window=(\d+)") { Click ([int]$Matches[1]) 14; Start-Sleep 1; foreach ($i in 1..5) { Key 0x28; Start-Sleep -Milliseconds 60 }; Key 0x0D; Start-Sleep 1 }
"after Left Half: $([U]::Frame($nh))"
Check "menu bar: Window > Left Half" ([U]::Frame($nh) -eq "0,30,$($W / 2),$($H - 81)")
[U]::MoveWindow($nh, 680, 300, 900, 560, $true) | Out-Null

# A command from the app's own menu, run through ours: Character Map has none, Registry Editor has File > Exit
$rg = Start-Process regedit.exe "/m" -PassThru; Start-Sleep 2; $rg.Refresh(); [U]::SetForegroundWindow($rg.MainWindowHandle) | Out-Null; Start-Sleep 1
$bar = Get-Content "$env:LOCALAPPDATA/Wapples/wapples.log" | Select-String "bar cells:" | Select-Object -Last 1
if ("$bar" -match "File=(\d+)") { Click ([int]$Matches[1]) 14; Start-Sleep 1; Shot "02a-native-menu"; Key 0x26; Start-Sleep -Milliseconds 100; Key 0x0D; Start-Sleep 2 }
$rg.Refresh(); Check "menu bar: the app's own File > Exit works" $rg.HasExited

# Search launches what it finds
Get-Process winver -ErrorAction SilentlyContinue | Stop-Process -Force
Get-Process charmap -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
& $Exe --search | Out-Null; Start-Sleep 1; [System.Windows.Forms.SendKeys]::SendWait("character map"); Start-Sleep 1; Key 0x0D; Start-Sleep 3
Check "search: Enter launches an app" ($null -ne (Get-Process charmap -ErrorAction SilentlyContinue))

# A tray icon from another program: found, and clickable
$ni = New-Object System.Windows.Forms.NotifyIcon; $ni.Icon = [System.Drawing.SystemIcons]::Information; $ni.Text = "Tray test"
$script:clicks = 0; $ni.add_MouseClick({ $script:clicks++ }); $ni.Visible = $true
foreach ($i in 1..10) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100 }
$bf = [System.Reflection.BindingFlags]"NonPublic,Instance"; $fw = $ni.GetType().GetFields($bf) | Where-Object Name -match "^_?window$"; $fi = $ni.GetType().GetFields($bf) | Where-Object Name -match "^_?id$"
$at = [U]::TrayAt($fw.GetValue($ni).Handle, [uint32]$fi.GetValue($ni)); "tray icon at $($at -join ',')"
Check "tray: programs can find their icon" ($at[0] -eq 0 -and $at[2] -lt 30)
if ($at[0] -eq 0) { Click $at[1] $at[2] }
foreach ($i in 1..10) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100 }
Check "tray: a click reaches the program" ($script:clicks -gt 0)
$ni.Dispose(); Move-To 960 500; Start-Sleep 1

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
& $Exe --settings | Out-Null; Start-Sleep 1.5; Shot "11-settings"; Key 0x1B; Start-Sleep -Milliseconds 500

# Hover a running app for live previews
Move-To $cx ($H - 40); Start-Sleep -Milliseconds 200
Get-Content "$env:LOCALAPPDATA/Wapples/wapples.log" -ErrorAction SilentlyContinue | Select-String "slot" | Select-Object -Last 1
foreach ($dx in 90, 110, 124, 130) { Move-To ($cx + $dx) ($H - 40); Start-Sleep -Milliseconds 70 }
Start-Sleep 1.6; Shot "12-previews"; Move-To ([int]($W / 2)) 400; Start-Sleep 1

# Peek at a file selected in File Explorer
$t = "$env:USERPROFILE\Documents\peek-test"; New-Item -ItemType Directory -Force $t | Out-Null
"Second file" | Set-Content "$t/second.txt"
"Peek test`r`n`r`nThis file is selected in File Explorer, and Space shows what is inside." | Set-Content "$t/notes.txt"
Start-Process explorer.exe "/select,`"$t\notes.txt`""; Start-Sleep 4
Key 0x20; Start-Sleep 1.5; Shot "13-peek"; Key 0x28; Start-Sleep 1.2; Shot "13b-peek-next"
function Peeked { (Get-Content "$env:LOCALAPPDATA/Wapples/wapples.log" | Select-String " peek: " | ForEach-Object { ("$_" -split "peek: ")[1] }) -join "," }
Check "peek: shows the file, then follows the arrow keys" ((Peeked) -eq "notes.txt,second.txt"); "peeked at: $(Peeked)"
Key 0x1B; Start-Sleep -Milliseconds 500
$p.Refresh(); Check "still running after a tour" (-not $p.HasExited)
if (-not $p.HasExited) { "after tour: private $([math]::Round($p.PrivateMemorySize64 / 1MB, 1)) MB; working set $([math]::Round($p.WorkingSet64 / 1MB, 1)) MB" }

Start-Sleep 2; Shot "14-explorer"

# A maximised window belongs between the bar and the dock
$n = $apps[2]; $n.Refresh(); [U]::SetForegroundWindow($n.MainWindowHandle) | Out-Null; [U]::ShowWindow($n.MainWindowHandle, 3) | Out-Null; Start-Sleep 2
"maximised: $([U]::Frame($n.MainWindowHandle))"
Check "maximised windows leave room" ([U]::Frame($n.MainWindowHandle) -eq "0,30,$W,$($H - 81)")
Shot "15-maximised"; [U]::ShowWindow($n.MainWindowHandle, 9) | Out-Null

# A window under the dock, which switches the glass to live screen content where that is supported
[U]::MoveWindow($n.MainWindowHandle, 620, 560, 760, 480, $true) | Out-Null; Start-Sleep 2; Shot "15b-under-dock"
# Notepad is pale and the wallpaper is deep blue, so the upper part of the glass says which one it shows
function Glass { $i = [System.Drawing.Bitmap]::FromFile($env:WAPPLES_LIVE_PNG); $c = $i.GetPixel([int]($i.Width / 2), 90); $i.Dispose(); "$($c.R),$($c.G),$($c.B)"; }
$g1 = Glass; "live glass over a pale window: $g1"
Check "live glass shows the window beneath" ([int]$g1.Split(",")[0] -gt 215)
[U]::MoveWindow($n.MainWindowHandle, 620, 420, 760, 480, $true) | Out-Null; Start-Sleep -Milliseconds 450
[U]::MoveWindow($n.MainWindowHandle, 620, 620, 760, 380, $true) | Out-Null; Start-Sleep 1
$p.Refresh(); $c0 = $p.TotalProcessorTime; Start-Sleep 5; $p.Refresh()
"live but still: $([math]::Round(($p.TotalProcessorTime - $c0).TotalMilliseconds, 1)) ms CPU in 5 s"
Check "live glass rests when nothing moves" (($p.TotalProcessorTime - $c0).TotalMilliseconds -lt 250)
[U]::MoveWindow($n.MainWindowHandle, 680, 300, 760, 480, $true) | Out-Null; Start-Sleep 2; Shot "15d-dock-back"

# Dark mode, switched the way Windows Settings does it
$k = "HKCU:/Software/Microsoft/Windows/CurrentVersion/Themes/Personalize"
Set-ItemProperty $k AppsUseLightTheme 0; Set-ItemProperty $k SystemUsesLightTheme 0
$o = [IntPtr]::Zero; [U]::SendMessageTimeout([IntPtr]0xffff, 0x1A, [IntPtr]::Zero, "ImmersiveColorSet", 2, 500, [ref]$o) | Out-Null
Start-Sleep 2; & $Exe --control | Out-Null; Start-Sleep 1.5; Shot "16-dark"; Key 0x1B; Start-Sleep -Milliseconds 500
$p.Refresh(); if (-not $p.HasExited) { "at the end: private $([math]::Round($p.PrivateMemorySize64 / 1MB, 1)) MB; working set $([math]::Round($p.WorkingSet64 / 1MB, 1)) MB; handles $($p.HandleCount)" }

# Clean quit
& $Exe --quit | Out-Null; Start-Sleep 3
Check "exits when asked" $p.HasExited
Check "taskbar back after quit" ([U]::Taskbar() -eq $tb0)
"work area after quit: $([U]::Work())"
Check "work area back after quit" ([U]::Work() -eq $work0)
Shot "17-after-quit"

# Second run: light mode, a built-in wallpaper, and a tidy desktop
Set-ItemProperty $k AppsUseLightTheme 1; Set-ItemProperty $k SystemUsesLightTheme 1
$o = [IntPtr]::Zero; [U]::SendMessageTimeout([IntPtr]0xffff, 0x1A, [IntPtr]::Zero, "ImmersiveColorSet", 2, 500, [ref]$o) | Out-Null
foreach ($pr in Get-Process | Where-Object { $_.MainWindowHandle -ne 0 -and $_.ProcessName -notin "explorer", "notepad", "wapples" }) { [U]::ShowWindow($pr.MainWindowHandle, 6) | Out-Null }
$sf = "$env:APPDATA/Wapples/settings.json"; $j = Get-Content $sf -Raw | ConvertFrom-Json
$j.wallpaper.theme = "orchard"; $j | ConvertTo-Json -Depth 8 | Set-Content $sf -Encoding utf8

# Forced kill: only the guardian can put things right
$p = Start-Process $Exe -PassThru; Start-Sleep 7
$n.Refresh(); [U]::MoveWindow($n.MainWindowHandle, 1130, 430, 770, 565, $true) | Out-Null
$x = [U]::FindWindowEx([IntPtr]::Zero, [IntPtr]::Zero, "CabinetWClass", $null); [U]::MoveWindow($x, 170, 90, 1010, 620, $true) | Out-Null; [U]::SetForegroundWindow($x) | Out-Null
Start-Sleep 2; foreach ($dx in 150, 90, 40, 6) { Move-To ($cx - $dx) ($H - 40); Start-Sleep -Milliseconds 70 }
Start-Sleep -Milliseconds 330; Shot "18-wallpaper"; Move-To 900 300; Start-Sleep 1
Check "taskbar hidden again" (-not [U]::Taskbar())
Stop-Process -Id $p.Id -Force; Start-Sleep 3
Check "taskbar back after a crash" ([U]::Taskbar() -eq $tb0)
Shot "19-after-kill"

Copy-Item "$env:LOCALAPPDATA/Wapples/wapples.log" $Out -ErrorAction SilentlyContinue
Copy-Item "$env:APPDATA/Wapples/settings.json" $Out -ErrorAction SilentlyContinue
$apps | ForEach-Object { try { $_ | Stop-Process -Force } catch {} }
"---- log"; Get-Content "$Out/wapples.log" -ErrorAction SilentlyContinue
"$($script:fail) failed"
Stop-Transcript | Out-Null

# Screenshots also go into the log, so a run can be reviewed without downloading anything.
$jpg = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object MimeType -eq "image/jpeg"
$q = New-Object System.Drawing.Imaging.EncoderParameters 1
$q.Param[0] = New-Object System.Drawing.Imaging.EncoderParameter ([System.Drawing.Imaging.Encoder]::Quality), 72L
foreach ($f in Get-ChildItem "$Out/*.png" | Sort-Object Name) {
  $i = [System.Drawing.Image]::FromFile($f.FullName); $m = New-Object System.IO.MemoryStream
  $i.Save($m, $jpg, $q); $i.Dispose()
  $s = [Convert]::ToBase64String($m.ToArray())
  "@@IMG $($f.BaseName)"
  for ($o = 0; $o -lt $s.Length; $o += 6000) { "@@ " + $s.Substring($o, [Math]::Min(6000, $s.Length - $o)) }
}
exit $script:fail
