// What is broken on this machine, why, and what can be repaired.
//
// Nothing here knows a message in advance. The errors of the journal only say
// WHERE to look: which unit, which program, which file. What is said about them
// is measured on this machine: the state systemd reports for the unit, whether
// the program it starts exists, and whether the package that owns those files
// is damaged (dpkg -V). A repair is offered only when that evidence points to
// it, and it is done by Debian's own tools (apt, dpkg) or by systemctl. The
// state of the package system itself (dpkg --audit, apt-get check) is measured
// with no journal at all. What Debian's logcheck team lists as ordinary is read
// from the logcheck-database package of this machine, never copied here.

use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Command;

use super::autostart;
use super::overview::read_boot_time;
use super::privileged::{valid_package, Action, Step};
use super::services::is_protected;
use super::{message_text, run, run_ctl, Scope};

const MAX_ENTRIES: usize = 20_000;
const MAX_FINDINGS: usize = 40;
// Packages whose files are checked against dpkg's records (each check reads them).
const MAX_PACKAGE_CHECKS: usize = 16;
const MAX_SAMPLES: usize = 3;
// Findings that get the lines logged just before them (one journal query each).
const MAX_CONTEXTS: usize = 8;
// A unit that logs errors in this many different boots keeps failing.
const REPEAT_BOOTS: usize = 3;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Reason {
    // What was measured (diagnosis.reason.<code> in the dictionaries).
    pub code: String,
    pub params: HashMap<String, String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fix {
    // reinstall | restart | disable | enable | configure | fix-broken | install | remove-links | remove-autostart
    pub kind: String,
    pub target: String,
    // system (asks for the password) | user (the user's own files and units)
    pub scope: String,
    pub steps: Vec<Step>,
}

fn fix(kind: &str, target: &str, scope: &str, steps: Vec<Step>) -> Fix {
    Fix { kind: kind.into(), target: target.into(), scope: scope.into(), steps }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub id: String,
    // unit | program | system
    pub subject: String,
    pub name: String,
    // repairable (a repair is offered) | failing (broken, nothing to repair here)
    // | observed (logged errors, nothing wrong measured: shown only as a count)
    // | ordinary (the same, and Debian's logcheck lists it as normal)
    pub kind: String,
    pub count: usize,
    pub first_unix: Option<i64>,
    pub last_unix: Option<i64>,
    pub this_boot: bool,
    pub boots: usize,
    pub samples: Vec<String>,
    // What the journal logged right before the first one.
    pub context: Vec<String>,
    pub reasons: Vec<Reason>,
    pub fixes: Vec<Fix>,
}

fn reason(code: &str, params: &[(&str, String)]) -> Reason {
    Reason { code: code.into(), params: params.iter().map(|(k, v)| (k.to_string(), v.clone())).collect() }
}

// ---------- what Debian lists as ordinary ----------

// logcheck-database keeps, per level, files of patterns for the messages that are
// ordinary. Each pattern is written against a whole syslog line; the date and the
// host name at its start are taken off, to match "program[pid]: message".
const LOGCHECK_DIRS: &[&str] = &["/etc/logcheck", "/usr/share/logcheck"];
const LOGCHECK_LEVELS: &[&str] = &["ignore.d.paranoid", "ignore.d.server", "ignore.d.workstation"];

struct Logcheck {
    sets: Vec<regex::RegexSet>,
    patterns: usize,
}

// "^(\w{3} [ :[:digit:]]{11}|[0-9T:.+-]{32}) [._[:alnum:]-]+ named\[...: x" -> "^named\[...: x"
// The date comes in several spellings; the host name pattern that follows it is always the same.
fn without_syslog_header(pattern: &str) -> Option<String> {
    const HOST: &str = " [._[:alnum:]-]+ ";
    let rest = pattern.strip_prefix('^')?;
    let at = rest.find(HOST)?;
    if at > 80 || !rest[..at].contains("{11}") {
        return None;
    }
    Some(format!("^{}", &rest[at + HOST.len()..]))
}

impl Logcheck {
    fn read(dirs: &[&str]) -> Logcheck {
        let mut patterns: Vec<String> = Vec::new();
        for dir in dirs {
            for level in LOGCHECK_LEVELS {
                let Ok(files) = std::fs::read_dir(Path::new(dir).join(level)) else { continue };
                for file in files.flatten().map(|f| f.path()).filter(|p| p.is_file()) {
                    let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if name.starts_with('.') || name.ends_with('~') || name.contains(".dpkg-") {
                        continue;
                    }
                    let text = std::fs::read_to_string(&file).unwrap_or_default();
                    patterns.extend(text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).filter_map(without_syslog_header));
                }
            }
        }
        patterns.sort();
        patterns.dedup();
        // A pattern the engine cannot take is left out, never guessed; the others in its group stay.
        let mut sets = Vec::new();
        let mut usable = 0;
        for chunk in patterns.chunks(100) {
            match regex::RegexSetBuilder::new(chunk).size_limit(64 << 20).build() {
                Ok(set) => {
                    usable += chunk.len();
                    sets.push(set);
                }
                Err(_) => {
                    for one in chunk.iter().filter_map(|p| regex::RegexSet::new([p]).ok()) {
                        usable += 1;
                        sets.push(one);
                    }
                }
            }
        }
        Logcheck { sets, patterns: usable }
    }

    fn is_ordinary(&self, e: &Entry) -> bool {
        if self.sets.is_empty() {
            return false;
        }
        let mut lines = vec![format!("{}: {}", e.program, e.message)];
        if !e.pid.is_empty() {
            lines.push(format!("{}[{}]: {}", e.program, e.pid, e.message));
        }
        if e.program == "kernel" {
            lines.push(format!("kernel: [{:>12.6}] {}", e.mono_secs, e.message));
        }
        self.sets.iter().any(|set| lines.iter().any(|l| set.is_match(l)))
    }
}

// ---------- the journal ----------

struct Entry {
    unix: i64,
    micros: i64,
    mono_secs: f64,
    pid: String,
    boot: String,
    unit: Option<String>,
    program: String,
    exe: String,
    message: String,
}

fn looks_like_unit(name: &str) -> bool {
    ["service", "timer", "socket", "mount", "target", "path"].iter().any(|s| name.ends_with(&format!(".{s}")))
}

// The user managers and login sessions log for the programs they run: not the unit's own errors.
fn is_subject_unit(name: &str) -> bool {
    looks_like_unit(name) && !name.starts_with("user@") && !name.starts_with("session-") && !name.starts_with("user-")
}

