<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="design/kit/horizontal-on-dark.svg">
    <img src="design/kit/horizontal-color.svg" alt="Eyesight" width="320">
  </picture>
</h1>

A fast viewer for images and videos on Windows, written in Rust. One app in place of VLC and Microsoft Photos.

So far it is a bare window that plays one file. [PLAN.md](PLAN.md) has the design and the order of work.

## Build

Needs Rust and the Visual Studio C++ build tools.

```powershell
powershell -ExecutionPolicy Bypass -File tools\get-mpv.ps1
cargo run --release -- "C:\path\to\video.mp4"
```

Space pauses, F is full screen.
