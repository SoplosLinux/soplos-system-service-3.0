// Optimization scan. A fixed catalogue of services that only make sense when
// something exists on the machine (a printer, a Bluetooth adapter, an LVM
// volume...). For each one the scan checks THIS machine and only reports the
// service when it can show that nothing uses it. When it cannot tell (an
// unreadable file, a missing tool) it says nothing: it never guesses. The
// catalogue is the same on every computer; what it finds depends on the
// hardware and configuration it runs on.
//
// Every finding carries what was measured: the memory the services use now and
// the time they take at boot. It only reads; applying goes through
// commands::privileged.

use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Command;

use super::services::{is_protected, parse_memory, unit_file_states};
use super::{parse_duration_ms, run, run_ctl, Scope};

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FindingUnit {
    pub name: String,
    pub active: String,
    pub enabled: String,
    pub ram_bytes: Option<u64>,
    pub boot_ms: Option<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    // Key of the texts in the dictionaries (optimization.items.<id>).
    pub id: String,
    // hardware | unused | boot | maintenance
    pub category: String,
    // safe | review
    pub risk: String,
    // disable-now | enable-now
    pub action: String,
    // Values the text of the finding mentions ("seconds", "device"...).
    pub facts: HashMap<String, String>,
    pub units: Vec<FindingUnit>,
    pub ram_bytes: u64,
    pub boot_ms: f64,
}

// A running service nothing else on the system depends on. The scan cannot
// prove it is unnecessary (a person, a script or a program on the D-Bus may
// use it), only show what it costs and that no unit needs it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub name: String,
    pub description: String,
    pub package: String,
    pub active: String,
    pub enabled: String,
    pub ram_bytes: Option<u64>,
    // CPU time used since it started, in milliseconds.
    pub cpu_ms: Option<f64>,
    pub boot_ms: Option<f64>,
    // True when a socket, timer or path starts it when needed.
    pub on_demand: bool,
    // Whose systemd it belongs to; a user's own are stopped without a password.
    pub scope: Scope,
}

