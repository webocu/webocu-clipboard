//! The clipboard's service: `webocu-clipboard --serve`, which scripts/clipboard.sh starts as root
//! with the keyboard's buttons and stops with them. It holds the clipboard, in memory only (nothing of
//! it is written anywhere), and lets a phone send it texts from a page at the TV's address, which the
//! QR buttons show. HTTP on one port (webPort in settings.json), std only, one thread a connection.
//!
//!   from this TV (127.0.0.1) only:
//!     GET    /clip     the clipboard; X-Version changes with it (the panel, the keyboard's Paste)
//!     PUT    /clip     the body is the clipboard, cut to clipLimit (the keyboard's Copy: the field)
//!     DELETE /clip     the clipboard emptied (the panel's Clear)
//!     GET    /qr       a QR button: the QR window launched, and the address it shows (200), or none
//!                      (503: the TV has no network address); /qr?here: no launch (the corner's card
//!                      is in the app's window already)
//!     GET    /qr/url   the QR window: the address (200) until a phone has sent or the code's time is
//!                      over (204), none (503); X-Version counts the codes so far (the corner tells a QR
//!                      button's relaunch from the launcher's by it)
//!     GET    /typed    the keyboard, always waiting: a phone's text to type into the field (200), or
//!                      none within TYPED_WAIT (204); the newest request alone gets it
//!   from anywhere:
//!     GET    /         the page, in the app's language: the pairing code's form, or (paired, or
//!                      pairing off) a field, Send, Clear and the TV's clipboard
//!     POST   /pair     the pairing code: right, the phones' key in a cookie (204); wrong (403); too
//!                      many wrong ones this hour (429)
//!     POST   /         a phone's text, as often as it likes: into the clipboard, and to the keyboard
//!                      when Settings -> appPhoneType is on; without the cookie, refused (401)
//!
//! Typing: the keyboard with the app's buttons waits on /typed and types the text itself. When none
//! waits (a keyboard the app does not change), the text goes to the field through the TV's input
//! method (ime_type: com.webos.service.ime/insertText).
//!
//! Pairing (Settings -> appPairing, on by default): a phone types the TV's code (six digits, Settings
//! -> Phone) once, and its browser keeps the phones' key (128 bits, which nobody guesses) from then on;
//! Forget phones in Settings makes a new code and key. A code is tried FAILS_AN_HOUR times an hour at
//! most. Pairing off: anyone on the network may send and see. These settings are read from
//! settings.json at every request. The clipboard is clipLimit bytes of UTF-8 at most: the keyboard's
//! Copy is cut to it, a phone's longer text is refused.
//!
//! Settings -> Phone -> appCorner: while it is on, the service launches the app with {"corner":true}
//! whenever no app process runs and the screen is lit (keep_corner): the TV closes overlays (about two
//! minutes after a launch, and when a full-screen app starts), and the corner comes back. The first
//! launch, before the app was ever seen running, adds "intro" (the circle's start); the relaunches
//! come back quietly.

use crate::prefs::Prefs;
use crate::strings::t_in;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// A request's head (the request line and the headers) is this long at most.
const HEAD_MAX: usize = 8192;
/// A body from the TV itself is this long at most: the keyboard's Copy sends the whole field, as the
/// keyboard's library keeps it (SHADOW_MAX in helpers/src/clipkbd.c), and the service cuts it.
const LOCAL_BODY_MAX: usize = 16384;
/// How long a connection may take to send its request or read the answer.
const IO_TIMEOUT: Duration = Duration::from_secs(10);
/// Connections at once from the network, and from the TV itself (the keyboard's /typed waits).
const LAN_CONNS: usize = 8;
const LOCAL_CONNS: usize = 32;
/// How long a QR code waits for a phone's first text.
pub const QR_LIFE: Duration = Duration::from_secs(300);
/// How long the keyboard's /typed waits before it asks again.
const TYPED_WAIT: Duration = Duration::from_secs(50);
/// How long a remote keyboard is registered with the input method before insertText.
const IME_SETTLE: Duration = Duration::from_secs(1);
/// Wrong pairing codes in an hour; after them the form waits until the hour is over.
const FAILS_AN_HOUR: usize = 10;
const HOUR: Duration = Duration::from_secs(3600);
/// The cookie with the phones' key, for ten years.
const COOKIE: &str = "wcb";
/// How often the corner's keeper looks for the app, and how long it waits after a launch.
const CORNER_LOOK: Duration = Duration::from_secs(2);
const CORNER_LAUNCHED: Duration = Duration::from_secs(8);
const PAGE: &str = include_str!("../assets/web.html");

pub struct Config {
    pub port: u16,
    /// The longest text, bytes.
    pub limit: usize,
    /// How long a QR code waits for a phone (QR_LIFE).
    pub link_life: Duration,
    /// The command that brings the QR window up (luna-send on the TV).
    pub launch: Vec<String>,
    /// The TV's address in links; None: the system's (tv_ip).
    pub host: Option<String>,
    /// settings.json: pairing, typing, the code and the key; None: the defaults (pairing on, no code).
    pub settings: Option<String>,
    /// Types a phone's text when no keyboard waits on /typed (ime_type on the TV).
    pub ime: fn(String),
}

/// The QR code up last: the address it shows, until when, and whether a phone has sent since.
struct Link {
    /// None: the TV had no network address.
    url: Option<String>,
    until: Instant,
    sent: bool,
}

impl Link {
    fn live(&self, now: Instant) -> bool {
        !self.sent && now < self.until
    }
}

