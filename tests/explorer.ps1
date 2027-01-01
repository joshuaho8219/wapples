# Temporary: which of the things that Wapples does Explorer does not stand when it starts again.
param([string]$Exe)
$k = "HKLM:\SOFTWARE\Microsoft\Windows\Windows Error Reporting\LocalDumps\explorer.exe"; New-Item $k -Force | Out-Null
Set-ItemProperty $k DumpFolder "C:\dumps"; Set-ItemProperty $k DumpType 2 -Type DWord; Set-ItemProperty $k DumpCount 2 -Type DWord; New-Item C:\dumps -ItemType Directory -Force | Out-Null
$cfg = "$env:APPDATA\Wapples\settings.json"; New-Item (Split-Path $cfg) -ItemType Directory -Force | Out-Null; $log = "$env:LOCALAPPDATA\Wapples\wapples.log"; $env:WAPPLES_VERBOSE = "1"
function Crashes($since) { @(Get-WinEvent -FilterHashtable @{ LogName = "Application"; Id = 1000; StartTime = $since } -ErrorAction SilentlyContinue | Where-Object { $_.Message -match "explorer" }).Count }
"build $([Environment]::OSVersion.Version)"; $first = $true
foreach ($skip in "", "a", "b", "c", "d", "e", "f", "g", "h", "i", "p", "ef", "") {
  Get-Process wapples -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1; if (-not (Get-Process explorer -ErrorAction SilentlyContinue)) { Start-Process explorer.exe }; Start-Sleep 5
  '{"welcomed":true}' | Set-Content $cfg; $env:WAPPLES_SKIP = $skip; $n = @(Get-Content $log -ErrorAction SilentlyContinue).Count; Start-Process $Exe; Start-Sleep 5; $t = Get-Date; $m = @(Get-Content $log).Count
  Stop-Process -Name explorer -Force; Start-Sleep 9; $c = Crashes $t
  "without '$skip': $c crashes, Explorer running for $((Get-Process explorer -ErrorAction SilentlyContinue | ForEach-Object { [int]((Get-Date) - $_.StartTime).TotalSeconds }) -join ' ') s"
  if ($first) { $first = $false; "---- what was said"; Get-Content $log | Select-Object -Skip $m | Select-String "tray:|appbar request|taskbar|Explorer|button" | Select-Object -First 70 | ForEach-Object { "  $_" } }
}
Get-Process wapples -ErrorAction SilentlyContinue | Stop-Process -Force
$cdb = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\Debuggers\x64\cdb.exe" -ErrorAction SilentlyContinue
$d = Get-ChildItem C:\dumps\*.dmp | Select-Object -First 1; "==== $($d.Name)"; & $cdb.FullName -z $d.FullName -y "srv*C:\sym*https://msdl.microsoft.com/download/symbols" -c ".ecxr;!gle;kv 45;.exr -1;~*kc 12;q" 2>&1 | Select-String -NotMatch "^\s*$|Extension|Repository|Gallery" | Select-Object -First 330 | ForEach-Object { "$_".Substring(0, [Math]::Min(250, "$_".Length)) }
