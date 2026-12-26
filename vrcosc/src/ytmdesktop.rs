//! Current song from YTMDesktop's companion server
//! (<https://ytmdesktop.github.io/developer/companion-server/getting-started.html>).
//!
//! The user allows the app once in YTMDesktop, which gives us a token. With that, a thread of its
//! own keeps a realtime connection open and reconnects by itself. The server allows only one state
//! request every 5 seconds, so that's used just for the song at connect.

use crate::api::{Song, SongUpdate};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket};

/// The server listens on IPv4 only.
const SERVER: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 9863);
const APP_ID: &str = "vrcosc";
const NAMESPACE: &str = "/api/v1/realtime";

const TIMEOUT: Duration = Duration::from_secs(5);
/// YTMDesktop waits 30 seconds for the user's answer.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(40);
/// The server pings every 25 seconds and allows 20 for the answer.
const STALE_AFTER: Duration = Duration::from_secs(50);
/// Longer than the state request's rate limit.
const RETRY_PAUSE: Duration = Duration::from_secs(6);
const TICK: Duration = Duration::from_millis(250);

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// Not set up.
    Off,
    /// Set up, but YTMDesktop isn't running or its companion server is off.
    Waiting,
    /// Asking for access. YTMDesktop shows the same code.
    Asking(Option<String>),
    Connected,
    /// The user has to connect again.
    Failed(String),
}

struct State {
    status: Status,
    token: Option<String>,
    /// The user asked to connect.
    ask: bool,
    song: Option<Song>,
}

static STATE: Mutex<State> = Mutex::new(State { status: Status::Off, token: None, ask: false, song: None });

enum Error {
    /// Not reachable, or the connection broke.
    Offline,
    /// The token isn't valid, for example because the user removed it in YTMDesktop.
    Refused,
    Other(String),
}

/// The current song, or `None` if there is none or YTMDesktop isn't connected.
pub fn song() -> Option<Song> {
    STATE.lock().unwrap().song.clone()
}

pub fn status() -> Status {
    STATE.lock().unwrap().status.clone()
}

/// Ask YTMDesktop for access.
pub fn connect() {
    let mut s = STATE.lock().unwrap();
    s.ask = true;
    s.status = Status::Asking(None);
}

/// Forget the access YTMDesktop gave us.
pub fn disconnect() {
    let mut s = STATE.lock().unwrap();
    *s = State { status: Status::Off, token: None, ask: false, song: None };
    if let Some(path) = token_path() {
        let _ = std::fs::remove_file(path);
    }
}

fn token_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("vrcosc").join("ytmdesktop-token"))
}

pub fn spawn() {
    let token = token_path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| t.trim().to_owned());
    if let Some(token) = token.filter(|t| !t.is_empty()) {
        let mut s = STATE.lock().unwrap();
        (s.token, s.status) = (Some(token), Status::Waiting);
    }
    std::thread::Builder::new().name("ytmdesktop".into()).spawn(run).expect("spawn YTMDesktop thread");
}

fn run() {
    let mut last_try: Option<Instant> = None;
    loop {
        std::thread::sleep(TICK);
        let (ask, token) = {
            let mut s = STATE.lock().unwrap();
            (std::mem::take(&mut s.ask), s.token.clone())
        };
        if ask {
            let result = ask_for_access(SERVER, |code| {
                let mut s = STATE.lock().unwrap();
                if matches!(s.status, Status::Asking(_)) {
                    s.status = Status::Asking(Some(code));
                }
            });
            let mut s = STATE.lock().unwrap();
            // Cancelled meanwhile.
            if !matches!(s.status, Status::Asking(_)) || s.ask {
                continue;
            }
            match result {
                Ok(token) => {
                    if let Some(path) = token_path()
                        && let Err(e) = save_token(&path, &token)
                    {
                        eprintln!("can't save the YTMDesktop token: {e}");
                    }
                    (s.token, s.status) = (Some(token), Status::Waiting);
                    last_try = None;
                }
                Err(e) => s.status = Status::Failed(e),
            }
        } else if let Some(token) = token
            && last_try.is_none_or(|t| t.elapsed() >= RETRY_PAUSE)
        {
            let current = || {
                let s = STATE.lock().unwrap();
                !s.ask && s.token.as_ref() == Some(&token)
            };
            let result = session(SERVER, &token, &current, |song| {
                let mut s = STATE.lock().unwrap();
                if !s.ask && s.token.as_ref() == Some(&token) {
                    (s.status, s.song) = (Status::Connected, song);
                }
            });
            last_try = Some(Instant::now());
            let mut s = STATE.lock().unwrap();
            if s.ask || s.token.as_ref() != Some(&token) {
                continue;
            }
            s.song = None;
            s.status = match result {
                Ok(()) | Err(Error::Offline) => Status::Waiting,
                Err(Error::Refused) => Status::Failed("YTMDesktop doesn't accept this app any more. Connect again.".into()),
                Err(Error::Other(e)) => Status::Failed(e),
            };
        }
    }
}