struct State {
    clip: String,
    version: u64,
    link: Option<Link>,
    /// QR codes so far.
    links: u64,
    /// When wrong pairing codes came, this hour.
    fails: Vec<Instant>,
    /// The texts to type so far and the last of them; the newest /typed waiting, and how many wait.
    typed: (u64, String),
    waiter: u64,
    waiting: usize,
}

pub struct Service {
    cfg: Config,
    state: Mutex<State>,
    changed: Condvar,
    /// Open connections: [from the TV, from the network].
    conns: [AtomicUsize; 2],
}

struct Request {
    method: String,
    path: String,
    cookie: String,
    body: Vec<u8>,
}

struct Response {
    code: u16,
    ctype: &'static str,
    body: Vec<u8>,
    version: Option<u64>,
    cookie: Option<String>,
}

impl Response {
    fn new(code: u16, ctype: &'static str, body: impl Into<Vec<u8>>) -> Response {
        Response { code, ctype, body: body.into(), version: None, cookie: None }
    }

    fn text(code: u16, body: impl Into<Vec<u8>>) -> Response {
        Response::new(code, "text/plain; charset=utf-8", body)
    }

    fn empty(code: u16) -> Response {
        Response::text(code, "")
    }
}

fn reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        411 => "Length Required",
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        _ => "Service Unavailable",
    }
}

/// What settings.json says now: the app's language, pairing and typing on, the pairing code, the
/// phones' key.
struct Phone {
    lang: &'static str,
    pairing: bool,
    typing: bool,
    code: String,
    key: String,
}

/// `webocu-clipboard --serve --app <id> --settings <file>`: the service, until it is killed.
pub fn main(app_id: &str, settings: &str) -> i32 {
    // Started in the background by a shell that goes away: a hangup is not for the service.
    unsafe { libc::signal(libc::SIGHUP, libc::SIG_IGN) };
    let prefs = Prefs::load(Some(settings.to_string()));
    let cfg = Config {
        port: prefs.service("webPort") as u16,
        limit: prefs.service("clipLimit") as usize,
        link_life: QR_LIFE,
        launch: launch_cmd(app_id, serde_json::json!({ "qr": true })),
        host: None,
        settings: Some(settings.to_string()),
        ime: ime_type,
    };
    // The service before this one (clipboard.sh starts it again after an update) may still hold the
    // port for a moment.
    let mut tries = 0;
    let listener = loop {
        match TcpListener::bind((Ipv4Addr::UNSPECIFIED, cfg.port)) {
            Ok(l) => break l,
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && tries < 20 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => {
                log!("port {}: {e}", cfg.port);
                return 1;
            }
        }
    };
    log!("serving on port {} for {app_id}: texts up to {} B", cfg.port, cfg.limit);
    let (app, settings) = (app_id.to_string(), settings.to_string());
    std::thread::spawn(move || keep_corner(&app, &settings));
    run(listener, Arc::new(Service::new(cfg)));
    0
}

/// luna-send's launch of the app with these params.
fn launch_cmd(app_id: &str, params: serde_json::Value) -> Vec<String> {
    let launch = serde_json::json!({ "id": app_id, "params": params }).to_string();
    ["luna-send", "-n", "1", "luna://com.webos.service.applicationmanager/launch", &launch].map(String::from).to_vec()
}

/// Settings -> Phone -> appCorner: the app launched with {"corner":true} whenever none of its
/// processes runs (the service and --keyboard are not the app) and the screen is lit (a launch under
/// a dark screen would light it); with "intro" too while the app was never seen running.
fn keep_corner(app_id: &str, settings: &str) {
    let comm = app_comm();
    let mut launched: Option<Instant> = None;
    let mut seen = false;
    loop {
        std::thread::sleep(CORNER_LOOK);
        if !Prefs::load(Some(settings.to_string())).on("appCorner")
            || launched.is_some_and(|t| t.elapsed() < CORNER_LAUNCHED)
        {
            continue;
        }
        if app_running(std::path::Path::new("/proc"), &comm) {
            seen = true;
            continue;
        }
        if !screen_lit() {
            continue;
        }
        log!("the corner: launched{}", if seen { "" } else { ", the start circle" });
        launched = Some(Instant::now());
        let launch = launch_cmd(app_id, serde_json::json!({ "corner": true, "intro": !seen }));
        seen = true;
        if let Some((cmd, args)) = launch.split_first() {
            let st =
                Command::new(cmd).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
            if !st.is_ok_and(|s| s.success()) {
                log!("the corner's launch failed");
            }
        }
    }
}

/// The app's process name as /proc has it: its binary's name, 15 bytes at most.
fn app_comm() -> String {
    let exe = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
    exe.unwrap_or_else(|| "webocu-clipboard".into()).chars().take(15).collect()
}

/// An app process runs: one named `comm` that is neither the service nor --keyboard.
fn app_running(proc_dir: &std::path::Path, comm: &str) -> bool {
    let Ok(dir) = std::fs::read_dir(proc_dir) else { return false };
    dir.flatten().any(|e| {
        let read = |f: &str| std::fs::read(e.path().join(f)).unwrap_or_default();
        String::from_utf8_lossy(&read("comm")).trim_end() == comm && {
            let args = read("cmdline");
            let has = |w: &[u8]| args.split(|b| *b == 0).any(|a| a == w);
            !has(b"--serve") && !has(b"--keyboard")
        }
    })
}

/// One luna-send call's reply as JSON (Null: none). luna-send writes nothing into a pipe on this
/// firmware; a variable takes its reply.
fn luna(url: &str, payload: &str) -> serde_json::Value {
    let cmd = "r=$(luna-send -n 1 -w 5000 \"$1\" \"$2\" </dev/null 2>&1); echo \"$r\"";
    let out = Command::new("/bin/sh").args(["-c", cmd, "sh", url, payload]).stdin(Stdio::null()).output();
    let reply = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let json = reply.find('{').map_or("", |i| &reply[i..]);
    serde_json::from_str(json.trim()).unwrap_or_default()
}