// polkit-agent-helper@0-4097-3099.service is one more instance of polkit-agent-helper@.service.
fn template_of(unit: &str) -> String {
    match unit.split_once('@') {
        Some((name, rest)) => format!("{name}@.{}", rest.rsplit('.').next().unwrap_or("service")),
        None => unit.to_string(),
    }
}

fn parse_entry(line: &str) -> Option<Entry> {
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    let text = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
    let micros = text("__REALTIME_TIMESTAMP")?.parse::<i64>().ok()?;
    // systemd logs "Failed to start x.service" itself and names the unit in UNIT.
    let unit = text("UNIT").or_else(|| text("_SYSTEMD_UNIT")).filter(|u| is_subject_unit(u)).map(|u| template_of(&u));
    let exe = text("_EXE").unwrap_or_default();
    let program = if text("_TRANSPORT").as_deref() == Some("kernel") {
        "kernel".to_string()
    } else {
        text("SYSLOG_IDENTIFIER").or_else(|| Path::new(&exe).file_name().and_then(|n| n.to_str()).map(str::to_string)).unwrap_or_else(|| "?".into())
    };
    Some(Entry {
        unix: micros / 1_000_000,
        micros,
        mono_secs: text("__MONOTONIC_TIMESTAMP").and_then(|m| m.parse::<f64>().ok()).unwrap_or(0.0) / 1_000_000.0,
        pid: text("_PID").unwrap_or_default(),
        boot: text("_BOOT_ID").unwrap_or_default(), unit,
        program,
        exe,
        message: v.get("MESSAGE").map(message_text).unwrap_or_default(),
    })
}

// Absolute paths in a message that says they do not exist.
fn missing_paths(message: &str) -> Vec<String> {
    if !message.contains("No such file or directory") {
        return vec![];
    }
    message
        .split_whitespace()
        .map(|t| t.trim_matches(|c| matches!(c, '"' | '\'' | ',' | ':' | ';' | '(' | ')' | '[' | ']')))
        .filter(|t| t.starts_with('/') && t.len() > 1 && !Path::new(t).exists())
        .map(str::to_string)
        .collect()
}

// ---------- what dpkg knows ----------

// "libc6:amd64, libc6-dev: /usr/lib/x" -> ("/usr/lib/x", "libc6")
fn owner_line(line: &str) -> Option<(String, String)> {
    if line.starts_with("diversion") {
        return None;
    }
    let (packages, path) = line.split_once(": /")?;
    let package = packages.split(',').next().unwrap_or(packages).split(':').next().unwrap_or("").trim().to_string();
    valid_package(&package).then(|| (format!("/{}", path.trim()), package))
}

// The same file under both spellings of a merged /usr (/bin/x and /usr/bin/x).
fn merged_usr(path: &str) -> String {
    match path.strip_prefix("/usr") {
        Some(rest) if ["/bin", "/sbin", "/lib"].iter().any(|d| rest.starts_with(d)) => rest.to_string(),
        _ if ["/bin", "/sbin", "/lib"].iter().any(|d| path.starts_with(d)) => format!("/usr{path}"),
        _ => path.to_string(),
    }
}

// dpkg's own settings can leave files out of every package on purpose (path-exclude
// in /etc/dpkg/dpkg.cfg and dpkg.cfg.d: documentation, translations...). dpkg -V
// reports those as missing, but they are not damage. The last rule that matches wins.
struct PathRules(Vec<(bool, String)>);

impl PathRules {
    fn read() -> PathRules {
        let mut files: Vec<std::path::PathBuf> = vec!["/etc/dpkg/dpkg.cfg".into()];
        if let Ok(dir) = std::fs::read_dir("/etc/dpkg/dpkg.cfg.d") {
            let mut extra: Vec<_> = dir.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
            extra.sort();
            files.extend(extra);
        }
        let mut rules: Vec<(bool, String)> = files.iter().filter_map(|f| std::fs::read_to_string(f).ok()).flat_map(|t| PathRules::parse(&t)).collect();
        // apt hands dpkg options of its own (Dpkg::Options in /etc/apt): the same rules can be there.
        rules.extend(PathRules::parse_apt_options(&run("apt-config", &["dump", "Dpkg::Options"])));
        PathRules(rules)
    }

    // `Dpkg::Options:: "--path-exclude=/usr/share/locale/*";` -> (true, "/usr/share/locale/*")
    fn parse_apt_options(text: &str) -> Vec<(bool, String)> {
        text.lines()
            .filter_map(|l| l.split_once("\"--")?.1.split('"').next())
            .filter_map(|o| o.strip_prefix("path-exclude=").map(|p| (true, p)).or_else(|| o.strip_prefix("path-include=").map(|p| (false, p))))
            .filter(|(_, p)| !p.is_empty())
            .map(|(exclude, p)| (exclude, p.to_string()))
            .collect()
    }

    fn parse(text: &str) -> Vec<(bool, String)> {
        text.lines()
            .map(|l| l.trim().trim_start_matches("--"))
            .filter_map(|l| l.strip_prefix("path-exclude").map(|p| (true, p)).or_else(|| l.strip_prefix("path-include").map(|p| (false, p))))
            .map(|(exclude, rest)| {
                let value = rest.trim_start();
                (exclude, value.strip_prefix('=').unwrap_or(value).trim().to_string())
            })
            .filter(|(_, p)| !p.is_empty())
            .collect()
    }

    fn excludes(&self, path: &str) -> bool {
        self.0.iter().rev().find(|(_, pattern)| glob(pattern, path)).map(|(exclude, _)| *exclude).unwrap_or(false)
    }
}

// fnmatch without special treatment of "/": * is any run of characters, ? is one.
fn glob(pattern: &str, text: &str) -> bool {
    fn go(p: &[u8], t: &[u8]) -> bool {
        match p.split_first() {
            None => t.is_empty(),
            Some((b'*', rest)) => (0..=t.len()).any(|i| go(rest, &t[i..])),
            Some((b'?', rest)) => !t.is_empty() && go(rest, &t[1..]),
            Some((c, rest)) => t.first() == Some(c) && go(rest, &t[1..]),
        }
    }
    go(pattern.as_bytes(), text.as_bytes())
}

fn path_rules() -> &'static PathRules {
    static RULES: std::sync::OnceLock<PathRules> = std::sync::OnceLock::new();
    RULES.get_or_init(PathRules::read)
}

