# For now: when does Qwen's panel not come back?
param([string]$Exe, [string]$Out = "shots", [string]$Mind = "qwen-0.8b")
. "$PSScriptRoot/../tests/windows/qwen.ps1"
function State($what) {
  $q = Get-CimInstance Win32_Process -Filter "Name='wapples.exe'" | Where-Object { $_.CommandLine -match "--app qwen" } | Select-Object -First 1
  "$what -- panel shown: $(Open-Panel); process: $($q.ProcessId); in front: $([U]::Class([U]::GetForegroundWindow())) '$([U]::Text([U]::GetForegroundWindow()))'; last: $((Panel).Substring(0, [math]::Min(120, (Panel).Length)))"
}
Start-With ""; $t = [Diagnostics.Stopwatch]::StartNew(); Ask-For "qwen"; $null = Until { (Open-Panel) -and (Panel) } 15; Start-Sleep 1; $null = Tap "See the screen"; $null = Tap "Understand speech"; $null = Tap "Download"
$ok = Until { (Panel) -match "Ask Qwen=" } 600; "fetched: $ok after $([int]$t.Elapsed.TotalSeconds) s"; After 0 "fetch", "nothing comes", "trying again", "no answer" | ForEach-Object { "$_" }
$null = Until { (After 0 "how to begin").Count -gt 0 } 120; State "at the beginning"
"The library opens at nine, and children pay nothing." | Set-Content "$tmp/text.txt"
function Round($name, $deed, [double]$wait, [switch]$Select, [switch]$Kill) {
  Ask-For "qwen"; Start-Sleep 2; $null = Ask $deed 60; Start-Sleep -Milliseconds 300; State "$name, done"
  if ($Kill) { foreach ($a in "calculator", "textedit") { if ((App $a) -ne [IntPtr]::Zero) { $q = 0; [U]::GetWindowThreadProcessId((App $a), [ref]$q) | Out-Null; Stop-Process -Id $q -Force } } }
  $np = Start-Process notepad "$tmp/text.txt" -PassThru; Start-Sleep 3; $win = Titled "text"; [U]::SetForegroundWindow($win) | Out-Null; Start-Sleep 1; if ($Select) { Write-Keys "^a" }; Start-Sleep $wait; State "$name, before"
  $n = Lines; Ask-For "qwen"; foreach ($i in 1..6) { Start-Sleep 1; State "$name, $i s after" }; Cam ($name -replace "[^\w]", "-"); After $n "." | Where-Object { "$_" -notmatch "bar cells|dock slots|edge:|frames," } | Select-Object -First 12 | ForEach-Object { "   $("$_".Substring(0, [math]::Min(230, "$_".Length)))" }
  Stop-Process $np -Force -ErrorAction SilentlyContinue; foreach ($a in "calculator", "textedit") { if ((App $a) -ne [IntPtr]::Zero) { Close-It (App $a) } }; Start-Sleep 1
}
Round "calculator, selected" "open calculator" 1 -Select
Round "calculator, nothing selected" "open calculator" 1
Round "calculator, selected, long after" "open calculator" 6 -Select
Round "textedit, selected" "open textedit" 1 -Select
Round "calculator, selected, gone" "open calculator" 1 -Select -Kill
Round "no window, selected" "what is 2 + 2" 1 -Select
"---- crashes"; Get-WinEvent -FilterHashtable @{ LogName = "Application"; Id = 1000, 1001, 1002, 1026 } -MaxEvents 12 -ErrorAction SilentlyContinue | Where-Object { $_.Message -match "wapples" } | ForEach-Object { "$($_.TimeCreated) $($_.Id) $($_.Message -replace '\s+', ' ')" } | ForEach-Object { $_.Substring(0, [math]::Min(600, $_.Length)) }
& $Exe --quit | Out-Null
Finish
exit 0