/// The TV's screen is on (tvpower says Active), or the TV does not say.
fn screen_lit() -> bool {
    match luna("luna://com.webos.service.tvpower/power/getPowerState", "{}").get("state") {
        Some(state) => state == "Active",
        None => true,
    }
}

/// A phone's text into the field that has the focus, through the TV's input method, in the
/// background. insertText typed only while a remote keyboard was registered (tried on a webOS Hub),
/// so one is, for the moment of the call. Without a field in focus nothing is typed.
fn ime_type(text: String) {
    std::thread::spawn(move || {
        let remote = Command::new("luna-send")
            .args(["-i", "luna://com.webos.service.ime/registerRemoteKeyboard", r#"{"subscribe":true}"#])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        std::thread::sleep(IME_SETTLE);
        let payload = serde_json::json!({ "text": text, "replace": false }).to_string();
        let reply = luna("luna://com.webos.service.ime/insertText", &payload);
        if let Ok(mut r) = remote {
            let _ = r.kill();
            let _ = r.wait();
        }
        match reply.get("returnValue") {
            Some(serde_json::Value::Bool(true)) => log!("typed through the input method: {} B", text.len()),
            _ => log!("the input method did not type it: {}", reply.get("errorText").unwrap_or(&reply)),
        }
    });
}

/// Takes the listener's connections, each on a thread of its own.
pub fn run(listener: TcpListener, svc: Arc<Service>) {
    for stream in listener.incoming() {
        match stream {
            Ok(s) => svc.clone().accept(s),
            Err(e) => log!("accept: {e}"),
        }
    }
}

impl Service {
    pub fn new(cfg: Config) -> Service {
        // The version starts at the clock, so that one seen before a restart is not met again.
        let version = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(1, |d| d.as_millis() as u64);
        let state = State {
            clip: String::new(),
            version,
            link: None,
            links: 0,
            fails: Vec::new(),
            typed: (0, String::new()),
            waiter: 0,
            waiting: 0,
        };
        Service {
            cfg,
            state: Mutex::new(state),
            changed: Condvar::new(),
            conns: [AtomicUsize::new(0), AtomicUsize::new(0)],
        }
    }

    fn accept(self: Arc<Self>, stream: TcpStream) {
        let local = stream.peer_addr().is_ok_and(|a| a.ip().is_loopback());
        let (slot, max) = if local { (0, LOCAL_CONNS) } else { (1, LAN_CONNS) };
        if self.conns[slot].fetch_add(1, Ordering::SeqCst) >= max {
            self.conns[slot].fetch_sub(1, Ordering::SeqCst);
            return;
        }
        std::thread::spawn(move || {
            self.connection(stream, local);
            self.conns[slot].fetch_sub(1, Ordering::SeqCst);
        });
    }

    fn connection(&self, mut stream: TcpStream, local: bool) {
        let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
        let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
        let max = if local { LOCAL_BODY_MAX } else { self.cfg.limit };
        let response = match read_request(&mut stream, max) {
            Ok(req) => self.handle(&req, local),
            Err(code) => Response::empty(code),
        };
        let _ = write_response(&mut stream, &response);
    }

    fn handle(&self, req: &Request, local: bool) -> Response {
        let path = req.path.split('?').next().unwrap_or("");
        match (req.method.as_str(), path) {
            ("GET", "/clip") if local => self.get_clip(),
            ("PUT", "/clip") if local => match String::from_utf8(req.body.clone()) {
                Ok(mut text) => {
                    text.truncate(text.floor_char_boundary(self.cfg.limit));
                    log!("copy: {} B", text.len());
                    self.set_clip(text);
                    Response::empty(204)
                }
                Err(_) => Response::empty(400),
            },
            ("DELETE", "/clip") if local => {
                log!("cleared");
                self.set_clip(String::new());
                Response::empty(204)
            }
            ("GET", "/qr") if local => self.qr(!req.path.ends_with("?here")),
            ("GET", "/qr/url") if local => self.qr_url(),
            ("GET", "/typed") if local => self.typed(),
            ("GET", "/") => self.page(req),
            ("POST", "/") => self.send(req),
            ("POST", "/pair") => self.pair(req),
            _ => Response::text(404, "Not found\n"),
        }
    }

    /// Settings -> Phone and the pairing, as settings.json has them now (the app writes it).
    fn phone(&self) -> Phone {
        let p = Prefs::load(self.cfg.settings.clone());
        Phone {
            lang: p.app_language(),
            pairing: p.on("appPairing"),
            typing: p.on("appPhoneType"),
            code: p.pair_code().to_string(),
            key: p.phone_key().to_string(),
        }
    }

    /// A text as sent: UTF-8, `limit` bytes at most.
    fn text(&self, body: &[u8]) -> Result<String, u16> {
        if body.len() > self.cfg.limit {
            return Err(413);
        }
        std::str::from_utf8(body).map(str::to_string).map_err(|_| 400)
    }

    fn get_clip(&self) -> Response {
        let s = self.state.lock().unwrap();
        Response { version: Some(s.version), ..Response::text(200, s.clip.clone()) }
    }

    fn set_clip(&self, text: String) {
        let mut s = self.state.lock().unwrap();
        s.clip = text;
        s.version += 1;
    }

    /// A QR button: the QR window with the TV's address, until a phone sends or its time is over;
    /// `launch`: the window launched too.
    fn qr(&self, launch: bool) -> Response {
        let host = self.cfg.host.clone().or_else(tv_ip);
        let url = host.map(|h| format!("http://{h}:{}/", self.cfg.port));
        let until = Instant::now() + self.cfg.link_life;
        let mut s = self.state.lock().unwrap();
        s.link = Some(Link { url: url.clone(), until, sent: false });
        s.links += 1;
        drop(s);
        log!("qr: {}", if url.is_some() { "up" } else { "no network address" });
        if launch {
            self.launch();
        }
        match url {
            Some(u) => Response::text(200, u),
            None => Response::empty(503),
        }
    }

    /// The QR window, launched through the app manager (on its way: the window asks /qr/url).
    fn launch(&self) {
        let Some((cmd, args)) = self.cfg.launch.split_first() else { return };
        match Command::new(cmd).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    if let Ok(st) = child.wait().map(|s| s.success()) {
                        if !st {
                            log!("the QR window's launch failed");
                        }
                    }
                });
            }
            Err(e) => log!("{cmd}: {e}"),
        }
    }

    fn qr_url(&self) -> Response {
        let s = self.state.lock().unwrap();
        let r = match &s.link {
            Some(l) if l.live(Instant::now()) => match &l.url {
                Some(u) => Response::text(200, u.clone()),
                None => Response::empty(503),
            },
            _ => Response::empty(204),
        };
        Response { version: Some(s.links), ..r }
    }

    /// The keyboard waits here for a phone's text. Only the newest request gets it, so that a second
    /// wait (a keyboard view made again) does not type it twice; an older one gets 204 and asks again.
    fn typed(&self) -> Response {
        let mut s = self.state.lock().unwrap();
        s.waiter += 1;
        s.waiting += 1;
        let (me, seen) = (s.waiter, s.typed.0);
        let until = Instant::now() + TYPED_WAIT;
        let r = loop {
            if s.typed.0 != seen {
                break if s.waiter == me { Response::text(200, s.typed.1.clone()) } else { Response::empty(204) };
            }
            let now = Instant::now();
            if now >= until {
                break Response::empty(204);
            }
            s = self.changed.wait_timeout(s, until - now).unwrap().0;
        };
        s.waiting -= 1;
        r
    }

    /// The page: the pairing code's form until the phone is paired (or pairing is off).
    fn page(&self, req: &Request) -> Response {
        let phone = self.phone();
        let s = self.state.lock().unwrap();
        let html = match allowed(&phone, req) {
            true => render(phone.lang, "live", self.cfg.limit, &s.clip, phone.typing),
            false => render(phone.lang, "pair", self.cfg.limit, "", phone.typing),
        };
        Response::new(200, "text/html; charset=utf-8", html)
    }

    /// A phone's text: the clipboard, the QR code closed, and typed into the field (appPhoneType).
    fn send(&self, req: &Request) -> Response {
        let phone = self.phone();
        if !allowed(&phone, req) {
            return Response::empty(401);
        }
        let text = match self.text(&req.body) {
            Ok(t) if t.is_empty() => return Response::empty(400),
            Ok(t) => t,
            Err(code) => return Response::empty(code),
        };
        log!("sent: {} B", text.len());
        let mut s = self.state.lock().unwrap();
        s.clip = text.clone();
        s.version += 1;
        if let Some(l) = &mut s.link {
            l.sent = true;
        }
        let by_ime = phone.typing && s.waiting == 0;
        if phone.typing {
            s.typed = (s.typed.0 + 1, text.clone());
        }
        self.changed.notify_all();
        drop(s);
        if by_ime {
            (self.cfg.ime)(text);
        }
        Response::empty(204)
    }

    /// The pairing code from a phone (digits; anything else in it is left out). Right: the phones'
    /// key in its cookie. FAILS_AN_HOUR wrong codes, then none is tried until the hour is over.
    fn pair(&self, req: &Request) -> Response {
        let phone = self.phone();
        if !phone.pairing {
            return Response::empty(404);
        }
        let code: String = String::from_utf8_lossy(&req.body).chars().filter(char::is_ascii_digit).collect();
        let mut s = self.state.lock().unwrap();
        let now = Instant::now();
        s.fails.retain(|t| now.duration_since(*t) < HOUR);
        if s.fails.len() >= FAILS_AN_HOUR {
            log!("pairing: too many wrong codes this hour");
            return Response::empty(429);
        }
        if phone.code.is_empty() || phone.key.is_empty() || !same(&code, &phone.code) {
            s.fails.push(now);
            log!("pairing: a wrong code ({} this hour)", s.fails.len());
            return Response::empty(403);
        }
        log!("pairing: a phone paired");
        let cookie = format!("{COOKIE}={}; Path=/; Max-Age=315360000; HttpOnly; SameSite=Lax", phone.key);
        Response { cookie: Some(cookie), ..Response::empty(204) }
    }
}

