#!/bin/sh
# WebOCU Clipboard: everything the app does as root. The app calls it through the Homebrew Channel's
# exec; the Homebrew Channel runs its init.d link at boot.
#
#   sh clipboard.sh status          last line "ok buttons=on|off|partial|foreign boot=on|off supported=yes|no"
#   sh clipboard.sh buttons on|off  Copy, QR and Paste in LG's keyboard and the service, now (the
#                                   keyboard restarts)
#   sh clipboard.sh boot on|off     the buttons at every TV start: an init.d link (on puts them in now too)
#   sh clipboard.sh web on|off      the service alone, for the app's QR corner on any keyboard
#   <link> (no argument)            at boot (run-parts): puts the buttons in, in the background
#
# Every command prints its answer on the last line, "ok ..." or "error <why>", and exits 0: the
# Homebrew Channel answers a non-zero exit with an error of its own, which the app would read as
# "no root".
#
# The buttons. LG's keyboard (MaliitServer) draws itself from QML files in QML_DIR, which are LG's and
# not part of this app. "buttons on" copies the folder to WORK (/tmp/<app id>) with the app's library,
# has the app's binary put its lines into two of the copies and write a copy of the keyboard's start
# script with the library in LD_PRELOAD (`webocu-clipboard --keyboard`, src/keyboard.rs: at lines it
# must find once each, else it changes nothing), mounts both copies over LG's and restarts the
# keyboard. Only TVs whose three files have a known md5 (KNOWN) are changed. The mounts last until the
# TV restarts or "buttons off".
#
# The service is the app's binary as `--serve`, as root in the background (its pid in WORK/web.pid,
# its log WORK/web.log): it holds the clipboard and the phone's page. It starts and stops with the
# buttons; status starts it again when it is gone. "web on" starts it alone (the app's QR corner), and
# so does a TV start when the keyboard is not one the change was tried on.
#
# An update of the app replaces the binary, while the keyboard keeps the copies the old one made and
# the old service runs on from memory. The service writes the md5 of the binary it is to WORK/stamp;
# status (the app's start) finds another md5 there and puts the buttons in again, or starts the
# service again.
#
# The init.d link follows the other webocu apps: run-parts skips names with a dot and files without
# the x bit, so the link is 00_<id with _ for every other character>_autostart and points at a 755
# copy of this script in the data folder; the copy runs the app's own script. When the app is gone
# (appinfo.json missing twice, GONE_WAIT seconds apart) the link and the copy are removed.
#
# Everything outside the TV's own paths can be set from the environment (tools/test-clipboard.sh):
# APP_ID APPS DATA_ROOT INITD QML_DIR MALIIT_SH WORK MOUNTS KNOWN MOUNT UMOUNT SYSTEMCTL
# GONE_WAIT TRIES KBD_WAIT BG (0: the boot start runs in the foreground)

SELF=$(readlink -f "$0" 2>/dev/null || echo "$0")
HERE=$(cd "$(dirname "$SELF")" && pwd)
# The app: the folder above scripts/ in the package, or the data folder the copy lives in.
if [ -z "${APP_ID:-}" ]; then
    case $(basename "$HERE") in
    scripts) APP_ID=$(basename "$(dirname "$HERE")") ;;
    *) APP_ID=$(basename "$HERE") ;;
    esac
fi
case $APP_ID in
"" | .* | -* | *[!A-Za-z0-9._-]*)
    echo "error bad id"
    exit 0
    ;;
