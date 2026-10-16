// The last boot taken apart: how its time split into phases, which units were
// slowest to start, and the chain of units that really decided how long it
// took. Everything comes from `systemd-analyze`, for the boot that is running.

use serde::Serialize;

use super::overview::{parse_startup, read_boot_time, BootPart, BootTime};
use super::{parse_duration_ms, run};

const SLOWEST: usize = 15;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlowUnit {
    pub name: String,
    pub time_ms: f64,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChainStep {
    pub name: String,
    // When the unit became active, counted from the start of userspace.
    pub at_ms: f64,
    // How long the unit itself took to start, if systemd measured it.
    pub took_ms: Option<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootAnalysis {
    // None while the system is still booting or when systemd-analyze fails.
    pub time: Option<BootTime>,
    pub slowest: Vec<SlowUnit>,
    pub chain: Vec<ChainStep>,
}

// Slowest first. Devices are left out: their time is the hardware answering,
// not something that can be acted on.
fn slowest_units() -> Vec<SlowUnit> {
    run("systemd-analyze", &["blame", "--no-pager"])
        .lines()
        .filter_map(|line| {
            let (duration, name) = line.trim().rsplit_once(char::is_whitespace)?;
            (!name.ends_with(".device")).then(|| SlowUnit { name: name.to_string(), time_ms: parse_duration_ms(duration) })
        })
        .take(SLOWEST)
        .collect()
}

// "  `-exim4.service @3.589s +381ms" -> exim4.service, at 3589 ms, took 381 ms.
fn parse_chain_line(line: &str) -> Option<ChainStep> {
    let line = line.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '`' | '|' | '-' | '└' | '─' | '│' | '├'));
    let (name, rest) = line.split_once(" @")?;
    let (at, took) = match rest.split_once(" +") {
        Some((at, took)) => (at, Some(parse_duration_ms(took)).filter(|ms| *ms > 0.0)),
        None => (rest, None),
    };
    Some(ChainStep { name: name.trim().to_string(), at_ms: parse_duration_ms(at), took_ms: took })
}

// The chain is printed from the end of the boot back to its start; it is
// returned in the order things happened.
fn critical_chain() -> Vec<ChainStep> {
    let mut steps: Vec<ChainStep> = run("systemd-analyze", &["critical-chain", "--no-pager"]).lines().filter_map(parse_chain_line).collect();
    steps.reverse();
    steps
}

// How long one boot took, as systemd logged it when that boot finished.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootRecord {
    pub at_unix: i64,
    pub total_ms: f64,
    pub parts: Vec<BootPart>,
    // The boot that is running now.
    pub current: bool,
}

const HISTORY: usize = 30;

// systemd writes "Startup finished in ..." to the journal at the end of every
// boot, so the journal itself is the history: no record of our own is needed.
// It reaches back as far as the journal keeps boots (a journal that is not
// persistent only has the current one).
fn parse_record(line: &str, current_id: &str) -> Option<BootRecord> {
    let entry: serde_json::Value = serde_json::from_str(line).ok()?;
    let text = |key: &str| entry.get(key).and_then(|v| v.as_str());
    let time = parse_startup(text("MESSAGE")?)?;
    Some(BootRecord {
        at_unix: text("__REALTIME_TIMESTAMP")?.parse::<i64>().ok()? / 1_000_000,
        total_ms: time.total_ms,
        parts: time.parts,
        current: text("_BOOT_ID") == Some(current_id),
    })
}

fn boot_records() -> Vec<BootRecord> {
    let current_id = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default().trim().replace('-', "");
    let mut records: Vec<BootRecord> = run("journalctl", &["_PID=1", "-g", "Startup finished in", "-o", "json", "--no-pager", "-q"])
        .lines()
        .filter_map(|line| parse_record(line, &current_id))
        .collect();
    records.sort_by_key(|r| r.at_unix);
    let excess = records.len().saturating_sub(HISTORY);
    records.drain(..excess);
    records
}

#[tauri::command]
pub async fn boot_history() -> Result<Vec<BootRecord>, String> {
    tauri::async_runtime::spawn_blocking(boot_records).await.map_err(|e| e.to_string())
}

fn measure() -> BootAnalysis {
    BootAnalysis { time: read_boot_time(), slowest: slowest_units(), chain: critical_chain() }
}

#[tauri::command]
pub async fn boot_analysis() -> Result<BootAnalysis, String> {
    tauri::async_runtime::spawn_blocking(measure).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_boot_from_the_journal() {
        let line = r#"{"__REALTIME_TIMESTAMP":"1792067634000000","_BOOT_ID":"b079fa28d68c45d2ab6ecc91d7fbc706","MESSAGE":"Startup finished in 1.119s (kernel) + 2.393s (initrd) + 3.971s (userspace) = 7.484s."}"#;
        let record = parse_record(line, "b079fa28d68c45d2ab6ecc91d7fbc706").unwrap();
        assert_eq!((record.at_unix, record.total_ms, record.current), (1_792_067_634, 7484.0, true));
        assert!(!parse_record(line, "other").unwrap().current);
        assert!(parse_record(r#"{"MESSAGE":"something else"}"#, "x").is_none());
    }

    #[test]
    fn reads_the_critical_chain() {
        assert_eq!(
            parse_chain_line("  `-exim4.service @3.589s +381ms"),
            Some(ChainStep { name: "exim4.service".into(), at_ms: 3589.0, took_ms: Some(381.0) })
        );
        assert_eq!(parse_chain_line("graphical.target @3.971s"), Some(ChainStep { name: "graphical.target".into(), at_ms: 3971.0, took_ms: None }));
        assert_eq!(parse_chain_line("The time when unit became active or started is printed after the \"@\" character."), None);
        assert_eq!(parse_chain_line("      └─sysinit.target @1min 3.2s +10ms").unwrap().at_ms, 63_200.0);
    }
}
