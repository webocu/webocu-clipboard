//! The QR window: what the keyboard's QR button brings up (the service launches the app with
//! {"qr":true}). A card near the top of the screen, clear of the keyboard, in the middle, at the left
//! or at the right (Settings -> QR code position): the link to the page for a phone as a QR code, the
//! link under it, and a bar that runs down over Settings -> Close the QR code after (no bar for Off). The window takes neither the focus nor the pointer, so the keyboard keeps
//! both. It asks the service for the link five times a second and closes as soon as there is none
//! (the phone has sent, or the link ran out), at the end of its time, or when the screen goes dark.
//! A second press of QR (a relaunch, or a new link) starts its time again. The first card after a new
//! pairing code shows that code above the QR code (Prefs::code_once). The panel's QR button shows the
//! same card (Card).

use crate::paint::{self, Rgba};
use crate::sdl::{self, Renderer, Tex};
use crate::strings::t;
use crate::ui::{rect, Ui, LAYOUT_W, W400, W600, W700};
use qrcodegen::{QrCode, QrCodeEcc};
use std::time::{Duration, Instant};

/// Where LG's keyboard starts at 1920×1080 (a webOS Hub's screenshot): the card stays above it.
pub const KEYBOARD_TOP: f32 = 643.0;
/// The card's distance from the top of the screen, and from its side at the left or the right.
const TOP: f32 = 24.0;
const EDGE: f32 = 48.0;
const W: f32 = 600.0;
const PAD: f32 = 32.0;
/// The QR code's white square.
const SIDE: i32 = 320;
const POLL: Duration = Duration::from_millis(200);
/// How often the bar moves on.
const FRAME_MS: i32 = 50;
const FADE_MS: f32 = 160.0;
/// How long a card opened before its link (the panel's QR button) waits for one.
const WAIT_MS: f32 = 3000.0;
/// The pairing code's line above the QR code.
const PAIR_H: f32 = 56.0;

/// What the service says of the link.
#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Url(String),
    /// The TV has no network address.
    Offline,
    /// No link (used or run out), or no service.
    Gone,
}

pub struct Card {
    link: Link,
    /// The QR code of the link it shows.
    code: Option<(String, Tex)>,
    /// When the window came up, and when its time started (again); its time, 0 for none.
    opened: f32,
    started: f32,
    seconds: f32,
    /// The line under the title (a strings key): where the phone's text goes.
    hint: &'static str,
    /// The pairing code, "123-456", the first time.
    pair: Option<String>,
    /// Settings -> QR code position: center, left or right.
    place: &'static str,
}

/// The QR code of `text` on a white square `side` pixels wide with rounded corners: its modules on
/// whole pixels, a quiet zone of two modules at least.
pub fn code_image(text: &str, side: i32) -> Option<Rgba> {
    let qr = QrCode::encode_text(text, QrCodeEcc::Medium).ok()?;
    let n = qr.size();
    let m = (side / (n + 4)).max(1);
    let off = (side - n * m) / 2;
    let mut img = paint::rounded(side, side, 20.0, [255, 255, 255, 255]);
    for y in 0..n {
        for x in 0..n {
            if qr.get_module(x, y) {
                for dy in 0..m {
                    for dx in 0..m {
                        img.set(off + x * m + dx, off + y * m + dy, [0, 0, 0, 255]);
                    }
                }
            }
        }
    }
    Some(img)
}

impl Card {
    /// A card for `link` (Gone: none yet, it comes in a moment).
    pub fn new(
        link: Link,
        now: f32,
        seconds: f32,
        hint: &'static str,
        pair: Option<String>,
        place: &'static str,
    ) -> Card {
        Card { link, code: None, opened: now, started: now, seconds, hint, pair, place }
    }

    /// The card's height: taller by a line with the pairing code.
    fn height(&self) -> f32 {
        let pair_h = if self.pair.is_some() { PAIR_H } else { 0.0 };
        PAD + 40.0 + 34.0 + 20.0 + pair_h + SIDE as f32 + 18.0 + 28.0 + 20.0 + 6.0 + PAD
    }

    /// The service's answer: a new link starts the time again; false when the card is to close.
    pub fn update(&mut self, link: Link, now: f32) -> bool {
        if link == Link::Gone {
            // None yet (asked for a moment ago): a little while for it.
            return self.link == Link::Gone && now - self.opened < WAIT_MS;
        }
        if link != self.link {
            crate::log!("qr: a new link");
            self.link = link;
            self.started = now;
        }
        true
    }

    /// QR pressed again: the time starts again.
    pub fn restart(&mut self, now: f32) {
        self.started = now;
    }

    /// The part of its time left; always all of it without a time.
    pub fn left(&self, now: f32) -> f32 {
        if self.seconds <= 0.0 {
            return 1.0;
        }
        (1.0 - (now - self.started) / (self.seconds * 1000.0)).clamp(0.0, 1.0)
    }

