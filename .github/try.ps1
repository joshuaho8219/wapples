# For now: how much memory the natural voice takes for sentences of different lengths.
$ErrorActionPreference = "Continue"; $ProgressPreference = "SilentlyContinue"; New-Item work -ItemType Directory -Force | Out-Null; $w = (Resolve-Path work).Path; $u8 = New-Object Text.UTF8Encoding $false
$hf = "https://huggingface.co/ggml-org/Kokoro-82M-GGUF/resolve/ed4a98eab16351c7d803ff011e88267a5b036666"
$get = @{ "engine.zip" = "https://github.com/ggml-org/llama.cpp/releases/download/b13885/llama-b13885-bin-win-vulkan-x64.zip"; "k.gguf" = "$hf/Kokoro-82M-F32.gguf"; "kp.gguf" = "$hf/mmproj-Kokoro-82M-F16.gguf" }
$jobs = $get.GetEnumerator() | ForEach-Object { Start-Process curl.exe -ArgumentList "-sL", "--retry", "3", "-o", "`"$w\$($_.Key)`"", $_.Value -PassThru -NoNewWindow }; $jobs | Wait-Process
Expand-Archive "$w/engine.zip" "$w/engine" -Force; $srv = (Get-ChildItem $w/engine -Recurse -Filter llama-server.exe)[0].FullName; "cores: $([Environment]::ProcessorCount)"
$words = "the old lighthouse keeper walked slowly along the quiet shore while small boats came home with silver fish and the evening wind carried the smell of salt and smoke over the roofs of the village where children were still playing in the narrow streets" -split " "
function Mb($n) { [int]($n / 1MB) }
$port = 18090
foreach ($v in @{ name = "as now"; args = @() }, @{ name = "small batches, no cache"; args = @("-c", "512", "-b", "512", "-ub", "512", "--cache-ram", "0") }) {
  $port++; $p = Start-Process $srv -ArgumentList (@("-m", "$w/k.gguf", "--mmproj", "$w/kp.gguf", "--host", "127.0.0.1", "--port", "$port", "--no-webui", "--offline", "-np", "1", "--device", "none", "-t", "3") + $v.args) -RedirectStandardError "$w/$port.log" -WindowStyle Hidden -PassThru
  foreach ($i in 1..120) { if ((curl.exe -s -m 2 "http://127.0.0.1:$port/health") -match "ok") { break }; Start-Sleep -Milliseconds 300 }
  $p.Refresh(); "== $($v.name): ready with private $(Mb $p.PrivateMemorySize64) MB, in use $(Mb $p.WorkingSet64) MB"
  foreach ($n in 3, 6, 10, 15, 20, 30, 42, 60, 84) {
    $t = (0..($n - 1) | ForEach-Object { $words[$_ % $words.Count] }) -join " "
    [IO.File]::WriteAllText("$w/q.json", (@{ input = "$t."; voice = "af_heart"; response_format = "wav" } | ConvertTo-Json -Compress), $u8)
    $s = [Diagnostics.Stopwatch]::StartNew(); $code = curl.exe -s -o "$w/o.wav" -w "%{http_code}" -H "Content-Type: application/json" --data-binary "@$w/q.json" "http://127.0.0.1:$port/v1/audio/speech"; $sec = $s.Elapsed.TotalSeconds
    $p.Refresh(); $len = (Get-Item "$w/o.wav").Length / 48000
    "{0,3} words, {1,3} letters: {2,5:n1} s of speech in {3,5:n1} s, {4}; private {5,5} MB (most {6,5}), in use {7,5} MB (most {8,5})" -f $n, $t.Length, $len, $sec, $code, (Mb $p.PrivateMemorySize64), (Mb $p.PeakPagedMemorySize64), (Mb $p.WorkingSet64), (Mb $p.PeakWorkingSet64)
  }
  $p | Stop-Process -Force; Start-Sleep 1
}
Get-Content "$w/18091.log" | Select-Object -Last 15