// Documentation and translations do not make a program fail: a package without its manual
// pages or its .mo files works (a computer that has had its languages cleaned lacks them).
const NOT_FUNCTIONAL: &[&str] = &["/usr/share/doc", "/usr/share/man", "/usr/share/info", "/usr/share/locale"];

// Files of a package that are missing or whose content differs from the package (dpkg -V).
// Configuration files, documentation and translations are left out: changing those is not damage.
fn damaged_files(verify: &str, rules: &PathRules) -> Vec<String> {
    verify
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let flags = fields.next()?;
            let rest: Vec<&str> = fields.collect();
            let path = *rest.last()?;
            if !path.starts_with('/') || rest.first() == Some(&"c") || path.ends_with(".pyc") || rules.excludes(path) || NOT_FUNCTIONAL.iter().any(|d| path.starts_with(d)) {
                return None;
            }
            (flags == "missing" || flags.chars().nth(2) == Some('5')).then(|| path.to_string())
        })
        .collect()
}

// Whether the installed version is still in a repository (apt-get --reinstall downloads it).
fn reinstallable(policy: &str) -> bool {
    let mut lines = policy.lines().skip_while(|l| !l.trim_start().starts_with("Version table"));
    lines.next();
    let mut in_installed = false;
    for line in lines {
        let indent = line.len() - line.trim_start().len();
        if indent < 8 {
            in_installed = line.trim_start().starts_with("***");
        } else if in_installed && !line.contains("/var/lib/dpkg/status") {
            return true;
        }
    }
    false
}

#[derive(Default)]
struct PackageCheck {
    damaged: Vec<String>,
    reinstallable: bool,
}

struct Packages {
    checked: HashMap<String, PackageCheck>,
    limit: usize,
    // The package that owns each file asked about (dpkg -S reads its whole database each time).
    owners: HashMap<String, Option<String>>,
}

impl Packages {
    fn new() -> Packages {
        Packages { checked: HashMap::new(), limit: MAX_PACKAGE_CHECKS, owners: HashMap::new() }
    }

    // One dpkg -S for all the files.
    fn find_owners(&mut self, paths: &[String]) {
        let wanted: Vec<&String> = paths.iter().filter(|p| p.starts_with('/') && !self.owners.contains_key(*p)).collect::<HashSet<_>>().into_iter().collect();
        if wanted.is_empty() {
            return;
        }
        let mut args: Vec<&str> = vec!["-S", "--"];
        args.extend(wanted.iter().map(|p| p.as_str()));
        let found: HashMap<String, String> = run("dpkg", &args).lines().filter_map(owner_line).collect();
        for path in wanted {
            let owner = found.get(path).or_else(|| found.get(&merged_usr(path))).cloned();
            self.owners.insert(path.clone(), owner);
        }
    }

    // The package that owns a file, even if the file is gone.
    fn owner(&mut self, path: &str) -> Option<String> {
        self.find_owners(&[path.to_string()]);
        self.owners.get(path).cloned().flatten()
    }

    fn check(&mut self, package: &str) -> Option<&PackageCheck> {
        if !self.checked.contains_key(package) {
            if self.checked.len() >= self.limit {
                return None;
            }
            let damaged = damaged_files(&run("dpkg", &["-V", "--", package]), path_rules());
            let reinstallable = reinstallable(&run("apt-cache", &["policy", package]));
            self.checked.insert(package.to_string(), PackageCheck { damaged, reinstallable });
        }
        self.checked.get(package)
    }
}

// ---------- what systemd reports for a unit ----------

#[derive(Default)]
struct UnitState {
    load: String,
    active: String,
    result: String,
    status: String,
    restarts: u64,
    enabled: String,
    fragment: String,
    // Where a generated unit comes from (the .desktop file of an autostart entry).
    source: String,
    exec: String,
    required_by: String,
}

// "{ path=/usr/bin/foo ; argv[]=/usr/bin/foo -x ; ignore_errors=no ; ... }" -> /usr/bin/foo
fn exec_path(value: &str) -> String {
    value.split_once("path=").map(|(_, r)| r.split(" ;").next().unwrap_or("").trim().to_string()).unwrap_or_default()
}

fn unit_state(unit: &str, scope: Scope) -> UnitState {
    let shown = run_ctl(scope, &["show", "-p", "LoadState", "-p", "ActiveState", "-p", "Result", "-p", "ExecMainStatus", "-p", "NRestarts", "-p", "UnitFileState", "-p", "FragmentPath", "-p", "SourcePath", "-p", "ExecStart", "-p", "RequiredBy", "--", unit]);
    let value = |k: &str| shown.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).unwrap_or("").trim().to_string();
    UnitState {
        load: value("LoadState"),
        active: value("ActiveState"),
        result: value("Result"),
        status: value("ExecMainStatus"),
        restarts: value("NRestarts").parse().unwrap_or(0),
        enabled: value("UnitFileState"),
        fragment: value("FragmentPath"),
        source: value("SourcePath"),
        exec: exec_path(&value("ExecStart")),
        required_by: value("RequiredBy"),
    }
}

// ---------- a group of errors ----------

struct Group {
    unit: Option<String>,
    scope: Scope,
    program: String,
    exe: String,
    count: usize,
    first: i64,
    last: i64,
    this_boot: bool,
    boots: HashSet<String>,
    samples: Vec<String>,
    // Paths the messages say do not exist.
    missing: Vec<String>,
    // Of the entries, how many Debian's logcheck lists as ordinary.
    ordinary: usize,
    first_micros: i64,
    first_boot: String,
    // Earliest it showed up within a boot, in seconds since that boot started.
    earliest_mono: f64,
}

// A unit systemd reports as failed that the journal period says nothing about.
fn failed_unit_group(unit: &str, scope: Scope) -> Group {
    Group {
        unit: Some(unit.to_string()),
        scope,
        program: String::new(),
        exe: String::new(),
        count: 0,
        first: 0,
        last: 0,
        this_boot: true,
        boots: HashSet::new(),
        samples: vec![],
        missing: vec![],
        ordinary: 0,
        first_micros: 0,
        first_boot: String::new(),
        earliest_mono: f64::MAX,
    }
}

