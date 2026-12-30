#!/bin/sh
# make lg-check: clipboard.sh's change tried on a TV's own keyboard files, without the TV. The files are
# copied off a TV beforehand and are never part of this repo. The anchors must all be met, then qmllint
# (Qt 5) reads the two changed files. Prints the md5 set to add to KNOWN in clipboard.sh and, with a
# third argument, the difference from a change already tried on a TV. Runs in the build container.
#
#   sh tools/lg-check.sh <qml dir> <maliit-server.sh> [<tried qml dir>]
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
LG=${1:?usage: lg-check.sh <qml dir> <maliit-server.sh> [<tried qml dir>]}
SH=${2:?usage: lg-check.sh <qml dir> <maliit-server.sh> [<tried qml dir>]}
TRIED=${3:-}
RFA=keyboard-common/RightFunctionArea.qml
NKB=view-global/NormalKeyboard.qml
T=$ROOT/build/lg-check
rm -rf "$T"
mkdir -p "$T/apps/webocu.clipboard/scripts" "$T/apps/webocu.clipboard/lib"
cp "$ROOT/pkg/scripts/clipboard.sh" "$T/apps/webocu.clipboard/scripts/"
: >"$T/apps/webocu.clipboard/lib/libclipkbd.so"
r=$(APPS=$T/apps DATA_ROOT=$T/data QML_DIR=$LG MALIIT_SH=$SH WORK=$T/work \
    sh "$T/apps/webocu.clipboard/scripts/clipboard.sh" prepare | tail -n 1)
echo "$r"
case $r in ok*) ;; *) exit 1 ;; esac
qmllint "$T/work/qml/$RFA" "$T/work/qml/$NKB"
echo "qmllint: clean"
echo "for KNOWN: $(md5sum "$LG/$RFA" "$LG/$NKB" "$SH" | cut -d' ' -f1 | tr '\n' ' ')<the firmware>"
if [ -n "$TRIED" ]; then
    for f in $RFA $NKB; do
        echo "== $f: $TRIED -> this change"
        diff "$TRIED/$f" "$T/work/qml/$f" || true
    done
fi
