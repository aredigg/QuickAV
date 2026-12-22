# QuickAV — Design (UI/UX)

©️ 2026 Are Digranes

This document covers how the QuickAV apps look and behave: screens, layouts, navigation,
icons and words. How they are built (QuickAVKit, the API, models, tests) is in
[`Implementation.md`](Implementation.md); progress is logged in [`TODO.md`](TODO.md).

Status: **v6 — flow, detail page and music screen answered 2026-12-19.** Next: the server work they need (`Implementation.md` Q-MEDIA-7, Q-API-9), then the apps. The first pass of the apps (Phase 3) works,
but it does not follow this design yet. Each item says how far it has come:

| Mark | Meaning |
|---|---|
| ✅ | Implemented as described here |
| 🟡 | Partly implemented, or implemented differently (the difference is noted) |
| ❌ | Not implemented yet |
| ❓ | Open question, waiting for an answer |

---

## Decisions log

UI/UX decisions. Technical decisions stay in the Decisions log of `Implementation.md`.

| Date | # | Decision |
|---|---|---|
| 2026-12-05 | Q-APPLE-4 | The v1 feature list in §8 (moved here from `Implementation.md` §6). |
| 2026-12-05 | Q-CAP-2 | Items this device can't play are shown and marked by default; a setting can hide them. **Replaced by Q-UX-15.** |
| 2026-12-06 | Q-APPLE-5 (UI part) | The UI starts from the Apple TV app's style, with system controls. |
| 2026-12-06 | Q-SHELF-1 (UI part) | tvOS Top Shelf: "Continue Watching", then "Up Next", for the profile used last (§7.3). |
| 2026-12-07 | Q-UX-1 | A major UI/UX and detail rework of the apps, after all phases of the plan are finished. Started 2026-12-17 with this document. |
| 2026-12-17 | Q-UX-2 | UI/UX lives in `Design.md`; code and models in `Implementation.md`. |
| 2026-12-17 | Q-UX-3 | One design for all clients, as cohesive as possible, in two layouts: **A** for vertical (portrait) displays, typically phones; **B** for horizontal or square displays. A phone turned sideways switches to B (§2). |
| 2026-12-17 | Q-UX-4 | Servers are found only by discovery (Bonjour). There is no manual address entry. This replaces the manual entry of Q-API-4 in the apps. |
| 2026-12-17 | Q-UX-5 | Tiles are the common element (§3): a big icon on a 16:9 rectangle, with the name below it, left-aligned. Servers, profiles and the home screen's categories all use them. |
| 2026-12-17 | Q-UX-6 | The server screen shows only the servers available now, each as a tile with its name only: no addresses, no versions (§4.1). |
| 2026-12-17 | Q-UX-7 | The profile screen shows one tile per profile, plus a tile to create one (§4.2). |
| 2026-12-17 | Q-UX-8 | Home has one tile "Current" (or "Last"), showing what plays, in video, at full width. Below it are tiles for Movies, Shows, Channels, Standalone and Music (§5.1). |
| 2026-12-17 | Q-UX-9 | The top-right corner has three buttons: mute/unmute, server and profile. The server and profile buttons open the server and profile screens. There are no greetings ("Hi, …"): the app is a tool, not a friend (§5.2). |
| 2026-12-17 | Q-UX-10 | The bottom bar has Home, Current/Last and Search. There is no Library tab, since it would be the same as Home (§5.3). |
| 2026-12-17 | Q-UX-11 | Short texts. SF Symbols are used wherever an icon can replace words (§3.3). |
| 2026-12-17 | Q-UX-12 | "Current" keeps playing in its tile when the player is closed. "Last" shows a frame at the last position, or the artwork where a frame makes no sense (music). With nothing played yet, the tile is not shown (§5.1). **Video in the tile replaced by Q-UX-48.** |
| 2026-12-17 | Q-UX-13 | Mute/unmute applies to all sound in the app. Its main use is the Current tile, mostly for music (§3.2). |
| 2026-12-17 | Q-UX-14 | The Home rows (Continue Watching, Up Next, Recently Added) are dropped for now; some may come back later. Categories with nothing in them are hidden (§5.1). |
| 2026-12-17 | Q-UX-15 | No Settings screen. PIN unlock is a top-right button, left of mute/unmute (§3.2). What this device can't play is always hidden, with no setting; this replaces Q-CAP-2 in the apps. Duplicates are a server matter (`quickav-admin`), not shown in the apps. |
| 2026-12-17 | Q-UX-16 | Profiles have an emoji as their icon. A new profile gets a random emoji, which can be tapped to choose another one with the emoji picker, and a text field for the name. Swipe to delete, long press to rename (§4.2). |
| 2026-12-17 | Q-UX-17 | The app connects automatically only to the server chosen last, never to a server just because it is the only one found. The server screen marks the current server (§4.1). |
| 2026-12-17 | Q-UX-18 | The Current/Last item in the bottom bar opens the player. The mini player is decided later (§5.3). |
| 2026-12-17 | Q-UX-19 | Top Shelf proposal: repeatedly play 15 s from the last position, silently, with the name over it. To be tried and judged by looks; may change (§7.3). |
| 2026-12-17 | Q-UX-20 | Tiles and controls look like the current system apps of each OS 27 (on Apple TV like the Computers app), with no look of our own. All tiles look the same, whatever they stand for (§3.1). |
| 2026-12-17 | Q-UX-21 | The top-right buttons are on every screen of the library. The Current/Last bar item is hidden while nothing has been played (§3.2, §5.3). |
| 2026-12-17 | Q-UX-22 | The current server is highlighted on the server screen; Back returns without changing (§4.1). |
| 2026-12-17 | Q-UX-23 | Deleting a profile needs no confirmation (the gesture is deliberate). iPhone/iPad: swipe and tap the trash can. Apple TV: from the long-press menu, next to rename. Mac: rename and delete icons at the right of the name (§4.2). |
| 2026-12-17 | Q-UX-24 | Movies: the grid stays as it is. The line below the title reads year · genre · length. Sorted by title by default, with a sort and filter control: sort by title or date, reversed; filter by genre, 4K, people and more (§5.4.1). |
| 2026-12-17 | Q-UX-25 | Shows: the same grid and card size as Movies. A show opens straight to its page: the next episode (the first not played) at the top, a long row with every episode not yet played (each with a frame 5 minutes in), and the seasons. A background image from the server, when there is one (JPEG or WebP), fills the whole background (§5.4.2). |
| 2026-12-17 | Q-UX-26 | Channels: like Shows, but without seasons; the page shows the next 10 episodes not yet played (§5.4.3). |
| 2026-12-17 | Q-UX-27 | Standalone stays as it is for now. Music and the detail page are designed later, after the groundwork for layout B (§5.4.4, §5.5). |
| 2026-12-17 | Q-UX-28 | Sort and filter choices are kept on the device. "Date" is the release date in the file's metadata. Filters: genre, 4K, HDR (includes Dolby Vision), people, unwatched, favourites, decade — kept simple (§5.4.1). |
| 2026-12-17 | Q-UX-29 | Choosing an episode in a row plays it. With everything played there is no next episode. A watched/unwatched toggle sits at the start of every show, season, channel and episode view (§5.4.2). |
| 2026-12-17 | Q-UX-30 | A season opens its full episode list; a channel has "All episodes". The sort and filter button is on the Shows and Channels grids, a season, and "All episodes". "Next" goes by episode number, then by release date when the number is missing or equal (§5.4.2, §5.4.3). |
| 2026-12-17 | Q-UX-31 | Artwork: a movie's embedded artwork is its poster. For shows, the first episode's artwork in each season is the season poster and each episode shows its own. For channels, the first episode's artwork is the channel poster. Background images are separate files beside the media (the one exception to embedded-only metadata), for shows, channels, movies and music (§3.4). |
| 2026-12-17 | Q-UX-32 | Layout B follows Apple's Computers app on Apple TV, with the same screens and flow as layout A (§2.1). |
| 2026-12-17 | Q-UX-33 | The frames ("Last", and 5 minutes into episodes) are taken by the app from the stream and cached on the device; profile emoji are stored on the server (§5.1, §4.2). |
| 2026-12-17 | Q-UX-34 | Background image names: `background.jpg`/`.webp` in a show's, channel's, album's or artist's folder; for a movie, its file name plus `.background` (`Heat (1995).background.jpg`). The import folder brings them along (§3.4). |
| 2026-12-17 | Q-UX-35 | A show's poster is the first episode's artwork: files cannot tell a season poster from episode artwork, so they are treated as the same. The category symbols stay, to be judged on screen (§3.3, §3.4). |
| 2026-12-19 | Q-UX-36 | One detail page for all video (movies, episodes, channel episodes, standalone). Layout B: artwork on the right; on the left the title, the stream tags, the season and episode title (shows) or episode title (channels), length · genre · year, the description, a large play button with the episode number beside it, then the network and the cast (§5.5). |
| 2026-12-19 | Q-UX-37 | Stream tags: one line per video and audio stream, a 4-column table for subtitles; short texts on a silver background with rounded corners, by fixed rules (§5.5.3). |
| 2026-12-19 | Q-UX-38 | Cast and crew: one horizontal table, each cell the role with the name below (§5.5.4). |
| 2026-12-19 | Q-UX-39 | Layout A detail page: artwork on top, then the same as B without description, tags, network and cast; an `i` button next to Play opens those in a view of their own (§5.5.2). |
| 2026-12-19 | Q-UX-40 | Music screen: artwork (or the track list) and the album and track information; play, pause, stop, previous/next, volume, position, `i` for the stream tags, and a button switching the artwork to the track list, which ends with the extra credits and copyright (§5.9). |
| 2026-12-19 | Q-UX-41 | The flow stays as drawn: the profile screen is always shown when no profile was chosen before, even with one profile; opening an album does not start playing it (§1.1). |
| 2026-12-19 | Q-UX-42 | Stream tags: aspect ratios outside the named ranges and widths outside the resolution ranges get no tag; numbers without units; audio codecs also `AC3` and `EAC3` (§5.5.3). |
| 2026-12-19 | Q-UX-43 | Cast: the character name as the role when the file gives one, otherwise the job (§5.5.4). |
| 2026-12-19 | Q-UX-44 | Detail page: start over, watched and favourite as icon buttons in the Play line, and the chapter list on the page (and in the player). Show, season and channel pages use the same layout for the next episode, with the show's, season's or channel's description instead of the episode's (§5.5.5). |
| 2026-12-19 | Q-UX-45 | Music: extra credits from the `involvedpeople` and `performer` tags; an album is explicit when at least one track is; shuffle and repeat stay; while music plays, Current opens the music screen (§5.9). |
| 2026-12-20 | Q-UX-46 | Music screen: the track lists from the server carry explicit, work, movement and composer, so an album loads in one request; before anything of an album plays, the screen shows its first track (or the one opened) and Play starts there; the mini player is removed (Current and Home's Current tile lead back to the music screen); volume as in Apple's Music and TV apps: the system's slider on iPhone and iPad, the app's own on the Mac, none on Apple TV (§5.9). |
| 2026-12-20 | Q-UX-47 | Episodes are written out, never `S2 E4` or `#12`: `Season 2 · Episode 4` for shows and `Episode 12` for channels on cards and rows; only `Episode 4` beside Play (§5.4.2, §5.5.1). |
| 2026-12-22 | Q-UX-48 | Closing the video player stops the video, also while it plays, with the position saved, on every device (Apple TV too). A video no longer goes on in Home's Current tile; Current is only music (§5.1, §5.3, §5.7). Replaces the video part of Q-UX-12 and the decision of 2026-12-20. |

---

## 1. Principles

- **Quick and easy.** As few screens, choices and words as possible. Defaults over settings.
- **One design.** All clients follow the same screens and tiles. Platforms differ only
  where their input requires it: touch, pointer, or the Siri Remote's focus.
- **Icons before words.** SF Symbols, with a label only where an icon alone would be
  unclear. No long explanations on screen.
- **Not chatty.** No greetings, no "Who is watching?", no exclamation marks.
- **Discovery only.** The app finds servers by itself; the user never types an address.
- **System controls.** The native player, system menus, alerts and fonts (Dynamic Type),
  so the apps behave like the rest of the platform.

### 1.1 Flow

From start to Home. The app connects by itself only to the server chosen last (Q-UX-17).

```mermaid
flowchart TD
    start(["App starts"]) --> saved{"Server chosen<br/>before?"}
    saved -- yes --> reach{"Answers<br/>within 5 s?"}
    saved -- no --> servers["Server screen<br/>tiles of found servers"]
    reach -- no --> lookup{"Found again<br/>by its ID?"}
    lookup -- no --> servers
    reach -- yes --> prof{"Profile chosen<br/>before?"}
    lookup -- yes --> prof
    servers -- "tap a server" --> profiles["Profile screen<br/>emoji tiles, + new"]
    prof -- no --> profiles
    prof -- yes --> home(["Home"])
    profiles -- "tap or create" --> home
```

From Home to playback. Dotted lines start in the bottom bar; the top-right buttons (§3.2)
lead from any screen to the server and profile screens and the PIN pad.

```mermaid
flowchart TD
    home["Home<br/>Current/Last + category tiles"]
    home -- "Current / Last" --> player[["Player"]]
    home -- "Movies / Standalone" --> grid["Grid"]
    grid -- "tap an item" --> detail["Detail page"]
    detail -- "Play" --> player
    home -- Shows --> shgrid["Shows grid"]
    shgrid -- "tap a show" --> showpage["Show page<br/>next episode, unplayed row, seasons"]
    showpage -- "Play / tap in row" --> player
    showpage -- "tap a season" --> season["Season list"]
    season -- "tap an episode" --> player
    home -- Channels --> cgrid["Channels grid"]
    cgrid -- "tap a channel" --> chpage["Channel page<br/>next episode, next 10"]
    chpage -- "Play / tap in row" --> player
    chpage -- "All episodes" --> allep["All episodes"]
    allep -- "tap an episode" --> player
    home -- Music --> mugrid["Music grid"]
    mugrid -- "tap an album" --> music[["Music screen<br/>album + playback"]]
    search["Search<br/>(bottom bar)"] -. "movie / standalone" .-> detail
    search -. "show / channel" .-> showpage
    search -. "album / track" .-> music
```

Taps from Home to playing:

| To play | Taps | Path |
|---|---|---|
| What played last | 1 | Current/Last (tile or bar) |
| A movie or standalone | 3 | category → poster → Play |
| A show's next episode | 3 | Shows → show → Play (or the first in the row) |
| A particular episode | 3–4 | Shows → show → episode in the row, or → season → episode |
| A channel's next episode | 3 | Channels → channel → Play |
| An album | 3 | Music → album → a track |

On the first start: server → profile (choose, or create: emoji and name) → Home.

- The profile screen always shows when no profile was chosen before, also with a single
  profile, and opening an album does not start playing it (Q-UX-41).

## 2. Layouts

| Layout | Where | Status |
|---|---|---|
| **A — vertical** | Phones held upright; any window taller than it is wide | ✅ |
| **B — horizontal or square** | Phones held sideways, iPad, Mac, Apple TV; any window as wide as it is tall or wider | 🟡 first version, to be judged with real files (§2.1) |

- The layout follows the shape of the display or window (width ≥ height → B), not the
  device type. Turning a phone switches between A and B. ✅ (measured at the root of the
  window and passed to every screen)
- A and B show the same screens, tiles and bar items, arranged for the shape. ✅

### 2.1 Layout B (Q-UX-32)

The model is Apple's **Computers** app on Apple TV (the system's own look on each OS 27),
with the same screens and the same flow as layout A: server → profile → Home → category →
show/channel page → player. 🟡 (first version, 2026-12-20)