fn group_entries(entries: Vec<Entry>, current_boot: &str, logcheck: &Logcheck) -> Vec<Group> {
    let mut groups: HashMap<String, Group> = HashMap::new();
    let mut verdicts: HashMap<(String, String), bool> = HashMap::new();
    for e in entries {
        let ordinary = *verdicts.entry((e.program.clone(), e.message.clone())).or_insert_with(|| logcheck.is_ordinary(&e));
        let key = e.unit.clone().unwrap_or_else(|| format!("program:{}", e.program));
        let g = groups.entry(key).or_insert_with(|| Group {
            unit: e.unit.clone(),
            scope: Scope::System,
            program: e.program.clone(),
            exe: String::new(),
            count: 0,
            first: e.unix,
            last: e.unix,
            this_boot: false,
            boots: HashSet::new(),
            samples: vec![],
            missing: vec![],
            ordinary: 0,
            first_micros: e.micros,
            first_boot: e.boot.clone(),
            earliest_mono: f64::MAX,
        });
        g.count += 1;
        g.ordinary += usize::from(ordinary);
        if e.micros < g.first_micros {
            g.first_micros = e.micros;
            g.first_boot = e.boot.clone();
        }
        g.earliest_mono = g.earliest_mono.min(e.mono_secs);
        g.first = g.first.min(e.unix);
        g.last = g.last.max(e.unix);
        g.this_boot |= e.boot == current_boot;
        g.boots.insert(e.boot.clone());
        if g.exe.is_empty() {
            g.exe = e.exe.clone();
        }
        if g.samples.len() < MAX_SAMPLES && !e.message.is_empty() && !g.samples.contains(&e.message) {
            g.samples.push(e.message.clone());
        }
        for path in missing_paths(&e.message) {
            if !g.missing.contains(&path) && g.missing.len() < 8 {
                g.missing.push(path);
            }
        }
    }
    groups.into_values().collect()
}

fn damage_reasons(packages: &mut Packages, candidates: &[String], missing: &[String]) -> (Vec<Reason>, Vec<String>) {
    let (mut reasons, mut reinstall) = (Vec::new(), Vec::new());
    for package in candidates {
        let Some(check) = packages.check(package) else { continue };
        let (damaged, installable) = (check.damaged.clone(), check.reinstallable);
        let mut files = damaged.clone();
        // A file the log says is not there and that this package owns is damage too.
        files.extend(missing.iter().filter(|m| !path_rules().excludes(m) && packages.owners.get(*m).cloned().flatten().as_deref() == Some(package.as_str()) && !damaged.contains(m)).cloned());
        if files.is_empty() {
            continue;
        }
        let code = if installable { "package_damaged" } else { "package_damaged_unavailable" };
        reasons.push(reason(code, &[("package", package.clone()), ("count", files.len().to_string()), ("example", files[0].clone())]));
        if installable {
            reinstall.push(package.clone());
        }
    }
    (reasons, reinstall)
}

fn candidates_of(packages: &mut Packages, paths: &[&str], missing: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for path in paths.iter().copied().filter(|p| !p.is_empty()).chain(missing.iter().map(String::as_str)) {
        if let Some(package) = packages.owner(path) {
            if !out.contains(&package) {
                out.push(package);
            }
        }
    }
    out
}

fn reinstall_fix(packages: Vec<String>, restart: Option<&str>) -> Fix {
    let mut steps: Vec<Step> = packages.iter().map(|p| Step { unit: p.clone(), action: Action::PackageReinstall }).collect();
    if let Some(unit) = restart {
        steps.push(Step { unit: unit.into(), action: Action::Restart });
    }
    fix("reinstall", &packages.join(", "), "system", steps)
}

// The phase of the boot a time in it falls in, from the phases systemd measured
// for this boot (kernel, then the initial RAM disk, then the system itself).
fn boot_phase(secs: f64, kernel_end: f64, initrd_end: f64) -> &'static str {
    if secs <= kernel_end {
        "kernel"
    } else if secs <= initrd_end {
        "initrd"
    } else {
        "userspace"
    }
}

// The lines the journal logged right before an entry, in the same boot.
fn context_before(boot: &str, micros: i64) -> Vec<String> {
    if boot.is_empty() {
        return vec![];
    }
    let until = format!("--until=@{}.{:06}", (micros - 1).div_euclid(1_000_000), (micros - 1).rem_euclid(1_000_000));
    let out = run("journalctl", &[&format!("_BOOT_ID={boot}"), &until, "-n", "3", "--no-pager", "-q", "-o", "json"]);
    out.lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()).filter_map(|v| v.get("MESSAGE").map(message_text)).filter(|m| !m.is_empty()).map(|m| m.chars().take(200).collect()).collect()
}

// ---------- a user's unit made from an autostart entry ----------

#[derive(Default)]
struct DesktopEntry {
    exec: String,
    try_exec: String,
    flatpak: String,
}

fn read_desktop(text: &str) -> DesktopEntry {
    let mut entry = DesktopEntry::default();
    let mut in_main = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
        } else if in_main {
            if let Some((key, value)) = line.split_once('=') {
                match key.trim() {
                    "Exec" => entry.exec = value.trim().to_string(),
                    "TryExec" => entry.try_exec = value.trim().to_string(),
                    "X-Flatpak" => entry.flatpak = value.trim().to_string(),
                    _ => {}
                }
            }
        }
    }
    entry
}

// The words of an Exec line, with a quoted word kept whole.
fn exec_words(exec: &str) -> Vec<String> {
    let (mut words, mut word, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    for c in exec.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    words.push(std::mem::take(&mut word));
                    any = false;
                }
            }
            c => {
                word.push(c);
                any = true;
            }
        }
    }
    if any {
        words.push(word);
    }
    words
}

// The program an Exec line starts: the first word that is not `env` or a VAR=value.
fn program_of(exec: &str) -> String {
    exec_words(exec).into_iter().find(|w| w != "env" && !w.contains('=')).unwrap_or_default()
}

fn on_path(program: &str) -> bool {
    if program.contains('/') {
        return Path::new(program).exists();
    }
    std::env::var_os("PATH").map(|p| std::env::split_paths(&p).any(|d| d.join(program).exists())).unwrap_or(false)
}

// Some(false) only when flatpak itself says the application is not installed.
fn flatpak_installed(app: &str) -> Option<bool> {
    Command::new("flatpak").args(["info", "--", app]).env("LC_ALL", "C").output().ok().map(|o| o.status.success())
}

