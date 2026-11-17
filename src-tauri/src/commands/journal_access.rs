// Whether this session can read the whole system journal. The history of
// earlier boots comes from entries systemd (PID 1) logs, which a user only sees
// as a member of systemd-journal or adm. Joining a group takes effect at
// the next login: until then the group is in /etc/group but not in the session.

use serde::Serialize;

// The group the button adds the user to: the one made for reading the journal.
pub const GROUP: &str = "systemd-journal";
// The groups Debian lets read the system journal (/usr/lib/tmpfiles.d/systemd.conf).
// Not wheel: upstream systemd grants it, Debian does not, and the Soplos
// installer puts every user in wheel.
const READERS: [&str; 2] = ["systemd-journal", "adm"];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalAccess {
    // The session can read the system journal now.
    pub granted: bool,
    // Already a member in /etc/group, but the session started before: it
    // needs a new login (or a restart) to count.
    pub pending: bool,
    // The login name of the user, for the request.
    pub user: String,
}

// Login names as useradd accepts them, never something that reads as an option.
pub fn valid_user_name(name: &str) -> bool {
    name.len() <= 32
        && name.chars().next().map(|c| c.is_ascii_lowercase() || c == '_').unwrap_or(false)
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.'))
}

// The login name of a uid, from /etc/passwd.
pub fn user_name(uid: u32) -> Option<String> {
    let passwd = std::fs::read_to_string("/etc/passwd").ok()?;
    passwd.lines().find_map(|line| {
        let fields: Vec<&str> = line.split(':').collect();
        (fields.len() > 2 && fields[2].parse::<u32>().ok() == Some(uid)).then(|| fields[0].to_string())
    })
}

// "Uid:\t1000\t1000\t1000\t1000" or "Groups:\t24 25 27" of /proc/self/status.
fn status_numbers(status: &str, key: &str) -> Vec<u32> {
    status.lines().find_map(|l| l.strip_prefix(key)).map(|rest| rest.split_whitespace().filter_map(|n| n.parse().ok()).collect()).unwrap_or_default()
}

// (gid, members) of each reader group in /etc/group.
fn reader_groups(group_file: &str) -> Vec<(u32, Vec<String>)> {
    group_file
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split(':').collect();
            if fields.len() < 4 || !READERS.contains(&fields[0]) {
                return None;
            }
            Some((fields[2].parse().ok()?, fields[3].split(',').filter(|m| !m.is_empty()).map(str::to_string).collect()))
        })
        .collect()
}

fn decide(uid: u32, session_groups: &[u32], groups: &[(u32, Vec<String>)], user: &str) -> (bool, bool) {
    let granted = uid == 0 || groups.iter().any(|(gid, _)| session_groups.contains(gid));
    let member = groups.iter().any(|(_, members)| members.iter().any(|m| m == user));
    (granted, !granted && member)
}

fn check() -> JournalAccess {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let uid = status_numbers(&status, "Uid:").first().copied().unwrap_or(u32::MAX);
    let mut session = status_numbers(&status, "Groups:");
    session.extend(status_numbers(&status, "Gid:").first());
    let user = user_name(uid).unwrap_or_default();
    let groups = reader_groups(&std::fs::read_to_string("/etc/group").unwrap_or_default());
    let (granted, pending) = decide(uid, &session, &groups, &user);
    JournalAccess { granted, pending, user }
}

#[tauri::command]
pub async fn journal_access() -> Result<JournalAccess, String> {
    tauri::async_runtime::spawn_blocking(check).await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUPS: &str = "root:x:0:\nadm:x:4:syslog\nsudo:x:27:soplos\nwheel:x:998:soplos\nsystemd-journal:x:999:\n";

    #[test]
    fn reads_the_groups_that_open_the_journal() {
        let groups = reader_groups(GROUPS);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0], (4, vec!["syslog".to_string()]));
        assert_eq!(groups[1], (999, vec![]));
    }

    #[test]
    fn tells_granted_from_waiting_for_a_new_login() {
        let groups = reader_groups(GROUPS);
        assert_eq!(decide(1000, &[27, 1000], &groups, "soplos"), (false, false));
        // wheel, where the Soplos installer puts every user, does not open the journal on Debian.
        assert_eq!(decide(1000, &[998, 1000], &groups, "soplos"), (false, false));
        assert_eq!(decide(1000, &[999, 1000], &groups, "soplos"), (true, false));
        assert_eq!(decide(0, &[0], &groups, "root"), (true, false));
        let added = reader_groups("systemd-journal:x:999:soplos\n");
        assert_eq!(decide(1000, &[27, 1000], &added, "soplos"), (false, true));
    }

    #[test]
    fn accepts_only_plain_login_names() {
        assert!(valid_user_name("soplos"));
        assert!(valid_user_name("ana.perez-2"));
        assert!(!valid_user_name("-G"));
        assert!(!valid_user_name("Soplos"));
        assert!(!valid_user_name("a b"));
        assert!(!valid_user_name(""));
    }

    #[test]
    fn reads_the_numbers_of_the_status() {
        let status = "Name:\tx\nUid:\t1000\t1000\t1000\t1000\nGid:\t1000\t1000\t1000\t1000\nGroups:\t24 27 999 \n";
        assert_eq!(status_numbers(status, "Uid:")[0], 1000);
        assert_eq!(status_numbers(status, "Groups:"), vec![24, 27, 999]);
    }
}
