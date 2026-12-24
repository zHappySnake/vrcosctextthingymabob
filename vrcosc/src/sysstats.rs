//! System stats (CPU, RAM, GPU, ...) sampled once a second on a background thread.
//! `template::lookup` reads the latest snapshot, so rendering never blocks on the OS.

use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use sysinfo::{Components, CpuRefreshKind, Gpus, MemoryRefreshKind, RefreshKind, System};

const INTERVAL: Duration = Duration::from_secs(1);

#[derive(Clone, Default)]
pub struct Snapshot {
    pub ready: bool,
    /// The OS refused to give us stats at all; every stat shows N/A.
    pub unavailable: bool,
    pub cpu_usage: f32,
    pub cpu_name: String,
    pub cpu_temp: Option<f32>,
    pub ram_total: u64,
    pub ram_used: u64,
    pub ram_available: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    pub uptime: Option<u64>,
    pub gpu: Option<GpuStats>,
}

#[derive(Clone, Default)]
pub struct GpuStats {
    pub name: String,
    pub usage: Option<f32>,
    pub vram_total: Option<u64>,
    pub vram_used: Option<u64>,
}

static SNAPSHOT: OnceLock<Mutex<Snapshot>> = OnceLock::new();

fn cell() -> &'static Mutex<Snapshot> {
    SNAPSHOT.get_or_init(|| {
        std::thread::Builder::new()
            .name("sysstats".into())
            .spawn(run)
            .expect("spawn sysstats thread");
        Mutex::new(Snapshot::default())
    })
}

/// Start sampling early so values are ready by the first render.
pub fn start() {
    cell();
}

/// Latest sample. `ready` is false until the first full sample (about one second).
pub fn snapshot() -> Snapshot {
    cell().lock().unwrap().clone()
}

fn run() {
    let mut sys = match System::new_with_specifics(
        RefreshKind::nothing()
            .with_cpu(CpuRefreshKind::everything())
            .with_memory(MemoryRefreshKind::everything()),
    ) {
        Ok(sys) => sys,
        Err(_) => {
            cell().lock().unwrap().unavailable = true;
            return;
        }
    };
    let mut components = Components::new_with_refreshed_list().ok();
    let mut gpus = Gpus::new_with_refreshed_list().ok();
    let cpu_name = sys.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default();

    loop {
        // CPU usage is the delta between two refreshes, so sleep first.
        std::thread::sleep(INTERVAL.max(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL));
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        if let Some(c) = components.as_mut() {
            c.refresh(false);
        }
        if let Some(g) = gpus.as_mut() {
            g.refresh(false);
        }

        let snap = Snapshot {
            ready: true,
            unavailable: false,
            cpu_usage: sys.global_cpu_usage(),
            cpu_name: cpu_name.clone(),
            cpu_temp: components.as_ref().and_then(cpu_temp),
            ram_total: sys.total_memory(),
            ram_used: sys.used_memory(),
            ram_available: sys.available_memory(),
            swap_total: sys.total_swap(),
            swap_used: sys.used_swap(),
            uptime: System::uptime().ok(),
            gpu: gpus.as_ref().and_then(|g| main_gpu(g)),
        };
        *cell().lock().unwrap() = snap;
    }
}

/// The GPU with the most VRAM, which is the discrete card on hybrid systems.
fn main_gpu(gpus: &Gpus) -> Option<GpuStats> {
    let gpu = gpus.iter().max_by_key(|g| g.total_memory().unwrap_or(0))?;
    Some(GpuStats {
        name: gpu.model().unwrap_or("GPU").to_string(),
        usage: gpu.usage(),
        vram_total: gpu.total_memory(),
        vram_used: gpu.used_memory(),
    })
}

/// Best-effort CPU package temperature from the sensor labels the common drivers use.
fn cpu_temp(components: &Components) -> Option<f32> {
    const LABELS: &[&str] = &["Tctl", "Tdie", "Package id 0", "CPU", "cpu_thermal", "k10temp", "coretemp"];
    LABELS.iter().find_map(|want| {
        components
            .iter()
            .find(|c| c.label().contains(want))
            .and_then(|c| c.temperature())
            .filter(|t| t.is_finite() && *t > 0.0)
    })
}
