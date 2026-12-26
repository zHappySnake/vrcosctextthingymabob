//! Headset battery from the VR runtime: SteamVR, or on Linux also WiVRn and Monado.
//!
//! Uses the library each runtime ships for this, loaded when the runtime is up, so nothing is
//! needed at build time or without VR. Never starts a runtime. Each one gets its own thread, as
//! connecting can block; `template::lookup` only reads the latest value.

use libloading::Library;
use std::sync::Mutex;
use std::time::Duration;

const POLL: Duration = Duration::from_secs(1);
const RETRY_PAUSE: Duration = Duration::from_secs(5);

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Headset {
    /// Name of the runtime it's connected to.
    pub runtime: &'static str,
    /// Charge in %, if the headset reports it.
    pub battery: Option<u8>,
}

#[derive(Clone, Copy)]
enum Slot {
    SteamVr,
    #[cfg(target_os = "linux")]
    Monado,
}

static STATE: Mutex<[Option<Headset>; 2]> = Mutex::new([None; 2]);

/// The connected headset, or `None` while no VR runtime is running.
pub fn headset() -> Option<Headset> {
    let slots = *STATE.lock().unwrap();
    slots.iter().flatten().copied().find(|h| h.battery.is_some()).or(slots.into_iter().flatten().next())
}

fn set(slot: Slot, headset: Option<Headset>) {
    STATE.lock().unwrap()[slot as usize] = headset;
}

pub fn spawn() {
    watch("steamvr", Slot::SteamVr, openvr::session);
    #[cfg(target_os = "linux")]
    watch("monado", Slot::Monado, monado::session);
}

fn watch(name: &str, slot: Slot, session: fn() -> Result<()>) {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            loop {
                // Failing is normal: the runtime just isn't running.
                let _ = session();
                set(slot, None);
                std::thread::sleep(RETRY_PAUSE);
            }
        })
        .expect("spawn headset thread");
}

/// Runtimes give the charge as 0 to 1. Exactly 0 is what some drivers send before they know it.
fn percent(charge: f32) -> Option<u8> {
    (charge.is_finite() && charge > 0.0).then(|| (charge * 100.0).round().clamp(1.0, 100.0) as u8)
}

/// Whether one of these programs is running.
#[cfg(target_os = "linux")]
fn running(names: &[&str]) -> bool {
    let Ok(processes) = std::fs::read_dir("/proc") else { return false };
    processes
        .flatten()
        .filter_map(|p| std::fs::read_to_string(p.path().join("comm")).ok())
        .any(|comm| names.iter().any(|name| comm.contains(name)))
}

/// SteamVR, through the `openvr_api` library in its own folder.
/// <https://github.com/ValveSoftware/openvr/blob/master/headers/openvr_capi.h>
mod openvr {
    use super::*;
    use std::ffi::{CStr, c_char, c_void};
    use std::path::{Path, PathBuf};

    /// SteamVR keeps old interface versions working, so this needn't be the newest.
    const SYSTEM: &CStr = c"FnTable:IVRSystem_022";
    // Positions in that version's function table.
    const GET_BOOL_PROPERTY: usize = 21;
    const GET_FLOAT_PROPERTY: usize = 22;
    const POLL_NEXT_EVENT: usize = 29;

    /// Connects only if SteamVR is already running.
    const APP_BACKGROUND: i32 = 3;
    const HMD: u32 = 0;
    const BATTERY_PERCENTAGE: i32 = 1012;
    const PROVIDES_BATTERY: i32 = 1026;
    const EVENT_QUIT: u32 = 700;

    type Init = unsafe extern "C" fn(*mut i32, i32, *const c_char) -> u32;
    type GetInterface = unsafe extern "C" fn(*const c_char, *mut i32) -> *const c_void;
    type Shutdown = unsafe extern "C" fn();
    type GetBool = unsafe extern "system" fn(u32, i32, *mut i32) -> bool;
    type GetFloat = unsafe extern "system" fn(u32, i32, *mut i32) -> f32;
    type PollNextEvent = unsafe extern "system" fn(*mut Event, u32) -> bool;

    /// `VREvent_t`, which is packed differently outside Windows.
    #[cfg_attr(windows, repr(C))]
    #[cfg_attr(not(windows), repr(C, packed(4)))]
    #[derive(Default)]
    struct Event {
        kind: u32,
        device: u32,
        age: f32,
        data: [u64; 6],
    }

    #[cfg(windows)]
    const _: () = assert!(size_of::<Event>() == 64);
    #[cfg(not(windows))]
    const _: () = assert!(size_of::<Event>() == 60);

