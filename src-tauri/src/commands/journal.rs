// A count of what the system logged as an error in the last day, and which
// programs wrote most of it. Reads the journal as the current user: entries
// the user is not allowed to read (outside the adm / systemd-journal groups)
// are simply absent.

use serde::Serialize;
use std::collections::HashMap;

use super::run;

// More than this is cut off, and the answer says so.
const MAX_ENTRIES: usize = 5000;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorSource {
    pub source: String,
    pub count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalErrors {
    pub total: usize,
    // True when there were more entries than were counted.
    pub capped: bool,
    pub top: Vec<ErrorSource>,
}

fn summarize(lines: &str) -> JournalErrors {
    let mut by_source: HashMap<String, usize> = HashMap::new();
    let mut total = 0;
    for line in lines.lines() {
        let Ok(entry) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        let text = |key: &str| entry.get(key).and_then(|v| v.as_str()).map(str::to_string);
        let source = text("_SYSTEMD_UNIT").or_else(|| text("SYSLOG_IDENTIFIER")).unwrap_or_else(|| "?".into());
        *by_source.entry(source).or_default() += 1;
        total += 1;
    }
    let mut top: Vec<ErrorSource> = by_source.into_iter().map(|(source, count)| ErrorSource { source, count }).collect();
    top.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.source.cmp(&b.source)));
    top.truncate(5);
    JournalErrors { total, capped: total >= MAX_ENTRIES, top }
}

#[tauri::command]
pub async fn get_journal_errors() -> Result<JournalErrors, String> {
    tauri::async_runtime::spawn_blocking(|| {
        // Priority 3 and more severe: err, crit, alert, emerg.
        summarize(&run("journalctl", &["-p", "3", "--since=-24h", "--no-pager", "-q", "-o", "json", "-n", &MAX_ENTRIES.to_string()]))
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_errors_by_source() {
        let lines = r#"{"_SYSTEMD_UNIT":"cups.service","MESSAGE":"a"}
{"SYSLOG_IDENTIFIER":"kernel","MESSAGE":"b"}
{"_SYSTEMD_UNIT":"cups.service","MESSAGE":"c"}
not json"#;
        let s = summarize(lines);
        assert_eq!(s.total, 3);
        assert_eq!((s.top[0].source.as_str(), s.top[0].count), ("cups.service", 2));
        assert!(!s.capped);
    }
}
