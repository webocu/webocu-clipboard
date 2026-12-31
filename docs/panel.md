# The panel

Launching the app opens the panel over whatever the TV shows. Back, ✕, a click beside the panel or a
minute without a key close the app (Settings → Appearance → Close after); the keyboard keeps the
buttons.

| Tile | What it does |
|---|---|
| ⚙ | the Settings window: language, theme, transparency, the panel's entrance and how long it stays, the phone |
| QR | a QR code for a phone ([From a phone](phone.md)); with the buttons off, a toast says to switch them on |
| Clear (eraser) | empties the clipboard; faint while it is empty |
| ✕ | closes the app |
| The clipboard | whether Copy and Paste are in the keyboard (or why not: not supported, changed by something else, no root), the clipboard's size, and the start of its text, five lines at most. While the clipboard is empty, a line on what to do |
| Copy and Paste | puts Copy, QR and Paste into the keyboard, next to its clear button, or takes them out, with the service that holds the clipboard. The keyboard restarts, which takes a second or two |
| Start with TV | the buttons go in at every boot (an init.d link); switching it on puts them in now too |

In the keyboard, **Copy** puts the text of the field being typed in into the clipboard (up to 4096
bytes; an empty field leaves the clipboard as it is), **Paste** types the clipboard into the field at
the cursor, and **QR** shows a QR code for a phone above the keyboard. Copy and Paste speak the
language the keyboard is set to and change with it. The clipboard is kept in memory: a restart of the
TV empties it.

What Copy takes depends on the app:

- In web apps (the browser, Lampa and the other Chromium apps) it is the field's whole text, as the
  app has it.
- In apps that do not tell the keyboard their text (SDL apps such as Pylon), it is what was typed
  into the field with the on-screen keyboard since it came up: letters, Backspace, Delete, the
  cursor keys, Clear all and Paste are followed. Text the field had before, or that came from a
  hardware keyboard, is not seen.
- Password fields and fields marked sensitive give nothing.

Remote: arrows move, OK presses a button or switches a toggle, Back closes the app. Pointer: hover
moves the focus, a click is OK. Without root the tiles are faint and a toast says "Root privileges
required".
