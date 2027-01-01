# Plan

Eyesight opens an image or a video at once, lets you zoom into either one the same way, and gets out of the way. Editing comes later and stays small.

Do one step at a time. Each step ends with something that works.

## How it is built

| Part | Choice | Why |
|---|---|---|
| Window and controls | `eframe` (egui, OpenGL) | Native, with no web view to start. Drawing and cropping tools fit it well later. |
| Video and sound | libmpv, through `libmpv2` | Plays nearly everything VLC does, with subtitles, audio tracks and hardware decoding. |
| Images | `image` | Gives us the pixels, which editing needs. |
| Other image types (HEIC, AVIF) and GIFs | libmpv | Already there, so no extra decoder. Step 0 checks that it really works. |
| Sending to Swipe | `ureq` | Small, and streams large files from disk. |

A web view (Tauri) was the other option. I expect it to open more slowly, and its own player lacks many formats, so mpv would have to be placed behind it anyway.

Videos zoom with mpv's own `video-zoom` and `video-pan`, so they stay sharp. Images zoom in our own view. Both use the same mouse and keys.

## Steps

### 0. Prove the risky part

A bare window that plays a video through mpv with one egui button on top. Try it with:

- an HDR HEVC video from a phone, a 600 fps gameplay clip, an MKV with subtitles, a GIF, a HEIC and an AVIF
- resizing, full screen, and moving between monitors with different scaling

Write down the time from launch to first picture. The goal is under half a second for a normal photo.

Drawing through OpenGL probably means HDR is converted to normal brightness and not sent to an HDR screen as it is. Check whether that looks good enough.

**If this fails:** let mpv draw in a child window of its own, with the controls in a separate window above it.

**Result, 27 December 2026: it works, so the child window is not needed.** Tested with generated clips on an RTX 3080. `tools/probe.ps1` runs the measurements again.

| Test | Result |
|---|---|
| 4K HDR HEVC, 60 fps | 59.8 fps drawn, decoded by the graphics card |
| 600 fps, 1080p | Plays at normal speed, 359 fps drawn. The rest is skipped. |
| MKV with AC3 sound and subtitles | Plays, subtitles show |
| GIF, AVIF, HEIC in tiles, 20,000 x 12,000 JPG | All open |
| 60 resizes in 2 seconds, full screen, pause | Fine, longest pause between frames 66 ms |
| Launch to first picture, 12 MP photo | 0.48 to 0.63 s, but about 2 s for the first launch of a new build |

- The start is just over the goal. About 0.25 s is the window, 0.1 s mpv, and 0.25 s loading and drawing. In step 1, photos should appear before mpv starts.
- The button covers the subtitles. Move them up while the controls show.
- Not tested: how real HDR footage looks, monitors with different scaling, other graphics cards, and `video-zoom`.

### 1. The viewer

- Open by double-click, drag and drop, or a file dialog
- Previous and next file in the folder, in the order Explorer uses for names
- Zoom toward the pointer, drag to pan, fit to window, actual size, turn, full screen
- Video: play, pause, seek, volume, mute, speed, single frames, loop, audio and subtitle tracks
- Delete to the Recycle Bin
- A clear message for a broken or unsupported file, with next and previous still working

Known traps: photos that are stored sideways (EXIF), images larger than the graphics card's texture limit, and a slow image finishing after you have already moved on.

**Result, 27 December 2026: everything above is built.** Checked by pressing its buttons and keys from a script, with generated files.

- A 12 MP photo appears 0.22 to 0.39 s after launch. The first launch after a build takes longer.
- mpv only starts for files that need it. A photo the `image` crate can't read is tried with mpv too, so a wrong extension is no problem.
- Zooming a photo and a video of the same picture gives the same result to within a pixel.
- On a 60 Hz monitor, the 600 fps clip shows about 40 different frames a second, not 60. Step 0 did the same there. Redrawing on every refresh did not help.
- Photos ignored their built-in color profile, so photos in Display P3 (many phones) looked slightly dull. Fixed in step 2.
- Animated WebP and PNG show only their first picture.
- Not tested: dropping a file on the window, the mouse wheel by hand, sound by ear, and real HDR footage.

### 2. Everyday use

