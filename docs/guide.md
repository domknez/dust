<div align="center">

<img src="../assets/dust-icon-pack/png/dust-128.png" width="96" alt="dust icon">

# Using dust

Everything dust does, in detail. To install it, see the [README](../README.md#install).
To build it or work on it, see [Build](../README.md#build).

**Start:** [Music sources](#music-sources) · [Sign in](#sign-in)

**Every source:** [Playback](#playback) · [Queue and playlists](#queue-and-playlists) · [Crate and history](#crate-and-history) · [Finding music](#finding-music)<br>
[Radio](#radio) · [Phone remote](#phone-remote) · [Listening anywhere](#listening-anywhere) · [The app](#the-app)

**One source:** [Deezer](#deezer) · [Navidrome / Subsonic](#navidrome--subsonic) · [Local files](#local-files)

**More:** [Settings](#settings) · [Scrobbling](#lastfm-scrobbling-and-listening-history) · [AirPlay](#airplay) · [Shortcuts](#shortcuts)

</div>

## Music sources

dust is one player for several music sources. Each source brings its own catalogue,
library and login. Everything else (the player, queue, AirPlay, lyrics, mini player, the
look) is shared. Pick the source from the account card at the bottom of the sidebar
(*Music from*). Each keeps its own queue, and dust starts with the one you used last. More
sources can be added later without changing the rest of the app.

| | Deezer | Navidrome / Subsonic | Local files |
|---|---|---|---|
| **You need** | Deezer Premium | your own [Navidrome](https://www.navidrome.org) (or Subsonic / OpenSubsonic) server | folders of music files on your computer |
| **Home** | your recommendations, Flow by mood or genre, daily mixes, mixes inspired by tracks | *Radio* (endless, from the whole library or one genre), recently added / played, most played, favourites, mixes per artist | *Flow* learned from your likes, plays and skips (*Favourites*, *Discover*, *Rediscover* or one genre), recently added, random albums |
| **Discover** | *Explore* (genres, moods, decades, charts), *New releases*, *Discover* (radar playlists, up-and-coming artists), artist mixes, track mixes from any track | artist mixes | artist mixes |
| **Library** | Loved tracks, playlists (your own uploaded MP3s too), albums, followed artists, podcasts | starred songs as *Loved tracks*, playlists, the whole library under *Albums* and *Artists* | liked songs as *Loved tracks*, `.m3u` playlists, the whole library under *Albums* and *Artists* |
| **Playlists** | create, add, remove, rename, delete | create, add, remove, rename, delete | create, add, remove, rename, delete (as `.m3u8` files) |
| **Likes** | tracks, albums, artists | stars | tracks, albums, artists (kept by dust) |
| **Search** | tracks, artists, albums, playlists, podcasts, paste a Deezer link | tracks, artists, albums | tracks, artists, albums |
| **Lyrics** | synced | synced or plain, from the server | synced or plain: `.lrc` files and lyrics tags |
| **Audio** | MP3 128 / 320 or FLAC (FLAC needs HiFi) | MP3, FLAC, AAC/ALAC, Ogg Vorbis, WAV as they are, other formats converted by the server | MP3, FLAC, AAC/ALAC, Ogg Vorbis, WAV as they are |
| **Listening reports** | history, Flow learning and Last.fm through Deezer | play counts and "now playing" on the server (and Last.fm / ListenBrainz if it scrobbles) | none (dust's own play history still keeps them) |

You can use dust with only one of them: the login screen offers *Log in with Deezer*,
*Connect a Navidrome server* and *Play music folders on this computer*.

## Sign in

**Deezer:** click **Log in with Deezer**: a small window shows deezer.com's own login page
(OS webview, private session). Once you are signed in, dust picks up the session and
closes it. The session token (`arl` cookie) is stored in your OS keychain. **Log out of
Deezer** in the account menu removes it. Deezer Premium required. Email/password sign-in
works. Google and Apple sign-in may refuse embedded browsers.

**Family plans:** when the account is a Deezer family plan's owner, dust shows *Who's
listening?* after sign-in with the members that can be listened as (members who made their
profile private are left out). The choice is kept in the keychain with the session.
*Switch profile…* in the account menu changes it. Each member has their own play history,
Crate (notes without a track are shared), saved queue and new-release alerts. If Deezer
doesn't confirm the switch, dust stays as before and says so. If it stops answering as the
member later, dust asks to log in again rather than act as the plan owner.

Fallback: "Paste ARL cookie instead" takes the `arl` value from a logged-in browser
(DevTools → Application → Cookies).

> [!WARNING]
> Treat the `arl` value like a password. "Log out of all devices" in Deezer's account
> settings revokes it.

**Navidrome / Subsonic:** *Connect a Navidrome server* on the login screen, or account
card → *Music from* → *Navidrome*. The address, user name and password are kept in the OS
keychain. **Disconnect from Navidrome** in the account menu removes them.

**Local files:** *Play music folders on this computer* on the login screen, or account
card → *Music from* → *Local files*. The folders are kept with the other logins. **Remove
local files** in the account menu forgets them (the files stay as they are).

## With every source

### Playback

- **Endless play:** Deezer's Flow, local files' Flow and the server's Radio keep going,
  fetching more as you listen. An accent dot in *up next* marks each track you've never
  heard.
- **Gapless and crossfade:** tracks follow each other without a gap (the silence encoders
  add at the start and end is cut). Settings → *Sound* sets a crossfade of up to 12
  seconds, each track blending into the next, never between tracks of the same album, so
  albums still play gapless.
- **Even out loudness** (off unless you turn it on): Settings → *Sound* plays quiet and
  loud tracks at a similar level, by the loudness Deezer gives each song (a music server's
  ReplayGain tags).

  Loud tracks are turned down. A quiet one is turned up only as far as its peaks leave
  room (a server's `trackPeak`. Deezer doesn't say, so its songs are only turned down).
  Each side of a crossfade keeps its own level, and your volume stays as you set it.
- **Equalizer:** five bands (60 Hz to 12 kHz, ±12 dB) and presets (Flat, Bass, Treble,
  Vocal, Loudness) in Settings → *Sound*, for this computer and AirPlay speakers alike.
  The level drops by the biggest boost, so nothing clips.
- **Shuffle and repeat** (all or one) in the player bar. Both are remembered between runs.
  Shuffle keeps the same artist from playing twice in a row where the list allows it, and,
  with the play history on, tends to bring up tracks you haven't heard for a while (or
  ever) first.
- **Seeking** on a waveform-style progress bar.
- **Lyrics:** the lyrics button in the player bar opens the playing track's lyrics as a
  page of their own (Back, `Esc` or the button again returns), with the queue still beside
  them. Synced ones follow the song with the sung line lit, and clicking a line jumps
  there.
- **Don't play this** (Deezer and local files): right-click a track, or the player bar's ⋯
  menu, to keep the track or its artist out of Flow, mixes and Crate radio (an artist's
  page has a *Don't play* button too).

  On Deezer it's Deezer's own "Don't recommend", so its apps skip them as well. For local
  files dust keeps its own list in `dust.db`, apart from Deezer's. Settings → *Account* →
  *Not played* lists them, with *Play again* for each.
- **Sleep timer:** in the player bar's ⋯ menu, with a countdown ring. After 15 minutes to
  an hour the music fades out over 30 seconds and pauses (your volume is back for the next
  play), or it stops at the end of the track, the album (after its last track in the
  queue) or the queue (even on repeat). The next track waits for play.
- **Alarm:** Settings → *General* → *Alarm* (or "Alarm on" in `⌘K`): at a time, on the
  days you pick, dust plays Flow, a favourite radio station or a playlist, the volume
  coming up from nothing over 1 to 15 minutes (turn it yourself and it stays there).

  It doesn't go off over music already playing. dust has to be open and the computer
  awake. One that slept through it goes off on waking, up to 15 minutes late.
- **Plays on after a network drop:** when the network goes for a moment, dust tries the
  track again for up to a minute and plays on from where it was. Pausing or picking
  another track ends the wait.
- **Streamed, not stored:** audio is decoded on the fly, nothing is written to disk.

### Queue and playlists

- **Queue:** see what's next, jump to any track, reorder by dragging, remove, clear what's
  next or the whole queue. It survives a restart (paused where you left off). Hover a
  title (here, in the player bar or the mini player) for the whole title, every artist and
  the album. Right-click any track, album or card → *Play next* / *Add to queue*.
- **Save what's playing:** **+** next to the heart in the player bar adds the track to a
  playlist (type to find one). Right-click the track for *Add to playlist ›*, like, *Start
  track mix*, *Go to artist* / *album*. `⌘D` adds it to the playlist you used last. *Add
  to playlist ›* menus list your recent playlists on top.
- **Pick several tracks:** click, `⌘`-click and `Shift`-click rows (or `⌘A`), then
  right-click to queue them, add them to a playlist or remove them from your own.
- **Import a playlist:** drop a playlist file on the window (or Playlists → *Import…*): a
  CSV from Exportify, Soundiiz or TuneMyMusic, Spotify's own data export
  (`Playlist1.json`, `YourLibrary.json`), an M3U or plain "Artist - Title" lines. dust
  finds each track on Deezer or your server, the right version by artist, title and
  length, shows what it couldn't find (to copy), then creates the playlist.
- **Export any list:** a playlist, album, Loved tracks or a list from your history → ⋯ →
  *Export as CSV* / *Export as M3U*, saved into Downloads (Deezer tracks with their
  links), for a spreadsheet, another player or another service.

### Crate and history

- **Crate:** things to check out later, from any source. `⇧⌘S` (or *Save* in the panel's
  *crate* tab) saves what's playing, with the Flow it came from. Right-click any track →
  *Save to Crate*, an album's ⋯ menu or an artist's *Save* add those, and the tab's field
  takes a name you heard somewhere ("that Turkish psych band").

  Each is *new* until you tick it heard (or right-click it → *Mark as heard* or *Remove*,
  in the tab and on the page). *Play the new ones* plays them in a row: each track, and
  three tracks of each new album and artist.

  The Crate page (in the sidebar, with how many are new) lists everything with filters and
  shows one entry in full: play it, add it to a playlist, open the album or artist, search
  for a note or for something saved on the other source, and keep a note on it.
- **Play history:** the panel on the right has *up next*, *history* and *crate*: every
  track you heard, from any source, newest first by day, with the Flow or album it came
  from and skips marked. Click one to hear it again, right-click to queue it or add it to
  a playlist, the heart likes it. dust keeps every one on this computer and lists the last
  15,000 (about a year), so it works without Deezer's listening reports too.
- **Crate and history on every computer:** Settings → *Crate & history* keeps them on this
  computer only, or syncs them through a folder: dust finds iCloud Drive, Dropbox,
  Syncthing, Google Drive and OneDrive, or takes any folder's path. Each computer writes
  its own file in `<folder>/dust/` and reads everyone's, so two never overwrite each
  other.

  Either way both are backed up next to the settings every day (the last 14 kept), and
  *Restore a backup…* puts the Crate back as it was that day. *Copy Crate as Markdown* and
  *Save Crate as JSON* export it.

### Finding music

- **Command palette:** `⌘K` (Ctrl+K elsewhere, or *Commands…* in the account menu): type
  to go to a page, a playlist or an artist you listen to, or to do something: like, add to
  a playlist or save the track playing to the Crate, play Flow by mood or genre, play a
  favourite radio station, love the song a station plays, shuffle, repeat, a sleep timer.
  `↑` `↓` and Enter. The last row searches for what you typed.
- **Search results:** artists, albums, playlists and podcasts in rows of cards over the
  tracks. *Show all* opens all of one kind on a page of its own, as a grid of cards or a
  list (picked at the top, and remembered).
- **Artist pages:** popular tracks and the full discography, plus related artists. Click
  any artist name to get there. *Mix* plays songs by the artist and artists like them.

  Hovering a release in the discography shows a play button that plays it in place of the
  queue. The discography's *Timeline* tab lists every release by year, each marked *heard*
  or *not heard* from your play history, with how many you've heard.

  Up to four genre tags sit next to the fan and release counts: looked up on MusicBrainz
  by the artist's name (so two artists of the same name may get the same ones), once per
  artist while dust runs. Click one to search for that genre. And *Last.fm* opens their
  page there in the browser.

### Radio

- **Internet radio:** the Radio page (sidebar) lists stations from [Radio
  Browser](https://www.radio-browser.info), an open directory of tens of thousands of
  them, no account needed: *Popular*, by *Genre* (the 200 with the most stations, or any
  you type) or by *Country* (your region's first), each picked from a list you can type in
  to narrow, or found by name. A click plays a station live. The heart keeps it in
  *Favourites* (`radio.json` next to the settings, so they play even when the directory
  doesn't answer).

  *Any quality* beside the tabs lists only stations streaming at least 128, 192, 256 or
  320 kbps (remembered, favourites are always shown).
- **What's on:** the song a station says it's playing shows as the track (player bar,
  full-screen player, mini player, notifications, the system's media controls), with the
  station's name under it, *LIVE* in place of the times, as there's nothing to seek.
  Paused and played again, a station picks up live rather than where it was paused, and a
  dropped stream is connected again. MP3, AAC and Ogg streams play (not HLS).
- **Keep a song you hear:** each song a station names is looked up in the source in use
  (Deezer, your server or your files) by artist and title, and a heart shows by it: dim
  while it's looked up, faint when the source hasn't got it.

  Found, a click loves it there and saves it to the Crate ("Heard on" the station), and +
  adds it to a playlist. Its right-click menu has the rest. Not found, the right-click
  menu saves its name to the Crate as a note or searches for it. Only the source's track
  is kept, nothing of the stream. Off in Settings → *Features & sidebar* (*Radio songs in
  …*).
- Stations aren't songs of the source: they're not liked, banned, mixed or reported, and
  stay out of the play history. The sleep timer's *end of track* stops when the station
  moves on to the next song.

### Phone remote

- **Phone remote:** turn it on in Settings → *Devices* → *Phone remote* and scan the QR
  code: the phone's browser shows what's playing and controls dust on the same network
  (play, skip, seek, volume, up next, the speaker, Flow and its moods, your favourite
  radio stations, like and don't play. On a station, the heart loves the song it plays).

  No app to install. Add the page to the home screen. Only phones that scanned the code
  get in (it's kept in a cookie), and *Lock out phones* makes a new code.
- **Party mode:** with the phone remote on, Settings → *Devices* → *Party mode* shows a
  second QR code for guests. Their page shows what's playing and what's next, and finds
  songs to add under their name, up to three waiting per phone. They go after the guests'
  songs already waiting, ahead of the rest.

  Guests can't control playback. Their songs show their initial in Up next, and you remove
  any as usual. *Lock out guests* makes a new code.

> [!WARNING]
> The remote's page is plain HTTP, so use it on a network you trust (at home, not on open
> Wi-Fi).

### Listening anywhere

- **AirPlay 2 and AirPlay 1** output with automatic discovery and a *Play on* picker that
  shows each speaker's model and the playing one's volume: Sonos (incl. Era 100/300),
  HomePod-class receivers, Apple TV, AirPort Express, shairport-sync and most AirPlay
  speakers.
- **Speaker buttons work:** volume and play/pause/skip on the speaker control dust.
- **Plays steadily in the background:** while music plays, macOS doesn't nap dust or
  idle-sleep the Mac, and the audio threads run at high priority.
- **Media keys and Now Playing:** keyboard and headset media keys, plus the system's Now
  Playing controls with cover art (macOS Control Center, Windows media overlay, Linux
  MPRIS).
- **Dock menu** (macOS): play/pause, next, previous and love with a right click on dust's
  Dock icon.
- **Opens files and links** (macOS): an M3U, CSV or TSV playlist opened with dust from
  Finder is imported, and a `dust://` link (a Deezer link with `dust` in place of
  `https`) shows its page. Links never play or change anything.
- **VoiceOver and Reduce motion** (macOS): VoiceOver reads and works dust's controls, and
  with *Reduce motion* on nothing slides or fades but the short messages.
- **Taskbar buttons** (Windows): previous, play/pause and next under dust's thumbnail when
  you hover its taskbar icon.
- **Menu bar / tray icon** (off until turned on in Settings → *General*): the logo's dust
  particles in the macOS menu bar or the Windows / Linux system tray, with a menu of
  what's playing, play/pause, next, previous, love, and showing or quitting dust (Linux
  through StatusNotifierItem, on GNOME it needs the AppIndicator extension).
- **Global shortcuts** (off until turned on in Settings → *Shortcuts*): play/pause, next,
  previous, love and don't play this from any app, with dust in the background: `⌃⌥⌘` with
  P, N, B, L, D on macOS, Ctrl+Alt+Shift with Space, Right, Left, Up, Down on Windows and
  Linux (X11, Wayland doesn't let apps set them).
- **Track notifications** (macOS and Linux, off by default): Settings → *General* →
  *Notify on track change* shows each new track's title, artist and album while dust is in
  the background.
- **Mini player**: a borderless always-on-top strip with cover, title, artist and the
  speaker it plays on, controls and a progress line along the bottom. Drag it anywhere,
  drag its sides to make it narrower for just the title, times and play, double-click the
  cover to go back.
- **Full-screen player:** the player bar's full-screen button (or `⇧⌘F`, `⌘K`) fills the
  screen with the cover over a background in its colour, the track, progress and controls,
  and the lyrics beside it, the sung line lit. The controls and the pointer fade while the
  mouse rests. Esc leaves.

### The app

- **Modern UI ("Graphite"):** clean and crisp, a charcoal dark and a soft grey light theme
  (or follow the system) with one accent of your choosing (lime, mint, sky, violet, rose,
  amber, or taken from the cover playing. The phone remote's page follows it), drawn at
  90–130% (⌘+ and ⌘− too, remembered), Space Grotesk text and titles and JetBrains Mono
  for labels, times and counts.
- **The sidebar says whose a page is:** the source's pages and playlists under its name
  (DEEZER, NAVIDROME, LOCAL FILES), and dust's own, the same with every source (Radio, the
  Crate), under DUST at the bottom, always in sight however many playlists there are.
- **Toasts:** what happened off the page (a track that can't be played, a playlist change,
  a like or follow) shows briefly in the bottom right corner.
- **Updates itself**: new versions download and verify in the background, then *Restart to
  update* appears in the sidebar (a newer one out meanwhile replaces it, or the update
  installs when you quit). Hover over it to see what's new, or read all of it in
  Settings → About.
- **Its own title bar on Windows:** dust draws the bar with its minimize, maximize and
  close buttons in its own colours. The window still moves, snaps and resizes by its edges
  as any other, and a double-click on the bar maximizes it.
- **Installer on Windows:** `dust-…-windows-x64-setup.exe` installs dust for you alone,
  with no administrator rights, into `%LOCALAPPDATA%\Programs\dust`. It adds a Start menu
  entry, a desktop shortcut if you want one, and an entry in Windows' list of installed
  apps. A newer installer updates dust. To uninstall, use that list or run the installer
  again. Uninstalling keeps your settings, history and logins. The zip runs dust without
  installing it.
- **Secure sign-in:** logins are kept in the OS keychain (macOS Keychain, Windows
  Credential Manager, Secret Service), all in one item, so the keychain asks for access
  once.
- Runs on macOS, Linux and Windows.

## With one source

### Deezer

- **Home like Deezer's:** your personalised recommendations: Flow by mood (Chill, Focus,
  Party, ...) or by genre (Rock, Jazz, ...: *moods / genres* next to the title), daily
  mixes, mixes inspired by tracks you play, recently played, new releases, artists and
  albums picked for you.
- **Explore:** Deezer's pages of genres (Rock, Metal, Jazz, ...), moods and activities,
  decades, charts and *For you*, each with its new releases, playlists and top artists.
  Genre cards on Home open them too. *See all* on a row shows the whole of it.
- **New releases:** this week's albums, the ones from artists you listen to first (*New
  releases for you*), then by genre.
- **Discover:** Deezer's hub for finding new music: its weekly radar playlists (Radar
  Weekly, Hot New Rock, Metal Radar, ...), up-and-coming artists (*Deezer Next* and its
  mix, Soundcheck, Alt radar, ...), your discovery mixes, *Dig deeper* essentials and
  artists like the ones you listen to.
- **New releases in your Crate:** twice a day dust looks through the artists you follow
  and the ones you've played most lately. A new album, single or EP goes in the Crate as
  new, with a toast. Settings → *Features & sidebar* → *New releases to the Crate* turns
  it off.
- **Track mixes from any track:** right-click a track → *Start track mix* plays songs like
  it, starting with it.
- **Plays more of the catalogue:** when a track isn't licensed in your region, dust uses
  the alternative version Deezer offers, like the web app does.
- **Podcasts:** find shows in Search and play their episodes (newest first, with dates).
  The podcasts you follow on Deezer are under *Podcasts* in the sidebar. While an episode
  plays, the player bar's speed button plays podcasts at 0.75× to 2×, at the same pitch
  (music always plays as recorded).

  An episode left halfway starts where you left it next time, even after a restart. Its
  row shows how much is left, or *Played*.
- **Links:** paste a Deezer link (album, artist, playlist, track, or a share link) into
  Search to open it.
- **Synced with your account:** likes, follows and playlists, plus listening history and
  Last.fm scrobbling exactly like Deezer's own apps.

### Navidrome / Subsonic

- **Connect:** account card → *Music from* → *Navidrome · Connect a server…* (or the link
  on the login screen). Enter the server's address (e.g. `http://192.168.1.10:4533`), your
  user name and password. dust checks them before saving. The password is sent to the
  server only as a salted token (Subsonic token authentication), never in plain text.
- **Radio:** Home opens with endless random songs from the whole library or from one of
  its biggest genres (the genre chips), in place of Deezer's Flow.
- **Your files as they are:** MP3, FLAC, AAC/ALAC (M4A), Ogg Vorbis and WAV at any sample
  rate. Anything else (Opus, WMA, ...) is converted to MP3 320 by the server as it plays.
  Seeking jumps straight into MP3s and converted files. Other formats skip ahead from the
  start (quick on a home network).
- **Plays reported to the server** (play counts, "now playing"). Navidrome passes them on
  to Last.fm and ListenBrainz if you linked them there.
- **Trying it without a server:** `scripts/navidrome-test-server.sh` starts a throwaway
  Navidrome in Docker with a few generated test tones (user `dust`, password
  `dust-test-pw`), and `DUST_TEST_SUBSONIC="http://127.0.0.1:4533|dust|dust-test-pw" cargo
  test subsonic::live -- --ignored` runs the live checks against it.

### Local files

- **Add your folders:** account card → *Music from* → *Local files · Add music folders…*
  (or the link on the login screen). *Add folder…* opens the system's folder picker. A
  folder dragged onto the dialog works too. Add as many as you like (an external drive
  included).
- **Your tags make the library:** albums by album artist, artists (several per track when
  the tag holds several, or names split by `;`), track and disc numbers, year, genre,
  ReplayGain (for *Even out loudness*). Files without tags still play, named after the
  file, with their folder as the album.
- **Covers:** `cover`, `folder`, `front` or `album` `.jpg`/`.png` next to the files, else
  the picture inside the file.
- **Playlists are `.m3u` / `.m3u8` files** in your folders, so other players see the same
  ones. Playlists made in dust are written to `Playlists/` in the first folder. Renaming
  changes the title inside the file.

  Changing another player's playlist keeps what dust doesn't use (web streams, its other
  lines, its encoding). dust deletes only the playlists it made.
- **Lyrics:** a `.lrc` file named like the song (synced), else the lyrics tag.
- **Flow:** Home opens with endless play picked from your folders by what you like, play
  and skip (your play history, so with the history turned off it goes by likes and earlier
  plays): mostly songs you know and like, then ones by the artists and genres you play but
  rarely heard, then a few never heard.

  *Favourites* (liked or played often), *Discover* (never played, your artists and genres
  first), *Rediscover* (favourites not heard for months), or one of the biggest genres.
  When one runs out, plain Flow goes on. Songs played in the last hours, mostly skipped or
  marked *Don't play this* are left out, artists you keep skipping come less, and an
  artist doesn't play twice in a row. Nothing leaves your computer.
- **Likes are kept by dust** (in `dust.db` next to its settings): your music files are
  never written to.
- **Quick to start, quick to seek:** tags are read once and kept in `dust.db` next to the
  settings. Each start reads only files added or changed since.

  While dust runs it notices changes in the folders by itself: music added, retagged,
  moved or deleted shows a few seconds after the copy ends (*Look for changes* in Settings
  → *Account* does it by hand: for a drive plugged in later, a folder on a removable drive
  on Windows, which isn't watched so it can still be ejected, or a library with more
  folders than Linux lets one app watch).

  A folder that can't be read (a drive not plugged in) keeps its music as it was until
  it's back. Seeking jumps straight to the spot in any format.
- MP3, FLAC, AAC/ALAC (M4A), Ogg Vorbis and WAV play. Other files (Opus, WMA, ...) are
  counted in Settings but not played yet.

## Settings

Click your name at the bottom of the sidebar (or `⌘,`). Settings has a search box (it
finds a setting by its name or other words for it: "eq", "scrobble", "speaker") and a list
of sections on the left:

- **General:** appearance (System, Dark or Light), the accent colour, the size of text and
  controls, track notifications, the menu bar / tray icon and the alarm.
- **Account:** who's logged in where (with *Switch profile* and log out), streaming
  quality (Deezer: MP3 128, MP3 320 or FLAC), listening reports: *Share listening with
  Deezer* (history, Flow and Last.fm scrobbling) or *Report plays to the server*, for the
  source in use (on by default), and on Deezer and local files *Not played*. With local
  files: the music folders, how many tracks they hold, *Change folders…* and *Look for
  changes*.
- **Sound:** crossfade, even loudness and the equalizer, with its curve.
- **Features & sidebar:** turn off the parts of dust you don't use: the **Crate** (with
  new releases going in it), the **play history** (no plays recorded, the history tab and
  the new-to-you marks go too), **lyrics** and **artist genres** (no MusicBrainz lookups).
  Turned off, a part is hidden everywhere: sidebar, panel tabs, menus, shortcuts and the
  command palette. What it saved is kept and comes back when it's turned on again. Below
  them, which pages the sidebar lists (Home always).
- **Devices:** **AirPlay** (off: no looking for speakers on the network. On: the speakers
  found, click one to play on it) and the phone remote.
- **Crate & history:** keep them on this computer or sync them through a folder.
- **Shortcuts:** the keyboard shortcuts, and global shortcuts on or off.
- **About:** dust's logo and version, checking for updates automatically (on by default)
  or now, *Support dust* (Ko-fi), links to the website (knez.dev), the source code, the
  release notes of the version you have, *Report a problem* and the MIT license, and the
  log file.

dust also remembers your **volume** and your **speaker**: the last AirPlay speaker you
picked is selected again automatically once it appears on the network (it only connects
when you press play).

### Where dust keeps things

| | Settings folder | Log file |
|---|---|---|
| **macOS** | `~/Library/Application Support/dust` | `~/Library/Logs/dust/dust.log` |
| **Windows** | `%APPDATA%\dust` | `%LOCALAPPDATA%\dust\dust.log` |
| **Linux** | `~/.config/dust` | `~/.local/state/dust/dust.log` |

Installed on Windows with the installer, dust itself is in `%LOCALAPPDATA%\Programs\dust`.

In the settings folder:

| File | What it holds |
|---|---|
| `settings.conf` | your choices in Settings |
| `queue.json`, `queue-navidrome.json`, `queue-local.json` | each source's queue (Deezer, the server, local files), which comes back paused when dust starts |
| `dust.db` | the play history (every play), the local files' library, their likes and *Don't play this* (SQLite) |
| `crate.jsonl` | the Crate |
| `radio.json` | favourite radio stations |
| `scrobbles.json` | scrobbles waiting for Last.fm or ListenBrainz to answer |
| `backups/` | daily copies |

`dust.db` is copied once a day to `backups/dust.db`, and a damaged database is replaced
with that copy. A sync folder never holds the database: computers share the history
through one small file each in it, which dust adds to its database.

The log has playback and AirPlay events (tracks opened and how long that took, speaker
connections, flushes, packet stats) for troubleshooting: Settings → *About* → **Show log
file**. It stays on your computer and is started over beyond 5 MB (the previous one is
kept as `dust.log.1`).

### Update check and radio stations

The update check asks GitHub's public API for the latest version at startup and every 6
hours (sooner after a failed try), and for the changelog when there is a newer one. Nothing about you or your listening is sent. **Check automatically** turns
it off.

Radio Browser is asked only while the Radio page is used, and told which station was
played (that's how its *Popular* list works). Station logos come from each station's own
site, which sees your address as any web page would.

## Last.fm scrobbling and listening history

dust reports what you listen to the source it came from:

- **Deezer:** each listen (how long you listened, whether you skipped), the same way
  Deezer's apps do. Deezer uses that for your listening history, "Recently played" and
  Flow recommendations and, if you've connected Last.fm in your Deezer account settings,
  scrobbles it to Last.fm.
- **Navidrome / Subsonic:** "now playing" and a play once a track is heard through (or for
  four minutes). The server keeps play counts and "Recently played". Navidrome scrobbles
  to Last.fm and ListenBrainz if you linked them in its settings. Don't also scrobble
  elsewhere, or plays count twice.

Turn it off in Settings → *Account* (*Share listening with Deezer* / *Report plays to the
server*).

What no source reports, dust scrobbles itself, to **Last.fm** and **ListenBrainz**
(Settings → *Account* → *Scrobbling*, each on its own):

- **Radio:** each song a station names ("Artist - Title"), once heard for a minute, not
  the station's own announcements, shows or ads (no artist, or the station's name).
- **Local files:** a song over 30 s, once heard for half of it or four minutes, as the
  services ask.
- "Now playing" is told as each starts. Deezer and music-server songs are never sent, so
  nothing counts twice.
- **Last.fm:** *Connect…* opens last.fm in the browser to allow dust. The session is kept
  in the system keychain. The apps from the releases page can. A build of your own needs
  `LASTFM_SECRET` (dust's API secret) set when it's built, else Last.fm shows as not
  available (the Nix package builds without it).
- **ListenBrainz:** paste your user token (listenbrainz.org → Settings), kept in the
  keychain.
- Scrobbles the service couldn't take yet (offline) wait in `scrobbles.json` next to the
  settings and go when it's back, for up to two weeks.

## AirPlay

Pick a speaker from the AirPlay button next to the volume slider. Expect about 2 s of
latency, the same as other AirPlay senders.

- **AirPlay 2** receivers (most speakers from recent years, e.g. Sonos Era): dust pairs
  transiently (HomeKit, no PIN), encrypts control and audio, and runs a small PTP clock
  that the speaker follows. PTP uses UDP ports 319/320: fine without root on macOS and
  Windows. On Linux grant `CAP_NET_BIND_SERVICE` (`sudo setcap cap_net_bind_service=+ep
  target/release/dust`), otherwise dust falls back to NTP timing, which many AirPlay 2
  speakers accept but won't play.
- **AirPlay 1** receivers with unencrypted audio (`et=0`) use the classic RAOP path.
- Not supported yet: receivers that need an AirPlay password or PIN pairing.

Speaker hardware buttons reach dust through DACP (an mDNS-advertised remote-control
service), so volume changes on the speaker move dust's slider.

Check an output without logging in:

```sh
dust --list-speakers                       # speakers found on the network (silent)
dust --check-update                        # is a newer release out, can this copy install it
dust --tone                                # 4 s test tone on the local sound card
DUST_LOG=debug dust --tone "Living Room"   # ...on an AirPlay speaker, with packet stats
```

## Shortcuts

Also listed in Settings → *Shortcuts*.

| | macOS | Windows and Linux |
|---|---|---|
| Play / pause | <kbd>Space</kbd> | <kbd>Space</kbd> |
| Search | <kbd>⌘</kbd> <kbd>F</kbd> | <kbd>Ctrl</kbd> <kbd>F</kbd> |
| Command palette | <kbd>⌘</kbd> <kbd>K</kbd> | <kbd>Ctrl</kbd> <kbd>K</kbd> |
| Settings (<kbd>Esc</kbd> closes them) | <kbd>⌘</kbd> <kbd>,</kbd> | <kbd>Ctrl</kbd> <kbd>,</kbd> |
| Home, Loved tracks, Playlists, Albums, Artists, Podcasts, Explore, New releases, Discover | <kbd>⌘</kbd> <kbd>1</kbd> to <kbd>9</kbd> | <kbd>Ctrl</kbd> <kbd>1</kbd> to <kbd>9</kbd> |
| Back / forward between pages (or the mouse's side buttons) | <kbd>⌘</kbd> <kbd>←</kbd> / <kbd>⌘</kbd> <kbd>→</kbd> | <kbd>Alt</kbd> <kbd>←</kbd> / <kbd>Alt</kbd> <kbd>→</kbd> |
| Add the track playing to the playlist you used last | <kbd>⌘</kbd> <kbd>D</kbd> | <kbd>Ctrl</kbd> <kbd>D</kbd> |
| Save the track playing to the Crate | <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>S</kbd> | <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>S</kbd> |
| Pick the whole list (<kbd>Esc</kbd> lets go) | <kbd>⌘</kbd> <kbd>A</kbd> | <kbd>Ctrl</kbd> <kbd>A</kbd> |
| Mini player on / off | <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>M</kbd> | <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>M</kbd> |
| Full-screen player (<kbd>Esc</kbd> leaves) | <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>F</kbd> | <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>F</kbd> |
| Text and controls bigger / smaller | <kbd>⌘</kbd> <kbd>+</kbd> / <kbd>⌘</kbd> <kbd>−</kbd> | <kbd>Ctrl</kbd> <kbd>+</kbd> / <kbd>Ctrl</kbd> <kbd>−</kbd> |
| The window full screen | <kbd>⌃</kbd> <kbd>⌘</kbd> <kbd>F</kbd> | |
| Minimize the window | <kbd>⌘</kbd> <kbd>M</kbd> | |
| Close the window, the music playing on (the Dock icon brings it back, and the red button does the same) | <kbd>⌘</kbd> <kbd>W</kbd> | |
| Quit | <kbd>⌘</kbd> <kbd>Q</kbd> | |

With the mouse:

- Double-click a track, or click its number: play from there.
- Click a track to pick it. `⌘`-click (`Ctrl`-click) adds or drops one, `Shift`-click
  picks a range, `⌘A` / `Ctrl+A` picks the whole list and `Esc` lets go. The right-click
  menu then acts on every picked track.
- Home cards: click to open, click the accent play button to play right away.
- Right-click a track: *Play next*, *Add to queue*, *Start track mix*, *Add to playlist ›*
  (and *Remove from this playlist* on your own). Right-click a card, a playlist or an
  album's name in a track list: *Play next* / *Add to queue*. Album and playlist pages
  have *Add to queue* and a ⋯ menu (*Add all to playlist*, *Rename*, *Delete*).
- Queue panel → *save as playlist*: the queue as a new playlist. Sidebar → *+*: a new
  playlist.
- Click *PLAYLISTS* in the sidebar to fold the list away (or bring it back). dust
  remembers it.
- Queue button (next to AirPlay): open the queue (*up next*) and *history*. Drag rows to
  reorder.
