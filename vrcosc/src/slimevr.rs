//! Tracker count and battery from a running SlimeVR Server.
//!
//! The server pushes updates over a local WebSocket using the SolarXR protocol (FlatBuffers,
//! <https://github.com/SlimeVR/SolarXR-Protocol>). Runs on its own thread and reconnects by
//! itself; `template::lookup` only reads the latest value.

use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::Mutex;
use std::time::Duration;
use tungstenite::Message;

const PORT: u16 = 21110;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// The server sends once a second, so a longer silence means it hangs.
const STALE_AFTER: Duration = Duration::from_secs(5);
const RETRY_PAUSE: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Trackers {
    /// Trackers sending data right now.
    pub active: usize,
    /// Trackers the server has seen since it started, including ones that dropped out.
    pub total: usize,
    /// Average charge in % of the devices with an active tracker, if any reports it.
    pub battery: Option<u8>,
}

static STATE: Mutex<Option<Trackers>> = Mutex::new(None);

/// Latest tracker stats, or `None` while SlimeVR Server isn't reachable.
pub fn trackers() -> Option<Trackers> {
    *STATE.lock().unwrap()
}

pub fn spawn() {
    std::thread::Builder::new()
        .name("slimevr".into())
        .spawn(|| {
            loop {
                // Failing is normal: SlimeVR just isn't running.
                let _ = session();
                *STATE.lock().unwrap() = None;
                std::thread::sleep(RETRY_PAUSE);
            }
        })
        .expect("spawn SlimeVR thread");
}

/// Connect, then store updates until the connection fails or goes quiet.
fn session() -> Result<(), Box<dyn std::error::Error>> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, PORT));
    let stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)?;
    stream.set_read_timeout(Some(STALE_AFTER))?;
    stream.set_write_timeout(Some(STALE_AFTER))?;
    let (mut socket, _) = tungstenite::client(format!("ws://{addr}/"), stream)?;
    socket.send(Message::binary(START_DATA_FEED))?;
    loop {
        if let Message::Binary(data) = socket.read()?
            && let Some(trackers) = parse(&data)
        {
            *STATE.lock().unwrap() = Some(trackers);
        }
    }
}

/// A SolarXR `MessageBundle` with one `StartDataFeed`: at most every 1000 ms, device data plus
/// the `info` and `status` of each tracker. It never changes, so it's stored pre-encoded.
#[rustfmt::skip]
const START_DATA_FEED: &[u8] = &[
    4, 0, 0, 0, 218, 255, 255, 255, 4, 0, 0, 0, 1, 0, 0, 0, 12, 0, 0, 0, 8, 0, 14, 0, 7, 0, 8, 0, 8, 0,
    0, 0, 0, 0, 0, 2, 12, 0, 0, 0, 0, 0, 6, 0, 8, 0, 4, 0, 6, 0, 0, 0, 4, 0, 0, 0, 1, 0, 0, 0,
    12, 0, 0, 0, 8, 0, 12, 0, 6, 0, 8, 0, 8, 0, 0, 0, 0, 0, 232, 3, 12, 0, 0, 0, 8, 0, 12, 0, 8, 0,
    7, 0, 8, 0, 0, 0, 0, 0, 0, 1, 12, 0, 0, 0, 8, 0, 8, 0, 6, 0, 7, 0, 8, 0, 0, 0, 0, 0, 1, 1,
];

// Field positions in the SolarXR schema. The protocol only ever appends fields, so they're stable.
const BUNDLE_DATA_FEED_MSGS: usize = 0;
const HEADER_MESSAGE_TYPE: usize = 0;
const HEADER_MESSAGE: usize = 1;
const UPDATE_DEVICES: usize = 0;
const DEVICE_HARDWARE_STATUS: usize = 3;
const DEVICE_TRACKERS: usize = 4;
const HARDWARE_BATTERY_PCT: usize = 6;
const TRACKER_INFO: usize = 1;
const TRACKER_STATUS: usize = 2;
const INFO_IS_IMU: usize = 6;

const MESSAGE_DATA_FEED_UPDATE: u8 = 3;
const STATUS_OK: u8 = 2;
const STATUS_BUSY: u8 = 3;

