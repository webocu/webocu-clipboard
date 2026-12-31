//! LG's keyboard with Copy, QR and Paste: `webocu-clipboard --keyboard <qml dir> <maliit-server.sh>
//! <work dir> <settings.json>`, which scripts/clipboard.sh runs as root before it mounts the copies.
//! The keyboard's QML files are LG's and are not part of this app: clipboard.sh has copied the folder
//! to <work dir>/qml, and this puts the app's lines into two of the copies and writes a copy of the
//! keyboard's start script. The lines go in at lines of LG's files that must each be found exactly
//! once (anchors); one missed or met twice changes nothing, and the answer (stderr, exit 3) names it.
//!
//!   keyboard-common/RightFunctionArea.qml   Clear all shares its row with Copy, QR and Paste (28, 26,
//!                                           20, 26 % of it), with the remote's navigation and focus
//!   view-global/NormalKeyboard.qml          what the buttons do: field.txt in <work dir> and the
//!                                           service on 127.0.0.1:<webPort>; and the wait for a phone's
//!                                           text, typed into the field
//!   <work dir>/maliit-server.sh             the start script with <work dir>/libclipkbd.so first in
//!                                           its LD_PRELOAD

use crate::prefs::Prefs;
use std::os::unix::fs::PermissionsExt;

pub const RFA: &str = "keyboard-common/RightFunctionArea.qml";
pub const NKB: &str = "view-global/NormalKeyboard.qml";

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

/// All three changed before any is written.
fn write(qml: &str, start: &str, work: &str, service: &str) -> Result<(), String> {
    let read = |p: &str| std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"));
    let rfa = patch_rfa(&read(&format!("{qml}/{RFA}"))?)?;
    let nkb = patch_nkb(&read(&format!("{qml}/{NKB}"))?, service, work)?;
    let sh = patch_start(&read(start)?, work)?;
    let put = |p: String, text: String| std::fs::write(&p, text).map_err(|e| format!("{p}: {e}"));
    put(format!("{work}/qml/{RFA}"), rfa)?;
    put(format!("{work}/qml/{NKB}"), nkb)?;
    put(format!("{work}/maliit-server.sh"), sh)?;
    std::fs::set_permissions(format!("{work}/maliit-server.sh"), std::fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("{work}/maliit-server.sh: {e}"))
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

/// RightFunctionArea.qml: Clear all shares its row with Copy, QR and Paste. Each piece of the result
/// is one line of LG's file with what goes in before and after it.
fn patch_rfa(src: &str) -> Result<String, String> {
    let mut met = Met::new(&["signals", "focusin", "comment", "clear", "width", "focus", "up", "navrow", "release"]);
    let mut out: Vec<String> = Vec::new();
    let (mut prev, mut in_clear, mut after_select) = ("", false, false);
    for line in src.split_inclusive('\n') {
        let t = line.trim();
        let mut piece = String::new();
        match t {
            // the three buttons before navRow's `Row {`, the line before this one
            "id: navRow" if prev == "Row {" => {
                met.hit("navrow");
                let row = out.pop().unwrap_or_default();
                out.push(buttons());
                out.push(row);
            }
            "function setFocusIn(item) {" => {
                met.hit("focusin");
                piece += FOCUS_ROW;
            }
            "id: clearAllButton" => {
                met.hit("clear");
                in_clear = true;
            }
            _ => {}
        }
        if t == "/* Clear-All button */" {
            // the comment becomes the head of the row
            met.hit("comment");
            out.push(ROW_HEAD.to_string());
            prev = t;
            continue;
        }
        if in_clear && t == "width: root.width" {
            met.hit("width");
            piece += &line.replacen("width: root.width", "width: (root.width - 3 * clipRow.spacing) * 0.28", 1);
        } else if in_clear && t == "root.setFocusIn(clearAllButton);" {
            met.hit("focus");
            piece += &line.replacen("setFocusIn", "setFocusInRow", 1);
        } else {
            piece += line;
        }
        if t == "signal clickClearAllButton()" {
            met.hit("signals");
            piece += SIGNALS;
        }
        if in_clear && t == r#"KeyNavigation.up: (voiceButton.state !== "Disable") ? voiceButton : enterButton"# {
            met.hit("up");
            in_clear = false;
            let indent = &line[..line.len() - line.trim_start().len()];
            piece += &format!("{indent}KeyNavigation.right: copyButton\n");
        }
        if after_select && t == r#"clearAllButton.state = "Focus";"# {
            met.hit("release");
            piece += RELEASE;
        }
        after_select = t == r#"else if (isReleased && (clearAllButton.state === "Select"))"#;
        out.push(piece);
        prev = t;
    }
    met.check(out.concat())
}

