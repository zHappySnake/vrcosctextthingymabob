//! Live heart rate over Bluetooth LE, e.g. from an Apple Watch via the HeartCast iPhone app.
//!
//! Connects to the first device in range that advertises the standard Heart Rate service, so
//! chest straps and other broadcaster apps work too. Runs on its own thread and reconnects by
//! itself; `template::lookup` only reads the latest value.

use btleplug::api::bleuuid::uuid_from_u16;
use btleplug::api::{Central, CentralState, Manager as _, Peripheral as _, ScanFilter};
use btleplug::platform::{Adapter, Manager, Peripheral};
use futures_util::StreamExt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::time::{sleep, timeout};

const HEART_RATE_SERVICE: u16 = 0x180D;
const HEART_RATE_MEASUREMENT: u16 = 0x2A37;

/// Drop the value, and reconnect, if the sensor goes quiet this long.
const STALE_AFTER: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Scan in bursts: constant scanning can disturb Wi-Fi and other Bluetooth devices.
const SCAN_SECS: u32 = 10;
const RETRY_PAUSE: Duration = Duration::from_secs(5);
const TICK: Duration = Duration::from_secs(1);

type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Off,
    Searching,
    Connecting(String),
    Connected(String),
    Failed(String),
}

struct State {
    status: Status,
    reading: Option<(u16, Instant)>,
}

static STATE: Mutex<State> = Mutex::new(State { status: Status::Off, reading: None });
static ENABLED: AtomicBool = AtomicBool::new(false);

/// Latest heart rate, or `None` without a recent reading.
pub fn bpm() -> Option<u16> {
    STATE.lock().unwrap().reading.filter(|(_, at)| at.elapsed() < STALE_AFTER).map(|(bpm, _)| bpm)
}

pub fn status() -> Status {
    STATE.lock().unwrap().status.clone()
}

/// Turn the receiver on or off. Takes effect within about a second.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Turn off and briefly wait for the disconnect. BlueZ would otherwise keep the link to the
/// phone open after the app quits.
pub fn shutdown() {
    set_enabled(false);
    let start = Instant::now();
    while matches!(status(), Status::Connecting(_) | Status::Connected(_)) && start.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn set_status(status: Status) {
    let mut s = STATE.lock().unwrap();
    if !matches!(status, Status::Connected(_)) {
        s.reading = None;
    }
    s.status = status;
}

pub fn spawn() {
    std::thread::Builder::new()
        .name("heart-rate".into())
        .spawn(|| match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(rt) => rt.block_on(run()),
            Err(e) => set_status(Status::Failed(e.to_string())),
        })
        .expect("spawn heart rate thread");
}

async fn run() {
    loop {
        if !enabled() {
            set_status(Status::Off);
            sleep(Duration::from_millis(250)).await;
            continue;
        }
        if let Err(e) = session().await {
            set_status(Status::Failed(explain(e)));
        }
        // Pause before the next attempt, but react quickly to being turned off.
        let start = Instant::now();
        while enabled() && start.elapsed() < RETRY_PAUSE {
            sleep(Duration::from_millis(250)).await;
        }
    }
}

/// One scan and, if a sensor turns up, one connection. `Ok` means nothing went wrong
/// (nothing in range yet, or turned off).
async fn session() -> Result<()> {
    let manager = Manager::new().await.map_err(err)?;
    let adapter = manager.adapters().await.map_err(err)?.into_iter().next().ok_or("No Bluetooth adapter found")?;
    if adapter.adapter_state().await.map_err(err)? == CentralState::PoweredOff {
        return Err("Bluetooth is turned off".into());
    }

    set_status(Status::Searching);
    let filter = ScanFilter { services: vec![uuid_from_u16(HEART_RATE_SERVICE)] };
    adapter.start_scan(filter).await.map_err(err)?;
    let found = find_sensor(&adapter).await;
    // Always stop scanning, also when the search failed.
    let _ = adapter.stop_scan().await;
    let Some((sensor, name)) = found? else { return Ok(()) };

    set_status(Status::Connecting(name.clone()));
    let result = receive(&sensor, &name).await;
    let _ = timeout(Duration::from_secs(2), sensor.disconnect()).await;
    if !enabled() {
        set_status(Status::Off);
    }
    result
}

