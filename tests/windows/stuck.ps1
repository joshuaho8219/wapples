# Temporary: the version that took a wallpaper with the keyboard for a game, and got stuck. Where?
param([string]$Exe = "wapples.exe", [string]$Out = "shots")
. "$PSScriptRoot/lib.ps1"
$colors = "$env:TEMP\live-colors.txt"; "210,40,40 210,40,40 0" | Set-Content $colors
foreach ($pr in Get-Process | Where-Object { $_.MainWindowHandle -ne 0 -and $_.ProcessName -ne "explorer" }) { [U]::ShowWindow($pr.MainWindowHandle, 6) | Out-Null }
$live = Start-Process powershell -ArgumentList "-STA", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "$PSScriptRoot\live-wallpaper.ps1", "-Colors", $colors -PassThru -WindowStyle Hidden
Start-Sleep 8; $f = [U]::GetForegroundWindow(); "in front: $([U]::Class($f))"
$p = Start-Process old.exe -PassThru; Start-Sleep 14; "dock shown: $([U]::Shown('Dock')); $(Memory $p)"; $b0 = By-Thread $p; Start-Sleep 3; Who-Since $p $b0
Start-Sleep 6; Shot "stuck"; Stop-Process $p -Force; Stop-Process $live -Force; Get-Process wapples, old -ErrorAction SilentlyContinue | Stop-Process -Force
Finish
