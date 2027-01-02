# What photos and recordings of the screen have of the menu bar and the dock: all of it while they can be seen, and
# nothing at all while they cannot, whether something fills the screen or they are hidden.
param([string]$Exe, [string]$Out = "shots")
. "$PSScriptRoot/lib.ps1"
$rec = (Get-ChildItem (Split-Path (Resolve-Path $Exe)) -Filter recorder.exe -Recurse | Select-Object -First 1).FullName
$cfg = "$env:APPDATA/Wapples/settings.json"; New-Item (Split-Path $cfg) -ItemType Directory -Force | Out-Null
function Start-With($json) { Get-Process wapples -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1; $json | Set-Content $cfg; $script:p = Start-Process $Exe -PassThru; $null = Until { [U]::Shown("Menu Bar") } 20; Start-Sleep 4 }

# The three ways in which programs get at the screen: a photo, duplicating the desktop, and having Windows capture it
function Picture($way) {
  $f = "$Out/way.bmp"
  if ($way -eq "photo") { $b = New-Object System.Drawing.Bitmap $W, $H; $g = [System.Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size); $g.Dispose(); return $b }
  $said = if ($way -eq "capture") { & $rec $f capture } else { & $rec $f }; if (-not (Test-Path $f)) { Write-Host "  ${way}: $said"; return $null }
  $i = [System.Drawing.Image]::FromFile($f); $b = New-Object System.Drawing.Bitmap $i; $i.Dispose(); Remove-Item $f; $b
}
# How many points of a part of a picture are not of this colour
function Other($b, $r, $c, $step = 3) { $n = 0; for ($y = $r[1]; $y -lt $r[3]; $y += $step) { for ($x = $r[0]; $x -lt $r[2]; $x += $step) { $q = $b.GetPixel($x, $y); if ([math]::Abs($q.R - $c[0]) + [math]::Abs($q.G - $c[1]) + [math]::Abs($q.B - $c[2]) -gt 24) { $n++ } } }; $n }
$top = @(0, 0, $W, 30); $low = @(300, ($H - 110), ($W - 300), $H)
function Ours($name, $c) {
  # Returns, for each way, how much there is of the menu bar and of the dock in front of a plain colour
  $all = foreach ($way in "photo", "duplicate", "capture") { $b = Picture $way; if ($b) { $n = "$way $(Other $b $top $c) $(Other $b $low $c)"; if ($way -eq "duplicate") { $b.Save("$Out/$name.png") }; $b.Dispose(); $n } else { "$way - -" } }
  "${name}: $($all -join '; ')" | Write-Host; , @($all | ForEach-Object { , @($_ -split " ") })
}
function None($v) { @($v | Where-Object { $_[1] -ne "-" -and ([int]$_[1] -gt 0 -or [int]$_[2] -gt 0) }).Count -eq 0 -and @($v | Where-Object { $_[1] -ne "-" }).Count -ge 2 }
function Both($v) { @($v | Where-Object { $_[1] -ne "-" -and ([int]$_[1] -lt 60 -or [int]$_[2] -lt 400) }).Count -eq 0 }
# A window of one colour. It has to be looked after while it is there
function Form($style, $r) { $f = New-Object System.Windows.Forms.Form; $f.FormBorderStyle = $style; $f.StartPosition = "Manual"; $f.Text = "Film"; $f.BackColor = [System.Drawing.Color]::FromArgb(190, 40, 120); $f.Show(); [U]::MoveWindow($f.Handle, $r[0], $r[1], $r[2], $r[3], $true) | Out-Null; [U]::SetForegroundWindow($f.Handle) | Out-Null; $f }
function Look($secs) { foreach ($i in 1..($secs * 20)) { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 50 } }
$pink = @(190, 40, 120); Move-To 960 540

Start-With '{"welcomed":true,"desktop":{"icons":false}}'
# ---- On the desktop, both are there. A plain window behind them makes it easy to tell
$f = Form "None" @(0, 30, $W, ($H - 31)); Look 2; $v = Ours "01-there" $pink; Check "while they can be seen, the menu bar and the dock are in every picture" (Both $v)
# ---- A film or a game that fills the screen
[U]::MoveWindow($f.Handle, 0, 0, $W, $H, $true) | Out-Null; Look 2; Shot "02-screen"; $v = Ours "02-filled" $pink; Check "something fills the screen: neither is in any picture" (None $v)
Check "nor on the screen" (-not [U]::Shown("Menu Bar") -and -not [U]::Shown("Dock"))
[U]::MoveWindow($f.Handle, 200, 200, 800, 500, $true) | Out-Null; Look 2; Check "both are back after that" ([U]::Shown("Menu Bar") -and [U]::Shown("Dock")); $f.Close(); Look 0.5
# ---- Some keep their frame, and only put it where nobody sees it
# (Windows lets no window be that large, unless it is not asked.)
$f = Form "Sizable" @(100, 100, 800, 500); Look 1; [U]::SetWindowPos($f.Handle, [IntPtr]::Zero, -8, -31, ($W + 16), ($H + 39), 0x414) | Out-Null; Look 2; "its place: $([U]::Bounds('', $f.Handle))"; Shot "03-screen"; $v = Ours "03-with-a-frame" $pink; Check "the same with a program that keeps its frame outside the screen" (None $v)
# ---- Another window comes in front, which takes the screen from it
$g = Form "FixedToolWindow" @(700, 300, 500, 300); Look 2; "with a small window in front: bar $([U]::Shown('Menu Bar')), dock $([U]::Shown('Dock'))"; $g.Close(); [U]::SetForegroundWindow($f.Handle) | Out-Null; Look 2; $v = Ours "04-in-front-again" $pink; Check "and again once it is in front again" (None $v)
# ---- Apps from the Store fill it exactly, title bar and all
[U]::SetWindowPos($f.Handle, [IntPtr]::Zero, 0, 0, $W, $H, 0x414) | Out-Null; Look 2; Shot "04-screen"; $null = Ours "04-exactly" $pink; Check "nor with one that fills it exactly" (-not [U]::Shown("Menu Bar") -and -not [U]::Shown("Dock")); $f.Close(); Look 1
# ---- Maximised beside them, they stay
$f = Form "Sizable" @(100, 100, 900, 600); [U]::ShowWindow($f.Handle, 3) | Out-Null; Look 2; Check "a maximised window leaves both of them there" ([U]::Shown("Menu Bar") -and [U]::Shown("Dock")); $f.Close(); Look 0.5

# ---- A dock that hides until it is needed is in no picture until then
Start-With '{"welcomed":true,"desktop":{"icons":false},"dock":{"autohide":true},"bar":{"enabled":true}}'
$f = Form "None" @(0, 30, $W, ($H - 30)); Move-To 960 400; Look 3; $v = Ours "05-dock-hidden" $pink; Check "a hidden dock is in no picture, and the menu bar is" (@($v | Where-Object { $_[1] -ne "-" -and ([int]$_[2] -gt 0 -or [int]$_[1] -lt 60) }).Count -eq 0)
Move-To 960 ($H - 1); Look 2; $v = Ours "06-dock-called" $pink; Check "once it is called, it is in all of them" (Both $v); Move-To 960 400; Look 3; $f.Close(); Look 0.5
& $Exe --quit | Out-Null; $null = Until { $p.HasExited } 10
Finish
exit $script:fail
