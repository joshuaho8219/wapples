# Wapples

A liquid-glass desktop for Windows 10 and 11: a dock, a menu bar with each app's own menus, search, a control center and a window overview, all drawn on refracting glass.

It is one small program. It does not replace Explorer, inject code into other apps, or change system files. Quit it and Windows is back exactly as it was.

![The Wapples desktop](docs/desktop.jpg)

The layout follows the way a Mac works. The artwork is original: the logo, icons, window buttons and wallpapers were made for this project, and nothing from Apple is included.

## Start

1. Run `wapples.exe`. There is no installer.
2. The first run brings over your pinned taskbar apps and shows a short welcome.
3. To stop, open the **W** menu at the top left and choose **Quit Wapples**.

The program is not code-signed, so Windows SmartScreen will warn you the first time.

If something ever goes wrong, a tiny helper process puts the taskbar back when Wapples ends for any reason. This puts back the wallpaper as well:

```
wapples --restore
```

## What you get

| | |
|---|---|
| **Dock** | Pinned and running apps with magnification, live window previews, badges and progress bars. Right-click for an app's jump list: its tasks and recent files. Drag to rearrange, drop files on an app to open them. Imports your taskbar pins. |
| **Menu bar** | The active app's real menus where it has them, useful general ones where it does not. Tray icons, network, volume, battery, clock. |
| **Search** (`Alt+Space`) | Apps, open windows, files, Windows settings, actions, sums and unit conversions. |
| **Overview** (`Ctrl+Alt+Up`) | Every open window at once, live. |
| **Library** (`Ctrl+Alt+A`) | All installed apps. |
| **Control Center** (`Ctrl+Alt+C`) | Wi-Fi, Bluetooth, dark mode, brightness, volume, now playing. |
| **Peek** (`Space` in File Explorer) | Preview the selected file; arrow keys move to the next one. |
| **Window buttons** | Colored beads over the real minimize, maximize and close buttons, plus translucent title bars on Windows 11. |
| **Next window** (`` Alt+` ``) | Step through the windows of the current app. |
| **Hot corners, wallpapers, themes** | In Settings, along with one **Clarity** slider that takes every glass surface from clear to tinted. |

Everything Windows does still works: the Windows key, Snap Layouts, Task View, notifications, `Alt+Tab`, and right-click menus. **Show Windows Taskbar** in the W menu brings the taskbar back without quitting.

## Staying light

- Nothing is redrawn unless it changed. When nothing is moving, the program is asleep.
- Glass is refracted from the wallpaper. The screen is captured only while a window is actually underneath the dock, and only that strip of it.
- Live thumbnails are drawn by the Windows compositor, not by this program.
- It steps aside completely when something is full screen.
- Without a graphics card, as in most virtual machines, panels appear at once instead of animating.

Measured on the server editions of Windows 11 24H2 and Windows 10 21H2, with software graphics, by the tests in this repository: 0 to 16 ms of processor time over 10 idle seconds, 22 to 29 MB of private memory after starting, and 40 to 50 MB after opening every panel. A real graphics driver adds memory of its own. The program is a single file under 2 MB.

## Limits

- Only the desktop and window frames change. Buttons, scroll bars and dialogs inside other apps keep their own look, and window corners stay the size Windows makes them.
- Apps that draw their own window buttons without telling Windows keep theirs. So do apps running as administrator, unless Wapples is too.
- `Alt+Space` normally opens a window's system menu. Wapples uses it for Search; you can pick another shortcut in Settings.
- The dock appears on the main display only. Every display gets a menu bar.
- Badges come from apps that put one on their Windows taskbar button. Store apps that badge through Windows' notification service do not show theirs.
- Choosing a built-in wallpaper switches off Windows Spotlight, if that was picking yours. Quitting brings back its last picture; Spotlight itself has to be turned on again in Windows Settings.
- While a window is under the dock, the dock is left out of screenshots and recordings, because the glass would otherwise capture itself. Turn off **Refract moving windows** in Settings to avoid that.
- The interface is English only and has no screen-reader support yet.

## Privacy

No accounts, no telemetry, no network requests. Web search opens your browser only when you pick that result. Settings live in `%APPDATA%\Wapples`; the log and rendered wallpapers in `%LOCALAPPDATA%\Wapples`.

## Build

With [Rust](https://rustup.rs) on Windows:

```
cargo build --release
```

From Linux, install `mingw-w64` and add `--target x86_64-pc-windows-gnu`.

`cargo test --lib` runs the platform-independent tests anywhere. The scripts in `tests/windows` drive the real program on a Windows desktop: `desktop.ps1` tours Wapples itself, and `features.ps1` checks that Windows' own features keep working beside it. They are meant for a throwaway machine, because they change display, language and theme settings and restart Explorer. GitHub Actions runs both on every push; the *more machines* workflow adds several displays and the older Windows shell.

## Credits

The interface typeface is [Inter](https://github.com/rsms/inter) by The Inter Project Authors, under the SIL Open Font License 1.1 ([license](assets/fonts/OFL.txt)).

Wapples is an independent project, not made by or connected with Apple or Microsoft.
