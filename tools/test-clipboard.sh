#!/bin/sh
# Tests pkg/scripts/clipboard.sh without a TV, under the shell given as $1 (busybox sh, as on the TV, and
# dash; make test runs both). A made-up tree stands in for the app's folder, its data folder, init.d,
# /proc/mounts and the keyboard's files. The keyboard's files are this test's own: only the lines
# clipboard.sh looks for (anchors) in the same order as in LG's, no LG code. Stand-ins:
#   mount --bind   puts the source over the target (the target is kept aside) and adds a line to $T/mounts
#   umount         takes the top mount of a path out and puts back what was under it; the start script
#                  is busy while the keyboard runs, as on the TV
#   systemctl      writes down stops and restarts; is-active answers "failed" while $T/nostart is
#                  there and the start script in place has the library in it
# The patched copies go through qmllint when the image has it (make lg-check does that on LG's files).
# Runs in the build container.
#
#   sh tools/test-clipboard.sh "busybox sh"
set -eu
SHELL_UNDER_TEST=${1:-sh}
ROOT=$(cd "$(dirname "$0")/.." && pwd)
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
ID=webocu.clipboard
APPS=$T/apps
APP=$APPS/$ID
DATA=$T/data/$ID
QML=$T/qml
SH=$T/maliit-server.sh
WORK=$T/work
mkdir -p "$APP/scripts" "$APP/lib" "$T/data" "$T/initd" "$T/bin" "$T/under" "$QML/keyboard-common" "$QML/view-global"
cp "$ROOT/pkg/scripts/clipboard.sh" "$APP/scripts/"
printf '{\n  "id": "%s",\n  "type": "native",\n  "main": "webocu-clipboard"\n}\n' "$ID" >"$APP/appinfo.json"
printf 'not an ELF\n' >"$APP/lib/libclipkbd.so"
: >"$T/mounts"
: >"$T/running"

RFA=$QML/keyboard-common/RightFunctionArea.qml
NKB=$QML/view-global/NormalKeyboard.qml
cat >"$RFA" <<'EOF'
// tools/test-clipboard.sh: the lines clipboard.sh looks for, in the order of LG's file
Item {
    id: root
    signal clickVoiceButton()
    signal clickClearAllButton()

    function setFocusIn(item) {
        root.focusItem(item, item.x + root.xOffset, item.y + root.yOffset);
    }

    Column {
        Rectangle {
            width: root.width
        }

        /* Clear-All button */
        ButtonBase {
            id: clearAllButton
            width: root.width
            onStateChanged: {
                root.setFocusIn(clearAllButton);
            }
            KeyNavigation.up: (voiceButton.state !== "Disable") ? voiceButton : enterButton
        }

        Row {
            id: navRow
            width: root.width
        }
    }

    function released(isReleased) {
        if (isReleased && (voiceButton.state === "Select"))
            voiceButton.state = "Focus";
        else if (isReleased && (clearAllButton.state === "Select"))
            clearAllButton.state = "Focus";
    }
}
EOF
cat >"$NKB" <<'EOF'
// tools/test-clipboard.sh: the lines clipboard.sh looks for, in the order of LG's file
Item {
    id: root
    function setFocusOut() {
        focusRect.visible = false;
    }

    RightFunctionArea {
        id: rightFunctionArea
        Component.onCompleted: {
            clickVoiceButton.connect(activateSTT);
            clickClearAllButton.connect(clearAllPressed);
        }
    }
}
EOF
cat >"$SH" <<'EOF'
#!/bin/sh
# tools/test-clipboard.sh: a keyboard start script
export XDG_RUNTIME_DIR=/tmp/xdg
export LD_PRELOAD=/usr/lib/libsystrim.so.3
exec /usr/bin/MaliitServer
EOF
chmod 755 "$SH"
md5() { md5sum "$1" | cut -d' ' -f1; }
KNOWN_SET="$(md5 "$RFA") $(md5 "$NKB") $(md5 "$SH") the test's keyboard"

