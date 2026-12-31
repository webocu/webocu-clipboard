//! WebOCU Clipboard: Copy and Paste in the on-screen keyboard of a webOS TV, and text from a phone.
//! The app changes LG's keyboard on the TV itself (scripts/clipboard.sh, as root through the Homebrew
//! Channel): Copy, QR and Paste left of the space bar, and the app's library in the keyboard, which keeps
//! the text of the field being typed in. The clipboard is held in memory by the app's service
//! (`--serve`, web.rs), which clipboard.sh starts with the buttons: Copy gives it the field's text,
//! Paste types what it holds into the field, QR shows a link (the QR window, `{"qr":true}`) to a page
//! from which a phone sends a text, typed into the field at once. The change lasts until the TV
//! restarts, or comes back at every start.
//!
//! The app is a small panel in the top-left corner, built as webocu-shades' (LG's Quick Settings): the
//! clipboard, Copy and Paste, Start with TV, QR (the same QR code, its text into the clipboard),
//! Clear, and ⚙ for the Settings window (language; theme, transparency, the panel's entrance and how
//! long it stays; the QR code's link and how long it stays). It opens at launch over whatever the TV
//! shows; Back, ✕, a click beside it or a while without a key close the app. A native webOS app (Rust
//! and SDL2): one full-screen transparent overlay window. With Settings -> Phone -> QR in the corner
//! on, the window stays when the panel or the QR card closes, as the corner (corner.rs): a circle at
//! the top-left under the pointer, which brings up the QR card; the service launches the app again
//! with {"corner":true} when the TV has closed it ({"intro":true} as well the first time: the circle
//! shows and shrinks into the corner).
//!
//!   webocu-clipboard [params-json]                                   on the TV ({"qr":true}: the QR
//!                                                                    window, {"corner":true}: the
//!                                                                    corner, else the panel)
//!   webocu-clipboard --serve --app <id> --settings <settings.json>   the service (root, clipboard.sh)
//!   webocu-clipboard --keyboard <qml dir> <maliit-server.sh> <work dir> <settings.json>
//!                                                                    the keyboard's changed copies
//!                                                                    (root, clipboard.sh)
//!   webocu-clipboard --sim <fixtures|sample> [--noroot] [--state <on|off|unsupported|foreign>]
//!       [--clip <text|long|empty>] [--prefs file.json] [--qr <url>] [--corner]  simulator
//!   webocu-clipboard --sim ... --shot out.png [KEYS]                 one frame to a PNG

// Drawing helpers take a position, a size, a colour and an opacity each: more than clippy's seven.
#![allow(clippy::too_many_arguments)]

#[macro_use]
mod log;
mod clip;
#[cfg(target_arch = "arm")]
mod compat;
mod corner;
mod ease;
mod ident;
mod keyboard;
mod luna;
mod menu;
mod paint;
mod panel;
mod prefs;
mod qr;
mod sdl;
mod strings;
mod text;
mod tv;
mod ui;
mod web;

use clip::Clip;
use ident::Ident;
use menu::{MKey, Menu, Out};
use panel::{Act, Key, Panel, View};
use prefs::Prefs;
use std::ffi::CString;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use strings::t;
use tv::{Cmd, Fail, Msg, Source, Switches};
use ui::{Dialog, Ui, LAYOUT_H, LAYOUT_W};

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// How long the first start waits for the TV's language (as the app, then as root); English after.
const LOCALE_BUDGET: Duration = Duration::from_millis(1500);
const SAVE_MS: f32 = 500.0;
/// The service is asked for the clipboard this often (its version: Copy and the phone change it).
const POLL_MS: f32 = 1000.0;
/// ... and for the QR code's link this often while the code is up.
const QR_POLL_MS: f32 = 200.0;
/// The Settings window's background is baked on a worker this long after the start (after the
/// panel's entrance), so ⚙ opens it at once.
const PREBAKE_MS: f32 = 1500.0;
/// The simulator's number keys: 1-4 the keyboard's states (tv::SIM_STATES), 5-7 the clipboards
/// (clip::SAMPLES).
const K_1: i32 = b'1' as i32;

#[derive(Debug, Default, Clone)]
struct Opts {
    sim: Option<String>,
    noroot: bool,
    state: Option<String>,
    clip: Option<String>,
    shot: Option<(String, Vec<String>)>,
    prefs: Option<String>,
    /// The QR window: the launch params' "qr", or the simulator's link (--qr).
    qr: Option<String>,
    /// The corner: the launch params' "corner" (the service's keeper), or --corner.
    corner: bool,
    /// The corner's start circle at a launch: the launch params' "intro" (the keeper's first launch).
    intro: bool,
    serve: bool,
    app: Option<String>,
    settings: Option<String>,
    /// --keyboard's four paths.
    keyboard: Option<Vec<String>>,
}

/// The command line. The app manager passes the launch params as JSON: {"qr":true} or
/// {"corner":true[,"intro":true]} from the service.
fn parse_args(args: &[String]) -> Opts {
    let mut o = Opts::default();
    let mut i = 0;
    while i < args.len() {
        let next = args.get(i + 1).cloned();
        match args[i].as_str() {
            "--sim" => {
                o.sim = Some(next.unwrap_or_else(|| "sample".into()));
                i += 1;
            }
            "--noroot" => o.noroot = true,
            "--state" => {
                o.state = next;
                i += 1;
            }
            "--clip" => {
                o.clip = next;
                i += 1;
            }
            "--prefs" => {
                o.prefs = next;
                i += 1;
            }
            "--qr" => {
                o.qr = next;
                i += 1;
            }
            "--serve" => o.serve = true,
            "--corner" => o.corner = true,
            "--keyboard" => {
                o.keyboard = Some(args[i + 1..].to_vec());
                break;
            }
            "--app" => {
                o.app = next;
                i += 1;
            }
            "--settings" => {
                o.settings = next;
                i += 1;
            }
            p if p.starts_with('{') => {
                let params: serde_json::Value = serde_json::from_str(p).unwrap_or_default();
                if params.get("qr").is_some() {
                    o.qr = Some(String::new());
                }
                o.corner |= params.get("corner").is_some();
                o.intro |= params.get("intro").and_then(serde_json::Value::as_bool).unwrap_or(false);
            }
            "--shot" => {
                o.shot = Some((next.unwrap_or_else(|| "shot.png".into()), args[(i + 2).min(args.len())..].to_vec()));
                break;
            }
            _ => {}
        }
        i += 1;
    }
    o
}

