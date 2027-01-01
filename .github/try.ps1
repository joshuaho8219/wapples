param([string]$Exe, [string]$Out = "shots", [string]$Mind = "qwen-2b")
. "$PSScriptRoot/../tests/windows/lib.ps1"
$env:WAPPLES_MOTION = "1"; Add-Type -AssemblyName System.Speech
$cfg = "$env:APPDATA/Wapples/settings.json"; New-Item (Split-Path $cfg) -ItemType Directory -Force | Out-Null
$ai = "$env:LOCALAPPDATA/Wapples/ai"; $tmp = "$env:TEMP/qwen-test"; New-Item $tmp -ItemType Directory -Force | Out-Null
function App($id) { [U]::Find("WapplesApp.$id") }
# The panel is no window like those of the others
function Open-Panel { [U]::Shown("Qwen") }
function Ask-For($id, $what = "") { $a = @("--app", $id); if ($what) { $a += "`"$what`"" }; Start-Process $Exe -ArgumentList $a }
function Start-With($more) {
  Get-Process wapples, llama-server -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
  ('{"welcomed":true,"desktop":{"icons":false},"assistant":{"mind":"' + $Mind + '"' + $more + '}}') | Set-Content $cfg
  $script:p = Start-Process $Exe -PassThru; $null = Until { [U]::Shown("Menu Bar") } 20; Start-Sleep 3
}
function Lines { @(Get-Content $Log -ErrorAction SilentlyContinue).Count }
# Everything in the log after this many lines that has one of these words in it
function After($n, $what) { @(Get-Content $Log -ErrorAction SilentlyContinue | Select-Object -Skip $n | Select-String $what) }
function Panel { "$(Last-Log 'window Qwen:')" }
# Click on something in the panel, by the beginning of its name
function Tap($name) {
  if ((Panel) -notmatch "(?:: |; )$name[^=;]*=(-?\d+),(-?\d+)") { Write-Host "no $name in: $(Panel)"; return $false }
  Click ([int]$Matches[1]) ([int]$Matches[2]); Start-Sleep -Milliseconds 400; $true
}
# Ask something by keyboard, and wait until it is done. Returns what it said and did
function Ask($text, $secs = 150, [switch]$Keep) {
  $null = Until { (Panel) -match "Ask Qwen=" } 60
  if (-not $Keep -and (Panel) -match "New Conversation=") { $null = Tap "New Conversation" }
  $n = Lines; $null = Tap "Ask Qwen"; Write-Keys $text; Start-Sleep -Milliseconds 300; $t = [Diagnostics.Stopwatch]::StartNew(); Write-Keys "{ENTER}"
  $null = Until { (After $n " done: ").Count -gt 0 } $secs; Start-Sleep -Milliseconds 700
  $a = "$(After $n ' done: ' | Select-Object -Last 1)" -replace "^.*? done: ", ""
  Write-Host "asked: $text -- after $([math]::Round($t.Elapsed.TotalSeconds - 0.7, 1)) s: $a"; $a
}
function Say($text, $file, $quiet = 2) {
  $s = New-Object System.Speech.Synthesis.SpeechSynthesizer
  $f = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo 16000, ([System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen), ([System.Speech.AudioFormat.AudioChannel]::Mono)
  $s.SetOutputToWaveFile($file, $f); $b = New-Object System.Speech.Synthesis.PromptBuilder
  $b.AppendBreak([TimeSpan]::FromSeconds($quiet)); foreach ($t in $text) { $b.AppendText($t); $b.AppendBreak([TimeSpan]::FromSeconds(1.1)) }; $b.AppendBreak([TimeSpan]::FromSeconds(4)); $s.Speak($b); $s.Dispose()
}
# The main window of whatever has this in its title, and the end of Qwen's process, not only of its panel
function Titled($t) { $q = Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowTitle -match $t } | Select-Object -First 1; if ($q) { $q.MainWindowHandle } else { [IntPtr]::Zero } }
function End-Qwen { $win = [U]::Find("WapplesApp.qwen.Core"); if ($win -ne [IntPtr]::Zero) { Close-It $win }; $null = Until { [U]::Find("WapplesApp.qwen.Core") -eq [IntPtr]::Zero } 10 }
function Kept($name) { Get-Content "$env:APPDATA/Wapples/$name.json" -Raw -ErrorAction SilentlyContinue | ConvertFrom-Json -ErrorAction SilentlyContinue }
function Engines { @(Get-Process llama-server -ErrorAction SilentlyContinue) }
function Cam($name) { Shot $name }
foreach ($c in "CASCADIA_HOSTING_WINDOW_CLASS", "ConsoleWindowClass") { $win = [U]::Find($c); if ($win -ne [IntPtr]::Zero) { [U]::ShowWindow($win, 6) | Out-Null } }
$docs = "$([Environment]::GetFolderPath('MyDocuments'))\Papers"; New-Item $docs -ItemType Directory -Force | Out-Null
# A PDF file with pages of text, and a Word file
function New-Pdf($file, $pages) {
  $o = @("<</Type/Catalog/Pages 2 0 R>>", "<</Type/Pages/Kids[$((0..($pages.Count - 1) | ForEach-Object { "$(4 + 2 * $_) 0 R" }) -join ' ')]/Count $($pages.Count)>>", "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>"); $n = 5
  foreach ($p in $pages) { $t = "BT /F1 17 Tf 60 720 Td 26 TL " + (($p | ForEach-Object { "($_) Tj T*" }) -join " ") + " ET"; $o += "<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Contents $n 0 R/Resources<</Font<</F1 3 0 R>>>>>>", "<</Length $($t.Length)>>stream`n$t`nendstream"; $n += 2 }
  $s = "%PDF-1.4`n"; $at = @(); foreach ($x in $o) { $at += $s.Length; $s += "$($at.Count) 0 obj`n$x`nendobj`n" }
  $x0 = $s.Length; $s += "xref`n0 $($o.Count + 1)`n0000000000 65535 f `n"; foreach ($a in $at) { $s += "{0:d10} 00000 n `n" -f $a }
  [IO.File]::WriteAllText($file, $s + "trailer`n<</Size $($o.Count + 1)/Root 1 0 R>>`nstartxref`n$x0`n%%EOF`n")
}
function New-Docx($file, $paras) {
  $d = "$tmp/docx"; Remove-Item $d, $file -Recurse -Force -ErrorAction SilentlyContinue; New-Item "$d/word", "$d/_rels" -ItemType Directory -Force | Out-Null
  [IO.File]::WriteAllText("$d/[Content_Types].xml", '<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>')
  [IO.File]::WriteAllText("$d/word/document.xml", '<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>' + (($paras | ForEach-Object { "<w:p><w:r><w:t>$_</w:t></w:r></w:p>" }) -join "") + '</w:body></w:document>')
  Add-Type -AssemblyName System.IO.Compression.FileSystem; [IO.Compression.ZipFile]::CreateFromDirectory($d, $file)
}
New-Pdf "$docs/minutes.pdf" @(@("Minutes of the Norbury garden club", "Meeting of May 4", "The club has 48 members.", "Rosa Lind was elected chair for two years."), @("The summer party is on June 19 at the old mill.", "Every member brings a dish.", "The yearly fee rises from 12 to 15 pounds."))
New-Docx "$docs/offer.docx" @("Offer from Hartmann Roofing", "We offer you a new roof for the barn at a price of 14,300 euros.", "The work begins on April 12 and takes nine days.", "This offer is valid until March 31.")
$long = 1..60 | ForEach-Object { "Chapter $_. In the year $(1700 + 5 * $_) the village of Ostrow had $(200 + 37 * $_) people. " + ("They lived from fishing and from the mill, and little happened in those years that anybody wrote down. " * 4) + $(if ($_ -eq 31) { "But in 1855 a great fire destroyed the church and forty houses, and the baker Anton Krol saved eleven children." } else { "" }) }
$long -join "`r`n`r`n" | Set-Content "$docs/chronicle.txt"
function Front($script) { & $script; Start-Sleep 2; Ask-For "qwen"; Start-Sleep 2 }
function Gone($id) { if ((App $id) -ne [IntPtr]::Zero) { $q = 0; [U]::GetWindowThreadProcessId((App $id), [ref]$q) | Out-Null; Stop-Process -Id $q -Force -ErrorAction SilentlyContinue } }

Start-With ""; Ask-For "qwen"; $null = Until { (Open-Panel) -and (Panel) } 15; Start-Sleep 1; $null = Tap "Understand speech"; $null = Tap "Download"
Check "fetched" (Until { (Test-Path "$ai/qwen-2b-eyes/complete.txt") -and (Panel) -match "Ask Qwen=" } 420); $null = Until { (After 0 "how to begin").Count -gt 0 } 120

Front { Ask-For "preview" "$docs\minutes.pdf"; $null = Until { (App "preview") -ne [IntPtr]::Zero } 15; Start-Sleep 2 }; Cam "a1-pdf"
$a = Ask "summarize this document"; Cam "a2-pdf"; Check "a PDF file in Preview" ($a -match "Rosa|Lind|June 19|48"); $a = Ask "when is the summer party" -Keep; Check "and a question about it" ($a -match "June 19"); Gone "preview"
Front { Start-Process $Exe -ArgumentList "--files", "`"$docs`""; $null = Until { [U]::Find("WapplesFinder") -ne [IntPtr]::Zero } 15; Start-Sleep 2; Write-Keys "offer"; Start-Sleep 1 }; Cam "a3-finder"
$a = Ask "summarize this document"; Cam "a4-docx"; Check "a Word file selected in the Finder" ($a -match "14,300|14.300|roof|Hartmann"); $f = [U]::Find("WapplesFinder"); if ($f -ne [IntPtr]::Zero) { Close-It $f }
$html = "<title>The Norbury lighthouse</title><nav><a href=#>Home</a> <a href=#>Politics</a></nav><h1>Norbury lighthouse opens as a museum</h1><p>After eleven years of repairs, the lighthouse of Norbury opens its doors again this Saturday, this time as a museum. It was built in 1871 by the engineer Ada Fenwick, and its lamp guided ships past the cliffs until 2009, when it was switched off for good.</p><p>The town bought the tower for one pound and raised nearly two million for the work. Visitors can climb the 212 steps to the lamp room. Tickets cost six pounds, and children get in free of charge.</p>"
Set-Content "$tmp/page.html" $html; $url = "file:///$($tmp -replace '\\', '/')/page.html"
Front { Start-Process "$env:ProgramFiles\Google\Chrome\Application\chrome.exe" -ArgumentList "--no-first-run", "--no-default-browser-check", "--user-data-dir=$tmp/chrome", "--new-window", $url; $null = Until { (Titled "Norbury") -ne [IntPtr]::Zero } 30; Start-Sleep 3 }; $a = Ask "summarize this page"; Cam "b1-chrome"; Check "a page in Chrome" ($a -match "lighthouse" -and $a -match "museum|1871|Fenwick"); Get-Process chrome -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
Front { New-Item "$tmp/firefox" -ItemType Directory -Force | Out-Null; 'user_pref("browser.aboutwelcome.enabled", false); user_pref("browser.startup.homepage_override.mstone", "ignore"); user_pref("datareporting.policy.dataSubmissionEnabled", false); user_pref("browser.shell.checkDefaultBrowser", false);' | Set-Content "$tmp/firefox/user.js"; Start-Process "$env:ProgramFiles\Mozilla Firefox\firefox.exe" -ArgumentList "-no-remote", "-profile", "$tmp/firefox", $url; $null = Until { (Titled "Norbury") -ne [IntPtr]::Zero } 40; Start-Sleep 3 }; $a = Ask "summarize this page"; Cam "b2-firefox"; Check "a page in Firefox" ($a -match "lighthouse" -and $a -match "museum|1871|Fenwick"); Get-Process firefox -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
Front { Ask-For "textedit" "$docs\chronicle.txt"; $null = Until { (App "textedit") -ne [IntPtr]::Zero } 15 }; $n = Lines; $a = Ask "summarize this document" 400; Cam "c1-long"; After $n "the model took" | ForEach-Object { "$_".Substring(0, [math]::Min(160, "$_".Length)) }; Check "a long text, with the one thing that happened in it" ($a -match "fire|Krol|1855"); Gone "textedit"
$a = Ask "remind me tomorrow at 9 to call the bank"; $e = (Kept "calendar").events | Where-Object { $_.title -match "bank" } | Select-Object -First 1; "reminder: $($e | ConvertTo-Json -Compress)"; Check "a reminder" ($e.start -eq 540 -and $e.alert -eq 0)
$a = Ask "wake me up at 7:30"; "alarms: $((Kept 'clock').alarms | ConvertTo-Json -Compress)"; Check "an alarm" ((Kept "clock").alarms.Count -gt 0 -or (Kept "clock").alarms)
$a = Ask "what time is it in Tokyo"; Check "the time in Tokyo" ($a -match "Tokyo"); $a = Ask "find the chronicle"; Check "a file by its name" ($a -match "chronicle")
"The library opens at nine, and children pay nothing." | Set-Content "$tmp/text.txt"; $np = Start-Process notepad "$tmp/text.txt" -PassThru; Start-Sleep 3; $win = Titled "text"; [U]::SetForegroundWindow($win) | Out-Null; Start-Sleep 1; Write-Keys "^a"; Start-Sleep 1; Ask-For "qwen"; Start-Sleep 2
$a = Ask "translate this into German"; Cam "d1-german"; Check "a translation of what is selected" ($a -match "Bibliothek|Bücherei|Kinder")
$a = Ask "put this window on the left half"; Start-Sleep 1; "the window is at $([U]::Inside((Titled 'text')))"; Cam "d2-left"; Check "a window on the left half" ($a -match "left"); Stop-Process $np -Force -ErrorAction SilentlyContinue
$a = Ask "write a letter to my landlord about the broken heating" 300; Cam "e1-letter"; Check "a letter" ($a -match "etter|TextEdit|andlord"); Gone "textedit"
$a = Ask "why is my PC slow?"; Cam "e2-slow"; $a = Ask "what is on my calendar tomorrow"; Check "the calendar of tomorrow" ($a -match "bank")
Add-Type -AssemblyName System.Drawing; $pic = New-Object System.Drawing.Bitmap 900, 600; $g = [System.Drawing.Graphics]::FromImage($pic); $g.Clear([System.Drawing.Color]::SkyBlue); $g.FillEllipse([System.Drawing.Brushes]::Gold, 640, 60, 160, 160); $g.FillRectangle([System.Drawing.Brushes]::SeaGreen, 0, 420, 900, 180); $g.FillRectangle([System.Drawing.Brushes]::Firebrick, 200, 260, 220, 180); $g.FillPolygon([System.Drawing.Brushes]::SaddleBrown, [System.Drawing.Point[]]@((New-Object System.Drawing.Point 180, 260), (New-Object System.Drawing.Point 440, 260), (New-Object System.Drawing.Point 310, 150))); $g.Dispose(); $pic.Save("$docs/drawing.png"); $pic.Dispose()
Front { Ask-For "preview" "$docs\drawing.png"; $null = Until { (App "preview") -ne [IntPtr]::Zero } 15 }; $a = Ask "what is in this picture?" 200; Cam "f1-picture"; Check "a picture in Preview" ($a -match "house|sun|red|green"); Gone "preview"
& $Exe --quit | Out-Null
Finish
exit $script:fail
