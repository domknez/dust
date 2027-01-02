<div align="center">

<img src="assets/dust-icon-pack/png/dust-256.png" width="128" alt="dust icon">

# dust

**A free and open source, ultra-lightweight desktop music player written in Rust, for
your streaming service and your own library (Deezer, Navidrome and the music folders on
your computer), with AirPlay 2 streaming built in.**

[![CI](https://img.shields.io/github/actions/workflow/status/domknez/dust/ci.yml?branch=main&label=CI&style=flat-square&labelColor=1a1c1e)](https://github.com/domknez/dust/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-c6f36b?style=flat-square&labelColor=1a1c1e)](LICENSE)
![Free and open source](https://img.shields.io/badge/free%20%26%20open%20source-yes-c6f36b?style=flat-square&labelColor=1a1c1e)
![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Linux%20%7C%20Windows-c6f36b?style=flat-square&labelColor=1a1c1e)
[![Ko-fi](https://img.shields.io/badge/support-Ko--fi-c6f36b?style=flat-square&labelColor=1a1c1e)](https://ko-fi.com/domknez)

[Features](#features) · [Install](#install) · [Build](#build) · [Guide][guide] · [Releases](https://github.com/domknez/dust/releases/latest)

<p>
<picture>
  <source media="(prefers-color-scheme: light)" srcset="assets/screenshots/home-light.png">
  <img src="assets/screenshots/home-dark.png" width="100%" alt="dust home page with a local music library: the sidebar with an icon for each page and the playlists, Flow with its moods, rows of albums, and the player bar with a waveform seek bar">
</picture>
</p>

</div>

dust is free software: free to use, study, modify and share under the [MIT license](LICENSE).
No ads, no telemetry, no account with us: bring a Deezer subscription, your own
Navidrome (or other Subsonic) server, the music folders on your computer, or all three,
and switch between them in one click.
Inspired by [SpotLight](https://github.com/dddevid/SpotLight).

A single native process, a binary measured in megabytes rather than hundreds of them,
and a window that stops redrawing the moment you stop touching it: no browser engine,
no idle CPU.

## Features

<table>
<tr>
<td width="50%" valign="top">

**[Music sources][sources]**<br>
Deezer, Navidrome / Subsonic and local files, each with its own queue

</td>
<td width="50%" valign="top">

**[Playback][playback]**<br>
Gapless and crossfade, an equalizer, synced lyrics, endless play, a sleep timer and an alarm

</td>
</tr>
<tr>
<td width="50%" valign="top">

**[Queue and playlists][queue]**<br>
A queue that survives a restart, playlists imported from Spotify exports, CSV or M3U, and any list exported

</td>
<td width="50%" valign="top">

**[Crate and history][crate]**<br>
Things to check out later and every track you heard, synced between computers through a folder if you like

</td>
</tr>
<tr>
<td width="50%" valign="top">

**[Radio][radio]**<br>
Stations from Radio Browser, no account needed

</td>
<td width="50%" valign="top">

**[Phone remote][remote]**<br>
Control dust from the phone's browser, with a party mode for guests

</td>
</tr>
<tr>
<td width="50%" valign="top">

**[Listening anywhere][anywhere]**<br>
AirPlay 2 and AirPlay 1, media keys, a mini player and a full-screen player

</td>
<td width="50%" valign="top">

**[Scrobbling][scrobbling]**<br>
Last.fm and ListenBrainz

</td>
</tr>
</table>

[The guide][guide] describes them all, with sign in, [settings][settings],
[AirPlay][airplay] and [shortcuts][shortcuts].

[guide]: docs/guide.md
[sources]: docs/guide.md#music-sources
[playback]: docs/guide.md#playback
[queue]: docs/guide.md#queue-and-playlists
[crate]: docs/guide.md#crate-and-history
[radio]: docs/guide.md#radio
[remote]: docs/guide.md#phone-remote
[anywhere]: docs/guide.md#listening-anywhere
[scrobbling]: docs/guide.md#lastfm-scrobbling-and-listening-history
[settings]: docs/guide.md#settings
[airplay]: docs/guide.md#airplay
[shortcuts]: docs/guide.md#shortcuts

## Install

Download the latest version for your platform from
[Releases](https://github.com/domknez/dust/releases/latest): a DMG for macOS 11+ (Apple
Silicon and Intel), an installer for Windows 10/11, and tarballs for Linux x86_64 and ARM64.
You need Deezer Premium, a Navidrome / Subsonic server, music files on your computer, or
any mix of them.

<details>
<summary><b>macOS</b>: allow the first launch</summary>

Drag dust to Applications. Releases aren't notarized by Apple yet, so the
first launch is blocked: open dust once, then click **Open Anyway** under System
Settings → Privacy & Security. After an update macOS may ask once more before dust can
read its saved login. Choose **Always Allow**.

</details>

<details>
<summary><b>Windows</b>: if SmartScreen shows a warning</summary>

Run `dust-…-windows-x64-setup.exe`. On a SmartScreen warning choose
**More info → Run anyway**. To run dust without installing it, take the zip instead.

</details>

<details>
<summary><b>Linux</b>: what it needs</summary>

Unpack and run `./dust` (needs WebKitGTK 4.1, ALSA and D-Bus, the archive
includes a `.desktop` entry and icon).

</details>

### With a package manager

The package is called `dust-player`, as `dust` is the disk usage tool's name.

| | Install | Run |
|---|---|---|
| **Homebrew** (macOS) | `brew trust domknez/tap` once, then<br>`brew install --cask domknez/tap/dust-player` | dust, in Applications |
| **winget** (Windows) | `winget install domknez.dust` | `dust-player` |
| **AUR** (Arch Linux) | `yay -S dust-player-bin` | `dust-player` |
| **Nix / NixOS** | a flake, see [docs/nix.md](docs/nix.md) | `dust` |

Homebrew asks for `brew trust` before using a tap outside its own. The same first launch
steps as above apply.

### Updates

Later versions install themselves from inside dust. On Windows and Linux that needs dust's
folder to be writable by you (e.g. `~/.local/bin`). Otherwise the update button opens the
download page. With the AUR and Nix, update through them.

## Build

Linux needs ALSA, D-Bus and WebKitGTK headers:

```sh
sudo apt install libasound2-dev libdbus-1-dev libwebkit2gtk-4.1-dev pkg-config
```

Then, on every system:

```sh
cargo build --release
./target/release/dust
```

Without the login window (no WebKitGTK):

```sh
cargo build --release --no-default-features --features self-update
```

On macOS, run `scripts/dev-cert.sh` once and build with `scripts/build.sh`: it signs
builds with a local "dust dev" identity so Keychain stops asking for access after every
rebuild. `scripts/bundle-macos.sh` builds the universal `dust.app` and DMG into `dist/`.

### Releases

- **Merging a pull request into `main` releases it.** The Auto release workflow bumps
  the minor version, moves the CHANGELOG's *Unreleased* notes under it (or uses the PR
  title), commits, and tags. The tag starts the Release workflow. PR labels:
  `release:patch`, `release:major`, or `no-release` to merge without releasing.
- **Direct pushes to `main` don't release.** To release by hand:
  `scripts/bump-version.py minor` (or `patch`, `major`, `0.5.0`), commit, then
  `git tag v<version> && git push origin main v<version>`.

The Release workflow builds every platform and publishes the GitHub Release. Adding the
Apple secrets listed in `.github/workflows/release.yml` makes it sign with a Developer ID
and notarize.

After publishing it sends the new version to winget (a pull request to
microsoft/winget-pkgs, with the `WINGET_TOKEN` secret) and the AUR (`packaging/aur/PKGBUILD`,
with `AUR_SSH_PRIVATE_KEY`). The Homebrew cask (`packaging/homebrew/`, served from
[domknez/homebrew-tap](https://github.com/domknez/homebrew-tap)) always installs the
latest release, so it never changes.

## Troubleshooting

`DUST_LOG=debug` (or `info`, `trace`) prints diagnostics to the terminal, e.g. AirPlay
packet stats, speaker remote-control requests, media keys and listen reports.

`DUST_DISPLAY_NAME="Listener"` shows that name instead of your Deezer account's, for
screenshots.

With a stored Deezer session (log in with the app first), these check the Deezer side
without opening the window:

```sh
dust --debug-home                          # home page sections
dust --debug-page channels/explore         # another page: Explore, channels/rock, ...
dust --debug-search "daft punk"            # search results
dust --debug-link <deezer url>             # what a pasted link opens
dust --debug-decode <playlist id> flac 60  # decrypt and decode 10 s from 1:00, silently
```

## Project structure

<details>
<summary>What's in <code>src/</code></summary>

```
src/
├── main.rs            entry point: run the app, or a command-line mode (cli.rs)
├── log.rs             DUST_LOG levels, log macros and the log file
├── model/             the types every source fills and the player and UI read: tracks (with what
│                      only their source needs in Track::origin), track and playlist ids (the
│                      source's own, as text), cards, pages, playlists, likes, lyrics, quality,
│                      cover art (Art, resolved to URLs by its source), errors
├── source/            the Source trait every music source implements, SourceId (a source's
│                      names in settings, saved queues and the keychain) and the KINDS registry
├── deezer/            Deezer client: session, catalogue, streaming and playback, listen reports,
│                      stream cipher, source.rs makes it a Source
├── subsonic/          Navidrome / Subsonic client: token auth, catalogue, likes, playlists,
│                      streams, source.rs makes it a Source
├── local/             music folders: the scan and its cache (library.rs, tags with lofty),
│                      albums, artists, search (catalog.rs), Flow (flow.rs), .m3u playlists,
│                      watching for changes (watch.rs), source.rs makes them a Source
├── media/             decoding any source's byte stream: container reader, decoder, seeks,
│                      stall-proof network reads
├── scrobble/          dust's own scrobbling (radio, local files): Last.fm (signed calls,
│                      browser sign-in), ListenBrainz (token), scrobbles waiting to go
├── radio/             internet radio for every source: the Radio Browser directory
│                      (browser.rs), live streams with reconnects (stream.rs), what a
│                      station says is on (icy.rs), favourites
├── remote/            the phone remote and party mode: the pages phones open, their requests
├── player/            playback engine thread, queue (pure, tested), listen tracking (also what
│                      the play history keeps), saved queue,
│                      opening the next track ahead (preload.rs), dsp/ (equalizer, crossfade,
│                      podcast speed)
├── output/            audio outputs behind the Sink trait (output::open sets one up), resampling
│   ├── local.rs       sound card (cpal)
│   └── airplay/       AirPlay 1 & 2 sender: discovery, RTSP, handshakes, packets, network threads,
│                      the control worker (pause, flush, volume), ap2/ (pairing, plists, PTP
│                      clock), dacp (speaker remote control), the dB volume scale
├── ui/
│   ├── app.rs         UI state, lifecycle and panel layout
│   ├── sources.rs     the logged-in sources: starting stored logins, switching, logging out,
│                      the account menu's rows (MENU), the server form
│   ├── local_files.rs the music folders dialog, their scan in Settings
│   ├── now_playing.rs media keys and the OS Now Playing widget
│   ├── taskbar.rs     Windows taskbar thumbnail buttons, their glyphs drawn in code
│   ├── titlebar.rs    the window's title bar: drawn by dust on Windows, see-through on macOS
│   ├── setup.rs       the windows that install and uninstall dust on Windows
│   ├── menu_bar.rs    the menus of macOS's menu bar and Dock icon (appkit.rs: its calls)
│   ├── window.rs      the window on macOS: closing without quitting, opening where it was
│   ├── opened.rs      playlist files and dust:// links the system opens with dust (macOS)
│   ├── plays.rs       the play history (in dust.db, synced through history-<computer>.jsonl)
│   ├── genres.rs      artists' genres for their pages, kept by name for the session
│   ├── release_watch.rs new releases of the artists followed and played (Deezer)
│   ├── palette.rs     the command palette (⌘K)
│   ├── crate_store.rs the Crate (crate.jsonl, a log of changes, next to the settings file)
│   ├── sync.rs        where the Crate and history are kept: here, or a sync folder (one file
│                      per computer, merged on read), daily backups
│   ├── views/         one file per screen or panel
│   ├── widgets/       reusable painted components
│   └── style/         palette, type scale, metrics, icons: all visual constants live here
├── db.rs              dust.db (SQLite): opening it, its schema and migrations
├── credentials.rs     each source's login in one OS keychain item
├── settings.rs        settings file
├── musicbrainz.rs     artists' genres from MusicBrainz
├── update.rs          self-update from GitHub Releases
├── install.rs         the Windows installer (the `setup` feature) and uninstalling
└── login.rs           "Log in with Deezer" webview helper
```

</details>

To change how dust looks, start in `src/ui/style/`: views use named text roles
(`typography::TITLE`, `CAPTION`, ...), palette colours and `metrics` constants rather than
raw values. `cargo test` covers the protocol and data layers and the playback engine
(against fake outputs). The commands under [AirPlay][airplay] in the guide
check real audio output, those under [Troubleshooting](#troubleshooting) the Deezer API.

### Adding a music source

A source (Jellyfin, Plex, ...) is a module of its own, like `src/subsonic/`:

1. Fill the `model` types from its API: `Track`, `Item` cards, `Playlist`, `Likes`. Ids
   are the source's own text (`TrackId`, `PlaylistId`). If playing a track needs
   something of its own, add an `Origin` variant for it and save it with the queue in
   `player/saved.rs`.
2. Implement `source::Source` in its `source.rs`: identity and labels, browsing,
   playlists and likes, `open` (bytes for `media::Stream` through an `Opener`),
   `endless`, listen reports, `art_url`. What it doesn't have (podcasts, track mixes,
   links, lyrics, playlist editing) can keep the default methods. Say what it offers in
   `features`.
3. Give it a `SourceId` (settings value, queue file, keychain field, name. These never
   change once released) and add it to `source::KINDS`.
4. Add its row to `ui::sources::MENU` (icon, and the action that connects it), and the
   UI for logging in if it needs one: a form like the server's in `ui/sources.rs`, which
   ends in `App::source_ready` with the connected source. Store its login with
   `credentials::save(ID, …)` and start it from `App::start_sources`.

## Support

dust is free and stays free, with no ads and no tracking. If it makes your listening
better, you can buy me a coffee on [Ko-fi](https://ko-fi.com/domknez): it buys time for
new features and fixes. Never expected, always appreciated.

## Maintainer and contributors

<div align="center">

<a href="https://github.com/domknez"><img src="https://images.weserv.nl/?url=avatars.githubusercontent.com/domknez&w=192&h=192&fit=cover&mask=circle&output=png" width="96" alt="Domagoj Knez" title="Domagoj Knez"></a><br>
[![Maintainer: Domagoj Knez](https://img.shields.io/badge/maintainer-Domagoj%20Knez-c6f36b?style=flat-square&labelColor=1a1c1e)](https://github.com/domknez)

<p>
<!-- contributors:start (scripts/bump-version.py rewrites these at each release) -->
<a href="https://github.com/Ilan-LP"><img src="https://images.weserv.nl/?url=avatars.githubusercontent.com/Ilan-LP&w=192&h=192&fit=cover&mask=circle&output=png" width="64" alt="Ilan-LP" title="Ilan-LP"></a>
<a href="https://github.com/untypequicode"><img src="https://images.weserv.nl/?url=avatars.githubusercontent.com/untypequicode&w=192&h=192&fit=cover&mask=circle&output=png" width="64" alt="untypequicode" title="untypequicode"></a>
<a href="https://github.com/xxxnpno"><img src="https://images.weserv.nl/?url=avatars.githubusercontent.com/xxxnpno&w=192&h=192&fit=cover&mask=circle&output=png" width="64" alt="xxxnpno" title="xxxnpno"></a>
<!-- contributors:end -->
<br>
<a href="https://github.com/domknez/dust/graphs/contributors"><img src="https://img.shields.io/badge/contributors-see%20all-c6f36b?style=flat-square&labelColor=1a1c1e" alt="Contributors: see all"></a>
</p>

</div>

## Credits

- AirPlay 2 pairing, encryption and PTP timing follow the approach of
  [OwnTone](https://github.com/owntone/owntone-server) (its PTP library, libairptp, is MIT)
  and were validated against [shairport-sync](https://github.com/mikebrady/shairport-sync).
- Typefaces, all under the SIL Open Font License:
  [Space Grotesk](https://github.com/floriankarsten/space-grotesk) by Florian Karsten
  ([license](assets/fonts/OFL-SpaceGrotesk.txt)),
  [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) by JetBrains
  ([license](assets/fonts/OFL-JetBrainsMono.txt)),
  [Inter](https://rsms.me/inter/) by Rasmus Andersson for symbols
  ([license](assets/fonts/OFL-Inter.txt)) and a few keyboard symbols from
  [Noto Sans Symbols 2](https://github.com/notofonts/symbols)
  ([license](assets/fonts/OFL-NotoSansSymbols2.txt)).
- Built with [egui](https://github.com/emilk/egui), [symphonia](https://github.com/pdeljanov/Symphonia),
  [cpal](https://github.com/RustAudio/cpal), [souvlaki](https://github.com/Sinono3/souvlaki)
  and [wry](https://github.com/tauri-apps/wry).

## License

dust is free and open source software, released under the [MIT license](LICENSE).
Contributions are welcome.

## Disclaimer

> [!NOTE]
> dust is an unofficial client and is not affiliated with or endorsed by Deezer or
> Navidrome. For Deezer it uses Deezer's private web API with your own subscription, for
> personal use. That may break at any time or conflict with Deezer's terms of service.
> For Navidrome and other Subsonic servers it uses the public Subsonic / OpenSubsonic API.
> dust only streams: it does not download or save tracks.