/// Why a switch that is off may not go on (`on`: it is on, and may always go off): clipboard.sh's word
/// for it.
fn refusal(sw: Switches, on: bool) -> Option<&'static str> {
    if on {
        None
    } else if sw.foreign {
        Some("foreign")
    } else if !sw.supported {
        Some("unsupported")
    } else {
        None
    }
}

struct Main {
    win: *mut sdl::Window,
    ren: *mut sdl::Renderer,
    ui: Ui,
    panel: Panel,
    menu: Menu,
    /// The Settings window is out (instead of the panel).
    menu_open: bool,
    /// When to bake the Settings window's background ahead.
    prebake_at: Option<f32>,
    source: Source,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    opts: Opts,
    start: Instant,
    prefs: Prefs,
    lang: &'static str,
    /// The clipboard as last read, and its version; when to ask again; whether the service answers.
    clip: Option<Clip>,
    clip_mark: Option<u64>,
    poll_at: f32,
    web: Option<bool>,
    /// What clipboard.sh said of the keyboard and Start with TV, and whether root is to be had.
    switches: Option<Switches>,
    root: Option<bool>,
    /// clipboard.sh calls on their way.
    buttons_busy: bool,
    boot_busy: bool,
    /// Where the pointer was last, layout pixels.
    pointer: (f32, f32),
    last_input: f32,
    save_at: Option<f32>,
    /// General -> Reset settings and Phone -> Forget phones ask here first; it has every key while it
    /// is up. forget: it asks for Forget phones.
    dialog: Option<Dialog>,
    forget: bool,
    /// The QR button's code, over the screen until the phone has sent, its time is up or Back; when
    /// to ask the service for its link again.
    qr: Option<qr::Card>,
    qr_poll_at: f32,
    /// Settings -> QR in the corner, as last applied.
    corner: bool,
    quit: bool,
    /// The TV closed the app (SDL's quit, the compositor): no corner after the panel.
    closed: bool,
    dirty: bool,
    frames: u64,
}

impl Main {
    fn now(&self) -> f32 {
        self.start.elapsed().as_secs_f32() * 1000.0
    }

    fn apply_language(&mut self) {
        let lang = self.prefs.language(|| luna::tv_locale(LOCALE_BUDGET));
        strings::set_language(lang);
        if lang != self.lang {
            self.lang = lang;
            self.ui.forget_texts();
        }
    }

    /// A setting of the Settings window changed: the language, the theme and the transparency
    /// follow, and it is saved.
    fn apply_prefs(&mut self) {
        if self.prefs.on("appCorner") != self.corner {
            self.corner = !self.corner;
            log!("the corner {}", if self.corner { "on" } else { "off" });
            if self.corner {
                self.web_for_corner();
            } else if self.switches.is_some_and(|s| !s.buttons) {
                self.run_cmd(Cmd::Web(false));
            }
        }
        self.apply_language();
        self.ui.set_palette(self.prefs.palette());
        self.ui.opacity = self.prefs.opacity();
        self.schedule_save();
        self.dirty = true;
    }

    /// Settings -> QR in the corner on: the service alone, as the buttons are not in.
    fn web_for_corner(&mut self) {
        if self.prefs.on("appCorner") && self.root != Some(false) {
            self.run_cmd(Cmd::Web(true));
        }
    }

    fn schedule_save(&mut self) {
        if self.prefs.dirty && self.save_at.is_none() {
            self.save_at = Some(self.now() + SAVE_MS);
        }
    }

    fn spawn(&self, job: impl FnOnce(&Source, &Sender<Msg>) + Send + 'static) {
        let (source, tx) = (self.source.clone(), self.tx.clone());
        std::thread::spawn(move || job(&source, &tx));
    }

    /// clipboard.sh `cmd` as root, on a worker.
    fn run_cmd(&mut self, cmd: Cmd) {
        log!("clipboard.sh {cmd:?}");
        match cmd {
            Cmd::Buttons(_) => self.buttons_busy = true,
            Cmd::Boot(_) => self.boot_busy = true,
            Cmd::Status | Cmd::Web(_) => {}
        }
        self.spawn(move |s, tx| s.run(cmd, tx));
        self.dirty = true;
    }

    fn report(&mut self, fail: &Fail) {
        let key = match fail {
            Fail::NeedRoot(why) => {
                log!("no root: {why}");
                "toast.needRoot"
            }
            Fail::Failed(why) if why == "unsupported" || why == "foreign" => {
                log!("failed: {why}");
                if why == "foreign" {
                    "clip.foreign"
                } else {
                    "clip.unsupported"
                }
            }
            Fail::Failed(why) => {
                log!("failed: {why}");
                "toast.failed"
            }
        };
        self.ui.toast(&t(key), self.now());
        self.dirty = true;
    }

    fn handle_msg(&mut self, m: Msg) {
        match m {
            Msg::Baked(key, img) => self.ui.put_background(key, &img),
            Msg::Done(cmd, result) => {
                match cmd {
                    Cmd::Buttons(_) => self.buttons_busy = false,
                    Cmd::Boot(_) => self.boot_busy = false,
                    Cmd::Status | Cmd::Web(_) => {}
                }
                match result {
                    Ok(sw) => {
                        self.root = Some(true);
                        if let Some(sw) = sw {
                            log!(
                                "buttons {} foreign {} boot {} supported {}",
                                sw.buttons,
                                sw.foreign,
                                sw.boot,
                                sw.supported
                            );
                            self.switches = Some(sw);
                            // The corner needs the service, which otherwise runs with the buttons.
                            if !sw.buttons && matches!(cmd, Cmd::Status | Cmd::Buttons(false)) {
                                self.web_for_corner();
                            }
                        }
                        let toast = match cmd {
                            Cmd::Buttons(on) => Some(if on { "toast.buttonsOn" } else { "toast.buttonsOff" }),
                            Cmd::Boot(on) => Some(if on { "toast.bootOn" } else { "toast.bootOff" }),
                            Cmd::Status | Cmd::Web(_) => None,
                        };
                        if let Some(key) = toast {
                            self.ui.toast(&t(key), self.now());
                        }
                    }
                    Err(f) => {
                        if matches!(f, Fail::NeedRoot(_)) {
                            self.root = Some(false);
                        }
                        self.report(&f);
                        // What the keyboard is now, after a change that did not happen.
                        if matches!((cmd, &f), (Cmd::Buttons(_) | Cmd::Boot(_), Fail::Failed(_))) {
                            self.run_cmd(Cmd::Status);
                        }
                    }
                }
                self.poll_clip();
                self.dirty = true;
            }
        }
    }

