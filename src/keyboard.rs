//! LG's keyboard with Copy, QR and Paste: `webocu-clipboard --keyboard <qml dir> <maliit-server.sh>
//! <work dir> <settings.json>`, which scripts/clipboard.sh runs as root before it mounts the copies.
//! The keyboard's QML files are LG's and are not part of this app: clipboard.sh has copied the folder
//! to <work dir>/qml, and this puts the app's lines into two of the copies and writes a copy of the
//! keyboard's start script. The lines go in at lines of LG's files that must each be found exactly
//! once (anchors); one missed or met twice changes nothing, and the answer (stderr, exit 3) names it.
//!
//!   keyboard-common/BottomArea.qml   Copy, QR and Paste left of the space bar, where the bottom row
//!                                    has an empty cell under the left column (it holds More or Back
//!                                    instead while the word predictions do), with the remote's
//!                                    navigation and focus; images, no text, as LG's space bar
//!   view-global/NormalKeyboard.qml   what the buttons do: field.txt in <work dir> and the service on
//!                                    127.0.0.1:<webPort>; and the wait for a phone's text, typed into
//!                                    the field
//!   <work dir>/maliit-server.sh      the start script with <work dir>/libclipkbd.so first in its
//!                                    LD_PRELOAD
//!   <work dir>/qml/webocu-clipboard  the buttons' images (IMAGES)

use crate::prefs::Prefs;
use std::os::unix::fs::PermissionsExt;

pub const BOTTOM: &str = "keyboard-common/BottomArea.qml";
pub const NKB: &str = "view-global/NormalKeyboard.qml";

/// The buttons' images, as LG has its own: one size for each of the keyboard's resolutions (4k, 2k,
/// hd), `_f` the one on the focus (Lucide glyphs; THIRD_PARTY_NOTICES.md).
const IMAGES: [(&str, &[u8]); 18] = [
    ("4k/copy.png", include_bytes!("../assets/keys/4k/copy.png")),
    ("4k/copy_f.png", include_bytes!("../assets/keys/4k/copy_f.png")),
    ("4k/qr.png", include_bytes!("../assets/keys/4k/qr.png")),
    ("4k/qr_f.png", include_bytes!("../assets/keys/4k/qr_f.png")),
    ("4k/paste.png", include_bytes!("../assets/keys/4k/paste.png")),
    ("4k/paste_f.png", include_bytes!("../assets/keys/4k/paste_f.png")),
    ("2k/copy.png", include_bytes!("../assets/keys/2k/copy.png")),
    ("2k/copy_f.png", include_bytes!("../assets/keys/2k/copy_f.png")),
    ("2k/qr.png", include_bytes!("../assets/keys/2k/qr.png")),
    ("2k/qr_f.png", include_bytes!("../assets/keys/2k/qr_f.png")),
    ("2k/paste.png", include_bytes!("../assets/keys/2k/paste.png")),
    ("2k/paste_f.png", include_bytes!("../assets/keys/2k/paste_f.png")),
    ("hd/copy.png", include_bytes!("../assets/keys/hd/copy.png")),
    ("hd/copy_f.png", include_bytes!("../assets/keys/hd/copy_f.png")),
    ("hd/qr.png", include_bytes!("../assets/keys/hd/qr.png")),
    ("hd/qr_f.png", include_bytes!("../assets/keys/hd/qr_f.png")),
    ("hd/paste.png", include_bytes!("../assets/keys/hd/paste.png")),
    ("hd/paste_f.png", include_bytes!("../assets/keys/hd/paste_f.png")),
];

/// `--keyboard`: the copies in `work`, or none and why.
pub fn main(qml: &str, start: &str, work: &str, settings: &str) -> i32 {
    let service = format!("http://127.0.0.1:{}", Prefs::load(Some(settings.to_string())).service("webPort"));
    match write(qml, start, work, &service) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            3
        }
    }
}

