//! The phone remote: a page dust serves on the local network, so a phone's
//! browser can see what's playing and control it (play, skip, volume, the queue,
//! the speaker, Flow, like and don't play).
//!
//! - [`http`]: the server's requests and replies, and who's let in
//! - [`api`]: the state the page shows, and the commands it sends
//!
//! A phone gets in by opening the URL in the QR code in Settings, which carries
//! the remote's key: it's then kept in a cookie, so the address bar and later
//! visits don't show it. A new key locks out every phone let in before.
//!
//! The server runs on threads of its own. What it needs from the player it reads
//! and sends through a [`PlayerHandle`]; what only the app knows (likes, the
//! speakers, Flow's moods) the app puts in its [`View`] as it changes, and what
//! only the app can do (like, ban, pick a speaker) comes back as [`Request`]s.

pub mod api;
mod http;

use crate::model::TrackId;
use crate::player::PlayerHandle;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Connections served at once; more are turned away (as a flood of them would
/// be, from anyone on the network).
const MAX_CONNECTIONS: usize = 16;
/// How often the listening thread looks whether it should stop.
const POLL: Duration = Duration::from_millis(150);
/// How long this computer's address is taken as known (it changes with networks).
const ADDRESS_KEPT: Duration = Duration::from_secs(5);

/// What the page shows that only the app knows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    /// The track playing as the app last saw it: what the like and the cover are
    /// of (the player may have moved on since).
    pub track: Option<TrackId>,
    /// The track playing is liked; it can be (not an episode).
    pub liked: bool,
    pub can_like: bool,
    /// Tracks and artists can be banned (the source keeps bans).
    pub can_ban: bool,
    /// The URL of the playing track's cover, fetched by dust for the page.
    pub cover: Option<String>,
    /// "This computer" and the speakers found.
    pub speakers: Vec<String>,
    /// What endless play is called ("Flow", "Radio") and its moods or genres:
    /// title and tuning.
    pub endless: String,
    pub moods: Vec<(String, String)>,
}

/// What the page asks of the app (the player's own commands go straight to it).
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Like this track (the one playing when the phone asked), or unlike it.
    Like(TrackId, bool),
    /// Don't play this track, or (`artist`) its main artist.
    Ban { track: TrackId, artist: bool },
    /// Play on the output of this name.
    Output(String),
    /// Endless play, tuned to this mood or genre (None for plain).
    Flow(Option<String>),
}

/// What the server threads share.
struct Shared {
    player: PlayerHandle,
    key: Mutex<String>,
    view: Mutex<View>,
    requests: Sender<Request>,
    /// Wakes the app to take a request.
    repaint: Box<dyn Fn() + Send + Sync>,
    /// The cover shown last.
    cover: Mutex<Option<Cover>>,
    /// Connections being served.
    connections: AtomicUsize,
}

/// A cover fetched for the page: where from, and the image and its type.
struct Cover {
    url: String,
    bytes: Arc<Vec<u8>>,
    kind: &'static str,
}

impl Shared {
    fn key(&self) -> String {
        self.key.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn view(&self) -> View {
        self.view.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn request(&self, request: Request) {
        let _ = self.requests.send(request);
        (self.repaint)();
    }
}

/// The remote, serving while it's kept; dropping it stops it.
pub struct Remote {
    port: u16,
    shared: Arc<Shared>,
    requests: Receiver<Request>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// This computer's address, and when it was looked up.
    address: Mutex<Option<(Instant, Option<IpAddr>)>>,
}

impl Remote {
    /// Serve on `port`, or on another free one when it's taken ([`Remote::port`]
    /// says which).
    pub fn start(port: u16, key: String, player: PlayerHandle, repaint: impl Fn() + Send + Sync + 'static) -> io::Result<Remote> {
        let listener = match TcpListener::bind(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port))) {
            Err(e) if e.kind() == io::ErrorKind::AddrInUse => TcpListener::bind(SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)))?,
            other => other?,
        };
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let (tx, requests) = channel();
        let shared = Arc::new(Shared {
            player,
            key: Mutex::new(key),
            view: Mutex::default(),
            requests: tx,
            repaint: Box::new(repaint),
            cover: Mutex::default(),
            connections: AtomicUsize::new(0),
        });
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (shared, stop) = (shared.clone(), stop.clone());
            std::thread::Builder::new().name("remote".into()).spawn(move || serve(&listener, &shared, &stop))?
        };
        log_info!("phone remote on port {port}");
        Ok(Remote { port, shared, requests, stop, thread: Some(thread), address: Mutex::default() })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// A new key: phones let in with the old one are out.
    pub fn set_key(&self, key: String) {
        *self.shared.key.lock().unwrap_or_else(PoisonError::into_inner) = key;
    }

    /// What the app knows changed.
    pub fn set_view(&self, view: View) {
        *self.shared.view.lock().unwrap_or_else(PoisonError::into_inner) = view;
    }

    /// What phones asked of the app since the last look.
    pub fn requests(&self) -> Vec<Request> {
        self.requests.try_iter().collect()
    }

    /// The address a phone opens (with the key), on this computer's address in
    /// the local network; None without one.
    pub fn url(&self) -> Option<String> {
        let mut address = self.address.lock().unwrap_or_else(PoisonError::into_inner);
        let ip = match *address {
            Some((at, ip)) if at.elapsed() < ADDRESS_KEPT => ip,
            _ => {
                let ip = lan_ip();
                *address = Some((Instant::now(), ip));
                ip
            }
        }?;
        Some(format!("http://{ip}:{}/?k={}", self.port, self.shared.key()))
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        log_info!("phone remote off");
    }
}

