# Configuring quickavd

`quickavd` reads one JSON file. It is optional: without it the server starts with the
defaults below, which only works if the default media folder exists.

## Where the file lives

| System | Configuration file | Database (default) |
|---|---|---|
| Alpine / Linux | `/etc/quickav/quickavd.json` | `/var/lib/quickav/library.db` |
| FreeBSD | `/usr/local/etc/quickav/quickavd.json` | `/var/db/quickav/library.db` |
| macOS | `~/Library/Application Support/QuickAV/quickavd.json` | `~/Library/Application Support/QuickAV/library.db` |

Installed with `make install`, the service uses the locations in [install.md](install.md) (on macOS `/Library/Application Support/QuickAV/`); the table above is where `quickavd` looks when started by hand without `--config`.

Another file can be given with `quickavd --config /path/to/file.json`.

## Example

```json
{
  "name": "Living Room",
  "media": ["/srv/media/movies", "/srv/media/music"],
  "port": 9393,
  "dlna": true
}
```

## Options

Every option can be left out; the default is then used. Unknown options are an error, so a
typo is reported instead of silently ignored.

| Option | Type | Default | What it does |
|---|---|---|---|
| `name` | text | the host name | The name clients and DLNA renderers show for this server. |
| `media` | list of folders | `["/srv/media"]` (macOS: `~/Movies`) | The folders to serve. Subfolders are included. Folders on several disks are merged into one library; the folders do not decide the category — the files' tags do. |
| `port` | number | `9393` | The single TCP port for the app API, streaming and DLNA. If it is in use, the server refuses to start. |
| `database` | file path | see table above | Where the library index is kept. The folder must be writable by the server. |
| `dlna` | `true` / `false` | `true` | Whether DLNA renderers (TVs, VLC) can find and use the server. The QuickAV apps do not need it. |
| `hostnames` | list of names | `[]` | Extra names clients use to reach the server, such as `"media.home.arpa"`. Addresses, the computer's own name and `*.local` names always work; any other name must be listed here (this blocks a web-browser attack called DNS rebinding). |
| `log` | `"off"`, `"info"`, `"debug"` | `"off"` | Logging to standard error. With `"off"` the server prints one line when it is ready and nothing else. `"info"`: startup, scans, server errors. `"debug"`: also every request (method, path, status, client, time) and every change check. Lines look like `2026-12-07T03:10:22Z info quickavd: …` (UTC). Headers and bodies are never logged, so PINs and unlock tokens stay out of the log. |

## The import folder

`Import` inside the **first** media folder is the import folder. The server creates it at
start (it needs write access to the media folder) and keeps it out of the library. Every
file copied into it, also in subfolders, is handled like this:

| The file | What happens |
|---|---|
| Still being written (changed in the last 10 seconds) | Waits. |
| Not an MP4 file | **Deleted without warning.** |
| Damaged MP4 (incomplete, broken codec settings or video framing) | Waits 10 minutes in case it is a copy still arriving, then **deleted**, with a warning in the log. |
| Same media data as a file in the library | **Deleted without warning.** |
| Anything else | Moved into the library, named from its tags. |

Names: `Movies/Title (Year).mp4`, `Shows/Show/Season 02/Show S02E05 Title.mp4`,
`Channels/Channel/2025-03-14 Title.m4v`, `Music/Artist/Album/1-03 Title.m4a` (the disc only
for albums with several discs), `Standalone/Title.mp4`. When a name is taken by a different
file, all files of that name get a number, ` (1)`, ` (2)`, …, in date order (the date in the
tags, else the file date). Files and folders whose names start with a dot are never touched
(copy programs use such names for unfinished files); emptied subfolders are removed.

Background images (JPEG or WebP) are the one kind of other file kept, when they are named
for what they belong to:

| The image | Goes to |
|---|---|
| `Name.background.jpg` beside the media file `Name.mp4` | Beside the imported file, with its new name (`Movies/Title (Year).background.jpg`) |
| `background.jpg` in a subfolder with episodes of a show | The show's folder (`Shows/Show/background.jpg`) |
| `background.jpg` in a subfolder with a channel's episodes or an album's tracks | The channel's or album's folder |
| `background.jpg` in a subfolder with one movie or standalone file | Beside it, as its own image |

An image waits while its media waits, and still finds its media for an hour after the media
was imported. An image that belongs to nothing (no matching media, or `background.jpg`
directly in `Import`) is deleted like any other file that is not MP4.

A folder called `Import` that already exists in the first media folder becomes the import
folder: its files are imported and leave it.

## Background images

The apps show a background image behind a movie, show, channel, album or artist when there is
one beside the media. They are plain files (the one exception to "everything comes from the
MP4's own tags"), JPEG or WebP, found when asked for (no rescan needed):

- `Name.background.jpg` (or `.jpeg`, `.webp`) beside `Name.mp4`: that file's own image.
- `background.jpg` in a folder: for the show, channel or album in that folder; for an episode
  in `Show/Season 01/`, the one in `Show/` is used. In an artist's folder (above the albums):
  the artist's.
- A `background.jpg` directly in a media folder (the root) is never used, and an image that
  is a symlink must point inside the same media folder.

## Not configurable on purpose

- **Network access** is limited to private addresses (home networks, VPNs such as
  Tailscale). The server is meant to sit behind a firewall; there is no login and no
  encryption.
- **Transcoding** does not exist: files are served as they are, and the apps show which
  files they cannot play.
- **PIN locks, duplicates and rescans** are managed with the separate `quickav-admin`
  tool, not in this file.

## Trying it on a Mac

To test the apps on real devices without a separate server, run the server on the Mac
from the repository:

```sh
just serve
```

This builds the release server and runs it with the Mac's default configuration file
(see the table above; without one it serves `~/Movies`). It is wrapped in `caffeinate`,
so the Mac does not go to sleep while it runs. The first time, macOS asks whether
`quickavd` may accept incoming connections: allow it, or the devices cannot connect. Stop
it with Ctrl-C.

