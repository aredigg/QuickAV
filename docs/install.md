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

## macOS: service or app

There are two ways to run the server on a Mac; choose one (both use port 9393):

- **As a system service** — `make install` as above. It starts at boot, without anyone
  logged in, as the hidden user `_quickav`. Best for a Mac that serves all the time; keep the
  media in `/Users/Shared` or on an internal data volume (see the note on privacy above).
- **As an app** — `make app` builds *QuickAV Server.app* in `build/`; `make install-app`
  copies it to `/Applications`. It sits in the menu bar while you are logged in and runs the
  server as you, so it can use your own folders: macOS asks for access the first time. Its
  only setting is the list of media folders (asked for on first start); the menu shows the
  address, opens the log and turns *Start at Login* on or off. Settings:
  `~/Library/Application Support/QuickAV/quickavd.json`, log:
  `~/Library/Logs/QuickAV/quickavd.log`.

The app is signed with a Developer ID when one is in the keychain (and notarized when a
`notarytool` keychain profile named `quickav` exists); otherwise with an Apple Development
certificate, which is enough on Macs of the same developer team.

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

For your own machines there is a FreeBSD port and an Alpine APKBUILD. Both build the local
checkout with `./configure`, `make` and `make install DESTDIR=…`. QuickAV itself does not
publish packages.

- FreeBSD (needs the ports framework in `/usr/ports`):
  `cd packaging/freebsd/port && make package`, then `pkg add work/pkg/quickav-0.5.0.pkg`,
  `sysrc quickavd_enable=YES` and `service quickavd start`. The configuration is shipped as
  `quickavd.json.sample`, so an existing configuration is kept.
- Alpine (needs `alpine-sdk` and an abuild key): `cd packaging/alpine/apk && abuild -r`, then
  `apk add` the packages from `~/.local/share/abuild/` (`quickav`, `quickav-openrc`,
  `quickav-doc`), `rc-update add quickavd` and `rc-service quickavd start`. Alpine packages
  may not ship files in `/srv`, so the post-install script creates `/srv/media`.
