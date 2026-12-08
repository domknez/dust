//! The remote's HTTP: one request per connection, read within limits, answered,
//! closed. Only a phone holding the key gets anything but the "scan the QR code"
//! page: the key comes once in the URL and is then kept in a cookie
//! (`SameSite=Strict`, so another site's page can't send it along).

use super::{Cover, Shared, api};
use crate::output::airplay::head;
use std::io::{BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long a phone may take to send its whole request, and to take the reply.
const TIMEOUT: Duration = Duration::from_secs(5);
/// The biggest command taken.
const MAX_BODY: usize = 4096;
/// How long a phone stays let in without coming back: 400 days, the most
/// browsers keep a cookie.
const COOKIE_AGE: u64 = 400 * 24 * 60 * 60;
/// The longest a cover may take, and the biggest taken.
const COVER_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_COVER: u64 = 4 * 1024 * 1024;

const PAGE: &str = include_str!("page.html");
const LOCKED: &str = "<!doctype html><meta name=viewport content=\"width=device-width\"><title>dust</title>\
    <body style=\"font:17px -apple-system,system-ui,sans-serif;background:#1e1f22;color:#d8d8dc;padding:2em\">\
    <h2>dust</h2><p>Scan the QR code in dust's Settings → Devices → Phone remote to use this phone as a remote.</p>";

pub struct Request {
    pub method: String,
    /// Without the query.
    pub path: String,
    query: String,
    cookie: Option<String>,
    /// The page's mark on its commands, which another site's page can't set
    /// without asking first (and isn't answered).
    from_page: bool,
    pub body: Vec<u8>,
}

impl Request {
    /// The request on `reader`; Err for one that's cut off, too big or garbled.
    pub fn read(reader: &mut impl std::io::BufRead) -> Result<Request, String> {
        let head = head::read(reader)?;
        let mut first = head.first.split_whitespace();
        let (Some(method), Some(target)) = (first.next(), first.next()) else { return Err(format!("not a request: {}", head.first)) };
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let cookie = head.header("Cookie").and_then(|c| c.split(';').find_map(|c| c.trim().strip_prefix("dust_key="))).map(str::to_string);
        if head.header("Transfer-Encoding").is_some() {
            return Err("a body in chunks".into());
        }
        let length: usize = head.header("Content-Length").map_or(Ok(0), str::parse).map_err(|_| "bad Content-Length")?;
        if length > MAX_BODY {
            return Err(format!("a body of {length} bytes"));
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).map_err(|e| e.to_string())?;
        Ok(Request {
            method: method.to_string(),
            path: path.to_string(),
            query: query.to_string(),
            cookie,
            from_page: head.header("X-Dust").is_some(),
            body,
        })
    }

    /// The query's `name` value.
    fn param(&self, name: &str) -> Option<&str> {
        self.query.split('&').find_map(|p| p.strip_prefix(name)?.strip_prefix('='))
    }
}

pub struct Reply {
    pub status: &'static str,
    pub kind: &'static str,
    pub headers: Vec<String>,
    pub body: Arc<Vec<u8>>,
}

impl Reply {
    fn new(status: &'static str, kind: &'static str, body: impl Into<Vec<u8>>) -> Reply {
        Reply { status, kind, headers: Vec::new(), body: Arc::new(body.into()) }
    }

    fn empty(status: &'static str) -> Reply {
        Reply::new(status, "text/plain", Vec::new())
    }

    /// Send it; just the head for a HEAD request.
    fn write(&self, out: &mut impl Write, head_only: bool) -> std::io::Result<()> {
        let mut head = format!(
            "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
             X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n",
            self.status,
            self.kind,
            self.body.len()
        );
        for header in &self.headers {
            head.push_str(header);
            head.push_str("\r\n");
        }
        head.push_str("\r\n");
        out.write_all(head.as_bytes())?;
        if !head_only {
            out.write_all(&self.body)?;
        }
        out.flush()
    }
}

/// The connection, read only until a deadline: a phone that sends its request
/// a byte at a time doesn't hold a thread for longer.
struct Until<'a> {
    stream: &'a TcpStream,
    deadline: Instant,
}

impl Read for Until<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left))?;
        self.stream.read(buf)
    }
}

/// Answer one connection.
pub(super) fn handle(stream: TcpStream, shared: &Shared) {
    // On macOS a connection takes after the listener, which doesn't wait: this
    // one must, for its timeouts to hold.
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_write_timeout(Some(TIMEOUT));
    let mut reader = BufReader::new(Until { stream: &stream, deadline: Instant::now() + TIMEOUT });
    let (reply, head_only) = match Request::read(&mut reader) {
        Ok(request) => (answer(&request, shared), request.method == "HEAD"),
        Err(e) => {
            log_debug!("remote: {e}");
            (Reply::empty("400 Bad Request"), false)
        }
    };
    let _ = reply.write(&mut &stream, head_only);
    let _ = stream.shutdown(Shutdown::Write);
}

/// Whether `given` is `key`, taking as long whatever `given` is (of its length).
fn same_key(given: &str, key: &str) -> bool {
    !key.is_empty() && given.len() == key.len() && given.bytes().zip(key.bytes()).fold(0, |diff, (a, b)| diff | (a ^ b)) == 0
}