// How the services of this machine were sorted, so it is clear everything was looked at.
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Coverage {
    pub total: usize,
    // Part of the base system (never offered).
    pub system: usize,
    // Neither running nor enabled: nothing to gain.
    pub idle: usize,
    // A running unit depends on them.
    pub needed: usize,
    // Cost too small to matter (under 2 MB and 0.3 s of boot).
    pub cheap: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scan {
    pub coverage: Coverage,
    pub findings: Vec<Finding>,
    pub candidates: Vec<Candidate>,
    // What was actually checked on this machine, whether or not it found anything.
    pub checked: Vec<String>,
}

// What a check concluded about this machine.
enum Verdict {
    // Nothing uses it: the facts to show.
    Unused(Vec<(&'static str, String)>),
    // Something uses it, or it is needed.
    InUse,
    // Could not be told: stay silent.
    Unknown,
}

struct Context {
    virt: String,
    blame: HashMap<String, f64>,
}

struct Rule {
    id: &'static str,
    category: &'static str,
    risk: &'static str,
    action: &'static str,
    units: &'static [&'static str],
    check: fn(&Context) -> Verdict,
}

// ---------- reading the machine ----------

fn names_in(path: &str) -> Vec<String> {
    std::fs::read_dir(path).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default()
}

fn has_entries(path: &str) -> bool {
    std::fs::read_dir(path).map(|mut d| d.next().is_some()).unwrap_or(false)
}

fn read(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

// Number of USB interfaces of a class ("07" printers, "e0" wireless controllers).
fn usb_interfaces(class: &str) -> usize {
    names_in("/sys/bus/usb/devices").iter().filter(|d| read(&format!("/sys/bus/usb/devices/{d}/bInterfaceClass")).map(|c| c.trim() == class).unwrap_or(false)).count()
}

fn verdict(unused: bool, facts: Vec<(&'static str, String)>) -> Verdict {
    if unused { Verdict::Unused(facts) } else { Verdict::InUse }
}

// Printers set up in CUPS plus USB printers plugged in; None if CUPS cannot be asked.
fn printer_count() -> Option<usize> {
    let configured = Command::new("lpstat").arg("-v").env("LC_ALL", "C").output().ok().and_then(|o| {
        let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        if text.contains("No destinations added") {
            Some(0)
        } else if o.status.success() {
            Some(text.lines().filter(|l| l.starts_with("device for")).count())
        } else {
            None
        }
    });
    // CUPS not answering: its list of printer descriptions says the same.
    let configured = configured.or_else(|| std::fs::read_dir("/etc/cups/ppd").ok().map(|d| d.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".ppd")).count()));
    configured.map(|c| c + usb_interfaces("07"))
}

fn check_printing(_: &Context) -> Verdict {
    match printer_count() {
        Some(n) => verdict(n == 0, vec![]),
        None => Verdict::Unknown,
    }
}

fn check_bluetooth(_: &Context) -> Verdict {
    verdict(!has_entries("/sys/class/bluetooth") && usb_interfaces("e0") == 0, vec![])
}

fn check_wifi(_: &Context) -> Verdict {
    let wireless_net = names_in("/sys/class/net").iter().any(|n| Path::new(&format!("/sys/class/net/{n}/wireless")).exists());
    verdict(!has_entries("/sys/class/ieee80211") && !wireless_net, vec![])
}

fn check_modem(_: &Context) -> Verdict {
    let modem = has_entries("/sys/class/wwan") || names_in("/sys/class/net").iter().any(|n| n.starts_with("ww")) || names_in("/dev").iter().any(|n| n.starts_with("cdc-wdm"));
    verdict(!modem, vec![])
}

fn check_thunderbolt(_: &Context) -> Verdict {
    verdict(!has_entries("/sys/bus/thunderbolt/devices"), vec![])
}

// Graphics devices are cardN; cardN-<connector> entries are their outputs.
fn check_hybrid_gpu(_: &Context) -> Verdict {
    let cards = names_in("/sys/class/drm").iter().filter(|n| n.strip_prefix("card").map(|r| !r.is_empty() && r.chars().all(|c| c.is_ascii_digit())).unwrap_or(false)).count();
    verdict(cards <= 1, vec![("count", cards.to_string())])
}

fn check_battery(_: &Context) -> Verdict {
    let Ok(dir) = std::fs::read_dir("/sys/class/power_supply") else { return Verdict::Unknown };
    let battery = dir.flatten().any(|e| read(&e.path().join("type").to_string_lossy()).map(|t| t.trim() == "Battery").unwrap_or(false));
    verdict(!battery, vec![])
}

fn check_thermald(_: &Context) -> Verdict {
    let Some(cpuinfo) = read("/proc/cpuinfo") else { return Verdict::Unknown };
    let vendor = cpuinfo.lines().find_map(|l| l.strip_prefix("vendor_id")?.split_once(':')).map(|(_, v)| v.trim().to_string());
    match vendor {
        Some(v) => verdict(v != "GenuineIntel", vec![("vendor", v)]),
        None => Verdict::Unknown,
    }
}

fn check_vm_tools_physical(c: &Context) -> Verdict {
    verdict(c.virt == "none", vec![])
}

fn check_vm_tools_other(c: &Context) -> Verdict {
    verdict(c.virt != "none", vec![("platform", c.virt.clone())])
}

fn check_smart_in_vm(c: &Context) -> Verdict {
    verdict(c.virt != "none", vec![])
}

// Any device-mapper volume made by LVM has a uuid starting with "LVM-".
fn check_lvm(_: &Context) -> Verdict {
    let devices: Vec<String> = names_in("/sys/block").into_iter().filter(|n| n.starts_with("dm-")).collect();
    let lvm = devices.iter().any(|d| read(&format!("/sys/block/{d}/dm/uuid")).map(|u| u.trim().starts_with("LVM-")).unwrap_or(false));
    // Without dm devices there is simply no LVM; with them, the uuids must be readable.
    if !devices.is_empty() && devices.iter().all(|d| read(&format!("/sys/block/{d}/dm/uuid")).is_none()) {
        return Verdict::Unknown;
    }
    verdict(!lvm, vec![])
}

fn check_mdraid(_: &Context) -> Verdict {
    let Some(mdstat) = read("/proc/mdstat") else { return verdict(true, vec![]) };
    verdict(!mdstat.lines().any(|l| l.starts_with("md") && l.contains(':')), vec![])
}

fn check_nfs(_: &Context) -> Verdict {
    let Some(mounts) = read("/proc/mounts") else { return Verdict::Unknown };
    let mounted = mounts.lines().any(|l| l.split_whitespace().nth(2).map(|t| t.starts_with("nfs")).unwrap_or(false));
    let exported = read("/etc/exports").map(|e| e.lines().any(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))).unwrap_or(false);
    verdict(!mounted && !exported, vec![])
}

fn check_snap(_: &Context) -> Verdict {
    let Ok(dir) = std::fs::read_dir("/var/lib/snapd/snaps") else { return Verdict::Unknown };
    let installed = dir.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".snap")).count();
    verdict(installed == 0, vec![])
}

