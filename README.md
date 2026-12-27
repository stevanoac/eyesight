<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="design/kit/horizontal-on-dark.svg">
    <img src="design/kit/horizontal-color.svg" alt="Eyesight" width="320">
  </picture>
</h1>

A fast viewer for images and videos on Windows, written in Rust. One app in place of VLC and Microsoft Photos.

It opens photos and videos and steps through a folder. There is no editing yet. [PLAN.md](PLAN.md) has the design and the order of work.

## Build

Needs Rust and the Visual Studio C++ build tools.

```powershell
powershell -ExecutionPolicy Bypass -File tools\get-mpv.ps1
cargo run --release -- "C:\path\to\video.mp4"
```

With [Inno Setup 6](https://jrsoftware.org/isdl.php), this makes `target\installer\Eyesight setup.exe`:

```powershell
powershell -ExecutionPolicy Bypass -File tools\make-installer.ps1
```

It installs for the current user and adds Eyesight to "Open with". To make it the default, pick it in Windows Settings under Apps, Default apps.

Eyesight keeps its window size and volume in `%APPDATA%\Eyesight`.

## Keys

| Key | Does |
|---|---|
| Left, Right | Previous or next file. In a video, 5 seconds back or ahead |
| Page Up, Page Down | Previous or next file, also in a video |
| Mouse wheel | Zoom. In a video, volume |
| Ctrl + mouse wheel, + and - | Zoom, also in a video. Drag to move around |
| 0, 1 | Fit to window, actual size |
| R | Turn |
| F or double-click, Esc | Full screen, and back |
| Space | Play or pause |
| Up, Down, M | Volume, mute |
| [ and ] | Slower, faster |
| , and . | One frame back or ahead |
| L | Loop |
| Delete | Move the file to the Recycle Bin |
| Ctrl+O | Open a file |

Tab reaches every button.
