# Checks that Windows itself keeps working with Wapples running. The second half repeats the essentials
# without administrator rights, in a shell restarted as a standard user: test machines run elevated.
param([string]$Exe, [string]$Out = "shots")
$began = Get-Date
. "$PSScriptRoot/lib.ps1"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -TypeDefinition @"
using System; using System.Runtime.InteropServices; using System.Text;
public static class User {
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool SaferCreateLevel(uint scope, uint level, uint open, out IntPtr h, IntPtr r);
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool SaferComputeTokenFromLevel(IntPtr level, IntPtr tok, out IntPtr res, uint flags, IntPtr r);
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool SetTokenInformation(IntPtr tok, int cls, ref LABEL l, int len);
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool GetTokenInformation(IntPtr tok, int cls, IntPtr p, int len, out int need);
  [DllImport("advapi32.dll", SetLastError=true)] static extern bool OpenProcessToken(IntPtr p, uint access, out IntPtr tok);
  [DllImport("advapi32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern bool ConvertStringSidToSid(string s, out IntPtr sid);
  [DllImport("advapi32.dll")] static extern IntPtr GetSidSubAuthority(IntPtr sid, uint i);
  [DllImport("advapi32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern bool CreateProcessAsUser(IntPtr tok, string app, StringBuilder cmd, IntPtr a, IntPtr b, bool inherit, uint flags, IntPtr env, string dir, ref SI si, out PI pi);
  [StructLayout(LayoutKind.Sequential)] struct LABEL { public IntPtr Sid; public uint Attr; }
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] struct SI { public int cb; public string a, desktop, title; public int x, y, w, h, cx, cy, fill, flags; public short show, r2; public IntPtr r3, i, o, e; }
  [StructLayout(LayoutKind.Sequential)] struct PI { public IntPtr proc, thread; public int pid, tid; }
  static void Ok(bool b, string what) { if (!b) throw new Exception(what + ": " + Marshal.GetLastWin32Error()); }
  // Start a program with a standard user's rights.
  public static int Start(string cmd) {
    IntPtr level, tok, sid; SI si = new SI(); PI pi;
    Ok(SaferCreateLevel(2, 0x20000, 1, out level, IntPtr.Zero), "level");
    Ok(SaferComputeTokenFromLevel(level, IntPtr.Zero, out tok, 0, IntPtr.Zero), "token");
    Ok(ConvertStringSidToSid("S-1-16-8192", out sid), "sid");
    LABEL l = new LABEL(); l.Sid = sid; l.Attr = 0x20;
    Ok(SetTokenInformation(tok, 25, ref l, Marshal.SizeOf(typeof(LABEL)) + 12), "integrity");
    si.cb = Marshal.SizeOf(typeof(SI)); si.desktop = "winsta0\\default";
    Ok(CreateProcessAsUser(tok, null, new StringBuilder(cmd), IntPtr.Zero, IntPtr.Zero, false, 0, IntPtr.Zero, null, ref si, out pi), "start " + cmd);
    return pi.pid;
  }
  // 8192 is a standard user's, 12288 an administrator's.
  public static int Level(int pid) {
    IntPtr tok; int n; Ok(OpenProcessToken(System.Diagnostics.Process.GetProcessById(pid).Handle, 8, out tok), "open token");
    IntPtr p = Marshal.AllocHGlobal(256); Ok(GetTokenInformation(tok, 25, p, 256, out n), "read token");
    return Marshal.ReadInt32(GetSidSubAuthority(Marshal.ReadIntPtr(p), 0));
  }
}
[ComImport, Guid("B92B56A9-8B55-4E14-9A89-0199BBB6F93B"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IDesktopWallpaper {
  void SetWallpaper([MarshalAs(UnmanagedType.LPWStr)] string m, [MarshalAs(UnmanagedType.LPWStr)] string w);
  [return: MarshalAs(UnmanagedType.LPWStr)] string GetWallpaper([MarshalAs(UnmanagedType.LPWStr)] string m);
  [return: MarshalAs(UnmanagedType.LPWStr)] string GetMonitorDevicePathAt(uint i);
  uint GetMonitorDevicePathCount();
  U_RECT GetMonitorRECT([MarshalAs(UnmanagedType.LPWStr)] string m);
  void SetBackgroundColor(uint c);
  uint GetBackgroundColor();
  void SetPosition(int p);
  int GetPosition();
  void SetSlideshow([MarshalAs(UnmanagedType.Interface)] object items);
  [return: MarshalAs(UnmanagedType.Interface)] object GetSlideshow();
  void SetSlideshowOptions(int o, uint ms);
  void GetSlideshowOptions(out int o, out uint ms);
  void AdvanceSlideshow([MarshalAs(UnmanagedType.LPWStr)] string m, int d);
  int GetStatus();
}
public struct U_RECT { public int L, T, R, B; }
public static class Desktop {
  [DllImport("shell32.dll", CharSet=CharSet.Unicode, PreserveSig=false)] static extern void SHCreateItemFromParsingName(string n, IntPtr bc, ref Guid iid, [MarshalAs(UnmanagedType.Interface)] out object o);
  [DllImport("shell32.dll", PreserveSig=false)] static extern void SHCreateShellItemArrayFromShellItem([MarshalAs(UnmanagedType.Interface)] object item, ref Guid iid, [MarshalAs(UnmanagedType.Interface)] out object o);
  static IDesktopWallpaper W() { return (IDesktopWallpaper)Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("C2CF3110-460E-4fc1-B9D0-8A1C0C9CC4BD"))); }
  public static void Slides(string folder, uint ms) {
    Guid item = new Guid("43826d1e-e718-42ee-bc55-a1e261c37bfe"), arr = new Guid("b63ea76d-1f85-456f-a19c-48159efa858b"); object o, a;
    SHCreateItemFromParsingName(folder, IntPtr.Zero, ref item, out o); SHCreateShellItemArrayFromShellItem(o, ref arr, out a);
    var w = W(); w.SetSlideshow(a); w.SetSlideshowOptions(1, ms);
  }
  public static void Position(int p) { W().SetPosition(p); }
  public static string Describe() { var w = W(); int o; uint ms; w.GetSlideshowOptions(out o, out ms); string p; try { p = w.GetWallpaper(null); } catch { p = "?"; } return "status " + w.GetStatus() + ", position " + w.GetPosition() + ", shuffle " + o + ", every " + ms + " ms, picture " + p; }
}
"@

$work0 = [U]::Work(); $tb0 = [U]::Taskbar(); $script:asUser = $false
"rights: this script $([User]::Level($PID)); taskbar visible before: $tb0  work area: $work0"
# With this script's own rights in the first half, and a standard user's in the second.
function Start-App($file, $arguments) {
  if ($script:asUser) { return Get-Process -Id ([User]::Start("`"$file`" $arguments")) }
  if ($arguments) { Start-Process $file $arguments -PassThru } else { Start-Process $file -PassThru }
}
function Start-Wapples { $q = Start-App $Exe; Start-Sleep 7; $q }
function Stop-Wapples { & $Exe --quit | Out-Null; foreach ($i in 1..40) { Start-Sleep -Milliseconds 250; if ($script:p.HasExited) { break } }; Start-Sleep 2 }
function Write-Settings($j) { New-Item -ItemType Directory -Force "$env:APPDATA/Wapples" | Out-Null; $j | ConvertTo-Json -Depth 8 | Set-Content "$env:APPDATA/Wapples/settings.json" -Encoding utf8 }

# ---- The user's own wallpaper survives trying one of ours
$walls = "$env:USERPROFILE\Pictures\walls"; New-Item -ItemType Directory -Force $walls | Out-Null
foreach ($c in @("rust", 190, 70, 40), @("teal", 20, 130, 120)) {
  $bmp = New-Object System.Drawing.Bitmap 800, 600; $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.Clear([System.Drawing.Color]::FromArgb($c[1], $c[2], $c[3])); $g.Dispose(); $bmp.Save("$walls\$($c[0]).jpg", [System.Drawing.Imaging.ImageFormat]::Jpeg); $bmp.Dispose()
}
function Near($a, $b) { $x = $a.Split(","); $y = $b.Split(","); (0..2 | Where-Object { [math]::Abs([int]$x[$_] - [int]$y[$_]) -gt 12 }).Count -eq 0 }
# Set the way File Explorer's "Set as desktop background" does
(New-Object -ComObject Shell.Application).NameSpace($walls).ParseName("rust.jpg").InvokeVerb("setdesktopwallpaper"); Start-Sleep 4
$before = Pixel 1500 500; "set from File Explorer: $([U]::Wallpaper()); $([Desktop]::Describe()); colour $before"
Write-Settings @{ welcomed = $true; wallpaper = @{ theme = "lagoon" } }
$p = Start-Wapples
"with ours: $([U]::Wallpaper()); colour $(Pixel 1500 500)"
Check "wallpaper: a built-in one can be used" (-not (Near (Pixel 1500 500) $before))
Shot "20-wallpaper"
Stop-Wapples; Start-Sleep 2
"put back: $([U]::Wallpaper()); $([Desktop]::Describe()); colour $(Pixel 1500 500)"
Check "wallpaper: a picture set from File Explorer comes back" (Near (Pixel 1500 500) $before)

[Desktop]::Slides($walls, 86400000); [Desktop]::Position(3); Start-Sleep 4
$slides = [Desktop]::Describe(); "slide show: $slides"
$p = Start-Wapples; "with ours: $([Desktop]::Describe())"
Stop-Wapples; Start-Sleep 2
"put back: $([Desktop]::Describe()); colour $(Pixel 1500 500)"
$same = { param($s) ($s -split ", picture")[0] }
Check "wallpaper: a slide show comes back" ((& $same ([Desktop]::Describe())) -eq (& $same $slides))
[U]::SpiSet(0x14, 0, [IntPtr]::Zero, 3) | Out-Null

# ---- First run, as a new user meets it
Remove-Item "$env:APPDATA/Wapples/settings.json" -ErrorAction SilentlyContinue
$np = Start-App "notepad.exe"; Start-Sleep 2; $np.Refresh(); $nh = $np.MainWindowHandle
[U]::MoveWindow($nh, 420, 220, 1000, 600, $true) | Out-Null
# What hovering over the maximise button brings up. Asked first without Wapples, as the thing to compare with
Set-ItemProperty "HKCU:/Software/Microsoft/Windows/CurrentVersion/Explorer/Advanced" EnableSnapAssistFlyout 1
function Snap-Flyout($file) {
  [U]::SetForegroundWindow($nh) | Out-Null; Move-To 960 700; Start-Sleep 1; $was = [U]::Windows()
  $f = [U]::Frame($nh).Split(","); foreach ($dx in 75, 72, 70, 69) { Move-To ([int]$f[2] - $dx) ([int]$f[1] + 15); Start-Sleep -Milliseconds 60 }
  Start-Sleep 2; Shot $file; $new = [U]::Windows() | Where-Object { $_ -notin $was -and $_ -like "explorer/*" }
  Move-To 960 900; Start-Sleep 1; $new -join ", "
}
$plain = Snap-Flyout "21a-snap-without"; "snap layouts without Wapples: $plain"
$p = Start-Wapples
function Login { (Get-ItemProperty "HKCU:/Software/Microsoft/Windows/CurrentVersion/Run" -ErrorAction SilentlyContinue).Wapples }
Click 1293 723; Start-Sleep 1; "open at login: $(Login)"
Check "open at login can be turned on" ("$(Login)" -like "*wapples.exe*")
Click 1293 723; Start-Sleep 1
Check "and off" (-not (Login))
Key 0x1B; Start-Sleep 1

# ---- Windows' own keys and panels
function Front { $h1 = [U]::GetForegroundWindow(); "$([U]::Owner($h1)) / $([U]::Class($h1)) / $([U]::Text($h1))" }
function Panel($name, [int[]]$keys, $file, $expect) {
  [U]::SetForegroundWindow($nh) | Out-Null; Start-Sleep -Milliseconds 700
  Chord $keys; Start-Sleep 2.5; Shot $file; $f = Front; "${name}: $f"
  Check "Windows: $name" ($f -match $expect)
  Key 0x1B; Start-Sleep 1
}
Panel "the Windows key opens Start" @(0x5B) "21-start" "StartMenu|SearchHost|SearchApp|ShellHost"
Panel "Win+Tab opens Task View" @(0x5B, 0x09) "22-task-view" "XamlExplorerHostIslandWindow|MultitaskingView|Task View"
Panel "Win+A opens quick settings" @(0x5B, 0x41) "23-quick-settings" "ShellExperienceHost|ShellHost|ControlCenter"
$eleven = [Environment]::OSVersion.Version.Build -ge 22000
if ($eleven) { Panel "Win+N opens notifications" @(0x5B, 0x4E) "24-notifications" "ShellExperienceHost|ShellHost" }

$with = Snap-Flyout "25-snap-hover"; "snap layouts with Wapples: $with"
Check "Windows: Snap Layouts open from the maximise bead" ([bool]$with -eq [bool]$plain)
Chord 0x5B, 0x25; Start-Sleep 1.5; "after Win+Left: $([U]::Frame($nh))"; Shot "26-win-left"
Check "Windows: Win+Left snaps between the bar and the dock" ([U]::Frame($nh) -eq "0,30,$($W / 2),$($H - 81)")
Key 0x1B; Start-Sleep 0.5; [U]::ShowWindow($nh, 9) | Out-Null; [U]::MoveWindow($nh, 420, 220, 1000, 600, $true) | Out-Null
[U]::SetForegroundWindow($nh) | Out-Null; Start-Sleep 0.5; $cm = Start-App "charmap.exe"; Start-Sleep 2; $cm.Refresh(); [U]::SetForegroundWindow($cm.MainWindowHandle) | Out-Null; Start-Sleep 0.5
[U]::keybd_event(0x12, 0, 0, [IntPtr]::Zero); Key 0x09; Start-Sleep 1.2; Shot "27-alt-tab"; [U]::keybd_event(0x12, 0, 2, [IntPtr]::Zero); Start-Sleep 1
"after Alt+Tab: $(Front)"; Check "Windows: Alt+Tab switches" ([U]::GetForegroundWindow() -notin [IntPtr]::Zero, $cm.MainWindowHandle)
Chord 0x5B, 0x44; Start-Sleep 1.5; $d = Front; "after Win+D: $d"; Check "Windows: Win+D shows the desktop" ($d -match "WorkerW|Progman"); Shot "28-desktop"
Chord 0x5B, 0x44; Start-Sleep 1

Test-Tray " after using Start"

# A notification from another program. The WinRT types need Windows PowerShell.
function Old-PowerShell($code) { powershell.exe -NoProfile -OutputFormat Text -EncodedCommand ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes("`$ProgressPreference = 'SilentlyContinue'; $code"))) }
Old-PowerShell @'
$m = [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
$x = [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime]::new()
$x.LoadXml("<toast><visual><binding template='ToastGeneric'><text>Lunch is ready</text><text>From another program</text></binding></visual></toast>")
$t = [Windows.UI.Notifications.ToastNotification, Windows.UI.Notifications, ContentType = WindowsRuntime]::new($x)
$m::CreateToastNotifier("{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe").Show($t)
'@
Start-Sleep 1.5; Shot "29-toast"

# ---- Typing spaces in File Explorer, where Space is also the preview key
$t = "$env:USERPROFILE\Documents\typing"; New-Item -ItemType Directory -Force "$t\sub folder" | Out-Null; "x" | Set-Content "$t\old.txt"; "y" | Set-Content "$t\other.txt"
Start-App "explorer.exe" "/select,`"$t\old.txt`"" | Out-Null; Start-Sleep 4
Key 0x71; Start-Sleep 0.5; [System.Windows.Forms.SendKeys]::SendWait("two words here{ENTER}"); Start-Sleep 1.5
"renamed to: $((Get-ChildItem $t -File).Name -join ', ')"
Check "File Explorer: a new name can contain spaces" (Test-Path "$t\two words here.txt")
[System.Windows.Forms.SendKeys]::SendWait("%d"); Start-Sleep 0.7; [System.Windows.Forms.SendKeys]::SendWait("$t\sub folder{ENTER}"); Start-Sleep 2
$at = (New-Object -ComObject Shell.Application).Windows() | ForEach-Object { $_.LocationURL }; "address: $at"
Check "File Explorer: so can a typed address" ("$at" -like "*sub%20folder*")
[System.Windows.Forms.SendKeys]::SendWait("%{LEFT}"); Start-Sleep 2

# ---- Dropping a file on a dock icon opens it with that app
$x = [U]::Find("CabinetWClass"); [U]::MoveWindow($x, 100, 120, 1000, 600, $true) | Out-Null; Start-Sleep 1
$ae = [System.Windows.Automation.AutomationElement]; $q = New-Object System.Windows.Automation.PropertyCondition $ae::NameProperty, "two words here"
$q2 = New-Object System.Windows.Automation.PropertyCondition $ae::NameProperty, "two words here.txt"
$el = $ae::FromHandle($x).FindFirst("Descendants", (New-Object System.Windows.Automation.OrCondition $q, $q2))
if ($el) {
  $r = $el.Current.BoundingRectangle; "file at $r"; $fx = [int]($r.X + 40); $fy = [int]($r.Y + $r.Height / 2); $sx = Slot "Notepad"
  Move-To $fx $fy; Start-Sleep 0.3; [U]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); Start-Sleep 0.2
  foreach ($i in 1..24) { Move-To ([int]($fx + ($sx - $fx) * $i / 24)) ([int]($fy + ($H - 42 - $fy) * $i / 24)); Start-Sleep -Milliseconds 30 }
  Start-Sleep 0.6; Shot "30-drag"; [U]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero); Start-Sleep 2.5
}
$titles = (Get-Process notepad -ErrorAction SilentlyContinue).MainWindowTitle -join "; "; "notepads: $titles"
Check "dock: a dropped file opens in the app" ($titles -like "*two words here*")
Get-Process notepad -ErrorAction SilentlyContinue | Where-Object MainWindowTitle -like "*two words here*" | Stop-Process

# ---- Taskbar buttons: badge, progress and jump list
Start-App "powershell.exe" "-NoProfile -STA -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$PSScriptRoot\taskbar-app.ps1`"" | Out-Null
foreach ($i in 1..60) { Start-Sleep 0.5; if ([U]::Titled("Taskbar Test") -ne [IntPtr]::Zero) { break } }; Start-Sleep 3
Move-To 960 500; Start-Sleep 0.5; Shot "31-badge"
Get-Content $Log | Select-String "taskbar button:" | Select-Object -Last 6
Check "dock: programs' progress arrives" ($null -ne (Get-Content $Log | Select-String "taskbar button: 64 "))
Check "dock: programs' badges arrive" ($null -ne (Get-Content $Log | Select-String "taskbar button: 79 \w+ [1-9a-f]"))
Get-Process charmap -ErrorAction SilentlyContinue | Stop-Process -Force
$l = Last-Log "dock slots:"; "$l"
$shellName = if ("$l" -like "*Windows PowerShell 5.1*") { "Windows PowerShell 5.1" } else { "Windows PowerShell" }
Click (Slot $shellName) ($H - 40) -Right; Start-Sleep 1.2; Shot "32-jump-list"; "$(Last-Log 'jump list of')"
Check "dock: jump lists are read" ("$(Last-Log 'jump list of')" -match "Recent Projects: Shared Notes; Tasks: Show Character Map")
# Down past the window and the project to the task
foreach ($i in 1..3) { Key 0x28; Start-Sleep -Milliseconds 80 }; Key 0x0D; Start-Sleep 3
Check "dock: choosing a task runs it" ($null -ne (Get-Process charmap -ErrorAction SilentlyContinue))
Start-Sleep 4; Move-To 960 500; Start-Sleep 0.5; Shot "33-error"
Click (Slot "Notepad") ($H - 40) -Right; Start-Sleep 1.2; Shot "34-recent"; "$(Last-Log 'jump list of')"; Key 0x1B; Start-Sleep 0.6
Click (Slot "File Explorer") ($H - 40) -Right; Start-Sleep 1.2; Shot "35-frequent"; "$(Last-Log 'jump list of')"; Key 0x1B; Start-Sleep 0.6

# ---- Something full screen
$full = New-Object System.Windows.Forms.Form; $full.FormBorderStyle = "None"; $full.Bounds = $b; $full.StartPosition = "Manual"; $full.BackColor = "Black"; $full.Show(); $full.Activate()
foreach ($i in 1..15) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100 }
"full screen: front $(Front); dock $([U]::Shown('Dock')), bar $([U]::Shown('Menu Bar'))"
Check "full screen: dock and menu bar step aside" (-not ([U]::Shown("Dock") -or [U]::Shown("Menu Bar")))
$full.Close(); $full.Dispose(); foreach ($i in 1..15) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100 }
Check "full screen: and come back" ([U]::Shown("Dock") -and [U]::Shown("Menu Bar"))

# ---- Input language
Old-PowerShell '$l = New-WinUserLanguageList en-US; $l.Add("de-DE"); Set-WinUserLanguageList $l -Force'; Start-Sleep 3
[U]::SetForegroundWindow($nh) | Out-Null; Start-Sleep 1; "$(Last-Log 'bar cells:')"
Chord 0x5B, 0x20; Start-Sleep 2; "$(Last-Log 'bar cells:')"
Check "menu bar: shows the input language" ("$(Last-Log 'bar cells:')" -match "; (EN|DE)=")
Shot "36-language"; Old-PowerShell 'Set-WinUserLanguageList (New-WinUserLanguageList en-US) -Force'; Start-Sleep 1

# ---- Display scaling, changed while running
[U]::SpiSet(0x9F, 2, [IntPtr]::Zero, 1) | Out-Null; Start-Sleep 5
"at 150%: dpi $([U]::GetDpiForWindow([U]::Surface('Dock'))), work area $([U]::Work())"
Check "150%: edges follow" ([U]::Work() -eq "0,45,$W,$($H - 122)")
[U]::MoveWindow($nh, 300, 160, 1200, 700, $true) | Out-Null; [U]::SetForegroundWindow($nh) | Out-Null; Start-Sleep 2; Shot "40-scaled"
$f = [U]::Frame($nh).Split(","); "notepad: $([U]::Frame($nh)), dpi $([U]::GetDpiForWindow($nh))"
Click ([int]$f[2] - 173) ([int]$f[1] + 22); Start-Sleep 1; Check "150%: beads still sit on the buttons" ([U]::IsIconic($nh))
[U]::ShowWindow($nh, 9) | Out-Null; [U]::SetForegroundWindow($nh) | Out-Null; Start-Sleep 1
Click (Slot "Notepad") ($H - 60); Start-Sleep 1; Check "150%: dock clicks land" ([U]::IsIconic($nh)); [U]::ShowWindow($nh, 9) | Out-Null; Start-Sleep 0.5
& $Exe --control | Out-Null; Start-Sleep 1.6; Shot "41-scaled-control"; Key 0x1B; Start-Sleep 0.6
& $Exe --search | Out-Null; Start-Sleep 1; [System.Windows.Forms.SendKeys]::SendWait("not"); Start-Sleep 1.2; Shot "42-scaled-search"; Key 0x1B; Start-Sleep 0.2; Key 0x1B; Start-Sleep 0.5
& $Exe --library | Out-Null; Start-Sleep 3; Shot "43-scaled-library"; Key 0x1B; Start-Sleep 0.6
& $Exe --settings | Out-Null; Start-Sleep 1.5; Shot "44-scaled-settings"; Key 0x1B; Start-Sleep 0.6
[U]::SpiSet(0x9F, 0, [IntPtr]::Zero, 1) | Out-Null; Start-Sleep 5; "back at 100%: work area $([U]::Work())"
Check "back at 100%: edges follow" ([U]::Work() -eq "0,30,$W,$($H - 81)")

# ---- Both taskbar and dock, by choice: W menu > Show Windows Taskbar
Click 24 14; Start-Sleep 1; foreach ($i in 1..8) { Key 0x28; Start-Sleep -Milliseconds 70 }; Key 0x0D; Start-Sleep 3
"with the taskbar: visible $([U]::Taskbar()), work area $([U]::Work())"; Shot "45-with-taskbar"
Check "the Windows taskbar can be shown alongside" ([U]::Taskbar())
Check "and the dock stands on top of it" ([int]([U]::Bounds("Dock").Split(",")[3]) -eq [int]([U]::Bounds("", [U]::Tray()).Split(",")[1]))
Click 24 14; Start-Sleep 1; foreach ($i in 1..8) { Key 0x28; Start-Sleep -Milliseconds 70 }; Key 0x0D; Start-Sleep 3
Check "and hidden again" ((-not [U]::Taskbar()) -and [U]::Work() -eq "0,30,$W,$($H - 81)")

# ---- Gone without a trace
Stop-Wapples
Check "exits when asked" $p.HasExited
Check "taskbar back after quit" ([U]::Taskbar() -eq $tb0)
"work area after quit: $([U]::Work())"; Check "work area back after quit" ([U]::Work() -eq $work0)
Chord @(0x5B); Start-Sleep 2; Shot "48-after-quit"; "Start after quit: $(Front)"; Key 0x1B; Start-Sleep 1
Check "nothing left running" ($null -eq (Get-Process wapples -ErrorAction SilentlyContinue))

# ---- A standard user's desktop
Set-ItemProperty "HKLM:/SOFTWARE/Microsoft/Windows NT/CurrentVersion/Winlogon" AutoRestartShell 0
$script:asUser = $true
function Start-Shell {
  Get-Process explorer -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 3
  foreach ($try in 1..5) {
    [User]::Start("$env:SystemRoot\explorer.exe") | Out-Null
    foreach ($i in 1..12) { Start-Sleep 1; if ([U]::Tray() -ne [IntPtr]::Zero) { break } }
    # The first one started this way tends to come up and leave again.
    Start-Sleep 6
    if ([U]::Tray() -ne [IntPtr]::Zero) { "shell up on try $try, rights $([User]::Level((Get-Process explorer)[0].Id))"; return }
    "try ${try}: the shell did not stay"
  }
}
Start-Shell
$np2 = Start-App "notepad.exe"; Start-Sleep 2; $np2.Refresh(); $nh = $np2.MainWindowHandle; [U]::MoveWindow($nh, 420, 220, 1000, 600, $true) | Out-Null
$p = Start-Wapples; "rights: Wapples $([User]::Level($p.Id)), Notepad $([User]::Level($np2.Id))"
Check "standard user: runs" ((-not $p.HasExited) -and [User]::Level($p.Id) -eq 8192)
Check "standard user: taskbar hidden" (-not [U]::Taskbar())
Check "standard user: both edges reserved" ([U]::Work() -eq "0,30,$W,$($H - 81)")
[U]::SetForegroundWindow($nh) | Out-Null; Start-Sleep 1; $f = [U]::Frame($nh).Split(","); Click ([int]$f[2] - 115) ([int]$f[1] + 15); Start-Sleep 1
Check "standard user: beads sit on the buttons" ([U]::IsIconic($nh))
Click (Slot "Notepad") ($H - 40); Start-Sleep 1; Check "standard user: the dock brings the window back" (-not [U]::IsIconic($nh))
Move-To 960 100; Start-Sleep 1; Shot "46-standard-user"

# ---- Explorer crashes. For a while there is no shell at all, and then a new one
Get-Process explorer -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2
$other = New-Object System.Windows.Forms.Form; "a request for an edge meanwhile: $([U]::LeftBar($other.Handle, 120, $H))"; $other.Dispose()
& $Exe --settings | Out-Null; Start-Sleep 2; Shot "46-no-shell"; Key 0x1B; Start-Sleep 0.5
$p.Refresh(); Check "Explorer gone: still running" (-not $p.HasExited)
Start-Shell; Start-Sleep 2
"with a new shell: taskbar $([U]::Taskbar()), work area $([U]::Work())"; Shot "47-new-shell"
Check "Explorer back: taskbar hidden again" (-not [U]::Taskbar())
Check "Explorer back: edges reserved again" ([U]::Work() -eq "0,30,$W,$($H - 81)")
Test-Tray " of a new Explorer"
"now: $(Memory $p)"

Stop-Wapples
Check "standard user: hands back" ($p.HasExited -and [U]::Taskbar() -and [U]::Work() -eq $work0)

# ---- Started before Explorer, as programs opened at login can be
[U]::ExitShell(); foreach ($i in 1..20) { Start-Sleep 0.5; if ([U]::Tray() -eq [IntPtr]::Zero) { break } }
"Explorer left by itself: $([U]::Tray() -eq [IntPtr]::Zero)"
Get-Process explorer -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2
$p = Start-Wapples; Check "before Explorer: starts all the same" (-not $p.HasExited)
Start-Shell; Start-Sleep 3
"then: taskbar $([U]::Taskbar()), work area $([U]::Work())"
Check "before Explorer: takes over once it is there" ((-not [U]::Taskbar()) -and [U]::Work() -eq "0,30,$W,$($H - 81)")
Stop-Wapples
"and after quitting: taskbar $([U]::Taskbar()), work area $([U]::Work())"
Check "before Explorer: hands back" ([U]::Taskbar() -and [U]::Work() -eq $work0)

"---- crashes Windows recorded"
Get-WinEvent -FilterHashtable @{ LogName = "Application"; ProviderName = "Application Error", "Windows Error Reporting"; StartTime = $began } -ErrorAction SilentlyContinue |
  Where-Object { $_.Message -match "explorer|wapples" } | ForEach-Object { "$($_.TimeCreated.ToString('HH:mm:ss')) $(($_.Message -split "`n" | Where-Object { $_ -match 'Faulting application name|Faulting module name|Exception code|Fault offset|P[1-9]:' } | ForEach-Object Trim) -join ' | ')" }
Finish
exit $script:fail
