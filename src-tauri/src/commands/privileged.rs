// Changing a service needs root. The interface never hands a script to root:
// it sends a list of named steps (one action on one unit each). This module
// validates them on the user's side, writes them as JSON to a private file and
// runs this same binary under pkexec as `--run-request <file>`. The root side
// validates every step again (the file is only a request) and runs systemctl
// with a fixed argv, never through a shell. Several steps travel in one pkexec
// call, so a batch asks for the password once. The result of each step comes
// back as one `@@<index> ok` / `@@<index> fail <reason>` line on stdout.

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use super::history::{self, HistoryStep};
use super::autostart;
use super::journal_access as journal;
use super::services::{is_protected, valid_unit};
use super::Scope;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    Start,
    Stop,
    Restart,
    Enable,
    Disable,
    // Enable and start now, or stop now and disable: the change is immediate
    // and also holds after a reboot.
    EnableNow,
    DisableNow,
    // Debian's own tools, for the repairs of Diagnosis. `unit` holds the package
    // name to reinstall, or "system" for the two that act on the whole package system.
    PackageReinstall,
    PackageInstall,
    DpkgConfigure,
    AptFixBroken,
    // A link of /etc/systemd/system that points to nothing (`unit` is its path), taken away.
    RemoveLink,
    // An autostart entry of the user's own folder (`unit` is the file name), deleted: the
    // program it started is gone.
    RemoveAutostart,
    // The user who asked (`unit` is their login name) added to systemd-journal,
    // so the history of earlier boots can be read from the journal.
    AddJournalGroup,
}

impl Action {
    fn args(self) -> &'static [&'static str] {
        match self {
            Action::PackageReinstall | Action::PackageInstall | Action::DpkgConfigure | Action::AptFixBroken | Action::RemoveLink | Action::RemoveAutostart | Action::AddJournalGroup => &[],
            Action::Start => &["start"],
            Action::Stop => &["stop"],
            Action::Restart => &["restart"],
            Action::Enable => &["enable"],
            Action::Disable => &["disable"],
            Action::EnableNow => &["enable", "--now"],
            Action::DisableNow => &["disable", "--now"],
        }
    }

    // Actions that can take a protected unit out of the system.
    fn is_package(self) -> bool {
        matches!(self, Action::PackageReinstall | Action::PackageInstall | Action::DpkgConfigure | Action::AptFixBroken)
    }

    // The user's own files: done as the user, never as root.
    fn is_autostart(self) -> bool {
        matches!(self, Action::RemoveAutostart)
    }

    fn is_destructive(self) -> bool {
        matches!(self, Action::Stop | Action::Restart | Action::Disable | Action::DisableNow)
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Step {
    pub unit: String,
    pub action: Action,
}

// What reverts an action; a restart has nothing to go back to.
pub fn inverse(action: Action) -> Option<Action> {
    Some(match action {
        Action::Start => Action::Stop,
        Action::Stop => Action::Start,
        Action::Enable => Action::Disable,
        Action::Disable => Action::Enable,
        Action::EnableNow => Action::DisableNow,
        Action::DisableNow => Action::EnableNow,
        Action::Restart | Action::PackageReinstall | Action::PackageInstall | Action::DpkgConfigure | Action::AptFixBroken | Action::RemoveLink | Action::RemoveAutostart | Action::AddJournalGroup => return None,
    })
}

const MAX_REQUEST_BYTES: u64 = 64 * 1024;
const MAX_STEPS: usize = 200;

// Debian package names: lower case letters, digits and + - .
pub fn valid_package(name: &str) -> bool {
    name.len() >= 2 && name.len() <= 100 && name.chars().next().map(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).unwrap_or(false) && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '+' | '-' | '.'))
}

fn validate(step: &Step) -> Result<(), String> {
    match step.action {
        Action::PackageReinstall | Action::PackageInstall => {
            return if valid_package(&step.unit) { Ok(()) } else { Err(format!("Invalid package name: {}", step.unit)) };
        }
        Action::DpkgConfigure | Action::AptFixBroken => {
            return if step.unit == "system" { Ok(()) } else { Err(format!("Invalid target: {}", step.unit)) };
        }
        Action::RemoveLink => {
            return if valid_link_path(&step.unit) { Ok(()) } else { Err(format!("Invalid link: {}", step.unit)) };
        }
        Action::RemoveAutostart => {
            return if autostart::valid_entry(&step.unit) { Ok(()) } else { Err(format!("Invalid autostart entry: {}", step.unit)) };
        }
        Action::AddJournalGroup => {
            return if journal::valid_user_name(&step.unit) { Ok(()) } else { Err(format!("Invalid user name: {}", step.unit)) };
        }
        _ => {}
    }
    if !valid_unit(&step.unit) {
        return Err(format!("Invalid unit name: {}", step.unit));
    }
    if step.action.is_destructive() && is_protected(&step.unit) {
        return Err(format!("{} is protected", step.unit));
    }
    Ok(())
}

