<div align="center">

<p><img src="https://raw.githubusercontent.com/domknez/dust/main/assets/dust-icon-pack/png/dust-256.png" width="96" alt="dust icon"></p>

![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Linux%20%7C%20Windows-c6f36b?style=flat-square&labelColor=1a1c1e) [![License: MIT](https://img.shields.io/badge/license-MIT-c6f36b?style=flat-square&labelColor=1a1c1e)](https://github.com/domknez/dust/blob/main/LICENSE) [![Ko-fi](https://img.shields.io/badge/support-Ko--fi-c6f36b?style=flat-square&labelColor=1a1c1e)](https://ko-fi.com/domknez)

[README](https://github.com/domknez/dust#readme) · [Guide](https://github.com/domknez/dust/blob/main/docs/guide.md) · [Changelog](https://github.com/domknez/dust/blob/main/CHANGELOG.md)

</div>

## Download

| Platform | File |
|---|---|
| **macOS** 11+ (Apple Silicon and Intel) | `dust-…-macos.dmg` |
| **Windows** 10/11 (x64) | `dust-…-windows-x64-setup.exe` |
| **Linux** x86_64 | `dust-…-linux-x86_64.tar.gz` |
| **Linux** ARM64 | `dust-…-linux-aarch64.tar.gz` |

`dust-…-windows-x64.zip` runs on Windows without installing. The other files are for dust's updater and Homebrew.

You need Deezer Premium, a Navidrome / Subsonic server, music files on your computer, or any mix of them. If you already have dust, it installs new versions itself.

## Install

<details>
<summary><b>macOS</b>: allow the first launch</summary>

Open the DMG and drag dust to Applications. dust isn't notarized by Apple yet, so the first launch is blocked: open it once, then go to **System Settings → Privacy & Security** and click **Open Anyway**.

</details>

<details>
<summary><b>Windows</b>: if SmartScreen shows a warning</summary>

Run the installer. If SmartScreen says "Windows protected your PC", click **More info → Run anyway**.

</details>

<details>
<summary><b>Linux</b>: libraries and menu entry</summary>

Unpack and run `./dust`. It needs WebKitGTK 4.1, ALSA and D-Bus. On Debian/Ubuntu:

```sh
sudo apt install libwebkit2gtk-4.1-0 libasound2t64 libdbus-1-3
```

For a menu entry, copy `dust` to `~/.local/bin`, `dust.desktop` to `~/.local/share/applications` and `dust.png` to `~/.local/share/icons`.

</details>

<details>
<summary><b>Package managers</b>: Homebrew, winget, AUR, Nix</summary>

The commands are in the [README](https://github.com/domknez/dust#install).

</details>
