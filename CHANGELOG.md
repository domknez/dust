# Changelog

## Unreleased

## 0.70.0 (2027-01-02)

- Sidebar: an icon for each page, and no more shortcuts or track counts beside them. Its
  rows are closer together and Search is gone from it (the search field is on every
  page), so more playlists show
- Rows of cards have an arrow at each end to scroll them with a mouse
- Settings → Shortcuts lists the keyboard shortcuts, and global shortcuts are set there
  (they were in General). Settings' sections have icons too
- Home, search and artist pages: section titles are large enough to read. The Flow panel
  is shorter, its bars no longer run behind the play button, and its moods scroll when
  they don't all fit (the last ones were left out)
- Settings → About: with an update ready, the button restarts dust to install it, or
  opens its download page, as it also does after an update failed to install
- Settings: an icon for each setting, and shorter descriptions, none of them cut off.
  The lines that only repeated a title are gone
- The player bar says when nothing is playing

## 0.69.0 (2027-01-02)

- What's new in an update shows before you install it: on hover over the sidebar's update
  button, and whole in Settings → About, with every version since yours
- Windows and Linux: after *Restart to update*, the new version waits until the old one
  has closed, so it opens with the queue and the position you left
- A check for updates or a download that fails (no network yet as dust starts, say) is
  tried again after 5 minutes, then less and less often, instead of 6 hours later
- Settings → About says whether the check, the download or the install of an update
  failed, and why. An update that failed to install is tried again at the next check

## 0.68.0 (2026-12-31)

- Player bar: a long speaker name or a narrow window no longer pushes the buttons on the
  right over the track's length. The name is cut short to fit, the whole of it on hover

## 0.67.0 (2026-12-30)

- Windows: an installer, `dust-…-windows-x64-setup.exe`. The zip stays, for a copy that
  needs no installing
- Windows: dust draws its own title bar, in place of the system's
- Windows: the mini player can be made narrower or wider by dragging its sides

## 0.66.0 (2026-12-30)

- Sync: when the sync folder was away as dust started, saving something to the Crate
  no longer wipes what this computer had saved there before; what's saved while it's
  away is kept if dust quits before it's back, and no daily backup is made of a Crate
  that's missing it. The same while this computer's file there can't be read (locked,
  or not downloaded from iCloud yet)
- A speaker's name with line breaks in it can't change dust's settings
- Local files: a music file the tag reader crashes on is skipped, as intended, instead
  of closing dust
- Logins kept by 0.18 or earlier are no longer lost if the keychain refuses the move to
  the new item

## 0.65.0 (2026-12-28)

- Windows: “Log in with Deezer” works when dust is installed in Program Files
  or another folder you can't write to

## 0.64.0 (2026-12-28)

- Playback: when the network drops, dust keeps trying the track for a minute and plays
  on from where it was once the network is back, instead of stopping until you press
  play. Pausing or picking another track ends the wait

## 0.63.0 (2026-12-28)

- macOS: menus at the top of the screen (File, Edit, View, Playback and Window; before,
  only dust's own was there), with Settings and *Check for Updates…* where Mac apps keep
  them. `⌃⌘F` makes the window full screen (it went to the search field), `⌘M` minimizes
  it, and `⌘W` closes it while the music plays on (the Dock icon brings it back)
- macOS: the window's red button closes it the same way, without quitting dust (`⌘Q`
  does, as before); the window opens where it was and as big as it was; the Dock icon's
  menu has play/pause, next, previous and love; and the Dock icon is sharp at any size
- macOS: VoiceOver reads and works dust's controls: buttons, tracks, cards, menus,
  settings, and the position and volume, which it moves in steps
- macOS: M3U, CSV and TSV playlists open with dust from Finder (*Open With*, or dropped
  on the Dock icon) to import them, and `dust://` links show their page: a Deezer link
  with `dust` in place of `https`
- macOS: with *Reduce motion* on in System Settings, pages, lyrics and the full-screen
  player change without sliding or fading, and the equalizer bars stand still
- Fixed: `⌘4` and `⌘8` did nothing on a French keyboard, where those keys type `'` and
  `!`. Number keys now open their page on such layouts (Ctrl on Windows and Linux)

## 0.62.0 (2026-12-26)

- Clearer icons: redrawn with fewer details, so they read at the small sizes they're
  shown at. The heart loses the line through its middle, the arrows of shuffle, repeat
  and refresh look like arrows, and the Crate is a box

## 0.61.0 (2026-12-24)