/// All three changed before any is written; then the images.
fn write(qml: &str, start: &str, work: &str, service: &str) -> Result<(), String> {
    let read = |p: &str| std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"));
    let bottom = patch_bottom(&read(&format!("{qml}/{BOTTOM}"))?, work)?;
    let nkb = patch_nkb(&read(&format!("{qml}/{NKB}"))?, service, work)?;
    let sh = patch_start(&read(start)?, work)?;
    let put = |p: String, text: String| std::fs::write(&p, text).map_err(|e| format!("{p}: {e}"));
    put(format!("{work}/qml/{BOTTOM}"), bottom)?;
    put(format!("{work}/qml/{NKB}"), nkb)?;
    put(format!("{work}/maliit-server.sh"), sh)?;
    std::fs::set_permissions(format!("{work}/maliit-server.sh"), std::fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("{work}/maliit-server.sh: {e}"))?;
    for (name, png) in IMAGES {
        let p = format!("{work}/qml/webocu-clipboard/{name}");
        let dir = &p[..p.rfind('/').unwrap_or(0)];
        std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&p, png)).map_err(|e| format!("{p}: {e}"))?;
    }
    Ok(())
}

/// How often each anchor of a file was met: each must be met once.
struct Met(Vec<(&'static str, usize)>);

impl Met {
    fn new(names: &[&'static str]) -> Met {
        Met(names.iter().map(|&n| (n, 0)).collect())
    }

    fn hit(&mut self, name: &str) {
        if let Some(m) = self.0.iter_mut().find(|m| m.0 == name) {
            m.1 += 1;
        }
    }

    fn check(self, text: String) -> Result<String, String> {
        let bad: Vec<String> = self.0.iter().filter(|m| m.1 != 1).map(|m| format!("anchor {}: {}", m.0, m.1)).collect();
        if bad.is_empty() {
            Ok(text)
        } else {
            Err(bad.join(", "))
        }
    }
}

/// BottomArea.qml: the three buttons in the empty cell left of the space bar (a Rectangle, shown
/// while More and Back are not), and the remote's way to them: down from the left column, left from
/// the space bar, right from the last arrow.
fn patch_bottom(src: &str, work: &str) -> Result<String, String> {
    let mut met = Met::new(&["signals", "focusin", "cell", "down", "space", "arrow"]);
    let mut out = String::new();
    for line in src.split_inclusive('\n') {
        let indent = &line[..line.len() - line.trim_start().len()];
        match line.trim() {
            "function setFocusIn(item) {" => {
                met.hit("focusin");
                out += FOCUS_ROW;
                out += line;
            }
            r#"KeyNavigation.left: moreButton.state !== "Disable" ? moreButton : meetLeftBoundary()"# => {
                met.hit("space");
                out += &format!("{indent}KeyNavigation.left: spacingButton.visible ? pasteButton : (moreButton.state !== \"Disable\" ? moreButton : meetLeftBoundary())\n");
            }
            r#"KeyNavigation.right: moreButton.state !== "Disable" ? moreButton : spaceButton"# => {
                met.hit("arrow");
                out += &format!("{indent}KeyNavigation.right: spacingButton.visible ? copyButton : (moreButton.state !== \"Disable\" ? moreButton : spaceButton)\n");
            }
            t => {
                out += line;
                match t {
                    "signal pressBack()" => {
                        met.hit("signals");
                        out += &SIGNALS.replace("$WORK", work);
                    }
                    "visible: !(showMoreButton || showBackButton)" => {
                        met.hit("cell");
                        out += &buttons();
                    }
                    "function setKeyNavigation(column) {" => {
                        met.hit("down");
                        out += DOWN;
                    }
                    _ => {}
                }
            }
        }
    }
    met.check(out)
}

/// NormalKeyboard.qml: what the three buttons do, in the bottom area's own block.
fn patch_nkb(src: &str, service: &str, work: &str) -> Result<String, String> {
    let mut met = Met::new(&["connect"]);
    let mut out = String::new();
    for line in src.split_inclusive('\n') {
        out += line;
        if line.trim() == "onPressBack:root.setToDefault()" {
            met.hit("connect");
            out += "        Component.onCompleted: {                    // WebOCU Clipboard\n";
            out += &HANDLERS.replace("$SERVICE", service).replace("$WORK", work);
            out += "        }\n";
        }
    }
    met.check(out)
}

/// The start script with the library in front of what LG preloads.
fn patch_start(src: &str, work: &str) -> Result<String, String> {
    let mut met = Met::new(&["LD_PRELOAD"]);
    let mut out = String::new();
    for line in src.split_inclusive('\n') {
        match line.strip_prefix("export LD_PRELOAD=") {
            Some(v) => {
                met.hit("LD_PRELOAD");
                out += &format!("export CLIPKBD_DIR={work}   # WebOCU Clipboard\n");
                out += &format!("export LD_PRELOAD=\"{work}/libclipkbd.so {}\"\n", v.trim_end().replace('"', ""));
            }
            None => out += line,
        }
    }
    met.check(out)
}

/// Copy, QR and Paste in a row that fills the empty cell.
fn buttons() -> String {
    ROW_HEAD.to_string()
        + &[
            button("copy", "Copy", "root.clipWord(0)", "moveCursorRightButton", "qrButton", "0.36"),
            button("qr", "Qr", "\"QR\"", "copyButton", "pasteButton", "0.28"),
            button("paste", "Paste", "root.clipWord(1)", "qrButton", "spaceButton", "0.36"),
        ]
        .join("\n")
        + "            }\n"
}

/// One of the buttons: its id (and its images' name), its signal's word, what the voice guide says,
/// the buttons left and right of it, its share of the row.
fn button(id: &str, word: &str, speak: &str, left: &str, right: &str, share: &str) -> String {
    BUTTON
        .replace("$ID", id)
        .replace("$WORD", word)
        .replace("$SPEAK", speak)
        .replace("$LEFT", left)
        .replace("$RIGHT", right)
        .replace("$SHARE", share)
}

const SIGNALS: &str = r#"    signal clickCopyButton()    // WebOCU Clipboard
    signal clickQrButton()      // WebOCU Clipboard
    signal clickPasteButton()   // WebOCU Clipboard

    // WebOCU Clipboard: what the voice guide says for Copy (0) and Paste (1), in the language the
    // keyboard is set to, English for a language not here. langCode is main.qml's, read as
    // LeftFunctionArea reads it.
    function clipWord(i) {
        var words = {
            "en": ["Copy", "Paste"],
            "ru": ["Копировать", "Вставить"],
            "de": ["Kopieren", "Einfügen"],
            "es": ["Copiar", "Pegar"],
            "fr": ["Copier", "Coller"],
            "pl": ["Kopiuj", "Wklej"],
            "sr": ["Копирај", "Налепи"],
            "uk": ["Копіювати", "Вставити"]
        };
        var lang = typeof langCode === "string" ? langCode.substring(0, 2) : "";
        return (words[lang] || words["en"])[i];
    }

    // WebOCU Clipboard: a button's image for the keyboard's resolution, as style.getImage picks LG's;
    // name_f is the one on the focus.
    function clipImage(name) {
        var res = style.resolution === style.resolution_4k ? "4k" : style.resolution === style.resolution_2k ? "2k" : "hd";
        return "file://$WORK/qml/webocu-clipboard/" + res + "/" + name + ".png";
    }
"#;

const FOCUS_ROW: &str = r#"    function setFocusInRow(item, name) {   // WebOCU Clipboard: a button in the cell left of the space bar
        root.focusItem(item, spacingButton.x + clipRow.x + item.x + root.xOffset, spacingButton.y + clipRow.y + item.y + root.yOffset);
        root.focusImage(clipImage(name + "_f"));
    }

