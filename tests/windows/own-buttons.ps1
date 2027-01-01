# A program that draws its own title bar, buttons and all, and tells Windows nothing about it, as many chat
# and game programs do. Run with Windows PowerShell: powershell -STA -File own-buttons.ps1
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing @"
using System; using System.Drawing; using System.Drawing.Drawing2D; using System.Windows.Forms; using System.Runtime.InteropServices;
public class OwnButtons : Form {
  [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
  public OwnButtons() { Text = "Own Buttons"; FormBorderStyle = FormBorderStyle.None; StartPosition = FormStartPosition.Manual; Bounds = new Rectangle(700, 180, 760, 460); DoubleBuffered = true; }
  // Everything a window needs to be sized, minimised and zoomed, but no title bar
  protected override CreateParams CreateParams { get { var c = base.CreateParams; c.Style |= 0x000F0000; c.ExStyle |= 0x40000; return c; } }
  // No edges either; and every place in it is just a place
  protected override void WndProc(ref Message m) { if (m.Msg == 0x83) { m.Result = IntPtr.Zero; return; } if (m.Msg == 0x84) { m.Result = (IntPtr)1; return; } base.WndProc(ref m); }
  protected override void OnPaint(PaintEventArgs e) {
    var g = e.Graphics; g.Clear(Color.FromArgb(54, 57, 63)); g.FillRectangle(new SolidBrush(Color.FromArgb(32, 34, 37)), 0, 0, ClientSize.Width, 30);
    g.DrawString("Chatter", new Font("Segoe UI", 10), Brushes.Silver, 8, 5); g.SmoothingMode = SmoothingMode.AntiAlias;
    var p = new Pen(Color.FromArgb(200, 204, 210), 1.2f); int r = ClientSize.Width, y = 15;
    g.DrawLine(p, r - 75, y, r - 65, y); g.DrawRectangle(p, r - 47, y - 5, 10, 10); g.DrawLine(p, r - 19, y - 5, r - 9, y + 5); g.DrawLine(p, r - 9, y - 5, r - 19, y + 5);
  }
  public static void Go() { SetThreadDpiAwarenessContext((IntPtr)(-4)); Application.Run(new OwnButtons()); }
}
"@
[OwnButtons]::Go()
