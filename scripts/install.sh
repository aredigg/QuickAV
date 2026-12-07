#!/bin/sh
# Installs or uninstalls QuickAV (decisions Q-PKG-8, -11), called by `make install` and
# `make uninstall` with the locations from build/config.sh (written by ./configure).
#
# Usage: sh scripts/install.sh install|uninstall
#
# install    copies the programs, docs, service and log-rotation files; writes a default
#            configuration only when none exists (never overwrites one); creates the service
#            user, the database, log and default media folders; enables the service and
#            (re)starts it. Running it again upgrades and restarts.
# uninstall  the opposite. With KEEP_DATA=1 the configuration, database, logs and the user
#            stay. Media files are never deleted: the default media folder is removed only
#            when empty, and the user only when install created it.
#
# With DESTDIR set (staging for a package) only files are copied below DESTDIR: no user,
# no folders with owners, no service changes; the package does those.
#
# Nothing here asks questions; it runs unattended.
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
. "$root/build/config.sh"
destdir="${DESTDIR:-}"
action="${1:-}"
# Marks a service user created by install (so uninstall never removes an existing user).
user_marker="$confdir/.created-user"
# Set when this run wrote the default configuration (a first install).
first_install=""

say() { echo "quickav: $*"; }
die() { echo "quickav: $*" >&2; exit 1; }

# Copies a template, filling in the locations.
render() {
    template="$1"
    target="$2"
    mode="$3"
    escape() { printf '%s' "$1" | sed -e 's/[\\|&]/\\&/g'; }
    mkdir -p "$(dirname "$target")"
    sed -e "s|@SBINDIR@|$(escape "$sbindir")|g" \
        -e "s|@CONFDIR@|$(escape "$confdir")|g" \
        -e "s|@LOGDIR@|$(escape "$logdir")|g" \
        -e "s|@DBDIR@|$(escape "$dbdir")|g" \
        -e "s|@USER@|$(escape "$service_user")|g" \
        "$template" > "$target"
    chmod "$mode" "$target"
}

# Escapes a string for a JSON string value.
json() { printf '%s' "$1" | sed -e 's/\\/\\\\/g' -e 's/"/\\"/g'; }

# The service and rotation templates of this system, and the service file's mode.
service_template() {
    case "$system" in
        freebsd) echo "$root/packaging/freebsd/quickavd.rc.in" ;;
        alpine) echo "$root/packaging/alpine/quickavd.initd.in" ;;
        macos) echo "$root/packaging/macos/com.jackalworks.quickavd.plist.in" ;;
    esac
}
service_mode() {
    case "$system" in
        macos) echo 644 ;;
        *) echo 755 ;;
    esac
}
rotate_template() {
    case "$system" in
        freebsd) echo "$root/packaging/freebsd/newsyslog.conf.in" ;;
        alpine) echo "$root/packaging/alpine/logrotate.in" ;;
        macos) echo "" ;;
    esac
}

# --- The service user -------------------------------------------------------------------

user_exists() { id "$service_user" >/dev/null 2>&1; }

create_user() {
    user_exists && return 0
    case "$system" in
        freebsd)
            pw groupadd -n "$service_user" 2>/dev/null || true
            pw useradd -n "$service_user" -g "$service_user" -d "$dbdir" \
                -s /usr/sbin/nologin -c "QuickAV media server"
            ;;
        alpine)
            addgroup -S "$service_user" 2>/dev/null || true
            adduser -S -D -H -h "$dbdir" -s /sbin/nologin -G "$service_user" \
                -g "QuickAV media server" "$service_user"
            ;;
        macos)
            # A hidden system user and group with the first free ID from 400 down.
            id_number=400
            while dscl . -list /Users UniqueID | awk '{print $2}' | grep -qx "$id_number" ||
                dscl . -list /Groups PrimaryGroupID | awk '{print $2}' | grep -qx "$id_number"; do
                id_number=$((id_number - 1))
            done
            dscl . -create "/Groups/$service_user" PrimaryGroupID "$id_number"
            dscl . -create "/Groups/$service_user" RealName "QuickAV media server"
            dscl . -create "/Users/$service_user" UniqueID "$id_number"
            dscl . -create "/Users/$service_user" PrimaryGroupID "$id_number"
            dscl . -create "/Users/$service_user" UserShell /usr/bin/false
            dscl . -create "/Users/$service_user" NFSHomeDirectory /var/empty
            dscl . -create "/Users/$service_user" RealName "QuickAV media server"
            dscl . -create "/Users/$service_user" IsHidden 1
            ;;
    esac
    mkdir -p "$confdir"
    echo "created by make install; make uninstall removes the user" > "$user_marker"
}

remove_user() {
    [ -f "$user_marker" ] || return 0
    case "$system" in
        freebsd) pw userdel -n "$service_user" 2>/dev/null || true
            pw groupdel -n "$service_user" 2>/dev/null || true ;;
        alpine) deluser "$service_user" 2>/dev/null || true
            delgroup "$service_user" 2>/dev/null || true ;;
        macos) dscl . -delete "/Users/$service_user" 2>/dev/null || true
            dscl . -delete "/Groups/$service_user" 2>/dev/null || true ;;
    esac
    rm -f "$user_marker"
}

# --- The service ------------------------------------------------------------------------