    /// The library's place in the SteamVR folder. SteamVR has none for other systems.
    fn library_in(runtime: &Path) -> Option<PathBuf> {
        let path = if cfg!(all(windows, target_arch = "x86_64")) {
            "bin/win64/openvr_api.dll"
        } else if cfg!(all(windows, target_arch = "x86")) {
            "bin/win32/openvr_api.dll"
        } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            "bin/linux64/libopenvr_api.so"
        } else {
            return None;
        };
        // Stand-ins for SteamVR such as xrizer don't have it. They'd open a whole VR session here.
        Some(runtime.join(path)).filter(|p| p.is_file())
    }

    /// The runtime the library will connect to: the first one registered.
    fn runtime() -> Option<PathBuf> {
        if let Some(path) = std::env::var_os("VR_OVERRIDE") {
            return Some(path.into());
        }
        let config = if cfg!(windows) { dirs::data_local_dir() } else { dirs::config_dir() };
        first_runtime(&std::fs::read_to_string(config?.join("openvr").join("openvrpaths.vrpath")).ok()?)
    }

    pub(super) fn first_runtime(registry: &str) -> Option<PathBuf> {
        let registry: serde_json::Value = serde_json::from_str(registry).ok()?;
        Some(registry["runtime"][0].as_str()?.into())
    }

    /// Disconnects when dropped.
    struct Connection(Shutdown);

    impl Drop for Connection {
        fn drop(&mut self) {
            // SAFETY: only made after a successful init, and dropped once.
            unsafe { (self.0)() }
        }
    }

    pub fn session() -> Result<()> {
        #[cfg(target_os = "linux")]
        if !running(&["vrserver"]) {
            return Ok(());
        }
        let library = runtime().and_then(|r| library_in(&r)).ok_or("SteamVR isn't installed")?;

        // SAFETY: the signatures and table positions are those of openvr_capi.h for this interface
        // version. The library stays loaded, as SteamVR's client may leave threads behind.
        unsafe {
            let library: &'static Library = Box::leak(Box::new(Library::new(library)?));
            let init = library.get::<Init>(b"VR_InitInternal2\0")?;
            let get_interface = library.get::<GetInterface>(b"VR_GetGenericInterface\0")?;
            let shutdown = *library.get::<Shutdown>(b"VR_ShutdownInternal\0")?;

            let mut error = 0;
            init(&mut error, APP_BACKGROUND, std::ptr::null());
            if error != 0 {
                return Err(format!("SteamVR init error {error}").into());
            }
            let _connection = Connection(shutdown);
            let table = get_interface(SYSTEM.as_ptr(), &mut error).cast::<*const c_void>();
            if error != 0 || table.is_null() {
                return Err(format!("SteamVR interface error {error}").into());
            }
            let get_bool: GetBool = std::mem::transmute(*table.add(GET_BOOL_PROPERTY));
            let get_float: GetFloat = std::mem::transmute(*table.add(GET_FLOAT_PROPERTY));
            let poll: PollNextEvent = std::mem::transmute(*table.add(POLL_NEXT_EVENT));

            loop {
                let mut event = Event::default();
                while poll(&mut event, size_of::<Event>() as u32) {
                    // SteamVR kills programs that stay connected while it closes.
                    if event.kind == EVENT_QUIT {
                        return Ok(());
                    }
                }
                let (mut no_flag, mut no_charge) = (0, 0);
                let provides = get_bool(HMD, PROVIDES_BATTERY, &mut no_flag);
                let charge = get_float(HMD, BATTERY_PERCENTAGE, &mut no_charge);
                // Not every driver sets the flag, so only an explicit "no" counts.
                let known = no_charge == 0 && (provides || no_flag != 0);
                set(Slot::SteamVr, Some(Headset { runtime: "SteamVR", battery: percent(charge).filter(|_| known) }));
                std::thread::sleep(POLL);
            }
        }
    }
}

/// WiVRn and Monado, through the `libmonado` that comes with them.
/// <https://gitlab.freedesktop.org/monado/monado/-/blob/main/src/xrt/targets/libmonado/monado.h>
#[cfg(target_os = "linux")]
mod monado {
    use super::*;
    use std::ffi::{c_char, c_void};
    use std::path::{Path, PathBuf};

    type Root = *mut c_void;
    type Create = unsafe extern "C" fn(*mut Root) -> i32;
    type Destroy = unsafe extern "C" fn(*mut Root);
    type DeviceFromRole = unsafe extern "C" fn(Root, *const c_char, *mut i32) -> i32;
    type BatteryStatus = unsafe extern "C" fn(Root, u32, *mut bool, *mut bool, *mut f32) -> i32;

