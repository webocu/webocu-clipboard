#!/bin/sh
# WebOCU Clipboard: everything the app does as root. The app calls it through the Homebrew Channel's
# exec; the Homebrew Channel runs its init.d link at boot.
#
#   sh clipboard.sh status          last line "ok buttons=on|off|partial|foreign boot=on|off supported=yes|no"
#   sh clipboard.sh buttons on|off  Copy and Paste in LG's keyboard, now (the keyboard restarts)
#   sh clipboard.sh boot on|off     the buttons at every TV start: an init.d link (on puts them in now too)
#   sh clipboard.sh clear           empties the clipboard
#   <link> (no argument)            at boot (run-parts): puts the buttons in, in the background
#   sh clipboard.sh prepare         only the changed copies in WORK, nothing mounted (make lg-check)
#
# Every command prints its answer on the last line, "ok ..." or "error <why>", and exits 0: the
# Homebrew Channel answers a non-zero exit with an error of its own, which the app would read as
# "no root".
#
# How the buttons get in. LG's keyboard (MaliitServer) draws itself from QML files in
# /usr/lib/maliit/plugins/qml. Those files are LG's and are not part of this app: "buttons on" copies
# the folder to WORK (/tmp/<app id>), adds this app's own lines to two of the copies at lines that
# must each be found exactly once (anchors), and mounts the copy over the folder. The keyboard's start
# script gets the same treatment: a copy with this app's library (lib/libclipkbd.so, copied to WORK)
# in LD_PRELOAD, mounted over LG's. Then the keyboard restarts. The library keeps the text of the
# field being edited in WORK/field.txt; Copy puts it (up to 2048 bytes) into clip.txt in the app's
# data folder, Paste types clip.txt into the field. Only TVs whose three files have a known md5
# (KNOWN) are changed. The mounts last until the TV restarts or "buttons off".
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
CLIP=$DATA/clip.txt
LOGF=$DATA/clipboard.log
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
# md5 of LG's keyboard-common/RightFunctionArea.qml, view-global/NormalKeyboard.qml and the start
# script, one set a line, for each keyboard the change was made and tried on.
KNOWN=${KNOWN:-"2d3221f25314cb92296ff06b1b31a3a8 0d6ab50fd712a9dc8ee805bdfaebe68e 3ca0c279fee632def590746652478cb7 webOS TV Lite 7.4, 04.42.26 (webOS Hub)"}
RFA=keyboard-common/RightFunctionArea.qml
NKB=view-global/NormalKeyboard.qml
MARK=.$APP_ID                           # in the QML copy: the mount is ours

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
    set -- "$(md5 "$QML_DIR/$RFA")" "$(md5 "$QML_DIR/$NKB")" "$(md5 "$MALIIT_SH")"
    printf '%s\n' "$KNOWN" | while read -r a b c name; do
        [ "$a $b $c" = "$1 $2 $3" ] && { echo "$name"; break; }
    done
}