- An installer, and Eyesight in the "Open with" list. Windows only lets the user choose the default app, so the installer can't do it.
- Opening a second file reuses the open window
- Remembers window size and volume

After this step it can replace VLC and Photos day to day.

**Result, 27 December 2026: everything above is built.** Checked from a script, with generated files.

- Scrolling in a video changes the volume by 5% a notch, and Ctrl+scroll zooms. In a photo or GIF, scrolling still zooms.
- A second start passes its file to the open window, also when that is minimized. Four starts at once end up as one window.
- Photos are converted from their own color profile to sRGB. On a wide-color monitor that gives up some color. A 12 MP photo with a profile still appears within 0.3 s.
- The installer is 35 MB and needs no administrator rights. Installing, "Open with", starting and uninstalling were tried on one computer. Uninstalling also removes the settings.
- It is not signed, so Windows may warn about an unknown publisher if it was downloaded.
- Not tested: a computer without the build tools, a real Display P3 photo from a phone, and updating while Eyesight is open.

### 3. Send to Swipe

See below.

**Result, 27 December 2026: built.** Tested from a script against empty copies of Swipe, never the real library.

- New files, new folders, tags, exact duplicates, changed files, copies, cancelling, an unreachable Swipe and items trashed since all work as planned.
- When saving the tags failed, trying again sent only the tags.
- The address is in the More menu of the bar, because there is no settings page.
- While a file is sent, the viewer keeps working. Closing Eyesight stops the upload, without a warning.
- A Swipe without the new call still takes new files and copies. For Replace, Eyesight says that Swipe has to be updated.
- Only `http://` addresses work.
- Not tested: the real server, and a slow or dropping Wi-Fi connection.

### 3.5. The look

Redo every screen after one [design spec](design/spec.md), with Apple's guidelines as the base and one spacing scale.

**Result, 27 December 2026: built.**

- The controls are a solid bar that floats at the bottom. It no longer takes on the colors of the photo.
- The Swipe panel stands beside the picture in windows from 1000 px wide, where it used to cover it.
- In a narrow window, less used buttons move into a More menu. Before, a video with several tracks had more buttons than fit.
- Orange marks the playhead, choices and keyboard focus, no longer errors.
- With Delete focused, S and then Enter could delete the file behind the Swipe panel. Fixed, together with menus that closed the whole panel on Escape.
- Everything can be reached by keyboard, and focus returns after a menu or panel closes.
- Checked in screenshots from 640x360 to 1280x720, and by sending a file with only the keyboard.
- Not tested: a real drag onto the start screen, Windows with animations off, Windows 10 fonts, a screen reader, and other screen scaling.

### 3.6. The window

Replace the Windows title bar with a hidden one, and open the window in the shape of the picture.

**Result, 27 December 2026: built.** How it behaves is in the [design spec](design/spec.md).

- Dragging the title bar moves the window, double-clicking it maximizes, and every edge resizes.
- Photos in portrait make a narrow window, so the bar got a smaller layout.
- Eyesight only remembers the window size of the start screen, because pictures decide their own.
- Hovering over Maximize no longer shows the snap layouts of Windows 11.
- Tested with simulated mouse messages, not a real mouse. Not tested: snapping, and screens with different scaling.

### 4. Editing photos

The bar turns into editing tools (E). Nothing touches the file until it is saved. Each part ends with something to try:

1. **Crop, turn, undo and saving.** Crop freely or in a fixed shape. Ctrl+Z and Ctrl+Y undo and redo. Ctrl+S saves a copy next to the original. Overwriting the original is a separate choice, and writes a temporary file first so a crash can't ruin the photo. Leaving unsaved edits asks first, and so does closing during an upload to Swipe.
2. **Blur.** A box over a face or some text, as Blur or Pixelate, with a slider for the amount.
3. **Draw and text.** Built together with blur. A pen and text in a few colors and sizes. Clicking a drawing, a text or a blur box selects it, and Delete removes it. That is why there is no eraser.

- The copy keeps the date, camera and location of the photo.
- HEIC and AVIF can be shown but not written, so those are saved as JPG or PNG. GIFs can't be edited.
- Removing an object and filling the gap is a different, much larger feature. It is not in this plan.

**Result of part 1, 29 December 2026: built.**