fn check_wait_online(c: &Context) -> Verdict {
    match c.blame.get("NetworkManager-wait-online.service") {
        Some(ms) if *ms >= 1000.0 => Verdict::Unused(vec![("seconds", format!("{:.1}", ms / 1000.0))]),
        Some(_) => Verdict::InUse,
        None => Verdict::Unknown,
    }
}

// A solid-state drive: not a loop, ram, zram or optical device, and not rotational.
fn check_ssd(_: &Context) -> Verdict {
    let Ok(dir) = std::fs::read_dir("/sys/block") else { return Verdict::Unknown };
    let ssd = dir.flatten().map(|d| d.file_name().to_string_lossy().into_owned()).find(|name| {
        !["loop", "sr", "ram", "zram", "dm-"].iter().any(|p| name.starts_with(p)) && read(&format!("/sys/block/{name}/queue/rotational")).map(|v| v.trim() == "0").unwrap_or(false)
    });
    match ssd {
        Some(name) => Verdict::Unused(vec![("device", name)]),
        None => Verdict::InUse,
    }
}

const RULES: &[Rule] = &[
    Rule { id: "printing", category: "hardware", risk: "safe", action: "disable-now", units: &["cups.service", "cups.socket", "cups.path", "cups-browsed.service"], check: check_printing },
    Rule { id: "bluetooth", category: "hardware", risk: "safe", action: "disable-now", units: &["bluetooth.service"], check: check_bluetooth },
    Rule { id: "wifi", category: "hardware", risk: "review", action: "disable-now", units: &["wpa_supplicant.service"], check: check_wifi },
    Rule { id: "modem", category: "hardware", risk: "safe", action: "disable-now", units: &["ModemManager.service"], check: check_modem },
    Rule { id: "thunderbolt", category: "hardware", risk: "safe", action: "disable-now", units: &["bolt.service"], check: check_thunderbolt },
    Rule { id: "hybrid_gpu", category: "hardware", risk: "safe", action: "disable-now", units: &["switcheroo-control.service"], check: check_hybrid_gpu },
    Rule { id: "battery", category: "hardware", risk: "safe", action: "disable-now", units: &["tlp.service", "laptop-mode.service"], check: check_battery },
    Rule { id: "thermald", category: "hardware", risk: "safe", action: "disable-now", units: &["thermald.service"], check: check_thermald },
    Rule { id: "vm_tools_physical", category: "hardware", risk: "safe", action: "disable-now", units: VM_GUEST_UNITS, check: check_vm_tools_physical },
    Rule { id: "vm_tools_other", category: "hardware", risk: "safe", action: "disable-now", units: VM_GUEST_UNITS, check: check_vm_tools_other },
    Rule { id: "smart_in_vm", category: "hardware", risk: "safe", action: "disable-now", units: &["smartmontools.service", "smartd.service"], check: check_smart_in_vm },
    Rule { id: "lvm", category: "unused", risk: "safe", action: "disable-now", units: &["lvm2-monitor.service"], check: check_lvm },
    Rule { id: "mdraid", category: "unused", risk: "safe", action: "disable-now", units: &["mdmonitor.service"], check: check_mdraid },
    Rule { id: "nfs", category: "unused", risk: "review", action: "disable-now", units: &["rpcbind.service", "rpcbind.socket", "nfs-server.service"], check: check_nfs },
    Rule { id: "snap", category: "unused", risk: "review", action: "disable-now", units: &["snapd.service", "snapd.socket"], check: check_snap },
    Rule { id: "wait_online", category: "boot", risk: "review", action: "disable-now", units: &["NetworkManager-wait-online.service"], check: check_wait_online },
    Rule { id: "fstrim", category: "maintenance", risk: "safe", action: "enable-now", units: &["fstrim.timer"], check: check_ssd },
];