// A path of /etc/systemd/system, with nothing that climbs out of it.
fn valid_link_path(path: &str) -> bool {
    path.starts_with("/etc/systemd/system/") && path.len() <= 400 && !path.contains("..") && !path.contains('\n') && !path.ends_with('/')
}

// Root side: a link of /etc/systemd/system that points to nothing. It is looked at again here.
fn remove_link_file(path: &str) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.file_type().is_symlink() {
        return Err(format!("{path} is not a link"));
    }
    // A link that leads somewhere is not broken (a link to /dev/null is a masked unit).
    if std::fs::metadata(path).is_ok() {
        return Err(format!("{path} points to something that exists"));
    }
    std::fs::remove_file(path).map_err(|e| e.to_string())
}

fn remove_broken_link(path: &str) -> Result<(), String> {
    remove_link_file(path)?;
    let _ = Command::new("systemctl").arg("daemon-reload").output();
    Ok(())
}

// Root side: only the user who ran pkexec can be added, never a name the
// request chose, and only to systemd-journal.
fn add_journal_group(name: &str) -> Result<(), String> {
    let caller: u32 = std::env::var("PKEXEC_UID").ok().and_then(|v| v.parse().ok()).ok_or("No calling user")?;
    if journal::user_name(caller).as_deref() != Some(name) {
        return Err(format!("{name} is not the user who asked"));
    }
    let out = Command::new("usermod").env("LC_ALL", "C").args(["-a", "-G", journal::GROUP, "--", name]).output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(tool_failure(&out)) }
}

// The last lines apt or dpkg printed on stderr, on one line.
fn tool_failure(out: &std::process::Output) -> String {
    let text = String::from_utf8_lossy(if out.stderr.is_empty() { &out.stdout } else { &out.stderr }).into_owned();
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    lines[lines.len().saturating_sub(3)..].join(" ")
}

fn execute_package(step: &Step) -> Result<(), String> {
    let mut command = match step.action {
        Action::PackageReinstall => {
            // Only a package that is installed can be reinstalled.
            let status = Command::new("dpkg-query").env("LC_ALL", "C").args(["-W", "-f=${db:Status-Status}", "--", &step.unit]).output().map_err(|e| e.to_string())?;
            if String::from_utf8_lossy(&status.stdout).trim() != "installed" {
                return Err(format!("{} is not installed", step.unit));
            }
            let mut c = Command::new("apt-get");
            c.args(["install", "--reinstall", "-y", "-o", "Dpkg::Options::=--force-confdef", "-o", "Dpkg::Options::=--force-confold", "--", &step.unit]);
            c
        }
        Action::PackageInstall => {
            // Only a package some configured repository offers.
            let policy = Command::new("apt-cache").env("LC_ALL", "C").args(["policy", "--", &step.unit]).output().map_err(|e| e.to_string())?;
            let candidate = String::from_utf8_lossy(&policy.stdout).lines().find_map(|l| l.trim().strip_prefix("Candidate:").map(|v| v.trim().to_string())).unwrap_or_default();
            if candidate.is_empty() || candidate == "(none)" {
                return Err(format!("{} is not available", step.unit));
            }
            let mut c = Command::new("apt-get");
            c.args(["install", "-y", "--no-install-recommends", "--", &step.unit]);
            c
        }
        Action::DpkgConfigure => {
            let mut c = Command::new("dpkg");
            c.args(["--configure", "-a"]);
            c
        }
        _ => {
            let mut c = Command::new("apt-get");
            c.args(["-f", "install", "-y", "-o", "Dpkg::Options::=--force-confdef", "-o", "Dpkg::Options::=--force-confold"]);
            c
        }
    };
    let out = command.env("LC_ALL", "C").env("DEBIAN_FRONTEND", "noninteractive").output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(tool_failure(&out)) }
}