esac
SAFE=$(printf '%s' "$APP_ID" | tr -c 'A-Za-z0-9_' '_')
APPS=${APPS:-/media/developer/apps/usr/palm/applications}
APP_DIR=$APPS/$APP_ID
DATA=${DATA_ROOT:-/media/developer/apps/var/lib/webocu}/$APP_ID
INITD=${INITD:-/var/lib/webosbrew/init.d}
LINK=$INITD/00_${SAFE}_autostart
COPY=$DATA/clipboard.sh
LOGF=$DATA/clipboard.log
SETTINGS=$DATA/settings.json
QML_DIR=${QML_DIR:-/usr/lib/maliit/plugins/qml}
MALIIT_SH=${MALIIT_SH:-/lib/systemd/system/scripts/maliit-server.sh}
WORK=${WORK:-/tmp/$APP_ID}
MOUNTS=${MOUNTS:-/proc/mounts}
MOUNT=${MOUNT:-mount}
UMOUNT=${UMOUNT:-umount}
SYSTEMCTL=${SYSTEMCTL:-systemctl}
GONE_WAIT=${GONE_WAIT:-15}
TRIES=${TRIES:-10}
KBD_WAIT=${KBD_WAIT:-120}
# md5 of LG's keyboard-common/BottomArea.qml, view-global/NormalKeyboard.qml and the start script,
# one set a line, for each keyboard the change was made and tried on.
KNOWN=${KNOWN:-"c4fb94eb881188ec95cf11a2092644f9 0d6ab50fd712a9dc8ee805bdfaebe68e 3ca0c279fee632def590746652478cb7 webOS TV Lite 7.4, 04.42.26 (webOS Hub)"}
BOTTOM=keyboard-common/BottomArea.qml
NKB=view-global/NormalKeyboard.qml
MARK=.$APP_ID                           # in the QML copy: the mount is ours
SERVE=$APP_DIR/webocu-clipboard         # the app's binary, which is the service as well
PIDF=$WORK/web.pid
STAMP=$WORK/stamp
WEBLOG=$WORK/web.log

# The data folder. The app makes it at its start; when root makes it first, the app (its own user)
# must still write there: open to all, with the sticky bit.
data_dir() {
    [ -d "$DATA" ] && return 0
    mkdir -p "$DATA" && chmod 1777 "$DATA"
}

log() {
    [ -d "$DATA" ] || return 0
    echo "$(date '+%Y-%m-%d %H:%M:%S') $*" >>"$LOGF" 2>/dev/null
    if [ "$(wc -c <"$LOGF" 2>/dev/null || echo 0)" -gt 65536 ]; then
        tail -n 300 "$LOGF" >"$LOGF.new" 2>/dev/null && mv -f "$LOGF.new" "$LOGF"
    fi
}

# ---- the link and the copy (as the other webocu apps) ---------------------------------------------

link_ours() {
    [ -L "$LINK" ] && [ "$(readlink -f "$LINK" 2>/dev/null)" = "$(readlink -f "$COPY" 2>/dev/null)" ]
}

gone() {
    [ -d "$APPS" ] || return 1
    [ -f "$APP_DIR/appinfo.json" ] && return 1
    sleep "$GONE_WAIT"
    [ -d "$APPS" ] && [ ! -f "$APP_DIR/appinfo.json" ]
}

cleanup() {
    log "the app is not installed: removing the link and the copy"
    link_ours && rm -f "$LINK"
    rm -f "$COPY" "$COPY.new"
}

put_copy() {
    data_dir && cp "$SELF" "$COPY.new" && chmod 755 "$COPY.new" && mv -f "$COPY.new" "$COPY"
}

# ---- the keyboard ---------------------------------------------------------------------------------

mounted() { awk -v p="$1" '$2 == p { f = 1 } END { exit !f }' "$MOUNTS"; }
md5() { md5sum "$1" 2>/dev/null | cut -d' ' -f1; }

# on: both mounts are ours; off: none; foreign: something else is mounted over the keyboard's files;
# partial: one of ours (a mount that failed half way).
buttons_state() {
    q=no
    s=no
    mounted "$QML_DIR" && q=$([ -e "$QML_DIR/$MARK" ] && echo ours || echo other)
    mounted "$MALIIT_SH" && s=$(grep -qs CLIPKBD_DIR "$MALIIT_SH" && echo ours || echo other)
    case $q$s in
    oursours) echo on ;;
    nono) echo off ;;
    *other*) echo foreign ;;
    *) echo partial ;;
    esac
}

# The firmware's name when LG's three files are a known set (only while nothing is mounted over them).
known() {
    set -- "$(md5 "$QML_DIR/$BOTTOM")" "$(md5 "$QML_DIR/$NKB")" "$(md5 "$MALIIT_SH")"
    printf '%s\n' "$KNOWN" | while read -r a b c name; do
        [ "$a $b $c" = "$1 $2 $3" ] && { echo "$name"; break; }
    done
}

