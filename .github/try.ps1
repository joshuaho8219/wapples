# For now: which voices Kokoro has for other languages, how well they are understood, and where espeak-ng comes from.
$ErrorActionPreference = "Continue"; $ProgressPreference = "SilentlyContinue"; [Console]::OutputEncoding = [Text.Encoding]::UTF8
New-Item work -ItemType Directory -Force | Out-Null; $w = (Resolve-Path work).Path; $u8 = New-Object Text.UTF8Encoding $false
"== espeak-ng"
$h = @{ Authorization = "Bearer $env:GH_TOKEN"; "User-Agent" = "look" }
$rel = Invoke-RestMethod "https://api.github.com/repos/espeak-ng/espeak-ng/releases?per_page=5" -Headers $h
foreach ($r in $rel) { "$($r.tag_name) $($r.published_at) pre=$($r.prerelease)"; foreach ($a in $r.assets) { "   $($a.name) $($a.size) $($a.browser_download_url) $($a.digest)" } }
$a = ($rel | Where-Object { -not $_.prerelease } | ForEach-Object { $_.assets } | Where-Object { $_.name -match "\.msi$" -and $_.name -notmatch "x86" })[0]
curl.exe -sL -o "$w/es.msi" $a.browser_download_url; "$((Get-Item "$w/es.msi").Length) $((Get-FileHash "$w/es.msi").Hash.ToLower())"
$t = [Diagnostics.Stopwatch]::StartNew(); $p = Start-Process msiexec -ArgumentList "/a", "`"$w\es.msi`"", "/qn", "TARGETDIR=`"$w\es`"" -Wait -PassThru; "msiexec: $($p.ExitCode) after $($t.ElapsedMilliseconds) ms"
Get-ChildItem $w/es -Recurse -File | Where-Object { $_.Length -gt 200000 -or $_.Extension -in ".exe", ".dll" } | ForEach-Object { "   $($_.FullName.Substring($w.Length)) $($_.Length)" }
"all: $([int]((Get-ChildItem $w/es -Recurse -File | Measure-Object Length -Sum).Sum / 1e6)) MB in $((Get-ChildItem $w/es -Recurse -File).Count) files"; Get-ChildItem $w/es -Recurse -Filter "*licen*" | ForEach-Object { $_.FullName }
$exe = (Get-ChildItem $w/es -Recurse -Filter espeak-ng.exe | Select-Object -First 1).FullName; $data = Split-Path (Get-ChildItem $w/es -Recurse -Filter phontab | Select-Object -First 1).FullName
& $exe --version; "data: $data"
[IO.File]::WriteAllText("$w/in.txt", "Bonjour`nje m'appelle Anna et j'habite à Paris`nle 3 mai 2026`n", $u8)
foreach ($more in @(), @("-l", "1000")) { "-- $more"; $t = [Diagnostics.Stopwatch]::StartNew(); & $exe "--path=$(Split-Path $data)" -q --ipa --tie=^ -b 1 -v fr @more -f "$w/in.txt" | ForEach-Object { "[$_]" }; "$($t.ElapsedMilliseconds) ms" }
"== Kokoro"
$hf = "https://huggingface.co/ggml-org"; $get = @{
  "engine.zip" = "https://github.com/ggml-org/llama.cpp/releases/download/b13885/llama-b13885-bin-win-vulkan-x64.zip"
  "k.gguf" = "$hf/Kokoro-82M-GGUF/resolve/ed4a98eab16351c7d803ff011e88267a5b036666/Kokoro-82M-F32.gguf"; "kp.gguf" = "$hf/Kokoro-82M-GGUF/resolve/ed4a98eab16351c7d803ff011e88267a5b036666/mmproj-Kokoro-82M-F16.gguf"
  "a.gguf" = "$hf/Qwen3-ASR-0.6B-GGUF/resolve/b98bf4381df3b400b929dcaff0dc83b6dafe221b/Qwen3-ASR-0.6B-Q8_0.gguf"; "ap.gguf" = "$hf/Qwen3-ASR-0.6B-GGUF/resolve/b98bf4381df3b400b929dcaff0dc83b6dafe221b/mmproj-Qwen3-ASR-0.6B-Q8_0.gguf" }
$jobs = $get.GetEnumerator() | ForEach-Object { Start-Process curl.exe -ArgumentList "-sL", "--retry", "3", "-o", "`"$w\$($_.Key)`"", $_.Value -PassThru -NoNewWindow }; $jobs | Wait-Process
Get-ChildItem $w -File | ForEach-Object { "   $($_.Name) $($_.Length)" }; Expand-Archive "$w/engine.zip" "$w/engine" -Force; $srv = (Get-ChildItem $w/engine -Recurse -Filter llama-server.exe)[0].FullName
Start-Process $srv -ArgumentList "-m", "$w/k.gguf", "--mmproj", "$w/kp.gguf", "--host", "127.0.0.1", "--port", "18090", "--no-webui", "--offline", "-np", "1", "--device", "none", "-t", "2" -RedirectStandardError "$w/k.log" -WindowStyle Hidden
Start-Process $srv -ArgumentList "-m", "$w/a.gguf", "--mmproj", "$w/ap.gguf", "--host", "127.0.0.1", "--port", "18091", "--no-webui", "--offline", "-np", "1", "--device", "none", "-t", "3" -RedirectStandardError "$w/a.log" -WindowStyle Hidden
foreach ($port in 18090, 18091) { foreach ($i in 1..120) { $r = curl.exe -s -m 2 "http://127.0.0.1:$port/health"; if ($r -match "ok") { break }; Start-Sleep -Milliseconds 500 } }
$props = curl.exe -s http://127.0.0.1:18090/props | ConvertFrom-Json; "voices: $(($props.voices | ForEach-Object { if ($_.id) { $_.id } else { $_ } }) -join ' ')"; "keys: $($props.PSObject.Properties.Name -join ' ')"
$all = [IO.File]::ReadAllText("$PSScriptRoot/say.json") | ConvertFrom-Json
foreach ($l in $all) { foreach ($v in $l.voices) { for ($i = 0; $i -lt $l.text.Count; $i++) {
  [IO.File]::WriteAllText("$w/q.json", (@{ input = $l.sounds[$i]; voice = $v; raw_prompt = $true; response_format = "wav" } | ConvertTo-Json -Compress), $u8)
  $t = [Diagnostics.Stopwatch]::StartNew(); $code = curl.exe -s -o "$w/o.wav" -w "%{http_code}" -H "Content-Type: application/json" --data-binary "@$w/q.json" http://127.0.0.1:18090/v1/audio/speech; $ms = $t.ElapsedMilliseconds
  if ($code -ne "200") { "FAILED $v $code $(Get-Content $w/o.wav -Raw -TotalCount 3)"; continue }
  $len = (Get-Item "$w/o.wav").Length; $said = curl.exe -s -F "response_format=json" -F "file=@$w/o.wav" http://127.0.0.1:18091/v1/audio/transcriptions | ConvertFrom-Json
  "@T $($l.lang)|$v|$i|$ms|$([math]::Round($len / 48000, 1))|$($said.text)" } } }
Get-Content "$w/k.log" -Tail 5
