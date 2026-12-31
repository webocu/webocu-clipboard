# Verified

**In the desktop simulator** (`make shot`, unit tests): the panel with every keyboard state, without
root, with a short, a long and an empty clipboard, in the dark and light themes and in Russian; the
Settings window. `clipboard.sh` against a made-up tree under busybox sh and dash: the change and its
anchors, a keyboard it was not made for, an anchor met twice or not at all, the labels, a
keyboard that does not start with the change, a refused mount, a half-made change, another tool's
mount over the keyboard, Clear, Start with TV and its clean-up after an uninstall. The keyboard
library against a fake libwayland (`tools/hook-test.sh`). `make lg-check` on the keyboard files of
a webOS Hub (firmware 04.42.26): every anchor met, qmllint clean, the result the same as the change
tried there by hand but for comments, paths and debug logging.

**On a webOS Hub (webOS TV Lite 7.4, firmware 04.42.26)**, before this app, the same change made by
hand: Paste types the clipboard into Lampa's search and into Pylon; Copy takes Lampa's field exactly
(2048 bytes of Cyrillic, md5 checked; of a longer text its first 2048 bytes) and in Pylon what was
typed, Backspace included; a second webOS Hub with the same firmware has byte-identical keyboard
files.

**WebOCU Clipboard 0.1.0 on a webOS Hub:** Copy and Paste and Start with TV switched on from the
panel; the keyboard came back with the buttons; text typed into a field of an SDL app copied and
pasted back; with the keyboard set to English the buttons read Copy and Paste; the buttons switched
off (nothing left mounted) and on again while the keyboard was running.

**WebOCU Clipboard 0.2.0 in the simulator and the tests:** the service's routes (the clipboard, the
QR code, the pairing: a right and a wrong code, 10 wrong codes an hour, the cookie, Forget phones,
pairing off, several texts from one page, `/typed` to the newest request only, typing off); the
settings (the code made once, shown on the first QR card only, kept by Reset); the QR card at the
center, left and right, with and without the code, above the keyboard; Settings → Phone and its dialog.
The keyboard change in the app's binary (`--keyboard`): the three buttons left of the space bar and the remote's way to them, their images and words for the voice guide, QR
without waiting, `/typed`, the port from `settings.json`, an anchor met twice or not at all.
`clipboard.sh` under busybox sh and dash: the copies, the service started and stopped. `make
lg-check` on the webOS Hub's files: every anchor met, qmllint clean.

**WebOCU Clipboard 0.2.0 on a webOS Hub:** the buttons switched off and on again with the new
build (the earlier service stopped, the new one on port 11011); a phone paired with the code and
sent several texts from one page; the panel's Clear. Then the buttons left of the space bar (with
text labels, before the icons): the keyboard came up with them and QR was pressed from it.

**The update at the app's start, on a webOS Hub:** the package installed over the one whose buttons
were on (the keyboard and the service still the old binary's); the app's first start switched the
buttons off and on again with the new binary, the service started again on port 11011, and a second
`status` changed nothing.

**The icons on a webOS Hub:** Copy, QR and Paste as images left of the space bar, the focused one
dark on light as LG's own keys (`docs/images/keyboard.png` is that screenshot).

**The QR corner on a webOS Hub,** with the buttons off and the service alone: the service's first
launch showed the start ring, which shrank into the corner; the pointer resting there and a click
opened the QR card; Back closed it with the app, and the service brought the corner back quietly.

**Not yet on a TV:** a phone's text through the input method from the service (the same calls by
hand typed into a field), Start with TV after a restart, password fields, LG's browser.
