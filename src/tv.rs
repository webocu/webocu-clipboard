//! The TV: the package's scripts/clipboard.sh as root (through the Homebrew Channel's exec, as the
//! other webocu apps run their root scripts) and the clipboard, which the service (web.rs, started by
//! clipboard.sh with the buttons) holds in memory and the app asks for on 127.0.0.1. Every
//! clipboard.sh call runs on a worker thread and answers through a Msg.
//!
//!   clipboard.sh status          "ok buttons=on|off|partial|foreign boot=on|off supported=yes|no"
//!   clipboard.sh buttons on|off  Copy, QR and Paste in LG's keyboard and the service, now (the
//!                                keyboard restarts)
//!   clipboard.sh boot on|off     the buttons at every TV start (an init.d link)
//!   clipboard.sh web on|off      the service alone (Settings -> Phone -> appCorner: QR without the
//!                                keyboard's buttons)
//!
//! clipboard.sh always exits 0 and says "ok ..." or "error <why>" on its last line: an exec that fails
//! is no root. The simulator has no TV: Source::Sim plays one, with or without root (--noroot), and
//! keeps its keyboard's state and its clipboard.

use crate::clip::{self, Clip};
use crate::luna;
use crate::qr::Link;
use crate::web;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// clipboard.sh buttons waits up to 10 s for the keyboard to come back after its restart, twice when
/// the change has to be taken out again.
const ROOT: Duration = Duration::from_secs(30);
/// The service is on this TV: it answers at once.
const LOCAL: Duration = Duration::from_millis(300);
/// The QR code's link: a missed answer closes the code, so a TV that is busy gets longer.
const LINK: Duration = Duration::from_millis(1000);
/// The simulator's link for the QR code.
const SIM_LINK: &str = "http://192.168.1.50:11011/";

/// Why a request did not happen.
#[derive(Clone, Debug, PartialEq)]
pub enum Fail {
    /// root was not to be had.
    NeedRoot(String),
    /// clipboard.sh said no ("unsupported", "foreign", ...).
    Failed(String),
}

/// What clipboard.sh says of the keyboard and the init.d link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switches {
    /// Copy and Paste are in the keyboard.
    pub buttons: bool,
    /// Something else is mounted over the keyboard's files.
    pub foreign: bool,
    /// The buttons go in at every TV start.
    pub boot: bool,
    /// The keyboard's files are ones the change was tried on.
    pub supported: bool,
}

/// What a clipboard.sh call was for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    Status,
    Buttons(bool),
    Boot(bool),
    Web(bool),
}

impl Cmd {
    fn args(self) -> &'static str {
        match self {
            Cmd::Status => "status",
            Cmd::Buttons(true) => "buttons on",
            Cmd::Buttons(false) => "buttons off",
            Cmd::Boot(true) => "boot on",
            Cmd::Boot(false) => "boot off",
            Cmd::Web(true) => "web on",
            Cmd::Web(false) => "web off",
        }
    }
}

pub enum Msg {
    /// clipboard.sh answered: the switches (None when it said only "ok"), or why not.
    Done(Cmd, Result<Option<Switches>, Fail>),
    /// The Settings window's background, baked ahead on a worker.
    Baked(crate::ui::BackKey, crate::paint::Rgba),
}

/// The simulator's TV.
pub struct SimTv {
    pub root: bool,
    pub buttons: bool,
    pub foreign: bool,
    pub boot: bool,
    pub supported: bool,
    /// The service runs without the buttons (web on).
    pub web: bool,
    /// The clipboard's text.
    pub clip: String,
    /// Bumped at every change of the clipboard, as the service's version.
    pub stamp: u64,
}

impl SimTv {
    fn switches(&self) -> Switches {
        Switches { buttons: self.buttons, foreign: self.foreign, boot: self.boot, supported: self.supported }
    }
}

#[derive(Clone)]
pub enum Source {
    /// The app's folder as root and as the jail see it, the service's port.
    Tv {
        root_dir: String,
        jail_dir: String,
        port: u16,
    },
    Sim(Arc<Mutex<SimTv>>),
}

fn send(tx: &Sender<Msg>, m: Msg) {
    let _ = tx.send(m);
    crate::sdl::wake();
}

