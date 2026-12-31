# How it works

webOS has no clipboard between apps, and its on-screen keyboard (LG's MaliitServer, drawn from QML)
has no Copy or Paste. WebOCU Clipboard changes that keyboard on the TV itself, in memory: the TV's
files stay as they are, and a restart of the TV undoes the change. A phone can send texts to it too. A small panel in the top-left
corner, after LG's Quick Settings, shows the clipboard and switches the change. A native webOS app in
Rust and SDL2, on the kit of [WebOCU Shades](https://github.com/webocu/webocu-shades).

- **No part of LG's keyboard is shipped.** Its QML files are LG's, so neither this repository nor the
  package holds a copy, changed or not. `pkg/scripts/clipboard.sh` (as root, busybox sh) copies the
  TV's own keyboard folder (`/usr/lib/maliit/plugins/qml`) to `/tmp/webocu.clipboard/qml`, the app's
  binary (`webocu-clipboard --keyboard`, `src/keyboard.rs`) adds this app's lines to two of the
  copies, and the script bind-mounts the copy over the folder. The lines go in at anchors: lines of
  LG's files that must each be found exactly once, else nothing is changed.
  - `keyboard-common/BottomArea.qml`: Copy, QR and Paste left of the space bar, in the bottom row's
    empty cell under the left column (36 / 28 / 36 % of it), with the remote's navigation and the
    focus. While word predictions fill that cell with More or Back, the three buttons give way.
  - `view-global/NormalKeyboard.qml`: what the three buttons do (in the bottom area's block), through `XMLHttpRequest` to the
    service on 127.0.0.1. Copy reads `field.txt` and sends it (the service keeps its first 4096
    bytes, cut between characters); Paste asks for the clipboard and types it into the field as the
    keyboard types a letter; QR asks the service for the QR window. One more request always waits on
    the service (`/typed`, answered within a minute, then asked again) and types what a phone sends.
    When no keyboard waits there (one the app does not change), the service types the text itself
    through the TV's input method: it registers as a remote keyboard
    (`com.webos.service.ime/registerRemoteKeyboard`) for a second, calls `insertText` and lets go;
    insertText typed nothing without that registration when it was tried.

  The buttons are images (Lucide glyphs in `assets/keys`, in the binary): it writes them next to
  the copies, one size for each of the keyboard's resolutions and a dark one for the focus, which
  LG's keyboard shows as it shows its space bar's. The voice guide says Copy and Paste in the
  language the keyboard is set to (`langCode`, which LG's own `LeftFunctionArea.qml` reads too):
  English, Russian, German, Spanish, French, Polish, Serbian or Ukrainian, English for the others.
  Before anything is changed, the md5 of `BottomArea.qml`, `NormalKeyboard.qml` and the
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
- **The clipboard** is held in memory by the service: the app's own binary run as
  `webocu-clipboard --serve`, as root in the background, started and stopped with the buttons
  (`status` starts it again when it is gone). Nothing of it is written anywhere; a restart of the TV
  empties it. It listens on port 11011 (`webPort` in `settings.json`); the keyboard and the panel use
  it on 127.0.0.1, and the network gets only the phone's page and the pairing
  ([From a phone](phone.md)). Std-only HTTP, a thread a connection, 8 connections from the network
  at once. The settings are `settings.json` in the app's data folder
  (`/media/developer/apps/var/lib/webocu/webocu.clipboard/`), which the service reads at every
  request; the script's log is `clipboard.log` next to it, the service's
  `/tmp/webocu.clipboard/web.log`, the app's `/tmp/webocu-clipboard.log` in its jail.
- **The QR window** is the app again: the service launches it with `{"qr":true}`. An overlay without
  the focus or the pointer, so the keyboard keeps both, with the QR code near the top of the screen.
  It asks the service for the address five times a second and closes when a phone has sent, at the
  end of its time, on Back or when the screen goes dark.
- **The QR corner** (Settings → Phone → QR in the corner, off by default) needs no change to the
  keyboard. With it on, the app's window stays when the panel or the QR card closes: still
  transparent, without the focus, taking the pointer only in a 96 px square at the top-left corner
  (its input region). The pointer resting there half a second, as in Shades' corner, asks the
  service for a code (`/qr?here`, no launch) and shows the card in the same window; a ring with the
  QR glyph (its outline only) grows meanwhile, and a click does it at once. After the card or the
  panel the corner waits until the pointer has left it. A relaunch while the
  corner is up is the keyboard's QR button when the service has made a new code since (the count in
  `/qr/url`'s X-Version), else the launcher: the panel. The TV closes overlays (about two minutes
  after a launch, and when a full-screen app starts); the service then launches the app again with
  `{"corner":true}`, while the screen is lit. At the corner's start the ring shows whole for half a
  second and shrinks into the corner, as Shades' ring: after the panel or the QR card, and at the
  service's first launch (`"intro":true`), not at its relaunches. The service runs with the buttons, or alone
  (`clipboard.sh web on`, and at boot with Start with TV where the buttons cannot go in). WebOCU
  Shades also takes the pointer at the top-left corner: with both on, the window on top gets it.
- **Switching** is `clipboard.sh buttons on|off`: the two mounts and the service, then `systemctl
  restart maliit-server`. If the keyboard does not come back with the change within 10 s, the change is
  taken out and the keyboard restarted without it. Off unmounts both. Something else mounted over the
  keyboard's files (another tool's change) is left alone, and the panel says so.
- **Start with TV** links a copy of `clipboard.sh` in the data folder as
  `/var/lib/webosbrew/init.d/00_webocu_clipboard_autostart` (no dot: BusyBox run-parts skips such
  names). At boot it waits in the background for the keyboard (up to 2 minutes), then puts the
  buttons in. When the app is uninstalled, the copy removes the link and itself.
- **After an update** the keyboard still has the copies the old binary made, and the old service runs
  on from memory. The service writes the md5 of its binary to `WORK/stamp`; the app's `status` call
  at its start finds a different one there and switches the buttons off and on again (or starts the
  service again when it runs alone), and puts the new script in place of the old copy.
- **The window** is a full-screen transparent `_WEBOS_WINDOW_TYPE_OVERLAY` with the focus, drawn
  only when something changes. `tools/sdl-webos-clipboard.patch` is WebOCU Shades' patch of
  SDL-webOS (the shell surface's properties, the input region, the power state, the remote's
  pointer).
- **Strings** are `assets/strings.tsv` (en ru de es fr pl sr uk); the language is the one chosen in
  Settings, or the TV's, read once.