cat >"$T/bin/mount" <<EOF
#!/bin/sh
[ "\$1" = --bind ] || { echo "mount: only --bind" >&2; exit 1; }
[ -f "$T/nomount" ] && { echo "mount: refused" >&2; exit 1; }
n=\$(( \$(wc -l <"$T/mounts") + 1 ))
mv "\$3" "$T/under/\$n" && cp -a "\$2" "\$3" || exit 1
echo "\$2 \$3 none rw,bind,under=\$n 0 0" >>"$T/mounts"
echo "mount \$3" >>"$T/calls.log"
EOF
cat >"$T/bin/umount" <<EOF
#!/bin/sh
[ "\$1" = "$SH" ] && [ -f "$T/running" ] && { echo "umount: \$1: target is busy" >&2; exit 32; }
top=\$(awk -v m="\$1" '\$2 == m { top = NR } END { print top + 0 }' "$T/mounts")
[ "\$top" -gt 0 ] || { echo "umount: \$1: not mounted" >&2; exit 1; }
n=\$(awk -v t="\$top" 'NR == t { sub(/.*under=/, "", \$4); print \$4 }' "$T/mounts")
rm -rf "\$1" && mv "$T/under/\$n" "\$1"
awk -v t="\$top" 'NR != t' "$T/mounts" >"$T/mounts.new" && mv "$T/mounts.new" "$T/mounts"
echo "umount \$1" >>"$T/calls.log"
EOF
cat >"$T/bin/systemctl" <<EOF
#!/bin/sh
case \$1 in
stop) rm -f "$T/running"; echo "stop \$2" >>"$T/calls.log" ;;
restart) : >"$T/running"; echo "restart \$2" >>"$T/calls.log" ;;
is-active)
    if [ -f "$T/nostart" ] && grep -qs libclipkbd "$SH"; then echo failed
    elif [ -f "$T/running" ]; then echo active
    else echo inactive; fi ;;
