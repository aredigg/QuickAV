# Administering a QuickShow library

`quickshow-admin` manages the library of a server on the same machine. It reads the same
configuration file as `quickshowd` (or `--config FILE`) and works directly on the library
database and the media files. It can run while the server runs; connected apps see the
changes within a second.

There are no admin functions in the network API on purpose: whoever can run this tool on
the server is the admin.

| Command | What it does |
|---|---|
| `quickshow-admin status` | Numbers of items, missing and unusable files, hidden and locked items, profiles; items per category; whether a PIN is set. |
| `quickshow-admin scan` | Rescans all media folders now, and lists files that cannot be used and why. |
| `quickshow-admin duplicates list` | Groups of files with the same media data (copies, even with different tags), with item IDs and paths. |
| `quickshow-admin duplicates hide ID` | Hides an item from the apps. No file is touched; `unhide ID` reverses it. |
| `quickshow-admin duplicates remove ID --yes` | **Deletes** the item's file from disk. Needs write access to the media folder. |
| `quickshow-admin pin set` | Sets the server PIN (4 to 8 digits), read from standard input so it does not end up in the shell history. |
| `quickshow-admin pin remove` | Removes the PIN; everything is visible again. |
| `quickshow-admin lock add FOLDER` | Locks a media folder: everything in it, including files added later, is hidden until an app enters the PIN (valid 24 hours). |
| `quickshow-admin lock remove FOLDER` | Unlocks a folder. |
| `quickshow-admin lock explicit on` | Also locks everything tagged explicit; `off` reverses it. |
| `quickshow-admin lock list` | Locked folders and the explicit switch. |

Locks only take effect while a PIN is set. DLNA devices (TVs, VLC) cannot enter a PIN, so
locked media is never visible to them.
