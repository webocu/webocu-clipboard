#!/bin/sh
# Builds helpers/src/clipkbd.c into build/hook/libclipkbd.so for the TV with the NDK (make hook).
# MaliitServer, which loads it, is ARM EABI5 with the soft-float calling convention; the library must
# match it and need nothing but libc and libdl.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
NDK=${WEBOS_NDK:?WEBOS_NDK is not set (run through make)}
OUT=$ROOT/build/hook
CC="$NDK/bin/arm-webos-linux-gnueabi-gcc --sysroot=$NDK/arm-webos-linux-gnueabi/sysroot"
READELF=$NDK/bin/arm-webos-linux-gnueabi-readelf
mkdir -p "$OUT"
$CC -O2 -Wall -Wextra -Werror -fPIC -shared -s -o "$OUT/libclipkbd.so" "$ROOT/helpers/src/clipkbd.c" -ldl

$READELF -h "$OUT/libclipkbd.so" | grep -q 'soft-float ABI' ||
    { echo "libclipkbd.so: not the soft-float calling convention" >&2; $READELF -h "$OUT/libclipkbd.so" >&2; exit 1; }
needed=$($READELF -d "$OUT/libclipkbd.so" | sed -n 's/.*NEEDED.*\[\(.*\)\]/\1/p' | sort | tr '\n' ' ')
[ "$needed" = "libc.so.6 libdl.so.2 " ] || { echo "libclipkbd.so needs: $needed" >&2; exit 1; }
echo "libclipkbd.so: $(wc -c <"$OUT/libclipkbd.so") bytes, needs $needed"
