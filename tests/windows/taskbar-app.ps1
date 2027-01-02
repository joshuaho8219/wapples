# A window that uses everything a taskbar button offers: a badge, progress and a jump list.
# Run with Windows PowerShell: powershell -STA -File taskbar-app.ps1
Add-Type -AssemblyName PresentationFramework, PresentationCore, WindowsBase
$app = New-Object System.Windows.Application
$win = New-Object System.Windows.Window
$win.Title = "Taskbar Test"; $win.Width = 460; $win.Height = 260; $win.Left = 1300; $win.Top = 120
$info = New-Object System.Windows.Shell.TaskbarItemInfo
$info.ProgressState = "Normal"; $info.ProgressValue = 0.45

$art = New-Object System.Windows.Media.DrawingGroup
$pen = $art.Open()
$red = New-Object System.Windows.Media.SolidColorBrush ([System.Windows.Media.Color]::FromRgb(226, 48, 62))
$pen.DrawEllipse($red, $null, (New-Object System.Windows.Point 16, 16), 16, 16)
$pen.DrawRectangle([System.Windows.Media.Brushes]::White, $null, (New-Object System.Windows.Rect 14, 8, 4, 16))
$pen.Close()
$info.Overlay = New-Object System.Windows.Media.DrawingImage $art
$win.TaskbarItemInfo = $info

$list = New-Object System.Windows.Shell.JumpList
foreach ($i in @("Show Character Map", "charmap.exe", ""), @("Shared Notes", "notepad.exe", "Recent Projects")) {
  $task = New-Object System.Windows.Shell.JumpTask
  $task.Title = $i[0]; $task.ApplicationPath = "$env:SystemRoot\System32\$($i[1])"; if ($i[2]) { $task.CustomCategory = $i[2] }
  $list.JumpItems.Add($task)
}
[System.Windows.Shell.JumpList]::SetJumpList($app, $list)
$list.Apply()

# Later: the badge is cleared and the work fails
$timer = New-Object System.Windows.Threading.DispatcherTimer
$timer.Interval = [TimeSpan]::FromSeconds(14)
$timer.add_Tick({ $info.Overlay = $null; $info.ProgressState = "Error"; $timer.Stop() })
$timer.Start()
$app.Run($win) | Out-Null