esac
EOF
chmod 755 "$T"/bin/*

# Under busybox, the tools the script calls are busybox's applets too, as on the TV.
TOOLS_PATH=$PATH
case $SHELL_UNDER_TEST in
busybox*)
    mkdir -p "$T/applets"
    for a in awk basename cat chmod cp cut date dirname grep head ln md5sum mkdir mv nohup readlink rm sed \
        sleep tail tr wc; do
        ln -s "$(command -v busybox)" "$T/applets/$a"
    done
    TOOLS_PATH=$T/applets:$PATH
    ;;
esac

run() { # script, args...
    s=$1
    shift
    env PATH="$TOOLS_PATH" APP_ID= APPS="$APPS" DATA_ROOT="$T/data" INITD="$T/initd" QML_DIR="$QML" \
        MALIIT_SH="$SH" WORK="$WORK" MOUNTS="$T/mounts" KNOWN="${KNOWN-$KNOWN_SET}" MOUNT="$T/bin/mount" \
        UMOUNT="$T/bin/umount" SYSTEMCTL="$T/bin/systemctl" GONE_WAIT=0 TRIES=2 KBD_WAIT=2 BG=0 \
        $SHELL_UNDER_TEST "$s" "$@" | tail -n 1
}
count() { # pattern file
    grep -c "$1" "$2" 2>/dev/null || true
}
line() { # the number of the first line with this text, in a file
    grep -n -F -- "$1" "$2" | head -n 1 | cut -d: -f1
}
fails=0
check() { # what, got, want
    if [ "$2" = "$3" ]; then
        echo "ok    $1"
    else
        echo "FAIL  $1: got '$2', want '$3'"
        fails=$((fails + 1))
    fi
}
lint() { # what, files: qmllint when the image has it
    command -v qmllint >/dev/null || return 0
    what=$1
    shift
    check "$what" "$(qmllint "$@" 2>&1 && echo clean)" "clean"
}

CLIP=$APP/scripts/clipboard.sh
OFF="ok buttons=off boot=off supported=yes"
ON="ok buttons=on boot=off supported=yes"

# ---- status, the copies ----
check "status" "$(run "$CLIP" status)" "$OFF"
check "status makes no data folder" "$([ -d "$DATA" ] && echo there || echo none)" "none"
check "unknown keyboard files" "$(KNOWN="0 0 0 other" run "$CLIP" status)" "ok buttons=off boot=off supported=no"
check "prepare" "$(run "$CLIP" prepare)" "ok prepared $WORK"
check "prepare mounts nothing" "$(wc -l <"$T/mounts" | tr -d ' ')" "0"
P_RFA=$WORK/qml/keyboard-common/RightFunctionArea.qml
P_NKB=$WORK/qml/view-global/NormalKeyboard.qml
P_SH=$WORK/maliit-server.sh
check "the signals after Clear all's" "$(($(line 'signal clickCopyButton()' "$P_RFA") - $(line 'signal clickClearAllButton()' "$P_RFA")))" "1"
check "setFocusInRow before setFocusIn" "$(($(line 'function setFocusInRow(item)' "$P_RFA") < $(line 'function setFocusIn(item)' "$P_RFA")))" "1"
check "the row starts where the comment was" "$(count 'Clear-All button \*/' "$P_RFA") $(($(line 'id: clipRow' "$P_RFA") - $(line 'Clear-All button, then Copy' "$P_RFA")))" "0 2"
check "Clear all: 40 % of the row" "$(count 'width: (root.width - 2 \* clipRow.spacing) \* 0.4' "$P_RFA")" "1"
check "only Clear all's width changes" "$(count '^ *width: root.width$' "$P_RFA")" "3"
check "Clear all: focus in the row" "$(count 'root.setFocusInRow(clearAllButton);' "$P_RFA") $(count 'root.setFocusIn(clearAllButton);' "$P_RFA")" "1 0"
check "Clear all: right goes to Copy" "$(($(line 'KeyNavigation.right: copyButton' "$P_RFA") - $(line 'KeyNavigation.up: (voiceButton' "$P_RFA")))" "1"
check "Copy and Paste before navRow" "$(($(line 'id: copyButton' "$P_RFA") < $(line 'id: pasteButton' "$P_RFA"))) $(($(line 'id: pasteButton' "$P_RFA") < $(line 'id: navRow' "$P_RFA")))" "1 1"
check "the row closed before navRow's Row" "$(sed -n "$(($(line 'id: navRow' "$P_RFA") - 3)),$(($(line 'id: navRow' "$P_RFA") - 1))p" "$P_RFA" | tr -d ' ' | tr '\n' '|')" "}||Row{|"
check "the buttons let go" "$(count 'copyButton.state = "Focus";' "$P_RFA") $(count 'pasteButton.state = "Focus";' "$P_RFA")" "1 1"
check "the labels from the keyboard's language" "$(count 'text: root.clipLabel(0)' "$P_RFA") $(count 'text: root.clipLabel(1)' "$P_RFA")" "1 1"
check "the labels: eight languages, Russian among them" "$(count '^ *"[a-z][a-z]": \[' "$P_RFA") $(count '"ru": \["Копировать", "Вставить"\]' "$P_RFA")" "8 1"
check "clipCut before setFocusOut" "$(($(line 'function clipCut(s, max)' "$P_NKB") < $(line 'function setFocusOut()' "$P_NKB")))" "1"
check "the handlers after Clear all's" "$(($(line 'clickCopyButton.connect' "$P_NKB") - $(line 'clickClearAllButton.connect' "$P_NKB")))" "1"
check "Copy reads field.txt in WORK" "$(count "file://$WORK/field.txt" "$P_NKB")" "1"
check "Copy and Paste use clip.txt in the data folder" "$(count "file://$DATA/clip.txt" "$P_NKB")" "2"
check "the start script: the library first" "$(grep '^export LD_PRELOAD=' "$P_SH")" "export LD_PRELOAD=\"$WORK/libclipkbd.so /usr/lib/libsystrim.so.3\""
check "the start script: the library's folder" "$(count "^export CLIPKBD_DIR=$WORK " "$P_SH")" "1"
check "the start script: the rest as it was" "$(grep -v -e LD_PRELOAD -e CLIPKBD_DIR "$P_SH" | md5sum | cut -d' ' -f1)" "$(grep -v LD_PRELOAD "$SH" | md5sum | cut -d' ' -f1)"
check "the start script stays executable" "$([ -x "$P_SH" ] && echo yes)" "yes"
check "the library copied" "$(cat "$WORK/libclipkbd.so")" "not an ELF"
check "the originals untouched" "$(md5 "$RFA") $(md5 "$NKB") $(md5 "$SH")" "${KNOWN_SET% the test*}"
lint "qmllint: the patched copies" "$P_RFA" "$P_NKB"