fn answer(request: &Request, shared: &Shared) -> Reply {
    let key = shared.key();
    // HEAD is answered as GET is, without the body.
    let method = match request.method.as_str() {
        "HEAD" => "GET",
        method => method,
    };
    let path = request.path.as_str();
    // Opened from the QR code: keep the key in a cookie and drop it from the address.
    if method == "GET"
        && path == "/"
        && let Some(given) = request.param("k")
    {
        if !same_key(given, &key) {
            return Reply::new("403 Forbidden", "text/html; charset=utf-8", LOCKED);
        }
        let mut reply = Reply::empty("303 See Other");
        reply.headers.push("Location: /".into());
        reply.headers.push(format!("Set-Cookie: dust_key={key}; Max-Age={COOKIE_AGE}; Path=/; HttpOnly; SameSite=Strict"));
        return reply;
    }
    if !request.cookie.as_deref().is_some_and(|c| same_key(c, &key)) {
        return match path {
            "/" => Reply::new("403 Forbidden", "text/html; charset=utf-8", LOCKED),
            _ => Reply::empty("403 Forbidden"),
        };
    }
    match (method, path) {
        ("GET", "/") => Reply::new("200 OK", "text/html; charset=utf-8", PAGE),
        ("GET", "/api/state") => {
            let state = api::state(&shared.player.status(), &shared.view());
            Reply::new("200 OK", "application/json", state.to_string())
        }
        ("POST", "/api/cmd") if request.from_page => match api::command(&request.body) {
            Some(api::Command::Player(cmd)) => {
                shared.player.send(cmd);
                Reply::empty("204 No Content")
            }
            Some(api::Command::App(request)) => {
                shared.request(request);
                Reply::empty("204 No Content")
            }
            None => Reply::empty("400 Bad Request"),
        },
        ("GET", "/api/cover") => cover(shared, request.param("t").unwrap_or_default()),
        _ => Reply::empty("404 Not Found"),
    }
}

/// The cover of track `track` (the one playing), fetched once per cover (a music
/// server's needs its login, which stays with dust). Not yet known for a track
/// just started: the page asks again.
fn cover(shared: &Shared, track: &str) -> Reply {
    let view = shared.view();
    if view.track.as_ref().is_none_or(|t| t.as_str() != track) {
        return Reply::empty("503 Service Unavailable");
    }
    let Some(url) = view.cover else { return Reply::empty("404 Not Found") };
    let kept = |cover: &Cover| Reply { status: "200 OK", kind: cover.kind, headers: Vec::new(), body: cover.bytes.clone() };
    if let Some(cover) = shared.cover.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref().filter(|c| c.url == url) {
        return kept(cover);
    }
    // Fetched without holding the others up; two phones may both fetch it.
    let agent = crate::http::agent(crate::http::USER_AGENT, Some(COVER_TIMEOUT));
    let fetched = agent.get(&url).call().and_then(|r| {
        let kind = image_kind(r.headers().get("Content-Type").and_then(|v| v.to_str().ok()).unwrap_or_default());
        Ok((kind, r.into_body().with_config().limit(MAX_COVER).read_to_vec()?))
    });
    match fetched {
        Ok((kind, bytes)) => {
            let cover = Cover { url, bytes: Arc::new(bytes), kind };
            let reply = kept(&cover);
            *shared.cover.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(cover);
            reply
        }
        Err(e) => {
            log_debug!("remote: cover: {e}");
            Reply::empty("502 Bad Gateway")
        }
    }
}

/// The image type to answer with: the server's, if it's one a browser shows.
fn image_kind(kind: &str) -> &'static str {
    ["image/png", "image/webp", "image/gif"].into_iter().find(|k| kind.starts_with(k)).unwrap_or("image/jpeg")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Request, String> {
        Request::read(&mut std::io::Cursor::new(text.as_bytes().to_vec()))
    }

    #[test]
    fn reads_a_request_within_limits() {
        let r = read("POST /api/cmd?x=1 HTTP/1.1\r\nCookie: a=b; dust_key=abc\r\nX-Dust: 1\r\nContent-Length: 4\r\n\r\n{}{}").unwrap();
        assert_eq!((r.method.as_str(), r.path.as_str(), r.cookie.as_deref(), r.from_page), ("POST", "/api/cmd", Some("abc"), true));
        assert_eq!(r.body, b"{}{}");
        assert_eq!(read("GET /?k=f00 HTTP/1.1\r\n\r\n").unwrap().param("k"), Some("f00"));
        assert!(read(&format!("POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n", MAX_BODY + 1)).is_err(), "too big");
        assert!(read("POST / HTTP/1.1\r\nContent-Length: 9\r\n\r\n{}").is_err(), "cut off");
        assert!(read("nonsense\r\n\r\n").is_err());
        assert!(read("POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n").is_err(), "no chunks");
    }

    #[test]
    fn a_key_matches_only_itself() {
        assert!(same_key("abc", "abc"));
        assert!(!same_key("abd", "abc") && !same_key("ab", "abc") && !same_key("", ""));
    }
}
