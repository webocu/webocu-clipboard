# Security Policy

## Supported versions

Only the latest release receives fixes.

## Reporting a vulnerability

Please do **not** open a public issue for a security problem.

Use GitHub's private vulnerability reporting instead: open the **Security** tab of this repository and choose **Report a vulnerability**. Describe the problem, the version, the TV model and firmware if relevant, and the steps to reproduce it. You will get an answer as soon as the maintainer can read the report.

## What matters here

- The app asks the Homebrew Channel to run `pkg/scripts/clipboard.sh` as root: `status`,
  `buttons on|off`, `boot on|off`, `clear`. `buttons on` mounts changed copies of LG's keyboard files
  over the originals and restarts the keyboard with this app's library (`lib/libclipkbd.so`, copied
  to `/tmp/webocu.clipboard`) preloaded: the keyboard runs as root and sees every field typed in.
- The library writes the text of the field being edited to `/tmp/webocu.clipboard/field.txt` (root's
  folder, mode 700) and nothing for hidden, sensitive or password fields. Copy writes it to
  `clip.txt` in the app's data folder, which is open to every app on purpose, so that the app needs
  no root to read and clear it: anything copied can be read by other apps on the TV.
- `boot on` links a copy of `clipboard.sh` into `/var/lib/webosbrew/init.d`, so it runs as root at
  every boot. The copy lives in the app's data folder under `/media/developer`, which other
  Developer Mode apps can write to as well.
- The script reads the app's `labels.txt` (the buttons' labels, put into QML with quotes, backslashes
  and control characters taken out) and writes `clipboard.log` and files in `/tmp`. A flaw that lets
  another app or another device on the network run code as root through any of these is in scope.
- The Makefile reaches a rooted TV over ssh as root, with your keys or `TV_PASS` (handed to sshpass
  through the environment). The default password of the webosbrew root image (`alpine`) is a public
  default of that image, not a secret of this project. Change it on your TV if it is reachable from a
  network you do not trust.