"#;

const ROW_HEAD: &str = r#"
            /* Copy, QR and Paste (WebOCU Clipboard) */
            Row {
                id: clipRow
                width: parent.width
                height: parent.height
                spacing: style.bottom.navCellSpace

"#;

const BUTTON: &str = r#"                ButtonBase {
                    id: $IDButton
                    objectName: "$IDButton"
                    buttonStyle: style.panelButton
                    image: root.clipImage("$ID")
                    audioText: $SPEAK
                    onTtsService: root.ttsService(text)
                    onReleased: click$WORDButton()
                    width: (parent.width - 2 * clipRow.spacing) * $SHARE
                    height: parent.height
                    onStateChanged: {
                        switch(state) {
                            case "Focus":
                            case "Select":
                                root.setFocusInRow($IDButton, "$ID");
                                break;
                            default:
                                break;
                        }
                    }
                    onExited: root.focusOut()

                    property int row: 4
                    KeyNavigation.left: $LEFT
                    KeyNavigation.right: $RIGHT
                    Keys.onPressed: {
                        if (event.key === Qt.Key_Up) {
                            meetTopBoundary(-1);
                            event.accepted = true;
                        } else if (event.key === Qt.Key_Down) {
                            meetBottomBoundary();
                            event.accepted = true;
                        }
                    }
                }
