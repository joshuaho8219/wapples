# Temporary: real programs with title bars of their own making, and what becomes of their buttons.
param([string]$Exe = "wapples.exe", [string]$Out = "shots")
. "$PSScriptRoot/lib.ps1"
$temp = "$env:TEMP/apps"; New-Item -ItemType Directory -Force $temp | Out-Null; $la = $env:LOCALAPPDATA; $pf = $env:ProgramFiles; $x86 = ${env:ProgramFiles(x86)}
$apps = @(
  @{ n = "Discord"; url = "https://discord.com/api/downloads/distributions/app/installers/latest?channel=stable&platform=win&arch=x64"; file = "discord.exe"; put = "-s"; exe = "$la\Discord\Update.exe"; a = "--processStart Discord.exe"; own = "Discord" },
  @{ n = "GitHubDesktop"; url = "https://central.github.com/deployments/desktop/desktop/latest/win32"; file = "ghd.exe"; put = "-s"; exe = "$la\GitHubDesktop\GitHubDesktop.exe"; a = ""; own = "GitHubDesktop" },
  @{ n = "Code"; url = "https://update.code.visualstudio.com/latest/win32-x64-archive/stable"; file = "code.zip"; exe = "$temp\code\Code.exe"; a = "--user-data-dir $temp\code-data --disable-workspace-trust"; own = "Code" },
  @{ n = "Telegram"; url = "https://telegram.org/dl/desktop/win64_portable"; file = "telegram.zip"; exe = "$temp\telegram\Telegram\Telegram.exe"; a = ""; own = "Telegram" },
  @{ n = "Steam"; url = "https://cdn.cloudflare.steamstatic.com/client/installer/SteamSetup.exe"; file = "steam.exe"; put = "/S"; exe = "$x86\Steam\steam.exe"; a = ""; own = "steamwebhelper"; early = $true },
  @{ n = "Brave"; url = "https://github.com/brave/brave-browser/releases/latest/download/BraveBrowserStandaloneSilentSetup.exe"; file = "brave.exe"; put = ""; exe = "$pf\BraveSoftware\Brave-Browser\Application\brave.exe"; a = "--user-data-dir=$temp\brave-data --no-first-run about:blank"; own = "brave" },
  @{ n = "Zen"; url = "https://github.com/zen-browser/desktop/releases/latest/download/zen.installer.exe"; file = "zen.exe"; put = "/S"; exe = "$pf\Zen Browser\zen.exe"; a = ""; own = "zen" }
)
"start"
$t0 = Get-Date
foreach ($a in $apps) { $a.get = Start-Process curl.exe -ArgumentList "-sL", "--max-time", "100", "-o", "$temp\$($a.file)", "`"$($a.url)`"" -PassThru -WindowStyle Hidden; $null = $a.get.Handle }
foreach ($a in $apps) {
  $null = $a.get.WaitForExit(110000); $f = Get-Item "$temp\$($a.file)" -ErrorAction SilentlyContinue; "$($a.n): $([math]::Round($f.Length / 1MB, 1)) MB"
  if ($a.file -like "*.zip") { $a.in = Start-Process tar -ArgumentList "-xf", $f.FullName, "-C", (New-Item -ItemType Directory -Force "$temp\$($a.n.ToLower())").FullName -PassThru -WindowStyle Hidden }
  elseif ($a.put) { $a.in = Start-Process $f.FullName -ArgumentList $a.put -PassThru } else { $a.in = Start-Process $f.FullName -PassThru }
}
foreach ($a in $apps) { if ($a.in) { $null = $a.in.WaitForExit(60000) }; "$($a.n) installed: $(Test-Path $a.exe)"; if ($a.early -and (Test-Path $a.exe)) { Start-Process $a.exe } }
"ready after $([int]((Get-Date) - $t0).TotalSeconds) s"; Start-Sleep 5
foreach ($a in $apps | Where-Object { -not $_.early }) { Get-Process $a.own -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue }
foreach ($pr in Get-Process | Where-Object { $_.MainWindowHandle -ne 0 -and $_.ProcessName -notin "explorer", "steam", "steamwebhelper" }) { [U]::ShowWindow($pr.MainWindowHandle, 6) | Out-Null }
$p = Start-Process $Exe -PassThru; $null = Until { [U]::Shown("Dock") } 20; Start-Sleep 4; Key 0x1B; Close-Settings
function Main-Window($name) { $best = [IntPtr]::Zero; $size = 40000; foreach ($q in Get-Process $name -ErrorAction SilentlyContinue) { $h = $q.MainWindowHandle; if ($h -eq [IntPtr]::Zero) { continue }; $r = Rect $h; $a = ($r[2] - $r[0]) * ($r[3] - $r[1]); if ($a -gt $size) { $best = $h; $size = $a } }; $best }
function Top($n, $h) { $r = Rect $h; $x = [math]::Max(0, $r[0]); $w = [math]::Min($W, $r[2]) - $x; $b = New-Object System.Drawing.Bitmap $w, 110; $g = [System.Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($x, [math]::Max(0, $r[1] - 32), 0, 0, $b.Size); $g.Dispose(); $b.Save("$Out/$n.png"); $b.Dispose() }
foreach ($a in $apps | Sort-Object { [int][bool]$_.early }) {
  if (-not (Test-Path $a.exe)) { "$($a.n): not there"; continue }
  if (-not $a.early) { if ($a.a) { Start-Process $a.exe -ArgumentList $a.a } else { Start-Process $a.exe } }
  $null = Until { (Main-Window $a.own) -ne [IntPtr]::Zero } 30; Start-Sleep 7; $h = Main-Window $a.own
  if ($h -eq [IntPtr]::Zero) { "$($a.n): no window"; continue }
  [U]::SetForegroundWindow($h) | Out-Null; Start-Sleep 3
  "$($a.n): $([U]::Class($h)) '$([U]::Text($h))' at $([U]::Frame($h)) strip $([U]::Bounds('', [U]::Strip($h)))"; Top "$($a.n)-1" $h
  [U]::ShowWindow($h, 3) | Out-Null; Start-Sleep 3; "  zoomed $([U]::IsZoomed($h)): $([U]::Frame($h)) strip $([U]::Bounds('', [U]::Strip($h)))"; Top "$($a.n)-2" $h
  if ($a.n -in "Discord", "Steam") { Shot "$($a.n)-whole" }
  if (-not $a.early) { Get-Process $a.own -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue }; Start-Sleep 1
}
Get-Content $Log -ErrorAction SilentlyContinue | Select-String "frame: |still covers" | ForEach-Object { $_.Line.Substring(11, [math]::Min(230, $_.Line.Length - 11)) } | Select-Object -Last 60
"end"
Finish