async fn find_sensor(adapter: &Adapter) -> Result<Option<(Peripheral, String)>> {
    let service = uuid_from_u16(HEART_RATE_SERVICE);
    for _ in 0..SCAN_SECS {
        sleep(TICK).await;
        if !enabled() {
            break;
        }
        for p in adapter.peripherals().await.map_err(err)? {
            // The OS may list devices outside the filter, or remembered ones that are out of
            // range; those have no signal strength.
            let Ok(Some(props)) = p.properties().await else { continue };
            if !props.services.contains(&service) {
                continue;
            }
            if props.rssi.is_some() || p.is_connected().await.unwrap_or(false) {
                let name = props.local_name.unwrap_or_else(|| "heart rate sensor".into());
                return Ok(Some((p, name)));
            }
        }
    }
    Ok(None)
}

async fn receive(sensor: &Peripheral, name: &str) -> Result<()> {
    if !sensor.is_connected().await.map_err(err)? {
        sensor.connect_with_timeout(CONNECT_TIMEOUT).await.map_err(err)?;
    }
    sensor.discover_services_with_timeout(CONNECT_TIMEOUT).await.map_err(err)?;
    let uuid = uuid_from_u16(HEART_RATE_MEASUREMENT);
    let measurement = sensor
        .characteristics()
        .into_iter()
        .find(|c| c.uuid == uuid)
        .ok_or_else(|| format!("{name} has no heart rate measurement"))?;
    let mut updates = sensor.notifications().await.map_err(err)?;
    timeout(CONNECT_TIMEOUT, sensor.subscribe(&measurement))
        .await
        .map_err(|_| format!("{name} didn't accept the subscription"))?
        .map_err(err)?;
    set_status(Status::Connected(name.into()));

    let mut last = Instant::now();
    while enabled() {
        match timeout(TICK, updates.next()).await {
            Ok(Some(n)) if n.uuid == uuid => {
                // Sensors report 0 when they have no pulse, so that doesn't count as data.
                if let Some(bpm) = parse_measurement(&n.value).filter(|&b| b > 0) {
                    last = Instant::now();
                    STATE.lock().unwrap().reading = Some((bpm, last));
                }
            }
            Ok(Some(_)) => {}
            Ok(None) => return Err(format!("{name} disconnected")),
            Err(_) if !sensor.is_connected().await.unwrap_or(false) => return Err(format!("{name} disconnected")),
            Err(_) => {}
        }
        if last.elapsed() >= STALE_AFTER {
            return Err(format!("{name} stopped sending heart rate"));
        }
    }
    Ok(())
}

/// Heart Rate Measurement: a flags byte, then the rate as u8, or as little-endian u16 if flag
/// bit 0 is set. Optional fields (energy, RR intervals) follow and are ignored.
fn parse_measurement(data: &[u8]) -> Option<u16> {
    match data {
        [flags, lo, hi, ..] if flags & 1 == 1 => Some(u16::from_le_bytes([*lo, *hi])),
        [flags, bpm, ..] if flags & 1 == 0 => Some(u16::from(*bpm)),
        _ => None,
    }
}

fn err(e: btleplug::Error) -> String {
    e.to_string()
}

/// BlueZ's D-Bus errors don't say what to do when its service isn't running.
fn explain(e: String) -> String {
    if cfg!(target_os = "linux") && e.contains("org.bluez") && ["unknown unit", "not provided", "not found"].iter().any(|m| e.contains(m)) {
        "Bluetooth service isn't running. Start it with: sudo systemctl enable --now bluetooth".into()
    } else {
        e
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_measurements() {
        assert_eq!(parse_measurement(&[0x00, 72]), Some(72));
        assert_eq!(parse_measurement(&[0x01, 0x2C, 0x01]), Some(300));
        // Sensor contact and RR-interval flags don't move the rate.
        assert_eq!(parse_measurement(&[0x16, 88, 0x00, 0x03]), Some(88));
        assert_eq!(parse_measurement(&[]), None);
        assert_eq!(parse_measurement(&[0x00]), None);
        assert_eq!(parse_measurement(&[0x01, 72]), None);
    }

    /// Needs hardware: `cargo test live_receiver -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_receiver() {
        set_enabled(true);
        spawn();
        for _ in 0..30 {
            std::thread::sleep(Duration::from_secs(1));
            println!("{:?} bpm={:?}", status(), bpm());
        }
        shutdown();
    }
}