- **Bar:** Home, Current/Last and Search as tabs at the top (Apple TV, iPad, a phone held
  sideways); on the Mac in the window's toolbar. The top-right buttons (§3.2) stay at the
  right of the same bar. 🟡 The system's tab bar: at the top on iPad and Apple TV; a phone
  held sideways keeps it at the bottom (the system decides).
- **Tiles:** in a grid instead of one per row. The server, profile and category tiles keep
  16:9 and their size steps down as the width grows: 2 columns on a phone held sideways, 3
  on iPad and Mac, 4 to 5 on Apple TV. ✅ (4 on Apple TV). The profile grid cannot be
  swiped, so Delete is in the long-press menu on iPhone and iPad in layout B.
- **Home:** the Current/Last tile is a wide band across the top (the playback, frame or
  artwork, with the name over its lower-left corner), and the category tiles one row
  below it. ✅
- **Grids** (Movies, Shows, Channels, Standalone): as many poster columns as fit, with the
  title and the year · genre · length line below each. ✅
- **Show and channel pages:** the background image fills the whole screen; the next
  episode sits on the left over it, with play and the watched toggle; below, the row of
  unplayed episodes scrolls sideways, then the seasons (or "All episodes"). ✅ The next
  episode uses the detail page's layout B (§5.5.1): its text on the left, its artwork on
  the right.
