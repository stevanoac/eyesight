<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="design/kit/horizontal-on-dark.svg">
    <img src="design/kit/horizontal-color.svg" alt="Eyesight" width="320">
  </picture>
</h1>

A fast viewer for images and videos on Windows, written in Rust. One app in place of VLC and Microsoft Photos.

It opens photos and videos, steps through a folder, and crops and turns photos. [PLAN.md](PLAN.md) has the design and the order of work.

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

Eyesight keeps its settings, and a list of the files sent to Swipe, in `%APPDATA%\Eyesight`.

## Send to Swipe

Swipe is a self-hosted library for images and videos. Open any file, choose Swipe address in the More menu (…) and fill in the address of your Swipe, such as `http://server:8000`. A Send to Swipe button then appears.

If Swipe already has the file, or an earlier version you sent from here, you choose between replacing it and saving a copy. Replacing needs a Swipe with `PUT /api/items/{id}/file`.

## Editing photos

Press E, or the pencil in the bar. Drag the frame to crop, pick a fixed shape such as 16:9, or turn the photo. Saving makes a copy next to the original, such as `photo (edited).jpg`. Overwriting the original is in the More menu (…).

- The copy keeps the date, camera and location. The small previews that cameras hide in a photo are removed, because they would still show what was cut off.
- HEIC, AVIF and other types that Eyesight can only read are saved as JPG, or PNG when see-through. HDR ones can't be edited.
- WebP is saved without loss, so the file can get larger.
- GIFs and other animated pictures can't be edited.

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
| S | Send to Swipe |
| E | Edit a photo |
| Delete | Move the file to the Recycle Bin |
| Ctrl+O | Open a file |

While editing:

| Key | Does |
|---|---|
| Arrows | Move the frame |
| Shift + arrows | Move its right or lower side |
| R | Turn |
| Ctrl+Z, Ctrl+Y | Undo, redo |
| Ctrl+S | Save a copy |
| E or Esc | Stop editing |

Tab reaches every button in the bar. The title bar appears when the mouse is near the top of the window.
