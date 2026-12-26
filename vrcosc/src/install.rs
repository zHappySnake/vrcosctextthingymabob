//! Replaces the running app with a newer release and starts that.
//!
//! The new version is unpacked next to the old one and then renamed into place, so a failure
//! leaves the old one as it was.

use crate::update::Version;
use sha2::{Digest, Sha256};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// Far more than a release has.
const MAX_SIZE: u64 = 200 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub url: String,
    pub size: u64,
    /// In lowercase hex.
    pub sha256: String,
}

/// Name of the release file for this system, as in `.github/workflows/release.yml`.
pub fn asset_name(version: Version) -> Option<String> {
    let file = if cfg!(target_os = "macos") {
        "macos-universal.dmg"
    } else if cfg!(all(windows, target_arch = "x86_64")) {
        "windows-x86_64.zip"
    } else if cfg!(all(windows, target_arch = "x86")) {
        "windows-x86.zip"
    } else if cfg!(all(windows, target_arch = "aarch64")) {
        "windows-arm64.zip"
    } else if cfg!(all(target_os = "linux", target_env = "gnu", target_arch = "x86_64")) {
        "linux-x86_64.tar.gz"
    } else if cfg!(all(target_os = "linux", target_env = "gnu", target_arch = "aarch64")) {
        "linux-arm64.tar.gz"
    } else {
        return None;
    };
    Some(format!("vrcosc-v{version}-{file}"))
}

/// Download and install. `on_progress` gets the download's progress in %. Returns what to `start`.
pub fn install(asset: &Asset, on_progress: impl Fn(u8)) -> Result<PathBuf, String> {
    let target = target()?;
    let archive = download(asset, on_progress)?;
    replace(&archive, &target).map_err(|e| match e.kind() {
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
            format!("No permission to replace {}.", target.display())
        }
        _ => format!("Can't replace {}: {e}", target.display()),
    })?;
    Ok(target)
}

fn download(asset: &Asset, on_progress: impl Fn(u8)) -> Result<Vec<u8>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(15 * 60)))
        .user_agent("vrcosc")
        .build()
        .into();
    let failed = |e: &dyn std::fmt::Display| format!("Download failed: {e}");
    let mut response = agent.get(&asset.url).call().map_err(|e| failed(&e))?;
    let mut reader = response.body_mut().with_config().limit(MAX_SIZE).reader();
    let mut data = Vec::new();
    loop {
        let n = reader.by_ref().take(64 * 1024).read_to_end(&mut data).map_err(|e| failed(&e))?;
        if n == 0 {
            break;
        }
        on_progress((data.len() as u64 * 100 / asset.size.max(1)).min(100) as u8);
    }
    verify(&data, &asset.sha256)?;
    Ok(data)
}

fn verify(data: &[u8], sha256: &str) -> Result<(), String> {
    let actual: String = Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect();
    if actual == sha256 { Ok(()) } else { Err("The download is damaged. Try again.".into()) }
}

/// What gets replaced: the program, or on macOS the whole app.
fn target() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Can't find this program's file: {e}"))?;
    if cfg!(target_os = "macos") {
        return app_of(&exe);
    }
    if exe.is_file() { Ok(exe) } else { Err("This program's file was moved. Restart the app and try again.".into()) }
}

/// The macOS app a program is in.
fn app_of(exe: &Path) -> Result<PathBuf, String> {
    // macOS runs a downloaded app from a read-only copy until it's moved somewhere.
    if exe.components().any(|c| c.as_os_str() == "AppTranslocation") {
        return Err("Move the app to your Applications folder, open it from there and try again.".into());
    }
    let app = exe.ancestors().nth(3).filter(|p| p.extension().is_some_and(|e| e == "app"));
    app.map(Path::to_owned).ok_or_else(|| "Only the downloaded app can update itself.".into())
}

/// `path` with something added to its file name.
#[cfg(not(target_os = "macos"))]
fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