/// The request may send and see the clipboard: pairing is off, or its cookie has the phones' key.
fn allowed(phone: &Phone, req: &Request) -> bool {
    !phone.pairing || (!phone.key.is_empty() && same(cookie(&req.cookie, COOKIE), &phone.key))
}

/// A cookie's value in a Cookie header, "" when it is not there.
fn cookie<'a>(header: &'a str, name: &str) -> &'a str {
    header.split(';').filter_map(|c| c.trim().split_once('=')).find(|(n, _)| *n == name).map_or("", |(_, v)| v)
}

/// a == b, in a time that does not tell how much of them matched.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// `buf` filled from /dev/urandom.
pub fn random(buf: &mut [u8]) -> std::io::Result<()> {
    std::fs::File::open("/dev/urandom")?.read_exact(buf)
}

/// 16 random bytes in base64url (the phones' key).
pub fn new_token() -> std::io::Result<String> {
    let mut b = [0u8; 16];
    random(&mut b)?;
    Ok(base64url(&b))
}

fn base64url(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | ((*b as u32) << (16 - 8 * i)));
        for i in 0..=chunk.len() {
            out.push(A[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

/// A request: the head (HEAD_MAX at most), then a body of Content-Length bytes (`limit` at most). An
/// Err is the status code to answer with.
fn read_request(stream: &mut impl Read, limit: usize) -> Result<Request, u16> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 2048];
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if buf.len() > HEAD_MAX {
            return Err(431);
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return Err(400),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    };
    let head = std::str::from_utf8(&buf[..head_end]).map_err(|_| 400u16)?;
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, path) = (first.next().unwrap_or("").to_string(), first.next().unwrap_or("").to_string());
    if method.is_empty() || !path.starts_with('/') {
        return Err(400);
    }
    let (mut length, mut cookie) = (0usize, String::new());
    for l in lines {
        let Some((name, value)) = l.split_once(':') else { continue };
        let value = value.trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "content-length" => length = value.parse().map_err(|_| 400u16)?,
            "transfer-encoding" => return Err(501),
            "cookie" => cookie = value.chars().take(1000).collect(),
            _ => {}
        }
    }
    if length > limit {
        return Err(413);
    }
    let mut body = buf[head_end + 4..].to_vec();
    if body.len() < length {
        let mut rest = vec![0u8; length - body.len()];
        stream.read_exact(&mut rest).map_err(|_| 400u16)?;
        body.extend_from_slice(&rest);
    }
    body.truncate(length);
    Ok(Request { method, path, cookie, body })
}

