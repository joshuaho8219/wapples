# Temporary: why Explorer ends again right after it has been started, with Wapples running or without.
param([string]$Exe)
$k = "HKLM:\SOFTWARE\Microsoft\Windows\Windows Error Reporting\LocalDumps\explorer.exe"; New-Item $k -Force | Out-Null
Set-ItemProperty $k DumpFolder "C:\dumps"; Set-ItemProperty $k DumpType 2 -Type DWord; Set-ItemProperty $k DumpCount 12 -Type DWord; New-Item C:\dumps -ItemType Directory -Force | Out-Null
$cfg = "$env:APPDATA\Wapples\settings.json"; New-Item (Split-Path $cfg) -ItemType Directory -Force | Out-Null
"build $([Environment]::OSVersion.Version) explorer: $(@(Get-Process explorer -ErrorAction SilentlyContinue).Count)"
function Crashes($since) { @(Get-WinEvent -FilterHashtable @{ LogName = "Application"; Id = 1000; StartTime = $since } -ErrorAction SilentlyContinue | Where-Object { $_.Message -match "explorer" }).Count }
function Round($name, $settings, [switch]$Long, $times = 2) {
  Get-Process wapples -ErrorAction SilentlyContinue | Stop-Process -Force; if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { Start-Process explorer.exe }; Start-Sleep 6
  if ($settings) { $settings | Set-Content $cfg; Start-Process $Exe; Start-Sleep 7 }
  foreach ($i in 1..$times) {
    $t = Get-Date
    if ($Long) { $end = (Get-Date).AddSeconds(20); while ((Get-Date) -lt $end) { Get-Process explorer -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep -Milliseconds 100 } } else { Stop-Process -Name explorer -Force }
    Start-Sleep 3; if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { "   (nobody started it again)"; Start-Process explorer.exe }; $t = Get-Date; Start-Sleep 12
    "${name}$(if ($Long) { ', gone for long' }): $(Crashes $t) crashes, running: $((Get-Process explorer -ErrorAction SilentlyContinue | ForEach-Object { [int]((Get-Date) - $_.StartTime).TotalSeconds }) -join ' ') s"
  }
}
Round "without Wapples" ""
Round "with Wapples" '{"welcomed":true}'
Round "without hiding the taskbar" '{"welcomed":true,"hide_taskbar":false}'
Round "without tray icons" '{"welcomed":true,"bar":{"tray_icons":false}}'
Round "without Wapples" "" -Long -times 1
Round "with Wapples" '{"welcomed":true}' -Long -times 1
Get-Process wapples -ErrorAction SilentlyContinue | Stop-Process -Force
Get-Content "$env:LOCALAPPDATA\Wapples\wapples.log" | Select-String "taskbar|Explorer" | Select-Object -Last 12 | ForEach-Object { "$_" }
$cdb = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\Debuggers\x64\cdb.exe" -ErrorAction SilentlyContinue; "debugger: $cdb"
Get-ChildItem C:\dumps | ForEach-Object { "$($_.Name) $($_.Length) $($_.LastWriteTime.ToString('HH:mm:ss'))" }
foreach ($d in Get-ChildItem C:\dumps\*.dmp | Select-Object -First 2) { "==== $($d.Name)"; & $cdb.FullName -z $d.FullName -y "srv*C:\sym*https://msdl.microsoft.com/download/symbols" -c ".ecxr;kc 45;!analyze -v;q" 2>&1 | Select-String -NotMatch "^\s*$" | Select-Object -First 170 | ForEach-Object { "$_".Substring(0, [Math]::Min(220, "$_".Length)) } }
