# Programs that draw their own title row, buttons and all. Most tell Windows which part of it is what, and some
# nothing at all, as many chat and game programs do. Run with Windows PowerShell: powershell -STA -File own-buttons.ps1
# Kinds: chatter says nothing; roomy has nothing at the left end of the row, and named an icon and its name. When told to
# (by message 0x8001), they put a button there.
param([string]$Kind = "chatter")
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing @"
using System; using System.Drawing; using System.Drawing.Drawing2D; using System.Windows.Forms; using System.Runtime.InteropServices;
public class OwnButtons : Form {
  [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
  readonly string kind; readonly bool tells; readonly int row, each; bool full;
  public OwnButtons(string k) {
    kind = k; tells = k != "chatter"; row = tells ? 40 : 30; each = tells ? 46 : 28; Text = k == "named" ? "Good Shop" : k == "roomy" ? "Roomy" : "Own Buttons";
    FormBorderStyle = FormBorderStyle.None; StartPosition = FormStartPosition.Manual; Bounds = new Rectangle(700, 180, 760, 460); DoubleBuffered = true;
  }
  // Everything a window needs to be sized, minimised and zoomed, but no title bar
  protected override CreateParams CreateParams { get { var c = base.CreateParams; c.Style |= 0x000F0000; c.ExStyle |= 0x40000; return c; } }
  // Three buttons at the right, something to type into in the middle, and the rest moves the window
  int Part(Point p) {
    if (!tells || p.Y >= row) return 1;
    int i = (ClientSize.Width - 1 - p.X) / each; if (i < 3) return i == 0 ? 20 : i == 1 ? 9 : 8;
    return Math.Abs(p.X - ClientSize.Width / 2) < 110 || full && p.X < 46 ? 1 : 2;
  }
  protected override void WndProc(ref Message m) {
    if (m.Msg == 0x83) { m.Result = IntPtr.Zero; return; }
    // Without these two, Windows draws an old-fashioned frame over it whenever it gets or loses the focus
    if (m.Msg == 0x85) { m.Result = IntPtr.Zero; return; }
    if (m.Msg == 0x86) { m.Result = (IntPtr)1; return; }
    if (m.Msg == 0x84) { int l = (int)m.LParam.ToInt64(); m.Result = (IntPtr)Part(PointToClient(new Point((short)(l & 0xffff), (short)(l >> 16)))); return; }
    if (m.Msg == 0x8001) { full = true; Invalidate(); return; }
    base.WndProc(ref m);
  }
  protected override void OnTextChanged(EventArgs e) { base.OnTextChanged(e); Invalidate(); }
  protected override void OnResize(EventArgs e) { base.OnResize(e); Invalidate(); }
  protected override void OnPaint(PaintEventArgs e) {
    var g = e.Graphics; int r = ClientSize.Width, y = row / 2, x = r - each / 2; var font = new Font("Segoe UI", 10);
    g.Clear(tells ? Color.White : Color.FromArgb(54, 57, 63)); g.FillRectangle(new SolidBrush(tells ? Color.FromArgb(226, 229, 236) : Color.FromArgb(32, 34, 37)), 0, 0, r, row);
    if (tells) { g.FillRectangle(Brushes.White, r / 2 - 110, 6, 220, row - 12); g.DrawString("Search", font, Brushes.DimGray, r / 2 - 100, 10); }
    if (kind == "named") { g.FillRectangle(Brushes.RoyalBlue, 12, y - 8, 16, 16); g.DrawString(Text, font, Brushes.Black, 38, 10); }
    if (full) g.FillRectangle(Brushes.Tomato, 8, 6, 30, row - 12);
    if (kind == "chatter") g.DrawString("Chatter", font, Brushes.Silver, 8, 5);
    g.SmoothingMode = SmoothingMode.AntiAlias; var p = new Pen(tells ? Color.FromArgb(40, 44, 50) : Color.FromArgb(200, 204, 210), 1.2f);
    g.DrawLine(p, x - 5, y - 5, x + 5, y + 5); g.DrawLine(p, x + 5, y - 5, x - 5, y + 5); x -= each; g.DrawRectangle(p, x - 5, y - 5, 10, 10); x -= each; g.DrawLine(p, x - 5, y, x + 5, y);
  }
  public static void Go(string kind) { SetThreadDpiAwarenessContext((IntPtr)(-4)); Application.Run(new OwnButtons(kind)); }
}
"@
[OwnButtons]::Go($Kind)