/// The token gives access to the player, so only this user may read it.
fn save_token(path: &Path, token: &str) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(token.as_bytes())
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        // Error answers carry a code we need.
        .http_status_as_error(false)
        // It's on this computer, and the token shouldn't go anywhere else.
        .proxy(None)
        .build()
        .into()
}

/// Read an answer, or the error code in it.
fn answer<T: DeserializeOwned>(
    response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<T, (u16, String)> {
    let mut response = response.map_err(|_| (0, String::new()))?;
    let status = response.status().as_u16();
    let mut body: Value = response.body_mut().read_json().unwrap_or_default();
    if status != 200 {
        return Err((status, body["code"].as_str().unwrap_or_default().into()));
    }
    serde_json::from_value(body.take()).map_err(|_| (status, String::new()))
}

/// Get a token. Blocks until the user answers in YTMDesktop; `on_code` gets the code it shows.
fn ask_for_access(server: SocketAddr, on_code: impl Fn(String)) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Code {
        code: String,
    }
    #[derive(Deserialize)]
    struct Token {
        token: String,
    }
    let request = json!({ "appId": APP_ID, "appName": "vrcosc", "appVersion": env!("CARGO_PKG_VERSION") });
    let url = format!("http://{server}/api/v1/auth/requestcode");
    let Code { code } = answer(agent(TIMEOUT).post(url).send_json(request)).map_err(explain)?;
    on_code(code.clone());
    let url = format!("http://{server}/api/v1/auth/request");
    let request = json!({ "appId": APP_ID, "code": code });
    let Token { token } = answer(agent(ANSWER_TIMEOUT).post(url).send_json(request)).map_err(explain)?;
    Ok(token)
}

/// What to do about a failed request for access.
fn explain((status, code): (u16, String)) -> String {
    match (status, code.as_str()) {
        (0, _) => "Can't reach YTMDesktop. Start it and turn on Companion server in its settings, under Integrations.".into(),
        (_, "AUTHORIZATION_DISABLED") => {
            "Turn on Enable companion authorization in YTMDesktop's settings, under Integrations, then try again.".into()
        }
        (_, "AUTHORIZATION_DENIED") => "Access wasn't allowed in YTMDesktop.".into(),
        (429, _) => "Too many tries. Wait a minute, then try again.".into(),
        (_, "") => format!("YTMDesktop answered with error {status}."),
        (_, code) => format!("YTMDesktop answered with {code}."),
    }
}

/// Pass on every change of the song until the connection fails or `current` says to stop.
///
/// Speaks just enough Socket.IO (<https://socket.io/docs/v4/socket-io-protocol/>) for that.
fn session(server: SocketAddr, token: &str, current: &dyn Fn() -> bool, on_song: impl Fn(Option<Song>)) -> Result<(), Error> {
    let stream = TcpStream::connect_timeout(&server, TIMEOUT).map_err(|_| Error::Offline)?;
    let timeouts = |stream: &TcpStream, read| {
        stream.set_read_timeout(Some(read)).and_then(|()| stream.set_write_timeout(Some(TIMEOUT))).map_err(|_| Error::Offline)
    };
    timeouts(&stream, TIMEOUT)?;
    let url = format!("ws://{server}/socket.io/?EIO=4&transport=websocket");
    let (mut socket, _) = tungstenite::client(url, stream)
        .map_err(|_| Error::Other("YTMDesktop's companion server gave an unexpected answer.".into()))?;
    timeouts(socket.get_ref(), TICK)?;

    let mut heard = Instant::now();
    while current() {
        let Some(packet) = read(&mut socket)? else {
            if heard.elapsed() >= STALE_AFTER {
                return Err(Error::Offline);
            }
            continue;
        };
        heard = Instant::now();
        match Packet::parse(&packet) {
            Packet::Open => send(&mut socket, format!("40{NAMESPACE},{}", json!({ "token": token })))?,
            Packet::Ping => send(&mut socket, "3".into())?,
            // Updates only come when something changes, so ask for the song that's on already.
            Packet::Joined => on_song(fetch_state(server, token)?.song()),
            Packet::State(state) => on_song(state.song()),
            Packet::Refused => return Err(Error::Refused),
            Packet::Closed => return Err(Error::Offline),
            Packet::Other => {}
        }
    }
    let _ = socket.close(None);
    let _ = socket.flush();
    Ok(())
}

