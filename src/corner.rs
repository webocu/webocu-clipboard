//! The QR corner (Settings -> Phone -> appCorner): the app's window over everything, transparent,
//! with neither the focus nor the remote, and the pointer only in a square at the top-left corner of
//! the screen (its input region). The pointer resting there opens the QR code after a moment, as
//! WebOCU Shades' corner opens its panel: a ring with the QR glyph grows while it waits; a click opens
//! it at once. The service makes the code (without its launch) and the app shows its card, as for the
//! keyboard's QR button. It needs no change to the keyboard, so it works on any firmware.
//!
//! The app comes here when the panel or the QR card closes while the setting is on, and at a launch
//! with {"corner":true} (the service's keeper, after the TV closed the app). A relaunch while the
//! corner is up is the keyboard's QR button when the service has made a new QR code since (its count),
//! else the launcher: the panel. The corner ends when the setting goes off or the TV closes the app.
//!
//! At its start the ring shows whole and shrinks into the corner, as Shades' ring: after the panel or
//! the QR card, and at the keeper's first launch ({"intro":true}), not at its relaunches. After the
//! panel or the card the corner does nothing until the pointer has left the square, or it would open
//! again under a pointer still resting there; a key ends a wait (the user is at the app below).

use crate::sdl::{self, Renderer};
use crate::tv::Source;
use crate::ui::{rect, Ui};
use std::time::{Duration, Instant};

/// The square that takes the pointer, in the window's pixels (1920×1080 on the TV, as the layout).
pub const REGION: &str = "0,0,96,96";
const HOT: f32 = 96.0;
/// The ring, its line and its glyph.
const AT: f32 = 16.0;
const D: f32 = 64.0;
const LINE: f32 = 3.0;
const GLYPH: f32 = 30.0;
const _: () = assert!(AT + D <= HOT, "the ring within the square");
/// How long the pointer rests in the square before the QR code opens (Shades' default).
const DWELL_MS: f32 = 500.0;
/// How often the setting is looked at.
const LOOK_MS: u64 = 2000;
/// The start ring: whole this long, then it shrinks into the corner in INTRO_MS (as Shades' ring).
const INTRO_HOLD_MS: f32 = 500.0;
const INTRO_MS: f32 = 450.0;
/// A frame while the ring moves.
const FRAME_MS: i32 = 16;

/// What comes after the corner.
#[derive(Debug, PartialEq)]
pub enum Next {
    Qr,
    Panel,
    Quit,
}

/// The ring with the QR glyph, whole.
pub fn draw(ui: &mut Ui) {
    draw_at(ui, AT, D, 1.0);
}

/// The ring `at` from the corner, `d` across, with opacity `a`: its line and the glyph (in
/// proportion) in the accent colour, nothing inside.
fn draw_at(ui: &mut Ui, at: f32, d: f32, a: f32) {
    let c = ui.pal.accent;
    ui.rrect(rect(at, at, d, d), d / 2.0, LINE.min(d / 2.0), c, a);
    let g = GLYPH * d / D;
    ui.glyph("qr", rect(at + (d - g) / 2.0, at + (d - g) / 2.0, g, g), c, a);
}

/// The start ring `t` ms into its time: its offset from the corner, its diameter and its opacity,
/// whole at first, then shrinking into the corner; None when it is gone.
fn intro(t: f32) -> Option<(f32, f32, f32)> {
    if t >= INTRO_HOLD_MS + INTRO_MS {
        return None;
    }
    let p = ((t - INTRO_HOLD_MS) / INTRO_MS).clamp(0.0, 1.0);
    let k = 1.0 - p * p * p;
    Some((AT * k, D * k, 1.0 - p * p))
}

/// The ring while the pointer rests, `p` (0..1) of the wait: growing to whole, as Shades' (from about
/// a third of its size, faint at first).
fn waiting(p: f32) -> (f32, f32, f32) {
    (AT, D * (0.35 + 0.65 * p), 0.4 + 0.6 * p)
}

/// The pointer is in the square.
fn hot(x: i32, y: i32) -> bool {
    (x as f32) < HOT && (y as f32) < HOT
}

/// The pointer's rest in the square, as Shades' corner has it: since when, and whether a rest counts
/// (not from a close until the pointer leaves).
struct Dwell {
    since: Option<Instant>,
    armed: bool,
}

impl Dwell {
    fn motion(&mut self, inside: bool) {
        if !inside {
            self.leave();
        } else if self.armed && self.since.is_none() {
            self.since = Some(Instant::now());
        }
    }

    fn leave(&mut self) {
        self.since = None;
        self.armed = true;
    }

    /// How far the wait is, 0..1, while the pointer rests.
    fn progress(&self) -> Option<f32> {
        self.since.map(|t| (t.elapsed().as_secs_f32() * 1000.0 / DWELL_MS).clamp(0.0, 1.0))
    }
}