- **Apple TV:** focus moves between tiles and rows; the focused tile lifts (the system's
  card effect). Long press opens the menus (rename, delete).
- **Mac:** pointer hover highlights a tile; icons at the right of names where Apple TV
  uses a long press. 🟡 (icons ✅; hover highlight ❌)
- ❓ Q-UX-B2: To be judged on screen once built; column counts and sizes are first
  proposals.

## 3. Common elements

### 3.1 Tile

The building block for servers, profiles and categories.

```
┌──────────────────────────────────────┐
│                                      │
│              ( icon )                │   16:9 rectangle, rounded corners
│                                      │
└──────────────────────────────────────┘
Name                                        left-aligned, below the rectangle
```

- Layout A: full width, with a small margin on each side; one tile per row. ✅
- The icon is a large SF Symbol, centered on the rectangle. ✅
- The name sits below the rectangle, left-aligned, on one line (truncated if needed). ✅
- Nothing else on the tile: no addresses, versions or counts. ✅
- The look is the system's own in OS 27, like its current apps (on Apple TV, the Computers
  app): its materials, corners, focus and hover effects. All kinds of tile look the same
  (Q-UX-20). ❌

### 3.2 Top-right buttons

Shown on every screen of the library (Q-UX-21). From left to right:

| Button | Symbol (proposal) | Action | Status |
|---|---|---|---|
| PIN unlock | `lock.fill` / `lock.open.fill` | Asks for the PIN (number pad), unlocking protected media for 24 h on this device. Shown only when the server has a PIN (Q-UX-15) | ✅ |
| Mute / unmute | `speaker.wave.2.fill` / `speaker.slash.fill` | Mutes or unmutes all sound in the app, mainly the Current tile (Q-UX-13) | ✅ (music and video players) |
| Server | `server.rack` | Opens the server screen (§4.1) | ✅ |
| Profile | `person.crop.circle.fill` | Opens the profile screen (§4.2); shows the profile's emoji once one is chosen | ✅ |