"#;

const DOWN: &str = r#"        if (column === -1 && spacingButton.visible) {   // WebOCU Clipboard: down from the left column
            copyButton.focus = true;
            root.preColumn = 0;
            return;
        }
"#;

const HANDLERS: &str = r#"            clickCopyButton.connect(function() {    // WebOCU Clipboard: the field's text into the clipboard
                var get = new XMLHttpRequest();
                get.onreadystatechange = function() {
                    if (get.readyState !== XMLHttpRequest.DONE || get.responseText.length === 0)
                        return;                     // an empty field leaves the clipboard as it is
                    var put = new XMLHttpRequest(); // the service keeps clipLimit bytes of it
                    put.open("PUT", "$SERVICE/clip");
                    put.send(get.responseText);
                };
                get.open("GET", "file://$WORK/field.txt");
                get.send();
            });
            clickPasteButton.connect(function() {   // WebOCU Clipboard: the clipboard typed into the field
                var get = new XMLHttpRequest();
                get.onreadystatechange = function() {
                    if (get.readyState === XMLHttpRequest.DONE && get.status === 200 && get.responseText.length > 0)
                        root.textKeyPressed(get.responseText);
                };
                get.open("GET", "$SERVICE/clip");
                get.send();
            });
            var typing = false;                     // WebOCU Clipboard: a phone's text typed into the field;
            function typed() {                      // the service answers within a minute, then again
                typing = true;
                var get = new XMLHttpRequest();
                get.onreadystatechange = function() {
                    if (get.readyState !== XMLHttpRequest.DONE)
                        return;
                    if (get.status === 200 && get.responseText.length > 0)
                        root.textKeyPressed(get.responseText);
                    if (get.status === 200 || get.status === 204)
                        typed();
                    else
                        typing = false;             // no service: QR starts it again
                };
                get.open("GET", "$SERVICE/typed");
                get.send();
            }
            typed();
            clickQrButton.connect(function() {      // WebOCU Clipboard: the QR window, with the page's address
                var get = new XMLHttpRequest();
                get.open("GET", "$SERVICE/qr");
                get.send();
                if (!typing)
                    typed();
            });
