//! The TV: the package's scripts/clipboard.sh as root (through the Homebrew Channel's exec, as the
//! other webocu apps run their root scripts) and the clipboard, clip.txt in the app's data folder,
//! which the app reads and empties itself. Every clipboard.sh call runs on a worker thread and answers
//! through a Msg.
//!
//!   clipboard.sh status          "ok buttons=on|off|partial|foreign boot=on|off supported=yes|no"
//!   clipboard.sh buttons on|off  Copy and Paste in LG's keyboard, now (the keyboard restarts)
//!   clipboard.sh boot on|off     the buttons at every TV start (an init.d link)
//!   clipboard.sh clear           empties clip.txt, when the app cannot
//!
//! clipboard.sh always exits 0 and says "ok ..." or "error <why>" on its last line: an exec that fails
//! is no root. The simulator has no TV: Source::Sim plays one, with or without root (--noroot), and
//! keeps its keyboard's state and its clipboard.

use crate::clip::{self, Clip};
use crate::luna;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// clipboard.sh buttons waits up to 10 s for the keyboard to come back after its restart, twice when
/// the change has to be taken out again.
const ROOT: Duration = Duration::from_secs(30);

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
    Clear,
}

impl Cmd {
    fn args(self) -> &'static str {
        match self {
            Cmd::Status => "status",
            Cmd::Buttons(true) => "buttons on",
            Cmd::Buttons(false) => "buttons off",
            Cmd::Boot(true) => "boot on",
            Cmd::Boot(false) => "boot off",
            Cmd::Clear => "clear",
        }
    }
}

pub enum Msg {
    /// clipboard.sh answered: the switches (None for clear), or why not.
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
    /// The clipboard's text.
    pub clip: String,
    /// Bumped at every change of the clipboard, as a new mtime of clip.txt.
    pub stamp: u64,
}

impl SimTv {
    fn switches(&self) -> Switches {
        Switches { buttons: self.buttons, foreign: self.foreign, boot: self.boot, supported: self.supported }
    }
}

#[derive(Clone)]
pub enum Source {
    Tv { root_dir: String, jail_dir: String, clip: String },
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
/// "ok ..." (clear), or "error <why>".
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
                    Cmd::Buttons(true) | Cmd::Boot(true) if !s.supported => Err(Fail::Failed("unsupported".into())),
                    Cmd::Clear => {
                        s.clip.clear();
                        s.stamp += 1;
                        Ok(None)
                    }
                    _ => {
                        match cmd {
                            Cmd::Buttons(on) => s.buttons = on,
                            Cmd::Boot(on) => {
                                s.boot = on;
                                s.buttons |= on;
                            }
                            _ => {}
                        }
                        Ok(Some(s.switches()))
                    }
                }
            }
        };
        send(tx, Msg::Done(cmd, result));
    }

    /// The clipboard when it changed since `seen` (clip.txt's mtime and length, or the simulator's
    /// stamp): the new mark and what it holds. Read on the main thread: a small file in the app's own
    /// folder. No file is an empty clipboard.
    pub fn clip(&self, seen: Option<(SystemTime, u64)>) -> Option<((SystemTime, u64), Clip)> {
        match self {
            Source::Tv { clip, .. } => {
                let Ok(meta) = std::fs::metadata(clip) else {
                    let mark = (SystemTime::UNIX_EPOCH, 0);
                    return (Some(mark) != seen).then(|| (mark, Clip::default()));
                };
                let mark = (meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), meta.len());
                if Some(mark) == seen {
                    return None;
                }
                Some((mark, Clip::read(clip, meta.len())))
            }
            Source::Sim(s) => {
                let s = s.lock().unwrap();
                let mark = (SystemTime::UNIX_EPOCH + Duration::from_secs(s.stamp), s.stamp);
                if Some(mark) == seen {
                    return None;
                }
                Some((mark, Clip::new(s.clip.as_bytes(), s.clip.len() as u64)))
            }
        }
    }

    /// Empties the clipboard without root: clip.txt is open to all (clipboard.sh makes it 0666). An
    /// error says to ask root.
    pub fn clear(&self) -> Result<(), String> {
        match self {
            Source::Tv { clip, .. } => match std::fs::OpenOptions::new().write(true).truncate(true).open(clip) {
                Ok(_) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(format!("{clip}: {e}")),
            },
            Source::Sim(s) => {
                let mut s = s.lock().unwrap();
                s.clip.clear();
                s.stamp += 1;
                Ok(())
            }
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
        let (mark, c) = s.clip(None).unwrap();
        assert!(c.bytes > 0);
        assert!(s.clip(Some(mark)).is_none(), "unchanged");
        s.run(Cmd::Buttons(true), &tx);
        assert!(matches!(rx.recv().unwrap(), Msg::Done(_, Ok(Some(Switches { buttons: true, .. })))));
        s.clear().unwrap();
        let (_, c) = s.clip(Some(mark)).unwrap();
        assert_eq!(c.bytes, 0);
        let s = Source::sim(true, "unsupported", "empty");
        s.run(Cmd::Buttons(true), &tx);
        assert!(matches!(rx.recv().unwrap(), Msg::Done(_, Err(Fail::Failed(w))) if w == "unsupported"));
        let s = Source::sim(false, "on", "empty");
        s.run(Cmd::Buttons(false), &tx);
        assert!(matches!(rx.recv().unwrap(), Msg::Done(_, Err(Fail::NeedRoot(_)))));
    }

    #[test]
    fn the_file() {
        let path = std::env::temp_dir().join(format!("clipboard-clip-{}.txt", std::process::id()));
        let path = path.to_string_lossy().into_owned();
        let s = Source::Tv { root_dir: String::new(), jail_dir: String::new(), clip: path.clone() };
        let (none, c) = s.clip(None).unwrap();
        assert_eq!(c, Clip::default(), "no file: empty");
        assert!(s.clip(Some(none)).is_none());
        assert_eq!(s.clear(), Ok(()), "nothing to clear");
        std::fs::write(&path, "abc").unwrap();
        let (mark, c) = s.clip(Some(none)).unwrap();
        assert_eq!((c.text.as_str(), c.bytes), ("abc", 3));
        assert_eq!(s.clear(), Ok(()));
        let (_, c) = s.clip(Some(mark)).unwrap();
        assert_eq!(c.bytes, 0);
        let _ = std::fs::remove_file(path);
    }
}