fn execute(step: &Step) -> Result<(), String> {
    validate(step)?;
    if step.action.is_autostart() {
        return Err("This is not an action for the system".into());
    }
    if step.action == Action::RemoveLink {
        return remove_broken_link(&step.unit);
    }
    if step.action == Action::AddJournalGroup {
        return add_journal_group(&step.unit);
    }
    if step.action.is_package() {
        return execute_package(step);
    }
    let out = Command::new("systemctl")
        .args(step.action.args())
        .args(["--no-pager", "--", &step.unit])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        // systemctl's own explanation, on one line.
        Err(String::from_utf8_lossy(&out.stderr).split_whitespace().collect::<Vec<_>>().join(" "))
    }
}

/// Root side. Returns the process exit code.
pub fn run_request_file(path: &str) -> i32 {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return 1 };
    // The request must be a plain file owned by the user who asked: anything
    // else could be something planted by somebody else.
    let caller: u32 = std::env::var("PKEXEC_UID").ok().and_then(|v| v.parse().ok()).unwrap_or(u32::MAX);
    if !meta.is_file() || meta.len() > MAX_REQUEST_BYTES || meta.uid() != caller {
        eprintln!("soplos-system-service: refusing request file {path}");
        return 1;
    }
    let content = std::fs::read_to_string(path);
    let _ = std::fs::remove_file(path);
    let Ok(steps) = content.map_err(|e| e.to_string()).and_then(|c| serde_json::from_str::<Vec<Step>>(&c).map_err(|e| e.to_string())) else {
        return 1;
    };
    if steps.len() > MAX_STEPS {
        return 1;
    }

    let mut failures = 0;
    for (i, step) in steps.iter().enumerate() {
        match execute(step) {
            Ok(()) => println!("@@{i} ok"),
            Err(reason) => {
                failures += 1;
                println!("@@{i} fail {reason}");
            }
        }
    }
    if failures == 0 { 0 } else { 1 }
}

#[derive(Serialize, Clone)]
pub struct ActionResult {
    pub ok: bool,
    // systemctl's reason when it failed.
    pub message: String,
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn request_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    dir.join(format!("soplos-system-service-{}-{}.json", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed)))
}

// "@@3 fail Unit not found." -> (3, ActionResult)
fn parse_result(line: &str) -> Option<(usize, ActionResult)> {
    let rest = line.strip_prefix("@@")?;
    let (index, outcome) = rest.split_once(' ')?;
    let result = match outcome.strip_prefix("fail") {
        None => ActionResult { ok: true, message: String::new() },
        Some(reason) => ActionResult { ok: false, message: reason.trim().to_string() },
    };
    Some((index.parse().ok()?, result))
}

// Blocking: write the request, run it under pkexec once, read the results.
fn run_system(steps: &[Step]) -> Result<Vec<ActionResult>, String> {
    let path = request_path();
    let json = serde_json::to_vec(steps).map_err(|e| e.to_string())?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .and_then(|mut f| f.write_all(&json))
        .map_err(|e| e.to_string())?;

    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let output = Command::new("pkexec").arg(exe).arg("--run-request").arg(&path).output();
    let _ = std::fs::remove_file(&path);
    let output = output.map_err(|e| e.to_string())?;

    // 126/127: the password dialog was dismissed or the user is not authorized.
    if matches!(output.status.code(), Some(126) | Some(127)) {
        return Err("cancelled".into());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut results = vec![ActionResult { ok: false, message: String::new() }; steps.len()];
    for (index, result) in stdout.lines().filter_map(parse_result) {
        if let Some(slot) = results.get_mut(index) {
            *slot = result;
        }
    }
    Ok(results)
}

fn recorded(steps: &[Step], scope: Scope, results: &[ActionResult]) -> Vec<HistoryStep> {
    steps.iter().zip(results).map(|(s, r)| HistoryStep { unit: s.unit.clone(), action: s.action, scope, ok: r.ok, message: r.message.clone() }).collect()
}

// Validate, run under pkexec once and write down how it ended (a dismissed
// password dialog is written down too, as cancelled).
async fn apply_system(steps: Vec<Step>, source: &str, undoes: Option<u64>) -> Result<Vec<ActionResult>, String> {
    if steps.is_empty() {
        return Ok(vec![]);
    }
    if steps.len() > MAX_STEPS {
        return Err("Too many steps".into());
    }
    steps.iter().try_for_each(validate)?;
    if steps.iter().any(|s| s.action.is_autostart()) {
        return Err("This is not an action for the system".into());
    }
    let to_run = steps.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || run_system(&to_run)).await.map_err(|e| e.to_string())?;
    match &outcome {
        Ok(results) => {
            history::record(source, recorded(&steps, Scope::System, results), false, undoes);
        }
        Err(e) if e == "cancelled" => {
            let none = vec![ActionResult { ok: false, message: String::new() }; steps.len()];
            history::record(source, recorded(&steps, Scope::System, &none), true, undoes);
        }
        Err(_) => {}
    }
    outcome
}