    fn drain(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            self.handle_msg(m);
        }
    }

    /// The clipboard again from the service, if it changed.
    fn poll_clip(&mut self) {
        self.poll_at = self.now() + POLL_MS;
        match self.source.clip(self.clip_mark) {
            Ok(changed) => {
                if self.web != Some(true) {
                    self.web = Some(true);
                    self.dirty = true;
                }
                if let Some((mark, clip)) = changed {
                    self.clip_mark = Some(mark);
                    if self.clip.as_ref() != Some(&clip) {
                        log!("clipboard: {} bytes", clip.bytes);
                        self.clip = Some(clip);
                        self.dirty = true;
                    }
                }
            }
            Err(e) => {
                if self.web != Some(false) {
                    log!("the service: {e}");
                    (self.web, self.clip, self.clip_mark) = (Some(false), None, None);
                    self.dirty = true;
                }
            }
        }
    }

    /// Clear: the service empties the clipboard.
    fn clear(&mut self) {
        if !self.clip.as_ref().is_some_and(|c| !c.is_empty()) {
            return;
        }
        match self.source.clear() {
            Ok(()) => {
                log!("clipboard cleared");
                self.ui.toast(&t("toast.cleared"), self.now());
                self.poll_clip();
            }
            Err(e) => {
                log!("clear: {e}");
                self.ui.toast(&t("toast.failed"), self.now());
            }
        }
        self.dirty = true;
    }

    /// QR: a QR code from the service (asked for on a worker), and the card at once, which shows its
    /// address when it comes; the pairing code on it the first time. The service runs with the buttons.
    fn open_qr(&mut self) {
        if self.web != Some(true) {
            self.ui.toast(&t("toast.qrOff"), self.now());
            self.dirty = true;
            return;
        }
        log!("qr");
        self.spawn(|s, _| s.qr(true));
        let now = self.now();
        let pair = self.prefs.code_once();
        self.schedule_save();
        self.qr = Some(qr::Card::new(qr::Link::Gone, now, self.prefs.qr_seconds(), "qr.hint.clip", pair, "center"));
        self.qr_poll_at = now + QR_POLL_MS;
        self.dirty = true;
    }

    /// The code goes: the panel again, with the text the phone may have sent.
    fn close_qr(&mut self, why: &str) {
        log!("qr: closed ({why})");
        self.qr = None;
        self.last_input = self.now();
        self.poll_clip();
        self.dirty = true;
    }

    // ---------------------------------------------------------------- the panel ---

    /// The app manager launched us again (the launcher, make tv-launch): the window comes up.
    fn relaunch(&mut self) {
        log!("relaunch");
        unsafe { sdl::SDL_RaiseWindow(self.win) };
        self.last_input = self.now();
        self.poll_clip();
        self.dirty = true;
    }

    fn quit(&mut self, why: &str) {
        log!("quit ({why})");
        self.quit = true;
        self.closed = matches!(why, "SDL" | "closed by the compositor");
    }

    /// The Settings window's background baked on a worker, unless it is baked already.
    fn prebake(&mut self) {
        self.prebake_at = None;
        if let Some((key, job)) = menu::prebake(&self.ui) {
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(Msg::Baked(key, job()));
                sdl::wake();
            });
        }
    }

    /// ⚙: the Settings window instead of the panel, on the rail, the section it showed last.
    fn open_menu(&mut self) {
        log!("settings");
        self.menu.reopen(self.now());
        self.menu_open = true;
        self.dirty = true;
    }

    /// What the Settings window asks for after a key or the pointer.
    fn menu_out(&mut self, out: Out) {
        match out {
            Out::None => {}
            Out::Moved => self.dirty = true,
            Out::Changed => self.apply_prefs(),
            Out::Close => {
                log!("settings closed");
                self.menu_open = false;
                self.last_input = self.now();
                self.panel.open_on(self.now(), panel::Item::Settings);
                self.dirty = true;
            }
            Out::Leave => self.quit("a click beside Settings"),
            Out::Reset | Out::NewCode => {
                self.forget = out == Out::NewCode;
                self.ui.dialog_btns = None;
                self.dialog = Some(Dialog {
                    text: t(if self.forget { "app.confirmNewCode" } else { "app.confirmReset" }),
                    confirm: t("dialog.confirm"),
                    on_confirm: false,
                    opened: self.now(),
                });
                self.dirty = true;
            }
        }
    }

    /// A switch that goes through root: not before clipboard.sh has answered, and not without root.
    fn can_switch(&mut self, busy: bool) -> Option<Switches> {
        if self.root == Some(false) {
            self.report(&Fail::NeedRoot("asked again".into()));
            return None;
        }
        if busy {
            return None;
        }
        self.switches
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::None => {}
            Act::Moved => self.dirty = true,
            Act::Settings => self.open_menu(),
            Act::Qr => self.open_qr(),
            // On: only a keyboard the change was tried on, and nobody else's change over it. Off: always.
            Act::Buttons => {
                if let Some(sw) = self.can_switch(self.buttons_busy) {
                    match refusal(sw, sw.buttons) {
                        Some(why) => self.report(&Fail::Failed(why.into())),
                        None => self.run_cmd(Cmd::Buttons(!sw.buttons)),
                    }
                }
            }
            Act::Boot => {
                if let Some(sw) = self.can_switch(self.boot_busy) {
                    // A keyboard the change is not for: Start with TV starts the service alone, for
                    // the corner.
                    let sw = Switches { supported: sw.supported || self.prefs.on("appCorner"), ..sw };
                    match refusal(sw, sw.boot) {
                        Some(why) => self.report(&Fail::Failed(why.into())),
                        None => self.run_cmd(Cmd::Boot(!sw.boot)),
                    }
                }
            }
            Act::Clear => self.clear(),
            Act::Quit => self.quit("the user"),
        }
    }

    // ------------------------------------------------------------------- input ---

    fn key(&mut self, sym: i32, scancode: i32, repeat: bool) {
        if self.source.is_sim() && !repeat {
            if sym == sdl::K_R {
                return self.relaunch();
            }
            let n = (sym - K_1) as usize;
            if let Some(state) = tv::SIM_STATES.get(n).filter(|_| sym >= K_1) {
                // 1-4: the keyboard's states, as clipboard.sh would answer them.
                self.source.sim_set(Some(*state), None);
                return self.run_cmd(Cmd::Status);
            }
            if let Some((name, _)) = n.checked_sub(tv::SIM_STATES.len()).and_then(|i| clip::SAMPLES.get(i)) {
                // 5-7: the clipboards.
                self.source.sim_set(None, Some(*name));
                return self.poll_clip();
            }
        }
        self.last_input = self.now();
        let k = match sym {
            sdl::K_UP => Key::Up,
            sdl::K_DOWN => Key::Down,
            sdl::K_LEFT => Key::Left,
            sdl::K_RIGHT => Key::Right,
            sdl::K_RETURN | sdl::K_KP_ENTER => Key::Ok,
            sdl::K_AC_BACK | sdl::K_ESCAPE | sdl::K_BACKSPACE => Key::Back,
            _ if scancode == sdl::SCANCODE_WEBOS_BACK => Key::Back,
            _ => return,
        };
        if repeat && matches!(k, Key::Ok | Key::Back) {
            return;
        }
        if self.dialog.is_some() {
            return self.dialog_key(k);
        }
        if self.qr.is_some() {
            if matches!(k, Key::Ok | Key::Back) {
                self.close_qr("the user");
            }
            return;
        }
        if self.menu_open {
            let mk = match k {
                Key::Up => MKey::Up,
                Key::Down => MKey::Down,
                Key::Left => MKey::Left,
                Key::Right => MKey::Right,
                Key::Ok => MKey::Ok,
                Key::Back => MKey::Back,
            };
            let now = self.now();
            let out = self.menu.key(mk, &mut menu::Ctx { prefs: &mut self.prefs, version: VERSION }, now);
            return self.menu_out(out);
        }
        let act = self.panel.key(k);
        self.act(act);
    }

    /// The dialog's keys: ◀ Cancel, ▶ Confirm, OK takes the one in focus, Back cancels.
    fn dialog_key(&mut self, k: Key) {
        let Some(d) = &mut self.dialog else { return };
        match k {
            Key::Left => d.on_confirm = false,
            Key::Right => d.on_confirm = true,
            Key::Ok => {
                let yes = d.on_confirm;
                self.dialog = None;
                if yes {
                    self.confirmed();
                }
            }
            Key::Back => self.dialog = None,
            _ => {}
        }
        self.dirty = true;
    }

    /// The dialog confirmed. General -> Reset settings: the defaults, applied at once (the TV keeps
    /// Copy and Paste and Start with TV). Phone -> Forget phones: a new pairing code and key.
    fn confirmed(&mut self) {
        if self.forget {
            log!("phones forgotten");
            self.prefs.new_code();
            self.schedule_save();
            self.ui.toast(&t("toast.newCode"), self.now());
            self.dirty = true;
        } else {
            log!("settings reset");
            self.prefs.reset();
            self.apply_prefs();
            self.ui.toast(&t("toast.reset"), self.now());
        }
    }

    fn pointer_moved(&mut self, x: i32, y: i32) {
        let (x, y) = (x as f32, y as f32);
        self.pointer = (x, y);
        let now = self.now();
        self.last_input = now;
        if self.qr.is_some() {
            return;
        }
        if let Some(d) = &mut self.dialog {
            if let Some(yes) = self.ui.dialog_hit(x, y) {
                if d.on_confirm != yes {
                    d.on_confirm = yes;
                    self.dirty = true;
                }
            }
        } else if self.menu_open {
            let out = self.menu.pointer(x, y, false, &mut menu::Ctx { prefs: &mut self.prefs, version: VERSION }, now);
            self.menu_out(out);
        } else {
            let act = self.panel.pointer(x, y, false);
            self.act(act);
        }
    }

    fn click(&mut self, x: i32, y: i32) {
        let (x, y) = (x as f32, y as f32);
        self.pointer = (x, y);
        let now = self.now();
        self.last_input = now;
        if self.qr.is_some() {
            return self.close_qr("a click");
        }
        if self.dialog.is_some() {
            // A click on a button takes it; beside them it cancels.
            let yes = self.ui.dialog_hit(x, y);
            self.dialog = None;
            if yes == Some(true) {
                self.confirmed();
            }
            self.dirty = true;
        } else if self.menu_open {
            let out = self.menu.pointer(x, y, true, &mut menu::Ctx { prefs: &mut self.prefs, version: VERSION }, now);
            self.menu_out(out);
        } else {
            let act = self.panel.pointer(x, y, true);
            self.act(act);
        }
    }

    fn wheel(&mut self, dy: i32) {
        if self.menu_open && dy != 0 {
            let now = self.now();
            self.last_input = now;
            self.menu.wheel(dy, now);
            self.dirty = true;
        }
    }

    fn window_event(&mut self, w: u8) {
        match w {
            sdl::WINDOWEVENT_CLOSE => self.quit("closed by the compositor"),
            sdl::WINDOWEVENT_MINIMIZED => log!("window: minimized"),
            sdl::WINDOWEVENT_FOCUS_LOST => log!("window: focus lost"),
            sdl::WINDOWEVENT_FOCUS_GAINED => log!("window: focus gained"),
            _ => {}
        }
        self.dirty = true;
    }

    fn event(&mut self, e: &sdl::Event) {
        match e.kind() {
            sdl::QUIT => self.quit("SDL"),
            sdl::KEYDOWN => self.key(e.key_sym(), e.key_scancode(), e.key_repeat()),
            sdl::MOUSEMOTION => self.pointer_moved(e.mouse_x(), e.mouse_y()),
            sdl::MOUSEBUTTONDOWN if e.mouse_button() == 1 => self.click(e.mouse_x(), e.mouse_y()),
            sdl::MOUSEWHEEL => self.wheel(e.wheel_y()),
            sdl::WINDOWEVENT => self.window_event(e.window_event()),
            sdl::USEREVENT if e.user_code() == sdl::CODE_RELAUNCH => self.relaunch(),
            sdl::USEREVENT if e.user_code() == sdl::CODE_POWER => {
                let state = e.user_data1();
                log!("power state {state}");
                // The screen goes dark: nobody is looking at the panel.
                if matches!(state, sdl::POWER_SCREEN_OFF | sdl::POWER_SCREEN_SAVER) {
                    self.quit("screen off");
                }
            }
            sdl::WAKE => self.drain(),
            _ => {}
        }
    }

    // ----------------------------------------------------------------- drawing ---

    fn draw(&mut self, now: f32) {
        self.ui.tick(now);
        self.ui.opacity = 1.0;
        if self.source.is_sim() {
            // The desktop window is opaque: a stand-in for the picture under the panel.
            self.ui.clear([0, 0, 0, 255]);
            self.ui.draw_backdrop();
        } else {
            // The compositor shows the app below through the window's transparent pixels.
            self.ui.clear([0; 4]);
        }
        self.ui.opacity = self.prefs.opacity();
        if self.menu_open {
            self.menu.draw(&mut self.ui, &menu::Ctx { prefs: &mut self.prefs, version: VERSION }, now);
        } else {
            let view = View {
                clip: self.clip.as_ref(),
                web: self.web,
                switches: self.switches,
                root: self.root,
                buttons_busy: self.buttons_busy,
                boot_busy: self.boot_busy,
                corner: self.prefs.on("appCorner"),
            };
            self.panel.draw(&mut self.ui, &self.prefs, now, view);
        }
        if let Some(card) = &mut self.qr {
            self.ui.opacity = 1.0;
            card.draw(&mut self.ui, now, self.panel.right());
        }
        if let Some(d) = &self.dialog {
            self.ui.opacity = 1.0;
            self.ui.draw_dialog(d, now);
        }
        let min_x = if self.menu_open { 0.0 } else { self.panel.right() + 24.0 };
        self.ui.draw_toast(now, min_x);
    }

    fn frame(&mut self) {
        let now = self.now();
        self.draw(now);
        unsafe { sdl::SDL_RenderPresent(self.ren) };
        if self.frames == 0 {
            log!("first frame");
        }
        self.frames += 1;
        self.dirty = false;
    }

    fn animating(&self, now: f32) -> bool {
        let opening = if self.menu_open { self.menu.animating(now) } else { self.panel.animating(now) };
        let asking = self.dialog.as_ref().is_some_and(|d| now - d.opened < 160.0);
        let qr = self.qr.as_ref().is_some_and(|c| c.animating(now));
        opening || asking || qr || self.ui.toast_animating(now)
    }

    /// When the app closes for want of a key (Appearance -> Close after). The Settings window, the
    /// dialog and the QR code stay until they are closed.
    fn idle_at(&self) -> Option<f32> {
        let open = self.menu_open || self.dialog.is_some() || self.qr.is_some();
        (!open).then_some(self.last_input + self.prefs.auto_hide_ms())
    }

    fn timers(&mut self, now: f32) {
        if self.save_at.is_some_and(|t| now >= t) {
            self.save_at = None;
            self.prefs.save();
        }
        if self.idle_at().is_some_and(|t| now >= t) {
            self.quit("idle");
        }
        if now >= self.poll_at {
            self.poll_clip();
        }
        if self.prebake_at.is_some_and(|t| now >= t) {
            self.prebake();
        }
        if self.qr.is_some() && now >= self.qr_poll_at {
            self.qr_poll_at = now + QR_POLL_MS;
            let link = self.source.qr_url();
            if self.qr.as_mut().is_some_and(|c| !c.update(link, now)) {
                self.close_qr("the link is used or gone");
            }
            self.dirty = true;
        }
        if self.qr.as_ref().is_some_and(|c| c.left(now) <= 0.0) {
            self.close_qr("time");
        }
        if self.ui.toast_due().is_some_and(|t| now >= t) {
            self.dirty = true;
        }
    }

    fn run(&mut self) {
        let mut e = sdl::Event::zeroed();
        while !self.quit {
            let now = self.now();
            self.timers(now);
            if self.quit {
                break;
            }
            if self.animating(now) || self.dirty {
                self.frame();
                while !self.quit && unsafe { sdl::SDL_PollEvent(&mut e) } != 0 {
                    self.event(&e);
                }
                continue;
            }
            // Idle: sleep until an event, a worker's answer or the next timer.
            let mut wait = self.poll_at - now;
            let qr_at = self.qr.as_ref().map(|_| self.qr_poll_at);
            for at in [self.idle_at(), self.save_at, self.ui.toast_due(), self.prebake_at, qr_at].into_iter().flatten()
            {
                wait = wait.min(at - now);
            }
            if unsafe { sdl::SDL_WaitEventTimeout(&mut e, wait.clamp(10.0, POLL_MS) as i32) } != 0 {
                self.event(&e);
                while !self.quit && unsafe { sdl::SDL_PollEvent(&mut e) } != 0 {
                    self.event(&e);
                }
            }
            self.drain();
        }
    }

    // ------------------------------------------------------------- screenshots ---

    /// The workers' answers that are due (the simulator answers within half a second).
    fn settle(&mut self, wait: Duration) {
        while let Ok(m) = self.rx.recv_timeout(wait) {
            self.handle_msg(m);
        }
    }

    /// --shot: the panel out, then the keys (U D L R, O = OK, B = Back, W = the timers that are
    /// due, then wait for the workers, M<x>,<y> = the pointer, C = a click, T<ms> = the frame that
    /// long after the last key, else every transition finished), saved as a PNG.
    fn shot(&mut self, out: &str, keys: &[String]) {
        let set_clock = |m: &mut Main, at: f32| m.start = Instant::now() - Duration::from_millis(at as u64);
        let mut at = 0.0;
        set_clock(self, at);
        self.settle(Duration::from_millis(600));
        self.poll_clip();
        let (mut capture, mut pointer) = (None, (0, 0));
        for k in keys {
            // A frame between the keys, as on the TV (the panel learns where its tiles are from one).
            self.draw(at + 999.0);
            at += 1000.0;
            set_clock(self, at);
            self.last_input = at;
            let sym = match k.as_str() {
                "U" => sdl::K_UP,
                "D" => sdl::K_DOWN,
                "L" => sdl::K_LEFT,
                "R" => sdl::K_RIGHT,
                "O" => sdl::K_RETURN,
                "B" => sdl::K_ESCAPE,
                "W" => {
                    self.settle(Duration::from_millis(600));
                    let now = self.now();
                    self.poll_clip();
                    self.timers(now);
                    continue;
                }
                "C" => {
                    self.click(pointer.0, pointer.1);
                    self.settle(Duration::from_millis(600));
                    continue;
                }
                s if s.starts_with('T') => {
                    capture = s[1..].parse::<f32>().ok();
                    continue;
                }
                s if s.starts_with('M') => {
                    if let Some((x, y)) = s[1..].split_once(',') {
                        pointer = (x.parse().unwrap_or(0), y.parse().unwrap_or(0));
                        self.pointer_moved(pointer.0, pointer.1);
                    }
                    continue;
                }
                _ => continue,
            };
            self.key(sym, 0, false);
            self.settle(Duration::from_millis(600));
            self.poll_clip();
        }
        self.draw(at);
        let end = at + capture.unwrap_or(10_000.0);
        set_clock(self, end);
        // The panel stays for the picture however long it was left.
        self.last_input = end;
        let now = self.now();
        self.draw(now);
        save_png(self.ren, out);
    }
}

