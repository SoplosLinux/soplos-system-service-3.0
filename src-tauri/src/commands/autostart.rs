// Autostart entries of the user (~/.config/autostart/*.desktop). systemd turns each one into
// a unit (app-<name>@autostart.service) every time the session starts, so a unit made from an
// entry whose program no longer exists fails at every login and cannot be deleted: only the
// entry can. It is deleted for good: the program it started is gone, so there is nothing to
// put back. Everything here is the user's own files; nothing needs a password.

use std::path::{Path, PathBuf};
use std::process::Command;

fn config_base() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
}

pub fn autostart_dir() -> Option<PathBuf> {
    config_base().map(|b| b.join("autostart"))
}

/// The name of an entry: a plain file name, no folders.
pub fn valid_entry(name: &str) -> bool {
    name.ends_with(".desktop") && name.len() <= 200 && !name.starts_with('.') && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '@' | '+'))
}

fn remove_in(autostart: &Path, name: &str) -> Result<(), String> {
    if !valid_entry(name) {
        return Err(format!("Invalid autostart entry: {name}"));
    }
    let source = autostart.join(name);
    // Only a plain file of the user's own folder: never a link, never something else.
    match std::fs::symlink_metadata(&source) {
        Ok(meta) if meta.is_file() => {}
        _ => return Err(format!("{name} is not in the autostart folder")),
    }
    std::fs::remove_file(&source).map_err(|e| e.to_string())
}

// What systemd names the unit it makes from an entry: app-<escaped name>@autostart.service.
fn unit_of(name: &str) -> Option<String> {
    let id = name.strip_suffix(".desktop")?;
    let out = Command::new("systemd-escape").arg("--").arg(id).output().ok()?;
    let escaped = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !escaped.is_empty()).then(|| format!("app-{escaped}@autostart.service"))
}

// The generator runs again on a reload; the failed state of the old unit is then cleared.
fn refresh(name: &str) {
    let _ = Command::new("systemctl").args(["--user", "daemon-reload"]).output();
    if let Some(unit) = unit_of(name) {
        let _ = Command::new("systemctl").args(["--user", "reset-failed", "--", &unit]).output();
    }
}

pub fn remove(name: &str) -> Result<(), String> {
    remove_in(&autostart_dir().ok_or("No home folder")?, name)?;
    refresh(name);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("soplos-autostart-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn only_plain_entry_names_are_accepted() {
        assert!(valid_entry("com.tomjwatson.Emote.desktop"));
        assert!(valid_entry("it.mijorus.smile.desktop"));
        assert!(!valid_entry("../x.desktop"));
        assert!(!valid_entry("a/b.desktop"));
        assert!(!valid_entry(".hidden.desktop"));
        assert!(!valid_entry("notes.txt"));
        assert!(!valid_entry("a b.desktop"));
    }

    #[test]
    fn deletes_an_entry_and_nothing_else() {
        let root = scratch("delete");
        std::fs::write(root.join("x.desktop"), "[Desktop Entry]\nExec=x\n").unwrap();
        std::fs::write(root.join("keep.desktop"), "y").unwrap();
        remove_in(&root, "x.desktop").unwrap();
        assert!(!root.join("x.desktop").exists());
        assert!(root.join("keep.desktop").exists());
        // Nothing left to delete.
        assert!(remove_in(&root, "x.desktop").is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn never_follows_a_link() {
        let root = scratch("link");
        let auto = root.join("autostart");
        std::fs::create_dir_all(&auto).unwrap();
        std::fs::write(root.join("real.desktop"), "x").unwrap();
        std::os::unix::fs::symlink(root.join("real.desktop"), auto.join("link.desktop")).unwrap();
        assert!(remove_in(&auto, "link.desktop").is_err());
        assert!(root.join("real.desktop").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
