//! Looks for a newer release on GitHub, on start and then once a day, and installs it when asked.

use crate::install::{self, Asset};
use serde::Deserialize;
use std::fmt;
use std::path::PathBuf;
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
    /// The file for this system, if there is one.
    pub asset: Option<Asset>,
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

#[derive(Clone, Debug, PartialEq)]
pub enum Install {
    No,
    /// Download progress in %.
    Running(u8),
    Failed(String),
    /// The app should close now, so the new version can start.
    Done,
}

struct State {
    /// Check without being asked.
    automatic: bool,
    /// The user asked for a check.
    ask: bool,
    status: Status,
    install: Install,
    /// What to start once this version has closed.
    installed: Option<PathBuf>,
}

static STATE: Mutex<State> = Mutex::new(State {
    automatic: false,
    ask: false,
    status: Status::Unknown,
    install: Install::No,
    installed: None,
});
static WAKE: Condvar = Condvar::new();

pub fn status() -> Status {
    STATE.lock().unwrap().status.clone()
}

pub fn install_status() -> Install {
    STATE.lock().unwrap().install.clone()
}

/// Download the available update and put it in place of this version.
pub fn install() {
    let mut s = STATE.lock().unwrap();
    let Status::Available(Release { asset: Some(asset), .. }) = s.status.clone() else { return };
    if matches!(s.install, Install::Running(_) | Install::Done) {
        return;
    }
    s.install = Install::Running(0);
    drop(s);
    let work = move || {
        let result = install::install(&asset, |percent| STATE.lock().unwrap().install = Install::Running(percent));
        let mut s = STATE.lock().unwrap();
        s.install = match result {
            Ok(path) => {
                s.installed = Some(path);
                Install::Done
            }
            Err(e) => Install::Failed(e),
        };
    };
    std::thread::Builder::new().name("install".into()).spawn(work).expect("spawn install thread");
}

/// Call this last: on Linux the new version takes over this process.
pub fn restart_if_installed() {
    let installed = STATE.lock().unwrap().installed.take();
    if let Some(path) = installed
        && let Err(e) = install::start(&path)
    {
        eprintln!("can't start the new version: {e}");
    }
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
    install::clean_up();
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
        #[serde(default)]
        assets: Vec<File>,
    }
    #[derive(Deserialize)]
    struct File {
        name: String,
        browser_download_url: String,
        size: u64,
        /// "sha256:…"
        digest: Option<String>,
    }
    let reply: Reply = serde_json::from_str(json).map_err(|e| format!("GitHub gave an unexpected answer: {e}"))?;
    let version =
        Version::parse(&reply.tag_name).ok_or_else(|| format!("GitHub has an odd version: {}", reply.tag_name))?;
    let name = install::asset_name(version);
    let asset = reply.assets.into_iter().find(|a| Some(&a.name) == name.as_ref()).and_then(|a| {
        let sha256 = a.digest?.strip_prefix("sha256:")?.to_owned();
        Some(Asset { url: a.browser_download_url, size: a.size, sha256 })
    });
    Ok(Release { version, asset })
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
        assert_eq!(release.asset, None);
        assert!(parse_release(r#"{"message":"Not Found"}"#).is_err());
        assert!(parse_release(r#"{"tag_name":"nightly"}"#).is_err());
    }

    #[test]
    fn finds_the_file_for_this_system() {
        let Some(name) = install::asset_name(Version([1, 2, 3])) else { return };
        let file = |name: &str, digest: Option<&str>| {
            serde_json::json!({ "name": name, "browser_download_url": format!("https://x/{name}"), "size": 5, "digest": digest })
        };
        let asset = |digest: Option<&str>| {
            let assets = [file("SHA256SUMS.txt", Some("sha256:00")), file(&name, digest)];
            parse_release(&serde_json::json!({ "tag_name": "v1.2.3", "assets": assets }).to_string()).unwrap().asset
        };
        let expected = Asset { url: format!("https://x/{name}"), size: 5, sha256: "abcd".into() };
        assert_eq!(asset(Some("sha256:abcd")), Some(expected));
        // Never install what can't be verified.
        assert_eq!(asset(None), None);
        assert_eq!(asset(Some("md5:abcd")), None);
    }

    /// Needs internet: `cargo test live_check -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_check() {
        println!("{:?}", fetch_latest().unwrap());
    }
}