/// What the renderer holds, opaque, as a PNG (the screenshots).
fn save_png(ren: *mut sdl::Renderer, out: &str) {
    let (w, h) = (LAYOUT_W as i32, LAYOUT_H as i32);
    let mut img = paint::Rgba::new(w, h);
    let px = img.px.as_mut_ptr() as *mut _;
    if unsafe { sdl::SDL_RenderReadPixels(ren, std::ptr::null(), sdl::PIXELFORMAT_RGBA32, px, w * 4) } != 0 {
        log!("read pixels: {}", sdl::error());
        std::process::exit(1);
    }
    for p in img.px.chunks_mut(4) {
        p[3] = 255;
    }
    match paint::encode_png(&img).map(|b| std::fs::write(out, b)) {
        Ok(Ok(())) => log!("wrote {out}"),
        Ok(Err(e)) => log!("{out}: {e}"),
        Err(e) => log!("{out}: {e}"),
    }
}

/// The QR window until it closes (`--shot`: one frame of it, 3 s into its time, over the simulator's
/// picture with a band where the keyboard is). `pair`: the pairing code, the first time. True: the TV
/// closed the app.
fn run_qr(
    ui: &mut Ui,
    ren: *mut sdl::Renderer,
    prefs: &Prefs,
    opts: &Opts,
    source: &Source,
    pair: Option<String>,
) -> bool {
    let seconds = prefs.qr_seconds();
    let hint = if prefs.on("appPhoneType") { "qr.hint" } else { "qr.hint.clip" };
    let place = prefs.choice("appQrPlace");
    let sim_url = opts.qr.clone().filter(|u| !u.is_empty() && source.is_sim());
    if let Some((out, _)) = &opts.shot {
        let link = sim_url.map_or(qr::Link::Offline, qr::Link::Url);
        let mut card = qr::Card::new(link, -1000.0, seconds, hint, pair, place);
        ui.clear([0, 0, 0, 255]);
        ui.draw_backdrop();
        ui.fill(ui::rect(0.0, qr::KEYBOARD_TOP, LAYOUT_W, LAYOUT_H - qr::KEYBOARD_TOP), [0x3b, 0x3f, 0x44, 255], 1.0);
        card.draw(ui, 3000.0, 0.0);
        save_png(ren, out);
        return false;
    }
    qr::run(ui, ren, seconds, hint, pair, place, || match &sim_url {
        Some(url) => qr::Link::Url(url.clone()),
        None => source.qr_url(),
    })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opts = parse_args(&args);
    if opts.serve {
        // The service: no window, no SDL. Its log is its stderr (clipboard.sh sends it to a file).
        let (Some(app), Some(settings)) = (&opts.app, &opts.settings) else {
            eprintln!("usage: webocu-clipboard --serve --app <id> --settings <settings.json>");
            std::process::exit(2);
        };
        std::process::exit(web::main(app, settings));
    }
    if let Some(k) = &opts.keyboard {
        let [qml, start, work, settings] = k.as_slice() else {
            eprintln!("usage: webocu-clipboard --keyboard <qml dir> <maliit-server.sh> <work dir> <settings.json>");
            std::process::exit(2);
        };
        std::process::exit(keyboard::main(qml, start, work, settings));
    }
    let on_tv = opts.sim.is_none();
    let qr_mode = opts.qr.is_some();
    let shot = opts.shot.is_some();
    let ident = if on_tv { Ident::on_tv() } else { Ident::new(ident::DEFAULT_ID.into(), ident::exe_dir()) };
    if on_tv {
        log::to_file(&ident.log);
    }
    log!("WebOCU Clipboard {VERSION} as {} pid {} args {args:?}", ident.id, std::process::id());

    if on_tv {
        // The data folder as the app's own (clipboard.sh, as root, would make it root's): the settings
        // go there.
        if let Err(e) = std::fs::create_dir_all(&ident.data) {
            log!("{}: {e}", ident.data);
        }
        // SDL-webOS registers the app with the app manager under APPID: a copy's own.
        if std::env::var_os("APPID").is_none() {
            std::env::set_var("APPID", &ident.id);
        }
        if std::env::var_os("XDG_RUNTIME_DIR").is_none() {
            std::env::set_var("XDG_RUNTIME_DIR", "/tmp/xdg");
        }
    }
    let prefs_path = if on_tv { Some(ident.prefs.clone()) } else { opts.prefs.clone() };
    let prefs = Prefs::load(prefs_path.clone());
    let source = match on_tv {
        true => Source::Tv {
            root_dir: ident.root_dir.clone(),
            jail_dir: ident.jail_dir.clone(),
            port: prefs.service("webPort") as u16,
        },
        false => {
            Source::sim(!opts.noroot, opts.state.as_deref().unwrap_or("on"), opts.clip.as_deref().unwrap_or("text"))
        }
    };

    sdl::set_hint("SDL_RENDER_SCALE_QUALITY", "1");
    sdl::set_hint("SDL_VIDEO_EGL_ALLOW_TRANSPARENCY", "1");
    sdl::set_hint("SDL_VIDEO_ALLOW_SCREENSAVER", "1");
    sdl::set_hint("SDL_WEBOS_CURSOR_SLEEP_TIME", "keep");
    sdl::set_hint("SDL_QUIT_ON_LAST_WINDOW_CLOSE", "0");
    sdl::set_hint("SDL_WEBOS_WINDOW_TYPE", "_WEBOS_WINDOW_TYPE_OVERLAY");
    let mut mode = match (opts.corner, qr_mode) {
        (true, _) => Mode::Corner,
        (_, true) => Mode::Qr,
        _ => Mode::Panel,
    };
    mode.hints();
    if unsafe { sdl::SDL_Init(sdl::INIT_VIDEO | sdl::INIT_EVENTS) } != 0 {
        log!("SDL_Init: {}", sdl::error());
        std::process::exit(1);
    }
    // An alpha channel in the window's surface: the app below shows through.
    unsafe { sdl::SDL_GL_SetAttribute(sdl::GL_ALPHA_SIZE, 8) };
    let (w, h, flags) = match (on_tv, shot) {
        (true, _) => (1920, 1080, sdl::WINDOW_FULLSCREEN),
        (_, true) => (1920, 1080, 0),
        _ => (1280, 720, sdl::WINDOW_RESIZABLE),
    };
    let title = CString::new("WebOCU Clipboard").unwrap();
    let win = unsafe { sdl::SDL_CreateWindow(title.as_ptr(), 0, 0, w, h, flags) };
    if win.is_null() {
        log!("SDL_CreateWindow: {}", sdl::error());
        std::process::exit(1);
    }
    let rflags = if shot { sdl::RENDERER_SOFTWARE } else { sdl::RENDERER_ACCELERATED | sdl::RENDERER_PRESENTVSYNC };
    let mut ren = unsafe { sdl::SDL_CreateRenderer(win, -1, rflags) };
    if ren.is_null() && !shot {
        log!("accelerated renderer: {}; trying any", sdl::error());
        ren = unsafe { sdl::SDL_CreateRenderer(win, -1, 0) };
    }
    if ren.is_null() {
        log!("SDL_CreateRenderer: {}", sdl::error());
        std::process::exit(1);
    }
    let (mut ww, mut wh, mut alpha) = (0, 0, -1);
    unsafe {
        sdl::SDL_RenderSetLogicalSize(ren, LAYOUT_W as i32, LAYOUT_H as i32);
        sdl::SDL_SetRenderDrawBlendMode(ren, sdl::BLENDMODE_BLEND);
        sdl::SDL_GetWindowSize(win, &mut ww, &mut wh);
        sdl::SDL_GL_GetAttribute(sdl::GL_ALPHA_SIZE, &mut alpha);
    }
    log!("SDL {} video {} window {ww}x{wh} alpha {alpha}", sdl::version(), sdl::video_driver());

    let font_dirs: Vec<String> = match &opts.sim {
        None => vec!["/usr/share/fonts".into()],
        Some(d) => {
            vec![
                format!("{d}/fs/usr/share/fonts"),
                "/usr/share/fonts/truetype/dejavu".into(),
                "/usr/share/fonts".into(),
            ]
        }
    };
    let Some(fonts) = text::Fonts::find(&font_dirs) else {
        log!("no font in {font_dirs:?}");
        std::process::exit(1);
    };
    log!("fonts: {}", fonts.faces.iter().map(|f| f.path.as_str()).collect::<Vec<_>>().join(" / "));

    let mut ui = Ui::new(ren, fonts, prefs.palette());
    if !on_tv {
        let b = ui::backdrop();
        ui.backdrop = sdl::Tex::from_rgba(ren, b.w, b.h, &b.px);
    }
    // The panel or the QR card, then the corner while Settings -> QR in the corner is on.
    let corner_on = || on_tv && !shot && Prefs::load(prefs_path.clone()).on("appCorner");
    let mut seen = if mode == Mode::Corner { source.qr_serial().unwrap_or(0) } else { 0 };
    // The corner's start ring: at the keeper's first launch, and after the panel or the QR card.
    let mut intro = opts.intro;
    let mut back = false;
    let mut first = true;
    loop {
        if !first {
            mode.hints();
        }
        first = false;
        if mode != Mode::Panel {
            // As the panel may have left them: its transparency, its entrance and a clip.
            ui.opacity = 1.0;
            ui.set_tf(ui::NO_TF);
            ui.clip(None);
        }
        match mode {
            Mode::Qr => {
                // The QR window reads the settings and leaves them to the panel, but for the mark that
                // it has shown the pairing code.
                let mut prefs = Prefs::load(prefs_path.clone());
                let pair = prefs.code_once();
                if !shot && prefs.dirty {
                    prefs.save();
                }
                let mut prefs = prefs.without_file();
                ui.set_palette(prefs.palette());
                strings::set_language(prefs.language(|| luna::tv_locale(LOCALE_BUDGET)));
                if run_qr(&mut ui, ren, &prefs, &opts, &source, pair) {
                    break;
                }
                seen = source.qr_serial().unwrap_or(seen);
            }
            Mode::Panel => match run_panel(win, ren, ui, source.clone(), opts.clone(), prefs_path.clone()) {
                Some((back, closed)) => {
                    ui = back;
                    if closed {
                        break;
                    }
                    seen = source.qr_serial().unwrap_or(seen);
                }
                None => return,
            },
            Mode::Corner => {
                ui.set_palette(Prefs::load(prefs_path.clone()).palette());
                if let Some((out, _)) = &opts.shot {
                    // One frame of the circle, over the simulator's picture.
                    ui.clear([0, 0, 0, 255]);
                    ui.draw_backdrop();
                    corner::draw(&mut ui);
                    save_png(ren, out);
                    break;
                }
                // After the panel or the card (the start ring then), not until the pointer has left.
                match corner::run(&mut ui, ren, &source, corner_on, &mut seen, intro, !back) {
                    corner::Next::Qr => mode = Mode::Qr,
                    corner::Next::Panel => mode = Mode::Panel,
                    corner::Next::Quit => break,
                }
                continue;
            }
        }
        if !corner_on() {
            break;
        }
        mode = Mode::Corner;
        intro = true;
        back = true;
    }
    log!("exit");
    // The textures go before their renderer (see run_panel).
    drop(ui);
    unsafe {
        sdl::SDL_DestroyRenderer(ren);
        sdl::SDL_DestroyWindow(win);
        sdl::SDL_Quit();
    }
}