fn write_response(stream: &mut impl Write, r: &Response) -> std::io::Result<()> {
    let version = r.version.map(|v| format!("X-Version: {v}\r\n")).unwrap_or_default();
    let cookie = r.cookie.as_ref().map(|c| format!("Set-Cookie: {c}\r\n")).unwrap_or_default();
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n{version}{cookie}Cache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        r.code,
        reason(r.code),
        r.ctype,
        r.body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(&r.body)?;
    stream.flush()
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// The page in `lang`, `state` live (a field, Send and Clear) or pair (the code's form): assets/web.html
/// with its `{{name}}`s filled in, every value escaped. The names: lang, state, limit, clip, clipState,
/// lead (as Settings -> appPhoneType has it, `typing`), else the string `web.<name>`.
fn render(lang: &str, state: &str, limit: usize, clip: &str, typing: bool) -> String {
    let mut out = String::with_capacity(PAGE.len() + clip.len() * 2);
    let mut rest = PAGE;
    while let Some(i) = rest.find("{{") {
        out.push_str(&rest[..i]);
        let Some(j) = rest[i..].find("}}") else { break };
        let name = &rest[i + 2..i + j];
        let value = match name {
            "lang" => lang.to_string(),
            "state" => state.to_string(),
            "limit" => limit.to_string(),
            "clip" if clip.is_empty() => t_in(lang, "web.empty"),
            "clip" => clip.to_string(),
            "clipState" => (if clip.is_empty() { "empty" } else { "full" }).to_string(),
            "lead" if !typing => t_in(lang, "web.leadClip"),
            other => t_in(lang, &format!("web.{other}")),
        };
        out.push_str(&escape(&value));
        rest = &rest[i + j + 2..];
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------------- the TV's address ---

/// The TV's address on its network: the IPv4 address of the interface the default route goes through
/// (the one with the lowest metric), else the first IPv4 address that is up and not loopback.
pub fn tv_ip() -> Option<String> {
    let addrs = ipv4_addrs();
    let route = std::fs::read_to_string("/proc/net/route").unwrap_or_default();
    default_iface(&route)
        .and_then(|i| addrs.iter().find(|(name, _)| *name == i))
        .or_else(|| addrs.iter().find(|(_, a)| !a.is_loopback()))
        .map(|(_, a)| a.to_string())
}

/// The interface of the default route in /proc/net/route (Destination 0, the route up).
fn default_iface(route: &str) -> Option<String> {
    route
        .lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let flags = u32::from_str_radix(f.get(3)?, 16).ok()?;
            let metric: u32 = f.get(6)?.parse().ok()?;
            (f[1] == "00000000" && flags & 1 == 1).then(|| (metric, f[0].to_string()))
        })
        .min()
        .map(|(_, name)| name)
}

/// The IPv4 addresses of the interfaces that are up.
fn ipv4_addrs() -> Vec<(String, Ipv4Addr)> {
    let mut out = Vec::new();
    unsafe {
        let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut list) != 0 {
            return out;
        }
        let mut p = list;
        while !p.is_null() {
            let a = &*p;
            let up = a.ifa_flags & libc::IFF_UP as u32 != 0;
            if up && !a.ifa_addr.is_null() && (*a.ifa_addr).sa_family as i32 == libc::AF_INET {
                let sin = &*(a.ifa_addr as *const libc::sockaddr_in);
                let name = std::ffi::CStr::from_ptr(a.ifa_name).to_string_lossy().into_owned();
                out.push((name, Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr))));
            }
            p = a.ifa_next;
        }
        libc::freeifaddrs(list);
    }
    out
}

// ------------------------------------------------------------------------- the client ---

/// What the service answered.
#[derive(Debug, Default)]
pub struct Reply {
    pub code: u16,
    /// X-Version (GET /clip, GET /qr/url).
    pub version: Option<u64>,
    pub body: Vec<u8>,
}

