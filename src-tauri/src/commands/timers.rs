// Read-only list of the systemd timers: when each one runs next, when it ran
// last, what it launches and how often. Enabling or disabling one goes through
// commands::privileged like any other unit.

use serde::Serialize;

use super::{parse_duration_ms, run_ctl, Scope};

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TimerInfo {
    pub name: String,
    pub description: String,
    // The service the timer launches.
    pub unit: String,
    pub active: String,
    // Unit file state: enabled | disabled | static | ... ("" if unknown).
    pub enabled: String,
    pub next_unix: Option<i64>,
    pub last_unix: Option<i64>,
    // The schedule as systemd normalizes it, e.g. "*-*-* 06,18:00:00".
    pub schedule: String,
    // calendar | interval | boot | unknown
    pub kind: String,
    // Seconds between runs, when the schedule says so.
    pub period_secs: Option<f64>,
    pub scope: Scope,
}

// "@1792071017" -> 1792071017; empty or zero means "never".
fn epoch(value: &str) -> Option<i64> {
    value.strip_prefix('@')?.parse().ok().filter(|v: &i64| *v > 0)
}

// "{ OnCalendar=*-*-* 06,18:00:00 ; next_elapse=@1792064747 }" -> the part
// after the first "=" up to the ";".
fn trigger_of(value: &str) -> (&str, &str) {
    let inner = value.trim().trim_start_matches('{').trim_end_matches('}');
    let spec = inner.split(';').next().unwrap_or("").trim();
    spec.split_once('=').unwrap_or(("", spec))
}

// Seconds between runs of a normalized OnCalendar expression
// ("[Weekday] YYYY-MM-DD HH:MM:SS"). None when it cannot be told.
fn calendar_period_secs(spec: &str) -> Option<f64> {
    let parts: Vec<&str> = spec.split_whitespace().collect();
    let time = *parts.last()?;
    let weekday = parts.first().filter(|p| p.chars().next().map(|c| c.is_ascii_alphabetic()).unwrap_or(false));
    let day = parts.iter().find(|p| p.contains('-')).and_then(|d| d.split('-').nth(2)).unwrap_or("*");

    if let Some(days) = weekday {
        // "Sun" weekly; "Mon,Fri" twice a week; "Mon..Fri" every weekday.
        return Some(if days.contains("..") { 86_400.0 } else { 604_800.0 / (days.matches(',').count() + 1) as f64 });
    }
    if day != "*" {
        return Some(2_592_000.0);
    }

    let mut fields = time.split(':');
    let (hour, minute) = (fields.next()?, fields.next().unwrap_or("0"));
    let step = |field: &str, unit: f64| field.split_once('/').and_then(|(_, n)| n.parse::<f64>().ok()).map(|n| n * unit);
    Some(if hour == "*" {
        step(minute, 60.0).unwrap_or(if minute == "*" { 60.0 } else { 3_600.0 })
    } else if let Some(every) = step(hour, 3_600.0) {
        every
    } else if hour.contains("..") {
        3_600.0
    } else if hour.contains(',') {
        86_400.0 / (hour.matches(',').count() + 1) as f64
    } else {
        86_400.0
    })
}

