# Temporary: what the compositor can hand over of the windows behind one of ours. Each question to a process of its own.
$env:WAPPLES_VERBOSE = "1"
function Ask([string[]]$what, $secs) {
  $p = Start-Process ./probe.exe -ArgumentList $what -PassThru -NoNewWindow -RedirectStandardOutput probe.txt -RedirectStandardError probe.err; $null = $p.Handle
  if (-not $p.WaitForExit($secs * 1000)) { "it hangs"; Stop-Process $p -Force; Start-Sleep 1 }
  "---- $what`: exit code $($p.ExitCode)"; Get-Content probe.txt | Select-Object -Skip 2; Get-Content probe.err | Select-Object -First 8
}
Ask "check" 25
foreach ($n in 0..5) { Ask "way", "$n" 12 }
if ([Environment]::OSVersion.Version.Build -gt 22000) { Ask "costs" 50 }
"finished"