### 3.3 Words and icons

- Titles are one or two words: "Home", "Current", "Search", "Movies".
- Buttons use icons; a text label is used only where the meaning would be unclear without it.
- Empty states use an icon and at most a few words (for example a spinning indicator
  while looking for servers). ❌ (today: sentences such as "Looking for QuickAV servers…")
- Errors are short and say what to do, not why it happened. ❌

Category symbols (in use today ✅; kept, to be judged on screen, Q-UX-35):

| Category | SF Symbol |
|---|---|
| Home | `house` |
| Movies | `film` |
| Shows | `tv` |
| Channels | `play.rectangle.on.rectangle` |
| Standalone | `video` |
| Music | `music.note` |
| Search | `magnifyingglass` |
| Server | `server.rack` |
| Profile | `person.crop.circle.fill` |

### 3.4 Artwork (Q-UX-31)

| Where | Poster (embedded artwork) | Background image (file) |
|---|---|---|
| Movie | The movie's artwork | `<movie name>.background.jpg`/`.webp` beside the movie |
| Show | The first episode's artwork (Q-UX-35) | `background.jpg`/`.webp` in the show's folder |
| Season | The first episode's artwork in the season | (the show's) |
| Episode | Its own artwork, plus the frame 5 minutes in for rows | (the show's) |
| Channel | The first episode's artwork | `background.jpg`/`.webp` in the channel's folder |
| Music | The album's artwork (as today) | `background.jpg`/`.webp` in the album's folder; in the artist's folder for the artist |

- Background images are JPEG or WebP files beside the media: the one exception to
  embedded-only metadata (Q-MEDIA-2c in `Implementation.md`). The server finds them when
  asked and serves them; nothing else beside the media is read. ✅ (server; the apps ❌)
- Artwork in files cannot say whether it is a season poster or an episode picture, so the
  first episode's artwork serves as both (Q-UX-35).
- The import folder brings background images along (Q-UX-34, Q-IMP-6 in
  `Implementation.md`): an image named after a media file
  (`<name>.background.jpg`/`.webp`) goes where that file goes; a `background.jpg`/`.webp`
  in a folder inside `Import` goes to the show, channel or album that the media in the same
  folder is sorted into. Other images are deleted like any other file that is not MP4. ✅

## 4. Getting started

The order on first start: server → profile → home. Later starts go straight to Home, on
the last server and profile. ✅ (remembered today)

If the saved server has moved to a new address, the app finds it again by its ID. If the
server is gone, the server screen shows. ✅

### 4.1 Server screen

Shown when no server is saved, when the saved one is gone, or from the server button (§3.2).

- Only the servers available now (found by Bonjour), each as a tile (§3.1) with the
  `server.rack` icon and the server's name. ✅
- No manual address entry, no IP addresses, no versions. ✅
- While nothing is found: an icon with an activity indicator, no sentence. ✅
- Choosing a tile connects and goes to the profile screen; a server used before brings
  back the profile chosen on it. ✅
- The app connects by itself only to the server chosen last; a single server found is
  still shown for choosing (Q-UX-17). ✅
- Opened from the server button, the current server's tile is highlighted, and Back
  returns without changing (Q-UX-22). ✅

### 4.2 Profile screen

Shown after choosing a server, or from the profile button (§3.2).

- One tile per profile (same style as the server tiles), with the profile's emoji as the
  icon and the name below (Q-UX-16). ✅
- A last tile to create a profile: a random emoji on the tile, tapped to choose another
  with the emoji picker, and a text field for the name below it. ✅ The picker is the
  app's own grid on every platform (the server's 32 random emoji first, then more), since
  apps cannot open a system emoji picker on iPhone, iPad or Apple TV (decided 2026-12-19).