fn diagnose_user_unit(g: &Group, state: UnitState, phases: Option<(f64, f64)>) -> Finding {
    let unit = g.unit.clone().unwrap_or_default();
    let mut reasons: Vec<Reason> = Vec::new();
    let mut fixes: Vec<Fix> = Vec::new();
    let failing = state.active == "failed";
    if state.load != "loaded" {
        reasons.push(reason("unit_not_loaded", &[]));
    } else {
        reasons.push(reason("unit_state", &[("state", state.active.clone()), ("result", state.result.clone()), ("status", state.status.clone())]));
        // A unit made from an entry of the user's own autostart folder, whose program is gone.
        let source = std::path::PathBuf::from(&state.source);
        let name = source.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        let own = autostart::autostart_dir().map(|dir| source.parent() == Some(dir.as_path())).unwrap_or(false);
        if failing && own && autostart::valid_entry(&name) {
            let entry = read_desktop(&std::fs::read_to_string(&source).unwrap_or_default());
            let program = if entry.try_exec.is_empty() { program_of(&entry.exec) } else { entry.try_exec.clone() };
            let missing = if !entry.flatpak.is_empty() && flatpak_installed(&entry.flatpak) == Some(false) {
                Some(reason("autostart_flatpak_missing", &[("app", entry.flatpak.clone()), ("file", name.clone())]))
            } else if entry.flatpak.is_empty() && !program.is_empty() && !on_path(&program) {
                Some(reason("autostart_program_missing", &[("program", program), ("file", name.clone())]))
            } else {
                None
            };
            if let Some(why) = missing {
                reasons.push(why);
                fixes.push(fix("remove-autostart", &name, "user", vec![Step { unit: name.clone(), action: Action::RemoveAutostart }]));
            }
        }
    }
    finding(g, "unit", &unit, failing, reasons, fixes, phases)
}

fn diagnose_unit(g: &Group, state: UnitState, packages: &mut Packages, phases: Option<(f64, f64)>) -> Finding {
    let unit = g.unit.clone().unwrap_or_default();
    let mut reasons: Vec<Reason> = Vec::new();
    let mut fixes: Vec<Fix> = Vec::new();
    let mut failing = false;

    if state.load != "loaded" {
        reasons.push(reason("unit_not_loaded", &[]));
    } else {
        let is_failed = state.active == "failed";
        let on_unit = unit.ends_with(".service") || unit.ends_with(".timer");
        let can_change = on_unit && !is_protected(&unit);
        failing = is_failed || state.active == "activating" && state.restarts > 0;
        if is_failed || state.result != "success" && !state.result.is_empty() {
            reasons.push(reason("unit_state", &[("state", state.active.clone()), ("result", state.result.clone()), ("status", state.status.clone())]));
        } else if state.active == "active" {
            reasons.push(reason("active_now", &[]));
        }
        if !state.exec.is_empty() && !Path::new(&state.exec).exists() {
            reasons.push(reason("exec_missing", &[("path", state.exec.clone())]));
        }
        if state.restarts > 0 {
            reasons.push(reason("restarts", &[("count", state.restarts.to_string())]));
        }
        if g.boots.len() >= REPEAT_BOOTS {
            reasons.push(reason("repeats", &[("boots", g.boots.len().to_string())]));
        }
        if !state.required_by.is_empty() {
            reasons.push(reason("required_by", &[("units", state.required_by.split_whitespace().take(4).collect::<Vec<_>>().join(", "))]));
        }

        let candidates = candidates_of(packages, &[&state.fragment, &state.exec, &g.exe], &g.missing);
        if let Some(package) = candidates.first() {
            reasons.push(reason("owner", &[("package", package.clone())]));
        }
        let (damage, reinstall) = damage_reasons(packages, &candidates, &g.missing);
        reasons.extend(damage);
        if !reinstall.is_empty() {
            fixes.push(reinstall_fix(reinstall, (is_failed && can_change).then_some(unit.as_str())));
        } else if is_failed && can_change {
            fixes.push(fix("restart", &unit, "system", vec![Step { unit: unit.clone(), action: Action::Restart }]));
        }
        // Stopping a unit that keeps failing is only offered when nothing needs it.
        let keeps_failing = is_failed || g.boots.len() >= REPEAT_BOOTS && state.active != "active";
        if can_change && state.enabled == "enabled" && keeps_failing && state.required_by.is_empty() {
            fixes.push(fix("disable", &unit, "system", vec![Step { unit: unit.clone(), action: Action::Disable }]));
        }
    }
    finding(g, "unit", &unit, failing, reasons, fixes, phases)
}

fn diagnose_program(g: &Group, packages: &mut Packages, phases: Option<(f64, f64)>) -> Finding {
    let candidates = candidates_of(packages, &[&g.exe], &g.missing);
    let (mut reasons, reinstall) = damage_reasons(packages, &candidates, &g.missing);
    if let Some(package) = candidates.first() {
        reasons.insert(0, reason("owner", &[("package", package.clone())]));
    }
    for path in g.missing.iter().filter(|m| packages.owner(m).is_none()) {
        reasons.push(reason("path_unowned", &[("path", path.clone())]));
    }
    let fixes = if reinstall.is_empty() { vec![] } else { vec![reinstall_fix(reinstall, None)] };
    finding(g, "program", &g.program, false, reasons, fixes, phases)
}

fn finding(g: &Group, subject: &str, name: &str, failing: bool, mut reasons: Vec<Reason>, fixes: Vec<Fix>, phases: Option<(f64, f64)>) -> Finding {
    if let Some((kernel_end, initrd_end)) = phases {
        if g.earliest_mono.is_finite() && g.earliest_mono < f64::MAX {
            reasons.push(reason("phase", &[("phase", boot_phase(g.earliest_mono, kernel_end, initrd_end).into()), ("seconds", format!("{:.1}", g.earliest_mono))]));
        }
    }
    let all_ordinary = g.count > 0 && g.ordinary == g.count;
    if all_ordinary {
        reasons.push(reason("logcheck_ordinary", &[]));
    }
    let kind = if !fixes.is_empty() {
        "repairable"
    } else if failing {
        "failing"
    } else if all_ordinary {
        "ordinary"
    } else {
        "observed"
    };
    Finding {
        id: if g.scope == Scope::User { format!("{subject}:user:{name}") } else { format!("{subject}:{name}") },
        subject: subject.into(),
        name: name.into(),
        kind: kind.into(),
        count: g.count,
        first_unix: (g.count > 0).then_some(g.first),
        last_unix: (g.count > 0).then_some(g.last),
        this_boot: g.this_boot,
        boots: g.boots.len(),
        samples: g.samples.clone(),
        context: vec![],
        reasons,
        fixes,
    }
}

// ---------- the package system itself ----------

