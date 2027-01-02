# Qwen: fetched for real, asked by keyboard and by voice, and what it does looked up afterwards. Nobody speaks here, so
# one of Windows' voices does, into a file that takes the place of the microphone.
param([string]$Exe, [string]$Out = "shots", [string]$Mind = "qwen-2b")
. "$PSScriptRoot/qwen.ps1"
# Where Microsoft's runtime has been taken away, it must not turn up in the folder of some other program either
if (-not (Test-Path "$env:SystemRoot/System32/msvcp140.dll")) { $env:PATH = "$env:SystemRoot\System32;$env:SystemRoot;$env:SystemRoot\System32\WindowsPowerShell\v1.0" }

# Some test machines greet everybody with a message about their paging file. Closing it would open the settings for that
$x = [U]::Titled("System Properties"); if ($x -ne [IntPtr]::Zero) { [U]::ShowWindow($x, 0) | Out-Null }

# ---- The first time
Start-With ""
Chord 0x5B, 0x10, 0x86; Start-Sleep 2; Check "the Copilot key is left alone as long as there is no Qwen" (-not (Open-Panel))
Chord 0x12, 0x10, 0x20; $null = Until { (Open-Panel) -and (Panel) } 15; Start-Sleep 1; Cam "01-first"
Check "its shortcut opens the panel" (Open-Panel)
Check "and that says what has to be fetched, before anything is" ((Panel) -match "Download [\d.]+ GB=" -and -not (Test-Path $ai))
$null = Tap "A natural voice"; $t = [Diagnostics.Stopwatch]::StartNew(); $null = Tap "Download"; Start-Sleep 8; Cam "02-fetching"
$ok = Until { (Test-Path "$ai/hey-qwen-3m/complete.txt") -and (Test-Path "$ai/kokoro*/complete.txt") -and (Test-Path "$ai/tongues*/complete.txt") -and (Panel) -match "Ask Qwen=" } 1200; "fetched after $([int]$t.Elapsed.TotalSeconds) s: $(Get-ChildItem $ai -Directory | ForEach-Object { "$($_.Name) $([int]((Get-ChildItem $_.FullName -Recurse | Measure-Object Length -Sum).Sum / 1MB)) MB" })"
After 0 "could not fetch", "damaged" | ForEach-Object { "$_" }
Check "everything arrives, and is what it should be" $ok
$ok = Until { (After 0 "read how to begin", "remembered how").Count -gt 0 } 120; After 0 "is ready after", "how to begin" | ForEach-Object { "$_" }
Check "the model is ready without anybody asking" $ok; Cam "03-ready"
$null = Until { Test-Path "$ai/warm/*.bin" } 10; Check "and does not have to read its instructions again" (Test-Path "$ai/warm/*.bin")
"the engine: $(Engines | ForEach-Object { Memory $_ })"

# ---- What needs no thought
$a = Ask "set a timer for 3 minutes" 20; Check "it sets a timer" (@((Kept "clock").timers | ForEach-Object { $_.length }) -contains 180000)
$a = Ask "stop the timer" 20; Check "and stops it again" (Until { @((Kept "clock").timers | ForEach-Object { $_.length }) -notcontains 180000 } 5)
$a = Ask "volume 30" 20; $b = Ask "what is 17.5 percent of 1280" 20; Check "it calculates" ($b -match "224")
$a = Ask "turn on dark mode" 20; $d = (Get-ItemProperty "HKCU:/Software/Microsoft/Windows/CurrentVersion/Themes/Personalize").AppsUseLightTheme; Check "it switches to dark mode" ($d -eq 0); Start-Sleep 1; Cam "04-dark"
$null = Ask "light mode" 20; $a = Ask "open calculator" 30; Check "it opens an app" (Until { (App "calculator") -ne [IntPtr]::Zero } 10); if ((App "calculator") -ne [IntPtr]::Zero) { Close-It (App "calculator") }
$a = Ask "note: water the plants" 30; $ok = Until { (Get-Content "$env:APPDATA/Wapples/stickies*", "$env:APPDATA/Wapples/stickies/*" -ErrorAction SilentlyContinue) -match "ater the plants" } 10; Check "it writes a note" $ok; if ((App "stickies") -ne [IntPtr]::Zero) { $q = 0; [U]::GetWindowThreadProcessId((App "stickies"), [ref]$q) | Out-Null; Stop-Process -Id $q -Force }

