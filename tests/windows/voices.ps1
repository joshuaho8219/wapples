# The natural voice in every language that it speaks: it says sentences into files, and speech recognition has to
# understand them. In the list of sentences, each has its language before it, and after it how somebody writes it down who
# hears it, if that is different.
param([string]$Exe, [string]$Speaker, [string]$Out = "shots")
. "$PSScriptRoot/lib.ps1"
# Where Microsoft's runtime has been taken away, it must not turn up in the folder of some other program either
if (-not (Test-Path "$env:SystemRoot/System32/msvcp140.dll")) { $env:PATH = "$env:SystemRoot\System32;$env:SystemRoot;$env:SystemRoot\System32\WindowsPowerShell\v1.0" }
[Console]::OutputEncoding = [Text.Encoding]::UTF8; $u8 = New-Object Text.UTF8Encoding $false
$ai = "$env:LOCALAPPDATA/Wapples/ai"; $tmp = "$env:TEMP/voices"; Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue; New-Item $tmp -ItemType Directory -Force | Out-Null
Add-Type -TypeDefinition @'
public static class Near {
  static string Bare(string s) { var b = new System.Text.StringBuilder(); foreach (char c in s.Normalize(System.Text.NormalizationForm.FormKC).ToLowerInvariant()) { var k = char.GetUnicodeCategory(c); if (char.IsLetterOrDigit(c) || k == System.Globalization.UnicodeCategory.NonSpacingMark || k == System.Globalization.UnicodeCategory.SpacingCombiningMark) b.Append(c); } return b.ToString(); }
  // How much of the first text is in the second, from 0 to 100.
  public static int Of(string x, string y) { string a = Bare(x), b = Bare(y); var d = new int[b.Length + 1]; for (int j = 0; j <= b.Length; j++) d[j] = j;
    for (int i = 1; i <= a.Length; i++) { int p = d[0]; d[0] = i; for (int j = 1; j <= b.Length; j++) { int q = d[j]; d[j] = System.Math.Min(System.Math.Min(d[j] + 1, d[j - 1] + 1), p + (a[i - 1] == b[j - 1] ? 0 : 1)); p = q; } }
    return a.Length == 0 ? 0 : System.Math.Max(0, 100 - 100 * d[b.Length] / a.Length); }
}
'@
$all = [IO.File]::ReadAllLines("$PSScriptRoot/voices.txt") | Where-Object { $_ }
[IO.File]::WriteAllLines("$tmp/lines.txt", [string[]]($all | ForEach-Object { $x = $_ -split "\|"; if ($x[0] -match "^(one|far)-(.+)") { "[$($Matches[2])] $($x[1])" } else { $x[1] } }), $u8)
$t = [Diagnostics.Stopwatch]::StartNew(); & $Speaker "$tmp/lines.txt" $tmp | Tee-Object -Variable said | ForEach-Object { "$_" }; "all of it took $([int]$t.Elapsed.TotalSeconds) s"
Get-ChildItem $ai -Directory | ForEach-Object { "$($_.Name) $([int]((Get-ChildItem $_.FullName -Recurse -File | Measure-Object Length -Sum).Sum / 1MB)) MB" }
Check "everything for it arrives, and is what it should be" ((Test-Path "$ai/tongues-1/complete.txt") -and (Test-Path "$ai/tongues-1/espeak/espeak-ng.exe") -and -not (Test-Path "$ai/tongues-1/unpacking"))
Check "the engine brings Microsoft's runtime along, which a new Windows does not have" ((Test-Path "$ai/engine-*/msvcp140.dll") -and (Test-Path "$ai/engine-*/vcruntime140_1.dll")); "Windows has one of its own here: $(Test-Path "$env:SystemRoot/System32/msvcp140.dll")"
Check "nothing is installed for that" (-not (Test-Path "$env:ProgramFiles/eSpeak NG") -and -not (Get-ItemProperty "HKLM:/SOFTWARE/Microsoft/Windows/CurrentVersion/Uninstall/*", "HKCU:/SOFTWARE/Microsoft/Windows/CurrentVersion/Uninstall/*" -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -match "espeak" }))

