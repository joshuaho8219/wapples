# Temporary: real programs with title bars of their own making, and what becomes of their buttons.
param([string]$Exe = "wapples.exe", [string]$Out = "shots")
. "$PSScriptRoot/lib.ps1"
$temp = "$env:TEMP/apps"; New-Item -ItemType Directory -Force $temp | Out-Null; $la = $env:LOCALAPPDATA; $pf = $env:ProgramFiles; $x86 = ${env:ProgramFiles(x86)}
$zen = "$temp\zen-data"; New-Item -ItemType Directory -Force $zen | Out-Null
'user_pref("zen.welcome-screen.seen", true); user_pref("browser.preonboarding.enabled", false); user_pref("browser.aboutwelcome.enabled", false); user_pref("datareporting.policy.dataSubmissionPolicyBypassNotification", true);' | Set-Content "$zen\user.js"
$apps = @(
  @{ n = "Steam"; url = "https://cdn.cloudflare.steamstatic.com/client/installer/SteamSetup.exe"; file = "steam.exe"; put = "/S"; exe = "$x86\Steam\steam.exe"; a = ""; own = "steamwebhelper"; early = $true },
  @{ n = "Brave"; url = "https://github.com/brave/brave-browser/releases/latest/download/BraveBrowserStandaloneSilentSetup.exe"; file = "brave.exe"; put = ""; exe = "$pf\BraveSoftware\Brave-Browser\Application\brave.exe"; a = "--user-data-dir=$temp\brave-data --no-first-run about:blank"; own = "brave" },
  @{ n = "Zen"; url = "https://github.com/zen-browser/desktop/releases/latest/download/zen.installer.exe"; file = "zen.exe"; put = "/S"; exe = "$pf\Zen Browser\zen.exe"; a = "-no-remote -profile $zen about:blank"; own = "zen" },
  @{ n = "Discord"; url = "https://discord.com/api/downloads/distributions/app/installers/latest?channel=stable&platform=win&arch=x64"; file = "discord.exe"; put = "-s"; exe = "$la\Discord\Update.exe"; a = "--processStart Discord.exe"; own = "Discord"; slow = $true },
  @{ n = "GitHubDesktop"; url = "https://central.github.com/deployments/desktop/desktop/latest/win32"; file = "ghd.exe"; put = "-s"; exe = "$la\GitHubDesktop\GitHubDesktop.exe"; a = ""; own = "GitHubDesktop" },
  @{ n = "Vivaldi"; choco = "vivaldi"; exe = "$la\Vivaldi\Application\vivaldi.exe"; a = "--user-data-dir=$temp\viv-data --no-first-run about:blank"; own = "vivaldi" }
)
$t0 = Get-Date; function At { "$([int]((Get-Date) - $t0).TotalSeconds) s" }
foreach ($a in $apps | Where-Object { $_.url }) { $a.get = Start-Process curl.exe -ArgumentList "-sL", "--max-time", "120", "-o", "$temp\$($a.file)", "`"$($a.url)`"" -PassThru -WindowStyle Hidden; $null = $a.get.Handle }
# One after the other, because most installers wait for each other anyway
foreach ($a in $apps) {
  if ($a.choco) { $null = Start-Process choco -ArgumentList "install $($a.choco) -y --no-progress --limit-output --ignore-checksums" -PassThru -WindowStyle Hidden | ForEach-Object { $null = $_.WaitForExit(120000) } }
  else {
    $null = $a.get.WaitForExit(120000); $i = if ($a.put) { Start-Process "$temp\$($a.file)" -ArgumentList $a.put -PassThru } else { Start-Process "$temp\$($a.file)" -PassThru }
    $null = $i.WaitForExit(100000)
  }
  if ($a.n -eq "Vivaldi" -and -not (Test-Path $a.exe)) { $a.exe = "$pf\Vivaldi\Application\vivaldi.exe" }
  $null = Until { Test-Path $a.exe } 10; "$($a.n) installed: $(Test-Path $a.exe), after $(At)"
  if ($a.early -and (Test-Path $a.exe)) { Start-Process $a.exe }
}
foreach ($a in $apps | Where-Object { -not $_.early }) { Get-Process $a.own -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue }
foreach ($pr in Get-Process | Where-Object { $_.MainWindowHandle -ne 0 -and $_.ProcessName -notin "explorer", "steam", "steamwebhelper" }) { [U]::ShowWindow($pr.MainWindowHandle, 6) | Out-Null }
$p = Start-Process $Exe -PassThru; $null = Until { [U]::Shown("Dock") } 20; Start-Sleep 4; Key 0x1B; Close-Settings
function Main-Window($name) { $best = [IntPtr]::Zero; $size = 40000; foreach ($q in Get-Process $name -ErrorAction SilentlyContinue) { $h = $q.MainWindowHandle; if ($h -eq [IntPtr]::Zero) { continue }; $r = Rect $h; $a = ($r[2] - $r[0]) * ($r[3] - $r[1]); if ($a -gt $size) { $best = $h; $size = $a } }; $best }
function Top($n, $h) { $r = Rect $h; $x = [math]::Max(0, $r[0]); $w = [math]::Min($W, $r[2]) - $x; $b = New-Object System.Drawing.Bitmap $w, 110; $g = [System.Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($x, [math]::Max(0, $r[1] - 32), 0, 0, $b.Size); $g.Dispose(); $b.Save("$Out/$n.png"); $b.Dispose() }
foreach ($a in $apps | Sort-Object { [int][bool]$_.early }) {
  if (-not (Test-Path $a.exe)) { "$($a.n): not there"; continue }
  if (-not $a.early) { if ($a.a) { Start-Process $a.exe -ArgumentList $a.a } else { Start-Process $a.exe } }
  $null = Until { (Main-Window $a.own) -ne [IntPtr]::Zero } 40; if ($a.slow) { $null = Until { $h = Main-Window $a.own; $h -ne [IntPtr]::Zero -and ((Rect $h)[2] - (Rect $h)[0]) -gt 700 } 60 }; Start-Sleep 8; $h = Main-Window $a.own
  if ($h -eq [IntPtr]::Zero) { "$($a.n): no window"; Shot "$($a.n)-none"; continue }
  [U]::SetForegroundWindow($h) | Out-Null; Start-Sleep 3
  "$($a.n): $([U]::Class($h)) '$([U]::Text($h))' at $([U]::Frame($h)) strip $([U]::Bounds('', [U]::Strip($h))), after $(At)"; Top "$($a.n)-1" $h; Shot "$($a.n)-whole"
  [U]::ShowWindow($h, 3) | Out-Null; Start-Sleep 3; "  zoomed $([U]::IsZoomed($h)): $([U]::Frame($h)) strip $([U]::Bounds('', [U]::Strip($h)))"; Top "$($a.n)-2" $h
  if (-not $a.early) { Get-Process $a.own -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue }; Start-Sleep 1
}
Get-Content $Log -ErrorAction SilentlyContinue | Select-String "frame: |still covers|crashed|stuck" | ForEach-Object { $_.Line.Substring(11, [math]::Min(230, $_.Line.Length - 11)) } | Select-Object -Last 60
Shot "99-end"
Stop-Process $p -Force
Finish