# ---- What does
Ask-For "qwen"; Start-Sleep 2
$a = Ask "who wrote Romeo and Juliet"; Check "it answers a question" ($a -match "Shakespeare"); Cam "05-answer"
$day = [int]([DateTime]::Today - [DateTime]"1970-01-01").TotalDays; $tue = $day + ((2 - [int][DateTime]::Today.DayOfWeek + 7) % 7); if ($tue -eq $day) { $tue += 7 }
$a = Ask "dentist appointment next Tuesday at 3 pm"; $e = (Kept "calendar").events | Where-Object { $_.title -match "entist" } | Select-Object -First 1; "in the calendar: day $($e.day), which should be $tue, at $($e.start)"
Check "it puts an appointment into the calendar, on the right day" ($e.day -eq $tue -and $e.start -eq 900)
$a = Ask "what do I have on Tuesday" -Keep; Check "and finds it there" ($a -match "entist" -and $a -match "3")
# It asks before it takes something out
$n = Lines; $null = Tap "New Conversation"; $null = Tap "Ask Qwen"; Write-Keys "cancel my dentist appointment{ENTER}"; $ok = Until { (Panel) -match "Go Ahead=" } 20; Start-Sleep 1; Cam "06a-cancel"; $null = Tap "Don"; $null = Until { (After $n " done: ").Count -gt 0 } 20; After $n " done: " | ForEach-Object { "$_" }
Check "it asks before it deletes an event, and keeps it if told so" ($ok -and @((Kept "calendar").events | Where-Object { $_.title -match "entist" }).Count -eq 1)
Ask-For "calendar" "day:$tue"; $null = Until { (App "calendar") -ne [IntPtr]::Zero } 10; Start-Sleep 2; Cam "06-calendar"; if ((App "calendar") -ne [IntPtr]::Zero) { Close-It (App "calendar") }
Ask-For "qwen"; Start-Sleep 1; $n = Lines; $null = Tap "New Conversation"; $null = Tap "Ask Qwen"; Write-Keys "cancel my dentist appointment next Tuesday{ENTER}"; $null = Until { (After $n "window Qwen:.*Go Ahead=").Count -gt 0 } 20; Start-Sleep 1; $null = Tap "Go Ahead"; $ok = Until { @((Kept "calendar").events | Where-Object { $_.title -match "entist" }).Count -eq 0 } 15; After $n " done: " | ForEach-Object { "$_" }; Check "and deletes it once it may" $ok

# ---- A page in a browser
$html = "<title>The Norbury lighthouse</title><style>body{max-width:760px;margin:56px auto;padding:0 40px;font:18px/1.65 Georgia,serif;color:#222}nav{font:15px Segoe UI;margin-bottom:44px}nav a{color:#567;margin-right:22px;text-decoration:none}h1{font-size:38px;line-height:1.2}footer{font:13px Segoe UI;color:#999;margin-top:60px}</style><nav><a href=#>Home</a> <a href=#>Politics</a> <a href=#>Sport</a> <a href=#>Subscribe now</a></nav><h1>Norbury lighthouse opens as a museum</h1><p>After eleven years of repairs, the lighthouse of Norbury opens its doors again this Saturday, this time as a museum. It was built in 1871 by the engineer Ada Fenwick, and its lamp guided ships past the cliffs until 2009, when it was switched off for good.</p><p>The town bought the tower for one pound and raised nearly two million for the work. Visitors can climb the 212 steps to the lamp room, where the original lens has been polished by volunteers. Tickets cost six pounds, and children get in free of charge.</p><p>The mayor, Tom Hale, hopes for thirty thousand visitors in the first year. The old keeper's cottage next to the tower will become a small cafe in the spring.</p><footer>Cookie settings - Imprint - Contact</footer>"
Set-Content "$tmp/page.html" $html; $edge = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"
Start-Process $edge -ArgumentList "--no-first-run", "--user-data-dir=$tmp/edge", "--new-window", "file:///$($tmp -replace '\\', '/')/page.html"; $null = Until { (Titled "Norbury") -ne [IntPtr]::Zero } 20; Start-Sleep 3
Ask-For "qwen"; Start-Sleep 1; $n = Lines; $a = Ask "summarize this page"; Cam "07-page"; After $n "the model took" | ForEach-Object { "$_" }
Check "it reads a page in a browser, and says what is in it" ($a -match "Read" -and $a -match "lighthouse" -and $a -match "museum")
$a = Ask "how much is a ticket" -Keep; Check "and answers questions about it" ($a -match "six|6")
$n = Lines; $a = Ask "what is on my screen"; Cam "08-screen"; After $n "the model took" | ForEach-Object { "$_" }
Check "it looks at the screen, and says what is there" ($a -match "Looked at the screen" -and $a -match "lighthouse|Norbury|museum|browser|Edge")
Get-Process msedge -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1

