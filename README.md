<p align="center">
  <img src="docs/logo.png" width="112" alt="Quiver logo">
</p>

<h1 align="center">Quiver</h1>

<p align="center">
  A lightweight, beautiful dock for Windows — written in Rust.<br>
  Smooth animations, multiple docks, <b>~5 MB RAM</b> and <b>0 % CPU</b> when idle.
</p>

<p align="center">
  <a href="https://github.com/KevinGandler/quiver/releases/latest"><img src="https://img.shields.io/github/v/release/KevinGandler/quiver?label=version&color=7c5cff" alt="Latest version"></a>
  <a href="https://github.com/KevinGandler/quiver/releases"><img src="https://img.shields.io/github/downloads/KevinGandler/quiver/total?color=4c8dff" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078d4" alt="Windows 10 and 11">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/KevinGandler/quiver?color=44b37a" alt="License"></a>
  <a href="https://ko-fi.com/kevingandler"><img src="https://img.shields.io/badge/Ko--fi-support-ff5e5b?logo=ko-fi&logoColor=white" alt="Support on Ko-fi"></a>
</p>

<p align="center">
  <a href="https://github.com/KevinGandler/quiver/releases/latest/download/QuiverSetup.exe"><b>⬇&nbsp; Download Quiver</b></a>
</p>

<p align="center">
  <img src="docs/screenshots/docks.png" alt="Three Quiver docks on one desktop: left, top and right">
</p>

---

## Why Quiver?

- **Light.** No browser engine, no .NET. Quiver draws everything itself and sleeps when nothing moves — **0 % CPU** and about **5 MB RAM**.
- **Pretty.** Spring physics, a smooth magnification wave, a little bounce when an app starts.
- **Yours.** As many docks as you like, on any screen edge and any monitor, each with its own look.
- **Free.** No ads, no account, no telemetry. Open source under the MIT license.

## Features

**Docks**
- **Multiple docks** — top, bottom, left or right, on any monitor, with per-monitor scaling
- **Autohide** — the dock slides into the screen edge and comes back when you touch it
- **Fullscreen aware** — hides while a game or video runs in fullscreen
- **Recycle bin** — optional per dock: shows empty/full, drop files on it to delete them, right-click to empty it

**Apps**
- **Drag & drop** — drop apps from Explorer or the Start menu, reorder them, move them between docks, drag them back out onto the desktop
- **Running indicators** — see which apps are open, including Store apps and Steam games
- **Click to switch** — click a running app to bring it to the front, click again to minimize it
- **Folder stacks** — click a folder to see its contents as a grid
- **Right-click menu** — new window, run as admin, open file location, rename, custom icon, separators
- **Apps tab in the settings** — reorder, rename, change icons, add apps from the Start menu, with undo

**Look & feel**
- **Themes** — Dark, Glass, Midnight, Neon, Light — or pick your own colors and save them as your own look
- **Border** — from 0 to 6 px, or none at all
- **Animations** — 10 animations (hover, click, launch, add, remove …), each in 6 variants, with adjustable speed and strength
- **6 separator styles and 6 running-indicator styles**, all matching the colors of the dock

**Extras**
- Ctrl + Alt + D toggles all docks
- Autostart, backup & restore of your settings
- Built-in update check — one click installs the new version
- 11 languages — follows your Windows language automatically

<p align="center">
  <img src="docs/screenshots/settings-look.jpg" width="760" alt="Quiver settings: choosing the look of a dock">
</p>

<p align="center">
  <img src="docs/screenshots/settings-animations.jpg" width="620" alt="Separator and running-indicator styles">
</p>

## Installation

1. Download **[QuiverSetup.exe](https://github.com/KevinGandler/quiver/releases/latest/download/QuiverSetup.exe)** (latest version)
2. Run it — choose "just for me" (no admin rights needed) or "for all users", and where to install
3. Drag your favorite apps onto the dock
4. Right-click the tray icon → **Settings** to add more docks and change the look

Prefer no installer? `quiver.exe` from the release also runs on its own.
Uninstall it like any other program via **Windows Settings → Apps**.

**Requirements:** Windows 10 or 11 (64-bit)

Windows releases are signed through the SignPath Foundation (application pending): free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org). See the [Code signing policy](CODE_SIGNING.md).

## FAQ

**Windows shows "Windows protected your PC" when I start the installer. Is it safe?**
This warning appears for programs from new developers that aren't code-signed yet. Click **More info → Run anyway**.
Quiver is open source — you can read every line of code here or build it yourself (see below).

**Which languages does Quiver speak?**
English, Deutsch, Español, Français, Italiano, Português, Polski, Türkçe, Русский, 简体中文 and 日本語 (from version 0.20.1).
By default Quiver follows the language of Windows — you can change it under *Settings → General → Language*.
Spotted a clumsy translation? The texts live in [`src/sprachen/`](src/sprachen) — pull requests are welcome.

**Where are my settings stored?**
In `%APPDATA%\Quiver\config.toml`. Under *Settings → Allgemein → Sicherung* you can back them up and restore them.

**Does Quiver collect any data?**
No. The only thing it contacts is GitHub, to check for new versions — and you can turn that off.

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

Quiver is free and always will be. If you like it, you can buy me a coffee:

<a href="https://ko-fi.com/kevingandler"><img src="https://ko-fi.com/img/githubbutton_sm.svg" alt="Support me on Ko-fi"></a>

Found a bug or have an idea? [Open an issue](https://github.com/KevinGandler/quiver/issues/new/choose).

## License

[MIT](LICENSE) © Kevin Gandler · [Code signing policy](CODE_SIGNING.md)