- Deezer: MP3s you uploaded yourself show up in Loved tracks and playlists, and play
  ([#64](https://github.com/domknez/dust/issues/64))

## 0.60.0 (2026-12-23)

- Updates: a newer release that comes out while one is waiting for a restart
  replaces it, so the restart lands on the latest; checks every 6 hours count the
  time the computer slept

## 0.59.0 (2026-12-23)

- Alarm (Settings → *General*, or "Alarm on" in ⌘K): at a time on the days you pick,
  play Flow, a favourite radio station or a playlist, the volume coming up from nothing
  over 1–15 minutes. Not over music already playing; dust has to be open and the
  computer awake (one that slept through it goes off on waking, up to 15 minutes late)
- Radio in ⌘K: "Play" and a favourite station's name plays it; the song a station plays
  (found in the source) can be loved and saved to the Crate from there too
- Phone remote: a *Radio* tab lists your favourite stations to play with a tap (the one
  playing is marked), and on a station the heart loves the song it plays, as in dust

## 0.58.0 (2026-12-23)

- Radio: keep a song you hear. Each song a station names is looked up in the source in
  use, and a heart shows by it in the player bar (dim while looking, faint when not
  found). Found, one click loves it and saves it to the Crate with the station it was
  heard on, and + adds it to a playlist; not found, the right-click menu saves its name
  to the Crate as a note or searches for it. Can be turned off in Settings → *Features*
- Radio: *Genres* picks a genre the same way as a country: from a list you can type in
  to narrow (the 200 genres with the most stations, most first), and Enter looks for a
  genre that isn't listed
- The player bar's right-click menu no longer offers liking or adding a radio station
  itself to a playlist

## 0.57.0 (2026-12-23)

- Pick the accent colour (Settings → *General* → *Accent*): lime, mint, sky, violet, rose
  or amber, each tuned for the dark and the light theme, or *from the cover*: the colour
  of the cover playing, made bright or deep enough to read. The phone remote's and party
  guests' pages follow it
- Size (Settings → *General*): draw text and controls at 90–130%. ⌘+ and ⌘− (⌘0 back to
  100%) do the same, and the size is now remembered

## 0.56.0 (2026-12-22)

- Radio: list only stations that stream at least 128, 192, 256 or 320 kbps (*Any
  quality* beside the tabs; remembered, and favourites are always shown)
- Radio: *Countries* picks a country from a list you can type in to narrow (your
  region's first, then by name) instead of a wall of chips, and names them the usual
  way ("United Kingdom", not "The United Kingdom Of Great Britain…")

## 0.55.0 (2026-12-21)

- Hover a track's title or artist in the player bar, the mini player or the queue panel
  (*up next*, *history*) for its whole title, every artist and the album

## 0.54.0 (2026-12-18)

- Clear the whole queue in one go: *clear queue* at the top of *up next* (or "Clear the
  queue" in ⌘K) stops playback and empties it; *clear* under *Next up* still drops only
  what's to come

## 0.53.0 (2026-12-15)

- Scrobbling to Last.fm and ListenBrainz (Settings → *Account* → *Scrobbling*) for what
  no source reports: the songs radio stations play (once heard for a minute) and local
  files (half heard, or four minutes), with "now playing". Last.fm signs in through
  the browser, ListenBrainz with your token; scrobbles wait while offline. Deezer and
  music servers keep scrobbling their own

## 0.52.0 (2026-12-15)

- Radio: a new page (sidebar) with internet radio stations from the Radio Browser
  directory, with any source: popular, by genre, by country or found by name, and
  favourites. The song a station is playing shows as the track (player, mini player,
  notifications, media controls), with *LIVE* in place of the times; a paused station
  picks up live, and a dropped stream is connected again
- The sidebar groups its pages: the source's (and its playlists) under its name, dust's
  own (Radio, the Crate) under DUST, kept at the bottom
- Local files: changes in the music folders show by themselves while dust runs (music
  added, retagged, moved or deleted), a few seconds after the copy ends; no need for
  *Look for changes*

## 0.51.0 (2026-12-14)

- Local files get Flow in place of Radio: endless play picked by what you like, play
  and skip on this computer, with *Favourites*, *Discover*, *Rediscover* and the
  library's genres. Songs played in the last hours or mostly skipped are left out, and
  an artist doesn't play twice in a row
- *Don't play this* for local files: kept by dust in `dust.db`, apart from Deezer's own
- `dust.db` gets a table for that: an older dust can't open it after this version has
  (it runs without the history and local library until updated again)

## 0.50.1 (2026-12-11)

- Settings → *About* shows dust's logo and version, updates, and links to the website,
  the source code, this version's release notes, issues and the license
- *Support dust* in Settings → *About* and the README: a tip on Ko-fi, if you like

## 0.50.0 (2026-12-10)

- The play history, the local files' library and their likes are kept in a database
  (`dust.db`, next to the settings). The history now keeps every play, not the last
  15 000, and a rescan of local files writes only what changed. The old files are
  moved in on the first start (the history and likes files are kept in
  `before-database/`). The database is copied once a day to `backups/dust.db`, and a
  damaged one is replaced with that copy

## 0.49.0 (2026-12-10)

- Local files: play the music folders on your computer, without an account or a
  server (account card → *Music from* → *Local files*, or the login screen). Albums and
  artists from the files' tags, covers next to the files or inside them, `.m3u`
  playlists (made and edited in dust as `.m3u8`), `.lrc` lyrics, likes, search and a
  Radio of genres. Tags are read once and kept, so later starts only read what changed
- Seeking in a local file jumps straight to the spot

## 0.48.0 (2026-12-10)

- An icon in the menu bar (system tray), off until turned on (Settings → *General*):
  its menu shows what's playing, plays, pauses, skips and loves, and shows or quits dust

## 0.47.0 (2026-12-10)

- Global shortcuts, off until turned on (Settings → *General*): play/pause, next,
  previous, love and don't play this from any app (`⌃⌥⌘` P/N/B/L/D on macOS,
  Ctrl+Alt+Shift with Space and the arrows on Windows and Linux on X11)

## 0.46.0 (2026-12-10)

- Party mode (Settings → *Devices*, with the phone remote on): guests scan a code of
  their own to see what's playing and next and add songs from their phones, three
  waiting each, without control of playback

## 0.45.0 (2026-12-10)

- Install with a package manager: Homebrew (`brew install --cask domknez/tap/dust-player`),
  winget (`winget install domknez.dust`) or the AUR (`dust-player-bin`)

## 0.44.0 (2026-12-09)

- Windows: previous, play/pause and next buttons under dust's thumbnail when you
  hover its taskbar icon, drawn light or dark to match the taskbar

## 0.43.0 (2026-12-09)

- A full-screen player (the player bar's new button, `⌘⇧F` or `⌘K`): the cover large
  over a background in its colour, with the lyrics beside it, the sung line lit. The
  controls fade while the mouse rests; Esc leaves
- Even out loudness, off unless you turn it on (Settings → *Sound*): quiet and loud
  tracks play at a similar level, by the loudness Deezer gives each song or a music
  server's ReplayGain tags. Your volume stays as you set it
- Back from the mini player, the window's traffic lights sit over the sidebar again
  rather than in a title bar of their own

## 0.42.0 (2026-12-08)

- Settings, rearranged into seven sections: *General*, *Account* (who's logged in,
  streaming quality, listen reports, *Not played*), *Sound*, *Features & sidebar*,
  *Devices* (AirPlay speakers, picked right there, and the phone remote),
  *Crate & history* and *About* (updates, the log, *Report a problem*)
- A search box in Settings finds a setting by its name or other words for it ("eq",
  "scrobble", "speaker")
- The equalizer shows its curve; a feature that's off says what it saved is kept

## 0.41.0 (2026-12-08)

- Don't play this: right-click a track (or use the player bar's ⋯ menu or `⌘K`) to
  keep it, or its artist, out of Flow, mixes and Crate radio; an artist's page has a
  *Don't play* button. It's Deezer's own "Don't recommend", so Deezer's apps leave
  them out too; the track playing is skipped at once. Settings → *Not played* lists
  them, each with *Play again*
- Phone remote: Settings → *Phone remote* shows a QR code; scan it and the phone's
  browser controls dust on the same network: what's playing, play/pause, skip, seek,
  volume, up next, the speaker, Flow and its moods, like and don't play. Only phones
  that scanned the code get in, and *Lock out phones* makes a new one

## 0.40.0 (2026-12-03)

- Click a genre tag on an artist's page to search for that genre
- Crossfade: Settings → *Sound* blends each track into the next over up to 12
  seconds; tracks of the same album still play gapless
- Equalizer: five bands with presets, in Settings → *Sound* and `⌘K`
- Podcast speed: 0.75× to 2× at the same pitch, from the player bar while an episode
  plays (and `⌘K`)
- Podcasts pick up where you left off, and a show's episodes say how much is left or
  that they were played

## 0.39.1 (2026-12-01)

- The lists made from your history (*On repeat*, *Found lately*, *Not heard in a
  while*, *Never skipped*) are gone too

## 0.39.0 (2026-12-01)

- *new to me only* is gone from the Flow panel: Deezer already keeps Flow away from
  what you've played a lot, on every device, while dust knew only what was played
  in dust
- The *Listening* page and the monthly and yearly *Recap* are gone: Last.fm and
  ListenBrainz already tell what you listen to, from every app. The lists made from
  your history (*On repeat*, *Found lately*, …) moved to the top of the *history* tab,
  and are still in `⌘K`

## 0.38.0 (2026-11-30)

- Search results: *show all* next to artists, albums, playlists and podcasts opens all
  of that kind on a page of its own, as a grid of cards or a list (remembered)

## 0.37.0 (2026-11-27)

- Artist pages show up to four genre tags next to the fan and release counts, looked
  up on MusicBrainz by the artist's name (*Artist genres* in Settings turns it off)
- A *Last.fm* button on artist pages opens the artist's Last.fm page in the browser

## 0.36.1 (2026-11-25)

- Quitting (or restarting for an update) closes the AirPlay session properly, so the
  speaker doesn't hold on to it and the next start plays on it right away
- AirPlay comes back within about a second after macOS briefly cuts dust off the local
  network, which it does whenever any app is installed or updated (the first tries
  again come after 0.3, 0.7 and 1.5 s instead of every 3 s). A speaker that stays
  away is tried for a minute (was 15 s) before playback moves to this computer

## 0.36.0 (2026-11-24)

- Recap: a page for one calendar month or year of your play history: time listened and
  how it compares to the one before, days you listened and the longest run of them,
  your busiest day and the time of day you mostly listen, a chart, top artists, albums
  and tracks, and the artists you first heard then. *Monthly recap* and *Yearly recap*
  open it from Listening or `⌘K`; ‹ › step between months or years; its top 50 tracks
  can be played or saved as a playlist
- The highlight around a hovered genre or Discover card no longer loses its left edge
  on the first card of a row

## 0.35.0 (2026-11-23)

- Smarter shuffle: no artist twice in a row where the list allows it (nor right after
  the track playing), and tracks you haven't heard for a while, or never, tend to come
  first; the ones heard today still come, only later on average. Uses the play history,
  so with it off shuffle only keeps artists apart

- Discover (sidebar, `⌘9`): Deezer's page for finding new music: weekly radar playlists
  (Radar Weekly, Hot New Rock, Metal Radar, ...), up-and-coming artists (Deezer Next and
  its mix, Soundcheck, Alt radar, ...), discovery mixes, *Dig deeper* and artists like the
  ones you listen to. It can be hidden in Settings → Features like the other pages
- Rows of artists like one you listen to, and Deezer's seasonal discovery mixes, are
  titled in English (they came in the account's language)

## 0.34.0 (2026-11-23)

- Deezer family plans: after logging in with the plan owner's session (or an `arl`), dust
  asks *Who's listening?* and lists the members that can be listened as. The pick is
  remembered; *Switch profile…* in the account menu changes it. dust acts as that member:
  their library, favourites and listen history, and each member keeps their own play
  history (and what counts as heard), Crate, saved queue and new-release alerts.
  Switching stops the last member's track. If Deezer doesn't confirm the switch, dust
  stays as before and says so

## 0.33.4 (2026-11-19)

- A play button on a release in an artist's discography when hovered: it plays the
  release in place of the queue

## 0.33.3 (2026-11-19)

- An AirPlay speaker lost mid-song (a Wi-Fi reconnect, a new address) is tried again
  for up to 15 seconds and playback carries on there, instead of moving to this
  computer's speakers after the first failed try

## 0.33.2 (2026-11-19)

- The buttons on an AirPlay speaker (play/pause, skip, volume) work again: since
  0.32.0 dust refused them

## 0.33.1 (2026-11-19)

- AirPlay speakers missing after sleep or a network change until dust was restarted:
  each new search now starts on the current network

## 0.33.0 (2026-11-18)

- A notification for each new track while dust is out of sight (macOS and
  Linux): Settings → Playback → Notify on track change, off by default
- Export any list (a playlist, album, Loved tracks or a list from your history) as
  CSV or M3U from its ⋯ menu, into Downloads
- Import a playlist from a file: drop it on the window or use Playlists → Import….
  Reads Spotify exports (Exportify CSV, the account data JSON), CSV, M3U and
  "Artist - Title" lines, finds each track at the source (Deezer links checked in
  one go) and lists what it couldn't; a long search can be stopped, keeping what it
  found
- A music server takes long playlists: tracks go on 100 at a time, and if some
  don't make it the message says so
- Playing a track from the history, the Crate or Listening with nothing queued
  plays it (before, nothing happened)
- A login the keychain couldn't keep says so, instead of being forgotten at the
  next start
- The lyrics toggle goes back even when the page before was turned off since

## 0.32.0 (2026-11-18)

- Logins: a keychain that can't be read for a moment no longer leads to the other
  source's login being dropped on the next save
- Crate and history: a backup is restored only once what's there now is backed up;
  plays and Crate changes made while the sync folder is out of reach are kept and
  written once it's back; settings are saved so a crash can't leave them half written
- History: a track playing when you switch source or log out is credited to the
  source it played from; logging out of the last source pauses playback
- Back and Forward skip pages turned off in Settings since
- Playlists: edits made one after another each report back; an expired session
  while editing a playlist or a like goes to the login screen
- Playback: a network drop mid-track picks the track up where it broke off
  instead of skipping to the next; unplugged headphones or a USB DAC switch to
  the output that's there now instead of stalling; files with very large audio
  blocks no longer stall; a restored queue with an unreadable track in it starts
  on the right track
- Deezer: seeking on a CDN that ignores the requested range no longer plays
  noise; an expired session or a dropped network while starting a track says
  so instead of "isn't available in your region"
- Navidrome / Subsonic: synced lyrics with an offset are timed the right way;
  plain lyrics are still found when the server's synced lyrics lookup fails
- AirPlay: speaker remote commands are taken only from a speaker dust is
  playing to; replies from a speaker are size-checked; a volume of exactly 0
  reported by a speaker is no longer taken as full volume; a setup that fails
  halfway leaves no threads behind
- While dust is minimized or hidden: the system's now playing info follows the
  track, the queue is saved, plays are kept, and sync, backups and update checks
  carry on (before, all of that waited for the window to be shown again)
- Log in with Deezer: only deezer.com's own session cookie is taken, and a login
  window that crashes says so instead of "Login window closed"
- Updates: the download goes to a new folder only you can open
- Navidrome / Subsonic: adding the same track twice in one go adds it once
- "1 track" and "an hour ago" instead of "1 tracks" and "1 hours ago"; sync times
  older than a day say "yesterday" or how many days
- Faster with a long history: Settings → Crate and history, the history panel,
  the Listening page and the command palette no longer reread files or the
  whole history on every frame; restoring a backup is quick; iCloud downloads
  are asked for off the window's thread
- Shortcuts read the way macOS writes them (⇧⌘S rather than ⌘⇧S)
- A list's header switches its buttons to icons before they run out of room
- Covers that didn't load because the network was down load once it's back,
  instead of staying blank until dust restarts

## 0.31.1 (2026-11-18)

- Listening: the cards of lists made from your history grow to fit their
  description, so it no longer runs into the track count on narrow windows

## 0.31.0 (2026-11-17)

- Nix: `flake.nix` with a dev shell (`nix develop`), an installable package (`nix run`,
  `nix profile install`, NixOS) with the desktop entry and icons, and `nix flake check`
  (run by CI); see `docs/nix.md`. New cargo feature `self-update` (on by default): without
  it dust doesn't check for updates by itself, which the flake uses

## 0.30.0 (2026-11-17)

- Crate: albums say whether they're an album, EP, single, live album or
  compilation, with how many tracks and the year, in the list and in full. Albums
  saved earlier are looked up in the background
- Sleep timer: stop at the end of the album or of the queue (even on repeat), not
  only at the end of the track; also in the command palette
- Deezer: compilations no longer show up as singles in artist discographies

## 0.29.0 (2026-11-17)

- Settings is a bigger window with sections on the left: General, Playback,
  Features, Sidebar, Crate and history, Updates, Troubleshooting; on/off settings
  are switches
- Features: turn off the Crate, the play history, lyrics or AirPlay. A part turned
  off is hidden everywhere (sidebar, panel tabs, menus, shortcuts, the command
  palette) and what it saved is kept. With the history off no plays are recorded;
  with AirPlay off dust stops looking for speakers
- Sidebar: hide any of its pages but Home and Search

- Narrow windows: with the right panel open below 1280 points wide, both side
  panels narrow to leave the page room; album, playlist and artist headers use a
  smaller cover and title and show only icons on buttons that don't fit; the Crate
  page lists entries or shows one (with *Back to the list*) instead of squeezing
  both, and its *Play the new ones* button no longer runs off the page

## 0.28.1 (2026-11-17)

- Right-click an entry in the Crate (the panel tab or the page) to mark it heard
  (or new again) or remove it

## 0.28.0 (2026-11-16)

- *Listening* page (sidebar): time listened, tracks, artists and new artists over the
  last week, month, year or all time, a chart by day or month, top artists, albums
  and tracks, the artists first heard, and this week a year ago
- The play history keeps the last 15,000 plays (was 2,000) and no longer stores
  Deezer's stream tokens, so each line is half the size; the panel lists the latest
  1,000
- *new to me only* on the Flow (Radio) panel: Flow leaves out tracks already in the
  play history (unless a whole batch is heard ones, so it never runs dry)
- A lime dot on a track's cover in *up next* marks one you've never heard
- New releases (Deezer): every 12 hours dust checks the artists you follow and the 40
  you played most in the last 90 days; their new albums, singles and EPs go in the
  Crate as new, with a toast. Settings → *New releases to the Crate*
- *Play the new ones* in the Crate (page and panel tab): the new tracks in a row,
  with three tracks of each new album and artist
- Artist pages: a *Timeline* tab in the discography, every release by year, each
  marked heard or not heard (from the play history)
- Command palette (`⌘K`, or *Commands…* in the account menu): pages, playlists,
  artists you listen to, and things to do with the track playing, Flow moods and the
  player, found by typing
- Lists made from the play history, on the Listening page and in the palette: *On
  repeat*, *Found lately*, *Not heard in a while* and *Never skipped*; they open like
  playlists, to play, queue or add to a playlist of your own

## 0.27.1 (2026-11-16)

- Right-clicking the track playing in the player bar (title, artist, cover) opens its
  menu again: add to a playlist, Crate, like, go to album or artist

## 0.27.0 (2026-11-16)

- Sync the Crate and play history between computers through a folder (iCloud Drive,
  Dropbox, Syncthing, Google Drive, OneDrive or any other): Settings → *Crate and
  history*. Each computer writes its own file there and reads all of them, and the
  section shows when it last synced and on which computers
- Daily backups of the Crate and history next to the settings (the last 14), with
  *Restore a backup…*; *Copy Crate as Markdown* and *Save Crate as JSON* export it

## 0.26.1 (2026-11-16)

- Queue panel: *save as playlist* (the whole queue) sits on its own under the tabs,
  and *clear* moved next to *NEXT UP*, the tracks it removes

## 0.26.0 (2026-11-16)

- Crate: save things to check out later (tracks, albums, artists, or a note of a name
  you heard), from any source. `⌘⇧S` saves what's playing; *Save to Crate* in track
  menus, an album's ⋯ menu and on artist pages; a *crate* tab in the panel on the
  right to save and tick off what you've heard; a Crate page in the sidebar with
  filters and each entry in detail (play, add to a playlist, search for it, a note)

## 0.25.0 (2026-11-16)

- Play history: the panel on the right has *up next* and *history*. dust keeps every
  track you hear (the last 2,000, on this computer), shown newest first by day with
  the Flow or album it came from and skips marked; click one to hear it again,
  right-click for the track menu
- Lyrics open as a page in the main area instead of a tab of the queue panel, so the
  queue can stay open beside them; Back, `Esc` or the lyrics button returns

## 0.24.0 (2026-11-16)

- Flow by genre as well as by mood: *moods / genres* next to the Flow title switches
  the chips to the genres Deezer picks for you (Rock, Metal, Jazz, ...)

## 0.23.0 (2026-11-16)

- Save the track playing to a playlist from the player bar: **+** next to the heart
  opens your playlists with a field to find one by typing (`Enter` takes the first
  match), and a right-click on the track offers *Add to playlist ›*, *Add to Loved
  tracks*, *Start track mix*, *Go to artist* and *Go to album*
- `⌘D` / `Ctrl+D` adds the track playing to the playlist you added to last, also from
  the mini player
- *Add to playlist ›* everywhere lists the playlists you used last on top (*Recent*)

## 0.22.3 (2026-11-01)

- Pick several tracks in a list: click, `⌘`-click (`Ctrl`-click), `Shift`-click for a
  range, or `⌘A` / `Ctrl+A` for all (`Esc` lets go). The right-click menu then works on
  all of them: *Remove from this playlist* on your own playlists, *Play next*, *Add to
  queue*, *Add to playlist ›*. Tracks that can't be played can be picked and removed too
- Two toasts at once no longer grow until they fill the window

## 0.22.2 (2026-10-30)

- Right-click an album's name in a track list, or an album under *More by* on an album
  page: *Play next* / *Add to queue* for the whole album. Before, nothing happened

## 0.22.1 (2026-10-29)

- Pasting into text fields works (⌘V / Ctrl+V): a Deezer link into Search, a server
  address into the Navidrome dialog

## 0.22.0 (2026-10-27)

- Messages come as toasts in the bottom right corner, above the player bar, instead of a
  line of text beside the search field: a track that can't be played, a playlist
  change, a like or follow (done, or why it didn't go through). They fade after a few
  seconds (errors stay longer), stay while the pointer is on them, and × closes them

## 0.21.0 (2026-10-26)

- Explore (sidebar, `⌘7`): Deezer's genres, moods, decades, charts and *For you*, each a
  page of new releases, playlists and top artists. Genre cards on Home open them too, and
  *see all* on a row shows the whole of it
- New releases (sidebar, `⌘8`): this week's albums, the ones from artists you listen to
  first, then by genre
- Artist mix: *Mix* on an artist's page plays songs by them and artists like them (Deezer
  and music servers)
- Track mix from any track: right-click it → *Start track mix* (Deezer)

## 0.20.1 (2026-10-23)

- Updated the UI toolkit (egui 0.37) and other libraries

## 0.20.0 (2026-10-23)

- Songs follow each other without a pause: dust opens the next track about ten seconds
  before the current one ends and plays it straight after, instead of loading it once
  the last one has finished. Endless Flow and Radio fetch their next batch ahead too
- The player bar and the Now Playing widget change to the next track when you hear it
  start; on an AirPlay speaker they used to change a few seconds early
- AirPlay speakers respond more smoothly: pausing, seeking, skipping and volume changes
  no longer hold up the player while the speaker answers (up to a couple of seconds on a
  slow network), and a dragged volume slider or the sleep timer's fade sends the
  speaker only the latest level
- Fixed: errors from a Navidrome server said "Deezer" ("Couldn't reach Deezer: ..."); they
  now name the server
- Fixed: when the network dropped, dust skipped through the queue as if the tracks
  couldn't be played. It now stops at the track with the error shown; press play to
  try again. Tracks that really can't be played are still skipped
- Fixed: if playback broke down, the controls silently did nothing; dust now says so.
  Crashes are written to the log file too (what failed, where, on which thread)
- Fixed: on this computer's speakers, the start of a track (or of the audio after a
  seek) could be cut off
- Fixed: a like that didn't go through, or your playlists failing to refresh, put the
  error in place of the track list on screen until you went to another page. Errors
  now show with what failed: a like, a playlist change or a card's play button
  briefly beside the search field, the playlists in the sidebar. Artists, Albums and
  Podcasts say when they couldn't load
- Fixed: logging out or switching source while something was still loading (your
  playlists, likes, a playlist change) could let it land afterwards, on the login
  screen or the other source; what the old source was loading is now dropped

## 0.19.1 (2026-10-23)

- Fixed: the Dark choice in Settings showed a circle instead of a moon

## 0.19.0 (2026-10-23)

- The sidebar's playlist list folds away: click *PLAYLISTS* (a chevron shows which way
  it is); dust remembers it
- Fixed: with both Deezer and a Navidrome server connected, macOS asked for keychain
  access twice at start. Both logins now live in one keychain item (moved there on the
  first start, which may ask one last time for each)

## 0.18.0 (2026-10-22)

- Navidrome (and other Subsonic / OpenSubsonic servers): play your own music in dust,
  with the same pages and design. Connect a server from the account menu (*Music from*)
  or the login screen; switch between Deezer and the server there, each with its own
  queue. Home shelves and mixes, albums, artists, playlists (with editing), search, stars
  as likes, synced lyrics and play reports; MP3, FLAC, AAC/ALAC, Ogg Vorbis and WAV play
  as they are at any sample rate, other formats are converted by the server
- Navidrome Home opens with Radio, in place of Deezer's Flow: endless random songs from
  your library, or from one of its genres
- Cover art in PNG and WebP shows too (music servers send those)

## 0.17.1 (2026-10-22)

- README screenshots show the Graphite look; `DUST_DISPLAY_NAME` hides the account name
  for screenshots
- New app icon, "Grain": a lime block breaking into grains of dust on charcoal, to match
  the Graphite look

## 0.17.0 (2026-10-22)

- New look, "Graphite": charcoal (or soft grey) with one lime accent, Space Grotesk and
  JetBrains Mono, small crisp corners and hairlines. The sidebar is a compact list
  (`dust_` wordmark, shortcut hints, playlist counts), Home greets you and opens with a
  Flow panel whose moods sit in a row, Play buttons are
  lime, and the queue and lyrics panels switch with tabs
- The player bar is one row: transport, times and progress side by side; the progress
  bar is drawn as a waveform (a pattern per track, not the real audio)
- Album pages: year, track count and length, the artist and label, compact numbered rows
  with an artist column, and the artist's other releases beside the tracks
- Artist pages: a large name over a dark band with the picture on the right, popular
  tracks next to the discography as a grid with Albums / Singles / Live tabs
- `⌘1`–`⌘6` (`Ctrl+1`–`Ctrl+6`) open Home, Loved tracks, Playlists, Albums, Artists and
  Podcasts; the sidebar shows the shortcuts
- Mini player: a borderless 480 × 72 strip with the speaker it plays on and a progress
  line along the bottom; narrower, it shows just the title, times and play (previous /
  next on hover)
- "Play on": a card per output with what kind of speaker it is (e.g. "HomePod mini ·
  AirPlay 2"); the one playing carries a volume slider
- Sleep timer: a countdown ring with the time left and the choices as buttons. A timed
  sleep now fades the music out over its last 30 seconds before pausing, and the volume
  is back for the next play

## 0.16.1 (2026-10-22)

- Fixed: keyboard shortcuts in menus showed broken symbols (⌘, ⇧). Menus now show the
  shortcut on the right, as native menus do

## 0.16.0 (2026-10-22)

- Podcasts: search finds shows; a show's page lists its episodes newest first with their
  dates, to play or queue like tracks. *Podcasts* in the sidebar shows the ones you
  follow on Deezer. Episodes aren't reported as listens and can't be liked or added to
  playlists
- Settings have their own window: open it from the account menu or with `⌘,`
  (`Ctrl+,` on Windows and Linux); `Esc` or a click outside closes it. The account menu
  keeps Settings and Log out
- New look: Figtree for text, Bricolage Grotesque for titles and IBM Plex Mono for small
  labels
- Tidier player bar: the heart sits right after the track's title, and the sleep timer and
  mini player moved into a ⋯ menu. A running sleep timer shows a stopwatch with the time
  left (click it to turn the timer off)

## 0.15.0 (2026-10-22)

- Lyrics: the speech-bubble button in the player bar opens the playing track's lyrics.
  Synced lyrics follow the song (the sung line highlighted and kept in view); click a
  line to jump to it. Songwriters and copyright are shown underneath
- Sleep timer: the moon in the player bar pauses the music after 15, 30, 45, 60 or 90
  minutes, or stops at the end of the track

## 0.14.2 (2026-10-16)

- Fixed: after the Mac's network changed while playing (e.g. the dock's Ethernet dropping
  when the screen locks), starting another playlist or track could leave an AirPlay speaker
  silent until it was picked again. dust now notices it reaches the speaker over a
  different connection and reconnects
- Fixed: reconnecting to a speaker or pausing on one reported the track to Deezer as
  skipped

## 0.14.1 (2026-10-16)

- Fixed: AirPlay speakers glitched or went silent for a while when dust was in the
  background and the Mac was busy (macOS throttled dust, which it took for idle). dust now
  tells macOS it's playing (no App Nap, no idle sleep while playing), runs its audio threads
  at high priority and, if it still falls behind, re-syncs instead of sending late audio

## 0.14.0 (2026-10-15)

- Log file for troubleshooting (account menu → Show log file): tracks opened and how long
  that took, AirPlay connections, flushes and packet stats

## 0.13.0 (2026-10-14)

- Shuffle and repeat (all / one) buttons in the player bar. Shuffle mixes the upcoming
  tracks and turning it off puts the queue back in order; both settings are remembered

## 0.12.1 (2026-10-12)

- Fixed: opening some artists (e.g. Royal Blood) crashed the app on greyscale pictures

## 0.12.0 (2026-10-12)

- Playlist management: add tracks to your playlists (right-click a track, or ⋯ → Add all
  to playlist on album and playlist pages), create playlists (empty from the sidebar's +,
  from tracks, or from the queue with Save), remove tracks from your own playlists, and
  rename or delete them

## 0.11.0 (2026-10-09)

- Home: "Mixes inspired by…": a track's mix of similar songs, starting with it; the
  daily mixes are named "Daily mix 1–5" and the monthly one "My top <month>" in English

## 0.10.3 (2026-10-08)

- Fixed: track lists twitched while hovering or scrolling them

## 0.10.2 (2026-10-08)

- Fixed: AirPlay speakers sometimes weren't found after starting dust until it was
  restarted. While no speaker (or only part of one) has been found, dust now searches
  again every few seconds

## 0.10.1 (2026-10-07)

- Fixed: the heart on a track row flickered while the pointer was over it; queue rows
  also stay highlighted over their artist names

## 0.10.0 (2026-10-07)

- Tracks that can't be played yet (e.g. an album's unreleased songs) are greyed out,
  with the date they become available on hover; Play, Shuffle and Add to queue skip
  them

## 0.9.2 (2026-10-07)

- Fixed: losing the network path to an AirPlay speaker (e.g. unplugging Ethernet so the
  Mac falls back to Wi-Fi) froze dust for up to a minute and left the speaker silent.
  dust now notices, reconnects over the current network and carries on where it was

## 0.9.1 (2026-10-07)

- Fixed: after the Mac slept, AirPlay speakers could stay missing for up to an hour.
  dust now searches again when the computer wakes, when its network changes and
  whenever you open the speaker menu

## 0.9.0 (2026-10-07)

- Back / forward between pages: ‹ › next to the search field, `⌘←` / `⌘→` (`Alt+←` /
  `Alt+→` on Windows and Linux) and the mouse's side buttons; searches come back
  with their results
- Add a whole playlist or album to the queue: *Add to queue* on its page, or
  right-click your playlists in the sidebar and on the Playlists page

## 0.8.0 (2026-10-07)

- The queue survives a restart: dust brings it back paused at the same track and
  position (and Flow keeps going if that's what was playing)

## 0.7.1 (2026-10-07)

- The search field shows when it's active: accent ring, lighter background and accent
  icon while typing, a faint ring on hover; clicking anywhere on it focuses it

## 0.7.0 (2026-10-07)

- Likes: heart tracks in any track list or in the player bar, like albums from their
  page, follow artists from theirs; synced with your Deezer account
- Albums in the sidebar: the albums you like

## 0.6.0 (2026-10-07)

- Click the track title or cover in the player bar (or the title in the mini player) to
  open its album; album names in track lists open the album too

## 0.5.1 (2026-10-07)

- Fixed: buttons that open a web page did nothing, e.g. the update button when dust
  can't install an update itself ("dust x.y.z is out") and "Update failed"

## 0.5.0 (2026-10-07)

- Paste a Deezer link into search to open it: albums, artists, playlists, tracks (opens
  their album) and share links. Handy for brand-new releases Deezer's search doesn't
  list yet

## 0.4.1 (2026-10-07)

- Fixed: dragging (or just holding) the volume slider sent the volume to AirPlay
  speakers about 60 times a second; now only real changes are sent

## 0.4.0 (2026-10-06)

- Artist pages: popular tracks, the full discography (albums, singles & EPs, live &
  compilations), playlists featuring the artist and related artists
- Click any artist name (track lists, queue, player bar, mini player, album header) to
  open their page
- Artists in the sidebar: the artists you follow on Deezer
- Search shows your own matching playlists first

## 0.3.0 (2026-10-06)

- Self-update: new releases download in the background and are checked against
  `SHA256SUMS.txt`; *Restart to update* in the sidebar swaps them in and reopens dust,
  and a downloaded update also installs when dust quits. Check automatically or from the
  account menu; `--check-update` / `--self-update` on the command line. Install 0.3.0
  by hand once; later versions arrive in the app on macOS, Windows and Linux

## 0.2.0 (2026-10-06)

- Mini player: a small always-on-top window with cover, transport and seek bar
  (player bar button, `⌘⇧M` / `Ctrl+Shift+M`)
- Fixed: volume and play/pause buttons on AirPlay speakers (e.g. Sonos) arrived about
  35 seconds late and seemed to do nothing on Macs with Docker, VPN or VM networks
- AirPlay 2: dust now reads the speaker's event channel
- Debug logs (`DUST_LOG=debug`) carry timestamps

## 0.1.0 (2026-10-06)

First release: macOS (universal), Windows x64 and Linux x86_64/ARM64.

- Deezer home page (Flow and moods, mixes, recommendations), Loved tracks, playlists,
  albums, artist top tracks, search for tracks, artists, albums and playlists
- MP3 128/320 and FLAC streaming with seeking, queue, endless Flow
- AirPlay 2 and AirPlay 1 output with discovery; speaker buttons control dust
- Media keys and the OS Now Playing widget
- Last.fm scrobbling and listening history through Deezer
- Dark and light themes, remembered speaker and volume