# ---- buttons on|off ----
: >"$T/calls.log"
check "buttons on" "$(run "$CLIP" buttons on)" "$ON"
check "two mounts, then a restart" "$(tr '\n' '|' <"$T/calls.log")" "mount $QML|mount $SH|restart maliit-server|"
check "the keyboard's folder is the copy" "$(count 'id: copyButton' "$QML/keyboard-common/RightFunctionArea.qml")" "1"
check "the data folder root makes: open to the app" "$(stat -c %a "$DATA")" "1777"
check "clip.txt made, writable by all" "$(stat -c '%a %s' "$DATA/clip.txt")" "666 0"
check "WORK is root's alone" "$(stat -c %a "$WORK")" "700"
check "a log" "$(count 'buttons on (the test' "$DATA/clipboard.log")" "1"
: >"$T/calls.log"
check "buttons on again: nothing done" "$(run "$CLIP" buttons on) $(wc -l <"$T/calls.log" | tr -d ' ')" "$ON 0"
check "status while on" "$(run "$CLIP" status)" "$ON"
echo 'typed text' >"$WORK/field.txt"
echo 'kept' >"$DATA/clip.txt"
check "buttons off" "$(run "$CLIP" buttons off)" "$OFF"
check "off: the keyboard stopped, both unmounted, then started" "$(tr '\n' '|' <"$T/calls.log")" "stop maliit-server|umount $SH|umount $QML|restart maliit-server|"
check "off: the keyboard's own files back" "$(md5 "$RFA") $(md5 "$NKB") $(md5 "$SH")" "${KNOWN_SET% the test*}"
check "off: field.txt emptied, the clipboard kept" "$(stat -c %s "$WORK/field.txt") $(cat "$DATA/clip.txt")" "0 kept"
: >"$T/calls.log"
check "buttons off again: nothing done" "$(run "$CLIP" buttons off) $(wc -l <"$T/calls.log" | tr -d ' ')" "$OFF 0"
check "buttons with no on|off" "$(run "$CLIP" buttons)" "error usage: clipboard.sh buttons on|off"

# a half-made change (the start script left mounted): put both in again
run "$CLIP" buttons on >/dev/null
check "the start script is busy while the keyboard runs" "$("$T/bin/umount" "$SH" 2>&1)" "umount: $SH: target is busy"
"$T/bin/umount" "$QML"
check "one mount of ours: partial" "$(run "$CLIP" status)" "ok buttons=partial boot=off supported=yes"
: >"$T/calls.log"
check "partial, then on" "$(run "$CLIP" buttons on) $(wc -l <"$T/mounts" | tr -d ' ')" "$ON 2"
check "partial: out and started, then in" "$(tr '\n' '|' <"$T/calls.log")" "stop maliit-server|umount $SH|restart maliit-server|mount $QML|mount $SH|restart maliit-server|"
run "$CLIP" buttons off >/dev/null

# the keyboard does not start with the change: taken out again
touch "$T/nostart"
check "the keyboard does not start" "$(run "$CLIP" buttons on)" "error the keyboard did not start"
check "not started: unmounted" "$(wc -l <"$T/mounts" | tr -d ' ') $(run "$CLIP" status)" "0 $OFF"
rm "$T/nostart"
touch "$T/nomount"
check "mount refused" "$(run "$CLIP" buttons on) $(wc -l <"$T/mounts" | tr -d ' ')" "error mount failed 0"
check "mount refused: why, in the log" "$(count 'mount failed: mount: refused' "$DATA/clipboard.log")" "1"
rm "$T/nomount"

