# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.2] - 2026-12-31

### Added

- Settings → Phone → QR in the corner (off by default): the pointer resting at the top-left corner
  of the screen opens the QR code over any app, as WebOCU Shades' corner opens its panel; a ring
  with the QR glyph grows while it waits, and at the corner's start it shows for a moment and
  shrinks into the corner. It needs no change to the keyboard, so it
  also works where the keyboard's buttons cannot be added; Start with TV then starts the service
  alone.
- On a keyboard the app does not change, a phone's text is typed into the field through the TV's
  input method.

### Changed

- Copy, QR and Paste are left of the space bar, in the keyboard's empty cell under the left
  column; Clear all has its whole row again.
- Copy, QR and Paste in the keyboard are icons; the voice guide still says their names.
- Settings → Phone → QR code position: Top is now called Center (the place is the same).

### Fixed

- After an update, the app's next start puts the keyboard's buttons in again and restarts the
  service with the new version; before, the buttons had to be switched off and on.

## [0.2.1] - 2026-12-31

### Changed

- The phone's page is in the app's language.
- The text stays in the page's field after it is sent, so it can be sent again; Clear empties the
  field.

## [0.2.0] - 2026-12-31

### Added

- QR in the keyboard and in the panel: a QR code with the TV's address. The phone's page sends texts
  to the TV as often as you like; they go into the clipboard and are typed into the field while the
  keyboard is open.
- Pairing: a phone types the TV's six-digit code once (shown above the first QR code and always in
  Settings → Phone). Forget phones makes a new code. Pairing can be switched off.
- Settings → Phone: pairing, typing the phone's text at once, when the QR code closes (off, 5–60 s,
  20 s by default) and where it is (top, left, right).

### Changed

- The clipboard is held in memory by the app's own service (port 11011), not in a file; up to 4096
  bytes.
- Shorter button labels, so that they fit (Коп., Вст. and the like).
- The keyboard's lines are put in by the app's binary instead of the root script, which is much
  shorter now.

## [0.1.0] - 2026-12-30

### Added

- Copy and Paste in LG's on-screen keyboard, next to its clear button, switched from the panel. Copy
  takes the text of the field being typed in (the field's own text in web apps, what was typed in
  SDL apps), up to 2048 bytes; Paste types it into a field of any app. Nothing for password fields.
- The change is made on the TV, in memory, to the TV's own keyboard files, and only to keyboards it
  was tried on (webOS TV Lite 7.4, firmware 04.42.26); no part of LG's keyboard is shipped.
- Start with TV: the buttons at every boot.
- The panel: the clipboard's size and the start of its text, Clear, the keyboard's state.
- The panel in English, Russian, German, Spanish, French, Polish, Serbian and Ukrainian; the
  buttons in the language the keyboard is set to (the same eight, English for the others).
