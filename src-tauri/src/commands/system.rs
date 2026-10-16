// The machine the services run on: distribution, kernel, uptime, CPU and
// memory. Everything is read from /proc and /etc, measured now.

use serde::Serialize;
use std::time::Duration;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub distro: String,
    pub kernel: String,
    pub uptime_secs: u64,
    pub mem_total: u64,
    pub mem_available: u64,
    pub swap_total: u64,
    pub swap_free: u64,
    pub cpu_model: String,
    pub cpu_threads: usize,
    // Share of CPU time spent working during a short sample; None if unreadable.
    pub cpu_usage: Option<f64>,
}

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

// "MemTotal:       8123456 kB" -> bytes.
fn meminfo(text: &str, key: &str) -> u64 {
    text.lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))
        .and_then(|rest| rest.split_whitespace().next()?.parse::<u64>().ok())
        .map(|kb| kb * 1024)
        .unwrap_or(0)
}

fn distro() -> String {
    read("/etc/os-release")
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .map(|v| v.trim_matches('"').to_string())
        .unwrap_or_default()
}

// (idle, total) jiffies from the first line of /proc/stat.
fn cpu_times() -> Option<(u64, u64)> {
    let stat = read("/proc/stat");
    let fields: Vec<u64> = stat.lines().next()?.split_whitespace().skip(1).filter_map(|v| v.parse().ok()).collect();
    // user nice system idle iowait irq softirq steal
    (fields.len() >= 8).then(|| (fields[3] + fields[4], fields[..8].iter().sum()))
}

fn cpu_usage() -> Option<f64> {
    let (idle_a, total_a) = cpu_times()?;
    std::thread::sleep(Duration::from_millis(250));
    let (idle_b, total_b) = cpu_times()?;
    let total = total_b.checked_sub(total_a).filter(|t| *t > 0)?;
    Some((1.0 - idle_b.saturating_sub(idle_a) as f64 / total as f64) * 100.0)
}

fn measure() -> SystemInfo {
    let mem = read("/proc/meminfo");
    let cpuinfo = read("/proc/cpuinfo");
    SystemInfo {
        distro: distro(),
        kernel: read("/proc/sys/kernel/osrelease").trim().to_string(),
        uptime_secs: read("/proc/uptime").split_whitespace().next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) as u64,
        mem_total: meminfo(&mem, "MemTotal"),
        mem_available: meminfo(&mem, "MemAvailable"),
        swap_total: meminfo(&mem, "SwapTotal"),
        swap_free: meminfo(&mem, "SwapFree"),
        cpu_model: cpuinfo.lines().find_map(|l| l.strip_prefix("model name")?.split_once(':')).map(|(_, v)| v.trim().to_string()).unwrap_or_default(),
        cpu_threads: cpuinfo.lines().filter(|l| l.starts_with("processor")).count(),
        cpu_usage: cpu_usage(),
    }
}

#[tauri::command]
pub async fn get_system_info() -> Result<SystemInfo, String> {
    tauri::async_runtime::spawn_blocking(measure).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_meminfo_in_bytes() {
        let text = "MemTotal:       8123456 kB\nMemAvailable:   4000000 kB\nSwapTotal:      0 kB\n";
        assert_eq!(meminfo(text, "MemTotal"), 8_123_456 * 1024);
        assert_eq!(meminfo(text, "MemAvailable"), 4_000_000 * 1024);
        assert_eq!(meminfo(text, "SwapFree"), 0);
    }
}