/// A shell command that runs one of the package's scripts as root, wherever the app's folder is.
fn root_script(root_dir: &str, jail_dir: &str, script: &str) -> String {
    let dirs = [root_dir, jail_dir].map(luna::quote).join(" ");
    format!(
        r#"run() {{ for d in {dirs}; do [ -f "$d/scripts/{script}" ] && {{ /bin/sh "$d/scripts/{script}" "$@"; return; }}; done; echo "error no {script}"; }}; run"#
    )
}

/// clipboard.sh's last line: "ok buttons=on boot=off supported=yes" (status, buttons, boot),
/// "ok ...", or "error <why>".
pub fn answer(stdout: &str) -> Result<Option<Switches>, Fail> {
    let last = stdout.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("");
    let Some(rest) = last.strip_prefix("ok") else {
        let why = last.strip_prefix("error ").unwrap_or(last);
        return Err(Fail::Failed(if why.is_empty() { "no answer".into() } else { why.chars().take(200).collect() }));
    };
    let word = |k: &str| rest.split_whitespace().find_map(|w| w.strip_prefix(k));
    Ok(match (word("buttons="), word("boot="), word("supported=")) {
        (Some(b), Some(boot), Some(sup)) => {
            Some(Switches { buttons: b == "on", foreign: b == "foreign", boot: boot == "on", supported: sup == "yes" })
        }
        _ => None,
    })
}

impl Source {
    /// The simulator's TV: the keyboard `state` (on, off, unsupported, foreign) and the clipboard
    /// holding the sample `clip` (clip::SAMPLES).
    pub fn sim(root: bool, state: &str, clip: &str) -> Source {
        let mut s = SimTv {
            root,
            buttons: false,
            foreign: false,
            boot: false,
            supported: true,
            web: false,
            clip: clip::sample(clip).into(),
            stamp: 1,
        };
        s.set_state(state);
        Source::Sim(Arc::new(Mutex::new(s)))
    }

    pub fn is_sim(&self) -> bool {
        matches!(self, Source::Sim(_))
    }

    /// clipboard.sh `cmd` as root; the answer comes as Msg::Done.
    pub fn run(&self, cmd: Cmd, tx: &Sender<Msg>) {
        let result = match self {
            Source::Tv { root_dir, jail_dir, .. } => {
                let line = format!("{} {}", root_script(root_dir, jail_dir, "clipboard.sh"), cmd.args());
                match luna::root_exec(&line, ROOT) {
                    Ok(out) => {
                        crate::log!("clipboard.sh {}: {} {}", cmd.args(), out.stdout.trim(), out.stderr.trim());
                        answer(&out.stdout)
                    }
                    Err(e) => Err(Fail::NeedRoot(e)),
                }
            }
            Source::Sim(s) => {
                let restart = matches!(cmd, Cmd::Buttons(_) | Cmd::Boot(true));
                std::thread::sleep(Duration::from_millis(if restart { 400 } else { 100 }));
                let mut s = s.lock().unwrap();
                match cmd {
                    _ if !s.root => Err(Fail::NeedRoot("simulator: no root".into())),
                    Cmd::Buttons(_) | Cmd::Boot(true) if s.foreign => Err(Fail::Failed("foreign".into())),
                    Cmd::Buttons(true) if !s.supported => Err(Fail::Failed("unsupported".into())),
                    _ => {
                        match cmd {
                            Cmd::Buttons(on) => s.buttons = on,
                            Cmd::Boot(on) => {
                                s.boot = on;
                                s.buttons |= on && s.supported;
                                s.web |= on;
                            }
                            Cmd::Web(on) => s.web = on,
                            _ => {}
                        }
                        Ok(Some(s.switches()))
                    }
                }
            }
        };
        send(tx, Msg::Done(cmd, result));
    }