/// The corner until the QR code opens (a rest or a click), a relaunch, the setting off (`on`) or the
/// TV's close. `seen`: the service's count of QR codes when the app last showed one. `start`: the
/// start ring first. `armed`: a rest counts at once (else only after the pointer has left).
pub fn run(
    ui: &mut Ui,
    ren: *mut Renderer,
    source: &Source,
    on: impl Fn() -> bool,
    seen: &mut u64,
    start: bool,
    armed: bool,
) -> Next {
    crate::log!("corner{}", if start { ", the start ring" } else { "" });
    let (mut lit, mut dirty) = (true, true);
    let began = Instant::now();
    let mut starting = start;
    let mut dwell = Dwell { since: None, armed };
    let mut looked = Instant::now();
    let mut refocused: Option<Instant> = None;
    let mut e = sdl::Event::zeroed();
    let open = |seen: &mut u64, why: &str| {
        crate::log!("corner: QR ({why})");
        source.qr(false);
        *seen = source.qr_serial().unwrap_or(*seen);
        Next::Qr
    };
    loop {
        let wait = dwell.progress();
        if wait.is_some_and(|p| p >= 1.0) {
            return open(seen, "rest");
        }
        let ring = if starting { intro(began.elapsed().as_secs_f32() * 1000.0) } else { None };
        if starting && ring.is_none() {
            starting = false;
            dirty = true;
        }
        let moving = starting || wait.is_some();
        if dirty || moving {
            dirty = false;
            ui.clear([0; 4]);
            match (lit, wait.map(waiting).or(ring)) {
                (true, Some((at, d, a))) if d >= 1.0 => draw_at(ui, at, d, a),
                _ => {}
            }
            unsafe { sdl::SDL_RenderPresent(ren) };
        }
        let timeout = if moving { FRAME_MS } else { LOOK_MS as i32 };
        if unsafe { sdl::SDL_WaitEventTimeout(&mut e, timeout) } == 0 {
            if looked.elapsed() >= Duration::from_millis(LOOK_MS) {
                looked = Instant::now();
                if !on() {
                    crate::log!("corner: switched off");
                    return Next::Quit;
                }
            }
            continue;
        }
        match e.kind() {
            sdl::QUIT => return Next::Quit,
            sdl::WINDOWEVENT if e.window_event() == sdl::WINDOWEVENT_CLOSE => {
                crate::log!("corner: closed by the compositor");
                return Next::Quit;
            }
            sdl::WINDOWEVENT if e.window_event() == sdl::WINDOWEVENT_LEAVE => {
                dirty |= dwell.since.is_some();
                dwell.leave();
            }
            // A compositor that gives the window the remote anyway gets it back (as the QR card); a key
            // ends a wait.
            sdl::WINDOWEVENT | sdl::KEYDOWN
                if e.kind() == sdl::KEYDOWN || e.window_event() == sdl::WINDOWEVENT_FOCUS_GAINED =>
            {
                if e.kind() == sdl::KEYDOWN {
                    dirty |= dwell.since.is_some();
                    dwell.since = None;
                }
                if refocused.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
                    crate::log!("corner: the focus came here: handed back");
                    refocused = Some(Instant::now());
                    sdl::set_hint("SDL_WEBOS_SURFACE_PROPS", "needFocus=true");
                    sdl::set_hint("SDL_WEBOS_SURFACE_PROPS", "needFocus=false");
                }
            }
            sdl::MOUSEMOTION => {
                let was = dwell.since.is_some();
                dwell.motion(hot(e.mouse_x(), e.mouse_y()));
                dirty |= was != dwell.since.is_some();
            }
            sdl::MOUSEBUTTONDOWN if e.mouse_button() == 1 && hot(e.mouse_x(), e.mouse_y()) => {
                return open(seen, "click");
            }
            sdl::USEREVENT if e.user_code() == sdl::CODE_RELAUNCH => {
                return match source.qr_serial() {
                    Some(n) if n > *seen => {
                        crate::log!("corner: relaunch with a new QR code");
                        *seen = n;
                        Next::Qr
                    }
                    _ => {
                        crate::log!("corner: relaunch");
                        Next::Panel
                    }
                };
            }
            sdl::USEREVENT if e.user_code() == sdl::CODE_POWER => {
                // Nothing painted while the screen is dark: a painted window keeps the backlight on.
                lit = !matches!(e.user_data1(), sdl::POWER_SCREEN_OFF | sdl::POWER_SCREEN_SAVER);
                dirty = true;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_square() {
        assert!(hot(0, 0) && hot(95, 95), "the corner");
        assert!(!hot(96, 10) && !hot(10, 96), "beside it");
        let r: Vec<i32> = REGION.split(',').map(|n| n.parse().unwrap()).collect();
        assert_eq!(r, [0, 0, HOT as i32, HOT as i32], "the input region is the square");
    }

    #[test]
    fn the_rest() {
        let mut d = Dwell { since: None, armed: true };
        d.motion(true);
        assert!(d.progress().is_some(), "a rest in the square counts");
        d.motion(true);
        assert!(d.progress().unwrap() < 1.0, "moving inside keeps the wait, not done at once");
        d.motion(false);
        assert_eq!(d.progress(), None, "out of the square");
        let mut d = Dwell { since: None, armed: false };
        d.motion(true);
        assert_eq!(d.progress(), None, "after a close, not until the pointer has left");
        d.motion(false);
        d.motion(true);
        assert!(d.progress().is_some(), "then it counts");
        assert_eq!(waiting(1.0), (AT, D, 1.0), "whole when the wait ends");
        assert!(waiting(0.0).1 < D && waiting(0.0).2 < 1.0, "small and faint at first");
    }

    #[test]
    fn the_start_circle() {
        assert_eq!(intro(0.0), Some((AT, D, 1.0)), "whole at once");
        assert_eq!(intro(INTRO_HOLD_MS), Some((AT, D, 1.0)));
        let (at, d, a) = intro(INTRO_HOLD_MS + INTRO_MS / 2.0).unwrap();
        assert!(at < AT && d < D && d > 0.0 && a < 1.0, "shrinking into the corner");
        assert_eq!(intro(INTRO_HOLD_MS + INTRO_MS), None, "gone");
    }
}
