//! The QR corner (Settings -> Phone -> appCorner): the app's window over everything, transparent,
//! with neither the focus nor the remote, and the pointer only in a square at the top-left corner of
//! the screen (its input region). The pointer there brings up a circle with the QR glyph; a click on
//! it asks the service for a QR code (without the service's launch) and the app shows its card, as
//! for the keyboard's QR button. It needs no change to the keyboard, so it works on any firmware.
//!
//! The app comes here when the panel or the QR card closes while the setting is on, and at a launch
//! with {"corner":true} (the service's keeper, after the TV closed the app). A relaunch while the
//! corner is up is the keyboard's QR button when the service has made a new QR code since (its count),
//! else the launcher: the panel. The corner ends when the setting goes off or the TV closes the app.

use crate::prefs::on_accent;
use crate::sdl::{self, Renderer};
use crate::tv::Source;
use crate::ui::{rect, Ui};
use std::time::{Duration, Instant};

/// The square that takes the pointer, in the window's pixels (1920×1080 on the TV, as the layout).
pub const REGION: &str = "0,0,96,96";
const HOT: f32 = 96.0;
/// The circle, and its glyph.
const AT: f32 = 16.0;
const D: f32 = 64.0;
const GLYPH: f32 = 34.0;
const _: () = assert!(AT + D <= HOT, "the circle within the square");
/// How often the setting is looked at.
const LOOK_MS: i32 = 2000;

/// What comes after the corner.
#[derive(Debug, PartialEq)]
pub enum Next {
    Qr,
    Panel,
    Quit,
}

/// The circle with the QR glyph, in the accent colour.
pub fn draw(ui: &mut Ui) {
    let pal = ui.pal;
    ui.rrect(rect(AT, AT, D, D), D / 2.0, 0.0, pal.accent, 1.0);
    let g = rect(AT + (D - GLYPH) / 2.0, AT + (D - GLYPH) / 2.0, GLYPH, GLYPH);
    ui.glyph("qr", g, on_accent(pal.accent), 1.0);
}

/// The pointer is in the square.
fn hot(x: i32, y: i32) -> bool {
    (x as f32) < HOT && (y as f32) < HOT
}

/// The corner until a click, a relaunch, the setting off (`on`) or the TV's close. `seen`: the
/// service's count of QR codes when the app last showed one.
pub fn run(ui: &mut Ui, ren: *mut Renderer, source: &Source, on: impl Fn() -> bool, seen: &mut u64) -> Next {
    crate::log!("corner");
    let (mut hover, mut lit, mut dirty) = (false, true, true);
    let mut refocused: Option<Instant> = None;
    let mut e = sdl::Event::zeroed();
    loop {
        if dirty {
            dirty = false;
            ui.clear([0; 4]);
            if hover && lit {
                draw(ui);
            }
            unsafe { sdl::SDL_RenderPresent(ren) };
        }
        if unsafe { sdl::SDL_WaitEventTimeout(&mut e, LOOK_MS) } == 0 {
            if !on() {
                crate::log!("corner: switched off");
                return Next::Quit;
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
                dirty |= hover;
                hover = false;
            }
            // A compositor that gives the window the remote anyway gets it back (as the QR card).
            sdl::WINDOWEVENT | sdl::KEYDOWN
                if e.kind() == sdl::KEYDOWN || e.window_event() == sdl::WINDOWEVENT_FOCUS_GAINED =>
            {
                if refocused.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
                    crate::log!("corner: the focus came here: handed back");
                    refocused = Some(Instant::now());
                    sdl::set_hint("SDL_WEBOS_SURFACE_PROPS", "needFocus=true");
                    sdl::set_hint("SDL_WEBOS_SURFACE_PROPS", "needFocus=false");
                }
            }
            sdl::MOUSEMOTION => {
                let h = hot(e.mouse_x(), e.mouse_y());
                dirty |= h != hover;
                hover = h;
            }
            sdl::MOUSEBUTTONDOWN if e.mouse_button() == 1 && hot(e.mouse_x(), e.mouse_y()) => {
                crate::log!("corner: QR");
                source.qr(false);
                *seen = source.qr_serial().unwrap_or(*seen);
                return Next::Qr;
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
}