    /// It moves: it fades in, or its bar runs down.
    pub fn animating(&self, now: f32) -> bool {
        now - self.opened < FADE_MS || self.seconds > 0.0
    }

    /// The card near the top of the screen: at its left or right, or in the middle of what is right of
    /// `left` (the panel's edge, or 0).
    pub fn draw(&mut self, ui: &mut Ui, now: f32, left: f32) {
        let pal = ui.pal;
        let alpha = ((now - self.opened) / FADE_MS).clamp(0.0, 1.0);
        let side = SIDE as f32;
        let pair_h = if self.pair.is_some() { PAIR_H } else { 0.0 };
        let h = self.height();
        let x = match self.place {
            "left" => EDGE,
            "right" => LAYOUT_W - EDGE - W,
            _ => (left + (LAYOUT_W - left - W) / 2.0).round(),
        };
        let y = TOP;
        let card = rect(x, y, W, h);
        // Opaque, as the dialog: the picture under it would show through the text.
        let solid = [pal.panel2[0], pal.panel2[1], pal.panel2[2], 255];
        ui.rrect(card, 28.0, 0.0, solid, alpha);
        ui.panel_back(card, 28.0, alpha);
        let inner = W - 2.0 * PAD;
        let centred = |ui: &mut Ui, s: &str, px: f32, weight: usize, base: f32, c| {
            let s = ui.ellipsize(s, px, weight, inner);
            let w = ui.measure(&s, px, weight);
            ui.put(&s, px, weight, x + (W - w) / 2.0, base, c, alpha);
        };
        centred(ui, &t("qr.title"), 32.0, W700, y + PAD + 32.0, pal.text);
        centred(ui, &t(self.hint), 22.0, W400, y + PAD + 40.0 + 26.0, pal.dim);
        if let Some(code) = &self.pair {
            // "Code for the phone  123-456", the two together in the middle.
            let label = t("app.pairCode");
            let (wl, wc) = (ui.measure(&label, 24.0, W400), ui.measure(code, 40.0, W700));
            let x0 = x + (W - wl - 16.0 - wc) / 2.0;
            let base = y + PAD + 40.0 + 34.0 + 16.0 + 40.0;
            ui.put(&label, 24.0, W400, x0, base, pal.dim, alpha);
            ui.put(code, 40.0, W700, x0 + wl + 16.0, base, pal.text, alpha);
        }
        let sq = rect(x + (W - side) / 2.0, y + PAD + 40.0 + 34.0 + 20.0 + pair_h, side, side);
        match &self.link {
            Link::Url(url) => {
                if self.code.as_ref().is_none_or(|(u, _)| u != url) {
                    self.code = code_image(url, SIDE).map(|img| (url.clone(), ui.texture(&img)));
                }
                if let Some((_, tex)) = &self.code {
                    ui.picture(tex, sq, alpha);
                }
                let short = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
                centred(ui, short, 21.0, W400, sq.y + side + 18.0 + 22.0, pal.dim);
            }
            Link::Gone => ui.rrect(sq, 20.0, 0.0, pal.tile, alpha),
            Link::Offline => {
                ui.rrect(sq, 20.0, 0.0, pal.tile, alpha);
                for (i, l) in ui.wrap(&t("qr.offline"), 26.0, W600, side - 48.0).iter().enumerate().take(3) {
                    let w = ui.measure(l, 26.0, W600);
                    ui.put(
                        l,
                        26.0,
                        W600,
                        sq.x + (side - w) / 2.0,
                        sq.y + side / 2.0 - 10.0 + i as f32 * 34.0,
                        pal.text,
                        alpha,
                    );
                }
            }
        }
        if self.seconds > 0.0 {
            let bar = rect(x + PAD, y + h - PAD - 6.0, inner, 6.0);
            ui.rrect(bar, 3.0, 0.0, pal.track, alpha);
            let left = self.left(now);
            if left > 0.0 {
                ui.rrect(rect(bar.x, bar.y, (inner * left).max(6.0), 6.0), 3.0, 0.0, pal.accent, alpha);
            }
        }
    }
}

/// The surface's properties with needFocus as given (the window asks for no focus; a compositor that
/// gives it the focus anyway hands it back when needFocus is set again).
fn need_focus(on: bool) {
    sdl::set_hint("SDL_WEBOS_SURFACE_PROPS", if on { "needFocus=true" } else { "needFocus=false" });
}

