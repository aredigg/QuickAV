# Configuring quickshowd

`quickshowd` reads one JSON file. It is optional: without it the server starts with the
defaults below, which only works if the default media folder exists.

## Where the file lives

| System | Configuration file | Database (default) |
|---|---|---|
| Alpine / Linux | `/etc/quickshow/quickshowd.json` | `/var/lib/quickshow/library.db` |
| FreeBSD | `/usr/local/etc/quickshow/quickshowd.json` | `/var/db/quickshow/library.db` |
| macOS | `~/Library/Application Support/QuickShow/quickshowd.json` | `~/Library/Application Support/QuickShow/library.db` |

Another file can be given with `quickshowd --config /path/to/file.json`.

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
| `dlna` | `true` / `false` | `true` | Whether DLNA renderers (TVs, VLC) can find and use the server. The QuickShow apps do not need it. |
| `hostnames` | list of names | `[]` | Extra names clients use to reach the server, such as `"media.home.arpa"`. Addresses, the computer's own name and `*.local` names always work; any other name must be listed here (this blocks a web-browser attack called DNS rebinding). |
| `log` | `"off"`, `"info"`, `"debug"` | `"off"` | Logging to standard error. With `"off"` the server prints one line when it is ready and nothing else. |

## Not configurable on purpose

- **Network access** is limited to private addresses (home networks, VPNs such as
  Tailscale). The server is meant to sit behind a firewall; there is no login and no
  encryption.
- **Transcoding** does not exist: files are served as they are, and the apps show which
  files they cannot play.
- **PIN locks, duplicates and rescans** are managed with the separate `quickshow-admin`
  tool, not in this file.