// `systemctl --user`, run right here as the user: no pkexec, no password.
async fn apply_user(unit: String, action: Action, source: &str, undoes: Option<u64>) -> Result<ActionResult, String> {
    let files = action.is_autostart();
    if action.is_package() || action == Action::RemoveLink || action == Action::AddJournalGroup || (files && !autostart::valid_entry(&unit)) || (!files && !valid_unit(&unit)) {
        return Err(format!("Invalid unit name: {unit}"));
    }
    let step = Step { unit, action };
    let to_run = step.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        if files {
            return Ok::<ActionResult, String>(match autostart::remove(&to_run.unit) {
                Ok(()) => ActionResult { ok: true, message: String::new() },
                Err(message) => ActionResult { ok: false, message },
            });
        }
        let out = Command::new("systemctl").arg("--user").args(to_run.action.args()).args(["--no-pager", "--", &to_run.unit]).output().map_err(|e| e.to_string())?;
        Ok::<ActionResult, String>(if out.status.success() {
            ActionResult { ok: true, message: String::new() }
        } else {
            ActionResult { ok: false, message: String::from_utf8_lossy(&out.stderr).split_whitespace().collect::<Vec<_>>().join(" ") }
        })
    })
    .await
    .map_err(|e| e.to_string())??;
    history::record(source, recorded(&[step], Scope::User, std::slice::from_ref(&result)), false, undoes);
    Ok(result)
}

/// Several system steps in one pkexec call: one password for all of them.
#[tauri::command]
pub async fn run_actions(steps: Vec<Step>, source: Option<String>) -> Result<Vec<ActionResult>, String> {
    apply_system(steps, source.as_deref().unwrap_or("services"), None).await
}

/// One action on one system unit (the buttons of Services and Timers).
#[tauri::command]
pub async fn run_action(unit: String, action: Action, source: Option<String>) -> Result<ActionResult, String> {
    let mut results = apply_system(vec![Step { unit, action }], source.as_deref().unwrap_or("services"), None).await?;
    Ok(results.remove(0))
}

/// An action on one of the user's own units.
#[tauri::command]
pub async fn run_user_action(unit: String, action: Action, source: Option<String>) -> Result<ActionResult, String> {
    apply_user(unit, action, source.as_deref().unwrap_or("services"), None).await
}