    /// The clipboard when it changed since `seen` (the service's version, or the simulator's stamp):
    /// the new version and what it holds; Ok(None) when it did not change. Err: the service does not
    /// answer (it runs only while the buttons are in). Asked on the main thread: the service is on
    /// this TV.
    pub fn clip(&self, seen: Option<u64>) -> Result<Option<(u64, Clip)>, String> {
        match self {
            Source::Tv { port, .. } => {
                let r = web::request(*port, "GET", "/clip", b"", LOCAL)?;
                let version = r.version.filter(|_| r.code == 200).ok_or_else(|| format!("GET /clip: {}", r.code))?;
                if Some(version) == seen {
                    return Ok(None);
                }
                Ok(Some((version, Clip::new(&r.body, r.body.len() as u64))))
            }
            Source::Sim(s) => {
                let s = s.lock().unwrap();
                if !s.buttons && !s.web {
                    return Err("no service: it runs with the buttons, or with the corner".into());
                }
                if Some(s.stamp) == seen {
                    return Ok(None);
                }
                Ok(Some((s.stamp, Clip::new(s.clip.as_bytes(), s.clip.len() as u64))))
            }
        }
    }

    /// Empties the clipboard (the service's DELETE /clip).
    pub fn clear(&self) -> Result<(), String> {
        match self {
            Source::Tv { port, .. } => match web::request(*port, "DELETE", "/clip", b"", LOCAL)? {
                r if r.code == 204 || r.code == 200 => Ok(()),
                r => Err(format!("DELETE /clip: {}", r.code)),
            },
            Source::Sim(s) => {
                let mut s = s.lock().unwrap();
                s.clip.clear();
                s.stamp += 1;
                Ok(())
            }
        }
    }

    /// A new QR code from the service. `launch`: its QR window launched too, which is this app: a
    /// relaunch (the panel's QR button, on a worker); without, the corner's card (at once).
    pub fn qr(&self, launch: bool) {
        if let Source::Tv { port, .. } = self {
            match web::request(*port, "GET", if launch { "/qr" } else { "/qr?here" }, b"", LINK) {
                Ok(r) => crate::log!("qr: {}", r.code),
                Err(e) => crate::log!("qr: {e}"),
            }
        }
    }

    /// The link a QR code shows, as the service has it now.
    pub fn qr_url(&self) -> Link {
        match self {
            Source::Tv { port, .. } => match web::request(*port, "GET", "/qr/url", b"", LINK) {
                Ok(r) if r.code == 200 => Link::Url(String::from_utf8_lossy(&r.body).into_owned()),
                Ok(r) if r.code == 503 => Link::Offline,
                Ok(_) => Link::Gone,
                Err(e) => {
                    crate::log!("qr: {e}");
                    Link::Gone
                }
            },
            Source::Sim(_) => Link::Url(SIM_LINK.into()),
        }
    }

    /// How many QR codes the service has made so far (X-Version of /qr/url): the corner tells a QR
    /// button's relaunch (a new code) from the launcher's. None: no service.
    pub fn qr_serial(&self) -> Option<u64> {
        match self {
            Source::Tv { port, .. } => web::request(*port, "GET", "/qr/url", b"", LOCAL).ok()?.version,
            Source::Sim(_) => Some(0),
        }
    }

    /// The simulator's keyboard or clipboard changes (the sim's number keys).
    pub fn sim_set(&self, state: Option<&str>, clip: Option<&str>) {
        if let Source::Sim(s) = self {
            let mut s = s.lock().unwrap();
            if let Some(state) = state {
                s.set_state(state);
            }
            if let Some(name) = clip {
                s.clip = clip::sample(name).into();
                s.stamp += 1;
            }
        }
    }
}

impl SimTv {
    /// The keyboard as `state` says: on, off, unsupported, foreign.
    fn set_state(&mut self, state: &str) {
        (self.buttons, self.foreign, self.supported) = match state {
            "on" => (true, false, true),
            "unsupported" => (false, false, false),
            "foreign" => (false, true, false),
            _ => (false, false, true),
        };
    }
}