// Guest tools of each virtualization platform.
const VM_GUEST_UNITS: &[&str] = &[
    "open-vm-tools.service",
    "open-vm-tools-desktop.service",
    "qemu-guest-agent.service",
    "spice-vdagentd.service",
    "spice-vdagent.service",
    "spice-webdavd.service",
    "hv-fcopy-daemon.service",
    "hv-kvp-daemon.service",
    "hv-vss-daemon.service",
    "vboxadd.service",
    "vboxadd-service.service",
];

// The platform whose guest tools a unit belongs to, as systemd-detect-virt names it.
fn platform_of(unit: &str) -> &'static str {
    if unit.starts_with("open-vm-tools") {
        "vmware"
    } else if unit.starts_with("qemu-guest-agent") || unit.starts_with("spice-") {
        "kvm"
    } else if unit.starts_with("hv-") {
        "microsoft"
    } else {
        "oracle"
    }
}

// Tools of the platform the machine really runs on stay; the others (or all of
// them on a physical computer) are the ones that do nothing here.
fn is_foreign_guest_tool(unit: &str, virt: &str) -> bool {
    let platform = platform_of(unit);
    !(platform == virt || (platform == "kvm" && virt == "qemu"))
}

// ---------- measuring the units ----------

struct UnitState {
    load: String,
    active: String,
    enabled: String,
    ram_bytes: Option<u64>,
}

fn unit_states(names: &[&str]) -> HashMap<String, UnitState> {
    let mut args = vec!["show", "-p", "Id", "-p", "LoadState", "-p", "ActiveState", "-p", "UnitFileState", "-p", "MemoryCurrent", "--"];
    args.extend(names);
    let mut map = HashMap::new();
    for block in run("systemctl", &args).split("\n\n") {
        let (mut id, mut load, mut active, mut enabled, mut ram) = (String::new(), String::new(), String::new(), String::new(), None);
        for line in block.lines() {
            match line.split_once('=') {
                Some(("Id", v)) => id = v.to_string(),
                Some(("LoadState", v)) => load = v.to_string(),
                Some(("ActiveState", v)) => active = v.to_string(),
                Some(("UnitFileState", v)) => enabled = v.to_string(),
                Some(("MemoryCurrent", v)) => ram = parse_memory(v),
                _ => {}
            }
        }
        if !id.is_empty() {
            map.insert(id, UnitState { load, active, enabled, ram_bytes: ram });
        }
    }
    map
}

// Start-up time of every unit, by name.
fn boot_times() -> HashMap<String, f64> {
    run("systemd-analyze", &["blame", "--no-pager"])
        .lines()
        .filter_map(|line| {
            let (duration, name) = line.trim().rsplit_once(char::is_whitespace)?;
            Some((name.to_string(), parse_duration_ms(duration)))
        })
        .collect()
}

// Whether acting on this unit changes anything.
fn is_candidate(action: &str, state: &UnitState) -> bool {
    if state.load != "loaded" {
        return false;
    }
    match action {
        "enable-now" => state.enabled == "disabled",
        _ => matches!(state.enabled.as_str(), "enabled" | "enabled-runtime") || matches!(state.active.as_str(), "active" | "activating"),
    }
}


// ---------- every other service ----------