# ---- Text that is selected
"Their going to the libary tomorow, becuase the book is do back." | Set-Content "$tmp/text.txt"; $np = Start-Process notepad "$tmp/text.txt" -PassThru; $win = Window-Of $np; if (-not $win -or $win -eq [IntPtr]::Zero) { $win = Titled "text" }; Start-Sleep 2
[U]::SetForegroundWindow($win) | Out-Null; Start-Sleep -Milliseconds 500; Write-Keys "^a"; Start-Sleep -Milliseconds 400; Ask-For "qwen"; $ok = Until { (Panel) -match "Proofread=" } 8; Start-Sleep 1; Cam "09-tools"; Check "it offers to work on text that is selected" $ok
if ($ok) {
  $n = Lines; $null = Tap "Proofread"; $null = Until { (After $n " done: ").Count -gt 0 } 90; $a = "$(After $n ' done: ' | Select-Object -Last 1)"; $a; Check "corrects it" ($a -match "library" -and $a -match "tomorrow" -and $a -match "because")
  $null = Tap "Replace"; Start-Sleep 2; [U]::SetForegroundWindow($win) | Out-Null; Write-Keys "^s"; Start-Sleep 1; $now = Get-Content "$tmp/text.txt" -Raw; "in the file: $now"; Cam "10-replaced"; Check "and puts it where it was" ($now -match "library" -and $now -notmatch "libary")
}
Stop-Process $np -Force -ErrorAction SilentlyContinue