# ---- What somebody hears who listens to it
$srv = (Get-ChildItem "$ai/engine-*" -Recurse -Filter llama-server.exe)[0].FullName; $ears = (Get-ChildItem $ai -Directory | Where-Object { $_.Name -match "asr" })[0].FullName
$p = Start-Process $srv -ArgumentList "-m", "`"$ears/model.gguf`"", "--mmproj", "`"$ears/sound.gguf`"", "--host", "127.0.0.1", "--port", "18091", "--no-webui", "--offline", "-np", "1", "--device", "none" -WindowStyle Hidden -PassThru
$null = Until { (curl.exe -s -m 2 "http://127.0.0.1:18091/health") -match "ok" } 60
$marks = @{}; for ($i = 0; $i -lt $all.Count; $i++) {
  $lang, $text, $as = $all[$i] -split "\|"; if (-not $as) { $as = $text }; $heard = (curl.exe -s -F "response_format=json" -F "file=@$tmp/$i.wav" http://127.0.0.1:18091/v1/audio/transcriptions | ConvertFrom-Json).text
  $n = [Near]::Of($as, "$heard"); if (-not $marks[$lang]) { $marks[$lang] = @() }; $marks[$lang] += $n; "$lang $n %: $text -> $heard"
}
$p | Stop-Process -Force -ErrorAction SilentlyContinue
$names = [ordered]@{ en = "English"; fr = "French"; es = "Spanish"; it = "Italian"; pt = "Portuguese"; hi = "Hindi"; zh = "Chinese"; ja = "Japanese"; mix = "English with words of other languages in it" }
foreach ($l in $names.Keys) { $m = ($marks[$l] | Measure-Object -Average).Average; Check "it speaks $($names[$l]), understood at $([int]$m) %" ($m -ge 90) }
# There is no voice here for any other language. German is understood even in the plain one, and the rest is to be heard at least
$m = ($marks["plain"] | Measure-Object -Average).Average; Check "German in a plain voice where Windows has none, understood at $([int]$m) %" ($m -ge 90)
# With one language chosen, its voice reads everything, in the sounds of whatever language that is in
foreach ($l in "zh", "en", "fr", "ja") { $m = ($marks["one-$l"] | Measure-Object -Average).Average; Check "the voice for $($names[$l]) reads other languages too, understood at $([int]$m) %" ($m -ge 70) }
$who = @(Get-Content $Log | Select-String "speaks with (the natural voice (\w+)|espeak-ng|.+)" | ForEach-Object { if ($_.Matches[0].Groups[2].Success) { $_.Matches[0].Groups[2].Value } else { $_.Matches[0].Value } }); "who spoke: $($who -join ', ')"
Check "and nobody else does" (($who | Select-Object -Last 7) -join " " -eq "zf_xiaoxiao af_heart ff_siwis jf_alpha af_heart zf_xiaoxiao af_heart")
# For now: which of espeak-ng's women is understood best
$es = "$ai/tongues-1/espeak"; $has = $env:PATH; $env:PATH = "$((Get-ChildItem "$ai/engine-*")[0].FullName);$has"
$p = Start-Process $srv -ArgumentList "-m", "`"$ears/model.gguf`"", "--mmproj", "`"$ears/sound.gguf`"", "--host", "127.0.0.1", "--port", "18091", "--no-webui", "--offline", "-np", "1", "--device", "none" -WindowStyle Hidden -PassThru; $null = Until { (curl.exe -s -m 2 "http://127.0.0.1:18091/health") -match "ok" } 60
$try = $all | Where-Object { $_ -match "^far-" } | ForEach-Object { ($_ -split "\|")[1] } | Select-Object -First 4
foreach ($v in "", "+f1", "+f2", "+f3", "+f4", "+f5", "+anika", "+linda", "+belinda", "+steph", "+Annie", "+Alicia", "+Andrea", "+aunty", "+m3", "+m2", "+m7") { $n = 0; $sum = foreach ($x in $try) { $l = ("de", "de", "nl", "pl")[$n++]; [IO.File]::WriteAllText("$tmp/x.txt", $x, $u8); & "$es/espeak-ng.exe" --path $es -b 1 -v "$l$v" -s 150 -f "$tmp/x.txt" -w "$tmp/v.wav" 2>&1 | Out-Null; $h = (curl.exe -s -F "response_format=json" -F "file=@$tmp/v.wav" http://127.0.0.1:18091/v1/audio/transcriptions | ConvertFrom-Json).text; "$l=$([Near]::Of($x, "$h"))" }; "TRY '$v' $($sum -join ' ')" }
$p | Stop-Process -Force -ErrorAction SilentlyContinue; $env:PATH = $has
# The plain voice sounds like a woman or like a man
$es = "$ai/tongues-1/espeak"; $has = $env:PATH; $env:PATH = "$((Get-ChildItem "$ai/engine-*")[0].FullName);$has"
$sizes = foreach ($v in "de", "de+f3", "de+m3") { & "$es/espeak-ng.exe" --path $es -v $v -w "$tmp/v.wav" "Guten Morgen" 2>&1 | Out-Null; $q = [IO.File]::ReadAllBytes("$tmp/v.wav"); "$v $LASTEXITCODE $((Get-FileHash "$tmp/v.wav").Hash.Substring(0, 8)) $($q.Length)" }; $env:PATH = $has; $sizes
Check "the plain voice has a woman's and a man's sound" (@($sizes | ForEach-Object { ($_ -split " ")[2] } | Select-Object -Unique).Count -eq 3 -and @($sizes | Where-Object { $_ -notmatch " 0 " }).Count -eq 0)
Check "nothing stays silent" (@(0..($all.Count - 1) | Where-Object { -not (Test-Path "$tmp/$_.wav") -or (Get-Item "$tmp/$_.wav").Length -lt 40000 }).Count -eq 0)
Get-Content $Log -ErrorAction SilentlyContinue | Select-String "natural voice", "espeak-ng", "speaks with" | ForEach-Object { "$_" }
Finish
exit $script:fail
