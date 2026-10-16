// Read-only systemd queries about services: the list and the detail of one.
// Nothing here needs privileges. Changing a service is a separate piece.

use serde::Serialize;
use std::collections::HashMap;

use super::autostart;
use super::{run, run_ctl, Scope};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceInfo {
    pub name: String,
    pub description: String,
    // active | inactive | failed | activating | deactivating | ...
    pub active: String,
    // running | exited | dead | failed | ...
    pub sub: String,
    // Unit file state: enabled | disabled | static | masked | ... ("" if unknown).
    pub enabled: String,
    // Memory systemd accounts to a running service.
    pub memory_bytes: Option<u64>,
    pub protected: bool,
    // Whose systemd it belongs to.
    pub scope: Scope,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ServiceDetails {
    pub main_pid: u32,
    pub memory_bytes: Option<u64>,
    pub since_unix: Option<i64>,
    pub fragment_path: String,
    pub package: String,
    pub requires: Vec<String>,
    pub wanted_by: Vec<String>,
    // The file name of the autostart entry of the user this unit is made from, if it is one.
    pub autostart_entry: String,
    // Output of `systemctl status`, including the latest journal lines.
    pub status: String,
}

/// Units the system cannot do without. The interface offers no stop, restart
/// or disable for them and the privileged side refuses them again, so a
/// mistaken click (or a forged request) cannot take down login, networking or
/// the display.
const PROTECTED: &[&str] = &[
    "dbus.service",
    "dbus-broker.service",
    "systemd-journald.service",
    "systemd-logind.service",
    "systemd-udevd.service",
    "systemd-networkd.service",
    "systemd-resolved.service",
    "NetworkManager.service",
    "polkit.service",
    "polkitd.service",
    "getty@.service",
    "user@.service",
    "systemd-user-sessions.service",
    "display-manager.service",
    "lightdm.service",
    "gdm.service",
    "gdm3.service",
    "sddm.service",
    "plasmalogin.service",
    "udisks2.service",
    "upower.service",
    "rtkit-daemon.service",
];

// An instance (getty@tty1.service) is protected like its template. So is the socket
// or path that starts a protected service (dbus.socket, systemd-udevd-control.socket):
// switching it off takes the service away just the same.
pub fn is_protected(unit: &str) -> bool {
    if PROTECTED.contains(&unit) || template_of(unit).map(|t| PROTECTED.contains(&t.as_str())).unwrap_or(false) {
        return true;
    }
    let Some(stem) = unit.strip_suffix(".socket").or_else(|| unit.strip_suffix(".path")) else { return false };
    PROTECTED.iter().filter_map(|p| p.strip_suffix(".service")).any(|service| stem == service || stem.starts_with(&format!("{service}-")))
}

/// A unit name from the interface only ever reaches systemctl as an argument
/// after `--`, but it is still checked so it cannot be read as an option.
pub fn valid_unit(name: &str) -> bool {
    [".service", ".timer", ".socket", ".path"].iter().any(|suffix| name.ends_with(suffix))
        && name.len() <= 256
        && name.chars().next().map(|c| c.is_ascii_alphanumeric()).unwrap_or(false)
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "@._:-\\".contains(c))
}

// systemd reports "[not set]" or u64::MAX for units it does not account.
pub(crate) fn parse_memory(value: &str) -> Option<u64> {
    value.parse::<u64>().ok().filter(|v| *v < u64::MAX / 2)
}

// Unit file state of every service; an instance (getty@tty1.service) takes
// the state of its template (getty@.service).
pub(crate) fn unit_file_states(scope: Scope) -> HashMap<String, String> {
    run_ctl(scope, &["list-unit-files", "--type=service", "--no-legend", "--no-pager"])
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            Some((parts.next()?.to_string(), parts.next()?.to_string()))
        })
        .collect()
}

fn template_of(name: &str) -> Option<String> {
    let at = name.find('@')?;
    Some(format!("{}@.service", &name[..at]))
}

