# Third-party notices

WebOCU Clipboard is MIT-licensed (see LICENSE). The package and the binaries also carry the components
below. The licence texts are in the package's `licenses/` folder, each taken from the component's
own source.

## The app

| Component | Licence | Where |
|---|---|---|
| [SDL-webOS](https://github.com/webosbrew/SDL-webOS) 2.30.12 (`release-2.30.12-webos.6`), SDL 2 with webOS support, plus `tools/sdl-webos-clipboard.patch` (WebOCU Dock's patch with WebOCU Shades' additions) | zlib | `lib/libSDL2-2.0.so.0` |
| [png](https://crates.io/crates/png) and its dependencies (fdeflate, flate2, miniz_oxide, crc32fast, adler2, bitflags, simd-adler32) | MIT or Apache-2.0 | linked into the binary |
| [ab_glyph](https://crates.io/crates/ab_glyph) (with ab_glyph_rasterizer, owned_ttf_parser, ttf-parser) | Apache-2.0 / MIT or Apache-2.0 | linked into the binary |
| [serde_json](https://crates.io/crates/serde_json), [libc](https://crates.io/crates/libc) | MIT or Apache-2.0 | linked into the binary |
| [qrcodegen](https://crates.io/crates/qrcodegen) 1.8 (Project Nayuki's QR Code generator), the QR codes | MIT | linked into the binary; `licenses/qrcodegen-LICENSE.txt` |
| The glyphs `assets/svg/icon-{x,clipboard,eraser,qr}.svg` ([Lucide](https://lucide.dev)), rendered into `assets/icon-*.png` | ISC | linked into the binary; `licenses/lucide-LICENSE.txt` |
| The glyphs `assets/svg/key-{copy,paste}.svg` and `icon-qr.svg` ([Lucide](https://lucide.dev)), rendered into `assets/keys/{4k,2k,hd}/` (60, 30 and 20 px; #E6E6E6, and #4C5059 for the focus, `_f`) for the keyboard's buttons | ISC | linked into the binary; `licenses/lucide-LICENSE.txt` |
| The glyphs `assets/svg/icon-{app,common,look,about}.svg`: WebOCU Dock's own | MIT | linked into the binary |
| The app icons `pkg/icon.png` and `pkg/largeIcon.png` | MIT (WebOCU Clipboard's own) | the package |

## The keyboard library (`helpers/src/clipkbd.c`)

`lib/libclipkbd.so` is this project's own (MIT), built with the webOS NDK by `tools/build-hook.sh`;
it links only the TV's libc and libdl.

## LG's keyboard

Not shipped. `pkg/scripts/clipboard.sh` copies the TV's own keyboard files at run time and adds this
app's lines to the copies on the TV; neither this repository nor the package holds LG's QML files,
changed or not. The keyboard's start script, `/lib/systemd/system/scripts/maliit-server.sh`
(Copyright LG Electronics, Inc., Apache-2.0), is changed the same way, on the TV, with one line
replaced.

Not shipped either: the TV's own libraries (libhelpers, glib, Wayland, EGL/GLES, glibc) and fonts
(LG Smart UI) are used from the TV at run time.

SDL's licence (zlib):

> This software is provided 'as-is', without any express or implied warranty. In no event will the
> authors be held liable for any damages arising from the use of this software.
>
> Permission is granted to anyone to use this software for any purpose, including commercial
> applications, and to alter it and redistribute it freely, subject to the following restrictions:
>
> 1. The origin of this software must not be misrepresented; you must not claim that you wrote the
>    original software. If you use this software in a product, an acknowledgment in the product
>    documentation would be appreciated but is not required.
> 2. Altered source versions must be plainly marked as such, and must not be misrepresented as being
>    the original software.
> 3. This notice may not be removed or altered from any source distribution.

The altered SDL source is marked: the patch's changes carry "WebOCU Dock" and "WebOCU Shades"
comments.
