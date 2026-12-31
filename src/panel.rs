//! The panel in the top-left corner, after LG's Quick Settings and webocu-shades': a header with the
//! settings, QR (a link for a phone, in a card over the screen), clear and close buttons, a wide card with the clipboard (whether Copy, QR and Paste are
//! in the keyboard, how big the clipboard is, the start of its text), then two tiles: Copy and Paste
//! and Start with TV, which clipboard.sh switches as root on the TV.
//!
//! The remote: the arrows move the focus, OK presses a button or switches a toggle, Back closes the
//! app. The pointer: hovering moves the focus, a click is OK, a click beside the panel closes the app.

use crate::clip::Clip;
use crate::ease;
use crate::prefs::{on_accent, Palette, Prefs};
use crate::sdl::FRect;
use crate::strings::{t, tf};
use crate::tv::Switches;
use crate::ui::{contains, rect, Ui, LAYOUT_H, LAYOUT_W, NO_TF, W400, W600, W700};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Item {
    Settings,
    Qr,
    Clear,
    Quit,
    Buttons,
    Boot,
}

use Item::*;

/// The focus moves over these rows.
const ROWS: &[&[Item]] = &[&[Settings, Qr, Clear, Quit], &[Buttons, Boot]];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
}

/// What a key or the pointer asked for, for the app to act on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    None,
    /// The focus moved: draw again.
    Moved,
    /// The Settings window.
    Settings,
    /// A link for a phone, as a QR code.
    Qr,
    /// The clipboard emptied.
    Clear,
    /// Copy and Paste, and Start with TV, asked to switch (through root: the app shows them switched
    /// when clipboard.sh says so).
    Buttons,
    Boot,
    /// Back, ✕ or a click beside the panel: the app ends.
    Quit,
}

// The layout, at 1920×1080.
const X0: f32 = 48.0;
const Y0: f32 = 48.0;
const W: f32 = 600.0;
const PAD: f32 = 24.0;
const GAP: f32 = 16.0;
const HEAD_H: f32 = 64.0;
const CARD_H: f32 = 316.0;
const TILE_H: f32 = 124.0;
const TILE_R: f32 = 20.0;
/// The clipboard's text in the card: this many lines of this size.
const TEXT_LINES: usize = 5;
const TEXT_PX: f32 = 24.0;
const TEXT_LH: f32 = 34.0;
const ENTER_MS: f32 = 240.0;
const FADE_MS: f32 = 200.0;

/// What the panel shows of the TV.
#[derive(Clone, Copy, Debug, Default)]
pub struct View<'a> {
    /// The clipboard (None until the service answered, or while it does not).
    pub clip: Option<&'a Clip>,
    /// The service answers (None until asked).
    pub web: Option<bool>,
    /// What clipboard.sh said of the keyboard and Start with TV (None until it answered).
    pub switches: Option<Switches>,
    /// root is to be had: None until clipboard.sh answered.
    pub root: Option<bool>,
    /// A clipboard.sh call is on its way for these.
    pub buttons_busy: bool,
    pub boot_busy: bool,
    /// Settings -> QR in the corner: Start with TV starts the service alone on a keyboard the change
    /// is not for.
    pub corner: bool,
}

impl View<'_> {
    /// Clear can do something: the clipboard has text.
    pub fn clear_live(&self) -> bool {
        self.clip.is_some_and(|c| !c.is_empty())
    }

    /// A switch can be asked for: root, an answer from clipboard.sh, nothing on its way, and a
    /// keyboard the change is for (always to switch it off).
    fn live(&self, item: Item) -> bool {
        let Some(s) = self.switches.filter(|_| self.root != Some(false)) else { return false };
        match item {
            Buttons => !self.buttons_busy && (s.buttons || s.supported),
            _ => !self.boot_busy && (s.boot || s.supported || self.corner),
        }
    }

    /// The card's big line and the hint it shows while the clipboard is empty.
    fn status(&self) -> (&'static str, &'static str) {
        if self.root == Some(false) {
            return ("clip.noroot", "clip.hint.noroot");
        }
        match self.switches {
            None => ("clip.checking", ""),
            Some(s) if s.buttons => ("clip.on", "clip.hint.on"),
            Some(s) if s.foreign => ("clip.foreign", "clip.hint.foreign"),
            Some(s) if !s.supported => ("clip.unsupported", "clip.hint.unsupported"),
            Some(_) => ("clip.off", "clip.hint.off"),
        }
    }
}

