use crate::{config, platform, singbox};

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sysinfo::{Networks, ProcessRefreshKind, ProcessesToUpdate, System};

#[derive(Clone, Debug, Default)]
pub struct TelemetryData {
    pub tunnel_running: bool,
    pub target_pids: Vec<u32>,
    pub endpoint: String,
    pub latency_ms: Option<u128>,
    pub download_rate: f64,
    pub upload_rate: f64,
}

pub struct TelemetryHandle {
    pub data: Arc<Mutex<TelemetryData>>,
    stop_flag: Arc<AtomicBool>,
}

impl Drop for TelemetryHandle {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
    }
}

pub fn spawn_worker(app_dir: PathBuf) -> TelemetryHandle {
    let data = Arc::new(Mutex::new(TelemetryData::default()));
    let stop_flag = Arc::new(AtomicBool::new(false));

    let shared = Arc::clone(&data);
    let stop = Arc::clone(&stop_flag);

    std::thread::Builder::new()
        .name("diverdown-telemetry".into())
        .spawn(move || worker_loop(app_dir, shared, stop))
        .expect("falha ao iniciar thread de telemetria");

    TelemetryHandle { data, stop_flag }
}

fn worker_loop(app_dir: PathBuf, shared: Arc<Mutex<TelemetryData>>, stop: Arc<AtomicBool>) {
    let mut networks = Networks::new_with_refreshed_list();
    let mut system = System::new();
    let mut previous: Option<(Instant, u64, u64)> = None;
    let mut cached_endpoint: Option<String> = None;
    let mut tick: u8 = 0;

    while !stop.load(Ordering::Relaxed) {
        let running = singbox::is_tunnel_running(&app_dir);

        let (configured_tun, configured_endpoint, configured_secret) =
            read_singbox_tun_info(&app_dir);

        if !running {
            previous = None;
            cached_endpoint = None;
            if let Ok(mut guard) = shared.lock() {
                guard.tunnel_running = false;
                guard.target_pids.clear();
                guard.latency_ms = None;
                guard.download_rate = 0.0;
                guard.upload_rate = 0.0;
                if guard.endpoint.is_empty() {
                    guard.endpoint = configured_endpoint.clone().unwrap_or_else(|| "—".into());
                }
            }
            sleep_interruptible(&stop, Duration::from_secs(2));
            continue;
        }

        // 1. Tráfego filtrado pela interface TUN configurada
        networks.refresh(true);
        let interface_counters =
            platform::tun_network_counters(configured_tun.as_deref()).or_else(|| {
                let counters = networks
                    .iter()
                    .filter(|(name, _)| {
                        configured_tun.as_deref().map_or_else(
                            || {
                                let lower = name.to_ascii_lowercase();
                                lower.contains("tun")
                                    || lower.contains("singbox")
                                    || lower.contains("sing-box")
                                    || lower.contains("wg")
                            },
                            |exact| name.as_str() == exact,
                        )
                    })
                    .fold((0u64, 0u64), |(rx, tx), (_, net)| {
                        (rx + net.received(), tx + net.transmitted())
                    });
                Some(counters)
            });
        let (received, transmitted) = interface_counters.unwrap_or((0, 0));

        let now = Instant::now();
        let (mut down_rate, mut up_rate) = (0.0, 0.0);
        if let Some((before, old_rx, old_tx)) = previous {
            let dt = now.duration_since(before).as_secs_f64();
            if dt > 0.0 {
                down_rate = received.saturating_sub(old_rx) as f64 / dt;
                up_rate = transmitted.saturating_sub(old_tx) as f64 / dt;
            }
        }
        previous = Some((now, received, transmitted));

        // 2. Busca leve de processos (sem ler CPU/memória/disco)
        system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing(),
        );
        let target_names = config::discord_process_names();
        let mut target_pids: Vec<u32> = system
            .processes()
            .iter()
            .filter(|(_, proc_info)| {
                let pname = proc_info.name().to_string_lossy();
                target_names.iter().any(|n| pname.eq_ignore_ascii_case(n))
            })
            .map(|(pid, _)| pid.as_u32())
            .collect();
        target_pids.sort_unstable();

        // 3. Endpoint e latência real (a cada ~6s para evitar tráfego desnecessário)
        let endpoint = cached_endpoint
            .get_or_insert_with(|| configured_endpoint.unwrap_or_else(|| "—".into()))
            .clone();

        let latency_ms = if tick.is_multiple_of(3) && endpoint != "—" {
            measure_endpoint_latency(&endpoint, configured_secret.as_deref())
        } else {
            shared.lock().ok().and_then(|g| g.latency_ms)
        };
        tick = tick.wrapping_add(1);

        if let Ok(mut guard) = shared.lock() {
            guard.tunnel_running = true;
            guard.target_pids = target_pids;
            guard.endpoint = endpoint;
            guard.latency_ms = latency_ms;
            guard.download_rate = guard.download_rate * 0.65 + down_rate * 0.35;
            guard.upload_rate = guard.upload_rate * 0.65 + up_rate * 0.35;
        }

        sleep_interruptible(&stop, Duration::from_secs(2));
    }
}

fn sleep_interruptible(stop: &AtomicBool, total: Duration) {
    let step = Duration::from_millis(200);
    let mut elapsed = Duration::ZERO;
    while elapsed < total && !stop.load(Ordering::Relaxed) {
        std::thread::sleep(step);
        elapsed += step;
    }
}

fn read_singbox_tun_info(app_dir: &Path) -> (Option<String>, Option<String>, Option<String>) {
    let Ok(text) = std::fs::read_to_string(singbox::config_path(app_dir)) else {
        return (None, None, None);
    };
    let Ok(json): Result<serde_json::Value, _> = serde_json::from_str(&text) else {
        return (None, None, None);
    };

    let tun_name = json["inbounds"]
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|i| i["type"].as_str() == Some("tun"))
                .and_then(|i| i["interface_name"].as_str())
        })
        .map(str::to_string);

    let peer = &json["endpoints"][0]["peers"][0];
    let endpoint = peer["address"].as_str().map(|addr| {
        if let Some(port) = peer["port"].as_u64() {
            format!("{addr}:{port}")
        } else {
            addr.to_string()
        }
    });
    let secret = json["experimental"]["clash_api"]["secret"]
        .as_str()
        .filter(|secret| !secret.is_empty())
        .map(str::to_string);

    (tun_name, endpoint, secret)
}

fn measure_endpoint_latency(_endpoint: &str, secret: Option<&str>) -> Option<u128> {
    let secret = secret?;
    let authorization = format!("Bearer {secret}");
    let response = ureq::get(
        "http://127.0.0.1:19090/proxies/vpn/delay?url=https://discord.com/api/v10/gateway&timeout=2500",
    )
    .header("Authorization", authorization.as_str())
    .call()
    .ok()?;
    let body = response.into_body().read_to_string().ok()?;
    let json: serde_json::Value = serde_json::from_str(&body).ok()?;
    json.get("delay")?.as_u64().map(u128::from)
}
