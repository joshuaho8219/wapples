param([string]$Stage = "plain")
$ErrorActionPreference = "Continue"; $ProgressPreference = "SilentlyContinue"
$t0 = Get-Date
function Say($s) { Write-Host ("{0,4:n0} {1}" -f ((Get-Date) - $t0).TotalSeconds, $s) }
function Pods([string]$what) {
  $p = Start-Process .\wapples.exe "--airpods $what" -Wait -PassThru -RedirectStandardOutput pods.txt
  foreach ($l in Get-Content pods.txt) { Say "  | $l" }; Say "  ($($p.ExitCode))"
}
function Brief { Start-Process .\wapples.exe "--airpods json" -Wait -RedirectStandardOutput pods.txt; $j = Get-Content pods.txt -Raw | ConvertFrom-Json
  foreach ($p in $j.pairs) { Say "  = $($p.name) id $($p.id.ToString('x')) $($p.link) $($p.reach) out $($p.output) L $($p.left.percent) R $($p.right.percent) C $($p.case.percent) places $($p.places) lid $($p.lid) set $($p.set.PSObject.Properties.Count) studio $($p.studio) listens $($p.listens) '$($p.trouble)'" }
  Say "  = helper $($j.helper | ConvertTo-Json -Compress) $($j.version) radio $($j.radio)" }
function Sim([string]$line) {
  $c = [Net.Sockets.TcpClient]::new("127.0.0.1", 3241); $s = $c.GetStream(); $w = [IO.StreamWriter]::new($s); $r = [IO.StreamReader]::new($s)
  $w.WriteLine($line); $w.Flush(); $a = $r.ReadLine(); $c.Close(); $j = $a | ConvertFrom-Json
  Say "  ~ up $($j.up) connected $($j.connected) played $($j.played) streams $($j.streams | ConvertTo-Json -Compress) heard $($j.heard.Count) $($j.error)"; $script:sim = $j }
