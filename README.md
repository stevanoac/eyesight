<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="design/kit/horizontal-on-dark.svg">
    <img src="design/kit/horizontal-color.svg" alt="Eyesight" width="320">
  </picture>
</h1>

A fast viewer for images and videos on Windows, written in Rust. One app in place of VLC and Microsoft Photos.

![A photo of a mountain lake in Eyesight, with the controls at the bottom](design/screenshots/photo.jpg)

- Opens photos, including HEIC, AVIF and WebP, and nearly every video
- Takes the shape of the picture, and hides its controls until you move the mouse
- Zooms photos and videos the same way, and steps through a folder with the arrow keys
- Crops, turns, blurs, draws and writes on photos
- Has no account, and only connects to the internet or your network to send a file to your own Swipe

| Edit | Right-click | Video |
|---|---|---|
| ![Drawing and writing on a photo](design/screenshots/edit.jpg) | ![The right-click menu](design/screenshots/menu.jpg) | ![A video with its controls](design/screenshots/video.jpg) |

## Install

Download `Eyesight.setup.exe` from [Releases](https://github.com/stevanoac/eyesight/releases) and run it. It needs 64-bit Windows 10 or 11, and no administrator rights.

The installer is not signed, so Windows may warn about an unknown publisher. Choose More info, then Run anyway.

To make Eyesight the default, pick it in Windows Settings under Apps, Default apps.

If NVIDIA's overlay greets Eyesight like a game, that is because Eyesight draws with OpenGL. Turn the message off in the overlay's settings (Alt+Z), under Notifications.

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

It installs for the current user and adds Eyesight to "Open with".

Eyesight keeps its settings, and a list of the files sent to Swipe, in `%APPDATA%\Eyesight`.

## Send to Swipe

Swipe is a self-hosted library for images and videos. Open any file, choose Swipe address in the More menu (…) and fill in the address of your Swipe, such as `http://server:8000`. A Send to Swipe button then appears.

If Swipe already has the file, or an earlier version you sent from here, you choose between replacing it and saving a copy. Replacing needs a Swipe with `PUT /api/items/{id}/file`.

## Right-click

Right-click the picture to copy it, save it as another file, send it to Swipe, edit or turn it, show it in its folder, or delete it.

- **Copy image** copies what is on screen, turned the way you see it. In a video or GIF, it copies the frame.
- **Save as** can turn a photo into a JPG or PNG, also a HEIC or WebP. Without another type or a turn, the copy is exactly the same file. Videos and GIFs keep their type.

## Editing photos

Press E, or the pencil in the bar, and pick a tool:

- **Crop (C):** drag the frame, pick a fixed shape such as 16:9, or turn the photo.
- **Blur (B):** drag a box over what should be hidden. Choose Blur or Pixelate, and how strong. To hide a name or a number, use a high amount, because short text can sometimes be guessed from a faint blur.
- **Pen (P):** draw in six colors and any size.
- **Text (T):** click and type. Drag to move it, double-click to change it.

Click anything you added to choose it. Then you can move it, change its color, size or amount, or press Delete. Scroll to zoom, and drag with the right mouse button to move the photo.

Saving makes a copy next to the original, such as `photo (edited).jpg`. Overwriting the original is in the More menu (…).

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
| Ctrl+C | Copy the image |
| Ctrl+S | Save as |
| Ctrl+W | Close Eyesight. Asks first when a photo has unsaved edits |

While editing:

| Key | Does |
|---|---|
| C, B, P, T | Crop, blur, pen, text |
| Arrows | Move the crop frame, or what you chose |
| Shift + arrows | Move the right or lower side of the crop frame |
| Delete | Remove what you chose |
| R | Turn |
| Ctrl+Z, Ctrl+Y | Undo, redo |
| Ctrl+S | Save a copy |
| Esc | Let go of what you chose, then stop editing |
| E | Stop editing |

Tab reaches every button in the bar. The title bar appears when the mouse is near the top of the window.

## How it is made

[PLAN.md](PLAN.md) has the design, the measurements and what was not tested. [design/spec.md](design/spec.md) has the look.

Eyesight plays videos with [mpv](https://mpv.io) and draws with [egui](https://github.com/emilk/egui). The installer comes with the licenses of everything inside it.

## License

[MIT](LICENSE). mpv and the other parts keep their own licenses.