/// The next text message, or `None` if there is none yet.
fn read(socket: &mut WebSocket<TcpStream>) -> Result<Option<String>, Error> {
    use std::io::ErrorKind::{TimedOut, WouldBlock};
    match socket.read() {
        Ok(Message::Text(text)) => Ok(Some(text.as_str().to_owned())),
        Ok(_) => Ok(None),
        Err(tungstenite::Error::Io(e)) if matches!(e.kind(), WouldBlock | TimedOut) => Ok(None),
        Err(_) => Err(Error::Offline),
    }
}

fn send(socket: &mut WebSocket<TcpStream>, packet: String) -> Result<(), Error> {
    socket.send(Message::text(packet)).map_err(|_| Error::Offline)
}

fn fetch_state(server: SocketAddr, token: &str) -> Result<PlayerState, Error> {
    let response = agent(TIMEOUT).get(format!("http://{server}/api/v1/state")).header("Authorization", token).call();
    answer(response).map_err(|(status, _)| if status == 401 { Error::Refused } else { Error::Offline })
}

enum Packet {
    Open,
    Ping,
    Joined,
    State(PlayerState),
    Refused,
    Closed,
    Other,
}

impl Packet {
    fn parse(packet: &str) -> Self {
        match packet.as_bytes().first() {
            Some(b'0') => return Self::Open,
            Some(b'1') => return Self::Closed,
            Some(b'2') => return Self::Ping,
            _ => {}
        }
        // "4" is a message; then its type, the namespace and the content.
        let Some((head, content)) = packet.split_once(NAMESPACE) else { return Self::Other };
        let content = content.strip_prefix(',').unwrap_or(content);
        match head {
            "40" => Self::Joined,
            "41" => Self::Closed,
            "44" => Self::Refused,
            "42" => match serde_json::from_str::<(String, Value)>(content) {
                Ok((event, state)) if event == "state-update" => {
                    serde_json::from_value(state).map_or(Self::Other, Self::State)
                }
                _ => Self::Other,
            },
            _ => Self::Other,
        }
    }
}