# not the keyboard it was made for
check "unknown files: no buttons" "$(KNOWN="0 0 0 other" run "$CLIP" buttons on) $(wc -l <"$T/mounts" | tr -d ' ')" "error unsupported 0"
check "unknown files: the md5 in the log" "$(count "unknown keyboard files ($(md5 "$RFA")" "$DATA/clipboard.log")" "1"
mv "$APP/lib/libclipkbd.so" "$T/lib.so"
check "no library" "$(run "$CLIP" buttons on)" "error no $APP/lib/libclipkbd.so"
mv "$T/lib.so" "$APP/lib/libclipkbd.so"

# an anchor met twice, or not at all
cp "$RFA" "$T/rfa.orig"
sed 's|/\* Clear-All button \*/|&\n        /* Clear-All button */|' "$T/rfa.orig" >"$RFA"
check "an anchor twice" "$(KNOWN="$(md5 "$RFA") $(md5 "$NKB") $(md5 "$SH") twice" run "$CLIP" buttons on) $(wc -l <"$T/mounts" | tr -d ' ')" "error the keyboard's files differ 0"
check "an anchor twice: which one, in the log" "$(count 'anchor comment: 2' "$DATA/clipboard.log")" "1"
cp "$T/rfa.orig" "$RFA"
cp "$NKB" "$T/nkb.orig"
grep -v 'clickClearAllButton.connect' "$T/nkb.orig" >"$NKB"
check "an anchor missing" "$(KNOWN="$(md5 "$RFA") $(md5 "$NKB") $(md5 "$SH") missing" run "$CLIP" buttons on)" "error the keyboard's files differ"
check "an anchor missing: in the log" "$(count 'anchor connect: 0' "$DATA/clipboard.log")" "1"
check "prepare names the anchor" "$(run "$CLIP" prepare)" "error anchor connect: 0"
cp "$T/nkb.orig" "$NKB"

# something else over the keyboard's files (another tool, or the research mod)
mkdir -p "$T/other"
cp -a "$QML/." "$T/other/"
"$T/bin/mount" --bind "$T/other" "$QML"
: >"$T/calls.log"
check "a foreign mount" "$(run "$CLIP" status)" "ok buttons=foreign boot=off supported=no"
check "foreign: no buttons on" "$(run "$CLIP" buttons on)" "error foreign"
check "foreign: no buttons off" "$(run "$CLIP" buttons off)" "error foreign"
check "foreign: left alone" "$(tr '\n' '|' <"$T/calls.log") $(wc -l <"$T/mounts" | tr -d ' ')" " 1"
"$T/bin/umount" "$QML"

# ---- clear ----
printf 'some text' >"$DATA/clip.txt"
check "clear" "$(run "$CLIP" clear) $(stat -c %s "$DATA/clip.txt")" "ok cleared 0"
check "clear: the file stays writable by all" "$(stat -c %a "$DATA/clip.txt")" "666"

# ---- boot on|off, the copy, the app gone ----
LINK=$T/initd/00_webocu_clipboard_autostart
: >"$T/calls.log"
check "boot on: the buttons now as well" "$(run "$CLIP" boot on)" "ok buttons=on boot=on supported=yes"
check "the link's name has no dot" "$(ls "$T/initd")" "00_webocu_clipboard_autostart"
check "the link points at the copy" "$(readlink "$LINK")" "$DATA/clipboard.sh"
check "the copy is executable" "$([ -x "$DATA/clipboard.sh" ] && echo yes)" "yes"
check "status through the link" "$(run "$LINK" status)" "ok buttons=on boot=on supported=yes"
echo "# an older copy" >>"$DATA/clipboard.sh"
run "$CLIP" status >/dev/null
check "status puts the package's script in place of an older copy" "$(cmp "$DATA/clipboard.sh" "$CLIP" && echo same)" "same"
run "$CLIP" buttons off >/dev/null
: >"$T/calls.log"
check "at boot: the link with no argument" "$(run "$LINK")" ""
check "at boot: the buttons in" "$(wc -l <"$T/mounts" | tr -d ' ') $(count 'boot: ok on' "$DATA/clipboard.log")" "2 1"
check "boot off: the buttons stay" "$(run "$CLIP" boot off)" "ok buttons=on boot=off supported=yes"
check "no link, no copy" "$(ls "$T/initd" | wc -l | tr -d ' ') $([ -f "$DATA/clipboard.sh" ] && echo there || echo gone)" "0 gone"
run "$CLIP" buttons off >/dev/null
ln -s /bin/true "$LINK"
check "boot off: someone else's link left alone" "$(run "$CLIP" boot off) $(readlink "$LINK")" "ok buttons=off boot=off supported=yes /bin/true"
rm "$LINK"
run "$CLIP" boot on >/dev/null
run "$CLIP" buttons off >/dev/null
rm "$APP/appinfo.json"
run "$LINK" >/dev/null
check "uninstalled: the link removed" "$(ls "$T/initd" | wc -l | tr -d ' ')" "0"
check "uninstalled: the copy removed" "$([ -f "$DATA/clipboard.sh" ] && echo there || echo gone)" "gone"
check "uninstalled: no buttons put in" "$(wc -l <"$T/mounts" | tr -d ' ')" "0"
check "not installed: no boot on" "$(run "$CLIP" boot on)" "error webocu.clipboard is not installed"
printf '{"id":"%s"}\n' "$ID" >"$APP/appinfo.json"
for bad in 'a;b' '.x' '-x' 'a b' "\$(id)"; do
    check "refuses '$bad'" "$(env APP_ID="$bad" $SHELL_UNDER_TEST "$CLIP" status)" "error bad id"
done
check "an unknown command" "$(run "$CLIP" frobnicate)" "error usage: clipboard.sh status | buttons on|off | boot on|off | clear"

[ "$fails" -eq 0 ] || {
    echo "$fails failed ($SHELL_UNDER_TEST)"
    exit 1
}
echo "all passed ($SHELL_UNDER_TEST)"