"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// This test's own stand-ins for LG's files: only the lines the change looks for, in the order of
    /// LG's files, no LG code.
    const BOTTOM_IN: &str = r#"Item {
    id: root
    signal pressMore()
    signal pressBack()

    function setFocusIn(item) {
        root.focusItem(item, item.x + root.xOffset, item.y + root.yOffset);
    }

    Row {
        id: row
        Rectangle {
            id:spacingButton
            visible: !(showMoreButton || showBackButton)
        }

        ButtonBase {
            id: moreButton
            visible: showMoreButton || showBackButton
            KeyNavigation.left: moveCursorRightButton
            KeyNavigation.right: spaceButton
        }

        ButtonBase {
            id: spaceButton
            KeyNavigation.left: moreButton.state !== "Disable" ? moreButton : meetLeftBoundary()
            KeyNavigation.right: moveCursorLeftButton
        }

        Row {
            ButtonBase {
                id: moveCursorLeftButton
            }
            RightButtonBase {
                id: moveCursorRightButton
                KeyNavigation.right: moreButton.state !== "Disable" ? moreButton : spaceButton
            }
        }
    }

    function setKeyNavigation(column) {
        if (column === -1 && moreButton.visible) {
            moreButton.focus = true;
        }
    }
}
"#;
    const NKB_IN: &str = r#"Item {
    id: root
    RightFunctionArea {
        id: rightFunctionArea
        Component.onCompleted: {
            clickClearAllButton.connect(clearAllPressed);
        }
    }

    BottomArea {
        id: bottomArea
        onPressBack:root.setToDefault()

        onMeetBottomBoundary: root.meetBottomBoundary()
    }
}
"#;
    const SH_IN: &str = "#!/bin/sh\nexport XDG_RUNTIME_DIR=/tmp/xdg\nexport LD_PRELOAD=/usr/lib/libsystrim.so.3\nexec /usr/bin/MaliitServer\n";
    const SERVICE: &str = "http://127.0.0.1:11011";
    const WORK: &str = "/tmp/webocu.clipboard";

    fn count(text: &str, s: &str) -> usize {
        text.matches(s).count()
    }

    /// The number of the first line with `s`.
    fn line(text: &str, s: &str) -> usize {
        text.lines().position(|l| l.contains(s)).unwrap_or_else(|| panic!("no `{s}`")) + 1
    }

    #[test]
    fn left_of_the_space_bar() {
        let b = patch_bottom(BOTTOM_IN, WORK).unwrap();
        assert_eq!(line(&b, "signal clickCopyButton()"), line(&b, "signal pressBack()") + 1);
        assert!(line(&b, "function setFocusInRow(item, name)") < line(&b, "function setFocusIn(item)"));
        let (cell, more) = (line(&b, "id:spacingButton"), line(&b, "id: moreButton"));
        let (row, copy, qr, paste) = (
            line(&b, "id: clipRow"),
            line(&b, "id: copyButton"),
            line(&b, "id: qrButton"),
            line(&b, "id: pasteButton"),
        );
        assert!(cell < row && row < copy && copy < qr && qr < paste && paste < more, "in the empty cell, in order");
        let cell_end: Vec<&str> = b.lines().skip(more - 5).take(3).map(str::trim).collect();
        assert_eq!(cell_end, ["}", "}", ""], "the row and the cell closed before More");
        assert_eq!(count(&b, "spacing: style.bottom.navCellSpace"), 1, "as narrow as the arrows'");
        assert_eq!(
            (count(&b, "* 0.36\n"), count(&b, "* 0.28\n")),
            (2, 1),
            "Copy, QR and Paste: 36, 28 and 36 % of the cell"
        );
        for (from, to) in [
            ("copy", "left: moveCursorRightButton"),
            ("copy", "right: qrButton"),
            ("qr", "left: copyButton"),
            ("qr", "right: pasteButton"),
            ("paste", "left: qrButton"),
            ("paste", "right: spaceButton"),
        ] {
            assert_eq!(
                count(&b, &format!("KeyNavigation.{to}\n")) - count(BOTTOM_IN, &format!("KeyNavigation.{to}\n")),
                1,
                "{from} {to}"
            );
        }
        assert_eq!(
            count(&b, "KeyNavigation.left: spacingButton.visible ? pasteButton : (moreButton"),
            1,
            "space: left to Paste"
        );
        assert_eq!(
            count(&b, "KeyNavigation.right: spacingButton.visible ? copyButton : (moreButton"),
            1,
            "the arrow: on to Copy"
        );
        assert_eq!(count(&b, "meetLeftBoundary()"), 1, "the rest of the space bar's line as it was");
        assert_eq!(
            line(&b, "if (column === -1 && spacingButton.visible)"),
            line(&b, "function setKeyNavigation(column)") + 1
        );
        assert_eq!(count(&b, "root.setFocusInRow("), 3);
        assert_eq!(count(&b, "root.focusImage(clipImage(name + \"_f\"));"), 1, "the dark image on the focus");
        assert_eq!(count(&b, "buttonStyle: style.panelButton"), 3, "the look of the row's other buttons");
        assert_eq!(count(&b, "meetTopBoundary(-1);"), 3, "up: the left column");
        for id in ["copy", "qr", "paste"] {
            assert_eq!(count(&b, &format!("image: root.clipImage(\"{id}\")\n")), 1, "{id}: its image");
            assert_eq!(count(&b, &format!("root.setFocusInRow({id}Button, \"{id}\");")), 1, "{id}: its focus image");
        }
        assert_eq!(count(&b, "text: "), 0, "images, no text");
        assert_eq!(
            (
                count(&b, "audioText: root.clipWord(0)"),
                count(&b, "audioText: root.clipWord(1)"),
                count(&b, "audioText: \"QR\"")
            ),
            (1, 1, 1),
            "the voice guide: words"
        );
        assert_eq!(count(&b, "\"file:///tmp/webocu.clipboard/qml/webocu-clipboard/\" + res"), 1, "the images in WORK");
        assert_eq!(count(&b, "signal click"), 3);
        assert_eq!(b.lines().filter(|l| l.trim_start().starts_with('"') && l.contains("\": [")).count(), 8);
        assert_eq!(count(&b, r#""ru": ["Копировать", "Вставить"]"#), 1);
        assert_eq!(count(&b, "voiceButton") + count(&b, "root.buttonStyle"), 0, "nothing of another file's");
    }

    #[test]
    fn the_handlers() {
        let n = patch_nkb(NKB_IN, SERVICE, WORK).unwrap();
        assert!(line(&n, "id: bottomArea") < line(&n, "clickCopyButton.connect"), "in the bottom area's block");
        assert_eq!(
            line(&n, "Component.onCompleted: {                    // WebOCU Clipboard"),
            line(&n, "onPressBack:") + 1
        );
        assert!(line(&n, "clickQrButton.connect") < line(&n, "onMeetBottomBoundary"));
        assert_eq!(count(&n, "Button.connect(function"), 3);
        assert_eq!(count(&n, "\"file:///tmp/webocu.clipboard/field.txt\""), 1, "Copy reads field.txt in WORK");
        assert_eq!(count(&n, "\"http://127.0.0.1:11011/clip\""), 2, "Copy and Paste: the service's clipboard");
        assert_eq!((count(&n, "\"GET\", \"http://127.0.0.1:11011/qr\""), count(&n, "onreadystatechange")), (1, 3));
        assert_eq!(count(&n, "\"GET\", \"http://127.0.0.1:11011/typed\""), 1, "a phone's text: always awaited");
        assert_eq!(n.lines().filter(|l| l.trim() == "typed();").count(), 3);
        assert_eq!(count(&n, "root.textKeyPressed(get.responseText);"), 2, "Paste and a phone's text");
        assert_eq!(count(&n, "put.send(get.responseText);"), 1, "the whole field: the service cuts it");
        assert_eq!(count(&n, "$"), 0, "nothing left to fill in");
        assert_eq!(n.matches('{').count(), n.matches('}').count(), "every block closed");
    }

    /// Each button's two images in each resolution, as big as LG's keyboard there (60, 30, 20 pixels
    /// square: the 4k size over 1, 2 and 3).
    #[test]
    fn the_images() {
        for res in ["4k", "2k", "hd"] {
            for id in ["copy", "qr", "paste"] {
                for name in [format!("{res}/{id}.png"), format!("{res}/{id}_f.png")] {
                    let png = IMAGES.iter().find(|i| i.0 == name).unwrap_or_else(|| panic!("no {name}")).1;
                    let side = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
                    let want = match res {
                        "4k" => 60,
                        "2k" => 30,
                        _ => 20,
                    };
                    assert_eq!((&png[1..4], side(16), side(20)), (&b"PNG"[..], want, want), "{name}");
                }
            }
        }
    }

    #[test]
    fn the_start_script() {
        let s = patch_start(SH_IN, WORK).unwrap();
        let want = "#!/bin/sh\nexport XDG_RUNTIME_DIR=/tmp/xdg\nexport CLIPKBD_DIR=/tmp/webocu.clipboard   # WebOCU Clipboard\nexport LD_PRELOAD=\"/tmp/webocu.clipboard/libclipkbd.so /usr/lib/libsystrim.so.3\"\nexec /usr/bin/MaliitServer\n";
        assert_eq!(s, want);
    }

    #[test]
    fn anchors_met_once_or_nothing() {
        let twice = BOTTOM_IN.replacen("signal pressBack()", "signal pressBack()\n    signal pressBack()", 1);
        assert_eq!(patch_bottom(&twice, WORK), Err("anchor signals: 2".into()));
        let none = NKB_IN.replace("        onPressBack:root.setToDefault()\n", "");
        assert_eq!(patch_nkb(&none, SERVICE, WORK), Err("anchor connect: 0".into()));
        assert_eq!(patch_start("exec x\n", WORK), Err("anchor LD_PRELOAD: 0".into()));
        let other = BOTTOM_IN.replace("meetLeftBoundary()", "meetLeftEdge()");
        assert_eq!(patch_bottom(&other, WORK), Err("anchor space: 0".into()));
        let both = BOTTOM_IN.replace("    function setKeyNavigation(column) {\n", "");
        assert_eq!(patch_bottom(&both, WORK), Err("anchor down: 0".into()));
    }

    /// The command: the copies written, the originals left as they are; qmllint reads them when there
    /// is one (the build image has it).
    #[test]
    fn the_copies() {
        let t = std::env::temp_dir().join(format!("webocu-keyboard-{}", std::process::id()));
        let (qml, work) = (t.join("qml"), t.join("work"));
        for d in [
            qml.join("keyboard-common"),
            qml.join("view-global"),
            work.join("qml/keyboard-common"),
            work.join("qml/view-global"),
        ] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(qml.join(BOTTOM), BOTTOM_IN).unwrap();
        std::fs::write(qml.join(NKB), NKB_IN).unwrap();
        std::fs::write(t.join("maliit-server.sh"), SH_IN).unwrap();
        std::fs::write(t.join("settings.json"), r#"{"webPort": 12000}"#).unwrap();
        let s = |p: &std::path::Path| p.to_str().unwrap().to_string();
        let w = s(&work);
        assert_eq!(main(&s(&qml), &s(&t.join("maliit-server.sh")), &w, &s(&t.join("settings.json"))), 0);
        let nkb = std::fs::read_to_string(work.join("qml").join(NKB)).unwrap();
        assert_eq!(count(&nkb, "\"http://127.0.0.1:12000/clip\""), 2, "the port from the settings");
        assert_eq!(count(&nkb, &format!("\"file://{w}/field.txt\"")), 1);
        let sh = work.join("maliit-server.sh");
        assert_eq!(std::fs::metadata(&sh).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(std::fs::read_to_string(qml.join(BOTTOM)).unwrap(), BOTTOM_IN, "the original untouched");
        for (name, png) in IMAGES {
            assert_eq!(std::fs::read(work.join("qml/webocu-clipboard").join(name)).unwrap(), png, "{name}");
        }
        if let Ok(out) = std::process::Command::new("qmllint")
            .arg(work.join("qml").join(BOTTOM))
            .arg(work.join("qml").join(NKB))
            .output()
        {
            assert!(out.status.success(), "qmllint: {}", String::from_utf8_lossy(&out.stderr));
        }
        std::fs::write(qml.join(NKB), "Item {}\n").unwrap();
        std::fs::write(work.join("qml").join(BOTTOM), "as it was\n").unwrap();
        assert_eq!(main(&s(&qml), &s(&t.join("maliit-server.sh")), &w, "/none"), 3);
        assert_eq!(std::fs::read_to_string(work.join("qml").join(BOTTOM)).unwrap(), "as it was\n", "nothing written");
        std::fs::remove_dir_all(&t).unwrap();
    }
}
