$ErrorActionPreference = "Continue"; $ProgressPreference = "SilentlyContinue"
function Say($s) { Write-Host $s }
Say "start"
$os = Get-CimInstance Win32_OperatingSystem; Say "$($os.Caption) $($os.Version) $env:PROCESSOR_ARCHITECTURE"
Get-Service bthserv, BTAGService, BthAvctpSvc, BluetoothUserService*, DeviceAssociationService -ErrorAction Ignore | ForEach-Object { Say "service $($_.Name): $($_.Status), $($_.StartType)" }
foreach ($f in "bth.inf", "bthleenum.inf", "microsoft_bluetooth_a2dp.inf", "microsoft_bluetooth_hfp.inf", "microsoft_bluetooth_avrcptransport.inf", "bthpan.inf", "tdibth.inf") { Say "$f $(Test-Path C:\Windows\INF\$f)" }
foreach ($f in "bthusb.sys", "bthport.sys", "BthA2dp.sys", "BthHfEnum.sys", "BthEnum.sys", "BTHMINI.SYS", "BthLEEnum.sys") { Say "$f $(Test-Path C:\Windows\System32\drivers\$f)" }
bcdedit /enum '{current}' | Select-String testsigning | ForEach-Object { Say "$_" }
# ---- The virtual USB port
$arch = if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "arm64" } else { "x64" }
$url = "https://github.com/vadimgrn/usbip-win2/releases/download/v.0.9.8.1/USBip-0.9.8.1-$arch.exe"
try { Invoke-WebRequest $url -OutFile usbip.exe; Say "usbip: $((Get-Item usbip.exe).Length) bytes, $((Get-FileHash usbip.exe).Hash)" } catch { Say "no usbip: $_"; exit }
$t = Get-Date
$p = Start-Process .\usbip.exe "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG=$PWD\usbip.log" -PassThru -Wait
Say "installer ended with $($p.ExitCode) after $([int]((Get-Date) - $t).TotalSeconds) s"
Get-Content usbip.log | Select-String "exit code|error|restart|reboot|driver|devnode|class" | Select-Object -Last 30 | ForEach-Object { Say "  $_" }
Get-PnpDevice | Where-Object { $_.InstanceId -match "usbip|USBIP" -or $_.FriendlyName -match "usbip" } | ForEach-Object { Say "device $($_.Status) $($_.FriendlyName) $($_.InstanceId) $($_.Problem)" }
$exe = "C:\Program Files\USBip\usbip.exe"; Get-ChildItem "C:\Program Files\USBip" | ForEach-Object { Say "  $($_.Name) $($_.Length)" }
& $exe port 2>&1 | ForEach-Object { Say "port: $_" }
# ---- The adapter and the pair
python --version
pip install -q bumble 2>&1 | Select-Object -Last 3 | ForEach-Object { Say "pip: $_" }
$sim = Start-Process python "-u simulate.py" -WorkingDirectory "$PWD\tests\pods" -RedirectStandardOutput sim.txt -RedirectStandardError sim.err -PassThru -WindowStyle Hidden
Start-Sleep 5
Say "simulation: $(if ($sim.HasExited) { "ended with $($sim.ExitCode)" } else { "runs" })"; Get-Content sim.err | Select-Object -Last 10 | ForEach-Object { Say "  $_" }
& $exe list -r 127.0.0.1 2>&1 | ForEach-Object { Say "list: $_" }
& $exe attach -r 127.0.0.1 -b 1-1 2>&1 | ForEach-Object { Say "attach: $_" }
Start-Sleep 20
& $exe port 2>&1 | ForEach-Object { Say "port: $_" }
Get-PnpDevice -PresentOnly | Where-Object { $_.Class -in "Bluetooth", "USB" -or $_.InstanceId -match "VID_1209|BTH" } | ForEach-Object { Say "device $($_.Class) $($_.Status) $($_.FriendlyName) $($_.InstanceId) $($_.Problem)" }
Get-Service bthserv -ErrorAction Ignore | ForEach-Object { Say "service $($_.Name): $($_.Status)" }
Say "---- what the simulation saw"
Get-Content sim.txt | Select-Object -First 130 | ForEach-Object { Say "  $_" }
Get-Content sim.err | Select-Object -Last 20 | ForEach-Object { Say "  ! $_" }
Say "end"
