use serde::{Deserialize, Serialize};
use std::process::Command;

pub mod autostart;
pub mod boot;
pub mod diagnosis;
pub mod environment;
pub mod history;
pub mod journal;
pub mod journal_access;
pub mod logs;
pub mod optimization;
pub mod overview;
pub mod privileged;
pub mod services;
pub mod system;
pub mod timers;

/// Whose systemd to ask: the system's (root's) or the user's own. A user's
/// services and timers live in ~/.config/systemd/user and answer to
/// `systemctl --user`; nothing in them needs privileges.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    #[default]
    System,
    User,
}

/// `systemctl [--user] <args>`, in the "C" locale, returning stdout.
pub(crate) fn run_ctl(scope: Scope, args: &[&str]) -> String {
    let mut full: Vec<&str> = Vec::new();
    if scope == Scope::User {
        full.push("--user");
    }
    full.extend(args);
    run("systemctl", &full)
}

/// Runs a program and returns what it printed on stdout. Always in the "C"
/// locale, so the output can be parsed. An error or a missing program gives "".
pub(crate) fn run(program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

// "1min 3.2s", "850ms", "500us", "2h", "1d" -> milliseconds. Unknown tokens count as zero.
pub(crate) fn parse_duration_ms(text: &str) -> f64 {
    text.split_whitespace()
        .map(|token| {
            let split = token.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(token.len());
            let (number, unit) = token.split_at(split);
            let n: f64 = number.parse().unwrap_or(0.0);
            match unit {
                "us" | "µs" => n / 1000.0,
                "ms" => n,
                "s" => n * 1000.0,
                "min" => n * 60_000.0,
                "h" => n * 3_600_000.0,
                "d" => n * 86_400_000.0,
                "w" => n * 604_800_000.0,
                _ => 0.0,
            }
        })
        .sum()
}

/// The text of a journal entry's MESSAGE. journald stores a message that is not
/// valid UTF-8 as an array of bytes; those are decoded (replacing what cannot be
/// read) instead of being shown as "[binary data]".
pub(crate) fn message_text(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(bytes) => {
            let raw: Vec<u8> = bytes.iter().filter_map(|b| b.as_u64().map(|n| n as u8)).collect();
            String::from_utf8_lossy(&raw).trim_end_matches('\n').to_string()
        }
        _ => String::new(),
    }
}
