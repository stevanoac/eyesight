# Design spec

How Eyesight looks and behaves. The values live in `src/look.rs`. If the two disagree, fix one of them.

## Direction

- **What it is:** opens any photo or video at once, for someone going through their own files.
- **Character:** dark, exact, a little warm.
- **World:** a projection room. The picture is the only light. Everything else is dim until it is needed.
- **Bright moment:** the start screen, where the sun of the logo comes up behind its mountain.
- **Signature:** the sun. It is the playhead of a video, the dot beside the chosen item in a menu, and the ring around the control that Tab went to. It never means an error.

## Where the rules come from

Apple's Human Interface Guidelines are the base. Where sources disagree, Apple decides, then Windows habits, because this is a Windows app.

| Rule | Source |
|---|---|
| Dark only, because the picture is the content | Apple, dark mode |
| 4.5:1 for text, 3:1 for controls and edges, never color alone | Apple, accessibility and Fluent |
| 44 px between the middles of buttons | Apple, buttons |
| One main button in a view. Enter presses it. Never a destructive one | Apple, buttons |
| Sizes on a 4 px grid | Fluent |
| 14 px text on 20 px lines, sentence case | Windows type ramp, Atlassian |
| Higher surfaces are lighter. A hairline instead of a shadow | Carbon, Atlassian |
| Hover 8%, pressed 10%, disabled 38% | Material 3 |
| Panel beside the content when wide, over it when narrow | Material 3 panes |
| Labels above fields, help under them, errors above the buttons | Carbon forms |
| More space between groups than inside them | Ant Design, proximity |
| A light main button with dark text, one rare accent | Refero, Raycast |
| With reduced motion, nothing moves | Apple, Motion |

Left out on purpose: 12 and 24 column grids (there is one picture, not a page), magnifying docks, springs, glass, glows and tinted greys. A tint next to a photo changes how its colors look.

## Space

One scale: **4, 8, 12, 16, 24, 32, 48.** Nothing in between.

| Use | Value |
|---|---|
| Between buttons in a group, a label and its field | 4 |
| Inside the bar and fields, between buttons in a panel | 8 |
| Between groups in the bar | 12 |
| Between fields, from the edge of the window to the bar and notices | 16 |
| Inside a panel, between its sections | 24 |
| Margin of the start screen | 48, or 32 when narrow |

## Sizes

| Thing | Size |
|---|---|
| Button, field | 40 high |
| Icon | 16, or 10 in the title bar, where the glyphs fill their whole square |
| Title bar | 40 high, over the picture |
| Edge to resize by | 8, inside the window |
| Menu item | 32 high, in a menu 240 wide. Long names are cut off with … |
| Bar | at most 880 wide |
| Panel | 360 wide |
| Slider | 4 high, with a 16 px round handle |

## Type

Segoe UI Variable, or Segoe UI where that is missing. Icons are Segoe Fluent Icons, or Segoe MDL2 Assets on Windows 10.

| Use | Size | Weight |
|---|---|---|
| Titles | 20 | 600 |
| Everything else | 14 | 400 |

Two sizes are enough. The rest of the hierarchy comes from the text color.

## Color

| Name | Value | Use |
|---|---|---|
| Black | `#000000` | Behind the picture |
| Surface | `#1A1A1A` | Bar, panel, notices |
| Raised | `#262626` | Menus, tooltips |
| Text | `#F2F2F2` | 15.5:1 on Surface |
| Quiet text | `#ABABAB` | Labels, times, keys. 7.6:1 on Surface |
| Edge | `#7A7A7A` | Around a field. 4.0:1 on Surface |
| Hairline | white at 12% | Around surfaces, between menu groups |
| Light sun | `#FF7A50` | Playhead, progress, chosen, focus |
| Error | `#FF6B6B` | Only the icon beside an error. The words are in Text |
| Spruce | `#0F4A3C` | Start screen, text on the main button |

The bar is solid. A see-through one takes on the colors of the photo.

## Corners

Buttons, fields and menu items 8, notices 8, menus 12, bar 16. An outer corner is the inner one plus the space between them. A panel at the edge of the window has none.

## Motion

| What | Time |
|---|---|
| Bar, title bar, notices | 150 ms fade. The bars also move 8 px |
| Panel | 200 ms fade and 16 px slide. It closes at once |
| Sun on the start screen | 400 ms |

All slow down toward the end. When Windows has animation effects turned off, everything is instant.

## Window sizes

| Room for the picture | What changes |
|---|---|
| 912 and wider | Every control is in the bar |
| Narrower | For a video, turn, loop, speed, tracks and delete move into the More menu |
| Less than 540 | For a video or GIF, the zoom moves there too, and the volume slider hides. Scrolling still changes the volume |
| Less than 640 | While editing, Save a copy is an icon, the colors become a menu, Redo and Cancel move into the More menu, and the size and labels hide |
| Less than 484 | For a photo, turn, edit and delete move into the More menu |
| Less than 368 | The bar hides. Only while sending from a small window |

From 1000 px wide, the panel stands beside the picture, which moves over to stay whole. Below that, it covers the right side.

The window is at least 384 x 360.

## The window

- There is no Windows title bar. Ours appears when the pointer is within 64 px of the top, and not in full screen.
- A window opens in the shape of its picture, at actual size or shrunk to 90% of the screen, so there are no black bars. The middle of the window stays where it was.
- A new window waits up to 0.7 seconds for its picture before it appears, so it doesn't jump into shape.
- The next file and turning change the shape again. After resizing by hand, the window stays as it is until a file is opened from elsewhere.
- A picture smaller than the smallest window, or much longer than it is wide, still gets black around it.

## Editing

- The bar turns into the editing tools and stays. The picture shrinks to leave 24 px at the sides, 56 above and 132 below, so every handle can be reached.
- What will be cut off is 63% black. The frame is Text with a dark line on both sides, so it shows on any photo. Thirds only show while dragging.
- A side or corner can be grabbed within 16 px. The frame is never smaller than 48 px on screen.
- The bar has two rows. The lower one never changes: undo, the tools, and saving. The upper one belongs to the tool in use.
- Added things are chosen with a click in any tool, and get a thin frame with a dark line on both sides. Escape lets go, and only then leaves editing.
- A slider changes what is chosen, and what is added next. Letting go of it is one step for undo.
- Colors: Red `#FF3B30`, Yellow `#FFCC00`, Green `#34C759`, Blue `#0A84FF`, White, Black. These are for the photo, never for the controls. Text is semibold with a thin black edge, or a white one around black.
- Sizes and amounts follow the longest side of the photo, so 50% looks the same on every photo.
- Save a copy is the main button. Overwrite is in the More menu and asks first.
- Leaving with unsaved edits asks first. So does closing the window during an upload.

## Behavior

- Everything works by keyboard. Tab follows the order on screen, and the tip with the shortcut also shows on focus. Tab skips the title bar, because Windows has shortcuts for it, such as Alt+F4.
- An open panel has the mouse and the keyboard, so the bar hides. While a file is sent, the bar works again.
- Enter in a field presses the main button, but never Replace, which has to be pressed itself.
- When a panel or menu closes, focus goes back to where it was.
- Something that just changed, like the volume, is confirmed for 1.5 seconds. A message is shown for 5.
- A right-click on the picture opens a menu there with what can be done to the file. Not while editing, because the right button moves the photo then.
- Delete is the last item of a menu, on its own.
- Menus say what happens, with the shortcut on the right. "…" means there is another step.
- An error says what went wrong and what to do, and what was typed stays.
