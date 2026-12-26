//! Local HTTP API on 127.0.0.1 that the browser extension pushes "now playing" data to.
//!
//! - `POST   /v1/spotify`  JSON body (see [`SongUpdate`]) → 204
//! - `DELETE /v1/spotify`  forget the current song (tab closed) → 204
//! - `GET    /v1/spotify`  current song as JSON, for debugging
//! - `GET    /v1/status`   `{"app":"vrcosc","version":"..."}` so the extension can check the connection
//!
//! Web pages can't drive it: requests with a non-extension `Origin`, or a `Host` other
//! than localhost, are refused (blocks drive-by POSTs and DNS rebinding).

use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const PORT: u16 = 9123;
const MAX_BODY: usize = 16 * 1024;
/// Forget the song if the extension goes quiet this long. Chrome may throttle a paused,
/// hidden Spotify tab to about one update a minute, so this is generous.
const STALE_AFTER: Duration = Duration::from_secs(90);

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(default)]
pub struct SongUpdate {
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    pub position_ms: Option<u64>,
    pub playing: bool,
    pub url: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Song {
    pub update: SongUpdate,
    pub received_at: Instant,
}

impl Song {
    pub fn artist(&self) -> String {
        self.update.artists.join(", ")
    }

    /// Position now, moving forward from the last update while playing.
    pub fn position_ms(&self) -> Option<u64> {
        let pos = self.update.position_ms?;
        let pos = if self.update.playing { pos + self.received_at.elapsed().as_millis() as u64 } else { pos };
        Some(match self.update.duration_ms {
            Some(d) => pos.min(d),
            None => pos,
        })
    }
}

#[derive(Default)]
struct State {
    song: Option<Song>,
    listening: Option<Result<(), String>>,
}

static STATE: Mutex<State> = Mutex::new(State { song: None, listening: None });

/// The current song in Spotify, or `None` if nothing is playing or the extension went quiet.
pub fn song() -> Option<Song> {
    let s = STATE.lock().unwrap();
    s.song.clone().filter(|s| s.received_at.elapsed() < STALE_AFTER && !s.update.title.is_empty())
}

/// `None` while starting, `Some(Err)` if the port couldn't be opened.
pub fn listening() -> Option<Result<(), String>> {
    STATE.lock().unwrap().listening.clone()
}

pub fn spawn() {
    std::thread::Builder::new()
        .name("api".into())
        .spawn(|| {
            // After an update, the old version may still have the port for a moment.
            let listener = loop {
                match TcpListener::bind(("127.0.0.1", PORT)) {
                    Ok(l) => break l,
                    Err(e) => STATE.lock().unwrap().listening = Some(Err(format!("port {PORT}: {e}"))),
                }
                std::thread::sleep(Duration::from_secs(2));
            };
            STATE.lock().unwrap().listening = Some(Ok(()));
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || {
                    let _ = handle(stream);
                });
            }
        })
        .expect("spawn api thread");
}

struct Request {
    method: String,
    path: String,
    host: Option<String>,
    origin: Option<String>,
    content_type: Option<String>,
    body: Vec<u8>,
}

fn handle(stream: TcpStream) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    let mut writer = stream.try_clone()?;
    let (status, body) = match read_request(stream) {
        Ok(req) => route(&req),
        Err(msg) => (400, msg),
    };
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        _ => "Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    writer.write_all(head.as_bytes())?;
    writer.write_all(body.as_bytes())?;
    writer.flush()
}

fn read_request(stream: TcpStream) -> Result<Request, String> {
    let mut r = BufReader::new(stream.take(MAX_BODY as u64 + 8 * 1024));
    let mut line = String::new();
    r.read_line(&mut line).map_err(|e| e.to_string())?;
    let mut parts = line.split_whitespace();
    let method = parts.next().ok_or("empty request")?.to_string();
    let path = parts.next().ok_or("no path")?.to_string();

    let (mut host, mut origin, mut content_type, mut len) = (None, None, None, 0usize);
    loop {
        line.clear();
        if r.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            return Err("headers cut off".into());
        }
        let l = line.trim_end();
        if l.is_empty() {
            break;
        }
        let Some((k, v)) = l.split_once(':') else { continue };
        let v = v.trim().to_string();
        match k.trim().to_ascii_lowercase().as_str() {
            "host" => host = Some(v),
            "origin" => origin = Some(v),
            "content-type" => content_type = Some(v),
            "content-length" => len = v.parse().map_err(|_| "bad content-length")?,
            _ => {}
        }
    }
    if len > MAX_BODY {
        return Err("body too large".into());
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body).map_err(|e| e.to_string())?;
    Ok(Request { method, path, host, origin, content_type, body })
}