# The copies in WORK, ready to be mounted: LG's keyboard folder (marked as ours), the library, and
# the app's lines in the copies.
prepare() {
    mkdir -p "$WORK" && chmod 700 "$WORK" && rm -rf "$WORK/qml" &&
        cp -a "$QML_DIR" "$WORK/qml" && : >"$WORK/qml/$MARK" &&
        cp "$APP_DIR/lib/libclipkbd.so" "$WORK/.libclipkbd.so" && mv -f "$WORK/.libclipkbd.so" "$WORK/libclipkbd.so" &&
        "$SERVE" --keyboard "$QML_DIR" "$MALIIT_SH" "$WORK" "$SETTINGS"
}

restart_keyboard() {
    $SYSTEMCTL restart maliit-server >/dev/null 2>&1
    n=0
    while [ "$($SYSTEMCTL is-active maliit-server 2>/dev/null)" != active ]; do
        n=$((n + 1))
        [ "$n" -ge "$TRIES" ] && return 1
        sleep 1
    done
}

# The start script stays open while the keyboard runs (MaliitServer is its child) and umount finds
# it busy: the keyboard stops first. The callers start it again.
unmount_ours() {
    if mounted "$MALIIT_SH" && grep -qs CLIPKBD_DIR "$MALIIT_SH"; then
        $SYSTEMCTL stop maliit-server >/dev/null 2>&1
        $UMOUNT "$MALIIT_SH"
    fi
    mounted "$QML_DIR" && [ -e "$QML_DIR/$MARK" ] && $UMOUNT "$QML_DIR"
    :
}

# ---- the service -----------------------------------------------------------------------------------

# The service runs: the process in the pid file is the app's binary as the service.
web_running() {
    p=$(cat "$PIDF" 2>/dev/null) || return 1
    tr '\0' ' ' 2>/dev/null <"/proc/$p/cmdline" | grep -qF -- "$SERVE --serve"
}

web_start() {
    web_running && return 0
    mkdir -p "$WORK" && chmod 700 "$WORK" || return 1
    "$SERVE" --serve --app "$APP_ID" --settings "$SETTINGS" >"$WEBLOG" 2>&1 </dev/null &
    echo $! >"$PIDF"
    md5 "$SERVE" >"$STAMP"
    log "service: started (pid $!)"
}

web_stop() {
    web_running && kill "$(cat "$PIDF")" && log "service: stopped"
    rm -f "$PIDF"
}

# ---- the commands ---------------------------------------------------------------------------------

answer() {
    b=$(buttons_state)
    case $b in
    on | partial) sup=yes ;;
    off) [ -n "$(known)" ] && sup=yes || sup=no ;;
    *) sup=no ;;
    esac
    echo "ok buttons=$b boot=$(link_ours && echo on || echo off) supported=$sup"
}

do_status() {
    # an older copy (the app was updated) is replaced by this script
    if link_ours && [ "$(readlink -f "$SELF")" != "$(readlink -f "$COPY")" ] &&
        [ "$(cat "$SELF")" != "$(cat "$COPY" 2>/dev/null)" ]; then
        put_copy && log "status: the copy updated"
    fi
    if { web_running || [ "$(buttons_state)" = on ]; } && [ "$(cat "$STAMP" 2>/dev/null)" != "$(md5 "$SERVE")" ]; then
        log "status: the app was updated"
        if [ "$(buttons_state)" = on ]; then
            buttons_off >/dev/null
            log "status: $(buttons_on)"
        else
            web_stop
            web_start
        fi
    fi
    [ "$(buttons_state)" = on ] && web_start
    answer
}

