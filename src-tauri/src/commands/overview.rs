// Everything the Overview shows, measured on the running system: service
// counts, why each failed service failed, how the last boot split its time
// and which services were slowest to start. Read-only; needs no privileges.

use serde::Serialize;
use std::collections::HashMap;
use super::{parse_duration_ms, run, run_ctl, Scope};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedService {
    pub name: String,
    pub description: String,
    // What systemd reports about the last run: "exit-code", "timeout"...
    pub result: String,
    pub exit_status: String,
    pub scope: Scope,
}

#[derive(Serialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BootPart {
    // firmware | loader | kernel | initrd | userspace
    pub kind: String,
    pub ms: f64,
}

#[derive(Serialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BootTime {
    pub total_ms: f64,
    pub parts: Vec<BootPart>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlowService {
    pub name: String,
    pub time_ms: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub active: usize,
    pub inactive: usize,
    pub failed: usize,
    pub enabled: usize,
    pub failed_services: Vec<FailedService>,
    // None while the system is still booting or when systemd-analyze fails.
    pub boot: Option<BootTime>,
    pub slowest: Vec<SlowService>,
}

struct Unit {
    name: String,
    active: String,
    description: String,
    scope: Scope,
}

// UNIT LOAD ACTIVE SUB DESCRIPTION; units systemd only knows by reference
// (load "not-found") are not services of this machine and are skipped.
fn read_units(scope: Scope) -> Vec<Unit> {
    let listing = run_ctl(scope, &["list-units", "--type=service", "--all", "--no-legend", "--no-pager", "--plain"]);
    listing
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace().filter(|p| *p != "●");
            let (name, load, active, _sub) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
            (load != "not-found").then(|| Unit { name: name.to_string(), active: active.to_string(), description: parts.collect::<Vec<_>>().join(" "), scope })
        })
        .collect()
}

// Service unit files switched on for boot; templates (foo@.service) are not
// services by themselves and are not counted.
fn count_enabled(scope: Scope) -> usize {
    run_ctl(scope, &["list-unit-files", "--type=service", "--no-legend", "--no-pager"])
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            Some((parts.next()?, parts.next()?))
        })
        .filter(|(name, state)| *state == "enabled" && !name.ends_with("@.service"))
        .count()
}

fn failed_services(units: &[Unit]) -> Vec<FailedService> {
    let mut out = Vec::new();
    for scope in [Scope::System, Scope::User] {
        let failed: Vec<&Unit> = units.iter().filter(|u| u.scope == scope && u.active == "failed").collect();
        if failed.is_empty() {
            continue;
        }
        let mut args = vec!["show", "-p", "Id", "-p", "Result", "-p", "ExecMainStatus", "--"];
        args.extend(failed.iter().map(|u| u.name.as_str()));
        let mut reasons: HashMap<String, (String, String)> = HashMap::new();
        for block in run_ctl(scope, &args).split("\n\n") {
            let (mut id, mut result, mut status) = (String::new(), String::new(), String::new());
            for line in block.lines() {
                match line.split_once('=') {
                    Some(("Id", v)) => id = v.to_string(),
                    Some(("Result", v)) => result = v.to_string(),
                    Some(("ExecMainStatus", v)) => status = v.to_string(),
                    _ => {}
                }
            }
            if !id.is_empty() {
                reasons.insert(id, (result, status));
            }
        }
        out.extend(failed.into_iter().map(|u| {
            let (result, exit_status) = reasons.get(&u.name).cloned().unwrap_or_default();
            FailedService { name: u.name.clone(), description: u.description.clone(), result, exit_status, scope }
        }));
    }
    out
}

// "Startup finished in 4.2s (firmware) + 2s (loader) + 1.5s (kernel) + 1min 3.2s (userspace) = 1min 10.9s"
pub(crate) fn parse_startup(line: &str) -> Option<BootTime> {
    let line = line.trim().trim_end_matches('.');
    let (parts, total) = line.trim_start_matches("Startup finished in").split_once('=')?;
    let parts = parts
        .split('+')
        .filter_map(|part| {
            let (duration, kind) = part.trim().rsplit_once('(')?;
            Some(BootPart { kind: kind.trim_end_matches(')').trim().to_string(), ms: parse_duration_ms(duration) })
        })
        .filter(|p| ["firmware", "loader", "kernel", "initrd", "userspace"].contains(&p.kind.as_str()))
        .collect();
    Some(BootTime { total_ms: parse_duration_ms(total), parts })
}

pub(crate) fn read_boot_time() -> Option<BootTime> {
    let out = run("systemd-analyze", &["time", "--no-pager"]);
    parse_startup(out.lines().find(|l| l.starts_with("Startup finished in"))?)
}

// `blame` lists every unit, slowest first; only services are something the
// user can act on.
fn slowest_services(count: usize) -> Vec<SlowService> {
    run("systemd-analyze", &["blame", "--no-pager"])
        .lines()
        .filter_map(|line| {
            let (duration, name) = line.trim().rsplit_once(char::is_whitespace)?;
            name.ends_with(".service").then(|| SlowService { name: name.to_string(), time_ms: parse_duration_ms(duration) })
        })
        .take(count)
        .collect()
}

fn measure() -> Overview {
    // The system's services and the user's own: both are services of this machine.
    let mut units = read_units(Scope::System);
    units.extend(read_units(Scope::User));
    let count = |state: &str| units.iter().filter(|u| u.active == state).count();
    Overview {
        active: count("active"),
        inactive: count("inactive"),
        failed: count("failed"),
        enabled: count_enabled(Scope::System) + count_enabled(Scope::User),
        failed_services: failed_services(&units),
        boot: read_boot_time(),
        slowest: slowest_services(3),
    }
}

#[tauri::command]
pub async fn get_overview() -> Result<Overview, String> {
    tauri::async_runtime::spawn_blocking(measure).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_systemd_durations() {
        assert_eq!(parse_duration_ms("850ms"), 850.0);
        assert_eq!(parse_duration_ms("4.5s"), 4500.0);
        assert_eq!(parse_duration_ms("1min 3.2s"), 63_200.0);
        assert_eq!(parse_duration_ms("500us"), 0.5);
        assert_eq!(parse_duration_ms("0"), 0.0);
    }

    #[test]
    fn parses_startup_line() {
        let t = parse_startup("Startup finished in 1.126s (kernel) + 2.460s (initrd) + 3.976s (userspace) = 7.563s ").unwrap();
        assert_eq!(t.total_ms, 7563.0);
        assert_eq!(t.parts.iter().map(|p| (p.kind.as_str(), p.ms)).collect::<Vec<_>>(), [("kernel", 1126.0), ("initrd", 2460.0), ("userspace", 3976.0)]);
        let t = parse_startup("Startup finished in 4.2s (firmware) + 2s (loader) + 1.5s (kernel) + 1min 3.2s (userspace) = 1min 10.9s").unwrap();
        assert_eq!((t.total_ms, t.parts.len()), (70_900.0, 4));
    }
}