pub struct Panel {
    row: usize,
    col: usize,
    /// The column the focus goes back to on a row of two.
    col_mem: usize,
    /// Where the last frame put each item, for the pointer.
    targets: Vec<(Item, FRect)>,
    area: FRect,
    /// When the entrance started.
    open_at: f32,
    /// The clipboard's text in the card's lines, and the text they are of (wrapped once, not at
    /// every frame).
    lines: (String, Vec<String>),
}

impl Default for Panel {
    fn default() -> Self {
        Panel {
            row: 1,
            col: 0,
            col_mem: 0,
            targets: Vec::new(),
            area: rect(X0, Y0, W, 0.0),
            open_at: 0.0,
            lines: (String::new(), Vec::new()),
        }
    }
}

fn place(item: Item) -> (usize, usize) {
    for (r, row) in ROWS.iter().enumerate() {
        if let Some(c) = row.iter().position(|i| *i == item) {
            return (r, c);
        }
    }
    (1, 0)
}

impl Panel {
    pub fn focus(&self) -> Item {
        ROWS[self.row][self.col]
    }

    /// The panel comes out: the focus on Copy and Paste.
    pub fn open(&mut self, now: f32) {
        self.open_on(now, Buttons);
    }

    /// The panel comes out with the focus on `item` (⚙, back from Settings).
    pub fn open_on(&mut self, now: f32, item: Item) {
        let (row, col) = place(item);
        (self.row, self.col, self.col_mem, self.open_at) = (row, col, col, now);
    }

    /// Where the panel ends on the right, for what is drawn beside it.
    pub fn right(&self) -> f32 {
        X0 + W
    }

    pub fn animating(&self, now: f32) -> bool {
        now < self.open_at + ENTER_MS
    }

    fn go(&mut self, d: i64) -> Act {
        let row = (self.row as i64 + d).clamp(0, ROWS.len() as i64 - 1) as usize;
        if row == self.row {
            return Act::None;
        }
        self.row = row;
        self.col = self.col_mem.min(ROWS[row].len() - 1);
        Act::Moved
    }

    fn side(&mut self, d: i64) -> Act {
        let col = (self.col as i64 + d).clamp(0, ROWS[self.row].len() as i64 - 1) as usize;
        if col == self.col {
            return Act::None;
        }
        self.col = col;
        // The header's buttons do not set the column the tiles go back to.
        if self.row > 0 {
            self.col_mem = col;
        }
        Act::Moved
    }

    pub fn key(&mut self, k: Key) -> Act {
        match k {
            Key::Up => self.go(-1),
            Key::Down => self.go(1),
            Key::Left => self.side(-1),
            Key::Right => self.side(1),
            Key::Ok => activate(self.focus()),
            Key::Back => Act::Quit,
        }
    }

    fn hit(&self, x: f32, y: f32) -> Option<Item> {
        self.targets.iter().find(|(_, r)| contains(r, x, y)).map(|(i, _)| *i)
    }

    /// The pointer at (`x`, `y`), and whether it clicked there.
    pub fn pointer(&mut self, x: f32, y: f32, click: bool) -> Act {
        let Some(item) = self.hit(x, y) else {
            return if click && !contains(&self.area, x, y) { Act::Quit } else { Act::None };
        };
        let mut act = Act::None;
        if item != self.focus() {
            let (row, col) = place(item);
            (self.row, self.col) = (row, col);
            if row > 0 {
                self.col_mem = col;
            }
            act = Act::Moved;
        }
        if click {
            activate(item)
        } else {
            act
        }
    }

    // ------------------------------------------------------------------ drawing ---

