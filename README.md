<p align="center">
  <img src="docs/logo.png" width="112" alt="Quiver logo">
</p>

<h1 align="center">Quiver</h1>

<p align="center">
  A lightweight, beautiful dock for Windows — written in Rust.<br>
  Smooth animations, multiple docks, <b>~5 MB RAM</b> and <b>0 % CPU</b> when idle.
</p>

<p align="center">
  <a href="https://github.com/KevinGandler/quiver/releases/latest"><b>⬇ Download</b></a>
</p>

<!-- Screenshot: docs/screenshot.png -->

---

## Features

- **Multiple docks** — one on every screen edge (bottom, top, left, right), each with its own look
- **Multi-monitor** — put docks on any screen, with per-monitor scaling
- **Smooth animations** — spring physics, Mac-style magnification wave, bounce on launch
- **Drag & drop** — drop apps from Explorer or the Start menu, reorder, move between docks, drag icons out onto the desktop
- **Running indicators** — a dot under open apps, including Store apps and Steam games
- **Folder stacks** — click a folder to see its contents as a grid
- **Autohide** — the dock slides into the screen edge and comes back when you touch it
- **Fullscreen aware** — hides while a game or video runs in fullscreen
- **Right-click menu** — run as admin, open file location, rename, custom icon, separators
- **Looks** — ready-made themes (Dark, Glass, Midnight, Neon, Light) or your own colors
- **Extras** — Ctrl + Alt + D toggles all docks, autostart, backup & restore, update check

## Light on resources

Quiver draws everything itself (no browser engine, no .NET). When nothing moves, it sleeps:
no timers, no polling, **0 % CPU**. Typical memory use is around **5 MB**.
The settings window runs as a separate process and is completely gone when you close it.

## Installation

1. Download **`QuiverSetup.exe`** from the [latest release](https://github.com/KevinGandler/quiver/releases/latest)
2. Run it — choose "just for me" (no admin rights needed) or "for all users", and where to install
3. Drag your favorite apps onto the dock
4. Right-click the tray icon → **Settings** to add more docks and change the look

Quiver updates itself: when a new version is out, a badge appears top right in the settings — one click installs it.
Uninstall it like any other program via **Windows Settings → Apps**.

Prefer no installer? `quiver.exe` from the release also runs on its own.

Settings are stored in `%APPDATA%\Quiver\config.toml`.

**Requirements:** Windows 10 or 11 (64-bit)

## Build from source

You need [Rust](https://rustup.rs) and the Visual Studio C++ Build Tools.

```
git clone https://github.com/KevinGandler/quiver.git
cd quiver
cargo build --release
```

The program ends up in `target\release\quiver.exe`.

To build the installer as well, install [Inno Setup 6](https://jrsoftware.org/isinfo.php) and run `.\setup-bauen.ps1` —
the result is `target\installer\QuiverSetup.exe`.

## Support

Quiver is free and always will be. If you like it, you can buy me a coffee ☕
<!-- Donation link: e.g. https://ko-fi.com/... -->

Found a bug or have an idea? [Open an issue](https://github.com/KevinGandler/quiver/issues).

## License

[MIT](LICENSE) © Kevin Gandler