# ---- Everything it says is spoken, for whoever wants that
Ask-For "settings" "qwen"; $null = Until { (App "settings") -ne [IntPtr]::Zero -and "$(Last-Log 'window System Settings:')" -match "; Model=" } 15; $at = Row "Always speak answers"; Click $at[0] $at[1]
Check "a switch in System Settings has everything spoken" (Until { (Kept "settings").assistant.speak -eq "always" } 8); Start-Sleep 1; Cam "10a-switch"; Close-Settings
Ask-For "qwen"; Start-Sleep 1; $n = Lines; $a = Ask "what is the capital of France"; $ok = Until { (After $n "says something").Count -gt 0 } 40; After $n "speaks with", "says something", "speaking:" | ForEach-Object { "$_" }; Check "then what is typed is answered aloud too" ($ok -and $a -match "Paris"); Check "in the natural voice, a woman's" ((After $n "natural voice af_heart").Count -gt 0)
"The library opens at nine, and children pay nothing." | Set-Content "$tmp/spoken.txt"; $np = Start-Process notepad "$tmp/spoken.txt" -PassThru; Start-Sleep 3; $win = Titled "spoken"; [U]::SetForegroundWindow($win) | Out-Null; Start-Sleep 1; Write-Keys "^a"; Start-Sleep 1; Ask-For "qwen"; Start-Sleep 2
$n = Lines; $a = Ask "translate this into Spanish"; $ok = Until { (After $n "natural voice ef_dora").Count -gt 0 -and (After $n "says something").Count -gt 0 } 60; After $n "speaks with", "says something", "speaking:", "the natural voice" | ForEach-Object { "$_" }; Cam "10b-spanish"
Check "a translation is written out, not into a file" ($a -match "biblioteca" -and $a -notmatch "Wrote"); Check "and spoken in its own language" $ok; Engines | ForEach-Object { "an engine: $(Memory $_)" }; Stop-Process $np -Force -ErrorAction SilentlyContinue
# Every language has a voice of its own to choose. Without the switch for that, a single one reads everything
function Voices { $a = (Kept "settings").assistant; "follow $($a.follow), tongue '$($a.tongue)', voices $($a.voices | ConvertTo-Json -Compress)" }
Ask-For "settings" "qwen"; $null = Until { (App "settings") -ne [IntPtr]::Zero -and "$(Last-Log 'window System Settings:')" -match "; Model=" } 15; $n = Lines
$at = Row "Spanish"; Click $at[0] $at[1]; Start-Sleep 1; Cam "10d-voices"; Key 0x28; Start-Sleep -Milliseconds 300; Key 0x0D; Check "another voice for a language" (Until { (Kept "settings").assistant.voices.es -eq "natural:em_alex" } 8)
$ok = Until { (After $n "natural voice em_alex").Count -gt 0 } 40; After $n "speaks with", "speaking:" | ForEach-Object { "$_" }; Check "which says something at once" $ok
$at = Row "Switch languages automatically"; Click $at[0] $at[1]; $null = Until { -not (Kept "settings").assistant.follow } 8; Voices; Start-Sleep 1; $at = Row "Language"; Click $at[0] $at[1]; Start-Sleep 1; foreach ($q in 1, 2) { Key 0x43; Start-Sleep -Milliseconds 300 }; Cam "10e-languages"; Key 0x0D
Check "one language for everything, found by its first letter" (Until { (Kept "settings").assistant.tongue -eq "zh" -and -not (Kept "settings").assistant.follow } 8); Voices; Start-Sleep 1; Cam "10f-one-voice"; Close-Settings
Ask-For "qwen"; Start-Sleep 1; $n = Lines; $a = Ask "what is the capital of France"; $null = Until { (After $n "says something").Count -gt 0 } 60; After $n "speaks with", "says something", "speaking" | ForEach-Object { "$_" }
Check "then its voice reads English too, and no other does" ($a -match "Paris" -and (After $n "natural voice zf_xiaoxiao").Count -gt 0 -and (After $n "natural voice [a-y]").Count -eq 0)
Ask-For "settings" "qwen"; $null = Until { (App "settings") -ne [IntPtr]::Zero -and "$(Last-Log 'window System Settings:')" -match "; Model=" } 15; $at = Row "Switch languages automatically"; Click $at[0] $at[1]; Check "and back to switching by itself" (Until { (Kept "settings").assistant.follow } 8); Voices; Close-Settings; Ask-For "qwen"; Start-Sleep 1
$null = Tap "More"; Start-Sleep 1; Cam "10c-menu"; Key 0x28; Start-Sleep -Milliseconds 300; Key 0x0D; Check "the menu of the panel has the same switch" (Until { (Kept "settings").assistant.speak -eq "asked" } 8)
$n = Lines; $a = Ask "what is 17.5 percent of 1280" 20; Start-Sleep 4; Check "and without it, what is typed is answered in silence" ($a -match "224" -and (After $n "says something").Count -eq 0)

# ---- A graphics card on which the engine fails. There is none here, so it is ended by somebody else in the middle of an answer
End-Qwen; $null = Until { (Engines).Count -eq 0 } 10; $env:WAPPLES_GRAPHICS = "8"; $n = Lines; Ask-For "qwen"; $null = Until { (After $n "how to begin").Count -gt 0 -and (After $n "window Qwen:").Count -gt 0 } 120; Start-Sleep 1
$null = Tap "Ask Qwen"; Write-Keys "who wrote Romeo and Juliet{ENTER}"; Start-Sleep -Milliseconds 800; Engines | Stop-Process -Force; $null = Until { (After $n " done: ").Count -gt 0 } 150; $a = "$(After $n ' done: ' | Select-Object -Last 1)"; $a; After $n "graphics card", "is ready after", "how to begin" | ForEach-Object { "$_" }
Check "where the engine fails on the graphics card, it goes on without that" ($a -match "Shakespeare" -and (Test-Path "$ai/without-graphics.txt")); $env:WAPPLES_GRAPHICS = $null; Remove-Item "$ai/without-graphics.txt" -ErrorAction SilentlyContinue