buttons_on() {
    case $(buttons_state) in
    on)
        web_start
        echo "ok already"
        return 0
        ;;
    partial) unmount_ours && restart_keyboard ;;
    foreign)
        log "buttons on: something else is mounted over the keyboard's files"
        echo "error foreign"
        return 0
        ;;
    esac
    fw=$(known)
    if [ -z "$fw" ]; then
        log "buttons on: unknown keyboard files ($(md5 "$QML_DIR/$BOTTOM") $(md5 "$QML_DIR/$NKB") $(md5 "$MALIIT_SH"))"
        echo "error unsupported"
        return 0
    fi
    if ! err=$(prepare 2>&1); then
        log "buttons on: the copies failed: $(printf '%s' "$err" | tr '\n' ' ')"
        echo "error the copies failed"
        return 0
    fi
    data_dir
    web_start
    if ! $MOUNT --bind "$WORK/qml" "$QML_DIR" 2>"$WORK/mount.err" ||
        ! $MOUNT --bind "$WORK/maliit-server.sh" "$MALIIT_SH" 2>>"$WORK/mount.err"; then
        unmount_ours
        web_stop
        log "buttons on: mount failed: $(tr '\n' ' ' <"$WORK/mount.err")"
        echo "error mount failed"
        return 0
    fi
    if ! restart_keyboard; then
        unmount_ours
        restart_keyboard
        web_stop
        log "buttons on: the keyboard did not start with the change; taken out again"
        echo "error the keyboard did not start"
        return 0
    fi
    log "buttons on ($fw)"
    echo "ok on"
}

buttons_off() {
    case $(buttons_state) in
    off) echo "ok already" && return 0 ;;
    foreign) echo "error foreign" && return 0 ;;
    esac
    unmount_ours
    restart_keyboard
    web_stop
    [ -f "$WORK/field.txt" ] && : >"$WORK/field.txt"
    if [ "$(buttons_state)" = off ]; then
        log "buttons off"
        echo "ok off"
    else
        log "buttons off: still mounted"
        echo "error still mounted"
    fi
}

do_buttons() { # on|off
    case $1 in
    on) r=$(buttons_on) ;;
    off) r=$(buttons_off) ;;
    *)
        echo "error usage: clipboard.sh buttons on|off"
        return 0
        ;;
    esac
    case $r in error*) echo "$r" ;; *) answer ;; esac
}

do_boot() { # on|off
    case $1 in
    on)
        if [ ! -f "$APP_DIR/appinfo.json" ]; then
            echo "error $APP_ID is not installed"
            return 0
        fi
        if ! data_dir || ! mkdir -p "$INITD"; then
            echo "error no $INITD"
            return 0
        fi
        if ! put_copy || ! ln -sf "$COPY" "$LINK"; then
            echo "error no link in $INITD"
            return 0
        fi
        log "boot on: $LINK -> $COPY"
        # wanted at every start, so wanted now as well; a keyboard the change was not tried on gets
        # the service alone
        r=$(buttons_on)
        case $r in
        "error unsupported") web_start ;;
        error*) echo "$r" && return 0 ;;
        esac
        ;;
    off)
        if [ -L "$LINK" ] && ! link_ours; then
            log "boot off: $LINK points elsewhere, left alone"
        else
            rm -f "$LINK"
        fi
        rm -f "$COPY" "$COPY.new"
        log "boot off"
        ;;
    *)
        echo "error usage: clipboard.sh boot on|off"
        return 0
        ;;
    esac
    if [ "$1" = off ] && link_ours; then echo "error the link stays"; else answer; fi
}

# At boot: wait for the keyboard, then put the buttons in; the service starts even when they cannot.
start() {
    n=0
    while [ "$($SYSTEMCTL is-active maliit-server 2>/dev/null)" != active ] && [ "$n" -lt "$KBD_WAIT" ]; do
        sleep 1
        n=$((n + 1))
    done
    log "boot: $(buttons_on)"
    web_start
}

do_web() { # on|off
    case $1 in
    on) data_dir && web_start ;;
    off) web_stop ;;
    *)
        echo "error usage: clipboard.sh web on|off"
        return 0
        ;;
    esac
    answer
}

case ${1:-boot} in
status) do_status ;;
buttons) do_buttons "${2:-}" ;;
web) do_web "${2:-}" ;;
boot)
    if [ $# -eq 0 ] || [ -z "${2:-}" ]; then
        # init.d at boot (run-parts calls the link with no argument): the app's own script does the
        # work, so an updated app is what starts
        if gone; then
            cleanup
        elif [ "${BG:-1}" = 1 ]; then
            (nohup sh "$APP_DIR/scripts/clipboard.sh" start >/dev/null 2>&1 </dev/null &)
        else
            sh "$APP_DIR/scripts/clipboard.sh" start
        fi
    else
        do_boot "$2"
    fi
    ;;
start) start ;;
*) echo "error usage: clipboard.sh status | buttons on|off | boot on|off | web on|off" ;;
esac
exit 0
