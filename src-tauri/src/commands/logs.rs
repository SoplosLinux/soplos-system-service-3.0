// The journal of one service or of the whole system, and saving what is shown to a file the user
// picks. Reading needs no privileges: entries the user may not read (outside
// the adm / systemd-journal groups) are simply absent from journalctl's answer.

use serde::{Deserialize, Serialize};
use tauri_plugin_dialog::DialogExt;

use super::{run, Scope};
use super::services::valid_unit;

// Lines returned, and lines fetched when a text filter will thin them out.
const SHOWN: usize = 1000;
const FETCHED_FOR_FILTER: usize = 5000;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogQuery {
    // None or empty: the whole system.
    pub unit: Option<String>,
    // 0 (emerg) .. 7 (debug): this priority and anything more severe.
    pub priority: u8,
    // boot | day | week
    pub range: String,
    pub text: Option<String>,
    // The system's journal or the user's own.
    #[serde(default)]
    pub scope: Scope,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LogLine {
    pub ts_ms: i64,
    pub priority: u8,
    pub source: String,
    pub message: String,
}

fn parse_line(raw: &str) -> Option<LogLine> {
    let entry: serde_json::Value = serde_json::from_str(raw).ok()?;
    let text = |key: &str| entry.get(key).and_then(|v| v.as_str()).map(str::to_string);
    // The source as journalctl's short format shows it: "cupsd[1284]".
    let source = match (text("SYSLOG_IDENTIFIER"), text("_PID")) {
        (Some(name), Some(pid)) => format!("{name}[{pid}]"),
        (Some(name), None) => name,
        _ => text("_SYSTEMD_UNIT").unwrap_or_default(),
    };
    Some(LogLine {
        ts_ms: text("__REALTIME_TIMESTAMP")?.parse::<i64>().ok()? / 1000,
        priority: text("PRIORITY").and_then(|p| p.parse().ok()).unwrap_or(6),
        source,
        // Binary messages arrive as a byte array instead of a string.
        message: entry.get("MESSAGE").map(super::message_text).unwrap_or_default(),
    })
}

fn read_logs(query: LogQuery) -> Result<Vec<LogLine>, String> {
    // "cups" means "cups.service", as in journalctl itself.
    let unit = query.unit.as_deref().map(str::trim).filter(|u| !u.is_empty()).map(|u| if u.contains('.') { u.to_string() } else { format!("{u}.service") });
    if unit.as_deref().is_some_and(|u| !valid_unit(u)) {
        return Err("Invalid unit name".into());
    }
    let needle = query.text.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(str::to_lowercase);
    let fetched = if needle.is_some() { FETCHED_FOR_FILTER } else { SHOWN };

    let mut args = vec!["-o".to_string(), "json".into(), "--no-pager".into(), "-q".into(), "-p".into(), query.priority.min(7).to_string(), "-n".into(), fetched.to_string()];
    if let Some(unit) = unit {
        args.extend(["-u".to_string(), unit]);
    }
    if query.scope == Scope::User {
        args.insert(0, "--user".to_string());
    }
    match query.range.as_str() {
        "boot" => args.push("-b".into()),
        "week" => args.push("--since=-7d".into()),
        _ => args.push("--since=-24h".into()),
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();

    let mut lines: Vec<LogLine> = run("journalctl", &args).lines().filter_map(parse_line).collect();
    // The text filter is a plain case-insensitive search, not journalctl's
    // regular expression, so typing "(" or "[" never breaks it.
    if let Some(needle) = needle {
        lines.retain(|l| l.message.to_lowercase().contains(&needle) || l.source.to_lowercase().contains(&needle));
        let excess = lines.len().saturating_sub(SHOWN);
        lines.drain(..excess);
    }
    Ok(lines)
}

#[tauri::command]
pub async fn query_logs(query: LogQuery) -> Result<Vec<LogLine>, String> {
    tauri::async_runtime::spawn_blocking(move || read_logs(query)).await.map_err(|e| e.to_string())?
}

/// Asks the user where to save the log and writes it there. The location
/// comes from the system's own save dialog, never from the interface, so the
/// page cannot choose a path to overwrite. Returns false if the dialog was
/// dismissed.
#[tauri::command]
pub async fn export_log(app: tauri::AppHandle, contents: String, file_name: String) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = app.dialog().file().set_file_name(file_name).add_filter("Log", &["log", "txt"]).blocking_save_file() else {
            return Ok(false);
        };
        let path = path.into_path().map_err(|e| e.to_string())?;
        std::fs::write(path, contents).map(|_| true).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_journal_entry() {
        let raw = r#"{"__REALTIME_TIMESTAMP":"1792067634123456","PRIORITY":"4","SYSLOG_IDENTIFIER":"cupsd","_PID":"1284","MESSAGE":"Unable to open socket"}"#;
        assert_eq!(parse_line(raw), Some(LogLine { ts_ms: 1_792_067_634_123, priority: 4, source: "cupsd[1284]".into(), message: "Unable to open socket".into() }));
    }

    #[test]
    fn decodes_binary_messages() {
        let raw = r#"{"__REALTIME_TIMESTAMP":"1000000","MESSAGE":[104,105,255]}"#;
        assert_eq!(parse_line(raw).unwrap().message, "hi\u{fffd}");
    }
}