// Parts of the base system, never offered as candidates.
const CORE_PREFIXES: &[&str] = &[
    "systemd-", "dbus", "user@", "user-runtime-dir@", "getty@", "serial-getty@", "console-", "polkit", "udisks", "upower", "rtkit", "accounts-daemon",
    "NetworkManager", "wpa_supplicant", "lightdm", "gdm", "sddm", "display-manager", "plymouth", "apparmor", "ufw", "networking", "ifup", "rc-local",
    "kmod", "keyboard-setup", "setvtrgb", "alsa-", "e2scrub", "fstrim", "lvm2", "dm-event", "blk-availability", "initrd-", "emergency", "rescue",
];

// The same for a user's session: the desktop, the audio server and the
// programs the user has launched are not candidates.
const CORE_USER_PREFIXES: &[&str] = &[
    "dbus", "pipewire", "wireplumber", "pulseaudio", "xdg-", "at-spi", "dconf", "gvfs", "gpg-agent", "ssh-agent", "app-", "session", "graphical-session", "org.", "plasma-", "gnome-",
    "xfce", "kde", "gsd-", "tracker", "systemd-", "evolution-", "snap.", "ibus", "fcitx",
];

fn is_core(name: &str, scope: Scope) -> bool {
    match scope {
        Scope::System => is_protected(name) || CORE_PREFIXES.iter().any(|p| name.starts_with(p)),
        Scope::User => CORE_USER_PREFIXES.iter().any(|p| name.starts_with(p)),
    }
}

fn parse_names(value: &str) -> Vec<String> {
    value.split_whitespace().map(str::to_string).collect()
}

// path -> owning dpkg package.
fn owners(paths: &[String]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for chunk in paths.chunks(150) {
        let Ok(out) = Command::new("dpkg").arg("-S").arg("--").args(chunk).env("LC_ALL", "C").output() else { continue };
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let Some((pkg, path)) = line.split_once(": /") else { continue };
            let owner = pkg.split(',').next().unwrap_or(pkg).split(':').next().unwrap_or("").trim().to_string();
            map.insert(format!("/{path}"), owner);
        }
    }
    map
}

