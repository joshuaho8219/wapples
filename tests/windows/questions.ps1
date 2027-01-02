# More questions for Qwen: about documents, pages in other browsers, a text that is too long to be read at once, and
# whatever else people want to have done.
param([string]$Exe, [string]$Out = "shots", [string]$Mind = "qwen-2b")
. "$PSScriptRoot/qwen.ps1"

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
$long = 1..36 | ForEach-Object { "Chapter $_. In the year $(1700 + 5 * $_) the village of Ostrow had $(200 + 37 * $_) people. " + ("They lived from fishing and from the mill, and little happened in those years that anybody wrote down. " * 4) + $(if ($_ -eq 31) { "But in 1855 a great fire destroyed the church and forty houses, and the baker Anton Krol saved eleven children." } else { "" }) }
$long -join "`r`n`r`n" | Set-Content "$docs/chronicle.txt"
function Front($script) { & $script; Start-Sleep 2; Ask-For "qwen"; Start-Sleep 2 }
function Gone($id) { if ((App $id) -ne [IntPtr]::Zero) { $q = 0; [U]::GetWindowThreadProcessId((App $id), [ref]$q) | Out-Null; Stop-Process -Id $q -Force -ErrorAction SilentlyContinue } }

Start-With ""; Ask-For "qwen"; $null = Until { (Open-Panel) -and (Panel) } 15; Start-Sleep 1; $null = Tap "Understand speech"; $null = Tap "Download"
Check "the model arrives" (Until { (Test-Path "$ai/qwen-2b-eyes/complete.txt") -and (Panel) -match "Ask Qwen=" } 1200); After 0 "fetched", "could not fetch", "nothing comes", "trying again", "no answer", "last minute", "answers with" | ForEach-Object { "$_" }; $null = Until { (After 0 "how to begin").Count -gt 0 } 120

