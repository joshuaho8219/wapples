# Temporary: what the compositor can hand over, and what it takes to run a language model here.
param([switch]$Model)
foreach ($pr in Get-Process | Where-Object { $_.MainWindowHandle -ne 0 -and $_.ProcessName -ne "explorer" }) { $pr.ProcessName }
$p = Start-Process ./probe.exe -PassThru -NoNewWindow -RedirectStandardOutput probe.txt -RedirectStandardError probe.err; $null = $p.Handle
if (-not $p.WaitForExit(60000)) { "it hangs"; Stop-Process $p -Force }
"exit code $($p.ExitCode)"; Get-Content probe.txt; Get-Content probe.err | Select-Object -First 20
if (-not $Model) { exit 0 }
$ProgressPreference = "SilentlyContinue"
"---- the engine"
$tag = (curl.exe -sI https://github.com/ggml-org/llama.cpp/releases/latest | Select-String "^location: .*/tag/(\S+)").Matches[0].Groups[1].Value; "newest release: $tag"
"---- the models"
foreach ($m in "unsloth/Qwen3.5-2B-GGUF", "unsloth/Qwen3.5-4B-GGUF", "unsloth/Qwen3.5-9B-GGUF", "unsloth/Qwen3.5-0.8B-GGUF", "lmstudio-community/Qwen3.5-4B-GGUF", "Qwen/Qwen3.5-4B-GGUF") {
  try { $t = Invoke-RestMethod "https://huggingface.co/api/models/$m`?blobs=true"; "$m, changed $($t.lastModified), $($t.sha), license $($t.cardData.license)"
    $t.siblings | Where-Object rfilename -match "Q4_K_M|UD-Q4_K_XL|mmproj-F16" | ForEach-Object { "  $($_.rfilename) $($_.size) $($_.lfs.sha256)" } } catch { "$m`: $($_.Exception.Message)" }
}
try { (Invoke-RestMethod "https://huggingface.co/api/models?author=Qwen&sort=createdAt&direction=-1&limit=40") | ForEach-Object { "$($_.createdAt) $($_.id)" } } catch { "$_" }
foreach ($n in "vulkan", "cpu") {
  $u = "https://github.com/ggml-org/llama.cpp/releases/download/$tag/llama-$tag-bin-win-$n-x64.zip"; curl.exe -sL -o "$n.zip" $u; "$u $((Get-Item "$n.zip").Length) $((Get-FileHash "$n.zip").Hash.ToLower())"
}
New-Item -ItemType Directory -Force engine | Out-Null; tar.exe -xf vulkan.zip -C engine
Get-ChildItem engine -Recurse -File | Sort-Object Length -Descending | Select-Object -First 30 | ForEach-Object { "  $($_.Name) $($_.Length)" }
$t0 = Get-Date; curl.exe -sL -o m.gguf "https://huggingface.co/unsloth/Qwen3.5-0.8B-GGUF/resolve/main/Qwen3.5-0.8B-Q4_K_M.gguf"; "model: $((Get-Item m.gguf).Length) in $([int]((Get-Date) - $t0).TotalSeconds) s"
$e = (Get-ChildItem engine -Recurse -Filter llama-server.exe | Select-Object -First 1).FullName
$s = Start-Process $e -ArgumentList "-m", "m.gguf", "--host", "127.0.0.1", "--port", "18080", "--api-key", "secret", "-c", "4096", "--jinja", "-ngl", "99" -PassThru -WindowStyle Hidden -RedirectStandardOutput s.out -RedirectStandardError s.err
$t0 = Get-Date; while (((Get-Date) - $t0).TotalSeconds -lt 60) { try { $h = Invoke-RestMethod http://127.0.0.1:18080/health -TimeoutSec 2; break } catch { Start-Sleep -Milliseconds 300 } }; "ready after $([math]::Round(((Get-Date) - $t0).TotalSeconds, 1)) s: $($h.status)"
$body = @{ messages = @(@{ role = "user"; content = "Say hello in five words." }); max_tokens = 60; chat_template_kwargs = @{ enable_thinking = $false } } | ConvertTo-Json -Depth 6
$t0 = Get-Date; $x = Invoke-RestMethod http://127.0.0.1:18080/v1/chat/completions -Method Post -Body $body -ContentType application/json -Headers @{ Authorization = "Bearer secret" }; "$($x.choices[0].message.content)"; "$($x.timings | ConvertTo-Json -Compress)"
$s.Refresh(); "memory: $([int]($s.PrivateMemorySize64 / 1MB)) MB private, $([int]($s.WorkingSet64 / 1MB)) MB in use"; Get-Content s.err, s.out | Select-Object -First 60 | ForEach-Object { $_.Substring(0, [math]::Min(200, $_.Length)) }
Stop-Process $s -Force
