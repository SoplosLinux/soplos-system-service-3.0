// The record of every change made through the app: what was done to which
// unit, who it belongs to (system or user), and how it ended, including the
// attempts the user cancelled. Kept in the user's own data directory. A failure
// to write the record never stops the change itself.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use super::privileged::Action;
use super::Scope;

const MAX_ENTRIES: usize = 500;

// Several commands can finish at the same time; the file is rewritten whole.
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct HistoryStep {
    pub unit: String,
    pub action: Action,
    pub scope: Scope,
    pub ok: bool,
    // systemctl's reason when it failed.
    pub message: String,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: u64,
    pub at_unix: i64,
    // services | timers | optimization | undo
    pub source: String,
    pub steps: Vec<HistoryStep>,
    // ok | partial | failed | cancelled
    pub result: String,
    #[serde(default)]
    pub undone: bool,
    // The entry this one reverted, if it is an undo.
    #[serde(default)]
    pub undoes: Option<u64>,
}

fn file() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))?;
    Some(base.join("soplos-system-service/history.json"))
}

fn read_all() -> Vec<HistoryEntry> {
    file().and_then(|path| std::fs::read_to_string(path).ok()).and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

fn write_all(all: &[HistoryEntry]) {
    let Some(path) = file() else { return };
    let Ok(json) = serde_json::to_vec(all) else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Written beside the file and renamed, so a crash never leaves it half written.
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, json).is_ok() {
        let _ = std::fs::rename(tmp, path);
    }
}

fn result_of(steps: &[HistoryStep], cancelled: bool) -> &'static str {
    if cancelled {
        "cancelled"
    } else if steps.iter().all(|s| s.ok) {
        "ok"
    } else if steps.iter().any(|s| s.ok) {
        "partial"
    } else {
        "failed"
    }
}

fn now() -> (i64, u64) {
    let d = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    (d.as_secs() as i64, d.as_millis() as u64)
}

/// Adds one entry and returns its id.
pub fn record(source: &str, steps: Vec<HistoryStep>, cancelled: bool, undoes: Option<u64>) -> u64 {
    let _guard = LOCK.lock();
    let (at_unix, id) = now();
    let result = result_of(&steps, cancelled).to_string();
    let mut all = read_all();
    all.push(HistoryEntry { id, at_unix, source: source.to_string(), steps, result, undone: false, undoes });
    let excess = all.len().saturating_sub(MAX_ENTRIES);
    all.drain(..excess);
    write_all(&all);
    id
}

pub fn get(id: u64) -> Option<HistoryEntry> {
    read_all().into_iter().find(|e| e.id == id)
}

pub fn mark_undone(id: u64) {
    let _guard = LOCK.lock();
    let mut all = read_all();
    if let Some(entry) = all.iter_mut().find(|e| e.id == id) {
        entry.undone = true;
        write_all(&all);
    }
}

/// Newest first.
#[tauri::command]
pub fn history_list() -> Vec<HistoryEntry> {
    let mut all = read_all();
    all.reverse();
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(ok: bool) -> HistoryStep {
        HistoryStep { unit: "cups.service".into(), action: Action::Stop, scope: Scope::System, ok, message: String::new() }
    }

    #[test]
    fn sums_up_how_a_change_ended() {
        assert_eq!(result_of(&[step(true), step(true)], false), "ok");
        assert_eq!(result_of(&[step(true), step(false)], false), "partial");
        assert_eq!(result_of(&[step(false)], false), "failed");
        assert_eq!(result_of(&[step(false)], true), "cancelled");
    }
}