- Delete without confirmation, rename by long press (Q-UX-23); renaming is a system alert
  with a text field (decided 2026-12-19): ✅ (Apple TV and Mac built, not yet tried)
  - iPhone and iPad: swipe the tile and tap the trash can; long press to rename.
  - Apple TV: long press opens a menu with Rename and Delete.
  - Mac: rename (`pencil`) and delete (`trash`) icons at the right of the name.
- An existing profile's emoji is changed from the same places: "Change Emoji" in the
  long-press menu (iPhone, iPad, Apple TV), a `face.smiling` icon on the Mac; it opens the
  same grid (decided 2026-12-20). ✅
- No greeting or question as the title. ✅
- Choosing a tile goes to Home. ✅
- The emoji is stored with the profile on the server, so every device shows the same one;
  existing profiles get a random one (Q-UX-33, Q-STATE-3 in `Implementation.md`). ✅

## 5. Library

### 5.1 Home

```
Layout A                              [🔊] [server] [profile]
┌──────────────────────────────────────┐
│  what is playing, or the last item   │
└──────────────────────────────────────┘
Current
┌──────────────────────────────────────┐
│               🎞                     │
└──────────────────────────────────────┘
Movies
  … Shows, Channels, Standalone, Music
─────────────────────────────────────────
   Home        Current        Search          bottom bar
```

- First tile (Q-UX-12, Q-UX-48): ✅
  - **Current** while music plays: its artwork, at full width. The mute button (§3.2)
    silences it. A video is never Current here: closing the player stops it, also while
    it plays, with the position saved, and the tile shows Last (Q-UX-48, decided
    2026-12-22). One thing plays at a time: starting a video ends music.
  - **Last** when nothing plays: a frame at the last position of the last item, or its
    artwork where a frame makes no sense (music, audio only). Choosing it plays from there.
  - Not shown when the profile has played nothing yet.
- Then one tile per category: Movies, Shows, Channels, Standalone, Music, with the
  category's icon (§3.3). Categories with nothing in them are hidden (Q-UX-14). ✅
- No rows: Continue Watching, Up Next and Recently Added are dropped for now; some may
  return later (Q-UX-14). ✅ (the app still loads them for the Apple TV Top Shelf)
- No title greeting ("Hi, name"). ✅
- The frame for "Last" is taken by the app from the stream at the saved position (no
  server change, no transcoding) and kept on the device (Q-UX-33). ✅ (one frame per
  item, in the caches folder; a new position replaces it)

### 5.2 Top-right buttons

As in §3.2: mute/unmute, server, profile. ✅

### 5.3 Bottom bar

| Item | Symbol | Shows | Status |
|---|---|---|---|
| Home | `house` | §5.1 | ✅ |
| Current / Last | `play.circle` (to be tried and judged) | Opens the player with the playing (or last) item (Q-UX-18) | 🟡 (Last: the most recent in Continue Watching, opened and played (on Apple TV only opened: moving the focus over a tab chooses it); Current: while music plays, the music screen, §5.9) |
| Search | `magnifyingglass` | §5.6 | ✅ |

- No "Library" tab (Home has the categories) and no "Settings" tab. ✅ (all devices; on
  iPad and Apple TV the system shows the same tabs at the top)
- Like the Current tile, the item is hidden while nothing has been played (Q-UX-21). ✅

### 5.4 Category screens

Paging while scrolling; no item appears twice. ✅ Items this device can't play are not
listed (Q-UX-15). 🟡 (items ✅; a show or channel whose episodes are all unplayable is
still listed, with nothing playable on its page)

#### 5.4.1 Movies (Q-UX-24)

