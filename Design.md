# QuickAV — Design (UI/UX)

©️ 2026 Are Digranes

This document covers how the QuickAV apps look and behave: screens, layouts, navigation,
icons and words. How they are built (QuickAVKit, the API, models, tests) is in
[`Implementation.md`](Implementation.md); progress is logged in [`TODO.md`](TODO.md).

Status: **v1 — rework started 2026-12-17.** The first pass of the apps (Phase 3) works,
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
| 2026-12-05 | Q-CAP-2 | Items this device can't play are shown and marked by default; a setting can hide them. |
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

## 2. Layouts

| Layout | Where | Status |
|---|---|---|
| **A — vertical** | Phones held upright; any window taller than it is wide | ❌ (today: iPhone tab layout, §9) |
| **B — horizontal or square** | Phones held sideways, iPad, Mac, Apple TV; any window as wide as it is tall or wider | ❌ (today: sidebar layout, §9) |

- The layout follows the shape of the display or window (width ≥ height → B), not the
  device type. Turning a phone switches between A and B. ❌
- A and B show the same screens, tiles and bar items, arranged for the shape. ❌
- ❓ Q-UX-B1: Layout B in detail (tile columns, where the bar goes, tvOS focus) — to be
  described next.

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

- Layout A: full width, with a small margin on each side; one tile per row. ❌
- The icon is a large SF Symbol, centered on the rectangle. ❌
- The name sits below the rectangle, left-aligned, on one line (truncated if needed). ❌
- Nothing else on the tile: no addresses, versions or counts. ❌
- ❓ Q-UX-T1: The rectangle's colour or material, and whether tiles differ per kind
  (server, profile, category).

### 3.2 Top-right buttons

Shown on Home (and ❓ Q-UX-T2: on the other screens of the library too?).

| Button | Symbol (proposal) | Action | Status |
|---|---|---|---|
| Mute / unmute | `speaker.wave.2.fill` / `speaker.slash.fill` | Mutes or unmutes ❓ Q-UX-T3 | ❌ |
| Server | `server.rack` | Opens the server screen (§4.1) | ❌ (today: "Change Server" in Settings) |
| Profile | `person.crop.circle.fill` | Opens the profile screen (§4.2) | ❌ (today: "Switch Profile" in Settings) |

### 3.3 Words and icons

- Titles are one or two words: "Home", "Current", "Search", "Movies".
- Buttons use icons; a text label is used only where the meaning would be unclear without it.
- Empty states use an icon and at most a few words (for example a spinning indicator
  while looking for servers). ❌ (today: sentences such as "Looking for QuickAV servers…")
- Errors are short and say what to do, not why it happened. ❌

Category symbols (in use today ✅; ❓ Q-UX-T4: keep them?):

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

## 4. Getting started

The order on first start: server → profile → home. Later starts go straight to Home, on
the last server and profile. ✅ (remembered today)

If the saved server has moved to a new address, the app finds it again by its ID. If the
server is gone, the server screen shows. ✅

### 4.1 Server screen

Shown when no server is saved, when the saved one is gone, or from the server button (§3.2).

- Only the servers available now (found by Bonjour), each as a tile (§3.1) with the
  `server.rack` icon and the server's name. ❌ (today: a list with labels)
- No manual address entry, no IP addresses, no versions. ❌ (today: an address field)
- While nothing is found: an icon with an activity indicator, no sentence. ❌
- Choosing a tile connects and goes to the profile screen. ✅ (today from a list)
- ❓ Q-UX-S1: With exactly one server found and none saved, connect to it straight away,
  or always show the screen?
- ❓ Q-UX-S2: Opened from the server button: mark the current server (how?), and offer a
  way back without changing?

### 4.2 Profile screen

Shown after choosing a server, or from the profile button (§3.2).

- One tile per profile (same style as the server tiles), with a profile icon and the
  name. 🟡 (today: a grid of icons with names, and the title "Who is watching?")
