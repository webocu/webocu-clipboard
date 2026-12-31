# Build (docker and make only)

```sh
make            # the targets
make build      # desktop binary + TV binary + keyboard library + ipk
make check      # lint (rustfmt, clippy for desktop and ARM, sh -n under sh and busybox) + tests + ARM build + keyboard library + ipk
make test       # unit tests, the keyboard library's test (x86) and tools/test-clipboard.sh under busybox sh and dash
make hook       # the keyboard library for the TV -> build/hook/libclipkbd.so
make shot STATE=off CLIP=long KEYS="U R"   # a simulator frame -> build/shot.png (PREFS=file.json, NOROOT=1)
make sim        # the app in a desktop window (WSLg/X11): arrows, Enter, Esc = Back, R = relaunch, 1-4 the keyboard, 5-7 the clipboard
make ipk        # -> dist/webocu.clipboard_<version>_arm.ipk
make lg-check LG=<qml dir> LG_SH=<maliit-server.sh>   # the keyboard change on a TV's own files
make glyphs     # assets/icon-*.png from assets/svg
make icons      # pkg/icon.png and pkg/largeIcon.png from assets/webocu_icon_455x455.png
make clean | distclean | purge
```

The simulator draws the panel over a made-up picture and plays a TV with root (`NOROOT=1`: without),
a keyboard in the state `STATE` (`on`, the default, `off`, `unsupported`, `foreign`) and a clipboard
holding `CLIP` (`text`, the default, `long`, `empty`). `make shot` opens the panel, then presses
`KEYS`: `U D L R` arrows, `O` OK, `B` Back, `W` wait for the TV's answers, `M<x>,<y>` the pointer,
`C` a click, `T<ms>` the capture time after the last key. `make tv-fixtures` pulls the TV's LG
Smart UI fonts into `fixtures/` (read only), so the simulator draws with them.

The keyboard change (`src/keyboard.rs`) is tested on its own stand-in keyboard files (only the
anchor lines, in LG's order), with qmllint on the changed copies. `tools/test-clipboard.sh` runs
`clipboard.sh` against a made-up tree: stand-ins for the app's binary, `mount`, `umount` and
`systemctl`. `tools/hook-test.sh` loads the keyboard library into a test program against a fake
libwayland (`helpers/test/`).

`make lg-check` needs the keyboard's files of a TV, copied off it beforehand (they are LG's and
stay out of the repository): `LG` is the copy of `/usr/lib/maliit/plugins/qml`, `LG_SH` of
`/lib/systemd/system/scripts/maliit-server.sh`. It runs the desktop binary's `--keyboard` on them
and qmllint on the result, and prints the md5 set to add to `KNOWN` in
`clipboard.sh` once the change has been tried on that TV; `TRIED=<qml dir>` shows the difference
from a change already tried there.
