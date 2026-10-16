// Desktop environment and display protocol of the running session, shown in
// the sidebar footer.

use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentInfo {
    // gnome | kde | xfce | unknown
    pub desktop_environment: &'static str,
    // wayland | x11 | unknown
    pub display_protocol: &'static str,
}

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_default().to_lowercase()
}

fn desktop_environment() -> &'static str {
    let desktop = var("XDG_CURRENT_DESKTOP");
    if desktop.contains("gnome") || std::env::var_os("GNOME_DESKTOP_SESSION_ID").is_some() {
        "gnome"
    } else if desktop.contains("kde") || desktop.contains("plasma") || std::env::var_os("KDE_SESSION_VERSION").is_some() {
        "kde"
    } else if desktop.contains("xfce") {
        "xfce"
    } else {
        "unknown"
    }
}

fn display_protocol() -> &'static str {
    match var("XDG_SESSION_TYPE").as_str() {
        "wayland" => "wayland",
        "x11" => "x11",
        _ if std::env::var_os("DISPLAY").is_some() => "x11",
        _ => "unknown",
    }
}

#[tauri::command]
pub fn get_environment_info() -> EnvironmentInfo {
    EnvironmentInfo { desktop_environment: desktop_environment(), display_protocol: display_protocol() }
}