- A grid of 16:9 posters, as today; choosing one opens its detail page. ✅
- Below the poster: the title, then **year · genre · length** (for example
  `2019 · Drama · 2 h 12 min`). ✅
- Sorted by title by default (using the sort title where the file has one). ✅ (the
  server already lists categories by their sort key)
- A sort and filter button (`line.3.horizontal.decrease.circle`) next to the top-right
  buttons opens a system menu (Q-UX-28): ✅ (episode lists offer "Episode", their own
  order, before Title and Date; filters without values in the list are left out)
  - Sort: Title, Date (the release date in the file's metadata); Reverse.
  - Filter: Genre (the genres in the library), 4K, HDR (includes Dolby Vision), People,
    Unwatched, Favourites, Decade.
  - The button is filled while a filter is on. Choices are kept per category on the
    device.
- People (cast, directors, writers) come from the file's `iTunMOVI` tag, read by the
  server when it scans a file (Q-MEDIA-6 in `Implementation.md`); the detail page will
  show them too. ✅ (read, and used by the People filter; the detail page shows them in
  apps step 6)

#### 5.4.2 Shows (Q-UX-25)

- A grid with the same cards as Movies (not bigger): the show's artwork, its name, and
  below it the year · genre. ✅
- Choosing a show opens the **show page** straight away: ✅
  1. A **watched/unwatched toggle** at the start (`checkmark.circle` /
     `checkmark.circle.fill`), marking the whole show (Q-UX-29). The same toggle starts
     every season, channel and episode list and marks what that view lists: filled when
     everything listed is watched; it marks everything listed watched, or unwatched when
     all are watched already; with a filter on, only what the filter lists (decided
     2026-12-20). One request marks them all (`POST /profiles/{id}/state`).
  2. **Next episode**: the first not yet played, by episode number, then release date when
     the number is missing or equal (Q-UX-30). Large, with play (resume if started). Not
     shown when everything has been played.
  3. One long horizontal row with every episode not yet played, in order (across seasons),
     as in the Apple TV app: each with a frame 5 minutes in (the middle for episodes under
     10 minutes), the episode written out (`Season 2 · Episode 4`), title and length, and a progress bar if
     started. Choosing one plays it (Q-UX-29).
  4. The seasons, as posters (§3.4); a season opens its full episode list, with the sort
     and filter button.
  - The background image (§3.4) fills the whole background behind the page (dimmed under
    the text); without one, the system background. (Not yet seen with a real image.)
- The Shows grid has the sort and filter button too (§5.4.1).

#### 5.4.3 Channels (Q-UX-26)

- A grid like Shows, with the sort and filter button. ✅
- The channel page is like the show page without seasons: the watched toggle, the next
  episode, then a row with the next 10 episodes not yet played. ✅
- **All episodes** below the row opens the full list, with the sort and filter button
  (the grouping becomes a filter there). ✅
- Order of "next": episode number, then release date (Q-UX-30).

#### 5.4.4 Standalone and Music (Q-UX-27)

- Standalone: a grid of posters as today, straight to the item. ✅ (Unchanged for now.)
- Music: albums and artists as today ✅; an album opens the music screen (§5.9). ❌

### 5.5 Detail page (Q-UX-36)

One page for every video: movies, standalone, episodes of shows and channels. ✅ (layouts A and B)

#### 5.5.1 Layout B

✅ (first version; the info button is left out, everything is on the page)

```
Title                                         ┌─────────────────────┐
[Cinema] [4K] [24] [Dolby Vision] [HEVC]      │                     │
[English 🇺🇸] [6] [48] [24] [Dolby Atmos] [AAC] │       artwork       │
Season 2 · Episode title                      │                     │
2 h 12 min · Drama · 2019                     │                     │
Description …                                 └─────────────────────┘
[ ▶ Play ]  Episode 4
Network
Director   Cast       Cast       Screenwriter   →
Name       Name       Name       Name
```

On the left, from the top:

1. The title: the movie's, standalone item's, show's or channel's.
2. The stream tags (§5.5.3): one line for each video and audio stream, then the subtitle table.
3. Shows: the season and the episode title (`Season 2 · Episode title`). Channels: the
   episode title.
4. Length · genre · year.
5. The description.
6. A properly sized Play button (resumes where it stopped), with the episode number beside
   it where there is one (`Episode 4`; the season is on the line above) (Q-UX-47).
7. The network (TV network or publisher).
8. The cast and crew (§5.5.4).

On the right: the artwork (§3.4). A background image fills the page behind it when there is one.

#### 5.5.2 Layout A (Q-UX-39)

- Artwork on top, full width.
- Below it: the title; the season and episode title (shows) or episode title (channels);
  length · genre · year; Play with the episode number.
- An `i` button (`info.circle`) next to Play opens a view of its own with the description,
  the stream tags, the network and the cast. ✅ It is a sheet (decided 2026-12-20), at
  half height on iPhone and pulled up for more.
- The chapters follow the Play line (§5.5.5). ✅

#### 5.5.3 Stream tags (Q-UX-37)

Short texts, each on a silver background with rounded corners, in the system's style. Each
tag appears only when the file says it; missing values are left out. ✅ (a line wraps when
wider than the page)

| Line | Tags, in order |
|---|---|
| Each video stream | AR · Res · FR · HDR · grp · Codec · Rt |
| Each audio stream | Lang · Ch · SR · BIT · Spec · Codec |
| Subtitles | Lang, as a table with 4 columns |

| Tag | Text |
|---|---|
| **AR** (aspect ratio; display shape, width ÷ height) | taller than wide `Vertical`; 1:1 `Square`; 1.7–1.8 `Widescreen`; 1.8–2.0 `Cinema`; 2.0 and wider `Wide Cinema` (each range includes its lower bound); anything else (e.g. 4:3) no tag |
| **Res** (by width; by height when vertical; lower bound included) | 7500–9000 `8K`; 6000–7500 `6K`; 4500–6000 `5K`; 3500–4500 `4K`; 2000–3500 `2K`; 1500–2000 `HD`; 500–1500 `SD`; outside these no tag |
| **FR** | frame rate rounded to a whole number (`24`, `25`, `30`, `60`) |
| **HDR** | the kind spelled out: `HDR10`, `HDR10+`, `HLG`, `Dolby Vision` |
| **grp** | the text of the grouping tag (`©grp`) |
| **Codec** | video `AVC`, `HEVC`, `AV1`; audio `AAC`, `ALAC`, `AC3`, `EAC3` |
| **Rt** | `Explicit` when the item is explicit, or the specific advisory/rating when the file gives one (`PG-13`) |
| **Lang** | the language name spelled out in the device's language (`English`), with the country's flag at the end when the file gives a country (`English 🇺🇸`) |
| **Ch** | the number of channels |
| **SR** | sample rate in kHz: `32`, `44.1`, `48`, `88.2`, `96`, `192`; others as a whole number |
| **BIT** | bits per sample per channel: `12`, `16`, `20`, `24`, `32` |
| **Spec** | special encoding, such as `Dolby Atmos` |

- Numbers stand without units (`6`, `48`, `24`) (Q-UX-42).
- Rt when a file is both explicit and rated: the rating is shown (`R`).
- The server works all of these out (`tags` in `GET /items/{id}`, Q-API-9); the apps
  spell out the language and map the codes to their texts. ✅ (server)
- From the server (Q-MEDIA-7, Q-API-9 in `Implementation.md`): the country from the
  stream's extended language (`elng`, e.g. `en-US`); audio bit depth (ALAC; AAC has none,
  so BIT is left out); the content rating (`iTunEXTC`); `Dolby Atmos` for E-AC-3 with
  Atmos (already detected).

