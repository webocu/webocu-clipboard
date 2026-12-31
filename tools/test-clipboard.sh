#!/bin/sh
# Tests pkg/scripts/clipboard.sh without a TV, under the shell given as $1 (busybox sh, as on the TV, and
# dash; make test runs both). A made-up tree stands in for the app's folder, its data folder, init.d,
# /proc/mounts and the keyboard's files (a line each: what goes into LG's is src/keyboard.rs's tests').
# Stand-ins:
#   mount --bind   puts the source over the target (the target is kept aside) and adds a line to $T/mounts
#   umount         takes the top mount of a path out and puts back what was under it; the start script
#                  is busy while the keyboard runs, as on the TV
#   systemctl      writes down stops and restarts; is-active answers "failed" while $T/nostart is
#                  there and the start script in place has the library in it
#   the app's binary   a script: --keyboard writes the start script's copy (or names a missed anchor
#                      while $T/noanchor is there), --serve waits until it is killed
# Runs in the build container.
#
#   sh tools/test-clipboard.sh "busybox sh"
set -eu
SHELL_UNDER_TEST=${1:-sh}
ROOT=$(cd "$(dirname "$0")/.." && pwd)
T=$(mktemp -d)
# The service a test left running goes too (set -e holds in the trap: nothing in it may fail).
trap 'p=$(cat "$T/work/web.pid" 2>/dev/null || :); [ -z "$p" ] || kill "$p" 2>/dev/null || :; rm -rf "$T"' EXIT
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
cat >"$APP/webocu-clipboard" <<EOF
#!/bin/sh
# tools/test-clipboard.sh: the app's binary
case \$1 in
--keyboard)
    [ -f "$T/noanchor" ] && { echo "anchor connect: 0" >&2; exit 3; }
    echo "\$*" >"$T/keyboard.args"
    printf 'export CLIPKBD_DIR=%s\\nexport LD_PRELOAD="%s/libclipkbd.so"\\n' "\$4" "\$4" >"\$4/maliit-server.sh"
    chmod 755 "\$4/maliit-server.sh"
    ;;
--serve)
    echo "serving \$*"
    while :; do sleep 1; done
    ;;
esac
EOF
chmod 755 "$APP/webocu-clipboard"
: >"$T/mounts"
: >"$T/running"

BOTTOM=$QML/keyboard-common/BottomArea.qml
NKB=$QML/view-global/NormalKeyboard.qml
echo "// tools/test-clipboard.sh: a keyboard file" >"$BOTTOM"
echo "// tools/test-clipboard.sh: another keyboard file" >"$NKB"
printf '#!/bin/sh\n# tools/test-clipboard.sh: a keyboard start script\nexec /usr/bin/MaliitServer\n' >"$SH"
chmod 755 "$SH"
md5() { md5sum "$1" | cut -d' ' -f1; }
KNOWN_SET="$(md5 "$BOTTOM") $(md5 "$NKB") $(md5 "$SH") the test's keyboard"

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
    for a in awk basename cat chmod cp cut date dirname grep head ln md5sum mkdir mv readlink rm sed \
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

CLIP=$APP/scripts/clipboard.sh
OFF="ok buttons=off boot=off supported=yes"
ON="ok buttons=on boot=off supported=yes"
# The service's pid, and whether it runs as ours (what its command line says, once it has started).
web_pid() { cat "$WORK/web.pid" 2>/dev/null; }
serving() { # pid
    sleep 0.2
    if [ -n "$1" ] && tr '\0' ' ' 2>/dev/null <"/proc/$1/cmdline" | grep -q -- "--serve --app $ID --settings $DATA/settings.json"; then
        echo yes
    else
        echo no
    fi
}