// Links of /etc/systemd/system that lead nowhere (what a removed package leaves behind). A link into
// /run, /proc, /sys or /dev may only be missing right now, so it does not count.
fn broken_links() -> Vec<String> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
            if meta.file_type().is_symlink() {
                let Ok(target) = std::fs::read_link(&path) else { continue };
                let target = if target.is_absolute() { target } else { dir.join(target) };
                let text = target.to_string_lossy();
                if ["/run/", "/proc/", "/sys/", "/dev/"].iter().any(|p| text.starts_with(p)) {
                    continue;
                }
                if !target.exists() {
                    out.push(path.to_string_lossy().into_owned());
                }
            } else if meta.is_dir() && depth < 4 {
                walk(&path, depth + 1, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(Path::new("/etc/systemd/system"), 0, &mut out);
    out.sort();
    out
}

// The units installed that ask to be the display manager (Alias=display-manager.service).
fn display_manager_units() -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for dir in ["/usr/lib/systemd/system", "/lib/systemd/system"] {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".service") || names.contains(&name) {
                continue;
            }
            let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
            if text.lines().any(|l| l.trim().replace(' ', "") == "Alias=display-manager.service") {
                names.push(name);
            }
        }
    }
    names.sort();
    names
}

fn system_findings() -> Vec<Finding> {
    let mut out = Vec::new();
    let whole = |id: &str, reasons: Vec<Reason>, fix: Fix| Finding {
        id: format!("system:{id}"),
        subject: "system".into(),
        name: id.into(),
        kind: "repairable".into(),
        count: 0,
        first_unix: None,
        last_unix: None,
        this_boot: true,
        boots: 0,
        samples: vec![],
        context: vec![],
        reasons,
        fixes: vec![fix],
    };
    // Links that point to nothing.
    let links = broken_links();
    if !links.is_empty() {
        let steps = links.iter().take(100).map(|l| Step { unit: l.clone(), action: Action::RemoveLink }).collect();
        out.push(whole("links", vec![reason("broken_links", &[("count", links.len().to_string()), ("example", links[0].clone())])], fix("remove-links", &format!("{}", links.len()), "system", steps)));
    }
    // A graphical system whose display manager was never started: its link is gone.
    let graphical = run_ctl(Scope::System, &["get-default"]).trim() == "graphical.target";
    if graphical && !Path::new("/etc/systemd/system/display-manager.service").exists() {
        let candidates = display_manager_units();
        match candidates.as_slice() {
            [] => {}
            [only] => out.push(whole("display-manager", vec![reason("dm_link_missing", &[("unit", only.clone())])], fix("enable", only, "system", vec![Step { unit: only.clone(), action: Action::Enable }]))),
            several => out.push(Finding {
                id: "system:display-manager".into(),
                subject: "system".into(),
                name: "display-manager".into(),
                kind: "failing".into(),
                count: 0,
                first_unix: None,
                last_unix: None,
                this_boot: true,
                boots: 0,
                samples: vec![],
                context: vec![],
                reasons: vec![reason("dm_link_ambiguous", &[("units", several.join(", "))])],
                fixes: vec![],
            }),
        }
    }
    // Packages left half-installed or half-configured.
    let audit = run("dpkg", &["--audit"]);
    let broken: Vec<&str> = audit.lines().filter(|l| l.starts_with(' ')).map(str::trim).filter_map(|l| l.split_whitespace().next()).collect();
    if !audit.trim().is_empty() {
        let list = if broken.is_empty() { audit.lines().next().unwrap_or("").to_string() } else { broken.join(", ") };
        out.push(whole("dpkg", vec![reason("dpkg_audit", &[("packages", list)])], fix("configure", "dpkg", "system", vec![Step { unit: "system".into(), action: Action::DpkgConfigure }])));
    }
    // Dependencies that do not add up.
    let check = Command::new("apt-get").args(["check", "-o", "Debug::NoLocking=1"]).env("LC_ALL", "C").output();
    if let Ok(o) = check {
        if !o.status.success() {
            let detail = String::from_utf8_lossy(&o.stderr).lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("E: Error")).take(2).collect::<Vec<_>>().join(" ");
            out.push(whole("apt", vec![reason("apt_broken", &[("detail", detail)])], fix("fix-broken", "apt", "system", vec![Step { unit: "system".into(), action: Action::AptFixBroken }])));
        }
    }
    out
}

// Without Debian's list of ordinary messages every message looks alike: it can be installed.
fn logcheck_missing() -> Option<Finding> {
    let policy = run("apt-cache", &["policy", "logcheck-database"]);
    let field = |name: &str| policy.lines().find_map(|l| l.trim().strip_prefix(name)).map(|v| v.trim().to_string()).unwrap_or_default();
    let installable = field("Installed:") == "(none)" && !field("Candidate:").is_empty() && field("Candidate:") != "(none)";
    installable.then(|| Finding {
        id: "system:logcheck".into(),
        subject: "system".into(),
        name: "logcheck-database".into(),
        kind: "observed".into(),
        count: 0,
        first_unix: None,
        last_unix: None,
        this_boot: true,
        boots: 0,
        samples: vec![],
        context: vec![],
        reasons: vec![reason("logcheck_missing", &[])],
        fixes: vec![fix("install", "logcheck-database", "system", vec![Step { unit: "logcheck-database".into(), action: Action::PackageInstall }])],
    })
}