#### 5.5.4 Cast and crew (Q-UX-38)

- One horizontal table across the page (scrolling sideways when it is wider), one cell
  per person: the role on top, the name below. ✅ (not yet seen with a real file)
- From the `iTunMOVI` tag (Q-MEDIA-6): cast, directors, co-directors, producers and
  screenwriters.
- The role is the character name when the file gives one, otherwise the job (`Director`,
  `Producer`, `Screenwriter`, `Cast`) (Q-UX-43).

#### 5.5.5 Actions, chapters, show pages (Q-UX-44)

- In the Play line, after Play and the episode number: start over
  (`arrow.counterclockwise`, when started), watched (`checkmark.circle` /
  `checkmark.circle.fill`) and favourite (`heart` / `heart.fill`). ✅ Layout A adds the
  info button (§5.5.2) at the end.
- The chapter list on the page (a row of chapter titles with their start times; choosing
  one plays from there), and in the player as today. ✅
- "Can't play" with the reason, rare once unplayable items are hidden (Q-UX-15); kept for
  links and Top Shelf. ✅
- Show, season and channel pages (§5.4.2, §5.4.3) use this same layout for the next
  episode at the top, with the show's, season's or channel's description instead of the
  episode's; the unplayed row and the seasons (or All episodes) follow below. ✅ (show and
  channel pages; the season list is a grid, §5.4.2)
- An open page follows state changes made on other devices while it shows (decided
  2026-12-20 with the detail page). ✅

### 5.6 Search

- Searches titles, shows, artists, albums and keywords as you type. ✅
- ❓ Q-UX-Q1: Result layout in the new design.

### 5.7 Playback

- Video: the system player, with audio and subtitle selection, chapters, Picture in
  Picture and AirPlay. On tvOS the display mode matches the video (HDR, frame rate). ✅
- The info panel (tvOS swipe down, iOS) shows the title, subtitle and description. ✅
- Resume where you left off. The position is saved every 10 s and when leaving the app.
  Playback continues after returning to the app. ✅
- Closing the player stops the video, also while it plays, with the position saved
  (Q-UX-48). ✅
- Music: queue, shuffle, repeat, background audio, Now Playing and remote commands, and a
  music screen (§5.9). ✅ The mini player is removed (Q-UX-46).

### 5.8 Settings (removed)

There is no Settings screen (Q-UX-15). ✅

- PIN unlock: a top-right button (§3.2) with a PIN pad. ✅
- What this device can't play: always hidden, no setting. ✅ (shows and channels whose
  episodes are all unplayable are still listed; their episode lists are empty)
- Duplicates: handled on the server with `quickav-admin`; not in the apps. ✅
- Server and profile: the top-right buttons (§3.2). ✅

### 5.9 Music screen (Q-UX-40)

The album and what plays from it, with the system's Now Playing as before. ✅ (layouts A
and B)

- An album opens this screen without playing (Q-UX-41). Until a track of it plays, the
  lines show the first track (or the track opened from a link or search) and Play starts
  there (Q-UX-46). ✅
