#!/bin/sh
# x86 test of helpers/src/clipkbd.c against a fake libwayland (helpers/test/fakewl.c), with the host's
# gcc. Runs in the build container (make test).
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT=$ROOT/build/hook-test
DIR=$(mktemp -d)
trap 'rm -rf "$DIR"' EXIT
mkdir -p "$OUT"
gcc -O2 -Wall -Wextra -Werror -fPIC -shared -o "$OUT/libclipkbd.so" "$ROOT/helpers/src/clipkbd.c" -ldl
gcc -O2 -Wall -fPIC -shared -o "$OUT/libfakewl.so" "$ROOT/helpers/test/fakewl.c"
gcc -O2 -Wall -o "$OUT/test" "$ROOT/helpers/test/test.c" -L"$OUT" -lfakewl -Wl,-rpath,"$OUT"
LD_PRELOAD="$OUT/libclipkbd.so" CLIPKBD_DIR=$DIR "$OUT/test" || { echo "== hook.log"; cat "$DIR/hook.log"; exit 1; }