fn candidates_in(scope: Scope, ctx: &Context, taken: &HashSet<String>) -> (Vec<Candidate>, Coverage) {
    // Every unit and whether it is running: a service is needed if a running
    // unit (other than a target, the grouping points of the boot) depends on it.
    let listing = run_ctl(scope, &["list-units", "--all", "--no-legend", "--no-pager", "--plain"]);
    let mut running: HashSet<String> = HashSet::new();
    let mut services: Vec<(String, String, String)> = Vec::new();
    for line in listing.lines() {
        let mut parts = line.split_whitespace().filter(|p| *p != "●");
        let (Some(name), Some(load), Some(active), Some(_sub)) = (parts.next(), parts.next(), parts.next(), parts.next()) else { continue };
        if load == "not-found" {
            continue;
        }
        if active == "active" {
            running.insert(name.to_string());
        }
        if name.ends_with(".service") {
            services.push((name.to_string(), active.to_string(), parts.collect::<Vec<_>>().join(" ")));
        }
    }
    let enabled = unit_file_states(scope);
    let mut coverage = Coverage { total: services.len(), ..Default::default() };
    let mut pool: Vec<&(String, String, String)> = Vec::new();
    for entry in &services {
        let (name, active, _) = entry;
        if taken.contains(name) {
            continue;
        }
        if is_core(name, scope) {
            coverage.system += 1;
        } else if active == "active" || matches!(enabled.get(name).map(String::as_str), Some("enabled" | "enabled-runtime")) {
            pool.push(entry);
        } else {
            coverage.idle += 1;
        }
    }
    if pool.is_empty() {
        return (vec![], coverage);
    }

    let mut out: Vec<(Candidate, String)> = Vec::new();
    for chunk in pool.chunks(100) {
        let mut args = vec!["show", "-p", "Id", "-p", "MemoryCurrent", "-p", "CPUUsageNSec", "-p", "RequiredBy", "-p", "WantedBy", "-p", "BoundBy", "-p", "TriggeredBy", "-p", "FragmentPath", "--"];
        args.extend(chunk.iter().map(|(n, _, _)| n.as_str()));
        for block in run_ctl(scope, &args).split("\n\n") {
            let (mut id, mut ram, mut cpu, mut path) = (String::new(), None, None, String::new());
            let (mut dependents, mut triggers): (Vec<String>, Vec<String>) = (vec![], vec![]);
            for line in block.lines() {
                let Some((key, value)) = line.split_once('=') else { continue };
                match key {
                    "Id" => id = value.to_string(),
                    "MemoryCurrent" => ram = parse_memory(value),
                    "CPUUsageNSec" => cpu = value.parse::<u64>().ok().filter(|v| *v < u64::MAX / 2).map(|ns| ns as f64 / 1e6),
                    "RequiredBy" | "WantedBy" | "BoundBy" => dependents.extend(parse_names(value)),
                    "TriggeredBy" => triggers = parse_names(value),
                    "FragmentPath" => path = value.to_string(),
                    _ => {}
                }
            }
            let Some((name, active, description)) = chunk.iter().find(|(n, _, _)| *n == id).map(|(n, a, d)| (n.clone(), a.clone(), d.clone())) else { continue };
            // Needed by a running unit that is not just a grouping target.
            let needed = dependents.iter().any(|d| d != &name && !d.ends_with(".target") && !d.ends_with(".slice") && !d.ends_with(".scope") && running.contains(d));
            let boot_ms = ctx.blame.get(&name).copied().filter(|ms| *ms >= 100.0);
            // Only what costs something measurable is worth a line.
            if needed {
                coverage.needed += 1;
                continue;
            }
            if !(ram.unwrap_or(0) >= 2 * 1024 * 1024 || boot_ms.unwrap_or(0.0) >= 300.0) {
                coverage.cheap += 1;
                continue;
            }
            out.push((
                Candidate {
                    enabled: enabled.get(&name).cloned().unwrap_or_default(),
                    name,
                    description,
                    package: String::new(),
                    active,
                    ram_bytes: ram,
                    cpu_ms: cpu,
                    boot_ms,
                    on_demand: !triggers.is_empty(),
                    scope,
                },
                path,
            ));
        }
    }
    let package_of = owners(&out.iter().map(|(_, p)| p.clone()).filter(|p| !p.is_empty()).collect::<Vec<_>>());
    let mut list: Vec<Candidate> = out
        .into_iter()
        .map(|(mut c, path)| {
            c.package = package_of.get(&path).cloned().unwrap_or_default();
            c
        })
        .collect();
    list.sort_by(|a, b| b.ram_bytes.unwrap_or(0).cmp(&a.ram_bytes.unwrap_or(0)));
    list.truncate(40);
    (list, coverage)
}