fn read_scope(scope: Scope) -> Vec<TimerInfo> {
    let listing = run_ctl(scope, &["list-units", "--type=timer", "--all", "--no-legend", "--no-pager", "--plain"]);
    let mut names: Vec<String> = listing.lines().filter_map(|l| l.split_whitespace().find(|p| *p != "●")).filter(|n| n.ends_with(".timer")).map(str::to_string).collect();
    // A timer that is stopped and disabled is unloaded and missing from the
    // listing, but it is still installed and can be switched on again.
    let installed = run_ctl(scope, &["list-unit-files", "--type=timer", "--no-legend", "--no-pager"]);
    for line in installed.lines() {
        let mut parts = line.split_whitespace();
        if let (Some(name), Some(state)) = (parts.next(), parts.next()) {
            if name.ends_with(".timer") && !name.contains("@.") && state != "alias" && !names.iter().any(|n| n == name) {
                names.push(name.to_string());
            }
        }
    }
    if names.is_empty() {
        return vec![];
    }
    let mut args = vec!["show", "--timestamp=unix", "--no-pager"];
    for property in ["Id", "Description", "Unit", "ActiveState", "UnitFileState", "NextElapseUSecRealtime", "LastTriggerUSec", "TimersCalendar", "TimersMonotonic"] {
        args.extend(["-p", property]);
    }
    args.push("--");
    args.extend(names.iter().map(String::as_str));

    let mut out: Vec<TimerInfo> = Vec::new();
    for block in run_ctl(scope, &args).split("\n\n") {
        let mut t = TimerInfo { kind: "unknown".into(), scope, ..Default::default() };
        // Several monotonic triggers come as several lines; the interval one
        // (OnUnitActive/OnUnitInactive) is what tells how often it runs.
        let mut monotonic: Vec<(String, String)> = Vec::new();
        for line in block.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            match key {
                "Id" => t.name = value.to_string(),
                "Description" => t.description = value.to_string(),
                "Unit" => t.unit = value.to_string(),
                "ActiveState" => t.active = value.to_string(),
                "UnitFileState" => t.enabled = value.to_string(),
                "NextElapseUSecRealtime" => t.next_unix = epoch(value),
                "LastTriggerUSec" => t.last_unix = epoch(value),
                "TimersCalendar" if t.kind == "unknown" => {
                    let (_, spec) = trigger_of(value);
                    t.schedule = spec.to_string();
                    t.kind = "calendar".into();
                    t.period_secs = calendar_period_secs(spec);
                }
                "TimersMonotonic" => {
                    let (base, spec) = trigger_of(value);
                    monotonic.push((base.to_string(), spec.to_string()));
                }
                _ => {}
            }
        }
        if t.kind == "unknown" && !monotonic.is_empty() {
            match monotonic.iter().find(|(base, _)| base.starts_with("OnUnitActive") || base.starts_with("OnUnitInactive")) {
                Some((base, spec)) => {
                    t.kind = "interval".into();
                    t.schedule = format!("{base}={spec}");
                    t.period_secs = Some(parse_duration_ms(spec) / 1000.0).filter(|s| *s > 0.0);
                }
                None => {
                    t.kind = "boot".into();
                    t.schedule = format!("{}={}", monotonic[0].0, monotonic[0].1);
                }
            }
        }
        if !t.name.is_empty() {
            out.push(t);
        }
    }
    out
}

// The system's timers and the user's own, soonest first.
fn read_timers() -> Vec<TimerInfo> {
    let mut all = read_scope(Scope::System);
    all.extend(read_scope(Scope::User));
    all.sort_by_key(|t| t.next_unix.unwrap_or(i64::MAX));
    all
}

#[tauri::command]
pub async fn list_timers() -> Result<Vec<TimerInfo>, String> {
    tauri::async_runtime::spawn_blocking(read_timers).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_period_of_calendar_schedules() {
        let period = |s| calendar_period_secs(s).unwrap();
        assert_eq!(period("*-*-* 00:00:00"), 86_400.0);
        assert_eq!(period("*-*-* 06,18:00:00"), 43_200.0);
        assert_eq!(period("*-*-* *:00:00"), 3_600.0);
        assert_eq!(period("*-*-* 07..23:30:00"), 3_600.0);
        assert_eq!(period("*-*-* *:0/15:00"), 900.0);
        assert_eq!(period("*-*-* 0/6:00:00"), 21_600.0);
        assert_eq!(period("Sun *-*-* 03:10:00"), 604_800.0);
        assert_eq!(period("Mon,Fri *-*-* 03:10:00"), 302_400.0);
        assert_eq!(period("*-*-01 00:00:00"), 2_592_000.0);
    }

    #[test]
    fn reads_a_trigger() {
        assert_eq!(trigger_of("{ OnCalendar=*-*-* 06:00:00 ; next_elapse=@1792123200 }"), ("OnCalendar", "*-*-* 06:00:00"));
        assert_eq!(trigger_of("{ OnUnitActiveUSec=1d ; next_elapse=1d 15min }"), ("OnUnitActiveUSec", "1d"));
    }
}