- A 6000 x 4000 photo is saved in 0.7 seconds.
- HEIC and AVIF photos keep the wide colors of phones. mpv leaves the color profile out, so Eyesight takes it from the file. HDR photos can't be edited.
- When the original is locked by another program, overwriting fails with a message and the original stays as it was.
- Tested with simulated mouse messages, not a real mouse, and with AVIF files made for the test. Not tested: a HEIC from a real phone.

**Result of parts 2 and 3, 29 December 2026: built.**

- The screen and the saved file use the same pixels, so a copy looks like it did while editing.
- Blur first averages an area to a few large pixels, so what was there is gone from the copy and can't be sharpened back. At a low amount, those pixels are small and text can stay readable.
- The colors of drawings are right in photos with the wide colors of phones too.
- Photos with 16 bits per color are saved with 8 when something is added to them. Text taller than 600 pixels is a little soft.
- Tested with simulated mouse messages, not a real mouse or a pen tablet.

**Added 30 December 2026: a menu for right-clicks**, with Copy image, Save as, Send to Swipe, Edit, Turn, Show in folder and Delete. HDR photos can't be copied or saved as another type.

Editing videos was step 5. It was dropped on 29 December 2026: Eyesight stays a viewer, and it would need a video encoder.

## Send to Swipe

Swipe is a self-hosted library with folders, tags and names, and no login. Eyesight talks to its existing HTTP API. The button only shows once a Swipe address is filled in under settings.

### What the user sees

1. Press "Send to Swipe". Eyesight fetches the library and checks for the file.
2. **Not there yet:** a panel with name, folder (with "New folder") and tags. The name starts as the file name, and the folder as the last one used. Then Save.
3. **Already there:** the panel shows the saved item, with its name and folder, and asks: "Replace" or "Save a copy".
4. A progress bar for large files, with Cancel.

### What counts as already there

| Case | How it is found | What Replace does |
|---|---|---|
| The very same file | Same size in the library, then the bytes are compared | Keeps the file, updates name, folder and tags |
| A file sent earlier and edited since | Eyesight remembers which Swipe item each file became | Puts the new file in the old item's place |

A matching name alone does not count. Names like "image" or "screenshot" would match unrelated items. A resized or re-compressed copy is not recognised either.

### Calls

| Need | Call | In Swipe today? |
|---|---|---|
| Folders, tags, sizes | `GET /api/library` | Yes |
| Compare bytes, only for items of the same size | `GET /uploads/{filename}` | Yes |
| Save | `POST /api/upload?name=&folder_id=&skip_duplicate=true` | Yes |
| Save a copy | The same, without `skip_duplicate` | Yes |
| Name, folder, tags | `PATCH /api/items` | Yes |
| New folder | `POST /api/folders` | Yes |
| Replace the file of an item | `PUT /api/items/{id}/file?name=` | Yes, since 1 January 2027 |

Eyesight remembers a sent file by the random name Swipe gave it, so another Swipe can't be mixed up with this one.

The new call streams the upload the way `/api/upload` does. It stores the file under a new name, so browsers don't show the old one from their cache, and clears the thumbnail and dimensions. The item keeps its id, tags, notes and folder. The old file becomes an item in Swipe's trash, so a wrong Replace can be undone.

### Things to get right

- Swipe takes JPG, PNG, GIF, WebP, AVIF, MP4, M4V, WebM and MOV. For anything else, such as MKV or HEIC, say so before the panel opens.
- If the upload works but setting the tags fails, retry only the tags. Uploading again would make a duplicate.
- If the item was deleted or trashed in Swipe since, treat the file as new.
- If Swipe can't be reached, say so and keep what was typed.
- Swipe makes missing thumbnails when its page is open in a browser, so a new item may have none until then.

## Look

See the [design spec](design/spec.md). New screens, such as the editing tools, follow it too.

## Before it goes public

- Done on 1 January 2027: the license is MIT. Nothing that ships forces another one: Eyesight uses an LGPL build of mpv, and the Rust packages are MIT, Apache 2.0, LGPL and the like. `tools/make-notices.ps1` collects their licenses for the installer.
- Search the name "Eyesight" and the logo for trademarks. Subaru uses "EyeSight" for its driver-assist cameras.
- Done on 1 January 2027: searched the whole git history for private details, and found none.
