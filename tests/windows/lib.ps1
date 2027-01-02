# Shared by the desktop tests: input, windows, screenshots and results.
$ErrorActionPreference = "Continue"
$PSStyle.OutputRendering = "PlainText"
New-Item -ItemType Directory -Force $Out | Out-Null
$Exe = (Resolve-Path $Exe).Path
$Out = (Resolve-Path $Out).Path
Start-Transcript -Path "$Out/transcript.txt" | Out-Null

Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public static class U {
  [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int d, IntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte sc, uint f, IntPtr e);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string t);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern bool SetWindowText(IntPtr h, string s);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int hh, bool r);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int hh, uint flags);
  [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint a, uint b, ref RECT r, uint c);
  [DllImport("user32.dll", EntryPoint="SystemParametersInfoW")] public static extern bool SpiSet(uint a, uint b, IntPtr v, uint c);
  [DllImport("user32.dll", EntryPoint="SystemParametersInfoW", CharSet=CharSet.Unicode)] public static extern bool SpiText(uint a, uint b, StringBuilder v, uint c);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageTimeout(IntPtr h, uint m, IntPtr w, string l, uint f, uint t, out IntPtr r);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int n);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int a, out RECT r, int cb);
  [DllImport("shell32.dll")] public static extern IntPtr SHAppBarMessage(uint m, ref ABD d);
  [StructLayout(LayoutKind.Sequential)] public struct ABD { public int cb; public IntPtr hWnd; public uint cbk; public uint edge; public RECT rc; public IntPtr lp; }
  public struct RECT { public int L, T, R, B; }
  static ABD Abd(IntPtr h, uint e, int l, int t, int r, int b) { ABD d = new ABD(); d.cb = Marshal.SizeOf(typeof(ABD)); d.hWnd = h; d.edge = e; d.cbk = 0x8005; d.rc.L = l; d.rc.T = t; d.rc.R = r; d.rc.B = b; return d; }
  // A strip on the left edge, as another dock or toolbar would ask for.
  public static string LeftBar(IntPtr h, int w, int sh) { ABD d = Abd(h, 0, 0, 0, w, sh); SHAppBarMessage(0, ref d); d = Abd(h, 0, 0, 0, w, sh); SHAppBarMessage(2, ref d); SHAppBarMessage(3, ref d); return d.rc.L + "," + d.rc.T + "," + d.rc.R + "," + d.rc.B; }
  public static void Remove(IntPtr h) { ABD d = Abd(h, 0, 0, 0, 0, 0); SHAppBarMessage(1, ref d); }
  public static string TaskbarPos() { ABD d = Abd(IntPtr.Zero, 9, 0, 0, 0, 0); SHAppBarMessage(5, ref d); return d.edge + ":" + d.rc.L + "," + d.rc.T + "," + d.rc.R + "," + d.rc.B; }
  [StructLayout(LayoutKind.Sequential)] public struct NII { public int cb; public IntPtr hWnd; public uint id; public Guid g; }
  [DllImport("shell32.dll")] public static extern int Shell_NotifyIconGetRect(ref NII i, out RECT r);
  public static int[] TrayAt(IntPtr h, uint id) { NII n = new NII(); n.cb = Marshal.SizeOf(typeof(NII)); n.hWnd = h; n.id = id; RECT r; int hr = Shell_NotifyIconGetRect(ref n, out r); return new[] { hr, (r.L + r.R) / 2, (r.T + r.B) / 2 }; }
  public static string Frame(IntPtr h) { RECT r; DwmGetWindowAttribute(h, 9, out r, 16); return r.L + "," + r.T + "," + r.R + "," + r.B; }
  public static string Class(IntPtr h) { var s = new StringBuilder(256); GetClassName(h, s, 256); return s.ToString(); }
  public static string Text(IntPtr h) { var s = new StringBuilder(512); GetWindowText(h, s, 512); return s.ToString(); }
  public static string Owner(IntPtr h) { uint pid; GetWindowThreadProcessId(h, out pid); try { return System.Diagnostics.Process.GetProcessById((int)pid).ProcessName; } catch { return "?"; } }
  // PowerShell cannot pass a missing title: it becomes an empty one, which matches almost nothing.
  public static IntPtr Find(string cls) { return FindWindowEx(IntPtr.Zero, IntPtr.Zero, cls, null); }
  public static IntPtr Titled(string title) { return FindWindowEx(IntPtr.Zero, IntPtr.Zero, null, title); }
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  // What "Exit Explorer" does: it saves its settings and goes, as at the end of a session.
  public static void ExitShell() { PostMessage(Tray(), 0x400 + 436, IntPtr.Zero, IntPtr.Zero); }
  // Explorer's taskbar, as opposed to the window that stands in for it.
  public static IntPtr Tray() {
    IntPtr h = IntPtr.Zero;
    while ((h = FindWindowEx(IntPtr.Zero, h, "Shell_TrayWnd", null)) != IntPtr.Zero) if (Owner(h).ToLower() == "explorer") return h;
    return IntPtr.Zero;
  }
  // Explorer's own list of desktop icons.
  public static IntPtr DeskList() {
    foreach (string top in new[] { "Progman", "WorkerW" }) {
      IntPtr h = IntPtr.Zero;
      while ((h = FindWindowEx(IntPtr.Zero, h, top, null)) != IntPtr.Zero) {
        IntPtr v = FindWindowEx(h, IntPtr.Zero, "SHELLDLL_DefView", null);
        if (v != IntPtr.Zero) return FindWindowEx(v, IntPtr.Zero, "SysListView32", null);
      }
    }
    return IntPtr.Zero;
  }
  public static IntPtr DeskView() { return GetAncestor(DeskList(), 1); }
  [DllImport("ntdll.dll")] static extern int NtQueryInformationProcess(IntPtr p, int what, out uint v, int size, out int got);
  // Whether Windows shows a box of its own when a part of a program is missing, or a drive is empty.
  public static bool Boxes(IntPtr process) { uint v; int n; return NtQueryInformationProcess(process, 12, out v, 4, out n) == 0 && (v & 1) != 0; }
  public static bool Taskbar() { IntPtr h = Tray(); return h != IntPtr.Zero && IsWindowVisible(h); }
  // Every visible window of a class, whatever its title. (PowerShell cannot pass on "any title" itself.)
  public static IntPtr[] All(string cls) { return All(cls, null).FindAll(h => IsWindowVisible(h)).ToArray(); }
  // Every window of a class, and of a name if there is one, from front to back. All at once: whoever goes from one to
  // the next loses their way when one of them comes to the front in the meantime.
  static System.Collections.Generic.List<IntPtr> All(string cls, string name) {
    var v = new System.Collections.Generic.List<IntPtr>();
    EnumWindows((h, l) => { if (Class(h) == cls && (name == null || Text(h) == name)) v.Add(h); return true; }, IntPtr.Zero);
    return v;
  }
  // How many of Wapples' own surfaces with this name are on screen.
  public static int Surfaces(string name) { int n = 0; foreach (IntPtr h in All("WapplesSurface", name)) if (IsWindowVisible(h)) n++; return n; }
  public static bool Shown(string name) { return Surfaces(name) > 0; }
  // Whether every surface called b has one called a in front of it, in the same place.
  public static bool InFront(string a, string b) {
    var seen = new System.Collections.Generic.List<string>();
    foreach (IntPtr h in All("WapplesSurface", null)) {
      string t = Text(h), at = Bounds("", h);
      if (t == a) seen.Add(at); else if (t == b && IsWindowVisible(h) && !seen.Contains(at)) return false;
    }
    return true;
  }
  [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsWindowArranged(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint f);
  public struct POINT { public int X, Y; }
  public static IntPtr At(int x, int y) { POINT p; p.X = x; p.Y = y; return GetAncestor(WindowFromPoint(p), 2); }
  // The title strip that belongs to a window: exactly as wide, and meeting its top edge or beginning there.
  public static IntPtr Strip(IntPtr w) {
    RECT f; DwmGetWindowAttribute(w, 9, out f, 16);
    foreach (IntPtr h in All("WapplesSurface", "Title Bar Buttons")) {
      RECT r; GetWindowRect(h, out r);
      if (IsWindowVisible(h) && r.L == f.L && r.R == f.R && r.T <= f.T && r.B >= f.T) return h;
    }
    return IntPtr.Zero;
  }
  // How far a strip is from its window at this instant, sideways.
  public static int Lag(IntPtr w, IntPtr strip) { RECT f, r; GetWindowRect(strip, out r); DwmGetWindowAttribute(w, 9, out f, 16); return Math.Abs(f.L - r.L); }
  public static IntPtr Surface(string name) { return FindWindowEx(IntPtr.Zero, IntPtr.Zero, "WapplesSurface", name); }
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr h, ref POINT p);
  // What can be seen of a window of ours, without the edges around it that only the pointer finds.
  public static string Inside(IntPtr h) { RECT r; POINT p; p.X = 0; p.Y = 0; GetClientRect(h, out r); ClientToScreen(h, ref p); return p.X + "," + p.Y + "," + (p.X + r.R) + "," + (p.Y + r.B); }
  // Edges of one of our surfaces, or of a given window.
  public static string Bounds(string name) { return Bounds(name, Surface(name)); }
  public static string Bounds(string name, IntPtr h) { RECT r; GetWindowRect(h, out r); return r.L + "," + r.T + "," + r.R + "," + r.B; }
  // Processor time, counted in cycles. The usual figure goes by the clock tick: it leaves out most work that is
  // over sooner than that, and counts the rest as a whole tick.
  [DllImport("kernel32.dll")] static extern bool QueryProcessCycleTime(IntPtr p, out ulong c);
  [DllImport("kernel32.dll")] static extern bool QueryThreadCycleTime(IntPtr t, out ulong c);
  [DllImport("kernel32.dll")] static extern IntPtr GetCurrentThread();
  [DllImport("kernel32.dll")] static extern IntPtr OpenThread(uint access, bool inherit, uint id);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
  [DllImport("kernel32.dll")] static extern int GetThreadDescription(IntPtr t, out IntPtr s);
  [DllImport("kernel32.dll")] static extern IntPtr LocalFree(IntPtr p);
  static double rate = 0;
  // Cycles in a millisecond: the most in any of several short stretches, since others take their turns too.
  public static double Rate() {
    if (rate > 0) return rate;
    var w = System.Diagnostics.Stopwatch.StartNew();
    for (int i = 0; i < 40; i++) {
      ulong a, b; double from = w.Elapsed.TotalMilliseconds; QueryThreadCycleTime(GetCurrentThread(), out a);
      while (w.Elapsed.TotalMilliseconds < from + 5) { }
      QueryThreadCycleTime(GetCurrentThread(), out b); rate = Math.Max(rate, (b - a) / (w.Elapsed.TotalMilliseconds - from));
    }
    return rate;
  }
  public static double Spent(IntPtr p) { ulong c; QueryProcessCycleTime(p, out c); return c / Rate(); }
  public static System.Collections.Generic.Dictionary<string, double> ByThread(System.Diagnostics.Process p) {
    var d = new System.Collections.Generic.Dictionary<string, double>();
    foreach (System.Diagnostics.ProcessThread t in p.Threads) {
      IntPtr h = OpenThread(0x800, false, (uint)t.Id), s; ulong c; if (h == IntPtr.Zero) continue;
      string n = ""; if (GetThreadDescription(h, out s) >= 0) { n = Marshal.PtrToStringUni(s); LocalFree(s); }
      if (String.IsNullOrEmpty(n)) n = "unnamed"; QueryThreadCycleTime(h, out c); CloseHandle(h);
      double v; d.TryGetValue(n, out v); d[n] = v + c / Rate();
    }
    return d;
  }
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr l);
  // Every window on screen, to see what an action brings up.
  public static string[] Windows() {
    var v = new System.Collections.Generic.List<string>();
    EnumWindows((h, l) => { RECT r; DwmGetWindowAttribute(h, 9, out r, 16); if (IsWindowVisible(h) && r.R > r.L && r.B > r.T) v.Add(Owner(h) + "/" + Class(h) + "/" + (r.R - r.L) + "x" + (r.B - r.T)); return true; }, IntPtr.Zero);
    return v.ToArray();
  }
  // All of Wapples' own windows, from the top down, to see how things were put together.
  public static string[] Ours() {
    var v = new System.Collections.Generic.List<string>();
    foreach (IntPtr h in All("WapplesSurface", null)) v.Add(Text(h) + " " + Bounds("", h) + (IsWindowVisible(h) ? "" : " hidden"));
    return v.ToArray();
  }
  [DllImport("dwmapi.dll", EntryPoint="DwmGetWindowAttribute")] static extern int DwmGetInt(IntPtr h, int a, out int r, int cb);
  [DllImport("user32.dll", EntryPoint="GetWindowLongPtrW")] static extern IntPtr GetLong(IntPtr h, int i);
  // Visible windows from the front to the back, with what decides their place.
  public static string Pile() {
    var v = new System.Collections.Generic.List<string>();
    EnumWindows((h, l) => {
      if (!IsWindowVisible(h)) return true;
      int c; DwmGetInt(h, 14, out c, 4); RECT r; GetWindowRect(h, out r); long ex = (long)GetLong(h, -20); string t = Text(h); if (t.Length > 16) t = t.Substring(0, 16);
      v.Add(Class(h) + " '" + t + "'" + ((ex & 8) != 0 ? " topmost" : "") + (IsIconic(h) ? " minimised" : "") + (c != 0 ? " cloaked:" + c : "") + " " + r.L + "," + r.T + "," + r.R + "," + r.B); return true;
    }, IntPtr.Zero);
    return String.Join("\n  ", v.ToArray());
  }
  public static string Work() { RECT r = new RECT(); SystemParametersInfo(0x30, 0, ref r, 0); return r.L + "," + r.T + "," + r.R + "," + r.B; }
  public static string Wallpaper() { var s = new StringBuilder(600); SpiText(0x73, 600, s, 0); return s.ToString(); }
}
"@
# Real pixels, whatever the display scale is or becomes.
[U]::SetThreadDpiAwarenessContext([IntPtr](-4)) | Out-Null
try { Set-DisplayResolution -Width 1920 -Height 1080 -Force -ErrorAction Stop } catch { "resolution: $_" }
# Server editions ship with animations off; a desktop PC has them on.
[U]::SpiSet(0x1043, 0, [IntPtr]1, 3) | Out-Null
Start-Sleep 1
$b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$W = $b.Width; $H = $b.Height
$Log = "$env:LOCALAPPDATA/Wapples/wapples.log"
$env:WAPPLES_VERBOSE = "1"
"screen ${W}x${H}  build $([Environment]::OSVersion.Version)  explorer: $((Get-Process explorer -ErrorAction SilentlyContinue).Count)"