    pub fn draw(&mut self, ui: &mut Ui, p: &Prefs, now: f32, v: View) {
        let pal = ui.pal;
        let inner = W - 2.0 * PAD;
        let h = PAD + HEAD_H + GAP + CARD_H + GAP + TILE_H + PAD;
        self.area = rect(X0, Y0, W, h);
        let (shift, alpha) = entrance(p.choice("appEffect"), now - self.open_at, h);
        ui.set_tf(shift);
        ui.panel_back(self.area, 28.0, alpha);
        self.targets.clear();
        let focus = self.focus();

        // The header: the name, a line on what the focused button does (else Copy and Paste), the
        // buttons.
        let (x, y) = (X0 + PAD, Y0 + PAD);
        let buttons_w = 4.0 * HEAD_H + 3.0 * GAP;
        let title_w = inner - buttons_w - GAP;
        let title_px = [36.0, 32.0, 28.0].into_iter().find(|px| ui.measure(&t("app.title"), *px, W700) <= title_w);
        let title_px = title_px.unwrap_or(28.0);
        let title = ui.ellipsize(&t("app.title"), title_px, W700, title_w);
        ui.put(&title, title_px, W700, x, y + 34.0, pal.text, alpha);
        let line = match focus {
            Settings => t("btn.settings"),
            Qr => t("btn.qr"),
            Clear => t("btn.clear"),
            Quit => t("btn.quit"),
            _ => match v.switches {
                Some(s) => format!("{}: {}", t("tile.buttons"), t(if s.buttons { "state.on" } else { "state.off" })),
                None => String::new(),
            },
        };
        tile_title(ui, &line, x, y + 60.0, inner - buttons_w - GAP, pal.dim, alpha);
        let quit = rect(X0 + W - PAD - HEAD_H, y, HEAD_H, HEAD_H);
        let clear = rect(quit.x - GAP - HEAD_H, y, HEAD_H, HEAD_H);
        let qr = rect(clear.x - GAP - HEAD_H, y, HEAD_H, HEAD_H);
        let settings = rect(qr.x - GAP - HEAD_H, y, HEAD_H, HEAD_H);
        for (item, r) in [(Settings, settings), (Qr, qr), (Clear, clear), (Quit, quit)] {
            ui.rrect(r, r.h / 2.0, 0.0, if focus == item { pal.tile_hot } else { pal.tile }, alpha);
            let (glyph, size) = match item {
                Settings => ("app", 34.0),
                Qr => ("qr", 32.0),
                Clear => ("eraser", 32.0),
                _ => ("x", 32.0),
            };
            // QR needs the service, which runs with the buttons; Clear, a clipboard with text.
            let live = match item {
                Qr => v.web == Some(true),
                Clear => v.clear_live(),
                _ => true,
            };
            let g = rect(r.x + (r.w - size) / 2.0, r.y + (r.h - size) / 2.0, size, size);
            ui.glyph(glyph, g, if live { pal.text } else { pal.mute }, alpha);
            self.ring(ui, &pal, item, r, r.h / 2.0, alpha);
            self.targets.push((item, r));
        }

        // The card: a glyph, the keyboard's state, the clipboard's size, then its text (or a hint).
        let card = rect(x, y + HEAD_H + GAP, inner, CARD_H);
        ui.rrect(card, 24.0, 0.0, pal.tile, alpha);
        let on = v.switches.is_some_and(|s| s.buttons) && v.root != Some(false);
        let g = 56.0;
        let gr = rect(card.x + 28.0, card.y + 28.0, g, g);
        if on {
            ui.rrect(rect(gr.x - 8.0, gr.y - 8.0, g + 16.0, g + 16.0), (g + 16.0) / 2.0, 0.0, pal.accent, alpha);
        }
        ui.glyph("clipboard", gr, if on { on_accent(pal.accent) } else { pal.dim }, alpha);
        let tx = gr.x + g + 32.0;
        let tw = card.x + card.w - 24.0 - tx;
        // The keyboard's state: one line when it fits, else two smaller ones.
        let (head_key, hint_key) = v.status();
        let head = t(head_key);
        let colour = if on { pal.text } else { pal.dim };
        let size_y = match [28.0, 26.0].into_iter().find(|px| ui.measure(&head, *px, W600) <= tw) {
            Some(px) => {
                ui.put(&head, px, W600, tx, card.y + 52.0, colour, alpha);
                card.y + 86.0
            }
            None => {
                let lines = text_lines(ui, &head, 24.0, W600, tw, 2);
                for (i, l) in lines.iter().enumerate() {
                    ui.put(l, 24.0, W600, tx, card.y + 46.0 + i as f32 * 30.0, colour, alpha);
                }
                card.y + 48.0 + lines.len() as f32 * 30.0
            }
        };
        let size = match v.clip {
            Some(c) if !c.is_empty() => tf("clip.size", &[("n", &c.bytes.to_string())]),
            Some(_) => t("clip.empty"),
            // The service runs with the buttons: off, there is no clipboard to tell of.
            None if on && v.web == Some(false) => t("clip.noweb"),
            None => String::new(),
        };
        let size = ui.ellipsize(&size, 21.0, W400, tw);
        ui.put(&size, 21.0, W400, tx, size_y, pal.dim, alpha);
        let (lx, lw, ly) = (card.x + 28.0, card.w - 56.0, size_y + 50.0);
        match v.clip.filter(|c| !c.is_empty()) {
            Some(c) => {
                let paragraphs = c.paragraphs().join("\n");
                if self.lines.0 != paragraphs {
                    let lines = text_lines(ui, &paragraphs, TEXT_PX, W400, lw, TEXT_LINES);
                    self.lines = (paragraphs, lines);
                }
                for (i, l) in self.lines.1.iter().enumerate() {
                    ui.put(l, TEXT_PX, W400, lx, ly + i as f32 * TEXT_LH, pal.text, alpha);
                }
            }
            None if !hint_key.is_empty() => {
                for (i, l) in text_lines(ui, &t(hint_key), 22.0, W400, lw, TEXT_LINES).iter().enumerate() {
                    ui.put(l, 22.0, W400, lx, ly + i as f32 * 32.0, pal.dim, alpha);
                }
            }
            None => {}
        }

        // The tiles: Copy and Paste, Start with TV.
        let tw = (inner - GAP) / 2.0;
        let ty = card.y + CARD_H + GAP;
        for (item, r) in [(Buttons, rect(x, ty, tw, TILE_H)), (Boot, rect(x + tw + GAP, ty, tw, TILE_H))] {
            self.switch_tile(ui, item, r, alpha, v);
            self.targets.push((item, r));
        }
        ui.set_tf(NO_TF);
    }