- The mini player is removed; while music plays, Current and Home's Current tile lead
  here (Q-UX-46). ✅

#### 5.9.1 Layout B

✅ (first version; the track list takes the artwork's place on the left)

Artwork on the left. On the right:

1. Album name, with the `Explicit` tag (§5.5.3 style) at the end when it applies.
2. Album artist.
3. Album length · genre · year.
4. (space)
5. Disc number (`Disc 2`), when the album has more than one.
6. Grouping or work name.
7. Track number (and movement number), song title or movement name, with `Explicit` when it applies.
8. Artist, and composer.
9. Length · genre · year (of the track).

#### 5.9.2 Layout A

Artwork on top; below it lines 5–9 (no album information); the album's name is the
screen's title. ✅

#### 5.9.3 Controls

- Play, pause, stop, previous, next. ✅
- Volume, and a position slider. ✅ (Apple TV: no volume; the TV and remote handle it, and
  the position is a bar.) As in Apple's apps: the system's volume slider on iPhone and
  iPad, the app's own volume on the Mac (Q-UX-46).
- `i` (`info.circle`): the stream tags (§5.5.3) of the playing track. ✅ (in a sheet)
- A button (`list.bullet`) that switches the artwork to the track list, and back. ✅

#### 5.9.4 Track list

- Each track: number, song or movement name (with `Explicit`), length; the playing one
  marked (`speaker.wave.2.fill`). ✅ Choosing one plays the album from there.
- Headings where they apply: disc number, then grouping or work. ✅
- At the end: the extra credits and the copyright, when the files have them. ✅ (those of
  the track shown; not yet seen with a real file)
- The extra credits come from the `involvedpeople` and `performer` tags (Q-UX-45).
- The album is `Explicit` when at least one track is.
- Shuffle (`shuffle`) and repeat (`repeat` / `repeat.1`) stay, by the controls. ✅ Both
  are kept from album to album; shuffle keeps the playing track and mixes the rest.
- While music plays, the Current tile and bar item open this screen instead of the video
  player. ✅
- From the server (Q-MEDIA-7): work and movement (`©wrk`, `©mvn`, `©mvi`, `©mvc`, `shwm`),
  `involvedpeople`, `performer`, audio bit depth. In track lists: explicit, work, movement
  name, number and count, "show work and movement", and composer (schema version 8,
  Q-UX-46). ✅

## 6. Live behaviour

- New, changed and removed items appear without a refresh (server push). ✅
- After sleep or a return to the app, everything is reloaded and missed changes are
  replayed. ✅

## 7. Platform notes

### 7.1 iPhone

- Layout A upright, B sideways. ❌

### 7.2 iPad and Mac

- Layout B. A narrow Mac window, taller than it is wide, uses A. ❌

### 7.3 Apple TV

- Layout B with focus navigation. ❌
- Top Shelf (Q-SHELF-1): "Continue Watching", then "Up Next" for the profile used last.
  Locked media never appears there. Choosing a tile opens the details, and playing from it
  resumes. ✅
- Proposal (Q-UX-19): the last item plays silently, 15 s from the last position, again and
  again, with its name over it. To be tried on a device and judged by its looks. ❌
- ❓ Q-UX-TS2 (technical): tvOS plays Top Shelf preview videos from their start. Starting
  15 s from the last position needs either a short clip from the server (cut without
  re-encoding, so within "no transcoding") or a shelf that plays the stream itself;
  to be checked before building.

## 8. Feature list v1 (Q-APPLE-4, moved from `Implementation.md`)

1. Discovery; several servers remembered. Manual entry is removed (Q-UX-4). ✅
2. Home: Continue watching, Recently added, per category. 🟡 (replaced by §5.1; the rows
   are dropped for now, Q-UX-14)
3. Category views: Movies, Shows (Show → Season → Episode), Channels (Channel → episodes,
   grouping), Standalone (flat, straight to item), Music (Album → Track; Artist view). ✅
4. Detail pages with artwork, descriptions, technical info and a clear **not playable**
   state with the reason. ✅ (unplayable items are hidden in lists, Q-UX-15)
5. Search (title, show, artist, album, keywords). ✅
6. Playback: native player, audio and subtitle track selection, chapters, HDR/Dolby Vision
   with display-mode matching on tvOS, frame-rate matching. ✅
7. Resume position, watched/unwatched, "up next" episode, stored per profile on the
   server. ✅
8. Music: album playback, queue, shuffle/repeat, background audio, Now Playing and remote
   commands (lock screen, Control Center, Siri Remote). ✅
9. Picture in Picture (iOS/iPadOS/macOS), AirPlay from iOS/macOS. ✅
10. tvOS Top Shelf (continue watching, up next). ✅
11. Live updates from the server push channel. ✅

## 9. The first pass (today, being replaced)

For reference while reworking:

- **Server picker**: a form listing the found servers, plus an address field.
- **Profile picker**: "Who is watching?" with a grid of person icons, plus a text field to add one.
- **iPhone**: four tabs: Home, Library (a list of categories), Settings, Search.
- **iPad, Mac, Apple TV**: a sidebar (top tabs on tvOS) with Home, one tab per category,
  Settings, Search.
- **Home**: titled "Hi, name"; rows Continue Watching, Up Next, Recently Added.
- **Settings**: server name, address and version; change server; switch profile; PIN;
  hide unplayable; duplicates.