/// Take connections until told to stop, each on a thread of its own.
fn serve(listener: &TcpListener, shared: &Arc<Shared>, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                if shared.connections.fetch_add(1, Ordering::Relaxed) >= MAX_CONNECTIONS {
                    shared.connections.fetch_sub(1, Ordering::Relaxed);
                    continue; // dropped: closed unanswered
                }
                let conn = shared.clone();
                let spawned = std::thread::Builder::new().name("remote-conn".into()).spawn(move || {
                    http::handle(stream, &conn);
                    conn.connections.fetch_sub(1, Ordering::Relaxed);
                });
                if let Err(e) = spawned {
                    shared.connections.fetch_sub(1, Ordering::Relaxed);
                    log_warn!("remote: no thread for a connection: {e}");
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(POLL),
            Err(e) => {
                log_warn!("remote: accept: {e}");
                std::thread::sleep(POLL);
            }
        }
    }
}

/// This computer's address in the local network: the one its traffic leaves
/// from (no packet is sent to find out), else the first private IPv4 address.
fn lan_ip() -> Option<IpAddr> {
    let routed = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|s| s.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).map(|()| s))
        .and_then(|s| s.local_addr())
        .ok()
        .map(|a| a.ip())
        .filter(|ip| !ip.is_unspecified() && !ip.is_loopback());
    routed.or_else(|| if_addrs::get_if_addrs().ok()?.into_iter().map(|i| i.ip()).find(|ip| matches!(ip, IpAddr::V4(v4) if v4.is_private())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpStream;

    fn get(port: u16, request: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        reply
    }

    #[test]
    fn lets_in_with_the_key_only_and_stops_when_dropped() {
        let (player, _commands) = PlayerHandle::detached();
        let remote = Remote::start(0, "k3y".into(), player, || {}).unwrap();
        let port = remote.port();
        assert!(get(port, "GET / HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 403"));
        assert!(get(port, "GET /?k=nope HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 403"));
        let welcome = get(port, "GET /?k=k3y HTTP/1.1\r\n\r\n");
        assert!(welcome.starts_with("HTTP/1.1 303") && welcome.contains("Set-Cookie: dust_key=k3y;"), "{welcome}");
        let state = get(port, "GET /api/state HTTP/1.1\r\nCookie: theme=x; dust_key=k3y\r\n\r\n");
        assert!(state.starts_with("HTTP/1.1 200") && state.contains("\"state\":\"stopped\""), "{state}");
        remote.set_key("n3w".into());
        assert!(get(port, "GET /api/state HTTP/1.1\r\nCookie: dust_key=k3y\r\n\r\n").starts_with("HTTP/1.1 403"), "the old key is out");
        drop(remote);
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "nothing listens any more");
    }

    #[test]
    fn a_request_sent_slowly_after_connecting_is_still_answered() {
        let (player, _commands) = PlayerHandle::detached();
        let remote = Remote::start(0, "k3y".into(), player, || {}).unwrap();
        let mut stream = TcpStream::connect(("127.0.0.1", remote.port())).unwrap();
        // Accepted before anything was sent.
        std::thread::sleep(POLL * 3);
        for part in ["GET /api/state HTTP/1.1\r\n", "Cookie: dust_key=k3y\r\n", "\r\n"] {
            stream.write_all(part.as_bytes()).unwrap();
            std::thread::sleep(Duration::from_millis(100));
        }
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
        let head = get(remote.port(), "HEAD / HTTP/1.1\r\nCookie: dust_key=k3y\r\n\r\n");
        assert!(head.starts_with("HTTP/1.1 200") && head.ends_with("\r\n\r\n"), "HEAD: the head alone");
    }

    #[test]
    fn a_taken_port_gives_way_to_another() {
        let taken = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
        let port = taken.local_addr().unwrap().port();
        let (player, _commands) = PlayerHandle::detached();
        let remote = Remote::start(port, "k".into(), player, || {}).unwrap();
        assert_ne!(remote.port(), port);
    }
}