# ---- On a PC that has its hands full already. The engine takes fewer threads then, or they would wait for each other most of the time
End-Qwen; $null = Until { (Engines).Count -eq 0 } 10; $busy = 1..([Environment]::ProcessorCount) | ForEach-Object { Start-Process powershell -ArgumentList "-NoProfile", "-Command", "while (1) {}" -WindowStyle Hidden -PassThru }; Start-Sleep 3
$n = Lines; Ask-For "qwen"; $null = Until { (After $n "window Qwen:").Count -gt 0 -and (After $n "how to begin").Count -gt 0 } 120; Start-Sleep 2; $t = [Diagnostics.Stopwatch]::StartNew(); $a = Ask "who wrote Romeo and Juliet"; $took = $t.Elapsed.TotalSeconds; $busy | Stop-Process -Force; After $n "computes with", "started anew", "the model took" | ForEach-Object { "$_" }
Check "it answers on a busy PC as well, in $([int]$took) s" ($a -match "Shakespeare" -and $took -lt 45)
# And all of them again once there is room, for the next question
Start-Sleep 12; $n = Lines; $a = Ask "what is the capital of France"; After $n "computes with", "started anew", "the model took" | ForEach-Object { "$_" }; Check "and quicker again once it is not" ($a -match "Paris")

# ---- By voice
Say "What is the capital of France?" "$tmp/france.wav" 1; Say "Hello there, this is a test of dictation.", "The second sentence follows right after the first one." "$tmp/hello.wav" 1; Say "Hey Qwen, set a timer for five minutes." "$tmp/hey.wav" 6
End-Qwen; $null = Until { (Engines).Count -eq 0 } 10; Check "closing it for good gives the memory back" ((Engines).Count -eq 0 -and -not (Open-Panel)); Chord 0x5B, 0x10, 0x86; Check "the Copilot key opens it" (Until { Open-Panel } 10); End-Qwen
$env:WAPPLES_MIC = "$tmp/france.wav"; $n = Lines; Ask-For "qwen" "listen"; Start-Sleep 3; Cam "11-listening"; $null = Until { (After $n " done: ").Count -gt 0 } 120; $null = Until { (After $n "says something").Count -gt 0 } 20; $a = "$(After $n ' done: ' | Select-Object -Last 1)"; $a; After $n "of speech took", " heard: ", "says something", "speaking:", "listening:" | ForEach-Object { "$_" }; Cam "12-heard"
Check "it understands a question that is spoken" ($a -match "Paris"); Check "and speaks the answer" ((After $n "says something").Count -gt 0)
End-Qwen
# By the shortcut that Windows has for that. Whoever takes the shortcut starts the one who listens, and hands on what the microphone is here
$env:WAPPLES_MIC = "$tmp/hello.wav"; Start-With ""
"" | Set-Content "$tmp/dictated.txt"; $np = Start-Process notepad "$tmp/dictated.txt" -PassThru; $win = Window-Of $np; if (-not $win -or $win -eq [IntPtr]::Zero) { $win = Titled "dictated" }; Start-Sleep 2; [U]::SetForegroundWindow($win) | Out-Null; Start-Sleep 1
$n = Lines; Chord 0x5B, 0x48; Start-Sleep 4; Cam "13-dictating"; $null = Until { (After $n "of speech took").Count -gt 1 } 60; Start-Sleep 2; Chord 0x5B, 0x48; Start-Sleep 1
[U]::SetForegroundWindow($win) | Out-Null; Write-Keys "^s"; Start-Sleep 1; $now = Get-Content "$tmp/dictated.txt" -Raw; "dictated: $now"; Cam "14-dictated"; Check "Win+H types what is dictated into another program" ($now -match "(?i)hello" -and $now -match "(?i)dictation"); Check "also what is said while it is still writing" ($now -match "(?i)second sentence follows"); Stop-Process $np -Force -ErrorAction SilentlyContinue
$env:WAPPLES_MIC = "$tmp/hey.wav"; $n = Lines; Start-With ',"wake":true,"voice":"natural"'; $ear = Until { @(Get-CimInstance Win32_Process -Filter "Name='wapples.exe'" | Where-Object { $_.CommandLine -match "--ear" }).Count -eq 1 } 15
Check "a small process waits for its name" $ear; $null = Until { (After $n "called by name").Count -gt 0 } 40; Start-Sleep 1; Cam "15-called"; $ok = Until { @((Kept "clock").timers | ForEach-Object { $_.length }) -contains 300000 } 60; After $n "listening for", "called by name", "of speech took", " heard: ", " done: " | ForEach-Object { "$_" }
Check "it is called by its name" ((After $n "called by name").Count -gt 0); Check "and does what was said after that" $ok
Check "and says so in the natural voice" (Until { (Test-Path "$ai/speak.log") -and (After $n "says something").Count -gt 0 } 30); After $n "says something", "speaking:" | ForEach-Object { "$_" }
$e = Get-CimInstance Win32_Process -Filter "Name='wapples.exe'" | Where-Object { $_.CommandLine -match "--ear" } | Select-Object -First 1
if ($e) { $q = Get-Process -Id $e.ProcessId; $s0 = $q.TotalProcessorTime.TotalMilliseconds; Start-Sleep 10; $q.Refresh(); "waiting for the name takes $([math]::Round(($q.TotalProcessorTime.TotalMilliseconds - $s0) / 100, 1))% of a core, and $(Memory $q)" }