start_service() {
    case "$system" in
        freebsd)
            sysrc -q quickavd_enable=YES >/dev/null
            service quickavd restart >/dev/null 2>&1 || service quickavd start
            ;;
        alpine)
            rc-update -q add quickavd default
            rc-service -q quickavd restart 2>/dev/null || rc-service quickavd start
            ;;
        macos)
            launchctl bootout system/com.jackalworks.quickavd 2>/dev/null || true
            launchctl bootstrap system "$service_file"
            ;;
    esac
}

stop_service() {
    case "$system" in
        freebsd)
            service quickavd onestop >/dev/null 2>&1 || true
            sysrc -q -x quickavd_enable 2>/dev/null || true
            ;;
        alpine)
            rc-service -q quickavd stop 2>/dev/null || true
            rc-update -q del quickavd default 2>/dev/null || true
            ;;
        macos)
            launchctl bootout system/com.jackalworks.quickavd 2>/dev/null || true
            ;;
    esac
}

# --- install ----------------------------------------------------------------------------

install_files() {
    d="$destdir"
    release="$root/server/target/release"
    [ -x "$release/quickavd" ] && [ -x "$release/quickav-admin" ] || die "build first: make"
    mkdir -p "$d$sbindir" "$d$bindir" "$d$docdir"
    cp "$release/quickavd" "$d$sbindir/quickavd.new" && chmod 755 "$d$sbindir/quickavd.new"
    mv -f "$d$sbindir/quickavd.new" "$d$sbindir/quickavd"
    cp "$release/quickav-admin" "$d$bindir/quickav-admin.new" && chmod 755 "$d$bindir/quickav-admin.new"
    mv -f "$d$bindir/quickav-admin.new" "$d$bindir/quickav-admin"
    for doc in README.md docs/configuration.md docs/admin.md; do
        cp "$root/$doc" "$d$docdir/" && chmod 644 "$d$docdir/$(basename "$doc")"
    done
    render "$(service_template)" "$d$service_file" "$(service_mode)"
    template="$(rotate_template)"
    if [ -n "$template" ] && [ -n "$rotate_file" ]; then
        render "$template" "$d$rotate_file" 644
    fi
    mkdir -p "$d$confdir"
    if [ ! -f "$d$confdir/quickavd.json" ]; then
        cat > "$d$confdir/quickavd.json" <<EOF
{
  "media": ["$(json "$mediadir")"],
  "database": "$(json "$dbdir")/library.db",
  "port": 9393,
  "dlna": true,
  "log": "info"
}
EOF
        chmod 644 "$d$confdir/quickavd.json"
        first_install=1
        say "wrote the default configuration $confdir/quickavd.json"
    else
        say "kept the existing configuration $confdir/quickavd.json"
    fi
}

install_system() {
    create_user
    mkdir -p "$dbdir" "$logdir"
    chown "$service_user:$service_user" "$dbdir" "$logdir"
    # The default media folder only on a first install (an upgrade keeps the configured
    # folders). It belongs to the service user, which writes there when importing; an
    # existing folder keeps its owner.
    if [ -n "$first_install" ]; then
        mkdir -p "$mediadir"
        [ -n "$(ls -A "$mediadir" 2>/dev/null)" ] || chown "$service_user:$service_user" "$mediadir"
    fi
    start_service
}

# --- uninstall --------------------------------------------------------------------------

uninstall_files() {
    d="$destdir"
    rm -f "$d$sbindir/quickavd" "$d$bindir/quickav-admin" "$d$service_file"
    [ -z "$rotate_file" ] || rm -f "$d$rotate_file"
    for doc in README.md configuration.md admin.md; do
        rm -f "$d$docdir/$doc"
    done
    rmdir "$d$docdir" 2>/dev/null || true
}

uninstall_data() {
    remove_user
    rm -f "$confdir/quickavd.json"
    rmdir "$confdir" 2>/dev/null || true
    # Only QuickAV's own files: the database and the server identity.
    rm -f "$dbdir/library.db" "$dbdir/library.db-wal" "$dbdir/library.db-shm" "$dbdir/server.id"
    rm -f "$logdir/quickavd.log" "$logdir"/quickavd.log.*
    rmdir "$logdir" 2>/dev/null || true
    # Media is never deleted: the default media folder goes only when empty.
    rmdir "$mediadir/Import" 2>/dev/null || true
    rmdir "$mediadir" 2>/dev/null || true
    rmdir "$dbdir" 2>/dev/null || true
}

# --- main -------------------------------------------------------------------------------

if [ -z "$destdir" ] && [ "$(id -u)" -ne 0 ]; then
    die "run make $action as root (or set DESTDIR to stage the files)"
fi

case "$action" in
    install)
        install_files
        if [ -z "$destdir" ]; then
            install_system
            say "installed and started; the server answers on port 9393"
            if [ -n "$first_install" ]; then
                say "media folder: $mediadir (add others in $confdir/quickavd.json)"
            fi
        else
            say "staged in $destdir"
        fi
        ;;
    uninstall)
        [ -n "$destdir" ] || stop_service
        uninstall_files
        if [ -z "$destdir" ] && [ "${KEEP_DATA:-}" != 1 ]; then
            uninstall_data
            say "uninstalled, including configuration, database, logs and user (media files are kept)"
        else
            say "uninstalled; configuration, database, logs and user are kept"
        fi
        ;;
    *)
        die "usage: sh scripts/install.sh install|uninstall"
        ;;
esac