// Current memory of the running services, by unit name.
fn memory_of(scope: Scope, names: &[&str]) -> HashMap<String, u64> {
    let mut memory = HashMap::new();
    for chunk in names.chunks(200) {
        let mut args = vec!["show", "-p", "Id", "-p", "MemoryCurrent", "--"];
        args.extend(chunk);
        for block in run_ctl(scope, &args).split("\n\n") {
            let (mut id, mut bytes) = (String::new(), None);
            for line in block.lines() {
                match line.split_once('=') {
                    Some(("Id", v)) => id = v.to_string(),
                    Some(("MemoryCurrent", v)) => bytes = parse_memory(v),
                    _ => {}
                }
            }
            if let (false, Some(b)) = (id.is_empty(), bytes) {
                memory.insert(id, b);
            }
        }
    }
    memory
}

fn read_scope(scope: Scope) -> Vec<ServiceInfo> {
    let states = unit_file_states(scope);
    let listing = run_ctl(scope, &["list-units", "--type=service", "--all", "--no-legend", "--no-pager", "--plain"]);
    let mut out: Vec<ServiceInfo> = listing
        .lines()
        .filter_map(|line| {
            // UNIT LOAD ACTIVE SUB DESCRIPTION; "not-found" units are only
            // referenced by others, they are not services of this machine.
            let mut parts = line.split_whitespace().filter(|p| *p != "●");
            let (name, load, active, sub) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
            if load == "not-found" {
                return None;
            }
            let enabled = states.get(name).or_else(|| template_of(name).and_then(|t| states.get(&t))).cloned().unwrap_or_default();
            Some(ServiceInfo {
                name: name.to_string(),
                description: parts.collect::<Vec<_>>().join(" "),
                active: active.to_string(),
                sub: sub.to_string(),
                enabled,
                memory_bytes: None,
                // The protected list is about the system's units; a user's own are theirs to manage.
                protected: scope == Scope::System && is_protected(name),
                scope,
            })
        })
        .collect();
    // systemd unloads a unit that is stopped and disabled, so it disappears from
    // `list-units`. It is still installed and can be switched on again, so the
    // installed unit files that can be enabled or disabled are listed too.
    let loaded: std::collections::HashSet<String> = out.iter().map(|s| s.name.clone()).collect();
    let unloaded: Vec<&String> = states
        .iter()
        .filter(|(name, state)| {
            name.ends_with(".service") && !name.contains("@.") && !loaded.contains(*name) && matches!(state.as_str(), "enabled" | "enabled-runtime" | "disabled" | "masked" | "linked")
        })
        .map(|(name, _)| name)
        .collect();
    if !unloaded.is_empty() {
        let mut args = vec!["show", "-p", "Id", "-p", "Description", "--"];
        args.extend(unloaded.iter().map(|n| n.as_str()));
        let mut descriptions: HashMap<String, String> = HashMap::new();
        for chunk in args[5..].chunks(200) {
            let mut a = vec!["show", "-p", "Id", "-p", "Description", "--"];
            a.extend(chunk);
            for block in run_ctl(scope, &a).split("\n\n") {
                let (mut id, mut text) = (String::new(), String::new());
                for line in block.lines() {
                    match line.split_once('=') {
                        Some(("Id", v)) => id = v.to_string(),
                        Some(("Description", v)) => text = v.to_string(),
                        _ => {}
                    }
                }
                if !id.is_empty() {
                    descriptions.insert(id, text);
                }
            }
        }
        for name in unloaded {
            out.push(ServiceInfo {
                name: name.clone(),
                description: descriptions.get(name).cloned().unwrap_or_default(),
                active: "inactive".into(),
                sub: "dead".into(),
                enabled: states.get(name).cloned().unwrap_or_default(),
                memory_bytes: None,
                protected: scope == Scope::System && is_protected(name),
                scope,
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));

    let running: Vec<&str> = out.iter().filter(|s| s.active == "active").map(|s| s.name.as_str()).collect();
    let memory = memory_of(scope, &running);
    for s in &mut out {
        s.memory_bytes = memory.get(&s.name).copied();
    }
    out
}

// "pkg[:arch]: /path"; empty when no package owns the file. On a merged /usr
// the unit file can be listed under /lib while systemd reports /usr/lib.
fn read_services() -> Vec<ServiceInfo> {
    let mut all = read_scope(Scope::System);
    all.extend(read_scope(Scope::User));
    all
}

fn package_of(path: &str) -> String {
    let owner = |p: &str| {
        run("dpkg", &["-S", "--", p])
            .lines()
            .next()
            .and_then(|l| l.split_once(": /"))
            .map(|(pkg, _)| pkg.split(',').next().unwrap_or(pkg).split(':').next().unwrap_or("").trim().to_string())
            .unwrap_or_default()
    };
    let found = owner(path);
    match path.strip_prefix("/usr") {
        Some(rest) if found.is_empty() => owner(rest),
        _ => found,
    }
}

fn read_details(unit: &str, scope: Scope) -> ServiceDetails {
    let shown = run_ctl(
        scope,
        &["show", "--timestamp=unix", "-p", "MainPID", "-p", "MemoryCurrent", "-p", "ActiveEnterTimestamp", "-p", "FragmentPath", "-p", "SourcePath", "-p", "Requires", "-p", "WantedBy", "--", unit],
    );
    let mut d = ServiceDetails::default();
    let mut source = String::new();
    for line in shown.lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        let list = || value.split_whitespace().map(str::to_string).collect::<Vec<_>>();
        match key {
            "MainPID" => d.main_pid = value.parse().unwrap_or(0),
            "MemoryCurrent" => d.memory_bytes = parse_memory(value),
            "ActiveEnterTimestamp" => d.since_unix = value.strip_prefix('@').and_then(|t| t.parse().ok()),
            "FragmentPath" => d.fragment_path = value.to_string(),
            "SourcePath" => source = value.to_string(),
            "Requires" => d.requires = list(),
            "WantedBy" => d.wanted_by = list(),
            _ => {}
        }
    }
    if !d.fragment_path.is_empty() {
        d.package = package_of(&d.fragment_path);
    }
    // A user's unit made from an entry of their own autostart folder: the entry is what can be removed.
    if scope == Scope::User {
        let path = std::path::Path::new(&source);
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if autostart::valid_entry(name) && autostart::autostart_dir().is_some_and(|dir| path.parent() == Some(dir.as_path())) {
            d.autostart_entry = name.to_string();
        }
    }
    d.status = run_ctl(scope, &["status", "--no-pager", "--full", "-n", "20", "--", unit]);
    d
}

#[tauri::command]
pub async fn list_services() -> Result<Vec<ServiceInfo>, String> {
    tauri::async_runtime::spawn_blocking(read_services).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn service_details(unit: String, scope: Option<Scope>) -> Result<ServiceDetails, String> {
    if !valid_unit(&unit) {
        return Err("Invalid unit name".into());
    }
    tauri::async_runtime::spawn_blocking(move || read_details(&unit, scope.unwrap_or_default())).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_unit_names() {
        assert!(valid_unit("cups.service"));
        assert!(valid_unit("fstrim.timer"));
        assert!(valid_unit("getty@tty1.service"));
        assert!(!valid_unit("--help.service"));
        assert!(!valid_unit("cups"));
        assert!(valid_unit("cups.socket"));
        assert!(valid_unit("cups.path"));
        assert!(!valid_unit("cups.mount"));
        assert!(!valid_unit("a b.service"));
        assert!(!valid_unit("../x.service"));
    }

    #[test]
    fn protects_the_sockets_that_start_critical_units() {
        assert!(is_protected("dbus.socket"));
        assert!(is_protected("systemd-udevd-control.socket"));
        assert!(is_protected("systemd-journald-dev-log.socket"));
        assert!(!is_protected("cups.socket"));
        assert!(!is_protected("cups.path"));
        assert!(!is_protected("rpcbind.socket"));
        assert!(!is_protected("snapd.socket"));
    }

    #[test]
    fn protects_critical_units_and_their_instances() {
        assert!(is_protected("dbus.service"));
        assert!(is_protected("getty@tty1.service"));
        assert!(is_protected("gdm3.service"));
        assert!(!is_protected("cups.service"));
    }

    #[test]
    fn finds_the_template_of_an_instance() {
        assert_eq!(template_of("getty@tty1.service").as_deref(), Some("getty@.service"));
        assert_eq!(template_of("cups.service"), None);
    }
}
