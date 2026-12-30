# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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