/// One request to the service on this TV, within `timeout`: the panel and the QR window.
pub fn request(port: u16, method: &str, path: &str, body: &[u8], timeout: Duration) -> Result<Reply, String> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut s = TcpStream::connect_timeout(&addr, timeout).map_err(|e| format!("127.0.0.1:{port}: {e}"))?;
    let _ = s.set_read_timeout(Some(timeout));
    let _ = s.set_write_timeout(Some(timeout));
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    s.write_all(head.as_bytes()).and_then(|_| s.write_all(body)).map_err(|e| format!("{method} {path}: {e}"))?;
    let mut buf = Vec::new();
    s.take(64 * 1024).read_to_end(&mut buf).map_err(|e| format!("{method} {path}: {e}"))?;
    let end = buf.windows(4).position(|w| w == b"\r\n\r\n").ok_or_else(|| format!("{method} {path}: no answer"))?;
    let head = String::from_utf8_lossy(&buf[..end]);
    let mut lines = head.split("\r\n");
    let code = lines.next().and_then(|l| l.split(' ').nth(1)).and_then(|c| c.parse().ok()).unwrap_or(0);
    let version = lines
        .filter_map(|l| l.split_once(':'))
        .find(|(n, _)| n.trim().eq_ignore_ascii_case("x-version"))
        .and_then(|(_, v)| v.trim().parse().ok());
    Ok(Reply { code, version, body: buf[end + 4..].to_vec() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "abcdefghijklmnopqrstuv";

    /// A settings.json of a test's own, in the temp folder.
    fn settings(name: &str, json: &str) -> String {
        let p = std::env::temp_dir().join(format!("webocu-clipboard-{name}-{}.json", std::process::id()));
        std::fs::write(&p, json).unwrap();
        p.to_string_lossy().into_owned()
    }

    fn service(settings: Option<String>, life: Duration) -> Arc<Service> {
        Arc::new(Service::new(Config {
            port: 11011,
            limit: 16,
            link_life: life,
            launch: vec!["true".into()],
            host: Some("10.0.0.2".into()),
            settings,
            ime: |_| {},
        }))
    }

    fn req(method: &str, path: &str, body: &str) -> Request {
        Request { method: method.into(), path: path.into(), cookie: String::new(), body: body.into() }
    }

    fn with(mut r: Request, cookie: &str) -> Request {
        r.cookie = cookie.into();
        r
    }

    fn html(r: Response) -> String {
        String::from_utf8(r.body).unwrap()
    }

    /// The service on a port of its own, and its address.
    fn listening(svc: Arc<Service>) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || run(l, svc));
        port
    }

    #[test]
    fn requests() {
        let raw = b"POST /abc?x=1 HTTP/1.1\r\nHost: x\r\nAccept-Language: de\r\nCookie: wcb=k\r\nContent-Length: 5\r\n\r\nhello";
        let r = read_request(&mut &raw[..], 16).unwrap();
        assert_eq!((r.method.as_str(), r.path.as_str()), ("POST", "/abc?x=1"));
        assert_eq!((r.cookie.as_str(), r.body.as_slice()), ("wcb=k", &b"hello"[..]));
        let long = b"POST / HTTP/1.1\r\nContent-Length: 17\r\n\r\n";
        assert_eq!(read_request(&mut &long[..], 16).err(), Some(413), "over the limit, before the body");
        let chunked = b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n";
        assert_eq!(read_request(&mut &chunked[..], 16).err(), Some(501));
        let huge = [b'a'; HEAD_MAX + 10];
        assert_eq!(read_request(&mut &huge[..], 16).err(), Some(431));
        assert_eq!(read_request(&mut &b"GET x HTTP/1.1\r\n\r\n"[..], 16).err(), Some(400));
        assert_eq!(read_request(&mut &b"GET / HTTP/1.1\r\n"[..], 16).err(), Some(400), "cut short");
    }

    #[test]
    fn the_clipboard() {
        let s = service(None, Duration::from_secs(60));
        let r = s.handle(&req("GET", "/clip", ""), true);
        assert_eq!((r.code, r.body.len()), (200, 0));
        let v0 = r.version.unwrap();
        assert_eq!(s.handle(&req("PUT", "/clip", "Привет"), true).code, 204);
        let r = s.handle(&req("GET", "/clip", ""), true);
        assert_eq!((r.body.as_slice(), r.version), ("Привет".as_bytes(), Some(v0 + 1)));
        assert_eq!(s.handle(&req("PUT", "/clip", "Привет, мир"), true).code, 204);
        let r = s.handle(&req("GET", "/clip", ""), true);
        assert_eq!(r.body.as_slice(), "Привет, м".as_bytes(), "cut to 16 B, between characters");
        let mut bad = req("PUT", "/clip", "");
        bad.body = vec![0xff, 0xfe];
        assert_eq!(s.handle(&bad, true).code, 400, "not UTF-8");
        assert_eq!(s.handle(&req("DELETE", "/clip", ""), true).code, 204);
        assert_eq!(s.handle(&req("GET", "/clip", ""), true).body.len(), 0);
        for (m, p) in [
            ("GET", "/clip"),
            ("PUT", "/clip"),
            ("DELETE", "/clip"),
            ("GET", "/qr"),
            ("GET", "/qr/url"),
            ("GET", "/typed"),
        ] {
            assert_eq!(s.handle(&req(m, p, "x"), false).code, 404, "{m} {p} from the network");
        }
        assert_eq!(s.handle(&req("POST", "/pair", ""), false).code, 403, "no code made yet: none is right");
    }

    #[test]
    fn a_phone_pairs_once_and_sends_often() {
        let file = settings("pair", &format!(r#"{{"pairCode":"123456","phoneKey":"{KEY}","tvLanguage":"ru"}}"#));
        let s = service(Some(file.clone()), Duration::from_secs(60));
        s.handle(&req("PUT", "/clip", "secret"), true);
        let page = html(s.handle(&req("GET", "/", ""), false));
        assert!(page.contains("class=\"pair\"") && !page.contains("secret"), "the code's form, not the clipboard");
        assert!(page.contains("lang=\"ru\""), "in the app's language");
        assert_eq!(s.handle(&req("POST", "/", "hi"), false).code, 401);
        assert_eq!(s.handle(&req("POST", "/pair", "654-321"), false).code, 403);
        let paired = s.handle(&req("POST", "/pair", " 123-456 "), false);
        assert_eq!(paired.code, 204);
        let cookie = paired.cookie.unwrap();
        assert!(cookie.starts_with(&format!("wcb={KEY};")) && cookie.contains("HttpOnly; SameSite=Lax"), "{cookie}");
        let jar = format!("theme=dark; wcb={KEY}");
        let page = html(s.handle(&with(req("GET", "/", ""), &jar), false));
        assert!(page.contains("class=\"live\"") && page.contains("secret"));
        assert!(page.contains(">Очистить</button>") && page.contains(">Отправить</button>"), "Clear and Send");
        for text in ["one", "two", "три"] {
            assert_eq!(s.handle(&with(req("POST", "/", text), &jar), false).code, 204, "as often as it likes");
        }
        assert_eq!(s.handle(&req("GET", "/clip", ""), true).body, "три".as_bytes());
        assert_eq!(s.handle(&with(req("POST", "/", "seventeen bytes!!"), &jar), false).code, 413);
        assert_eq!(s.handle(&with(req("POST", "/", ""), &jar), false).code, 400, "nothing to send");
        assert_eq!(s.handle(&with(req("POST", "/", "x"), "wcb=abcdefghijklmnopqrstuw"), false).code, 401);
        // Forget phones: a new code and key, read at once.
        std::fs::write(&file, r#"{"pairCode":"777777","phoneKey":"zyxwvutsrqponmlkjihgfe"}"#).unwrap();
        assert_eq!(s.handle(&with(req("POST", "/", "x"), &jar), false).code, 401, "forgotten");
        assert_eq!(s.handle(&req("POST", "/pair", "123456"), false).code, 403, "the old code");
        assert_eq!(s.handle(&req("POST", "/pair", "777-777"), false).code, 204);
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn ten_wrong_codes_an_hour() {
        let file = settings("fails", &format!(r#"{{"pairCode":"123456","phoneKey":"{KEY}"}}"#));
        let s = service(Some(file.clone()), Duration::from_secs(60));
        for i in 0..FAILS_AN_HOUR {
            assert_eq!(s.handle(&req("POST", "/pair", "000000"), false).code, 403, "wrong code {i}");
        }
        assert_eq!(s.handle(&req("POST", "/pair", "123456"), false).code, 429, "not even the right one");
        let jar = format!("wcb={KEY}");
        assert_eq!(s.handle(&with(req("POST", "/", "hi"), &jar), false).code, 204, "a paired phone still sends");
        // An hour later.
        if let Some(old) = Instant::now().checked_sub(HOUR) {
            s.state.lock().unwrap().fails.fill(old);
            assert_eq!(s.handle(&req("POST", "/pair", "123456"), false).code, 204);
        }
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn pairing_off() {
        let file = settings("open", r#"{"appPairing": false}"#);
        let s = service(Some(file.clone()), Duration::from_secs(60));
        assert!(html(s.handle(&req("GET", "/", ""), false)).contains("class=\"live\""), "anyone");
        assert_eq!(s.handle(&req("POST", "/", "one"), false).code, 204);
        assert_eq!(s.handle(&req("POST", "/", "two"), false).code, 204);
        assert_eq!(s.handle(&req("POST", "/pair", "123456"), false).code, 404);
        std::fs::write(&file, "{}").unwrap();
        assert_eq!(s.handle(&req("POST", "/", "x"), false).code, 401, "on again: read at once");
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn the_qr_code() {
        let file = settings("qr", r#"{"appPairing": false}"#);
        let s = service(Some(file.clone()), Duration::from_millis(300));
        let port = listening(s.clone());
        let get = |path: &str| request(port, "GET", path, b"", Duration::from_secs(1)).unwrap();
        assert_eq!((get("/qr/url").code, get("/qr/url").version), (204, Some(0)), "none yet");
        let r = get("/qr");
        assert_eq!((r.code, r.body.as_slice()), (200, &b"http://10.0.0.2:11011/"[..]), "at once");
        assert_eq!(get("/qr/url").body, b"http://10.0.0.2:11011/");
        assert_eq!(s.handle(&req("POST", "/", "hi"), false).code, 204);
        assert_eq!(get("/qr/url").code, 204, "a phone sent: the QR window closes");
        assert_eq!(get("/qr").code, 200, "a new one");
        assert_eq!((get("/qr/url").code, get("/qr/url").version), (200, Some(2)), "the second code");
        assert_eq!(
            (get("/qr?here").code, get("/qr/url").version),
            (200, Some(3)),
            "the corner's: no launch, a code all the same"
        );
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(get("/qr/url").code, 204, "its time is over");
        let _ = std::fs::remove_file(file);
    }

    /// The corner's keeper: an app process is one named as the app that is not the service.
    #[test]
    fn an_app_process() {
        let t = std::env::temp_dir().join(format!("webocu-proc-{}", std::process::id()));
        let proc = |pid: &str, comm: &str, args: &[&str]| {
            std::fs::create_dir_all(t.join(pid)).unwrap();
            std::fs::write(t.join(pid).join("comm"), format!("{comm}\n")).unwrap();
            std::fs::write(t.join(pid).join("cmdline"), args.join("\0") + "\0").unwrap();
        };
        let comm = "webocu-clipboar";
        proc("1", "init", &["/sbin/init"]);
        proc("20", comm, &["/apps/webocu.clipboard/webocu-clipboard", "--serve", "--app", "webocu.clipboard"]);
        assert!(!app_running(&t, comm), "the service is not the app");
        proc("30", comm, &["/apps/webocu.clipboard/webocu-clipboard", "--keyboard", "a", "b", "c", "d"]);
        assert!(!app_running(&t, comm), "nor the keyboard's copies");
        proc("40", comm, &["/apps/webocu.clipboard/webocu-clipboard", r#"{"corner":true}"#]);
        assert!(app_running(&t, comm), "the app, with its launch params");
        assert!(!app_running(&t.join("none"), comm), "no /proc: none");
        std::fs::remove_dir_all(&t).unwrap();
        let corner = launch_cmd("a.b", serde_json::json!({ "corner": true, "intro": false }));
        assert_eq!(corner[4], r#"{"id":"a.b","params":{"corner":true,"intro":false}}"#);
    }

    #[test]
    fn the_keyboard_types_a_phones_text() {
        static IME: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let file = settings("typed", r#"{"appPairing": false}"#);
        let s = Arc::new(Service::new(Config {
            port: 11011,
            limit: 16,
            link_life: Duration::from_secs(60),
            launch: vec![],
            host: Some("10.0.0.2".into()),
            settings: Some(file.clone()),
            ime: |t| IME.lock().unwrap().push(t),
        }));
        let wait = |n: u64| {
            let svc = s.clone();
            let t = std::thread::spawn(move || svc.handle(&req("GET", "/typed", ""), true));
            while s.state.lock().unwrap().waiter < n {
                std::thread::sleep(Duration::from_millis(2));
            }
            t
        };
        let (older, newer) = (wait(1), wait(2));
        assert_eq!(s.handle(&req("POST", "/", "hi"), false).code, 204);
        let (a, b) = (older.join().unwrap(), newer.join().unwrap());
        assert_eq!((a.code, b.code, b.body.as_slice()), (204, 200, &b"hi"[..]), "the newest wait types it, once");
        assert!(IME.lock().unwrap().is_empty(), "a keyboard waited: not through the input method");
        // No keyboard waits (one the app does not change): the input method types it.
        assert_eq!(s.state.lock().unwrap().waiting, 0);
        assert_eq!(s.handle(&req("POST", "/", "solo"), false).code, 204);
        assert_eq!(*IME.lock().unwrap(), ["solo"]);
        // Typing off: the clipboard alone.
        std::fs::write(&file, r#"{"appPairing": false, "appPhoneType": false}"#).unwrap();
        let typed = s.state.lock().unwrap().typed.0;
        assert_eq!(s.handle(&req("POST", "/", "quiet"), false).code, 204);
        assert_eq!(s.state.lock().unwrap().typed.0, typed);
        assert_eq!(IME.lock().unwrap().len(), 1, "nor through the input method");
        assert_eq!(s.handle(&req("GET", "/clip", ""), true).body, b"quiet");
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn the_systems_address_or_none() {
        // Without a host given, the link has the system's address; with none, the QR window says so.
        let s = Arc::new(Service::new(Config {
            port: 11011,
            limit: 16,
            link_life: Duration::from_secs(60),
            launch: vec![],
            host: None,
            settings: None,
            ime: |_| {},
        }));
        let r = s.handle(&req("GET", "/qr", ""), true);
        match tv_ip() {
            Some(ip) => assert_eq!(r.body, format!("http://{ip}:11011/").as_bytes()),
            None => {
                assert_eq!(r.code, 503);
                assert_eq!(s.handle(&req("GET", "/qr/url", ""), true).code, 503);
            }
        }
    }

    #[test]
    fn pages_are_escaped() {
        let page = render("en", "live", 4096, "<script>alert('x')</script> & \"q\"", true);
        assert!(page.contains("&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt; &amp; &quot;q&quot;"));
        assert!(!page.contains("<script>alert"));
        assert!(!page.contains("{{"), "every name filled in");
        assert!(page.contains("data-limit=\"4096\""));
        let empty = render("uk", "live", 4096, "", true);
        assert!(empty.contains("Буфер ТБ порожній") && empty.contains("class=\"live\""));
        assert!(empty.contains("набереться в полі"), "typed at once");
        assert!(render("en", "live", 4096, "", false).contains("keyboard types it."), "typing off");
        assert!(!render("de", "pair", 4096, "", true).contains("{{"));
    }

    #[test]
    fn keys_and_cookies() {
        assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
        assert_eq!(base64url(b"Man"), "TWFu");
        assert_eq!(new_token().unwrap().len(), 22);
        assert_eq!(cookie("a=1; wcb=xyz; b=2", "wcb"), "xyz");
        assert_eq!(cookie("wcbx=1; a=wcb", "wcb"), "");
        assert!(same("123456", "123456") && !same("123456", "123457") && !same("12345", "123456"));
    }

    #[test]
    fn the_default_route() {
        let route = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n\
                     wlan0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0\n\
                     eth0\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0\n\
                     eth0\t0001A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n";
        assert_eq!(default_iface(route).as_deref(), Some("eth0"), "the lowest metric");
        assert_eq!(default_iface("Iface\tDestination\n"), None);
        assert!(ipv4_addrs().iter().any(|(_, a)| a.is_loopback()), "lo is always there");
    }
}