fn diagnose_entries(entries: Vec<Entry>, current_boot: &str, logcheck: &Logcheck, phases: Option<(f64, f64)>) -> Vec<Finding> {
    let mut groups = group_entries(entries, current_boot, logcheck);
    groups.sort_by(|a, b| b.count.cmp(&a.count));
    groups.truncate(MAX_FINDINGS);
    // Whatever systemd says is failed now is looked at even if the period has no error about it.
    let failed = run_ctl(Scope::System, &["--failed", "--plain", "--no-legend", "--no-pager"]);
    for unit in failed.lines().filter_map(|l| l.split_whitespace().next()).filter(|u| is_subject_unit(u)).map(template_of) {
        if !groups.iter().any(|g| g.unit.as_deref() == Some(unit.as_str())) {
            groups.push(failed_unit_group(&unit, Scope::System));
        }
    }
    // The same for the user's own units (the ones made from autostart entries are the usual case).
    let failed_user = run_ctl(Scope::User, &["--failed", "--plain", "--no-legend", "--no-pager"]);
    for unit in failed_user.lines().filter_map(|l| l.split_whitespace().next()).filter(|u| looks_like_unit(u)) {
        groups.push(failed_unit_group(unit, Scope::User));
    }
    // What systemd says about each unit, and who owns every file involved: asked once for all.
    let mut states: Vec<Option<UnitState>> = groups.iter().map(|g| g.unit.as_deref().map(|u| unit_state(u, g.scope))).collect();
    let mut packages = Packages::new();
    let mut files: Vec<String> = Vec::new();
    for (g, state) in groups.iter().zip(&states) {
        files.push(g.exe.clone());
        files.extend(g.missing.iter().cloned());
        // Whose files they are is asked about system units only.
        if let (Some(state), Scope::System) = (state, g.scope) {
            files.push(state.fragment.clone());
            files.push(state.exec.clone());
        }
    }
    packages.find_owners(&files);
    let mut findings: Vec<Finding> = system_findings();
    if logcheck.patterns == 0 {
        findings.extend(logcheck_missing());
    }
    let mut firsts: Vec<(i64, String)> = Vec::new();
    for (g, state) in groups.iter().zip(states.iter_mut()) {
        findings.push(match state.take() {
            Some(state) if g.scope == Scope::User => diagnose_user_unit(g, state, phases),
            Some(state) => diagnose_unit(g, state, &mut packages, phases),
            None => diagnose_program(g, &mut packages, phases),
        });
        firsts.push((g.first_micros, g.first_boot.clone()));
    }
    // What was logged just before, for the first ones that are not known to be ordinary.
    let mut asked = 0;
    for (finding, (micros, boot)) in findings.iter_mut().filter(|f| f.subject != "system").zip(firsts) {
        if finding.kind != "ordinary" && asked < MAX_CONTEXTS {
            finding.context = context_before(&boot, micros);
            asked += 1;
        }
    }
    // What can be repaired first, then what is broken, then what only logged errors.
    let rank = |f: &Finding| match (f.kind.as_str(), f.this_boot) {
        ("repairable", _) => 0,
        ("failing", _) => 1,
        ("ordinary", _) => 4,
        (_, true) => 2,
        _ => 3,
    };
    findings.sort_by(|a, b| rank(a).cmp(&rank(b)).then(b.count.cmp(&a.count)));
    findings
}

fn read_findings(range: &str) -> Vec<Finding> {
    let since = match range {
        "boot" => "-b".to_string(),
        "week" => "--since=-7d".to_string(),
        _ => "--since=-24h".to_string(),
    };
    let out = run("journalctl", &["-p", "3", &since, "--no-pager", "-q", "-o", "json", "-n", &MAX_ENTRIES.to_string()]);
    let current_boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default().trim().replace('-', "");
    // Where each phase of this boot ends, in seconds since the kernel started.
    let phases = read_boot_time().map(|t| {
        let ms = |kind: &str| t.parts.iter().find(|p| p.kind == kind).map(|p| p.ms).unwrap_or(0.0) / 1000.0;
        (ms("kernel"), ms("kernel") + ms("initrd"))
    });
    diagnose_entries(out.lines().filter_map(parse_entry).collect(), &current_boot, &Logcheck::read(LOGCHECK_DIRS), phases)
}