    /// The focus ring round an item.
    fn ring(&self, ui: &mut Ui, pal: &Palette, item: Item, r: FRect, radius: f32, alpha: f32) {
        if self.focus() == item {
            ui.rrect(r, radius, 3.0, pal.focus, alpha);
        }
    }

    fn switch_tile(&self, ui: &mut Ui, item: Item, r: FRect, alpha: f32, v: View) {
        let pal = ui.pal;
        let focused = self.focus() == item;
        ui.rrect(r, TILE_R, 0.0, if focused { pal.tile_hot } else { pal.tile }, alpha);
        let title = t(if item == Buttons { "tile.buttons" } else { "tile.boot" });
        let (x, w) = (r.x + 20.0, r.w - 40.0);
        tile_title(ui, &title, x, r.y + 36.0, w, pal.dim, alpha);
        // On or off, and whether it can be switched now (else it is drawn faint).
        let on = v.switches.is_some_and(|s| if item == Buttons { s.buttons } else { s.boot });
        let live = v.live(item);
        let value = t(if on { "state.on" } else { "state.off" });
        let value = ui.ellipsize(&value, 32.0, W600, w - 76.0);
        ui.put(&value, 32.0, W600, x, r.y + 80.0, if live { pal.text } else { pal.mute }, alpha);
        let (sw, sh) = (60.0, 32.0);
        let s = rect(x + w - sw, r.y + 54.0, sw, sh);
        ui.rrect(s, sh / 2.0, 0.0, if on { pal.accent } else { pal.track }, alpha * if live { 1.0 } else { 0.5 });
        let kd = sh - 8.0;
        let kx = s.x + 4.0 + if on { sw - 8.0 - kd } else { 0.0 };
        ui.rrect(rect(kx, s.y + 4.0, kd, kd), kd / 2.0, 0.0, pal.knob, alpha);
        self.ring(ui, &pal, item, r, TILE_R, alpha);
    }
}

/// OK on an item.
fn activate(item: Item) -> Act {
    match item {
        Settings => Act::Settings,
        Qr => Act::Qr,
        Clear => Act::Clear,
        Quit => Act::Quit,
        Buttons => Act::Buttons,
        Boot => Act::Boot,
    }
}