/// Read the tracker stats from a server message. `None` if it isn't a data feed update.
fn parse(buf: &[u8]) -> Option<Trackers> {
    let update = Table::root(buf)?
        .tables(BUNDLE_DATA_FEED_MSGS)
        .find(|h| h.u8(HEADER_MESSAGE_TYPE) == Some(MESSAGE_DATA_FEED_UPDATE))?
        .table(HEADER_MESSAGE)?;

    let mut out = Trackers::default();
    let mut charges = Vec::new();
    for device in update.tables(UPDATE_DEVICES) {
        // Headsets, controllers and Vive trackers passed on by SteamVR have no IMU type.
        let imus = device.tables(DEVICE_TRACKERS).filter(|t| t.table(TRACKER_INFO).and_then(|i| i.u8(INFO_IS_IMU)) == Some(1));
        let mut active = 0;
        for tracker in imus {
            out.total += 1;
            if matches!(tracker.u8(TRACKER_STATUS), Some(STATUS_OK | STATUS_BUSY)) {
                active += 1;
            }
        }
        out.active += active;
        // Trackers on one device (extensions) share its battery, so it counts once. A device that
        // went away keeps its last level, so it doesn't count.
        if active > 0 {
            charges.extend(device.table(DEVICE_HARDWARE_STATUS).and_then(|h| h.u8(HARDWARE_BATTERY_PCT)).and_then(charge));
        }
    }
    if !charges.is_empty() {
        let sum: f64 = charges.iter().copied().map(f64::from).sum();
        out.battery = Some((sum / charges.len() as f64).round() as u8);
    }
    Some(out)
}

/// The server sends 0 for "unknown" and -1 (255) for an empty battery.
fn charge(raw: u8) -> Option<u8> {
    match raw {
        0 => None,
        255 => Some(0),
        pct => Some(pct.min(100)),
    }
}

/// Minimal bounds-checked FlatBuffers reader; anything out of range reads as absent.
///
/// Generated code would reject the whole message: for a paired tracker that hasn't been switched
/// on yet, the server sends a device entry that points past the end of the buffer.
#[derive(Clone, Copy)]
struct Table<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Table<'a> {
    fn root(buf: &'a [u8]) -> Option<Self> {
        Self::follow(buf, 0)
    }

    /// The table that the offset stored at `at` points to.
    fn follow(buf: &'a [u8], at: usize) -> Option<Self> {
        Some(Self { buf, pos: at.checked_add(read_u32(buf, at)?)? })
    }

    /// Position of a field's value, if the field is present.
    fn field(&self, index: usize) -> Option<usize> {
        let vtable_offset = i32::from_le_bytes(read(self.buf, self.pos)?);
        let vtable = self.pos.checked_add_signed((vtable_offset as isize).checked_neg()?)?;
        let slot = 4 + 2 * index;
        if slot + 2 > read_u16(self.buf, vtable)? {
            return None;
        }
        match read_u16(self.buf, vtable + slot)? {
            0 => None,
            offset => Some(self.pos + offset),
        }
    }

    fn u8(&self, index: usize) -> Option<u8> {
        self.buf.get(self.field(index)?).copied()
    }

    fn table(&self, index: usize) -> Option<Self> {
        Self::follow(self.buf, self.field(index)?)
    }

    /// Entries of a vector of tables; empty if the field is absent.
    fn tables(&self, index: usize) -> impl Iterator<Item = Self> + use<'a> {
        let buf = self.buf;
        let vector = self.field(index).and_then(|at| at.checked_add(read_u32(buf, at)?));
        let len = vector.and_then(|v| read_u32(buf, v)).unwrap_or(0);
        let start = vector.unwrap_or(0).saturating_add(4);
        // Stops at the end of the buffer, whatever length the message claims.
        (start..buf.len()).step_by(4).take(len).filter_map(move |at| Self::follow(buf, at))
    }
}

fn read<const N: usize>(buf: &[u8], at: usize) -> Option<[u8; N]> {
    buf.get(at..at.checked_add(N)?)?.try_into().ok()
}

fn read_u16(buf: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(read(buf, at)?).into())
}

