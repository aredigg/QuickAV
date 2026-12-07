# Installing the QuickAV server

QuickAV installs from source in the familiar way, without questions, so it can also run
from other install scripts:

```sh
./configure          # checks the system, prints what is missing
make                 # builds the release programs (as a normal user)
make install         # as root: installs, creates the user, starts the service
```

That is all. The server starts right away and again at every boot. It runs as its own user,
`quickav` (`_quickav` on macOS), answers on port 9393, and serves the default media folder
below. Add your own folders in the configuration file (see
[configuration.md](configuration.md)) and restart the service.

## What `./configure` needs

| System | Packages |
|---|---|
| Alpine Linux | `apk add rust cargo make pkgconf sqlite-dev gcc musl-dev` (and `logrotate` for log rotation) |
| FreeBSD | `pkg install rust pkgconf sqlite3` |
| macOS | Rust from <https://rustup.rs> and `xcode-select --install` |

`./configure` checks all of this and prints the exact command for anything missing.

## Where things go

| | Alpine Linux | FreeBSD | macOS |
|---|---|---|---|
| Server | `/usr/sbin/quickavd` | `/usr/local/sbin/quickavd` | `/usr/local/sbin/quickavd` |
| Admin tool | `/usr/bin/quickav-admin` | `/usr/local/bin/quickav-admin` | `/usr/local/bin/quickav-admin` |
| Configuration | `/etc/quickav/quickavd.json` | `/usr/local/etc/quickav/quickavd.json` | `/Library/Application Support/QuickAV/quickavd.json` |
| Database | `/var/lib/quickav/` | `/var/db/quickav/` | `/Library/Application Support/QuickAV/` |
| Default media folder | `/srv/media` | `/var/db/quickav/media` | `/Users/Shared/QuickAV Media` |
| Log | `/var/log/quickav/quickavd.log` | `/var/log/quickav/quickavd.log` | `/Library/Logs/QuickAV/quickavd.log` |
| Service | OpenRC `/etc/init.d/quickavd` | rc.d `/usr/local/etc/rc.d/quickavd` | launchd `/Library/LaunchDaemons/com.jackalworks.quickavd.plist` |
| Log rotation | logrotate, weekly | newsyslog, at 10 MB | — |

Other locations: `./configure --prefix=DIR --sysconfdir=DIR --localstatedir=DIR`.

The service user must be able to read the media folders, and to write in the first one
(the import folder lives there). On macOS, privacy rules keep a system service out of
users' Movies, Documents and Desktop folders and most external drives unless
`/usr/local/sbin/quickavd` is given Full Disk Access; folders like `/Users/Shared` work as
they are.

## Upgrading

Run `./configure`, `make` and `make install` again in the new source. The configuration is
kept, the service restarts.

## Removing

```sh
make uninstall               # as root: everything install created, but never media files
make uninstall KEEP_DATA=1   # keeps configuration, database, logs and the user
```

The user is removed only when `make install` created it. Media files are never deleted;
the default media folder is removed only when it is empty.

## Packages

For your own machines, `make install DESTDIR=/stage` copies the files into a staging folder
without creating users or starting services; the FreeBSD port and Alpine APKBUILD in
`packaging/` use this. QuickAV itself does not publish packages.