#[tauri::command]
pub async fn diagnose(range: String) -> Result<Vec<Finding>, String> {
    tauri::async_runtime::spawn_blocking(move || read_findings(&range)).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_program_systemd_starts() {
        assert_eq!(exec_path("{ path=/usr/bin/foo ; argv[]=/usr/bin/foo -x ; ignore_errors=no ; start_time=[n/a] }"), "/usr/bin/foo");
        assert_eq!(exec_path(""), "");
    }

    #[test]
    fn finds_files_that_are_missing_or_changed_but_not_configuration() {
        let out = "??5??????   /usr/bin/changed\nmissing     /usr/lib/gone.so\n??5??????  c /etc/edited.conf\nmissing    c /etc/removed.conf\n.M.......   /usr/bin/perms\n??5??????   /usr/lib/x.pyc\n";
        assert_eq!(damaged_files(out, &PathRules(vec![])), vec!["/usr/bin/changed", "/usr/lib/gone.so"]);
        // What dpkg is set to leave out is not damage.
        let out = "missing     /usr/share/cups/templates/a.tmpl\nmissing     /usr/share/cups/doc-root/b.html\nmissing     /usr/share/cups/keep.txt\nmissing     /usr/lib/gone.so\n";
        let rules = PathRules(PathRules::parse("# x\npath-exclude=/usr/share/cups/*\npath-exclude /usr/share/cups/doc-root/*\npath-include=/usr/share/cups/keep*\n"));
        assert_eq!(damaged_files(out, &rules), vec!["/usr/share/cups/keep.txt", "/usr/lib/gone.so"]);
        // Nor is a package without its documentation or its translations.
        assert!(damaged_files("missing     /usr/share/man/man1/x.1.gz\nmissing     /usr/share/doc/x\nmissing     /usr/share/locale/de/LC_MESSAGES/sudo.mo\n", &PathRules(vec![])).is_empty());
    }

    #[test]
    fn reads_the_path_rules_apt_gives_to_dpkg() {
        let dump = "Dpkg::Options \"\";\nDpkg::Options:: \"--force-confdef\";\nDpkg::Options:: \"--path-exclude=/usr/share/help/*\";\nDpkg::Options:: \"--path-include=/usr/share/help/en/*\";\n";
        let rules = PathRules(PathRules::parse_apt_options(dump));
        assert_eq!(rules.0, vec![(true, "/usr/share/help/*".to_string()), (false, "/usr/share/help/en/*".to_string())]);
        assert!(rules.excludes("/usr/share/help/de/x"));
        assert!(!rules.excludes("/usr/share/help/en/x"));
        assert!(PathRules::parse_apt_options("").is_empty());
    }

    #[test]
    fn reads_who_owns_a_file_whatever_the_spelling() {
        assert_eq!(owner_line("libc6:amd64, libc6-dev: /usr/lib/x.so"), Some(("/usr/lib/x.so".into(), "libc6".into())));
        assert_eq!(owner_line("diversion by dash from: /bin/sh"), None);
        assert_eq!(merged_usr("/usr/bin/x"), "/bin/x");
        assert_eq!(merged_usr("/usr/sbin/x"), "/sbin/x");
        assert_eq!(merged_usr("/sbin/x"), "/usr/sbin/x");
        assert_eq!(merged_usr("/etc/x"), "/etc/x");
    }

    #[test]
    fn reads_the_program_of_an_autostart_entry() {
        let text = "[Desktop Entry]\nName=Emote\nExec=/usr/bin/flatpak run --command=emote com.tomjwatson.Emote\nX-Flatpak=com.tomjwatson.Emote\n[Desktop Action x]\nExec=other\n";
        let entry = read_desktop(text);
        assert_eq!((entry.flatpak.as_str(), entry.exec.as_str()), ("com.tomjwatson.Emote", "/usr/bin/flatpak run --command=emote com.tomjwatson.Emote"));
        assert_eq!(program_of("env FOO=1 \"/opt/x y/app\" --flag"), "/opt/x y/app");
        assert_eq!(program_of("env FOO=1 myapp %U"), "myapp");
        assert!(on_path("sh"));
        assert!(!on_path("definitely-not-a-program-xyz"));
        assert!(!on_path("/definitely/not/here"));
    }

    #[test]
    fn groups_the_instances_of_a_template() {
        assert_eq!(template_of("polkit-agent-helper@0-4097-3099_12677-1002.service"), "polkit-agent-helper@.service");
        assert_eq!(template_of("cups.service"), "cups.service");
    }

    #[test]
    fn tells_if_the_installed_version_can_be_downloaded() {
        let both = "pkg:\n  Installed: 1.2\n  Candidate: 1.3\n  Version table:\n     1.3 500\n        500 http://deb.example/debian trixie/main amd64 Packages\n *** 1.2 100\n        100 /var/lib/dpkg/status\n        500 http://deb.example/debian trixie/main amd64 Packages\n";
        assert!(reinstallable(both));
        let local = "pkg:\n  Installed: 1.2\n  Candidate: 1.3\n  Version table:\n     1.3 500\n        500 http://deb.example/debian trixie/main amd64 Packages\n *** 1.2 100\n        100 /var/lib/dpkg/status\n";
        assert!(!reinstallable(local));
        assert!(!reinstallable(""));
    }

    #[test]
    fn takes_the_unit_a_message_is_about() {
        let line = r#"{"__REALTIME_TIMESTAMP":"1000000","_BOOT_ID":"b","_SYSTEMD_UNIT":"init.scope","UNIT":"cups.service","MESSAGE":"Failed to start cups.service"}"#;
        assert_eq!(parse_entry(line).unwrap().unit.as_deref(), Some("cups.service"));
        let session = r#"{"__REALTIME_TIMESTAMP":"1000000","_SYSTEMD_UNIT":"user@1000.service","SYSLOG_IDENTIFIER":"app","MESSAGE":"x"}"#;
        assert_eq!(parse_entry(session).unwrap().unit, None);
    }

    #[test]
    fn only_paths_that_are_missing_count() {
        assert_eq!(missing_paths("cannot open \"/nonexistent/dir/file\": No such file or directory"), vec!["/nonexistent/dir/file"]);
        assert!(missing_paths("/etc/passwd: Permission denied").is_empty());
        assert!(missing_paths("/etc/passwd: No such file or directory").is_empty());
    }

    fn entry(unit: Option<&str>, program: &str, boot: &str, unix: i64, message: &str) -> Entry {
        Entry { unix, micros: unix * 1_000_000, mono_secs: 1.0, pid: "7".into(), boot: boot.into(), unit: unit.map(str::to_string), program: program.into(), exe: String::new(), message: message.into() }
    }

    #[test]
    fn places_a_time_in_the_phase_of_the_boot() {
        assert_eq!(boot_phase(0.1, 1.1, 3.5), "kernel");
        assert_eq!(boot_phase(1.8, 1.1, 3.5), "initrd");
        assert_eq!(boot_phase(16.2, 1.1, 3.5), "userspace");
    }

    #[test]
    fn takes_the_syslog_header_off_a_logcheck_pattern() {
        assert_eq!(without_syslog_header(r"^\w{3} [ :0-9]{11} [._[:alnum:]-]+ named\[[0-9]+\]: ok$").as_deref(), Some(r"^named\[[0-9]+\]: ok$"));
        assert_eq!(without_syslog_header(r"^\w{3} [ :[:digit:]]{11} [._[:alnum:]-]+ kernel: x$").as_deref(), Some("^kernel: x$"));
        assert_eq!(without_syslog_header(r"^(\w{3} [ :[:digit:]]{11}|[0-9T:.+-]{32}) [._[:alnum:]-]+ named\[[[:digit:]]+\]: ok$").as_deref(), Some(r"^named\[[[:digit:]]+\]: ok$"));
        assert_eq!(without_syslog_header("^something else$"), None);
    }

    #[test]
    fn matches_what_logcheck_lists_as_ordinary() {
        let dir = std::env::temp_dir().join(format!("soplos-logcheck-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("ignore.d.server")).unwrap();
        std::fs::write(dir.join("ignore.d.server/demo"), "# c\n^\\w{3} [ :0-9]{11} [._[:alnum:]-]+ demo\\[[0-9]+\\]: started( [a-z]+)?$\n^\\w{3} [ :0-9]{11} [._[:alnum:]-]+ kernel: (\\[[ 0-9.]+\\] )?usb [0-9.-]+: new device$\n").unwrap();
        let logcheck = Logcheck::read(&[dir.to_str().unwrap()]);
        assert_eq!(logcheck.patterns, 2);
        assert!(logcheck.is_ordinary(&entry(None, "demo", "b", 1, "started fast")));
        assert!(!logcheck.is_ordinary(&entry(None, "demo", "b", 1, "crashed")));
        assert!(logcheck.is_ordinary(&entry(None, "kernel", "b", 1, "usb 1-1: new device")));
        assert_eq!(Logcheck::read(&["/nonexistent"]).patterns, 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn groups_by_unit_or_by_program() {
        let e = |unit: Option<&str>, program: &str, boot: &str, unix: i64| entry(unit, program, boot, unix, "boom");
        let groups = group_entries(vec![e(Some("a.service"), "a", "b1", 10), e(Some("a.service"), "a", "b2", 20), e(None, "kernel", "b2", 30)], "b2", &Logcheck { sets: vec![], patterns: 0 });
        assert_eq!(groups.len(), 2);
        let a = groups.iter().find(|g| g.unit.is_some()).unwrap();
        assert_eq!((a.count, a.first, a.last, a.boots.len(), a.this_boot), (2, 10, 20, 2, true));
    }

    // Prints what the diagnosis finds on the machine it runs on:
    // cargo test diagnose_this_machine -- --ignored --nocapture
    #[test]
    #[ignore]
    fn diagnose_this_machine() {
        println!("{}", serde_json::to_string_pretty(&read_findings("week")).unwrap());
    }
}