function Devices($what) { Get-PnpDevice -PresentOnly | Where-Object { $_.InstanceId -match $what } | ForEach-Object { Say "  device $($_.Class) $($_.Status) '$($_.FriendlyName)' $($_.InstanceId) $($_.Problem)" } }
function Log($n = 90, $what = ".") { Get-Content "$env:LOCALAPPDATA\Wapples\wapples.log" -ErrorAction Ignore | Select-String $what | Select-String -NotMatch "taskbar button|dock slots|bar cells|desktop icons|frame:" | Select-Object -Last $n | ForEach-Object { Say "  log $_" } }
Say "start $Stage"
Set-Service Audiosrv -StartupType Automatic; Start-Service AudioEndpointBuilder, Audiosrv
Get-Service Audiosrv, AudioEndpointBuilder | ForEach-Object { Say "service $($_.Name): $($_.Status)" }
$env:PODS_DEBUG = "1"
Invoke-WebRequest "https://github.com/vadimgrn/usbip-win2/releases/download/v.0.9.8.1/USBip-0.9.8.1-x64.exe" -OutFile usbip.exe
$p = Start-Process .\usbip.exe "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART" -PassThru -Wait; Say "usbip installed ($($p.ExitCode))"
pip install -q bumble 2>&1 | Select-Object -Last 1
$exe = "C:\Program Files\USBip\usbip.exe"
$sim = Start-Process python "-u simulate.py" -WorkingDirectory "$PWD\tests\pods" -RedirectStandardOutput sim.txt -RedirectStandardError sim.err -PassThru -WindowStyle Hidden
for ($i = 0; $i -lt 40 -and !(Select-String ready sim.txt -Quiet); $i++) { Start-Sleep -Milliseconds 500 }
& $exe attach -r 127.0.0.1 -b 1-1 2>&1 | ForEach-Object { Say "attach: $_" }
for ($i = 0; $i -lt 40 -and !(Get-PnpDevice -PresentOnly -Class Bluetooth -ErrorAction Ignore | Where-Object FriendlyName -match "Generic Bluetooth Adapter"); $i++) { Start-Sleep -Milliseconds 500 }
Say "adapter there"; Devices "VID_1209|^BTH"
New-Item -ItemType Directory -Force "$env:APPDATA\Wapples" | Out-Null
'{"welcomed":true}' | Set-Content "$env:APPDATA\Wapples\settings.json"
$env:WAPPLES_VERBOSE = "1"
Start-Process .\wapples.exe; Start-Sleep 4
Say "---- pairing"; Pods "pair"; Start-Sleep 8; Brief
Say "---- devices"; Devices "^BTH|^SWD\\MMDEVAPI|^SWD\\RADIO"
Start-Process .\wapples.exe "--facts sound" -Wait -RedirectStandardOutput f.txt; Get-Content f.txt | ForEach-Object { Say "  $_" }
Sim '{"do":"none"}'
if ($Stage -eq "helper") {
  Say "---- the helper"
  Invoke-WebRequest "https://github.com/Liu223344/super-airpods/releases/download/0.6.1/super-airpods.exe" -OutFile sa.exe
  New-Item -Force HKLM:\SOFTWARE\WPods\Service | Out-Null
  Set-ItemProperty HKLM:\SOFTWARE\WPods\Service RadioInstanceId "USB\VID_1209&PID_0001\000000000001"
  $p = Start-Process .\sa.exe "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /FROMSERVICE=1 /MERGETASKS=`"!startup,!desktopicon`" /LOG=`"$PWD\sa.log`"" -PassThru -Wait; Say "helper installed ($($p.ExitCode))"
  Start-Sleep 12
  & "C:\Program Files\wair-pods\wair-service.exe" --status 2>&1 | ForEach-Object { Say "  status $_" }
  Devices "VID_1209|^BTHENUM|^BTHHF|^SWD\\MMDEVAPI"; Brief
}
Say "---- worn"; Sim '{"do":"lid","open":true}'; Start-Sleep 2; Brief; Sim '{"do":"wear","left":"ear","right":"ear"}'; Start-Sleep 2; Brief
Say "---- play"; $pl = [Media.SoundPlayer]::new("C:\Windows\Media\Alarm01.wav"); $pl.PlayLooping(); Start-Sleep 5; Sim '{"do":"none"}'; Start-Sleep 1; $pl.Stop(); Brief
if ($Stage -eq "helper") {
  Say "---- modes"; Sim '{"do":"forget"}'; Pods "transparency"; Start-Sleep 1; Brief; Sim '{"do":"none"}'; $script:sim.heard | ForEach-Object { Say "    heard $_" }
  Sim '{"do":"mode","mode":4}'; Start-Sleep 1; Pods ""
  Say "---- microphone"; Sim '{"do":"forget"}'; Devices "^SWD\\MMDEVAPI|WPODS"
  .\pods.exe hear "Test AirPods" 6 | ForEach-Object { Say "  mic: $_" }; Sim '{"do":"none"}'; $script:sim.heard | ForEach-Object { Say "    heard $_" }
  Brief; Start-Sleep 2; Sim '{"do":"none"}'
}
Say "---- disconnect"; Pods "disconnect"; Start-Sleep 7; Brief; Sim '{"do":"none"}'
Say "---- connect"; Pods "connect"; Start-Sleep 10; Brief; Sim '{"do":"none"}'; Devices "^SWD\\MMDEVAPI"
Say "---- out of reach"; Pods "disconnect"; Start-Sleep 6; Sim '{"do":"awake","on":false}'; Pods "connect"; Start-Sleep 18; Brief; Sim '{"do":"awake","on":true}'
Say "---- in the case"; Sim '{"do":"wear","left":"case","right":"case"}'; Sim '{"do":"lid","open":false}'; Start-Sleep 2; Sim '{"do":"lid","open":true}'; Start-Sleep 3; Brief
Say "---- logs"; Log
Start-Process .\wapples.exe "--quit" -Wait; Start-Sleep 6
Get-Process wapples -ErrorAction Ignore | ForEach-Object { Say "still there: $($_.Id)" }
if ($Stage -eq "helper") { Get-Content "C:\ProgramData\WPods\logs\service.log" | Select-String -NotMatch "\[hci\]" | Select-Object -Last 70 | ForEach-Object { Say "  svc $_" } }
Get-Content sim.txt | Select-String -NotMatch "never heard of|event 13|event 3e|HCI_READ|event 0e" | Select-Object -Last 260 | ForEach-Object { Say "  sim $_" }
Get-Content sim.err | Select-Object -Last 20 | ForEach-Object { Say "  ! $_" }
Say "end"
