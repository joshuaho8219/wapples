# A moving background, put where programs such as Wallpaper Engine and Lively put theirs: behind Explorer's
# icons, in front of the ordinary wallpaper. Wide bands of orange and blue, which drift to the right or
# change places when told so through a file.
# Run with Windows PowerShell: powershell -STA -File live-wallpaper.ps1 -Colors colors.txt
param([string]$Colors = "", [int]$Speed = 4)
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing @"
using System; using System.Drawing; using System.Windows.Forms; using System.Runtime.InteropServices;
public class LiveWallpaper : Form {
  [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string t);
  [DllImport("user32.dll")] static extern IntPtr SendMessageTimeout(IntPtr h, uint m, IntPtr w, IntPtr l, uint f, uint t, out IntPtr r);
  [DllImport("user32.dll")] static extern IntPtr SetParent(IntPtr h, IntPtr p);
  [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int hh, uint f);
  [DllImport("user32.dll", EntryPoint="GetWindowLongPtrW")] static extern IntPtr GetLong(IntPtr h, int i);
  [DllImport("user32.dll", EntryPoint="SetWindowLongPtrW")] static extern IntPtr SetLong(IntPtr h, int i, IntPtr v);
  [DllImport("user32.dll")] static extern bool SetLayeredWindowAttributes(IntPtr h, uint c, byte a, uint f);
  const int Band = 480;
  int at = 0, speed; string file, told = ""; Color one = Color.FromArgb(232, 120, 40), two = Color.FromArgb(30, 70, 190);
  public LiveWallpaper(int w, int h, int speed, string file) {
    this.speed = speed; this.file = file; FormBorderStyle = FormBorderStyle.None; ShowInTaskbar = false; StartPosition = FormStartPosition.Manual;
    Bounds = new Rectangle(0, 0, w, h); DoubleBuffered = true; Text = "Live Wallpaper";
    var t = new Timer(); t.Interval = 33; t.Tick += (s, e) => { Listen(); if (this.speed != 0) { at = (at + this.speed) % (2 * Band); Invalidate(); } }; t.Start();
  }
  static Color Parse(string s) { var p = s.Split(','); return Color.FromArgb(int.Parse(p[0]), int.Parse(p[1]), int.Parse(p[2])); }
  // The file holds two colours and a speed, such as "200,0,0 0,0,200 0".
  void Listen() {
    if (file == "" || !System.IO.File.Exists(file)) return;
    try { string s = System.IO.File.ReadAllText(file).Trim(); if (s == told) return; var p = s.Split(' '); one = Parse(p[0]); two = Parse(p[1]); speed = int.Parse(p[2]); told = s; Invalidate(); } catch { }
  }
  protected override void OnPaint(PaintEventArgs e) {
    e.Graphics.Clear(one);
    using (var b = new SolidBrush(two)) for (int x = at - 2 * Band; x < Width; x += 2 * Band) e.Graphics.FillRectangle(b, x + Band, 0, Band, Height);
  }
  public void Attach() {
    IntPtr progman = FindWindowEx(IntPtr.Zero, IntPtr.Zero, "Progman", null), r, host = IntPtr.Zero, view = FindWindowEx(progman, IntPtr.Zero, "SHELLDLL_DefView", null);
    SendMessageTimeout(progman, 0x052C, (IntPtr)0xD, (IntPtr)1, 0, 1000, out r);
    // Since Windows 11 24H2 everything stays inside one window; before that, the icons move to another.
    bool inside = ((long)GetLong(progman, -20) & 0x200000) != 0;
    IntPtr h = IntPtr.Zero;
    if (inside) host = progman;
    else while ((h = FindWindowEx(IntPtr.Zero, h, "WorkerW", null)) != IntPtr.Zero)
      if (FindWindowEx(h, IntPtr.Zero, "SHELLDLL_DefView", null) != IntPtr.Zero) host = FindWindowEx(IntPtr.Zero, h, "WorkerW", null);
    if (host == IntPtr.Zero) host = progman;
    int w = Width, t = Height;
    SetLong(Handle, -16, (IntPtr)0x54000000L);
    SetParent(Handle, host);
    // Explorer's window has no picture of its own there, so this one has to bring one along.
    if (inside) { SetLong(Handle, -20, (IntPtr)((long)GetLong(Handle, -20) | 0x80000)); Console.WriteLine("layered: " + SetLayeredWindowAttributes(Handle, 0, 255, 2)); }
    SetWindowPos(Handle, inside ? FindWindowEx(progman, IntPtr.Zero, "SHELLDLL_DefView", null) : IntPtr.Zero, 0, 0, w, t, 0x0050);
    Console.WriteLine("live wallpaper in " + host + (inside ? ", the desktop window" : ""));
  }
  public static void Go(int speed, string file) {
    SetThreadDpiAwarenessContext((IntPtr)(-4));
    var s = Screen.PrimaryScreen.Bounds; var f = new LiveWallpaper(s.Width, s.Height, speed, file);
    f.Show(); f.Attach(); Application.Run(f);
  }
}
"@
[LiveWallpaper]::Go($Speed, $Colors)