# ---- Documents
Front { Ask-For "preview" "$docs\minutes.pdf"; $null = Until { (App "preview") -ne [IntPtr]::Zero } 15; Start-Sleep 2 }; Cam "a1-pdf"
$a = Ask "summarize this document"; Cam "a2-pdf"; Check "a PDF file in Preview" ($a -match "Rosa|Lind|June 19|48"); $a = Ask "when is the summer party" -Keep; Check "and a question about it" ($a -match "June 19"); Gone "preview"
Front { Start-Process $Exe -ArgumentList "--files", "`"$docs`""; $null = Until { [U]::Find("WapplesFinder") -ne [IntPtr]::Zero } 15; Start-Sleep 2; Write-Keys "offer"; Start-Sleep 1 }; Cam "a3-finder"
$a = Ask "summarize this document"; Cam "a4-docx"; Check "a Word file selected in the Finder" ($a -match "14,300|14.300|roof|Hartmann"); $f = [U]::Find("WapplesFinder"); if ($f -ne [IntPtr]::Zero) { Close-It $f }

# ---- Pages in other browsers than Edge
$html = "<title>The Norbury lighthouse</title><nav><a href=#>Home</a> <a href=#>Politics</a></nav><h1>Norbury lighthouse opens as a museum</h1><p>After eleven years of repairs, the lighthouse of Norbury opens its doors again this Saturday, this time as a museum. It was built in 1871 by the engineer Ada Fenwick, and its lamp guided ships past the cliffs until 2009, when it was switched off for good.</p><p>The town bought the tower for one pound and raised nearly two million for the work. Visitors can climb the 212 steps to the lamp room. Tickets cost six pounds, and children get in free of charge.</p>"
Set-Content "$tmp/page.html" $html; $url = "file:///$($tmp -replace '\\', '/')/page.html"
Front { Start-Process "$env:ProgramFiles\Google\Chrome\Application\chrome.exe" -ArgumentList "--no-first-run", "--no-default-browser-check", "--user-data-dir=$tmp/chrome", "--new-window", $url; $null = Until { (Titled "Norbury") -ne [IntPtr]::Zero } 30; Start-Sleep 3 }; $a = Ask "summarize this page"; Cam "b1-chrome"; Check "a page in Chrome" ($a -match "lighthouse" -and $a -match "museum|1871|Fenwick"); Get-Process chrome -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
Front { New-Item "$tmp/firefox" -ItemType Directory -Force | Out-Null; 'user_pref("browser.aboutwelcome.enabled", false); user_pref("browser.startup.homepage_override.mstone", "ignore"); user_pref("datareporting.policy.dataSubmissionEnabled", false); user_pref("browser.shell.checkDefaultBrowser", false); user_pref("browser.preonboarding.enabled", false); user_pref("termsofuse.bypassNotification", true);' | Set-Content "$tmp/firefox/user.js"; Start-Process "$env:ProgramFiles\Mozilla Firefox\firefox.exe" -ArgumentList "-no-remote", "-profile", "$tmp/firefox", $url; $null = Until { (Titled "Norbury") -ne [IntPtr]::Zero } 40; Start-Sleep 3 }; $a = Ask "summarize this page"; Cam "b2-firefox"; Check "a page in Firefox" ($a -match "lighthouse" -and $a -match "museum|1871|Fenwick"); Get-Process firefox -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1

# ---- A long text, which is read part by part
Front { Ask-For "textedit" "$docs\chronicle.txt"; $null = Until { (App "textedit") -ne [IntPtr]::Zero } 15 }; $n = Lines; $a = Ask "summarize this document" 400; Cam "c1-long"; After $n "the model took" | ForEach-Object { "$_".Substring(0, [math]::Min(160, "$_".Length)) }; Check "a long text, with the one thing that happened in it" ($a -match "fire|Krol|1855"); Gone "textedit"

# One that says nothing twice, and is too long to be read at once
$who = "Anna", "Bert", "Clara", "Dirk", "Edda", "Finn", "Greta"; $what = "rye bread", "plum cake", "poppy rolls", "apple pie", "ginger biscuits"; $to = "the school", "the harbour", "the hospital", "the town hall", "the inn", "the railway station"
(1..130 | ForEach-Object { "On day $_ of the year, $($who[$_ % 7]) baked $(11 + $_ * 3 % 50) trays of $($what[$_ % 5]) in the bakery on Mill Street and took them to $($to[$_ % 6]) before $(5 + $_ % 4) in the morning." }) -join "`r`n`r`n" | Set-Content "$docs/bakery.txt"
Front { Ask-For "textedit" "$docs\bakery.txt"; $null = Until { (App "textedit") -ne [IntPtr]::Zero } 15 }; $n = Lines; $a = Ask "summarize this document" 400; $parts = (After $n "the model took").Count - 1; "read in $parts parts"; Check "a longer one, part by part" ($parts -ge 2 -and $a -match "bak|bread|cake"); Gone "textedit"

# ---- Things to do
$a = Ask "remind me tomorrow at 9 to call the bank"; $e = (Kept "calendar").events | Where-Object { $_.title -match "bank" } | Select-Object -First 1; "reminder: $($e | ConvertTo-Json -Compress)"; Check "a reminder" ($e.start -eq 540 -and $e.alert -eq 0)
$a = Ask "wake me up at 7:30"; "alarms: $((Kept 'clock').alarms | ConvertTo-Json -Compress)"; Check "an alarm" ((Kept "clock").alarms.Count -gt 0 -or (Kept "clock").alarms)
$a = Ask "what time is it in Tokyo"; Check "the time in Tokyo" ($a -match "Tokyo"); $a = Ask "find the chronicle"; Check "a file by its name" ($a -match "Files for|Opened")
"The library opens at nine, and children pay nothing." | Set-Content "$tmp/text.txt"; $np = Start-Process notepad "$tmp/text.txt" -PassThru; Start-Sleep 3; $win = Titled "text"; [U]::SetForegroundWindow($win) | Out-Null; Start-Sleep 1; Write-Keys "^a"; Start-Sleep 1; Ask-For "qwen"; Start-Sleep 2
$a = Ask "translate this into German"; Cam "d1-german"; Check "a translation of what is selected, and no file of it" ($a -match "Bibliothek|Bücherei|Kinder" -and $a -notmatch "Wrote"); $a = Ask "can you make this sound more official"; Check "and something else to do with it" ($a -match "library" -and $a -match "Read" -and $a -notmatch "Wrote")
$a = Ask "make it shorter" -Keep; Check "and with what came of that" ($a -match "librar|nine|child" -and $a -notmatch "Wrote|Read"); $a = Ask "remind me about this tomorrow at 10"; Check "a reminder that says what it is about" ($a -match "Reminder: The library opens")
$a = Ask "put this window on the left half"; Start-Sleep 1; "the window is at $([U]::Inside((Titled 'text')))"; Cam "d2-left"; Check "a window on the left half" ($a -match "left"); $a = Ask "make a note of this"; Cam "d3-note"; Check "a note of what is selected" ($a -match "Note: The library opens"); Gone "stickies"; Stop-Process $np -Force -ErrorAction SilentlyContinue
# A text is the answer, and becomes a file for somebody who wants one
$mine = [Environment]::GetFolderPath("MyDocuments"); function Written($since) { Get-ChildItem $mine -File | Where-Object { $_.CreationTime -ge $since } | Select-Object -Last 1 }
$t0 = Get-Date; $a = Ask "write a letter to my landlord about the broken heating" 300; Cam "e1-letter"; Check "a letter, written out as the answer" ($a -match "Answer\(" -and $a -match "eating" -and $a -notmatch "Wrote" -and -not (Written $t0))
$n = Lines; $null = Tap "Save as Document"; $ok = Until { (After $n " done: .*Wrote").Count -gt 0 } 20; $f = Written $t0; Start-Sleep 1; Cam "e1-saved"; "saved as $($f.Name)"; Check "which becomes a document with a click" ($ok -and $f -and (Get-Content $f.FullName -Raw) -match "eating"); Gone "textedit"; if ($f) { Remove-Item $f.FullName }
$t0 = Get-Date; $a = Ask "write a short document about the history of the bicycle" 300; $f = Written $t0; "saved as $($f.Name)"; Check "and at once where somebody asks for one" ($a -match "Wrote" -and $f -and (Get-Content $f.FullName -Raw) -match "(?i)bicycle"); Gone "textedit"; if ($f) { Remove-Item $f.FullName }
$a = Ask "why is my PC slow?"; Cam "e2-slow"; $a = Ask "what is on my calendar tomorrow"; Check "the calendar of tomorrow" ($a -match "bank")

# ---- It makes room for what it has opened, and comes back when it is called, whenever that is
foreach ($wait in 0.5, 2.6, 5) {
  Ask-For "qwen"; Start-Sleep 1; $a = Ask "open calculator" 30; Start-Sleep $wait; $n = Lines; Ask-For "qwen"; Start-Sleep 4; "called again after $wait s: shown $(Open-Panel)"; Check "it comes back after $wait s" (Open-Panel)
  Gone "calculator"; Start-Sleep 1
}

# ---- A picture
Add-Type -AssemblyName System.Drawing; $pic = New-Object System.Drawing.Bitmap 900, 600; $g = [System.Drawing.Graphics]::FromImage($pic); $g.Clear([System.Drawing.Color]::SkyBlue); $g.FillEllipse([System.Drawing.Brushes]::Gold, 640, 60, 160, 160); $g.FillRectangle([System.Drawing.Brushes]::SeaGreen, 0, 420, 900, 180); $g.FillRectangle([System.Drawing.Brushes]::Firebrick, 200, 260, 220, 180); $g.FillPolygon([System.Drawing.Brushes]::SaddleBrown, [System.Drawing.Point[]]@((New-Object System.Drawing.Point 180, 260), (New-Object System.Drawing.Point 440, 260), (New-Object System.Drawing.Point 310, 150))); $g.Dispose(); $pic.Save("$docs/drawing.png"); $pic.Dispose()
Front { Ask-For "preview" "$docs\drawing.png"; $null = Until { (App "preview") -ne [IntPtr]::Zero } 15 }; $a = Ask "what is in this picture?" 200; Cam "f1-picture"; Check "a picture in Preview" ($a -match "house|sun|red|green"); Gone "preview"
& $Exe --quit | Out-Null
Finish
exit $script:fail