fn read_u32(buf: &[u8], at: usize) -> Option<usize> {
    usize::try_from(u32::from_le_bytes(read(buf, at)?)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use flatbuffers::{FlatBufferBuilder, TableFinishedWIPOffset, WIPOffset};

    const DISCONNECTED: u8 = 1;
    const TIMED_OUT: u8 = 6;

    fn slot(index: usize) -> u16 {
        (4 + 2 * index) as u16
    }

    /// Encode an update. Each device is a battery level and its trackers as (is_imu, status).
    fn update(devices: &[(Option<u8>, &[(bool, u8)])]) -> Vec<u8> {
        type Offset = WIPOffset<TableFinishedWIPOffset>;
        let mut b = FlatBufferBuilder::new();
        let devices: Vec<Offset> = devices
            .iter()
            .map(|(battery, trackers)| {
                let trackers: Vec<Offset> = trackers
                    .iter()
                    .map(|&(is_imu, status)| {
                        let t = b.start_table();
                        b.push_slot(slot(INFO_IS_IMU), is_imu, false);
                        let info = b.end_table(t);
                        let t = b.start_table();
                        b.push_slot_always(slot(TRACKER_INFO), info);
                        b.push_slot(slot(TRACKER_STATUS), status, 0);
                        b.end_table(t)
                    })
                    .collect();
                let trackers = b.create_vector(&trackers);
                let t = b.start_table();
                if let Some(pct) = battery {
                    b.push_slot_always(slot(HARDWARE_BATTERY_PCT), *pct);
                }
                let hardware = b.end_table(t);
                let t = b.start_table();
                b.push_slot_always(slot(DEVICE_HARDWARE_STATUS), hardware);
                b.push_slot_always(slot(DEVICE_TRACKERS), trackers);
                b.end_table(t)
            })
            .collect();
        let devices = b.create_vector(&devices);
        let t = b.start_table();
        b.push_slot_always(slot(UPDATE_DEVICES), devices);
        let update = b.end_table(t);
        let t = b.start_table();
        b.push_slot_always(slot(HEADER_MESSAGE_TYPE), MESSAGE_DATA_FEED_UPDATE);
        b.push_slot_always(slot(HEADER_MESSAGE), update);
        let header = b.end_table(t);
        let headers = b.create_vector(&[header]);
        let t = b.start_table();
        b.push_slot_always(slot(BUNDLE_DATA_FEED_MSGS), headers);
        let bundle = b.end_table(t);
        b.finish_minimal(bundle);
        b.finished_data().to_vec()
    }

    #[test]
    fn counts_trackers_and_averages_batteries() {
        let msg = update(&[
            // The extension shares its device's battery.
            (Some(90), &[(true, STATUS_OK), (true, STATUS_OK)]),
            (Some(61), &[(true, STATUS_BUSY)]),
            // Gone: still part of the total, but its old battery level isn't.
            (Some(10), &[(true, TIMED_OUT)]),
            (Some(20), &[(true, DISCONNECTED)]),
            // A SteamVR controller.
            (Some(5), &[(false, STATUS_OK)]),
        ]);
        assert_eq!(parse(&msg), Some(Trackers { active: 3, total: 5, battery: Some(76) }));
    }

    #[test]
    fn battery_special_values() {
        let battery = |levels: &[Option<u8>]| {
            let devices: Vec<_> = levels.iter().map(|&l| (l, &[(true, STATUS_OK)][..])).collect();
            parse(&update(&devices)).unwrap().battery
        };
        assert_eq!(battery(&[Some(255)]), Some(0));
        assert_eq!(battery(&[Some(127)]), Some(100));
        assert_eq!(battery(&[Some(0), None]), None);
        assert_eq!(battery(&[Some(0), None, Some(80)]), Some(80));
        assert_eq!(parse(&update(&[])), Some(Trackers::default()));
    }

    /// What the server sends for a paired tracker that hasn't been switched on yet.
    #[test]
    fn skips_dangling_devices() {
        let on = (Some(80), &[(true, STATUS_OK)][..]);
        let mut msg = update(&[on, on]);
        let feed = Table::root(&msg).unwrap().tables(BUNDLE_DATA_FEED_MSGS).next().unwrap().table(HEADER_MESSAGE).unwrap();
        let at = feed.field(UPDATE_DEVICES).unwrap();
        let first = at + read_u32(&msg, at).unwrap() + 4;
        let past_end = (msg.len() - first) as u32;
        msg[first..first + 4].copy_from_slice(&past_end.to_le_bytes());
        assert_eq!(parse(&msg), Some(Trackers { active: 1, total: 1, battery: Some(80) }));
    }

    #[test]
    fn survives_garbage() {
        let msg = update(&[(Some(90), &[(true, STATUS_OK)])]);
        for len in 0..msg.len() {
            let _ = parse(&msg[..len]);
        }
        for i in 0..msg.len() {
            for byte in [0x00, 0x7F, 0x80, 0xFF] {
                let mut bad = msg.clone();
                bad[i] = byte;
                let _ = parse(&bad);
            }
        }
        // Our own request is a valid bundle, but not an update.
        assert!(Table::root(START_DATA_FEED).unwrap().tables(BUNDLE_DATA_FEED_MSGS).next().is_some());
        assert_eq!(parse(START_DATA_FEED), None);
    }

    /// Needs a running SlimeVR Server: `cargo test live_server -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_server() {
        spawn();
        for _ in 0..20 {
            std::thread::sleep(Duration::from_secs(1));
            println!("{:?}", trackers());
        }
    }
}
