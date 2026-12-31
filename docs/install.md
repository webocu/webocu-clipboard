# Install

| | |
|---|---|
| App id | `webocu.clipboard` |
| Package | ipk, `type: native`; the app runs in the Developer Mode jail |
| Root | required: `pkg/scripts/clipboard.sh` changes the keyboard as root through the Homebrew Channel (`luna://org.webosbrew.hbchannel.service/exec`) |
| Keyboards | only the ones the change was tried on, checked by the md5 of three of the keyboard's files: webOS TV Lite 7.4, firmware 04.42.26 (webOS Hub). On another keyboard the panel says "not supported" and changes nothing |
| Clipboard | up to 4096 bytes of text, in memory |
| Network | port 11011, the phone's page, while the buttons are on ([From a phone](phone.md)) |
| Licence | MIT; the bundled SDL-webOS (zlib) and the rest are listed in [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md) |

## From the Homebrew Channel (rooted TV)

1. Open the Homebrew Channel, then **Settings → Add repository**.
2. Enter `https://webocu.github.io/`
3. Open **WebOCU Clipboard** in the list and press **Install**.

## With the webOS CLI

Download `webocu.clipboard_<version>_arm.ipk` from
[Releases](https://github.com/webocu/webocu-clipboard/releases), then:

```sh
ares-install --device tv webocu.clipboard_<version>_arm.ipk
ares-launch  --device tv webocu.clipboard
```

On a rooted TV `make tv-install` installs it over ssh, once `make tv-add TV=<ip>` has bound the TV
(see [On the TV](tv.md)).

## Removing it

Switch Copy and Paste and Start with TV off in the panel before uninstalling. If the app is removed
first, the keyboard keeps the buttons and the service keeps running until the TV restarts; Start
with TV cleans up after itself at that boot.
