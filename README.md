# Wapples

A liquid-glass, Mac-style desktop for Windows 10 and 11: a dock, a menu bar with each app's own menus, round window buttons on the left, a Finder for your files, and desktop icons to match.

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
| **Window frames** | Every app gets round red, yellow and green buttons on the left, a centered title, and rounder corners. Rest on the green one for tiling. Drag to an edge to snap, as always. |
| **Finder** (`Win+E`) | Your files as icons, a list, columns or a gallery, with a sidebar, search, quick looks, drag and drop, and the full Windows menu one click away under **More Options**. |
| **Desktop** | Icons from the top right down, without shortcut arrows. Open, drag, rename, copy and delete as before; they stay where you put them. |
| **Search** (`Alt+Space`) | Apps, open windows, files, Windows settings, actions, sums and unit conversions. |
| **Overview** (`Ctrl+Alt+Up`) | Every open window at once, live. |
| **Launchpad** (`Ctrl+Alt+A`) | All installed apps. |
| **Control Center** (`Ctrl+Alt+C`) | Wi-Fi, Bluetooth, dark mode, brightness, volume, now playing. |
| **Quick Look** (`Space`) | Preview the selected file in the Finder, on the desktop or in File Explorer; arrow keys move to the next one. |
| **Next window** (`` Alt+` ``) | Step through the windows of the current app. |
| **Hot corners, wallpapers, themes** | In Settings, along with one **Clarity** slider that takes every glass surface from clear to tinted. |

Everything Windows does still works: the Windows key, Snap Layouts, Task View, notifications, `Alt+Tab`, and right-click menus. **Show Windows Taskbar** in the orange menu brings the taskbar back without quitting. File Explorer is still there too: choose **Open in File Explorer** in the Finder, or turn the Finder, the window frames or the desktop icons off one by one in Settings.

## Staying light

- Nothing is redrawn unless it changed. When nothing is moving, the program is asleep, apart from a glance every few seconds at what lies behind the rounded corners of overlapping windows.
- Glass is refracted from the wallpaper. The screen is captured only while a window is actually underneath the dock, and only that strip of it. Title bars and corners look at the few pixels next to them, to match their colors.
- Live thumbnails are drawn by the Windows compositor, not by this program.
- It steps aside completely when something is full screen.
- Without a graphics card, as in most virtual machines, panels appear at once instead of animating.

Measured on the server editions of Windows 11 24H2 and Windows 10 21H2, with software graphics, by the tests in this repository: 1 to 11 ms of processor time in 10 idle seconds, which is about 0.1% of one core at most, and 24 to 31 MB of private memory after starting, desktop icons included. Opening every panel once brings that to between 40 and 51 MB. An open Finder takes another 31 to 36 MB, and gives it back after it is closed. A window title that changes ten times a second, or a file that is being written on the desktop, costs about 1% of a core while it lasts. A real graphics driver adds memory of its own. The program is a single file under 3 MB.

## Limits

- Only the frame around an app changes. What is inside it, such as buttons, scroll bars and dialogs, keeps its own look, because changing that would mean putting code into other programs.
- An app with tabs or menus in its title bar, such as a browser, gets its frame as an extra strip on top. All maximized windows leave room for one, 28 pixels at normal scale.
- Apps that draw their own window buttons without telling Windows keep those as well. Apps running as administrator keep their own frame, unless Wapples is running as administrator too.
- Folders opened by other programs, such as with **Show in folder** in a browser, still open in File Explorer.
- Sync marks, such as OneDrive's, are not shown on icons in the Finder or on the desktop.
- `Alt+Space` normally opens a window's system menu. Wapples uses it for Search; you can pick another shortcut in Settings.
- The dock appears on the main display only. Every display gets a menu bar.
- Badges come from apps that put one on their Windows taskbar button. Store apps that badge through Windows' notification service do not show theirs.
- Choosing a built-in wallpaper switches off Windows Spotlight, if that was picking yours. Quitting brings back its last picture; Spotlight itself has to be turned on again in Windows Settings.
- While a window is under the dock, the dock is left out of screenshots and recordings, because the glass would otherwise capture itself. Turn off **Refract moving windows** in Settings to avoid that.
- The interface is English only and has no screen-reader support yet. While a screen reader is running, folders open in File Explorer and the desktop keeps its own icons, which it can read.

## Privacy

No accounts, no telemetry, no network requests. Web search opens your browser only when you pick that result. Settings live in `%APPDATA%\Wapples`; the log and rendered wallpapers in `%LOCALAPPDATA%\Wapples`.

## Build

With [Rust](https://rustup.rs) on Windows:

```
cargo build --release
```

From Linux, install `mingw-w64` and add `--target x86_64-pc-windows-gnu`.

`cargo test --lib` runs the platform-independent tests anywhere. The scripts in `tests/windows` drive the real program on a Windows desktop: `desktop.ps1` tours Wapples itself, `frames.ps1`, `finder.ps1` and `icons.ps1` cover window frames, files and the desktop, and `features.ps1` checks that Windows' own features keep working beside it. They are meant for a throwaway machine, because they change files, display, language and theme settings and restart Explorer. GitHub Actions runs them on every push; the *more machines* workflow adds several displays and the older Windows shell.

## Credits

The interface typeface is [Inter](https://github.com/rsms/inter) by The Inter Project Authors, under the SIL Open Font License 1.1 ([license](assets/fonts/OFL.txt)).

Wapples is an independent project, not made by or connected with Apple or Microsoft. Finder and Launchpad are Apple's names for its own programs.
