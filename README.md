# Larp Launcher

A Windows launcher for [LarpCity](https://github.com/larpcity/larp) builds, written in Rust with egui.

- Keeps several emulator builds side by side: the official releases, our fork's builds ([SamHDQ/larp](https://github.com/SamHDQ/larp)) and any `larp.exe` you add by hand; install, rename, switch and delete them.
- Installs new official and fork releases on its own, checking their SHA-256 sums.
- Game settings, save backups and restore, mods and folder shortcuts.
- A diagnosis page that turns `play.log` into charts and findings after each session.
- General settings: self-update from this repository's releases, and storage (cache sizes, clearing caches, a clean start, custom build and cache folders).

## Install

Download `LarpLauncher-Setup.exe` from the [latest release](https://github.com/SamHDQ/larp-launcher/releases/latest). It installs per user (no administrator rights). It either sets up a new Larp folder (latest official package plus our build) or adds the launcher to an existing one. The installer adds an entry under Settings → Apps for uninstalling.

## Build

```powershell
cargo build --release -p larp-launcher
powershell -ExecutionPolicy Bypass -File crear-instalador.ps1            # dist\LarpLauncher-Setup.exe
powershell -ExecutionPolicy Bypass -File crear-instalador.ps1 -Publicar  # also a GitHub release vX.Y.Z
```

The interface is in Spanish.