# One of the two buttons: id, its signal's word, its label's index, the buttons left and right of it.
button() {
    cat <<EOF
        ButtonBase {
            id: $1Button
            objectName: "$1Button"
            buttonStyle: root.buttonStyle
            text: root.clipLabel($3)
            fontSizeMode: Text.Fit
            onTtsService: root.ttsService(text)
            onReleased: click$2Button()
            width: (root.width - 2 * clipRow.spacing) * 0.3
            height: style.right.cellHeight
            onStateChanged: {
                switch(state) {
                    case "Focus":
                    case "Select":
                        root.setFocusInRow($1Button);
                        break;
                    default:
                        break;
                }
            }
            onExited:root.focusOut()

            property int row: 3
            KeyNavigation.up: (voiceButton.state !== "Disable") ? voiceButton : enterButton
            KeyNavigation.left: $4
EOF
    [ -n "$5" ] && echo "            KeyNavigation.right: $5"
    echo "        }"
}

# The lines this app adds. Written into WORK/snip/ for the awk below.
write_snippets() {
    d=$WORK/snip
    mkdir -p "$d" || return 1
    cat >"$d/signals" <<'EOF'
    signal clickCopyButton()    // WebOCU Clipboard
    signal clickPasteButton()   // WebOCU Clipboard

    // WebOCU Clipboard: Copy (0) and Paste (1) in the language the keyboard is set to, English for a
    // language not here. langCode is main.qml's, read as LeftFunctionArea reads it.
    function clipLabel(i) {
        var labels = {
            "en": ["Copy", "Paste"],
            "ru": ["Копировать", "Вставить"],
            "de": ["Kopieren", "Einfügen"],
            "es": ["Copiar", "Pegar"],
            "fr": ["Copier", "Coller"],
            "pl": ["Kopiuj", "Wklej"],
            "sr": ["Копирај", "Налепи"],
            "uk": ["Копіювати", "Вставити"]
        };
        var lang = typeof langCode === "string" ? langCode.substring(0, 2) : "";
        return (labels[lang] || labels["en"])[i];
    }
EOF
    cat >"$d/focusrow" <<'EOF'
    function setFocusInRow(item) {   // WebOCU Clipboard
        root.focusItem(item, clipRow.x + item.x + root.xOffset, clipRow.y + item.y + root.yOffset);
    }

EOF
    cat >"$d/rowhead" <<'EOF'
        /* Clear-All button, then Copy and Paste (WebOCU Clipboard) */
        Row {
        id: clipRow
        width: root.width
        height: style.right.cellHeight
        spacing: style.right.cellSpace

EOF
    {
        button copy Copy 0 clearAllButton pasteButton
        echo
        button paste Paste 1 copyButton ""
        echo "        }"
        echo
    } >"$d/buttons"
    cat >"$d/release" <<'EOF'
            else if (isReleased && (copyButton.state === "Select"))
                copyButton.state = "Focus";
            else if (isReleased && (pasteButton.state === "Select"))
                pasteButton.state = "Focus";
EOF
    cat >"$d/clipcut" <<'EOF'
    // WebOCU Clipboard: the longest start of s that is at most max bytes of UTF-8, cut between characters
    function clipCut(s, max) {
        var bytes = 0;
        for (var i = 0; i < s.length; i++) {
            var c = s.charCodeAt(i);
            var n = c < 0x80 ? 1 : c < 0x800 ? 2 : (c >= 0xD800 && c <= 0xDBFF) ? 4 : (c >= 0xDC00 && c <= 0xDFFF) ? 0 : 3;
            if (bytes + n > max)
                return s.substring(0, i);
            bytes += n;
        }
        return s;
    }

EOF
    cat >"$d/handlers" <<EOF
            clickCopyButton.connect(function() {    // WebOCU Clipboard: the field's text into the clipboard
                var get = new XMLHttpRequest();
                get.onreadystatechange = function() {
                    if (get.readyState !== XMLHttpRequest.DONE)
                        return;
                    var text = root.clipCut(get.responseText, 2048);
                    if (text.length === 0)
                        return;                     // an empty field leaves the clipboard as it is
                    var put = new XMLHttpRequest();
                    put.open("PUT", "file://$CLIP");
                    put.send(text);
                };
                get.open("GET", "file://$WORK/field.txt");
                get.send();
            });
            clickPasteButton.connect(function() {   // WebOCU Clipboard: the clipboard typed into the field
                var get = new XMLHttpRequest();
                get.onreadystatechange = function() {
                    if (get.readyState === XMLHttpRequest.DONE && get.responseText.length > 0)
                        root.textKeyPressed(root.clipCut(get.responseText, 2048));
                };
                get.open("GET", "file://$CLIP");
                get.send();
            });
EOF
}

# RightFunctionArea.qml: Clear all shares its row with Copy and Paste. Every anchor must be met once.
patch_rfa() { # in out
    awk -v d="$WORK/snip" '
    function emit(f,   l) { while ((getline l < f) > 0) out = out l "\n"; close(f) }
    function t(x) { sub(/^[ \t]+/, "", x); sub(/[ \t\r]+$/, "", x); return x }
    {
        tl = t($0); out = ""
        if (tl == "id: navRow" && t(prev) == "Row {") { n["navrow"]++; emit(d "/buttons"); printf "%s", out; out = "" }
        printf "%s", pend
        if (tl == "function setFocusIn(item) {") { n["focusin"]++; emit(d "/focusrow") }
        if (tl == "/* Clear-All button */") { n["comment"]++; emit(d "/rowhead"); pend = out; prev = $0; next }
        if (tl == "id: clearAllButton") { n["clear"]++; inclear = 1 }
        line = $0
        if (inclear && tl == "width: root.width") { n["width"]++; sub(/width: root\.width/, "width: (root.width - 2 * clipRow.spacing) * 0.4", line) }
        if (inclear && tl == "root.setFocusIn(clearAllButton);") { n["focus"]++; sub(/setFocusIn/, "setFocusInRow", line) }
        out = out line "\n"
        if (tl == "signal clickClearAllButton()") { n["signals"]++; emit(d "/signals") }
        if (inclear && tl == "KeyNavigation.up: (voiceButton.state !== \"Disable\") ? voiceButton : enterButton") {
            n["up"]++; inclear = 0
            match(line, /^[ \t]*/); out = out substr(line, 1, RLENGTH) "KeyNavigation.right: copyButton\n"
        }
        if (afterselect && tl == "clearAllButton.state = \"Focus\";") { n["release"]++; emit(d "/release") }
        afterselect = (tl == "else if (isReleased && (clearAllButton.state === \"Select\"))")
        pend = out; prev = $0
    }
    END {
        printf "%s", pend
        split("signals focusin comment clear width focus up navrow release", k, " ")
        for (i in k) if (n[k[i]] != 1) { print "anchor " k[i] ": " (n[k[i]] + 0) > "/dev/stderr"; bad = 1 }
        exit bad ? 3 : 0
    }' "$1" >"$2"
}

# NormalKeyboard.qml: clipCut, and the two buttons wired to the files.
patch_nkb() { # in out
    awk -v d="$WORK/snip" '
    function emit(f,   l) { while ((getline l < f) > 0) print l; close(f) }
    function t(x) { sub(/^[ \t]+/, "", x); sub(/[ \t\r]+$/, "", x); return x }
    {
        tl = t($0)
        if (tl == "function setFocusOut() {") { n["focusout"]++; emit(d "/clipcut") }
        print
        if (tl == "clickClearAllButton.connect(clearAllPressed);") { n["connect"]++; emit(d "/handlers") }
    }
    END {
        split("focusout connect", k, " ")
        for (i in k) if (n[k[i]] != 1) { print "anchor " k[i] ": " (n[k[i]] + 0) > "/dev/stderr"; bad = 1 }
        exit bad ? 3 : 0
    }' "$1" >"$2"
}

# The start script with the library in front of what LG preloads.
patch_sh() { # in out
    awk -v w="$WORK" '
    /^export LD_PRELOAD=/ {
        n++; v = substr($0, 19); gsub(/"/, "", v)
        print "export CLIPKBD_DIR=" w "   # WebOCU Clipboard"
        print "export LD_PRELOAD=\"" w "/libclipkbd.so " v "\""
        next
    }
    { print }
    END { if (n != 1) { print "anchor LD_PRELOAD: " (n + 0) > "/dev/stderr"; exit 3 } }' "$1" >"$2"
}

# The copies in WORK, ready to be mounted.
prepare() {
    mkdir -p "$WORK" && chmod 700 "$WORK" || return 1
    rm -rf "$WORK/qml" "$WORK/snip"
    cp -a "$QML_DIR" "$WORK/qml" && : >"$WORK/qml/$MARK" || return 1
    write_snippets || return 1
    patch_rfa "$QML_DIR/$RFA" "$WORK/qml/$RFA" 2>"$WORK/patch.err" &&
        patch_nkb "$QML_DIR/$NKB" "$WORK/qml/$NKB" 2>>"$WORK/patch.err" &&
        patch_sh "$MALIIT_SH" "$WORK/maliit-server.sh" 2>>"$WORK/patch.err" || return 1
    chmod 755 "$WORK/maliit-server.sh"
    cp "$APP_DIR/lib/libclipkbd.so" "$WORK/.libclipkbd.so" && mv -f "$WORK/.libclipkbd.so" "$WORK/libclipkbd.so"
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

# ---- the commands ---------------------------------------------------------------------------------

boot_state() { link_ours && echo on || echo off; }

answer() {
    b=$(buttons_state)
    case $b in
    on | partial) sup=yes ;;
    off) [ -n "$(known)" ] && sup=yes || sup=no ;;
    *) sup=no ;;
    esac
    echo "ok buttons=$b boot=$(boot_state) supported=$sup"
}

do_status() {
    # an older copy (the app was updated) is replaced by this script
    if link_ours && [ "$(readlink -f "$SELF")" != "$(readlink -f "$COPY")" ] &&
        [ "$(cat "$SELF")" != "$(cat "$COPY" 2>/dev/null)" ]; then
        put_copy && log "status: the copy updated"
    fi
    answer
}

buttons_on() {
    case $(buttons_state) in
    on) echo "ok already" && return 0 ;;
    partial) unmount_ours && restart_keyboard ;;
    foreign)
        log "buttons on: something else is mounted over the keyboard's files"
        echo "error foreign"
        return 0
        ;;
    esac
    fw=$(known)
    if [ -z "$fw" ]; then
        log "buttons on: unknown keyboard files ($(md5 "$QML_DIR/$RFA") $(md5 "$QML_DIR/$NKB") $(md5 "$MALIIT_SH"))"
        echo "error unsupported"
        return 0
    fi
    if [ ! -f "$APP_DIR/lib/libclipkbd.so" ]; then
        echo "error no $APP_DIR/lib/libclipkbd.so"
        return 0
    fi
    if ! prepare; then
        log "buttons on: the copies failed: $(tr '\n' ' ' <"$WORK/patch.err" 2>/dev/null)"
        echo "error the keyboard's files differ"
        return 0
    fi
    data_dir
    [ -f "$CLIP" ] || : >"$CLIP"
    chmod 666 "$CLIP"
    if ! $MOUNT --bind "$WORK/qml" "$QML_DIR" 2>"$WORK/mount.err" ||
        ! $MOUNT --bind "$WORK/maliit-server.sh" "$MALIIT_SH" 2>>"$WORK/mount.err"; then
        unmount_ours
        log "buttons on: mount failed: $(tr '\n' ' ' <"$WORK/mount.err")"
        echo "error mount failed"
        return 0
    fi
    if ! restart_keyboard; then
        unmount_ours
        restart_keyboard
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
        # wanted at every start, so wanted now as well
        r=$(buttons_on)
        case $r in error*) echo "$r" && return 0 ;; esac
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

# At boot: wait for the keyboard, then put the buttons in.
start() {
    n=0
    while [ "$($SYSTEMCTL is-active maliit-server 2>/dev/null)" != active ] && [ "$n" -lt "$KBD_WAIT" ]; do
        sleep 1
        n=$((n + 1))
    done
    log "boot: $(buttons_on)"
}

do_clear() {
    if [ -f "$CLIP" ] && ! : >"$CLIP"; then
        echo "error cannot write $CLIP"
        return 0
    fi
    log "clipboard cleared"
    echo "ok cleared"
}

case ${1:-boot} in
status) do_status ;;
buttons) do_buttons "${2:-}" ;;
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
clear) do_clear ;;
prepare)
    # only the changed copies in WORK, nothing mounted (make lg-check, the tests)
    if prepare; then echo "ok prepared $WORK"; else echo "error $(tr '\n' ' ' <"$WORK/patch.err" 2>/dev/null | sed 's/ $//')"; fi
    ;;
*) echo "error usage: clipboard.sh status | buttons on|off | boot on|off | clear" ;;
esac
exit 0