#[cfg(not(target_os = "macos"))]
fn replace(archive: &[u8], exe: &Path) -> io::Result<()> {
    let program = unpack(archive)?;
    let new = beside(exe, ".new");
    write_program(&new, &program, exe).and_then(|()| swap(&new, exe)).inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

#[cfg(not(target_os = "macos"))]
fn write_program(path: &Path, program: &[u8], like: &Path) -> io::Result<()> {
    let mut file = std::fs::File::create(path)?;
    io::Write::write_all(&mut file, program)?;
    if cfg!(unix) {
        file.set_permissions(std::fs::metadata(like)?.permissions())?;
    }
    file.sync_all()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn swap(new: &Path, exe: &Path) -> io::Result<()> {
    std::fs::rename(new, exe)
}

/// Windows doesn't let a running program be overwritten, but it can be renamed.
#[cfg(windows)]
fn swap(new: &Path, exe: &Path) -> io::Result<()> {
    let old = beside(exe, ".old");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old)?;
    std::fs::rename(new, exe).inspect_err(|_| {
        let _ = std::fs::rename(&old, exe);
    })
}

/// Delete the previous version, which was still running when it was replaced.
pub fn clean_up() {
    #[cfg(windows)]
    if let Ok(exe) = std::env::current_exe() {
        let old = beside(&exe, ".old");
        for _ in 0..10 {
            if !old.exists() || std::fs::remove_file(&old).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn unpack(archive: &[u8]) -> io::Result<Vec<u8>> {
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    for entry in archive.entries()? {
        let mut entry = entry?;
        if entry.header().entry_type().is_file() && entry.path()?.file_name().is_some_and(|n| n == "vrcosc") {
            let mut program = Vec::new();
            entry.read_to_end(&mut program)?;
            return Ok(program);
        }
    }
    Err(io::Error::other("the download has no program in it"))
}

#[cfg(windows)]
fn unpack(archive: &[u8]) -> io::Result<Vec<u8>> {
    let mut archive = zip::ZipArchive::new(io::Cursor::new(archive))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_file() && entry.name()?.rsplit(['/', '\\']).next() == Some("vrcosc.exe") {
            let mut program = Vec::new();
            entry.read_to_end(&mut program)?;
            return Ok(program);
        }
    }
    Err(io::Error::other("the download has no program in it"))
}

/// Swap the whole app, as its signature covers everything in it.
#[cfg(target_os = "macos")]
fn replace(archive: &[u8], app: &Path) -> io::Result<()> {
    let work = app.with_file_name(".vrcosc-update");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir(&work)?;
    let result = swap_app(archive, app, &work);
    let _ = std::fs::remove_dir_all(&work);
    result
}

#[cfg(target_os = "macos")]
fn swap_app(image: &[u8], app: &Path, work: &Path) -> io::Result<()> {
    let run = |command: &mut Command| match command.output()? {
        out if out.status.success() => Ok(()),
        out => Err(io::Error::other(String::from_utf8_lossy(&out.stderr).trim().to_owned())),
    };
    let dmg = work.join("update.dmg");
    std::fs::write(&dmg, image)?;
    let volume = work.join("volume");
    std::fs::create_dir(&volume)?;
    run(Command::new("hdiutil").args(["attach", "-readonly", "-nobrowse", "-mountpoint"]).arg(&volume).arg(&dmg))?;
    let new = work.join("new.app");
    let copied = run(Command::new("ditto").arg(volume.join("VRCOSC.app")).arg(&new));
    let _ = run(Command::new("hdiutil").args(["detach", "-force"]).arg(&volume));
    copied?;
    if !new.join("Contents/MacOS/vrcosc").is_file() {
        return Err(io::Error::other("the download has no app in it"));
    }
    let old = work.join("old.app");
    std::fs::rename(app, &old)?;
    std::fs::rename(&new, app).inspect_err(|_| {
        let _ = std::fs::rename(&old, app);
    })
}

/// Start the new version. This one has to exit right after.
pub fn start(target: &Path) -> io::Result<()> {
    #[cfg(all(unix, not(target_os = "macos")))]
    return Err(std::os::unix::process::CommandExt::exec(&mut Command::new(target)));
    #[cfg(windows)]
    return Command::new(target).spawn().map(drop);
    #[cfg(target_os = "macos")]
    return Command::new("open").arg("-n").arg(target).spawn().map(drop);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_damaged_downloads() {
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify(b"abc", abc).is_ok());
        assert!(verify(b"abd", abc).is_err());
        assert!(verify(b"abc", "").is_err());
    }

    #[test]
    fn finds_the_macos_app() {
        let app = |p: &str| app_of(Path::new(p));
        assert_eq!(app("/Applications/VRCOSC.app/Contents/MacOS/vrcosc").unwrap(), Path::new("/Applications/VRCOSC.app"));
        assert!(app("/home/me/vrcosc/target/release/vrcosc").is_err());
        assert!(app("/private/var/folders/x/AppTranslocation/y/d/VRCOSC.app/Contents/MacOS/vrcosc").is_err());
    }

    #[cfg(not(target_os = "macos"))]
    fn pack(name: &str, content: &[u8]) -> Vec<u8> {
        #[cfg(unix)]
        {
            let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), Default::default()));
            let mut header = tar::Header::new_gnu();
            header.set_size(content.len() as u64);
            header.set_mode(0o755);
            tar.append_data(&mut header, name, content).unwrap();
            tar.into_inner().unwrap().finish().unwrap()
        }
        #[cfg(windows)]
        {
            let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            io::Write::write_all(&mut zip, content).unwrap();
            zip.finish().unwrap().into_inner()
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn replaces_the_program() {
        let dir = std::env::temp_dir().join(format!("vrcosc-install-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let program = if cfg!(windows) { "vrcosc.exe" } else { "vrcosc" };
        // People may have renamed it.
        let exe = dir.join("my chatbox.exe");
        std::fs::write(&exe, "old").unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&exe, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();

        // Without a program in it, or cut off, nothing changes.
        assert!(replace(&pack("vrcosc-v9.9.9/README.md", b"text"), &exe).is_err());
        assert!(replace(b"nonsense", &exe).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");

        for content in [&b"new"[..], b"newer"] {
            replace(&pack(&format!("vrcosc-v9.9.9/{program}"), content), &exe).unwrap();
            assert_eq!(std::fs::read(&exe).unwrap(), content);
            assert!(!beside(&exe, ".new").exists());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&exe).unwrap().permissions().mode() & 0o777, 0o755);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Runs in the release workflow.
    #[cfg(target_os = "macos")]
    #[test]
    fn replaces_the_app() {
        let dir = std::env::temp_dir().join(format!("vrcosc-install-test-{}", std::process::id()));
        let make = |app: &Path, content: &str| {
            std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
            std::fs::write(app.join("Contents/MacOS/vrcosc"), content).unwrap();
        };
        let app = dir.join("My chatbox.app");
        make(&app, "old");
        make(&dir.join("image/VRCOSC.app"), "new");
        let dmg = dir.join("release.dmg");
        let pack = || {
            let mut hdiutil = Command::new("hdiutil");
            hdiutil.args(["create", "-volname", "VRCOSC", "-fs", "HFS+", "-format", "UDZO", "-ov", "-srcfolder"]);
            hdiutil.arg(dir.join("image")).arg(&dmg).status().unwrap().success()
        };
        // It sometimes fails with "Resource busy" on GitHub's runners.
        assert!((0..5).any(|_| pack() || { std::thread::sleep(Duration::from_secs(3)); false }));

        let program = || std::fs::read_to_string(app.join("Contents/MacOS/vrcosc")).unwrap();
        assert!(replace(b"nonsense", &app).is_err());
        assert_eq!(program(), "old");
        replace(&std::fs::read(&dmg).unwrap(), &app).unwrap();
        assert_eq!(program(), "new");
        assert!(!dir.join(".vrcosc-update").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