#[derive(Deserialize)]
struct PlayerState {
    player: Player,
    video: Option<Video>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Player {
    /// 0 paused, 1 playing, 2 buffering, -1 unknown.
    track_state: i32,
    /// In seconds.
    video_progress: Option<f64>,
    #[serde(default)]
    ad_playing: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Video {
    title: String,
    author: Option<String>,
    album: Option<String>,
    duration_seconds: Option<f64>,
    id: Option<String>,
}

impl PlayerState {
    /// No song during ads, like with the Spotify extension.
    fn song(self) -> Option<Song> {
        let video = self.video.filter(|v| !v.title.is_empty() && !self.player.ad_playing)?;
        let ms = |seconds: f64| (seconds * 1000.0) as u64;
        let update = SongUpdate {
            title: video.title,
            artists: video.author.into_iter().filter(|a| !a.is_empty()).collect(),
            album: video.album,
            // Live streams have no length.
            duration_ms: video.duration_seconds.filter(|&d| d > 0.0).map(ms),
            position_ms: self.player.video_progress.map(ms),
            playing: matches!(self.player.track_state, 1 | 2),
            url: video.id.map(|id| format!("https://music.youtube.com/watch?v={id}")),
        };
        Some(Song { update, received_at: Instant::now() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn state(title: &str, track_state: i32, ad: bool) -> Value {
        json!({
            "player": { "trackState": track_state, "videoProgress": 12.5, "volume": 100, "muted": false, "adPlaying": ad, "queue": null },
            "video": { "author": "Artist", "channelId": "c", "title": title, "album": null, "albumId": null,
                       "likeStatus": 1, "thumbnails": [], "durationSeconds": 200, "id": "abc" },
            "playlistId": null
        })
    }

    /// Answer one HTTP request and return what was sent.
    fn answer_http(listener: &TcpListener, status: u16, body: Value) -> String {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = String::new();
        let mut buf = [0; 4096];
        loop {
            let n = stream.read(&mut buf).unwrap();
            request.push_str(std::str::from_utf8(&buf[..n]).unwrap());
            let Some((head, sent)) = request.split_once("\r\n\r\n") else { continue };
            let length = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length: ").map(str::to_owned));
            if sent.len() >= length.map_or(0, |l| l.parse().unwrap()) {
                break;
            }
        }
        let body = body.to_string();
        write!(stream, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
            .unwrap();
        request
    }

    #[test]
    fn reads_the_player_state() {
        let song = |v| serde_json::from_value::<PlayerState>(v).unwrap().song();
        let s = song(state("Title", 1, false)).unwrap().update;
        assert_eq!((s.title.as_str(), s.artists.as_slice(), s.playing), ("Title", &["Artist".to_owned()][..], true));
        assert_eq!((s.position_ms, s.duration_ms), (Some(12_500), Some(200_000)));
        assert!(!song(state("Title", 0, false)).unwrap().update.playing);
        assert!(song(state("Ad", 1, true)).is_none());
        let mut nothing = state("", 0, false);
        nothing["video"] = Value::Null;
        assert!(song(nothing).is_none());
    }

    #[test]
    fn asks_for_access() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = listener.local_addr().unwrap();
        let fake = std::thread::spawn(move || {
            let first = answer_http(&listener, 200, json!({ "code": "0137" }));
            let second = answer_http(&listener, 200, json!({ "token": "secret" }));
            let disabled = json!({ "statusCode": 403, "code": "AUTHORIZATION_DISABLED", "error": "Forbidden" });
            answer_http(&listener, 403, disabled);
            (first, second)
        });
        let shown = RefCell::new(String::new());
        assert_eq!(ask_for_access(server, |code| *shown.borrow_mut() = code).as_deref(), Ok("secret"));
        assert_eq!(shown.into_inner(), "0137");
        assert!(ask_for_access(server, |_| {}).unwrap_err().contains("companion authorization"));
        let (first, second) = fake.join().unwrap();
        let body = |request: &str| serde_json::from_str::<Value>(request.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert!(first.starts_with("POST /api/v1/auth/requestcode "), "{first}");
        assert_eq!(body(&first)["appId"], "vrcosc");
        assert!(second.starts_with("POST /api/v1/auth/request "), "{second}");
        assert_eq!(body(&second), json!({ "appId": "vrcosc", "code": "0137" }));
        // Nobody listens any more.
        assert!(ask_for_access(server, |_| {}).unwrap_err().contains("Can't reach"));
    }

    #[test]
    fn follows_the_song() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = listener.local_addr().unwrap();
        let fake = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            ws.send(Message::text(r#"0{"sid":"x","upgrades":[],"pingInterval":25000,"pingTimeout":20000}"#)).unwrap();
            assert_eq!(ws.read().unwrap().to_text().unwrap(), r#"40/api/v1/realtime,{"token":"secret"}"#);
            ws.send(Message::text(r#"40/api/v1/realtime,{"sid":"y"}"#)).unwrap();
            let request = answer_http(&listener, 200, state("First", 0, false));
            assert!(request.to_lowercase().contains("authorization: secret"), "{request}");
            ws.send(Message::text("2")).unwrap();
            assert_eq!(ws.read().unwrap().to_text().unwrap(), "3");
            ws.send(Message::text(r#"42/api/v1/realtime,["playlist-deleted","x"]"#)).unwrap();
            let update = json!(["state-update", state("Second", 1, false)]);
            ws.send(Message::text(format!("42/api/v1/realtime,{update}"))).unwrap();
            ws.send(Message::text("41/api/v1/realtime,")).unwrap();
            let _ = ws.read();
        });
        let titles = RefCell::new(Vec::new());
        let result = session(server, "secret", &|| true, |song| titles.borrow_mut().push(song.unwrap().update.title));
        assert!(matches!(result, Err(Error::Offline)));
        assert_eq!(titles.into_inner(), ["First", "Second"]);
        fake.join().unwrap();
    }

    /// Needs YTMDesktop with companion authorization turned on:
    /// `cargo test live_ytmdesktop -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_ytmdesktop() {
        let token = ask_for_access(SERVER, |code| println!("allow access in YTMDesktop, code {code}")).unwrap();
        let start = Instant::now();
        let current = || start.elapsed() < Duration::from_secs(8);
        let result = session(SERVER, &token, &current, |song| println!("{:?}", song.map(|s| s.update)));
        assert!(result.is_ok());
        assert!(matches!(session(SERVER, "wrong", &|| true, |_| {}), Err(Error::Refused)));
    }

    #[test]
    fn notices_removed_access() {
        let refused = r#"44/api/v1/realtime,{"message":"Authentication not provided or invalid"}"#;
        assert!(matches!(Packet::parse(refused), Packet::Refused));
        assert!(matches!(Packet::parse(""), Packet::Other));
        assert!(matches!(Packet::parse("42/api/v1/realtime,nonsense"), Packet::Other));
    }
}
