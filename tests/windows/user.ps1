# An ordinary user, who is signed in to a session of their own, as on most computers. The other tests run with an
# administrator's rights. Signs somebody in through Remote Desktop to this same computer, and there has the test
# for live glass and for recorders run.
param([string]$Exe, [string]$Out = "shots")
. "$PSScriptRoot/lib.ps1"
$env:WAPPLES_VERBOSE = "1"
$d = "C:\ordinary"; New-Item -ItemType Directory -Force $d | Out-Null
Copy-Item $Exe, (Join-Path (Split-Path $Exe) "recorder.exe") $d; Copy-Item "$PSScriptRoot/*.ps1" $d
icacls $d /grant "Everyone:(OI)(CI)F" /T | Out-Null
@'
$d = "C:\ordinary"; $env:WAPPLES_VERBOSE = "1"
"user $env:USERNAME, session $((Get-Process -Id $PID).SessionId); $((whoami /groups | Select-String 'Mandatory Label') -replace '\s+', ' ')" > "$d\inner.txt"
& "$d\live.ps1" -Exe "$d\wapples.exe" -Out "$d\shots" -Quick *> "$d\live.txt"
"done" | Set-Content "$d\done.txt"
'@ | Set-Content "$d\inner.ps1" -Encoding utf8

# ---- Somebody new, with no more rights than anybody
$pw = "Wa1!" + [guid]::NewGuid().ToString("N").Substring(0, 10)
net user wtest $pw /add | Out-Null; net localgroup "Remote Desktop Users" wtest /add | Out-Null
$ts = "HKLM:\SYSTEM\CurrentControlSet\Control\Terminal Server"
Set-ItemProperty $ts fDenyTSConnections 0; Set-ItemProperty "HKLM:\SYSTEM\CurrentControlSet\Control\Lsa" DisableLoopbackCheck 1
New-Item -Force "HKLM:\SOFTWARE\Policies\Microsoft\Windows\OOBE" | Out-Null; Set-ItemProperty "HKLM:\SOFTWARE\Policies\Microsoft\Windows\OOBE" DisablePrivacyExperience 1
$sys = "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System"; Set-ItemProperty $sys EnableFirstLogonAnimation 0; Set-ItemProperty $sys dontdisplaylastusername 1
Enable-NetFirewallRule -DisplayGroup "Remote Desktop" -ErrorAction SilentlyContinue
New-Item -Force "HKCU:\Software\Microsoft\Terminal Server Client" | Out-Null; Set-ItemProperty "HKCU:\Software\Microsoft\Terminal Server Client" AuthenticationLevelOverride 0
cmdkey /generic:TERMSRV/127.0.0.2 "/user:$env:COMPUTERNAME\wtest" "/pass:$pw" | Out-Null
function Theirs { Get-Process explorer -IncludeUserName -ErrorAction SilentlyContinue | Where-Object { $_.UserName -like "*wtest" } }
function Connect($ssp) {
  Set-ItemProperty "$ts\WinStations\RDP-Tcp" UserAuthentication $ssp; Set-ItemProperty "$ts\WinStations\RDP-Tcp" SecurityLayer (2 * $ssp); Restart-Service TermService -Force; Start-Sleep 3
  "screen mode id:i:1","desktopwidth:i:1920","desktopheight:i:1080","session bpp:i:32","enablecredsspsupport:i:$ssp","authentication level:i:0","prompt for credentials:i:0","redirectclipboard:i:0","redirectprinters:i:0","redirectsmartcards:i:0","redirectdrives:i:0","audiomode:i:2","allow desktop composition:i:1","allow font smoothing:i:1","disable wallpaper:i:0" | Set-Content "$([Environment]::GetFolderPath('MyDocuments'))\Default.rdp" -Encoding unicode
  Start-Process mstsc "/v:127.0.0.2" -PassThru
}
$m = Connect 1; foreach ($i in 1..15) { Start-Sleep 2; if (Theirs) { break } }; Shot "a-outer"
if (-not (Theirs)) {
  "saved credentials did not do it"; Stop-Process $m -Force -ErrorAction SilentlyContinue; $m = Connect 0; Start-Sleep 9; $m.Refresh(); [U]::SetForegroundWindow($m.MainWindowHandle) | Out-Null; Start-Sleep 1; Shot "a2-outer"
  Write-Keys "wtest{TAB}"; Start-Sleep -Milliseconds 400; Write-Keys ($pw -replace '([+^%~(){}\[\]])', '{$1}'); Start-Sleep -Milliseconds 400; Shot "a3-outer"; Write-Keys "{ENTER}"
  foreach ($i in 1..25) { Start-Sleep 2; if (Theirs) { break } }; Shot "a4-outer"
}
Check "somebody ordinary can sign in" ([bool](Theirs)); "their Explorer: $((Theirs | ForEach-Object { "$($_.Id) in session $($_.SessionId)" }) -join ', ')"; qwinsta
if (Theirs) {
  Start-Sleep 12; Shot "b-outer"
  $a = New-ScheduledTaskAction -Execute "C:\Program Files\PowerShell\7\pwsh.exe" -Argument "-NoProfile -ExecutionPolicy Bypass -File $d\inner.ps1"
  $who = New-ScheduledTaskPrincipal -UserId "$env:COMPUTERNAME\wtest" -LogonType Interactive -RunLevel Limited
  Register-ScheduledTask wapples-test -Action $a -Principal $who -Settings (New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries) | Out-Null; Start-ScheduledTask wapples-test
  foreach ($i in 1..130) { if (Test-Path "$d\done.txt") { break }; Start-Sleep 2; if ($i -eq 20) { Shot "c-later" } }
  "finished: $(Test-Path "$d\done.txt"); task: $((Get-ScheduledTaskInfo wapples-test).LastTaskResult)"; Shot "d-outer"
  $i = "$(Get-Content "$d\inner.txt" -ErrorAction SilentlyContinue)"; $i; $l = @(Get-Content "$d\live.txt" -ErrorAction SilentlyContinue | Where-Object { $_ -notlike "@@*" }); "---- their test"; $l; "---- end of their test"
  Check "with no more rights than anybody" ($i -match "S-1-16-8192"); Check "live glass works for them, and recorders see it" ($l -contains "0 failed")
  $sid = (Theirs | Select-Object -First 1).SessionId; if ($sid) { logoff $sid }; Start-Sleep 3
}
Stop-Process $m -Force -ErrorAction SilentlyContinue; Copy-Item "$d\shots\*.png" $Out -ErrorAction SilentlyContinue
Finish
exit $script:fail