/// Reverts a recorded change: what worked is done the other way round. The
/// system's units ask for the password once; the user's own do not.
#[tauri::command]
pub async fn undo_history(id: u64) -> Result<Vec<ActionResult>, String> {
    let entry = history::get(id).ok_or("No such entry")?;
    if entry.undone {
        return Err("Already undone".into());
    }
    let mut system: Vec<Step> = Vec::new();
    let mut user: Vec<Step> = Vec::new();
    for step in entry.steps.iter().filter(|s| s.ok) {
        if let Some(action) = inverse(step.action) {
            let target = Step { unit: step.unit.clone(), action };
            if step.scope == Scope::User { user.push(target) } else { system.push(target) }
        }
    }
    if system.is_empty() && user.is_empty() {
        return Err("Nothing to undo".into());
    }
    let mut results = apply_system(system, "undo", Some(id)).await?;
    for step in user {
        results.push(apply_user(step.unit, step.action, "undo", Some(id)).await?);
    }
    if results.iter().all(|r| r.ok) {
        history::mark_undone(id);
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_result_of_a_step() {
        let (i, r) = parse_result("@@2 fail Unit foo.service not found.").unwrap();
        assert_eq!((i, r.ok, r.message.as_str()), (2, false, "Unit foo.service not found."));
        let (i, r) = parse_result("@@0 ok").unwrap();
        assert_eq!((i, r.ok), (0, true));
        assert!(parse_result("something else").is_none());
    }

    #[test]
    fn reverts_what_can_be_reverted() {
        assert!(matches!(inverse(Action::DisableNow), Some(Action::EnableNow)));
        assert!(matches!(inverse(Action::Start), Some(Action::Stop)));
        assert!(inverse(Action::Restart).is_none());
    }

    #[test]
    fn checks_package_steps_before_running_them() {
        assert!(validate(&Step { unit: "libc6".into(), action: Action::PackageReinstall }).is_ok());
        assert!(validate(&Step { unit: "g++-12".into(), action: Action::PackageReinstall }).is_ok());
        assert!(validate(&Step { unit: "-o=evil".into(), action: Action::PackageReinstall }).is_err());
        assert!(validate(&Step { unit: "a b".into(), action: Action::PackageReinstall }).is_err());
        assert!(validate(&Step { unit: "system".into(), action: Action::DpkgConfigure }).is_ok());
        assert!(validate(&Step { unit: "libc6".into(), action: Action::AptFixBroken }).is_err());
        assert!(validate(&Step { unit: "logcheck-database".into(), action: Action::PackageInstall }).is_ok());
        assert!(validate(&Step { unit: "--help".into(), action: Action::PackageInstall }).is_err());
        assert!(inverse(Action::PackageReinstall).is_none());
        assert!(inverse(Action::PackageInstall).is_none());
    }

    #[test]
    fn checks_the_new_repairs_before_running_them() {
        assert!(validate(&Step { unit: "/etc/systemd/system/sockets.target.wants/x.socket".into(), action: Action::RemoveLink }).is_ok());
        assert!(validate(&Step { unit: "/etc/passwd".into(), action: Action::RemoveLink }).is_err());
        assert!(validate(&Step { unit: "/etc/systemd/system/../../passwd".into(), action: Action::RemoveLink }).is_err());
        assert!(validate(&Step { unit: "/usr/lib/systemd/system/x.service".into(), action: Action::RemoveLink }).is_err());
        assert!(validate(&Step { unit: "com.tomjwatson.Emote.desktop".into(), action: Action::RemoveAutostart }).is_ok());
        assert!(validate(&Step { unit: "../x.desktop".into(), action: Action::RemoveAutostart }).is_err());
        assert!(validate(&Step { unit: "cups.service".into(), action: Action::RemoveAutostart }).is_err());
        assert!(inverse(Action::RemoveAutostart).is_none());
        assert!(inverse(Action::RemoveLink).is_none());
        // The user's own files are never touched as root.
        assert!(execute(&Step { unit: "x.desktop".into(), action: Action::RemoveAutostart }).is_err());
    }

    #[test]
    fn checks_the_journal_group_step() {
        assert!(validate(&Step { unit: "soplos".into(), action: Action::AddJournalGroup }).is_ok());
        assert!(validate(&Step { unit: "-G".into(), action: Action::AddJournalGroup }).is_err());
        assert!(validate(&Step { unit: "a b".into(), action: Action::AddJournalGroup }).is_err());
        assert!(inverse(Action::AddJournalGroup).is_none());
        // Without pkexec there is no calling user, so nobody is added.
        assert!(add_journal_group("soplos").is_err());
    }

    #[test]
    fn only_removes_a_link_that_points_to_nothing() {
        let dir = std::env::temp_dir().join(format!("soplos-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("real"), "x").unwrap();
        std::os::unix::fs::symlink(dir.join("real"), dir.join("good")).unwrap();
        std::os::unix::fs::symlink(dir.join("missing"), dir.join("broken")).unwrap();
        assert!(remove_link_file(dir.join("good").to_str().unwrap()).is_err());
        assert!(remove_link_file(dir.join("real").to_str().unwrap()).is_err());
        assert!(dir.join("good").exists());
        assert!(remove_link_file(dir.join("broken").to_str().unwrap()).is_ok());
        assert!(std::fs::symlink_metadata(dir.join("broken")).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn refuses_to_stop_what_the_system_needs() {
        assert!(validate(&Step { unit: "dbus.service".into(), action: Action::DisableNow }).is_err());
        assert!(validate(&Step { unit: "cups.service".into(), action: Action::DisableNow }).is_ok());
        assert!(validate(&Step { unit: "dbus.service".into(), action: Action::Start }).is_ok());
    }
}
