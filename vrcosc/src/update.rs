//! Looks for a newer release on GitHub, on start and then once a day.

use serde::Deserialize;
use std::fmt;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// Newest release that isn't a draft or a pre-release.
const LATEST: &str = "https://api.github.com/repos/zHappySnake/vrcosctextthingymabob/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/zHappySnake/vrcosctextthingymabob/releases/latest";

const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const RETRY_AFTER_ERROR: Duration = Duration::from_secs(60 * 60);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Version([u32; 3]);

impl Version {
    /// Accepts "1.2.3" and "v1.2.3".
    fn parse(s: &str) -> Option<Self> {
        let mut parts = s.strip_prefix('v').unwrap_or(s).split('.').map(|p| p.parse().ok());
        let version = Self([parts.next()??, parts.next()??, parts.next()??]);
        parts.next().is_none().then_some(version)
    }

    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).expect("version in Cargo.toml")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// Not checked yet.
    Unknown,
    Checking,
    UpToDate,
    Available(Release),
    Failed(String),
}

struct State {
    /// Check without being asked.
    automatic: bool,
    /// The user asked for a check.
    ask: bool,
    status: Status,
}

static STATE: Mutex<State> = Mutex::new(State { automatic: false, ask: false, status: Status::Unknown });
static WAKE: Condvar = Condvar::new();

pub fn status() -> Status {
    STATE.lock().unwrap().status.clone()
}

/// Turn the automatic check on or off.
pub fn set_automatic(on: bool) {
    STATE.lock().unwrap().automatic = on;
    WAKE.notify_one();
}

pub fn check_now() {
    STATE.lock().unwrap().ask = true;
    WAKE.notify_one();
}

pub fn spawn() {
    std::thread::Builder::new().name("update".into()).spawn(run).expect("spawn update thread");
}

fn run() {
    let mut next = Instant::now();
    loop {
        {
            let mut s = STATE.lock().unwrap();
            while !(s.ask || s.automatic && Instant::now() >= next) {
                s = WAKE.wait_timeout(s, Duration::from_secs(60)).unwrap().0;
            }
            s.ask = false;
            // An update that was already found stays on offer meanwhile.
            if !matches!(s.status, Status::Available(_)) {
                s.status = Status::Checking;
            }
        }
        let result = fetch_latest();
        next = Instant::now() + if result.is_ok() { CHECK_EVERY } else { RETRY_AFTER_ERROR };
        let mut s = STATE.lock().unwrap();
        match result {
            Ok(release) if release.version > Version::current() => s.status = Status::Available(release),
            Ok(_) => s.status = Status::UpToDate,
            Err(_) if matches!(s.status, Status::Available(_)) => {}
            Err(e) => s.status = Status::Failed(e),
        }
    }
}

fn fetch_latest() -> Result<Release, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .user_agent("vrcosc")
        .build()
        .into();
    let json = agent
        .get(LATEST)
        .header("Accept", "application/vnd.github+json")
        .call()
        .and_then(|mut r| r.body_mut().read_to_string())
        .map_err(|e| format!("Can't reach GitHub: {e}"))?;
    parse_release(&json)
}

fn parse_release(json: &str) -> Result<Release, String> {
    #[derive(Deserialize)]
    struct Reply {
        tag_name: String,
    }
    let reply: Reply = serde_json::from_str(json).map_err(|e| format!("GitHub gave an unexpected answer: {e}"))?;
    let version =
        Version::parse(&reply.tag_name).ok_or_else(|| format!("GitHub has an odd version: {}", reply.tag_name))?;
    Ok(Release { version })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        let v = |s| Version::parse(s).unwrap();
        assert!(v("v0.10.0") > v("0.9.9"));
        assert!(v("1.0.0") > v("0.99.99"));
        assert_eq!(v("v0.2.0"), v("0.2.0"));
        assert_eq!(v("v1.2.3").to_string(), "1.2.3");
        for bad in ["", "v", "1.2", "1.2.3.4", "1.2.3-beta", "nightly"] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
        Version::current();
    }

    #[test]
    fn reads_the_latest_release() {
        let release = parse_release(r#"{"tag_name":"v1.2.3","draft":false,"assets":[]}"#).unwrap();
        assert_eq!(release.version, Version([1, 2, 3]));
        assert!(parse_release(r#"{"message":"Not Found"}"#).is_err());
        assert!(parse_release(r#"{"tag_name":"nightly"}"#).is_err());
    }

    /// Needs internet: `cargo test live_check -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_check() {
        println!("{:?}", fetch_latest().unwrap());
    }
}
