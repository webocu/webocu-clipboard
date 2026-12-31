# From a phone

Press **QR** in the keyboard (or in the panel) and scan the code with the phone. The page, in the
app's language, has a field, Send and Clear; send as many texts as you like from it, the same one
again too: it stays in the field until Clear. Each text goes into the TV's clipboard and, while
the keyboard is open, is typed into the field (Settings → Phone → Type the phone's text at once; off,
use Paste). The QR code closes when the phone sends, after its time (Settings → Phone → Close the QR
code after) or on Back.

The page is at `http://<the TV's address>:11011/`; the phone and the TV must be on the same network.
A bookmark to it works too: the QR code is only needed to find it.

## Pairing

The first time, the page asks for the TV's code: six digits, shown above the first QR code and always
in Settings → Phone → Code for the phone. The phone's browser keeps a key in a cookie after that, and
the page sends without the code.

- **Forget phones**: OK on Code for the phone. A new code; every phone types it again.
- **Pairing off** (Settings → Phone → Pairing code): anyone on the network may open the page, send
  and see the clipboard.
- After 10 wrong codes in an hour, the page refuses codes until the hour is over. Paired phones keep
  working.

The page is plain http: on a network you do not trust, someone on it could read the key and the
texts. On a home network that is fine; elsewhere, switch the buttons off when they are not needed,
and use Forget phones after.

## The service

The app's own binary, run as root in the background while the buttons are on, holds the clipboard
and serves the page. The port is `webPort` in `settings.json` in the app's data folder
(`/media/developer/apps/var/lib/webocu/webocu.clipboard/`); it takes effect at the next switch of the
buttons. Its log, `/tmp/webocu.clipboard/web.log`, has sizes, never the texts.
