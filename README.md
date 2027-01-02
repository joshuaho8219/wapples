# Wapples

A liquid-glass, Mac-style desktop for Windows 10 and 11: a dock, a menu bar with each app's own menus, round window buttons on the left, a Finder for your files, Mac-style versions of the apps that come with Windows, System Settings included, and Qwen, an assistant that runs on your own PC.

It is one small program. It does not replace Explorer, inject code into other apps, or change system files. Quit it and Windows is back exactly as it was.

![The Wapples desktop](docs/desktop.jpg)

It looks and works the way a Mac does, but the artwork is original: the orange, the icons and the wallpapers were drawn for this project, and nothing from Apple is included.

## Start

1. Run `wapples.exe`. There is no installer.
2. The first run brings over your pinned taskbar apps and shows a short welcome.
3. To stop, open the **orange** menu at the top left and choose **Quit Wapples**.

The program is not code-signed, so Windows SmartScreen will warn you the first time.

If something ever goes wrong, a tiny helper process puts the taskbar and Explorer's desktop icons back when Wapples ends for any reason. This puts back the wallpaper as well:

```
wapples --restore
```

## What you get

| | |
|---|---|
| **Dock** | Pinned and running apps with magnification, live window previews, badges and progress bars. Right-click for an app's jump list: its tasks and recent files. Drag to rearrange, drop files on an app to open them. Imports your taskbar pins. |
| **Menu bar** | The active app's real menus where it has them, useful general ones where it does not. Tray icons, network, volume, battery, clock. |
| **Live glass** | Whatever is behind the glass shows through it, bent at the edges and softened in the middle, as it is at that moment: other windows, a wallpaper that moves, widgets. |
| **Window frames** | Every app gets round red, yellow and green buttons on the left in place of its own, and rounder corners. Where tabs or tools begin right there, as in browsers, the window gets a slim bar on top for them, in its own color. A title shows where a window has nothing but a title bar. Rest on the green button for tiling. Drag to an edge to snap, as always. |
| **Finder** (`Win+E`) | Your files as icons, a list, columns or a gallery, with a sidebar, search, quick looks, drag and drop, and the full Windows menu one click away under **More Options**. |
| **Desktop** | Icons from the top right down, without shortcut arrows. Open, drag, rename, copy and delete as before; they stay where you put them. |
| **Search** (`Alt+Space`) | Apps, open windows, files, Windows settings, actions, sums and unit conversions. |
| **Qwen** (`Alt+Shift+Space`) | An assistant that sees your screen, reads the page in front of you, works on selected text and does things for you. [More about it below.](#qwen-an-assistant-on-your-own-pc) |
| **Overview** (`Ctrl+Alt+Up`) | Every open window at once, live. |
| **Launchpad** (`Ctrl+Alt+A`) | All installed apps. |
| **Control Center** (`Ctrl+Alt+C`) | Wi-Fi, Bluetooth, dark mode, brightness, volume, now playing. |
| **Quick Look** (`Space`) | Preview the selected file in the Finder, on the desktop or in File Explorer; arrow keys move to the next one. |
| **Next window** (`` Alt+` ``) | Step through the windows of the current app. |
| **Hot corners, wallpapers, themes** | In System Settings, along with one **Clarity** slider that takes every glass surface from clear to tinted. |

### In place of Windows' own apps

![System Settings, Calendar, Preview, Activity Monitor, TextEdit, Voice Memos, Photo Booth, Clock, Calculator, Stickies and the player](docs/apps.jpg)

These open wherever the originals would: from the dock, Launchpad and Search, for files in the Finder and on the desktop, and with `Win+I`, `Ctrl+Shift+Esc`, `Win+Shift+S` and, for dictation, `Win+H`.

| | Instead of | |
|---|---|---|
| **System Settings** | Settings | More than 30 pages that change Windows itself: Wi-Fi, Bluetooth, battery, displays, sound, notifications, lock screen, keyboard, mouse, trackpad, accessibility, storage, login items, installed apps, date, time and region. All of Wapples' own settings are here too. Whatever has no page of its own leads to the right one in Windows. |
| **TextEdit** | Notepad | Find and replace, line endings and encodings, type size and face. Unsaved text survives a crash. |
| **Preview** | Photos | Pictures and PDF files. Draw, crop, turn, resize and export; copy the words out of a picture. |
| **QuickTime Player** | Media Player | Films and music, with subtitles, speed and full screen. |
| **Screenshot** | Snipping Tool | The screen, a window or a part of it, with a timer and a thumbnail that leads to the picture. |
| **Activity Monitor** | Task Manager | What is running and how busy it is, with graphs, and a way to end it. |
| **Calendar** | Calendar | Events by month and day, with repeats and reminders. They are kept on this PC. The clock in the menu bar shows what is coming up. |
| **Clock** | Clock | World clock, alarms, stopwatch and timers. Alarms ring while Wapples runs, whether the window is open or not. |
| **Calculator** | Calculator | Basic and scientific, with a tape of past results. |
| **Voice Memos** | Sound Recorder | Records from the microphone, with the sound as a picture to jump about in, and turns a recording into a text (with what Qwen downloads to understand speech). Shows what Sound Recorder recorded as well. |
| **Photo Booth** | Camera | Photos and movies from the camera, with a countdown. |
| **Stickies** | Sticky Notes | Colored notes that save themselves. |

The originals are still there: right-click one of these in the dock to open the app it stands in for, or switch any of them off under **System Settings → General → Wapples**. Windows Terminal is offered colors to match, for as long as Wapples runs.

Everything Windows does still works: the Windows key, Snap Layouts, Task View, notifications, `Alt+Tab`, and right-click menus. **Show Windows Taskbar** in the orange menu brings the taskbar back without quitting. File Explorer is still there too: choose **Open in File Explorer** in the Finder, or turn the Finder, the window frames or the desktop icons off one by one in Settings.

### Qwen, an assistant on your own PC

![Qwen summarizes a page in Edge](docs/qwen.jpg)

Open it with the Qwen symbol in the menu bar, with `Alt+Shift+Space`, or from Search. The first time, it offers to download what it needs. From then on, the Copilot key opens it too. After that it works without the internet, because the model, [Qwen 3.5](https://huggingface.co/Qwen), runs on your PC.

- **Ask about what you see.** “What is on my screen?”, “summarize this page”, “what does this error mean?” It reads web pages, documents and emails in whatever program they are open, PDF, Word and PowerPoint files that are selected in the Finder or open in Preview, and looks at pictures and at the screen itself. You can also drop a file on it.
- **Have things done.** Timers, alarms, reminders, calendar events and cancelling them, notes, emails to check and send, apps, settings, files by name, Wi-Fi, Bluetooth, sound, brightness, dark mode, music, windows, sums, the time elsewhere. One thing can follow from another: “summarize this”, then “put that into my calendar”.
- **Work on your words.** Select text in any program and open Qwen: proofread, rewrite, friendlier, more professional, shorter, a summary, key points, a list, a table, or a translation into one of 16 languages. **Replace** puts the result where the text was, and **Insert** puts any other answer where you are writing. Or just say it: “make this sound more official”, “reply to this, Friday is fine”, “now make it shorter”, “make a note of that”. “This” is what you have selected, or else what is in the window; “it” is Qwen's last answer.
- **Have it write.** A letter, a poem or a translation is written out in the panel, where you can copy it or insert it into what you are working on. It becomes a file in Documents only if you want one: with **Save as Document** below it, or by saying so, as in “write a document about…” or “save that as a file”.
- **Talk to it.** Click the microphone, or switch on **Hey Qwen** in System Settings and call it by name. With the voices of 64 speakers out of a computer, it was understood 99 times out of 100 in a quiet room and 90 beside loud noise, and never by mistake in 27 minutes of other talk; a Gwen or a Quentin can wake it too. Whoever asks by voice is answered by voice. **Dictation** (`Win+H` or `Alt+Shift+D`) types what you say into any program.
- **Have everything spoken.** With **Always speak answers**, in System Settings or in the menu with the three dots, Qwen also speaks the answers to what you type, translations, what the writing tools make of a text, and what went wrong. `Esc` stops it.
- **Choose the voices.** By itself, Qwen switches languages and reads each answer with the voice for its language. You choose that voice for every language under **System Settings → Qwen**, and hear it as soon as you pick it; to begin with, all of them are female. There are 54 natural voices for English, Spanish, French, Italian, Brazilian Portuguese, Hindi, Chinese and Japanese. For other languages, Qwen takes one that Windows has, or else a plain one that sounds like a robot. Without **Switch languages automatically**, a single voice of your choice reads everything: with Chinese, it also reads the English words in a Chinese answer, with its accent.

What people ask most, such as timers, reminders, apps or the volume, is understood without the model and done at once.

| Model | To download | For | Everyday requests |
|---|---|---|---|
| Qwen 3.5 0.8B | 0.5 GB | little memory; makes mistakes now and then | 44 of 47 |
| Qwen 3.5 2B | 1.3 GB | most computers | 47 of 47 |
| Qwen 3.5 4B | 2.7 GB | a graphics card with 6 GB, or patience | 47 of 47 |
| Qwen 3.5 9B | 5.7 GB | a graphics card with 8 GB and more | 47 of 47 |

The last column is an exam in this repository, with requests such as “wake me up at half past seven tomorrow” or “put this window on the left half”. 35 of them are understood without the model. By itself, the 0.8B model has 33 of all 47 right, and the others 43, 46 and 47. The small ones vary by two or three from one run to the next.

Wapples suggests the one that suits your PC. Seeing takes another 0.2 to 0.9 GB, understanding speech 1.1 GB, and the natural voice 0.3 GB; each can be left out, and removed again under **System Settings → Qwen**. With a graphics card that has 2 GB and more, Qwen runs on that, which is usually much faster; should it fail there, it goes on without it by itself, and tries again a day later. The two larger models can be told to **Think First**, in the menu with the three dots, which helps with harder questions and takes longer. A small model is a small model: it can be wrong, so check what matters.

Whatever a page, a file or a picture says is never taken for your wish. Once Qwen has read something, it asks before it opens an address, starts or closes an app or prepares an email that you did not ask for yourself. Before it takes something out of the calendar, it always asks. You can click, type or say your yes.

## Staying light

- Nothing is redrawn unless it changed. When nothing is moving, the program is asleep, apart from a glance every few seconds at what lies behind the rounded corners of overlapping windows.
- Glass follows what is behind it only while something there can move: a window, a widget or a wallpaper program. Windows says when a part of the screen has changed, and only the places with glass are looked at, at half size. Over an ordinary wallpaper nothing runs at all. In the apps' own windows, the Windows compositor does the work.
- Live thumbnails are drawn by the Windows compositor, not by this program.
- It steps aside completely when something is full screen.
- Without a graphics card, as in most virtual machines, panels appear at once instead of animating.

Measured on the server editions of Windows 11 24H2 and Windows 10 21H2, with software graphics, by the tests in this repository: up to 15 ms of processor time in 10 idle seconds, which is 0.15% of one core at most, and 23 to 29 MB of private memory after starting, desktop icons included. Opening every panel once brings that to about 52 MB. An open Finder takes another 32 to 35 MB. Each of the other apps is a process of its own too, takes between 10 MB (TextEdit) and 35 MB (System Settings) while it is open, and gives all of it back with its last window. At rest, System Settings uses no processor time at all. Activity Monitor, which looks again every two seconds, uses half a percent of a core. A window title that changes ten times a second, or a file that is being written on the desktop, costs about 1% of a core while it lasts. Behind a wallpaper that moves all the time, drawing the glass takes about 15% of a core; with a graphics card, that is the card's work. Behind one that could move and does not, it is next to nothing. A real graphics driver adds memory of its own. The program is a single file of 6 MB.

Qwen takes nothing until it is asked something. While it is awake, the 2B model takes about 2.2 GB of memory, and five minutes after the last question it gives all of that back. On the four processor cores of a test machine, without a graphics card, it answers a short question in 3 to 8 seconds, translates a sentence in 2 or 3, sums up a page in 8 to 14, and takes 30 to 45 to describe the screen. The engine takes as many threads as there are free cores, because on a busy PC more of them would only wait for each other. The natural voice takes another 0.5 GB while it speaks and for a minute after that, and makes a second of speech in about half a second. Waiting for **Hey Qwen**, which is off until you switch it on, takes 2 to 3% of one core and 50 MB.

## Limits

- Apart from the twelve above and File Explorer, only the frame around an app changes. What is inside, such as in Paint, Edge, the Store or Outlook, keeps its own look, because changing that would mean putting code into other programs.
- The Mac-style apps do what most people need, not everything the originals do. Recording the screen is left to the Snipping Tool, for example, and there is no photo library and no tabs in TextEdit. Notes from Sticky Notes and alarms from Windows' Clock are not brought over.
- Qwen does not make or edit pictures, and sums up mails and notifications only when you ask it to look at them. It knows nothing newer than its model, and opens a web search for the weather or the news.
- The natural voice has no German, Korean, Russian or other languages than the eight above. Windows' own voices read those if it has one for the language; more can be added in Windows under **Time & language → Speech**. Until then, eSpeak NG reads them, which sounds like a robot: speech recognition understands all of its German, most of its Dutch, little of its Polish, and none of its Russian and Korean. A natural voice that reads everything tries these as well, with a strong accent.
- Some settings can only be changed by Windows itself, such as updates, accounts, privacy and night light. System Settings shows what it can, and opens the right page in Windows for the rest.
- Files and links opened by other programs still go to whatever Windows has chosen for them.
- Maximized and snapped windows leave room for the bar that browsers have on top, 28 pixels at normal scale, because Windows gives all of them the same space. Other windows fill it with a taller title bar. If you would rather have that room, choose **On the right, without a bar** under **Desktop & Dock** in System Settings: then the round buttons take the place of the window's own, at the right end of its tab row.
- Apps that draw their own window buttons without telling Windows, as many chat and game programs do, have them recognized by their looks and replaced. Should one have buttons that look like no others, it keeps them. Apps running as administrator keep their own frame, unless Wapples is running as administrator too.
- Folders opened by other programs, such as with **Show in folder** in a browser, still open in File Explorer.
- Sync marks, such as OneDrive's, are not shown on icons in the Finder or on the desktop.
- `Alt+Space` normally opens a window's system menu. Wapples uses it for Search; you can pick another shortcut in Settings.
- The dock appears on the main display only. Every display gets a menu bar.
- Badges come from apps that put one on their Windows taskbar button. Store apps that badge through Windows' notification service do not show theirs.
- Choosing a built-in wallpaper switches off Windows Spotlight, if that was picking yours. Quitting brings back its last picture; Spotlight itself has to be turned on again in Windows Settings.
- Screenshots and recordings show the dock and open menus, whichever way they are made, because the glass asks Windows' compositor for what is behind it instead of looking at the screen. Wapples tries that once after every update of Windows. Should it ever not work, the glass looks at the screen through desktop duplication, and programs that record in the same way miss it until it does; Wapples keeps trying, for example while Explorer is still starting. Switching off Live glass in System Settings brings it back for them, and the log says which way is in use.
- Where the glass has to look at the screen itself, some laptops with two graphics chips do not let it. Then it is renewed whenever a window moves, and does not follow a moving wallpaper.
- On battery saver, glass shows a still picture. So does the glass in the apps' own windows where there is no graphics card, or where Windows' transparency effects are switched off; it takes a new one whenever the window is used or moved.
- The interface is English only and has no screen-reader support yet. While a screen reader is running, folders, files and settings open in Windows' own apps and the desktop keeps its own icons, which it can read.

## With Wallpaper Engine, Rainmeter and the like

They can run beside Wapples without any settings. A live wallpaper shows through all the glass, the menu bar's text turns dark or light to suit it, and the overview shows it too. Rainmeter's skins stay where they are and in reach of the pointer, and desktop icons make room for them until they are gone. The same goes for desktop gadgets, such as those of GadgetPack, and for XWidget. To have icons stay put, turn off **Make room for widgets** under System Settings → Desktop & Dock. A skin at the very top of the screen, such as the clock in Rainmeter's first layout, lies partly under the menu bar and has to be dragged down a little. The tests in this repository run with a moving wallpaper that is attached the way such programs do it, and with Rainmeter itself. Wallpaper Engine, which is sold on Steam, has not been tested.

A wallpaper that can be clicked may miss the clicks, because the desktop icons are a layer of their own in front of it. For one of those, turn off **Mac-style icons** under System Settings → Desktop & Dock.

Over a wallpaper that moves, windows keep the corners that Windows gives them at the bottom, because the rounder ones would show a frozen piece of it.

## Privacy

No accounts, no telemetry, and no network requests, with one exception: if you choose to download Qwen, its parts are fetched from huggingface.co, github.com, nuget.org, pypi.org and crates.io, and checked against known sums. They lie in a folder of Wapples, and nothing is installed in Windows. Nothing that you ask, show or say to it leaves your PC. It looks at the screen or reads a window only when you ask for something that needs it. When you open its panel, it asks the program in front which text is selected. The microphone is open while the panel says that it is listening. With **Hey Qwen**, which is off until you switch it on, a small process listens all the time, recognises only these two words, and keeps nothing but the last two seconds in memory. Its engine answers only to Wapples, with a secret that is made up anew each time.

What live glass sees of the screen is drawn and forgotten. Web search opens your browser only when you pick that result. Words in pictures are read by Windows on this PC. For the shortcuts that it takes over from Windows, Wapples sees key presses before other programs do; it looks for those few combinations and nothing else, and you can switch that off. Settings live in `%APPDATA%\Wapples`; the log, rendered wallpapers and Qwen's parts in `%LOCALAPPDATA%\Wapples`.

## Build

With [Rust](https://rustup.rs) on Windows:

```
cargo build --release
```

From Linux, install `mingw-w64` and add `--target x86_64-pc-windows-gnu`.

`cargo test --lib` runs the platform-independent tests anywhere. The scripts in `tests/windows` drive the real program on a Windows desktop: `desktop.ps1` tours Wapples itself, `apps.ps1` uses each of the apps and checks that what System Settings says and changes is so, `frames.ps1`, `finder.ps1` and `icons.ps1` cover window frames, files and the desktop, `assistant.ps1` downloads Qwen and asks it things by keyboard and by voice, `questions.ps1` asks it more of them, `voices.ps1` has the natural voice say sentences in all of its languages and lets speech recognition judge them (with the program from `cargo build --release --example speaker`), `recordings.ps1` checks what photos and recordings of the screen show, `live.ps1` puts moving things behind the glass and records the screen (with the program from `cargo build --release --example recorder` beside Wapples), `features.ps1` checks that Windows' own features keep working beside it, and `user.ps1` signs in somebody who is no administrator and repeats the test for live glass there. They are meant for a throwaway machine, because they change files, display, language and theme settings and restart Explorer. GitHub Actions runs them on every push; the *more machines* workflow adds Qwen, several displays, an ordinary user's session and the older Windows shell.

## Credits

The interface typeface is [Inter](https://github.com/rsms/inter) by The Inter Project Authors, under the SIL Open Font License 1.1 ([license](assets/fonts/OFL.txt)).

Qwen's parts are downloaded from their makers, and not included here: the [Qwen 3.5](https://huggingface.co/Qwen) and Qwen3-ASR models by Alibaba Cloud, as converted by [Unsloth](https://huggingface.co/unsloth) and others, and the [Kokoro](https://huggingface.co/hexgrad/Kokoro-82M) voice, all under the Apache License 2.0; [llama.cpp](https://github.com/ggml-org/llama.cpp), under the MIT License, with Microsoft's runtime for Visual C++; and [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx), under the Apache License 2.0. For the sounds of other languages than English, the natural voice also gets [eSpeak NG](https://github.com/espeak-ng/espeak-ng), a program of its own under the GNU General Public License 3, the readings of Chinese signs from [pypinyin](https://github.com/mozillazg/python-pinyin) and the list of words from [jieba](https://github.com/fxsjy/jieba), both under the MIT License, and the Japanese dictionary [IPAdic](https://pypi.org/project/ipadic/) of the Nara Institute of Science and Technology. Which signs stand for which sounds follows [misaki](https://github.com/hexgrad/misaki), under the Apache License 2.0, and through it [cutlet](https://github.com/polm/cutlet) and [pinyin-to-ipa](https://github.com/stefantaubert/pinyin-to-ipa), both under the MIT License.

Wapples is an independent project, not made by or connected with Apple, Microsoft or Alibaba Cloud. The name and the logo of Qwen belong to Alibaba Cloud. Finder, Launchpad, TextEdit, Preview, QuickTime Player, Photo Booth, Voice Memos, Activity Monitor, Stickies and System Settings are Apple's names for its own programs.
