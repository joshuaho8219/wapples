# Temporary: what the compositor can hand over of the windows behind one of ours.
$p = Start-Process ./probe.exe -PassThru -NoNewWindow -RedirectStandardOutput probe.txt -RedirectStandardError probe.err; $null = $p.Handle
if (-not $p.WaitForExit(90000)) { "it hangs"; Stop-Process $p -Force }
"exit code $($p.ExitCode)"; Get-Content probe.txt; Get-Content probe.err | Select-Object -First 20