/// The window until it closes, with `hint` under its title, `pair` above the QR code, at `place`.
/// `fetch` asks the service for the link. True: the TV closed the app (SDL's quit, the compositor).
pub fn run(
    ui: &mut Ui,
    ren: *mut Renderer,
    seconds: f32,
    hint: &'static str,
    pair: Option<String>,
    place: &'static str,
    mut fetch: impl FnMut() -> Link,
) -> bool {
    let start = Instant::now();
    let ms = || start.elapsed().as_secs_f32() * 1000.0;
    let first = fetch();
    if first == Link::Gone {
        crate::log!("qr: no link");
        return false;
    }
    let mut card = Card::new(first, 0.0, seconds, hint, pair, place);
    let mut poll_at = Instant::now() + POLL;
    let mut refocused: Option<Instant> = None;
    let mut e = sdl::Event::zeroed();
    let why = 'run: loop {
        let now = ms();
        if Instant::now() >= poll_at {
            poll_at = Instant::now() + POLL;
            if !card.update(fetch(), now) {
                break "the link is used or gone";
            }
        }
        if card.left(now) <= 0.0 {
            break "time";
        }
        ui.tick(now);
        ui.clear([0; 4]);
        card.draw(ui, now, 0.0);
        unsafe { sdl::SDL_RenderPresent(ren) };
        if unsafe { sdl::SDL_WaitEventTimeout(&mut e, FRAME_MS) } == 0 {
            continue;
        }
        loop {
            match e.kind() {
                sdl::QUIT => break 'run "SDL",
                sdl::WINDOWEVENT if e.window_event() == sdl::WINDOWEVENT_CLOSE => {
                    break 'run "closed by the compositor"
                }
                sdl::WINDOWEVENT | sdl::KEYDOWN
                    if e.kind() == sdl::KEYDOWN || e.window_event() == sdl::WINDOWEVENT_FOCUS_GAINED =>
                {
                    if refocused.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
                        crate::log!("qr: the focus came here: handed back");
                        refocused = Some(Instant::now());
                        need_focus(true);
                        need_focus(false);
                    }
                }
                sdl::USEREVENT if e.user_code() == sdl::CODE_RELAUNCH => {
                    crate::log!("qr: relaunch");
                    card.restart(ms());
                    poll_at = Instant::now();
                }
                sdl::USEREVENT
                    if e.user_code() == sdl::CODE_POWER
                        && matches!(e.user_data1(), sdl::POWER_SCREEN_OFF | sdl::POWER_SCREEN_SAVER) =>
                {
                    break 'run "screen off";
                }
                _ => {}
            }
            if unsafe { sdl::SDL_PollEvent(&mut e) } == 0 {
                break;
            }
        }
    };
    crate::log!("qr: closed ({why})");
    matches!(why, "SDL" | "closed by the compositor")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code() {
        let url = "http://192.168.100.200:11011/";
        let img = code_image(url, SIDE).unwrap();
        assert_eq!((img.w, img.h), (SIDE, SIDE));
        let qr = QrCode::encode_text(url, QrCodeEcc::Medium).unwrap();
        let m = SIDE / (qr.size() + 4);
        assert!(m >= 8, "modules of {m} px for {} modules", qr.size());
        let off = (SIDE - qr.size() * m) / 2;
        // The finder pattern's dark corner, and white in the quiet zone.
        assert_eq!(img.get(off + 1, off + 1), [0, 0, 0, 255]);
        assert_eq!(img.get(off - 2, SIDE / 2), [255, 255, 255, 255]);
    }

    #[test]
    fn the_card_stays_above_the_keyboard() {
        let card = Card::new(Link::Gone, 0.0, 20.0, "qr.hint", Some("123-456".into()), "center");
        assert!(TOP + card.height() <= KEYBOARD_TOP, "{} px", TOP + card.height());
    }

    #[test]
    fn time_and_links() {
        let mut c = Card::new(Link::Url("a".into()), 0.0, 10.0, "qr.hint", None, "center");
        assert_eq!(c.left(0.0), 1.0);
        assert_eq!(c.left(5000.0), 0.5);
        assert!(c.update(Link::Url("a".into()), 7500.0));
        assert_eq!(c.left(7500.0), 0.25, "the same link: the time goes on");
        assert!(c.update(Link::Url("b".into()), 6000.0));
        assert_eq!(c.left(6000.0), 1.0, "a new link: again from the start");
        c.restart(9000.0);
        assert_eq!(c.left(19_000.0), 0.0);
        assert!(!c.update(Link::Gone, 9000.0), "used: the window closes");
        assert!(c.update(Link::Offline, 9000.0));
        assert!(c.animating(9000.0), "the bar runs down");
        // The panel's: no link yet, no time.
        let mut c = Card::new(Link::Gone, 1000.0, 0.0, "qr.hint.clip", None, "center");
        assert!(c.update(Link::Gone, 2000.0), "waits for its link");
        assert!(!c.update(Link::Gone, 1000.0 + WAIT_MS), "not for ever");
        assert!(c.update(Link::Url("a".into()), 2500.0));
        assert_eq!(c.left(100_000.0), 1.0, "no time: it stays");
        assert!(!c.animating(2500.0), "nothing moves");
        assert!(!c.update(Link::Gone, 2600.0), "then used: it closes");
    }
}