/// The length in bytes of the longest start of `s` that fits `max` pixels: one character at least.
fn fit(ui: &Ui, s: &str, px: f32, weight: usize, max: f32) -> usize {
    let mut end = 0;
    for (i, c) in s.char_indices() {
        let e = i + c.len_utf8();
        if end > 0 && ui.measure(&s[..e], px, weight) > max {
            break;
        }
        end = e;
    }
    end
}

/// `text` in lines of `max` pixels at most, `n` lines at most: its paragraphs (an empty one an empty
/// line) wrapped at spaces, a word too long for a line cut between letters, the last line ending in
/// "…" when there is more. Only the start of a long paragraph is wrapped: more than fits anyway.
fn text_lines(ui: &Ui, text: &str, px: f32, weight: usize, max: f32, n: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    'all: for p in text.split('\n') {
        let p: String = p.chars().take(n * 120).collect();
        let wrapped = ui.wrap(&p, px, weight, max);
        if wrapped.is_empty() {
            out.push(String::new());
        }
        for l in wrapped {
            let mut rest = l.as_str();
            while !rest.is_empty() {
                let end = fit(ui, rest, px, weight, max);
                out.push(rest[..end].to_string());
                rest = rest[end..].trim_start();
                if out.len() > n {
                    break 'all;
                }
            }
        }
        if out.len() > n {
            break;
        }
    }
    if out.len() > n {
        out.truncate(n);
        let mut cut = out.pop().unwrap_or_default();
        while !cut.is_empty() && ui.measure(&format!("{cut}…"), px, weight) > max {
            cut.pop();
        }
        out.push(format!("{}…", cut.trim_end()));
    }
    out
}

/// A tile's name: smaller before it is cut (some languages' names are long).
fn tile_title(ui: &mut Ui, s: &str, x: f32, base: f32, w: f32, colour: crate::paint::Colour, alpha: f32) {
    let px = [22.0, 20.0, 18.0].into_iter().find(|px| ui.measure(s, *px, W400) <= w).unwrap_or(18.0);
    let s = ui.ellipsize(s, px, W400, w);
    ui.put(&s, px, W400, x, base, colour, alpha);
}