/// NormalKeyboard.qml: what the three buttons do, after Clear all's.
fn patch_nkb(src: &str, service: &str, work: &str) -> Result<String, String> {
    let mut met = Met::new(&["connect"]);
    let mut out = String::new();
    for line in src.split_inclusive('\n') {
        out += line;
        if line.trim() == "clickClearAllButton.connect(clearAllPressed);" {
            met.hit("connect");
            out += &HANDLERS.replace("$SERVICE", service).replace("$WORK", work);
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

/// Copy, QR and Paste, and the end of the row Clear all begins.
fn buttons() -> String {
    [
        button("copy", "Copy", "root.clipLabel(0)", "clearAllButton", "qrButton", "0.26"),
        button("qr", "Qr", "\"QR\"", "copyButton", "pasteButton", "0.2"),
        button("paste", "Paste", "root.clipLabel(1)", "qrButton", "", "0.26"),
    ]
    .join("\n")
        + "        }\n\n"
}

/// One of the buttons: its id, its signal's word, its label, the buttons left and right of it (none:
/// ""), its share of the row.
fn button(id: &str, word: &str, text: &str, left: &str, right: &str, share: &str) -> String {
    let mut b = BUTTON
        .replace("$ID", id)
        .replace("$WORD", word)
        .replace("$TEXT", text)
        .replace("$LEFT", left)
        .replace("$SHARE", share);
    if !right.is_empty() {
        b += &format!("            KeyNavigation.right: {right}\n");
    }
    b + "        }\n"
}

const SIGNALS: &str = r#"    signal clickCopyButton()    // WebOCU Clipboard
    signal clickQrButton()      // WebOCU Clipboard
    signal clickPasteButton()   // WebOCU Clipboard

    // WebOCU Clipboard: Copy (0) and Paste (1) in the language the keyboard is set to, English for a
    // language not here; short, as the buttons are narrow. langCode is main.qml's, read as
    // LeftFunctionArea reads it.
    function clipLabel(i) {
        var labels = {
            "en": ["Copy", "Paste"],
            "ru": ["Коп.", "Вст."],
            "de": ["Kop.", "Einf."],
            "es": ["Copiar", "Pegar"],
            "fr": ["Copier", "Coller"],
            "pl": ["Kopiuj", "Wklej"],
            "sr": ["Коп.", "Нал."],
            "uk": ["Коп.", "Вст."]
        };
        var lang = typeof langCode === "string" ? langCode.substring(0, 2) : "";
        return (labels[lang] || labels["en"])[i];
    }
"#;

const FOCUS_ROW: &str = r#"    function setFocusInRow(item) {   // WebOCU Clipboard
        root.focusItem(item, clipRow.x + item.x + root.xOffset, clipRow.y + item.y + root.yOffset);
    }

"#;

const ROW_HEAD: &str = r#"        /* Clear-All button, then Copy, QR and Paste (WebOCU Clipboard) */
        Row {
        id: clipRow
        width: root.width
        height: style.right.cellHeight
        spacing: style.right.cellSpace

"#;

const BUTTON: &str = r#"        ButtonBase {
            id: $IDButton
            objectName: "$IDButton"
            buttonStyle: root.buttonStyle
            text: $TEXT
            fontSizeMode: Text.Fit
            onTtsService: root.ttsService(text)
            onReleased: click$WORDButton()
            width: (root.width - 3 * clipRow.spacing) * $SHARE
            height: style.right.cellHeight
            onStateChanged: {
                switch(state) {
                    case "Focus":
                    case "Select":
                        root.setFocusInRow($IDButton);
                        break;
                    default:
                        break;
                }
            }
            onExited:root.focusOut()

            property int row: 3
            KeyNavigation.up: (voiceButton.state !== "Disable") ? voiceButton : enterButton
            KeyNavigation.left: $LEFT
"#;

const RELEASE: &str = r#"            else if (isReleased && (copyButton.state === "Select"))
                copyButton.state = "Focus";
            else if (isReleased && (qrButton.state === "Select"))
                qrButton.state = "Focus";
            else if (isReleased && (pasteButton.state === "Select"))
                pasteButton.state = "Focus";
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
    const RFA_IN: &str = r#"Item {
    id: root
    signal clickVoiceButton()
    signal clickClearAllButton()

    function setFocusIn(item) {
        root.focusItem(item, item.x + root.xOffset, item.y + root.yOffset);
    }

    Column {
        Rectangle {
            width: root.width
        }

        /* Clear-All button */
        ButtonBase {
            id: clearAllButton
            width: root.width
            onStateChanged: {
                root.setFocusIn(clearAllButton);
            }
            KeyNavigation.up: (voiceButton.state !== "Disable") ? voiceButton : enterButton
        }

        Row {
            id: navRow
            width: root.width
        }
    }

    function released(isReleased) {
        if (isReleased && (voiceButton.state === "Select"))
            voiceButton.state = "Focus";
        else if (isReleased && (clearAllButton.state === "Select"))
            clearAllButton.state = "Focus";
    }
}
"#;
    const NKB_IN: &str = r#"Item {
    id: root
    RightFunctionArea {
        id: rightFunctionArea
        Component.onCompleted: {
            clickVoiceButton.connect(activateSTT);
            clickClearAllButton.connect(clearAllPressed);
        }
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
    fn the_row() {
        let r = patch_rfa(RFA_IN).unwrap();
        assert_eq!(line(&r, "signal clickCopyButton()"), line(&r, "signal clickClearAllButton()") + 1);
        assert!(line(&r, "function setFocusInRow(item)") < line(&r, "function setFocusIn(item)"));
        assert_eq!(count(&r, "Clear-All button */"), 0, "the comment is the row's head");
        assert_eq!(line(&r, "id: clipRow"), line(&r, "Clear-All button, then Copy") + 2);
        assert_eq!(count(&r, "width: (root.width - 3 * clipRow.spacing) * 0.28"), 1, "Clear all: 28 %");
        assert_eq!((count(&r, "clipRow.spacing) * 0.26\n"), count(&r, "clipRow.spacing) * 0.2\n")), (2, 1));
        assert_eq!(r.lines().filter(|l| l.trim() == "width: root.width").count(), 3, "only Clear all's changes");
        assert_eq!(
            (count(&r, "root.setFocusInRow(clearAllButton);"), count(&r, "root.setFocusIn(clearAllButton);")),
            (1, 0)
        );
        assert_eq!(line(&r, "KeyNavigation.right: copyButton"), line(&r, "KeyNavigation.up: (voiceButton") + 1);
        let (copy, qr, paste, nav) =
            (line(&r, "id: copyButton"), line(&r, "id: qrButton"), line(&r, "id: pasteButton"), line(&r, "id: navRow"));
        assert!(copy < qr && qr < paste && paste < nav, "Copy, QR and Paste before navRow");
        for s in ["right: qrButton", "left: copyButton", "right: pasteButton", "left: qrButton"] {
            assert_eq!(count(&r, &format!("KeyNavigation.{s}\n")), 1, "{s}");
        }
        let before: Vec<&str> = r.lines().skip(nav - 4).take(3).map(str::trim).collect();
        assert_eq!(before, ["}", "", "Row {"], "the row closed before navRow's Row");
        for b in ["copy", "qr", "paste"] {
            assert_eq!(count(&r, &format!("{b}Button.state = \"Focus\";")), 1, "{b} lets go");
        }
        assert_eq!(
            (count(&r, "text: root.clipLabel(0)"), count(&r, "text: root.clipLabel(1)"), count(&r, "text: \"QR\"")),
            (1, 1, 1)
        );
        assert_eq!(count(&r, "signal click"), 5, "three signals more");
        assert_eq!(r.lines().filter(|l| l.trim_start().starts_with('"') && l.contains("\": [")).count(), 8);
        assert_eq!(count(&r, r#""ru": ["Коп.", "Вст."]"#), 1);
    }

    #[test]
    fn the_handlers() {
        let n = patch_nkb(NKB_IN, SERVICE, WORK).unwrap();
        assert_eq!(line(&n, "clickCopyButton.connect"), line(&n, "clickClearAllButton.connect") + 1);
        assert_eq!(count(&n, "Button.connect(function"), 3);
        assert_eq!(count(&n, "\"file:///tmp/webocu.clipboard/field.txt\""), 1, "Copy reads field.txt in WORK");
        assert_eq!(count(&n, "\"http://127.0.0.1:11011/clip\""), 2, "Copy and Paste: the service's clipboard");
        assert_eq!((count(&n, "\"GET\", \"http://127.0.0.1:11011/qr\""), count(&n, "onreadystatechange")), (1, 3));
        assert_eq!(count(&n, "\"GET\", \"http://127.0.0.1:11011/typed\""), 1, "a phone's text: always awaited");
        assert_eq!(n.lines().filter(|l| l.trim() == "typed();").count(), 3);
        assert_eq!(count(&n, "root.textKeyPressed(get.responseText);"), 2, "Paste and a phone's text");
        assert_eq!(count(&n, "put.send(get.responseText);"), 1, "the whole field: the service cuts it");
        assert_eq!(count(&n, "$"), 0, "nothing left to fill in");
    }

    #[test]
    fn the_start_script() {
        let s = patch_start(SH_IN, WORK).unwrap();
        let want = "#!/bin/sh\nexport XDG_RUNTIME_DIR=/tmp/xdg\nexport CLIPKBD_DIR=/tmp/webocu.clipboard   # WebOCU Clipboard\nexport LD_PRELOAD=\"/tmp/webocu.clipboard/libclipkbd.so /usr/lib/libsystrim.so.3\"\nexec /usr/bin/MaliitServer\n";
        assert_eq!(s, want);
    }

    #[test]
    fn anchors_met_once_or_nothing() {
        let twice =
            RFA_IN.replacen("/* Clear-All button */", "/* Clear-All button */\n        /* Clear-All button */", 1);
        assert_eq!(patch_rfa(&twice), Err("anchor comment: 2".into()));
        let none = NKB_IN.replace("            clickClearAllButton.connect(clearAllPressed);\n", "");
        assert_eq!(patch_nkb(&none, SERVICE, WORK), Err("anchor connect: 0".into()));
        assert_eq!(patch_start("exec x\n", WORK), Err("anchor LD_PRELOAD: 0".into()));
        let no_up = RFA_IN.replace("            KeyNavigation.up", "            KeyNavigation.down");
        assert_eq!(patch_rfa(&no_up), Err("anchor width: 2, anchor up: 0".into()), "the block never ends");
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
        std::fs::write(qml.join(RFA), RFA_IN).unwrap();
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
        assert_eq!(std::fs::read_to_string(qml.join(RFA)).unwrap(), RFA_IN, "the original untouched");
        if let Ok(out) = std::process::Command::new("qmllint")
            .arg(work.join("qml").join(RFA))
            .arg(work.join("qml").join(NKB))
            .output()
        {
            assert!(out.status.success(), "qmllint: {}", String::from_utf8_lossy(&out.stderr));
        }
        std::fs::write(qml.join(NKB), "Item {}\n").unwrap();
        std::fs::write(work.join("qml").join(RFA), "as it was\n").unwrap();
        assert_eq!(main(&s(&qml), &s(&t.join("maliit-server.sh")), &w, "/none"), 3);
        assert_eq!(std::fs::read_to_string(work.join("qml").join(RFA)).unwrap(), "as it was\n", "nothing written");
        std::fs::remove_dir_all(&t).unwrap();
    }
}