/// The simulator's keyboard states, for its number keys.
pub const SIM_STATES: &[&str] = &["on", "off", "unsupported", "foreign"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers() {
        let on = Switches { buttons: true, foreign: false, boot: false, supported: true };
        assert_eq!(answer("ok buttons=on boot=off supported=yes\n"), Ok(Some(on)));
        assert_eq!(
            answer("x\nok buttons=foreign boot=on supported=no"),
            Ok(Some(Switches { buttons: false, foreign: true, boot: true, supported: false }))
        );
        assert_eq!(answer("ok buttons=partial boot=off supported=yes"), Ok(Some(Switches { buttons: false, ..on })));
        assert_eq!(answer("ok cleared"), Ok(None));
        assert_eq!(answer("error unsupported"), Err(Fail::Failed("unsupported".into())));
        assert_eq!(answer(""), Err(Fail::Failed("no answer".into())));
        let cmd = root_script("/root/app", "/jail/app", "clipboard.sh");
        assert!(cmd.starts_with("run() {") && cmd.contains("'/root/app' '/jail/app'"), "{cmd}");
        assert_eq!(Cmd::Buttons(true).args(), "buttons on");
    }

    #[test]
    fn the_simulator() {
        let (tx, rx) = std::sync::mpsc::channel();
        let s = Source::sim(true, "off", "text");
        assert!(s.clip(None).is_err(), "the service runs with the buttons");
        s.run(Cmd::Buttons(true), &tx);
        assert!(matches!(rx.recv().unwrap(), Msg::Done(_, Ok(Some(Switches { buttons: true, .. })))));
        let (mark, c) = s.clip(None).unwrap().unwrap();
        assert!(c.bytes > 0);
        assert!(s.clip(Some(mark)).unwrap().is_none(), "unchanged");
        s.clear().unwrap();
        let (_, c) = s.clip(Some(mark)).unwrap().unwrap();
        assert_eq!(c.bytes, 0);
        let s = Source::sim(true, "unsupported", "empty");
        s.run(Cmd::Buttons(true), &tx);
        assert!(matches!(rx.recv().unwrap(), Msg::Done(_, Err(Fail::Failed(w))) if w == "unsupported"));
        let s = Source::sim(false, "on", "empty");
        s.run(Cmd::Buttons(false), &tx);
        assert!(matches!(rx.recv().unwrap(), Msg::Done(_, Err(Fail::NeedRoot(_)))));
    }

    #[test]
    fn the_service() {
        let settings = std::env::temp_dir().join(format!("webocu-clipboard-tv-{}.json", std::process::id()));
        std::fs::write(&settings, r#"{"appPairing": false}"#).unwrap();
        let svc = std::sync::Arc::new(web::Service::new(web::Config {
            port: 0,
            limit: 4096,
            link_life: Duration::from_secs(60),
            launch: vec![],
            host: Some("10.0.0.2".into()),
            settings: Some(settings.to_string_lossy().into_owned()),
            ime: |_| {},
        }));
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || web::run(l, svc));
        let s = Source::Tv { root_dir: String::new(), jail_dir: String::new(), port };
        let (v, c) = s.clip(None).unwrap().unwrap();
        assert_eq!(c, Clip::default(), "empty at the start");
        assert!(s.clip(Some(v)).unwrap().is_none());
        web::request(port, "PUT", "/clip", "abc".as_bytes(), LOCAL).unwrap();
        let (v2, c) = s.clip(Some(v)).unwrap().unwrap();
        assert_eq!((c.text.as_str(), c.bytes, v2 > v), ("abc", 3, true));
        assert_eq!(s.clear(), Ok(()));
        let (_, c) = s.clip(Some(v2)).unwrap().unwrap();
        assert_eq!(c.bytes, 0);
        // The panel's QR button: the TV's address, then the phone's text.
        assert_eq!((s.qr_url(), s.qr_serial()), (Link::Gone, Some(0)), "no QR code yet");
        s.qr(true);
        assert_eq!((s.qr_url(), s.qr_serial()), (Link::Url("http://10.0.0.2:0/".into()), Some(1)));
        assert_eq!(web::request(port, "POST", "/", b"from the phone", LOCAL).unwrap().code, 204);
        assert_eq!(s.qr_url(), Link::Gone, "a phone sent: the code closes");
        assert_eq!(s.clip(None).unwrap().unwrap().1.text, "from the phone");
        let _ = std::fs::remove_file(settings);
        let dead = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let none = Source::Tv { root_dir: String::new(), jail_dir: String::new(), port: dead };
        assert!(none.clip(None).is_err(), "no service");
    }
}