function Shot($n) {
  try {
    $bmp = New-Object System.Drawing.Bitmap $W, $H
    $g = [System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen(0, 0, 0, 0, $bmp.Size); $g.Dispose()
    $bmp.Save("$Out/$n.png"); $bmp.Dispose()
  } catch { "shot ${n}: $_" }
}
function Pixel($x, $y) {
  $bmp = New-Object System.Drawing.Bitmap 1, 1; $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($x, $y, 0, 0, $bmp.Size); $g.Dispose(); $c = $bmp.GetPixel(0, 0); $bmp.Dispose(); "$($c.R),$($c.G),$($c.B)"
}
function Move-To($x, $y) { [U]::SetCursorPos($x, $y) | Out-Null; [U]::mouse_event(1, 0, 0, 0, [IntPtr]::Zero) }
function Click($x, $y, [switch]$Right) {
  Move-To $x $y; Start-Sleep -Milliseconds 80
  if ($Right) { [U]::mouse_event(8, 0, 0, 0, [IntPtr]::Zero); [U]::mouse_event(16, 0, 0, 0, [IntPtr]::Zero) }
  else { [U]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); [U]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero) }
}
# Press at one point, move to another in steps, and let go unless told to hold on
function Drag($x0, $y0, $x1, $y1, $steps = 24, [switch]$Hold, [scriptblock]$Each) {
  Move-To $x0 $y0; Start-Sleep -Milliseconds 120; [U]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 120
  foreach ($i in 1..$steps) {
    Move-To ([int]($x0 + ($x1 - $x0) * $i / $steps)) ([int]($y0 + ($y1 - $y0) * $i / $steps)); Start-Sleep -Milliseconds 16
    if ($Each) { & $Each }
  }
  Start-Sleep -Milliseconds 150
  if (-not $Hold) { [U]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 150 }
}
function Rect($h) { ,([int[]]([U]::Frame($h).Split(","))) }
# Some test machines greet everybody with a message about their paging file
$x = [U]::Titled("System Properties"); if ($x -ne [IntPtr]::Zero) { [U]::PostMessage($x, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null }
# Where the menu bar ends, and where windows may begin: below the bar that some of them have on top
$Bar = 30; $Top = 58
# Middle of a round button (0 close, 1 minimise, 2 zoom) on a window's strip
function Dot($h, $n) {
  $k = [U]::GetDpiForWindow($h) / 96; $f = Rect $h; $p = [U]::Strip($h); $s = [int[]]([U]::Bounds("", $p).Split(",")); $y = [int](($s[1] + $s[3]) / 2)
  # In the window's own title row they can be at the right, in the opposite order. Then there is no strip at the left
  if ($s[1] -eq $f[1] -and [U]::At([int]($s[0] + 21 * $k), $y) -ne $p) { return , @([int]($s[2] - (21 + 21 * $n) * $k), $y) }
  # A bar that stands on top of its window also reaches down over the old buttons, but not over what is beside them
  $bar = [U]::At([int](($s[0] + $s[2]) / 2), $f[1] + 6) -ne $p; $deep = if ($bar -and $s[3] - $f[1] -gt 28 * $k -and [math]::Abs($f[1] - $s[1] - 28 * $k) -le 1) { $f[1] - $s[1] } else { $s[3] - $s[1] }
  , @([int]($s[0] + (21 + 21 * $n) * $k), [int]($s[1] + $deep / 2))
}
function Click-Dot($h, $n) { $d = Dot $h $n; Click $d[0] $d[1] }
function Key($vk) { [U]::keybd_event($vk, 0, 0, [IntPtr]::Zero); [U]::keybd_event($vk, 0, 2, [IntPtr]::Zero) }
# Keys pressed together. Arrow and Windows keys carry the "extended" flag, as on a real keyboard.
function Chord([int[]]$vks) {
  $ext = { param($k) if ($k -in 0x25, 0x26, 0x27, 0x28, 0x5B) { 1 } else { 0 } }
  foreach ($k in $vks) { [U]::keybd_event($k, 0, (& $ext $k), [IntPtr]::Zero); Start-Sleep -Milliseconds 30 }
  [array]::Reverse($vks); foreach ($k in $vks) { [U]::keybd_event($k, 0, 2 + (& $ext $k), [IntPtr]::Zero); Start-Sleep -Milliseconds 30 }
}
function Close-It($h) { $r = [IntPtr]::Zero; [U]::SendMessageTimeout($h, 0x10, [IntPtr]::Zero, $null, 2, 2000, [ref]$r) | Out-Null; Start-Sleep 1 }
function Close-Settings { $h = [U]::Find("WapplesApp.settings"); if ($h -ne [IntPtr]::Zero) { Close-It $h } else { Write-Host "System Settings is not open" } }
function Write-Keys($s) { [System.Windows.Forms.SendKeys]::SendWait($s) }
function Double($x, $y) { Click $x $y; Start-Sleep -Milliseconds 60; Click $x $y }
# Middle of a file's picture, as last written to the log by the desktop or the Finder
function Place($what, $name) {
  $l = Last-Log $what
  if ("$l" -match "(?:: |; )$([regex]::Escape($name))=(-?\d+),(-?\d+)") { , @([int]$Matches[1], [int]$Matches[2]) } else { Write-Host "no $name in: $l"; , @(0, 0) }
}
# Wait for something to become true, for as long as a slow machine may need
function Until([scriptblock]$what, $secs = 8) {
  $end = (Get-Date).AddSeconds($secs)
  while ((Get-Date) -lt $end) { if (& $what) { return $true }; Start-Sleep -Milliseconds 200 }
  [bool](& $what)
}
# The window of a program that was just started. Busy machines can take a while over it.
function Window-Of($p, $secs = 15) {
  $null = Until { $p.Refresh(); $p.HasExited -or $p.MainWindowHandle -ne 0 } $secs
  if ($p.MainWindowHandle -eq 0) { Write-Host "no window of $($p.ProcessName) after $secs s" }
  $p.MainWindowHandle
}
$script:fail = 0
function Check($what, $ok) { if ($ok) { "PASS  $what" } else { "FAIL  $what"; $script:fail++ } }
function Last-Log($what) { Get-Content $Log -ErrorAction SilentlyContinue | Select-String $what -SimpleMatch | Select-Object -Last 1 }
function Slot($name) {
  $l = Last-Log "dock slots:"
  if ("$l" -match "(?:slots: |; )$([regex]::Escape($name))=(\d+)") { [int]$Matches[1] } else { Write-Host "slot not found: $name in $l"; 0 }
}
function Cell($name) {
  $l = Last-Log "bar cells:"
  if ("$l" -match "(?:cells: |; )$([regex]::Escape($name))=(\d+)") { [int]$Matches[1] } else { Write-Host "cell not found: $name in $l"; 0 }
}
function Set-Theme($light) {
  $k = "HKCU:/Software/Microsoft/Windows/CurrentVersion/Themes/Personalize"
  Set-ItemProperty $k AppsUseLightTheme $light; Set-ItemProperty $k SystemUsesLightTheme $light
  $o = [IntPtr]::Zero; [U]::SendMessageTimeout([IntPtr]0xffff, 0x1A, [IntPtr]::Zero, "ImmersiveColorSet", 2, 500, [ref]$o) | Out-Null
}
# What a program has cost in ms of processor time, and since an earlier reading
function Spent($p) { [U]::Spent($p.Handle) }
function Since($p, $before) { [math]::Round((Spent $p) - $before, 1) }
function By-Thread($p) { $p.Refresh(); [U]::ByThread($p) }
function Who-Since($p, $before) {
  $now = By-Thread $p; $all = foreach ($n in $now.Keys) { [pscustomobject]@{ Name = $n; Ms = [math]::Round($now[$n] - ($before.ContainsKey($n) ? $before[$n] : 0), 1) } }
  ($all | Sort-Object Ms -Descending | Select-Object -First 5 | ForEach-Object { "$($_.Name) $($_.Ms)" }) -join ", "
}
function Memory($p) { $p.Refresh(); "private $([math]::Round($p.PrivateMemorySize64 / 1MB, 1)) MB; working set $([math]::Round($p.WorkingSet64 / 1MB, 1)) MB; handles $($p.HandleCount)" }

# A tray icon from another program: found, and clickable
function Test-Tray($when) {
  $ni = New-Object System.Windows.Forms.NotifyIcon; $ni.Icon = [System.Drawing.SystemIcons]::Information; $ni.Text = "Tray test"
  $script:clicks = 0; $ni.add_MouseClick({ $script:clicks++ }); $ni.Visible = $true
  foreach ($i in 1..10) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100 }
  $bf = [System.Reflection.BindingFlags]"NonPublic,Instance"; $fw = $ni.GetType().GetFields($bf) | Where-Object Name -match "^_?window$"; $fi = $ni.GetType().GetFields($bf) | Where-Object Name -match "^_?id$"
  $at = [U]::TrayAt($fw.GetValue($ni).Handle, [uint32]$fi.GetValue($ni)); "tray icon at $($at -join ',')"
  Check "tray${when}: programs can find their icon" ($at[0] -eq 0 -and $at[2] -lt 30)
  if ($at[0] -eq 0) { Click $at[1] $at[2] }
  foreach ($i in 1..10) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100 }
  Check "tray${when}: a click reaches the program" ($script:clicks -gt 0)
  $ni.Icon = [System.Drawing.SystemIcons]::Error; foreach ($i in 1..10) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100 }
  $at = [U]::TrayAt($fw.GetValue($ni).Handle, [uint32]$fi.GetValue($ni)); $c = (Pixel ($at[1] - 5) $at[2]).Split(","); "its new icon at $($at -join ','): $c"
  Check "tray${when}: a changed icon shows" ([int]$c[0] -gt [int]$c[2] + 60)
  $ni.Dispose(); Move-To 960 500; Start-Sleep 1
}

# Where the control of a row in System Settings is, once the page has been rolled far enough to show it
function Row($name) {
  $s = [U]::Find("WapplesApp.settings"); $r = [int[]]([U]::Inside($s).Split(",")); Move-To ($r[0] + 520) ($r[1] + 320)
  foreach ($i in 0..25) {
    $at = Place "window System Settings:" $name
    if ($at[1] -gt $r[1] + 70 -and $at[1] -lt $r[3] - 20) { return , $at }
    [U]::mouse_event(0x800, 0, 0, $(if ($at[1] -gt 0 -and $at[1] -le $r[1] + 70) { 120 } else { -120 }), [IntPtr]::Zero); Start-Sleep -Milliseconds 350
  }
  Write-Host "no $name to be seen"; , @(0, 0)
}

# Print the log and the pictures, so a run can be reviewed without downloading anything.
function Finish {
  Copy-Item $Log $Out -ErrorAction SilentlyContinue
  Copy-Item "$env:APPDATA/Wapples/settings.json" $Out -ErrorAction SilentlyContinue
  "---- log"; Get-Content "$Out/wapples.log" -ErrorAction SilentlyContinue
  "$($script:fail) failed"
  Stop-Transcript | Out-Null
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
}