fn route(req: &Request) -> (u16, String) {
    let host_ok = req.host.as_deref().is_some_and(|h| {
        let name = h.rsplit_once(':').map_or(h, |(n, _)| n);
        matches!(name, "127.0.0.1" | "localhost" | "[::1]")
    });
    let origin_ok = req
        .origin
        .as_deref()
        .is_none_or(|o| o.starts_with("chrome-extension://") || o.starts_with("moz-extension://"));
    if !host_ok || !origin_ok {
        return (403, r#"{"error":"forbidden"}"#.into());
    }

    let path = req.path.split('?').next().unwrap_or("");
    match (req.method.as_str(), path) {
        ("GET", "/v1/status") => (200, format!(r#"{{"app":"vrcosc","version":"{}"}}"#, env!("CARGO_PKG_VERSION"))),
        ("GET", "/v1/spotify") => {
            let body = song().map(|s| {
                let mut u = s.update.clone();
                u.position_ms = s.position_ms();
                u
            });
            (200, serde_json::to_string(&body).unwrap_or_default())
        }
        ("POST", "/v1/spotify") => {
            // Requiring JSON forces a CORS preflight for any web page, which we never approve.
            if !req.content_type.as_deref().is_some_and(|c| c.starts_with("application/json")) {
                return (415, r#"{"error":"expected application/json"}"#.into());
            }
            match serde_json::from_slice::<SongUpdate>(&req.body) {
                Ok(update) => {
                    STATE.lock().unwrap().song = Some(Song { update, received_at: Instant::now() });
                    (204, String::new())
                }
                Err(e) => (400, serde_json::json!({ "error": e.to_string() }).to_string()),
            }
        }
        ("DELETE", "/v1/spotify") => {
            STATE.lock().unwrap().song = None;
            (204, String::new())
        }
        (_, "/v1/status" | "/v1/spotify") => (405, r#"{"error":"method not allowed"}"#.into()),
        _ => (404, r#"{"error":"not found"}"#.into()),
    }
}

/// Tests share the one `STATE`; hold this while depending on which song is set.
#[cfg(test)]
pub static TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
pub fn set_test_song(update: Option<SongUpdate>) {
    STATE.lock().unwrap().song = update.map(|update| Song { update, received_at: Instant::now() });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Send raw bytes through a real socket and return (status, body).
    fn send(raw: &str) -> (u16, String) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        client.write_all(raw.as_bytes()).unwrap();
        handle(server).unwrap();
        let mut res = String::new();
        client.read_to_string(&mut res).unwrap();
        let (head, body) = res.split_once("\r\n\r\n").unwrap();
        (head.split(' ').nth(1).unwrap().parse().unwrap(), body.to_string())
    }

    fn request(method: &str, path: &str, headers: &str, body: &str) -> (u16, String) {
        send(&format!("{method} {path} HTTP/1.1\r\n{headers}Content-Length: {}\r\n\r\n{body}", body.len()))
    }

    const LOCAL: &str = "Host: 127.0.0.1:9123\r\n";
    const JSON: &str = "Host: localhost:9123\r\nOrigin: chrome-extension://abc\r\nContent-Type: application/json\r\n";

    #[test]
    fn song_round_trip() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let body = r#"{"title":"T","artists":["A","B"],"duration_ms":5000,"position_ms":1000}"#;
        assert_eq!(request("POST", "/v1/spotify", JSON, body).0, 204);
        assert_eq!(song().unwrap().artist(), "A, B");
        let (status, got) = request("GET", "/v1/spotify", LOCAL, "");
        assert_eq!(status, 200);
        let got: SongUpdate = serde_json::from_str(&got).unwrap();
        assert_eq!((got.title.as_str(), got.position_ms), ("T", Some(1000)));

        assert_eq!(request("DELETE", "/v1/spotify", LOCAL, "").0, 204);
        assert!(song().is_none());
        assert_eq!(request("GET", "/v1/spotify", LOCAL, "").1, "null");
    }

    #[test]
    fn refuses_web_pages() {
        let status = |headers: &str| request("GET", "/v1/status", headers, "").0;
        assert_eq!(status(LOCAL), 200);
        assert_eq!(status("Host: 127.0.0.1:9123\r\nOrigin: moz-extension://abc\r\n"), 200);
        assert_eq!(status("Host: 127.0.0.1:9123\r\nOrigin: https://example.com\r\n"), 403);
        assert_eq!(status("Host: example.com:9123\r\n"), 403);
        assert_eq!(status(""), 403);
    }

    #[test]
    fn rejects_bad_requests() {
        assert_eq!(request("POST", "/v1/spotify", LOCAL, "{}").0, 415);
        assert_eq!(request("POST", "/v1/spotify", JSON, "not json").0, 400);
        assert_eq!(request("PUT", "/v1/spotify", LOCAL, "").0, 405);
        assert_eq!(request("GET", "/nope", LOCAL, "").0, 404);
        assert_eq!(send(&format!("POST /v1/spotify HTTP/1.1\r\n{JSON}Content-Length: {}\r\n\r\n", MAX_BODY + 1)).0, 400);
    }

    #[test]
    fn position_advances_only_while_playing() {
        let at = |playing, position_ms| Song {
            update: SongUpdate { playing, position_ms, duration_ms: Some(10_000), ..Default::default() },
            received_at: Instant::now() - Duration::from_secs(2),
        };
        assert_eq!(at(false, Some(1000)).position_ms(), Some(1000));
        assert!(at(true, Some(1000)).position_ms().unwrap() >= 3000);
        assert_eq!(at(true, Some(9_500)).position_ms(), Some(10_000));
        assert_eq!(at(true, None).position_ms(), None);
    }
}
