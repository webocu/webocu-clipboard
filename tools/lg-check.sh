#!/bin/sh
# make lg-check: the keyboard change (src/keyboard.rs, through the desktop binary) tried on a TV's own
# keyboard files, without the TV. The files are copied off a TV beforehand and are never part of this
# repo. The anchors must all be met, then qmllint (Qt 5) reads the two changed files. Prints the md5
# set to add to KNOWN in clipboard.sh and, with a third argument, the difference from a change already
# tried on a TV. Runs in the build container.
#
#   sh tools/lg-check.sh <binary> <qml dir> <maliit-server.sh> [<tried qml dir>]
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
USAGE="usage: lg-check.sh <binary> <qml dir> <maliit-server.sh> [<tried qml dir>]"
BIN=${1:?$USAGE}
LG=${2:?$USAGE}
SH=${3:?$USAGE}
TRIED=${4:-}
BOTTOM=keyboard-common/BottomArea.qml
NKB=view-global/NormalKeyboard.qml
T=$ROOT/build/lg-check
rm -rf "$T"
mkdir -p "$T/work"
cp -a "$LG" "$T/work/qml"
"$BIN" --keyboard "$LG" "$SH" "$T/work" "$T/settings.json"
echo "anchors: all met"
qmllint "$T/work/qml/$BOTTOM" "$T/work/qml/$NKB"
echo "qmllint: clean"
echo "for KNOWN: $(md5sum "$LG/$BOTTOM" "$LG/$NKB" "$SH" | cut -d' ' -f1 | tr '\n' ' ')<the firmware>"
if [ -n "$TRIED" ]; then
    for f in $BOTTOM $NKB; do
        echo "== $f: $TRIED -> this change"
        diff "$TRIED/$f" "$T/work/qml/$f" || true
    done
fi