    /// The active OpenXR runtime's `libmonado`. It has to be the running server's own copy, since
    /// other builds are refused.
    fn library() -> Option<PathBuf> {
        let dirs = dirs::config_dir().into_iter().chain([PathBuf::from("/etc/xdg"), PathBuf::from("/etc")]);
        let names = [format!("active_runtime.{}.json", std::env::consts::ARCH), "active_runtime.json".into()];
        dirs.flat_map(|dir| names.clone().map(|name| dir.join("openxr/1").join(name))).find_map(|manifest| {
            // Usually a link into the runtime's folder, which paths inside are relative to.
            let manifest = manifest.canonicalize().ok()?;
            library_from(&std::fs::read_to_string(&manifest).ok()?, manifest.parent()?)
        })
    }

    pub(super) fn library_from(manifest: &str, dir: &Path) -> Option<PathBuf> {
        let manifest: serde_json::Value = serde_json::from_str(manifest).ok()?;
        let path = Path::new(manifest["runtime"]["MND_libmonado_path"].as_str()?);
        // A bare file name is meant for the system's library search.
        Some(if path.components().count() > 1 { dir.join(path) } else { path.into() })
    }

    /// Disconnects when dropped.
    struct Connection {
        root: Root,
        destroy: Destroy,
    }

    impl Drop for Connection {
        fn drop(&mut self) {
            // SAFETY: `root` came from a successful create, and is destroyed once.
            unsafe { (self.destroy)(&mut self.root) }
        }
    }

    pub fn session() -> Result<()> {
        // Connecting could otherwise make systemd start Monado.
        if !running(&["wivrn-server", "monado-service"]) {
            return Ok(());
        }
        let library = library().ok_or("no libmonado")?;

        // SAFETY: the signatures are those of monado.h, stable within API version 1. The library
        // stays loaded, so the functions stay valid.
        unsafe {
            let library: &'static Library = Box::leak(Box::new(Library::new(library)?));
            let create = library.get::<Create>(b"mnd_root_create\0")?;
            let destroy = *library.get::<Destroy>(b"mnd_root_destroy\0")?;
            let device_from_role = library.get::<DeviceFromRole>(b"mnd_root_get_device_from_role\0")?;
            let battery_status = library.get::<BatteryStatus>(b"mnd_root_get_device_battery_status\0")?;

            let mut root = std::ptr::null_mut();
            if create(&mut root) != 0 || root.is_null() {
                return Err("can't connect to the OpenXR runtime".into());
            }
            let connection = Connection { root, destroy };
            let mut head = -1;
            if device_from_role(connection.root, c"head".as_ptr(), &mut head) != 0 {
                return Err("no headset".into());
            }
            let head = u32::try_from(head)?;

            loop {
                let (mut present, mut charging, mut charge) = (false, false, 0.0);
                let ok = battery_status(connection.root, head, &mut present, &mut charging, &mut charge) == 0;
                let battery = percent(charge).filter(|_| ok && present);
                set(Slot::Monado, Some(Headset { runtime: "WiVRn or Monado", battery }));
                if !ok {
                    // Either a headset without a battery or a lost connection; reconnecting tells.
                    std::thread::sleep(RETRY_PAUSE);
                    return Ok(());
                }
                std::thread::sleep(POLL);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn charge_to_percent() {
        assert_eq!(percent(0.784), Some(78));
        assert_eq!(percent(1.0), Some(100));
        assert_eq!(percent(1.2), Some(100));
        assert_eq!(percent(0.001), Some(1));
        assert_eq!(percent(0.0), None);
        assert_eq!(percent(f32::NAN), None);
    }

    #[test]
    fn picks_the_first_openvr_runtime() {
        let runtime = openvr::first_runtime(r#"{"runtime":["/steamvr","/xrizer"],"version":1}"#);
        assert_eq!(runtime.as_deref(), Some(Path::new("/steamvr")));
        assert_eq!(openvr::first_runtime(r#"{"runtime":[]}"#), None);
        assert_eq!(openvr::first_runtime("nonsense"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn finds_libmonado_next_to_the_manifest() {
        let find = |path: &str| {
            let manifest = serde_json::json!({ "runtime": { "MND_libmonado_path": path } }).to_string();
            monado::library_from(&manifest, Path::new("/usr/share/openxr/1"))
        };
        assert_eq!(find("../../../lib/libmonado.so").unwrap(), Path::new("/usr/share/openxr/1/../../../lib/libmonado.so"));
        assert_eq!(find("/opt/libmonado.so").unwrap(), Path::new("/opt/libmonado.so"));
        assert_eq!(find("libmonado.so").unwrap(), Path::new("libmonado.so"));
        assert_eq!(monado::library_from(r#"{"runtime":{}}"#, Path::new("/")), None);
    }

    /// Needs a VR runtime with a headset: `cargo test live_headset -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_headset() {
        spawn();
        for _ in 0..15 {
            std::thread::sleep(Duration::from_secs(1));
            println!("{:?}", headset());
        }
    }
}
