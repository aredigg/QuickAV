# QuickAV — Design (UI/UX)

©️ 2026 Are Digranes

This document covers how the QuickAV apps look and behave: screens, layouts, navigation,
icons and words. How they are built (QuickAVKit, the API, models, tests) is in
[`Implementation.md`](Implementation.md); progress is logged in [`TODO.md`](TODO.md).

Status: **v2 — layout A answered 2026-12-17** (layout B next). The first pass of the apps (Phase 3) works,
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
| 2026-12-17 | Q-UX-12 | "Current" keeps playing in its tile when the player is closed. "Last" shows a frame at the last position, or the artwork where a frame makes no sense (music). With nothing played yet, the tile is not shown (§5.1). |
| 2026-12-17 | Q-UX-13 | Mute/unmute applies to all sound in the app. Its main use is the Current tile, mostly for music (§3.2). |
| 2026-12-17 | Q-UX-14 | The Home rows (Continue Watching, Up Next, Recently Added) are dropped for now; some may come back later. Categories with nothing in them are hidden (§5.1). |
| 2026-12-17 | Q-UX-15 | No Settings screen. PIN unlock is a top-right button, left of mute/unmute (§3.2). What this device can't play is always hidden, with no setting; this replaces Q-CAP-2 in the apps. Duplicates are a server matter (`quickav-admin`), not shown in the apps. |
| 2026-12-17 | Q-UX-16 | Profiles have an emoji as their icon. A new profile gets a random emoji, which can be tapped to choose another one with the emoji picker, and a text field for the name. Swipe to delete, long press to rename (§4.2). |
| 2026-12-17 | Q-UX-17 | The app connects automatically only to the server chosen last, never to a server just because it is the only one found. The server screen marks the current server (§4.1). |
| 2026-12-17 | Q-UX-18 | The Current/Last item in the bottom bar opens the player. The mini player is decided later (§5.3). |
| 2026-12-17 | Q-UX-19 | Top Shelf proposal: repeatedly play 15 s from the last position, silently, with the name over it. To be tried and judged by looks; may change (§7.3). |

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

Shown on Home (and ❓ Q-UX-T2: on the other screens of the library too?). From left to right:

| Button | Symbol (proposal) | Action | Status |
|---|---|---|---|
| PIN unlock | `lock.fill` / `lock.open.fill` | Asks for the PIN (number pad), unlocking protected media for 24 h on this device. Shown only when the server has a PIN (Q-UX-15) | ❌ (today: in Settings) |
| Mute / unmute | `speaker.wave.2.fill` / `speaker.slash.fill` | Mutes or unmutes all sound in the app, mainly the Current tile (Q-UX-13) | ❌ |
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
- The app connects by itself only to the server chosen last; a single server found is
  still shown for choosing (Q-UX-17). ✅
- Opened from the server button, the current server is marked. ❌
- ❓ Q-UX-S2: How it is marked (a `checkmark.circle.fill` on the tile, or a highlighted
  border), and the way back without changing (Back, or tapping the current one).

### 4.2 Profile screen

Shown after choosing a server, or from the profile button (§3.2).

- One tile per profile (same style as the server tiles), with the profile's emoji as the
  icon and the name below (Q-UX-16). 🟡 (today: a grid of person icons with names, and
  the title "Who is watching?")
- A last tile to create a profile: a random emoji on the tile, tapped to choose another
  with the emoji picker, and a text field for the name below it. ❌ (today: a text field
  and an "Add Profile" button)
- Swipe a tile to delete the profile (with a confirmation ❓ Q-UX-P4); long press to
  rename it. ❌
- No greeting or question as the title. ❌
- Choosing a tile goes to Home. ✅
- ❓ Q-UX-P5: Apple TV and Mac have no swipe on tiles: delete from the long-press (context)
  menu there, next to rename?
- ❓ Q-UX-P6 (technical): the emoji is stored with the profile on the server, so every
  device shows the same one (needs an `emoji` field in the API, `Implementation.md`).
  Proposed: yes. Existing profiles get a random one.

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

- First tile (Q-UX-12): ❌ (today: rows "Continue Watching", "Up Next" and "Recently Added")
  - **Current** while something plays: the playback goes on in the tile, at full width,
    when the player is closed. Music shows its artwork while it plays. The mute button
    (§3.2) silences it.
  - **Last** when nothing plays: a frame at the last position of the last item, or its
    artwork where a frame makes no sense (music, audio only). Choosing it plays from there.
  - Not shown when the profile has played nothing yet.
- Then one tile per category: Movies, Shows, Channels, Standalone, Music, with the
  category's icon (§3.3). Categories with nothing in them are hidden (Q-UX-14). ❌ (today:
  categories are a separate "Library" tab on iPhone and a sidebar elsewhere)
- No rows: Continue Watching, Up Next and Recently Added are dropped for now; some may
  return later (Q-UX-14). ❌
- No title greeting ("Hi, name"). ❌ (today: "Hi, name")
- ❓ Q-UX-H6 (technical): the frame for "Last" is taken by the app from the stream at the
  saved position (no server change, no transcoding) and kept on the device.

### 5.2 Top-right buttons

As in §3.2: mute/unmute, server, profile. ❌

### 5.3 Bottom bar

| Item | Symbol | Shows | Status |
|---|---|---|---|
| Home | `house` | §5.1 | 🟡 (exists; content differs) |
| Current / Last | `play.circle` (proposal, ❓ Q-UX-N1) | Opens the player with the playing (or last) item (Q-UX-18) | ❌ |
| Search | `magnifyingglass` | §5.6 | ✅ |

- No "Library" tab (Home has the categories) and no "Settings" tab. ❌ (today: Home,
  Library, Settings, Search on iPhone)
- Like the Current tile, the item is not shown when nothing has been played (❓ Q-UX-N3:
  or shown greyed out, so the bar does not change?).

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
- A clear "can't play" state with the reason. ✅ (Rarely seen once unplayable items are
  always hidden, Q-UX-15; kept for links and Top Shelf.)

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
  mini player at the bottom. ✅ (The mini player is decided later, Q-UX-18.)

### 5.8 Settings (removed)

There is no Settings screen (Q-UX-15). ❌ (today: a Settings tab)

- PIN unlock: a top-right button (§3.2). The unlock itself works today. 🟡
- What this device can't play: always hidden, no setting. ❌ (today: shown and marked,
  with a setting to hide it)
- Duplicates: handled on the server with `quickav-admin`; not in the apps. ❌ (today: a
  list in Settings)
- Server and profile: the top-right buttons (§3.2). ❌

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

1. Discovery; several servers remembered. ✅ (manual entry is removed by Q-UX-4 ❌)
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