/// What the window is for now.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Panel,
    Qr,
    Corner,
}

impl Mode {
    /// The window's focus, its pointer and Back for each: the panel has them all; the QR card none (the
    /// keyboard keeps them); the corner the pointer in its square.
    fn hints(self) {
        let (back, focus, region) = match self {
            Mode::Panel => ("true", "needFocus=true", ""),
            Mode::Qr => ("false", "needFocus=false", "none"),
            Mode::Corner => ("false", "needFocus=false", corner::REGION),
        };
        sdl::set_hint("SDL_WEBOS_ACCESS_POLICY_KEYS_BACK", back);
        sdl::set_hint("SDL_WEBOS_SURFACE_PROPS", focus);
        sdl::set_hint("SDL_WEBOS_INPUT_REGION", region);
    }
}

/// The panel until it closes; the Ui back for the corner, and whether the TV closed the app (None
/// after --shot).
fn run_panel(
    win: *mut sdl::Window,
    ren: *mut sdl::Renderer,
    ui: Ui,
    source: Source,
    opts: Opts,
    prefs_path: Option<String>,
) -> Option<(Ui, bool)> {
    let shot = opts.shot.is_some();
    let mut prefs = Prefs::load(prefs_path);
    if shot {
        prefs = prefs.without_file();
    } else {
        // The service's settings and the pairing in the file, to be seen and edited there.
        prefs.fill_service();
        if prefs.dirty {
            prefs.save();
        }
    }
    let (tx, rx) = channel();
    let mut m = Main {
        win,
        ren,
        ui,
        panel: Panel::default(),
        menu: Menu::new(0.0),
        menu_open: false,
        prebake_at: None,
        source,
        tx,
        rx,
        opts,
        start: Instant::now(),
        prefs,
        lang: "",
        clip: None,
        clip_mark: None,
        poll_at: 0.0,
        web: None,
        switches: None,
        root: None,
        buttons_busy: false,
        boot_busy: false,
        pointer: (LAYOUT_W, LAYOUT_H),
        last_input: 0.0,
        save_at: None,
        dialog: None,
        forget: false,
        qr: None,
        qr_poll_at: 0.0,
        corner: false,
        quit: false,
        closed: false,
        dirty: true,
        frames: 0,
    };
    m.ui.opacity = m.prefs.opacity();
    m.corner = m.prefs.on("appCorner");
    // The clipboard, and clipboard.sh asked what the keyboard has.
    m.poll_clip();
    m.run_cmd(Cmd::Status);
    m.panel.open(0.0);
    if !shot {
        // At once, before the TV's language is asked (up to LOCALE_BUDGET at the first start).
        m.frame();
    }
    m.apply_language();
    if let Some((out, keys)) = m.opts.shot.clone() {
        m.shot(&out, &keys);
        return None;
    }
    // The entrance from now, seen whole however long the start took.
    let now = m.now();
    m.panel.open(now);
    m.last_input = now;
    m.prebake_at = Some(now + PREBAKE_MS);
    m.run();
    log!("panel closed");
    if m.prefs.dirty {
        m.prefs.save();
    }
    // The Ui (its textures) goes on to the corner, or is dropped before its renderer: SDL_Quit
    // destroys the renderer and frees every texture it holds, and a Tex dropped after that frees one
    // twice.
    Some((m.ui, m.closed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn command_line() {
        let o = parse_args(&args(&[r#"{"x":1}"#]));
        assert!(o.sim.is_none() && o.shot.is_none());
        let o = parse_args(&args(&[
            "--sim", "fixtures", "--noroot", "--state", "foreign", "--clip", "long", "--shot", "x.png", "D", "T500",
        ]));
        assert_eq!(o.sim.as_deref(), Some("fixtures"));
        assert!(o.noroot);
        assert_eq!((o.state.as_deref(), o.clip.as_deref()), (Some("foreign"), Some("long")));
        assert_eq!(o.shot, Some(("x.png".into(), args(&["D", "T500"]))));
        assert_eq!(parse_args(&args(&[r#"{"qr":true}"#])).qr.as_deref(), Some(""), "the QR window");
        let o = parse_args(&args(&["--serve", "--app", "webocu.clipboard", "--settings", "/d/settings.json"]));
        assert!(o.serve);
        assert_eq!((o.app.as_deref(), o.settings.as_deref()), (Some("webocu.clipboard"), Some("/d/settings.json")));
        let o = parse_args(&args(&["--keyboard", "/q", "/m.sh", "/w", "/s.json"]));
        assert_eq!(o.keyboard, Some(args(&["/q", "/m.sh", "/w", "/s.json"])));
    }
}