# ---- status, the copies ----
check "status" "$(run "$CLIP" status)" "$OFF"
check "status makes no data folder" "$([ -d "$DATA" ] && echo there || echo none)" "none"
check "unknown keyboard files" "$(KNOWN="0 0 0 other" run "$CLIP" status)" "ok buttons=off boot=off supported=no"
# ---- buttons on|off ----
: >"$T/calls.log"
check "buttons on" "$(run "$CLIP" buttons on)" "$ON"
check "two mounts, then a restart" "$(tr '\n' '|' <"$T/calls.log")" "mount $QML|mount $SH|restart maliit-server|"
check "the binary makes the copies" "$(cat "$T/keyboard.args")" "--keyboard $QML $SH $WORK $DATA/settings.json"
check "the keyboard's folder is the copy, marked" "$(cat "$QML/view-global/NormalKeyboard.qml") $([ -e "$QML/.$ID" ] && echo ours)" "// tools/test-clipboard.sh: another keyboard file ours"
check "the start script is the copy" "$(count "^export CLIPKBD_DIR=$WORK$" "$SH")" "1"
check "the library copied" "$(cat "$WORK/libclipkbd.so")" "not an ELF"
check "the data folder root makes: open to the app" "$(stat -c %a "$DATA")" "1777"
check "no clip.txt" "$([ -e "$DATA/clip.txt" ] && echo there || echo none)" "none"
check "WORK is root's alone" "$(stat -c %a "$WORK")" "700"
check "a log" "$(count 'buttons on (the test' "$DATA/clipboard.log")" "1"
PID1=$(web_pid)
check "the service runs, with the app's id and settings" "$(serving "$PID1")" "yes"
check "the service: in the log" "$(count "service: started (pid $PID1)" "$DATA/clipboard.log")" "1"
check "the service's log" "$(cat "$WORK/web.log")" "serving --serve --app $ID --settings $DATA/settings.json"
: >"$T/calls.log"
check "buttons on again: nothing done" "$(run "$CLIP" buttons on) $(wc -l <"$T/calls.log" | tr -d ' ')" "$ON 0"
check "status while on" "$(run "$CLIP" status)" "$ON"
check "status: the same service" "$(web_pid)" "$PID1"
kill "$PID1"
sleep 0.3
check "status: a service gone is started again" "$(run "$CLIP" status) $(serving "$(web_pid)")" "$ON yes"
check "status: again, a new pid" "$([ "$(web_pid)" != "$PID1" ] && echo new)" "new"
kill "$(web_pid)"
sleep 0.3
check "buttons on while on: the service started again" "$(run "$CLIP" buttons on) $(serving "$(web_pid)")" "$ON yes"
PID2=$(web_pid)
echo 'typed text' >"$WORK/field.txt"
: >"$T/calls.log"
check "buttons off" "$(run "$CLIP" buttons off)" "$OFF"
check "off: the keyboard stopped, both unmounted, then started" "$(tr '\n' '|' <"$T/calls.log")" "stop maliit-server|umount $SH|umount $QML|restart maliit-server|"
check "off: the keyboard's own files back" "$(md5 "$BOTTOM") $(md5 "$NKB") $(md5 "$SH")" "${KNOWN_SET% the test*}"
check "off: field.txt emptied" "$(stat -c %s "$WORK/field.txt")" "0"
sleep 0.3
check "off: the service stopped" "$([ -f "$WORK/web.pid" ] && echo pidfile) $(serving "$PID2") $(count "service: stopped" "$DATA/clipboard.log")" " no 1"
check "status while off starts no service" "$(run "$CLIP" status) $([ -f "$WORK/web.pid" ] && echo pidfile || echo none)" "$OFF none"
: >"$T/calls.log"
check "buttons off again: nothing done" "$(run "$CLIP" buttons off) $(wc -l <"$T/calls.log" | tr -d ' ')" "$OFF 0"
check "buttons with no on|off" "$(run "$CLIP" buttons)" "error usage: clipboard.sh buttons on|off"

# the service alone (the app's QR corner)
check "web on: the service alone" "$(run "$CLIP" web on) $(serving "$(web_pid)")" "$OFF yes"
check "web on: nothing mounted" "$(wc -l <"$T/mounts" | tr -d ' ')" "0"
check "web off" "$(run "$CLIP" web off) $([ -f "$WORK/web.pid" ] && echo pidfile || echo none)" "$OFF none"
check "web with no on|off" "$(run "$CLIP" web)" "error usage: clipboard.sh web on|off"

