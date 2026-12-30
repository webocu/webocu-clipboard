# How it works

webOS has no clipboard between apps, and its on-screen keyboard (LG's MaliitServer, drawn from QML)
has no Copy or Paste. WebOCU Clipboard changes that keyboard on the TV itself, in memory: the TV's
files stay as they are, and a restart of the TV undoes the change. A small panel in the top-left
corner, after LG's Quick Settings, shows the clipboard and switches the change. A native webOS app in
Rust and SDL2, on the kit of [WebOCU Shades](https://github.com/webocu/webocu-shades).

- **No part of LG's keyboard is shipped.** Its QML files are LG's, so neither this repository nor the
  package holds a copy, changed or not. `pkg/scripts/clipboard.sh` (as root, busybox sh) copies the
  TV's own keyboard folder (`/usr/lib/maliit/plugins/qml`) to `/tmp/webocu.clipboard/qml`, adds this
  app's lines to two of the copies, and bind-mounts the copy over the folder. The lines go in at
  anchors: lines of LG's files that must each be found exactly once, else nothing is changed.
  - `keyboard-common/RightFunctionArea.qml`: the row of the clear button (Clear all) gets Copy and
    Paste next to it (40 % / 30 % / 30 % of the row), with the remote's navigation and the focus.
  - `view-global/NormalKeyboard.qml`: what the two buttons do, through `XMLHttpRequest` on local
    files. Copy reads `field.txt` and writes its first 2048 bytes (cut between characters) to
    `clip.txt`; Paste reads `clip.txt` and types it into the field as the keyboard types a letter.

  The two labels follow the language the keyboard is set to (`langCode`, which LG's own
  `LeftFunctionArea.qml` reads too): English, Russian, German, Spanish, French, Polish, Serbian or
  Ukrainian, English for the others.
  Before anything is changed, the md5 of `RightFunctionArea.qml`, `NormalKeyboard.qml` and the
  keyboard's start script must be a set the change was tried on (`KNOWN` in `clipboard.sh`); on
  any other firmware the panel says "not supported". `make lg-check` tries the change on a TV's
  files copied off it beforehand: every anchor, then qmllint.
- **What the field holds** is kept by `lib/libclipkbd.so` (`helpers/src/clipkbd.c`, this app's own),
  which the keyboard loads: the start script (`/lib/systemd/system/scripts/maliit-server.sh`,
  Apache-2.0) is copied with the library put in front of its `LD_PRELOAD`, and the copy is mounted
  over it. The library sits between the keyboard and libwayland (`wl_proxy_add_listener`,
  `wl_proxy_marshal`) and writes the field's text to `/tmp/webocu.clipboard/field.txt`:
  - the text the app sends the keyboard (`surrounding_text` of the Wayland `input_method_context`),
    as Chromium does: the field's whole text;
  - otherwise a shadow of what the keyboard itself sent into the field since it came up
    (`commit_string`, Backspace, Delete, the cursor keys, Home, End, Clear all): SDL-webOS never sends
    its text.

  `field.txt` is emptied when the keyboard closes, and stays empty for hidden, sensitive and
  password fields. `hook.log` beside it gets the events and sizes, never the text. The library needs
  only libc and libdl and is built for the keyboard's soft-float ARM calling convention
  (`make hook` checks both). It is copied to `/tmp`, so the change keeps working if the app is
  uninstalled.
- **The clipboard** is `clip.txt` in the app's data folder
  (`/media/developer/apps/var/lib/webocu/webocu.clipboard/`). `clipboard.sh` makes it writable by
  all before the keyboard first writes it, so the app reads it every second and empties it without
  root. The script's log is `clipboard.log` next to it; the app's is `/tmp/webocu-clipboard.log` in
  its jail.
- **Switching** is `clipboard.sh buttons on|off`: the two mounts, then `systemctl restart
  maliit-server`. If the keyboard does not come back with the change within 10 s, the change is
  taken out and the keyboard restarted without it. Off unmounts both. Something else mounted over the
  keyboard's files (another tool's change) is left alone, and the panel says so.
- **Start with TV** links a copy of `clipboard.sh` in the data folder as
  `/var/lib/webosbrew/init.d/00_webocu_clipboard_autostart` (no dot: BusyBox run-parts skips such
  names). At boot it waits in the background for the keyboard (up to 2 minutes), then puts the
  buttons in. When the app is uninstalled, the copy removes the link and itself. After an update the
  app's `status` call puts the new script in place of the old copy.
- **The window** is a full-screen transparent `_WEBOS_WINDOW_TYPE_OVERLAY` with the focus, drawn
  only when something changes. `tools/sdl-webos-clipboard.patch` is WebOCU Shades' patch of
  SDL-webOS (the shell surface's properties, the input region, the power state, the remote's
  pointer).
- **Strings** are `assets/strings.tsv` (en ru de es fr pl sr uk); the language is the one chosen in
  Settings, or the TV's, read once.