- A last tile to create a profile (`plus` icon). ❌ (today: a text field and an "Add
  Profile" button)
- No greeting or question as the title. ❌
- Choosing a tile goes to Home. ✅
- ❓ Q-UX-P1: How a new profile gets its name: a short name prompt (system alert with
  one field), or something else?
- ❓ Q-UX-P2: Profile icons: one symbol for all, a symbol or colour chosen per profile, or
  the first letter of the name?
- ❓ Q-UX-P3: Renaming and deleting profiles (allowed by Q-STATE-2): from a long press or
  context menu on the tile?

## 5. Library

### 5.1 Home

```
Layout A                              [🔊] [server] [profile]
┌──────────────────────────────────────┐
│   video of what is playing (16:9)    │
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

- First tile: **Current** while something is playing, **Last** otherwise. It shows the
  video of what is playing, at full width. ❌ (today: rows "Continue Watching", "Up Next"
  and "Recently Added")
- Then one tile per category: Movies, Shows, Channels, Standalone, Music, with the
  category's icon (§3.3). ❌ (today: categories are a separate "Library" tab on iPhone
  and a sidebar elsewhere)
- No title greeting ("Hi, name"). ❌ (today: "Hi, name")
- ❓ Q-UX-H1: What "Current"/"Last" shows exactly. Is "Current" live playback continuing
  in the tile (picture in the tile when the player is closed), and "Last" a still frame or
  artwork of the last item, which plays when chosen?
- ❓ Q-UX-H2: Music in "Current": album artwork in the tile?
- ❓ Q-UX-H3: With nothing played yet (new profile): hide the tile, or show it empty?
- ❓ Q-UX-H4: "Continue Watching", "Up Next" and "Recently Added" rows: drop them, or move
  them somewhere (inside the categories, or below the tiles)?
- ❓ Q-UX-H5: Categories with nothing in them (no music, for example): hide their tiles?

### 5.2 Top-right buttons

As in §3.2: mute/unmute, server, profile. ❌

### 5.3 Bottom bar

| Item | Symbol | Shows | Status |
|---|---|---|---|
| Home | `house` | §5.1 | 🟡 (exists; content differs) |
| Current / Last | ❓ Q-UX-N1 | The playing item (or the last one) | ❌ |
| Search | `magnifyingglass` | §5.6 | ✅ |

- No "Library" tab (Home has the categories) and no "Settings" tab. ❌ (today: Home,
  Library, Settings, Search on iPhone)
- ❓ Q-UX-N2: What the Current/Last item opens: the full player, or the item's detail page?
- ❓ Q-UX-N3: Where the remaining settings go: PIN unlock, "hide what this device can't
  play" and duplicates (§5.8).

### 5.4 Category screens

Implemented in the first pass, to be redesigned. 🟡

- Movies and Standalone: a grid of posters; choosing one opens its detail page. ✅
- Shows: show → season → episodes. ✅
- Channels: channel → episodes, with a grouping filter. ✅
- Music: albums and artists; album → tracks. ✅
- Paging while scrolling; no item appears twice. ✅
- ❓ Q-UX-C1: Their new look (tiles, posters, lists) — to be designed.

### 5.5 Detail page

Implemented in the first pass, to be redesigned. 🟡

- Artwork, title, description, technical details (codec, resolution, HDR, audio). ✅
- Play, resume, start over, watched/unwatched, favourite; chapters. ✅
- A clear "can't play" state with the reason. ✅

### 5.6 Search

- Searches titles, shows, artists, albums and keywords as you type. ✅
- ❓ Q-UX-Q1: Result layout in the new design.

### 5.7 Playback

- Video: the system player, with audio and subtitle selection, chapters, Picture in
  Picture and AirPlay. On tvOS the display mode matches the video (HDR, frame rate). ✅
- The info panel (tvOS swipe down, iOS) shows the title, subtitle and description. ✅
- Resume where you left off. The position is saved every 10 s and when leaving the app.
  Playback continues after returning to the app. ✅
- Music: queue, shuffle, repeat, background audio, Now Playing and remote commands, and a
  mini player at the bottom. ✅ (❓ Q-UX-M1: does the mini player stay, or does the
  Current tile and bar item replace it?)

### 5.8 Settings (to be placed)

Today a separate tab; the new place is open (Q-UX-N3). 🟡

- PIN unlock for protected media (valid 24 h on the device). ✅
- Hide what this device can't play (Q-CAP-2). ✅
- Duplicates: show and hide them. ✅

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
  resumes. ✅ (❓ Q-UX-TS1: should it follow the new "Current/Last"?)

## 8. Feature list v1 (Q-APPLE-4, moved from `Implementation.md`)

1. Discovery; several servers remembered. ✅ (manual entry is removed by Q-UX-4 ❌)
2. Home: Continue watching, Recently added, per category. 🟡 (replaced by §5.1)
3. Category views: Movies, Shows (Show → Season → Episode), Channels (Channel → episodes,
   grouping), Standalone (flat, straight to item), Music (Album → Track; Artist view). ✅
4. Detail pages with artwork, descriptions, technical info and a clear **not playable**
   state with the reason. ✅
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