fn scan() -> Scan {
    let virt = run("systemd-detect-virt", &[]).trim().to_string();
    let ctx = Context { virt: if virt.is_empty() { "none".into() } else { virt }, blame: boot_times() };

    let all: Vec<&str> = RULES.iter().flat_map(|r| r.units.iter().copied()).collect();
    let states = unit_states(&all);

    let mut findings = Vec::new();
    let mut checked = Vec::new();
    for rule in RULES {
        // Only rules about something installed here are worth a check.
        let present: Vec<&str> = rule.units.iter().copied().filter(|u| states.get(*u).map(|s| s.load == "loaded").unwrap_or(false)).collect();
        if present.is_empty() {
            continue;
        }
        let facts = match (rule.check)(&ctx) {
            Verdict::Unused(facts) => facts,
            Verdict::InUse => {
                checked.push(rule.id.to_string());
                continue;
            }
            Verdict::Unknown => continue,
        };
        checked.push(rule.id.to_string());

        let vm_rule = rule.id.starts_with("vm_tools");
        let units: Vec<FindingUnit> = present
            .into_iter()
            .filter(|u| !vm_rule || is_foreign_guest_tool(u, &ctx.virt))
            .filter(|u| !is_protected(u))
            .filter_map(|u| {
                let s = states.get(u)?;
                is_candidate(rule.action, s).then(|| FindingUnit {
                    name: u.to_string(),
                    active: s.active.clone(),
                    enabled: s.enabled.clone(),
                    ram_bytes: s.ram_bytes,
                    boot_ms: ctx.blame.get(u).copied().filter(|ms| *ms >= 100.0),
                })
            })
            .collect();
        if units.is_empty() {
            continue;
        }
        // Stopping something frees memory and boot time; enabling does not.
        let gains = rule.action == "disable-now";
        findings.push(Finding {
            id: rule.id.to_string(),
            category: rule.category.to_string(),
            risk: rule.risk.to_string(),
            action: rule.action.to_string(),
            facts: facts.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
            ram_bytes: if gains { units.iter().filter_map(|u| u.ram_bytes).sum() } else { 0 },
            boot_ms: if gains { units.iter().filter_map(|u| u.boot_ms).fold(0.0, |a, b| a + b) } else { 0.0 },
            units,
        });
    }
    // What gives back the most first.
    findings.sort_by(|a, b| (b.ram_bytes as f64 + b.boot_ms * 1e4).partial_cmp(&(a.ram_bytes as f64 + a.boot_ms * 1e4)).unwrap_or(std::cmp::Ordering::Equal));
    let taken: HashSet<String> = findings.iter().flat_map(|f| f.units.iter().map(|u| u.name.clone())).collect();
    // The system's services and the user's own.
    let (mut candidates, mut coverage) = candidates_in(Scope::System, &ctx, &taken);
    let (user_candidates, user_coverage) = candidates_in(Scope::User, &ctx, &HashSet::new());
    candidates.extend(user_candidates);
    candidates.sort_by(|a, b| b.ram_bytes.unwrap_or(0).cmp(&a.ram_bytes.unwrap_or(0)));
    candidates.truncate(40);
    coverage.total += user_coverage.total;
    coverage.system += user_coverage.system;
    coverage.idle += user_coverage.idle;
    coverage.needed += user_coverage.needed;
    coverage.cheap += user_coverage.cheap;
    // The services of the catalogue were looked at by their own checks.
    Scan { coverage, findings, candidates, checked }
}

#[tauri::command]
pub async fn scan_optimization() -> Result<Scan, String> {
    tauri::async_runtime::spawn_blocking(scan).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_tools_of_the_platform_it_runs_on() {
        assert!(!is_foreign_guest_tool("open-vm-tools.service", "vmware"));
        assert!(is_foreign_guest_tool("qemu-guest-agent.service", "vmware"));
        assert!(!is_foreign_guest_tool("qemu-guest-agent.service", "qemu"));
        assert!(!is_foreign_guest_tool("spice-vdagentd.service", "kvm"));
        // On a physical computer every guest tool is foreign.
        assert!(is_foreign_guest_tool("open-vm-tools.service", "none"));
        assert!(is_foreign_guest_tool("vboxadd.service", "none"));
    }

    #[test]
    fn only_acts_on_what_would_change() {
        let state = |load: &str, active: &str, enabled: &str| UnitState { load: load.into(), active: active.into(), enabled: enabled.into(), ram_bytes: None };
        assert!(is_candidate("disable-now", &state("loaded", "active", "static")));
        assert!(is_candidate("disable-now", &state("loaded", "inactive", "enabled")));
        assert!(!is_candidate("disable-now", &state("loaded", "inactive", "disabled")));
        assert!(!is_candidate("disable-now", &state("not-found", "inactive", "")));
        assert!(is_candidate("enable-now", &state("loaded", "inactive", "disabled")));
        assert!(!is_candidate("enable-now", &state("loaded", "active", "enabled")));
    }

    // Prints what the scan finds on the machine it runs on:
    // cargo test scan_this_machine -- --ignored --nocapture
    #[test]
    #[ignore]
    fn scan_this_machine() {
        println!("{}", serde_json::to_string_pretty(&scan()).unwrap());
    }
}