/// Where the entrance has the panel `t` ms after it began (Appearance -> Entrance effect, as
/// webocu-dock's): translation, scale and the scale's origin, and its opacity. The panel comes from
/// behind its edge (the left) by default; from the right, the top or the bottom; or fades, or grows a
/// little from its edge. `h`: the panel's height.
fn entrance(effect: &str, t: f32, h: f32) -> ([f32; 5], f32) {
    if effect == "none" {
        return (NO_TF, 1.0);
    }
    let k = 1.0 - ease::out_quart((t / ENTER_MS).clamp(0.0, 1.0));
    let alpha = (t / FADE_MS).clamp(0.0, 1.0);
    let tf = match effect {
        "opposite" => [(LAYOUT_W - X0) * k, 0.0, 1.0, 0.0, 0.0],
        "top" => [0.0, -(h + Y0) * k, 1.0, 0.0, 0.0],
        "bottom" => [0.0, (LAYOUT_H - Y0) * k, 1.0, 0.0, 0.0],
        "fade" => NO_TF,
        "pop" => [0.0, 0.0, 1.0 - 0.15 * k, X0, Y0 + h / 2.0],
        _ => [-(W + X0) * k, 0.0, 1.0, 0.0, 0.0],
    };
    (tf, alpha)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs;

    fn panel() -> Panel {
        let mut pn = Panel::default();
        pn.open(0.0);
        pn
    }

    #[test]
    fn opens_on_copy_and_paste() {
        let mut pn = panel();
        assert_eq!(pn.focus(), Buttons);
        pn.open_on(0.0, Settings);
        assert_eq!(pn.focus(), Settings, "back from Settings: on ⚙");
    }

    #[test]
    fn focus_moves_over_the_rows() {
        let mut pn = panel();
        assert_eq!(pn.key(Key::Right), Act::Moved);
        assert_eq!(pn.focus(), Boot);
        assert_eq!(pn.key(Key::Right), Act::None, "the right end");
        assert_eq!(pn.key(Key::Down), Act::None, "the bottom");
        pn.key(Key::Up);
        assert_eq!(pn.focus(), Qr, "the header, the same column");
        pn.key(Key::Right);
        pn.key(Key::Right);
        assert_eq!(pn.focus(), Quit);
        pn.key(Key::Down);
        assert_eq!(pn.focus(), Boot, "the tiles' column, not the header's");
        assert_eq!(pn.key(Key::Back), Act::Quit, "Back closes the app");
    }

    #[test]
    fn buttons_and_switches() {
        let mut pn = panel();
        assert_eq!(pn.key(Key::Ok), Act::Buttons);
        pn.key(Key::Right);
        assert_eq!(pn.key(Key::Ok), Act::Boot);
        pn.open_on(0.0, Settings);
        assert_eq!(pn.key(Key::Ok), Act::Settings);
        pn.key(Key::Right);
        assert_eq!(pn.key(Key::Ok), Act::Qr);
        pn.key(Key::Right);
        assert_eq!(pn.key(Key::Ok), Act::Clear);
        pn.key(Key::Right);
        assert_eq!(pn.key(Key::Ok), Act::Quit);
    }

    #[test]
    fn pointer() {
        let mut pn = panel();
        let boot = rect(356.0, 500.0, 268.0, TILE_H);
        pn.targets = vec![(Buttons, rect(72.0, 500.0, 268.0, TILE_H)), (Boot, boot)];
        pn.area = rect(X0, Y0, W, 700.0);
        assert_eq!(pn.pointer(400.0, 520.0, false), Act::Moved);
        assert_eq!(pn.focus(), Boot);
        assert_eq!(pn.pointer(400.0, 520.0, false), Act::None, "still there");
        assert_eq!(pn.pointer(400.0, 520.0, true), Act::Boot);
        assert_eq!(pn.pointer(600.0, 300.0, true), Act::None, "inside the panel, on nothing");
        assert_eq!(pn.pointer(1200.0, 700.0, true), Act::Quit, "beside the panel");
    }

    #[test]
    fn entrances() {
        for e in prefs::EFFECTS {
            let (tf, alpha) = entrance(e, ENTER_MS, 800.0);
            assert_eq!((tf[0], tf[1], tf[2], alpha), (0.0, 0.0, 1.0, 1.0), "{e}: in place at the end");
        }
        let at = |e| entrance(e, 0.0, 800.0);
        assert_eq!(at("edge"), ([-(W + X0), 0.0, 1.0, 0.0, 0.0], 0.0), "behind the left edge");
        assert!(at("opposite").0[0] >= LAYOUT_W - X0, "behind the right edge");
        assert_eq!(at("fade"), (NO_TF, 0.0));
        assert_eq!(at("none"), (NO_TF, 1.0), "at once");
    }

    #[test]
    fn what_can_be_switched() {
        let on = Switches { buttons: true, foreign: false, boot: false, supported: true };
        let mut v = View { switches: Some(on), root: Some(true), ..View::default() };
        assert!(v.live(Buttons) && v.live(Boot));
        assert_eq!(v.status().0, "clip.on");
        v.buttons_busy = true;
        assert!(!v.live(Buttons) && v.live(Boot), "on its way already");
        let unsupported = Switches { buttons: false, foreign: false, boot: true, supported: false };
        let v = View { switches: Some(unsupported), root: Some(true), ..View::default() };
        assert!(!v.live(Buttons), "not this keyboard");
        assert!(v.live(Boot), "Start with TV can still go off");
        assert_eq!(v.status(), ("clip.unsupported", "clip.hint.unsupported"));
        let foreign = Switches { buttons: false, foreign: true, boot: false, supported: false };
        let v = View { switches: Some(foreign), root: Some(true), ..View::default() };
        assert!(!v.live(Buttons) && !v.live(Boot));
        assert_eq!(v.status().0, "clip.foreign");
        let v = View { switches: Some(on), root: Some(false), ..View::default() };
        assert!(!v.live(Buttons) && !v.live(Boot), "no root");
        assert_eq!(v.status().0, "clip.noroot");
        assert_eq!(View::default().status(), ("clip.checking", ""));
        let c = Clip::new(b"x", 1);
        assert!(View { clip: Some(&c), ..View::default() }.clear_live());
        let empty = Clip::default();
        assert!(!View { clip: Some(&empty), ..View::default() }.clear_live());
    }
}
