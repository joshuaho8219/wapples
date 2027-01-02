# For the tests of Qwen: ways to ask it something, and to look up what came of that.
. "$PSScriptRoot/lib.ps1"
$env:WAPPLES_MOTION = "1"; Add-Type -AssemblyName System.Speech
$cfg = "$env:APPDATA/Wapples/settings.json"; New-Item (Split-Path $cfg) -ItemType Directory -Force | Out-Null
$ai = "$env:LOCALAPPDATA/Wapples/ai"; $tmp = "$env:TEMP/qwen-test"; New-Item $tmp -ItemType Directory -Force | Out-Null
function App($id) { [U]::Find("WapplesApp.$id") }
# The panel is no window like those of the others
function Open-Panel { [U]::Shown("Qwen") }
function Ask-For($id, $what = "") { $a = @("--app", $id); if ($what) { $a += "`"$what`"" }; Start-Process $Exe -ArgumentList $a }
function Start-With($more) {
  Get-Process wapples, llama-server -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
  ('{"welcomed":true,"desktop":{"icons":false},"assistant":{"mind":"' + $Mind + '"' + $more + '}}') | Set-Content $cfg
  $script:p = Start-Process $Exe -PassThru; $null = Until { [U]::Shown("Menu Bar") } 20; Start-Sleep 3
}
function Lines { @(Get-Content $Log -ErrorAction SilentlyContinue).Count }
# Everything in the log after this many lines that has one of these words in it
function After($n, $what) { @(Get-Content $Log -ErrorAction SilentlyContinue | Select-Object -Skip $n | Select-String $what) }
function Panel { "$(Last-Log 'window Qwen:')" }
# Click on something in the panel, by the beginning of its name
function Tap($name) {
  # It may still be on its way
  $like = "(?:: |; )$name[^=;]*=(-?\d+),(-?\d+)"; $null = Until { (Panel) -match $like } 5
  if ((Panel) -notmatch $like) { Write-Host "no $name in: $(Panel)"; return $false }
  Click ([int]$Matches[1]) ([int]$Matches[2]); Start-Sleep -Milliseconds 400; $true
}
# Ask something by keyboard, and wait until it is done. Returns what it said and did
function Ask($text, $secs = 150, [switch]$Keep) {
  $null = Until { (Panel) -match "Ask Qwen=" } 60
  if (-not $Keep -and (Panel) -match "New Conversation=") { $null = Tap "New Conversation" }
  $n = Lines; $null = Tap "Ask Qwen"; Write-Keys $text; Start-Sleep -Milliseconds 300; $t = [Diagnostics.Stopwatch]::StartNew(); Write-Keys "{ENTER}"
  $null = Until { (After $n " done: ").Count -gt 0 } $secs; Start-Sleep -Milliseconds 700
  $a = "$(After $n ' done: ' | Select-Object -Last 1)" -replace "^.*? done: ", ""
  Write-Host "asked: $text -- after $([math]::Round($t.Elapsed.TotalSeconds - 0.7, 1)) s: $a"; $a
}
function Say($text, $file, $quiet = 2) {
  $s = New-Object System.Speech.Synthesis.SpeechSynthesizer
  $f = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo 16000, ([System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen), ([System.Speech.AudioFormat.AudioChannel]::Mono)
  $s.SetOutputToWaveFile($file, $f); $b = New-Object System.Speech.Synthesis.PromptBuilder
  $b.AppendBreak([TimeSpan]::FromSeconds($quiet)); foreach ($t in $text) { $b.AppendText($t); $b.AppendBreak([TimeSpan]::FromSeconds(1.1)) }; $b.AppendBreak([TimeSpan]::FromSeconds(4)); $s.Speak($b); $s.Dispose()
}
# The main window of whatever has this in its title, and the end of Qwen's process, not only of its panel
function Titled($t) { $q = Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowTitle -match $t } | Select-Object -First 1; if ($q) { $q.MainWindowHandle } else { [IntPtr]::Zero } }
function End-Qwen { $win = [U]::Find("WapplesApp.qwen.Core"); if ($win -ne [IntPtr]::Zero) { Close-It $win }; $null = Until { [U]::Find("WapplesApp.qwen.Core") -eq [IntPtr]::Zero } 10 }
function Kept($name) { Get-Content "$env:APPDATA/Wapples/$name.json" -Raw -ErrorAction SilentlyContinue | ConvertFrom-Json -ErrorAction SilentlyContinue }
function Engines { @(Get-Process llama-server -ErrorAction SilentlyContinue) }
function Cam($name) { Shot $name }
# What the machine itself has open is not of interest
foreach ($c in "CASCADIA_HOSTING_WINDOW_CLASS", "ConsoleWindowClass") { $win = [U]::Find($c); if ($win -ne [IntPtr]::Zero) { [U]::ShowWindow($win, 6) | Out-Null } }