# an update of the app: another binary, while the buttons are on, then while the service runs alone
run "$CLIP" buttons on >/dev/null
PID3=$(web_pid)
check "the stamp: the binary's md5" "$(cat "$WORK/stamp")" "$(md5 "$APP/webocu-clipboard")"
: >"$T/calls.log"
check "status, the same binary: nothing done" "$(run "$CLIP" status) $(wc -l <"$T/calls.log" | tr -d ' ') $(web_pid)" "$ON 0 $PID3"
echo "# a new build" >>"$APP/webocu-clipboard"
: >"$T/calls.log"
check "status after an update" "$(run "$CLIP" status)" "$ON"
check "update: off, then on with new copies" "$(tr '\n' '|' <"$T/calls.log")" "stop maliit-server|umount $SH|umount $QML|restart maliit-server|mount $QML|mount $SH|restart maliit-server|"
check "update: a new service, a new stamp" "$(serving "$PID3") $(serving "$(web_pid)") $(cat "$WORK/stamp")" "no yes $(md5 "$APP/webocu-clipboard")"
check "update: in the log" "$(count 'status: the app was updated' "$DATA/clipboard.log")" "1"
run "$CLIP" buttons off >/dev/null
run "$CLIP" web on >/dev/null
PID4=$(web_pid)
echo "# another build" >>"$APP/webocu-clipboard"
check "update, the service alone: started again" "$(run "$CLIP" status) $(serving "$PID4") $(serving "$(web_pid)")" "$OFF no yes"
check "update, the service alone: nothing mounted" "$(wc -l <"$T/mounts" | tr -d ' ')" "0"
run "$CLIP" web off >/dev/null

# the binary is missing: no copies, nothing mounted
mv "$APP/webocu-clipboard" "$T/app.bin"
check "no binary: no buttons" "$(run "$CLIP" buttons on) $(wc -l <"$T/mounts" | tr -d ' ')" "error the copies failed 0"
mv "$T/app.bin" "$APP/webocu-clipboard"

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
check "not started: no service" "$([ -f "$WORK/web.pid" ] && echo pidfile || echo none)" "none"
rm "$T/nostart"
touch "$T/nomount"
check "mount refused" "$(run "$CLIP" buttons on) $(wc -l <"$T/mounts" | tr -d ' ')" "error mount failed 0"
check "mount refused: why, in the log" "$(count 'mount failed: mount: refused' "$DATA/clipboard.log")" "1"
check "mount refused: no service" "$([ -f "$WORK/web.pid" ] && echo pidfile || echo none)" "none"
rm "$T/nomount"

# not the keyboard it was made for
check "unknown files: no buttons" "$(KNOWN="0 0 0 other" run "$CLIP" buttons on) $(wc -l <"$T/mounts" | tr -d ' ')" "error unsupported 0"
check "unknown files: the md5 in the log" "$(count "unknown keyboard files ($(md5 "$BOTTOM")" "$DATA/clipboard.log")" "1"
mv "$APP/lib/libclipkbd.so" "$T/lib.so"
check "no library" "$(run "$CLIP" buttons on) $(wc -l <"$T/mounts" | tr -d ' ')" "error the copies failed 0"
check "no library: in the log" "$(count 'the copies failed: cp: .*libclipkbd.so' "$DATA/clipboard.log")" "1"
mv "$T/lib.so" "$APP/lib/libclipkbd.so"

# an anchor the binary does not find: nothing mounted
touch "$T/noanchor"
check "an anchor missing" "$(run "$CLIP" buttons on) $(wc -l <"$T/mounts" | tr -d ' ')" "error the copies failed 0"
check "an anchor missing: which one, in the log" "$(count 'the copies failed: anchor connect: 0' "$DATA/clipboard.log")" "1"
check "an anchor missing: no service" "$([ -f "$WORK/web.pid" ] && echo pidfile || echo none)" "none"
rm "$T/noanchor"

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
check "boot on, an unknown keyboard: the service alone" "$(KNOWN="0 0 0 other" run "$CLIP" boot on) $(serving "$(web_pid)") $(wc -l <"$T/mounts" | tr -d ' ')" "ok buttons=off boot=on supported=no yes 0"
run "$CLIP" web off >/dev/null
check "at boot, an unknown keyboard: the service alone" "$(KNOWN="0 0 0 other" run "$LINK") $(serving "$(web_pid)") $(wc -l <"$T/mounts" | tr -d ' ')" " yes 0"
run "$CLIP" web off >/dev/null
run "$CLIP" boot off >/dev/null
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
check "an unknown command" "$(run "$CLIP" frobnicate)" "error usage: clipboard.sh status | buttons on|off | boot on|off | web on|off"

[ "$fails" -eq 0 ] || {
    echo "$fails failed ($SHELL_UNDER_TEST)"
    exit 1
}
echo "all passed ($SHELL_UNDER_TEST)"