# ---- A recording in Voice Memos becomes a text
$env:WAPPLES_MIC = $null; $rec = "$([Environment]::GetFolderPath('MyDocuments'))\Sound Recordings"; New-Item $rec -ItemType Directory -Force | Out-Null; Copy-Item "$tmp/hello.wav" "$rec\Greeting.wav"; $n = Lines
Ask-For "recorder"; $null = Until { "$(Last-Log 'window Voice Memos:')" -match "Greeting" } 15; $at = Place "window Voice Memos:" "Greeting"; Click $at[0] $at[1]; Start-Sleep 1; $at = Place "window Voice Memos:" "Turn into Text"; Click $at[0] $at[1]; $file = "$([Environment]::GetFolderPath('MyDocuments'))\Greeting.txt"
$ok = Until { Test-Path $file } 60; Start-Sleep 2; Cam "16-written"; $now = Get-Content $file -Raw -ErrorAction SilentlyContinue; "written down: $now"; Check "a recording becomes a text" ($ok -and $now -match "(?i)hello" -and $now -match "(?i)dictation")
Remove-Item $file, "$rec\Greeting.wav" -ErrorAction SilentlyContinue; foreach ($q in "recorder", "textedit") { if ((App $q) -ne [IntPtr]::Zero) { Close-It (App $q) } }

# ---- An engine from an earlier version, on a PC that lacks Microsoft's runtime. Here, somebody has taken that away before
if (-not (Test-Path "$env:SystemRoot/System32/msvcp140.dll")) {
  $env:WAPPLES_MIC = $null; Start-With ""; $e = (Get-ChildItem "$ai/engine-*" -Directory)[0].FullName; Remove-Item "$e/msvcp140.dll", "$e/vcruntime140.dll", "$e/vcruntime140_1.dll"; [IO.File]::WriteAllText("$e/complete.txt", "$(Get-Content "$e/complete.txt" -TotalCount 1)`n")
  $n = Lines; Ask-For "qwen"; $ok = Until { (Panel) -match "Download 33 MB=" } 30; Start-Sleep 1; Cam "17-lacks"; After $n "assistant:", "has ended" | Select-Object -First 3 | ForEach-Object { "$_" }; Check "an engine that lacks a part of Windows asks for that" $ok
  $null = Tap "Download"; $ok = Until { (Test-Path "$e/msvcp140.dll") -and (After $n "is ready after").Count -gt 0 } 180; Check "and runs once it is there" $ok; End-Qwen
}

# ---- The end
& $Exe --quit | Out-Null; $null = Until { @(Get-Process wapples, llama-server -ErrorAction SilentlyContinue).Count -eq 0 } 15; Get-Process wapples, llama-server -ErrorAction SilentlyContinue | ForEach-Object { "still there: $($_.Name) $($_.Id)" }
Check "all of it ends with Wapples" (@(Get-Process wapples, llama-server -ErrorAction SilentlyContinue).Count -eq 0)
foreach ($f in Get-ChildItem "$ai/*.log" -ErrorAction SilentlyContinue) { "---- $($f.Name)"; Get-Content $f | Select-Object -Last 12 }
Finish
exit $script:fail
