use std::fs;
use std::process::Command;

/// True when the process runs inside a virtual machine.
///
/// WebKitGTK's DMA-BUF renderer fails silently on virtual GPUs (VMware,
/// VirtualBox, QEMU/KVM, Hyper-V) and leaves the window blank, so main()
/// uses this to force `WEBKIT_DISABLE_DMABUF_RENDERER=1`.
pub fn is_running_in_vm() -> bool {
    detect_virt_via_dmi() || detect_virt_via_systemd()
}

fn detect_virt_via_dmi() -> bool {
    const NEEDLES: [&str; 6] = ["vmware", "virtualbox", "qemu", "kvm", "xen", "innotek"];
    ["sys_vendor", "product_name", "bios_vendor"].iter().any(|file| {
        fs::read_to_string(format!("/sys/class/dmi/id/{file}"))
            .map(|content| {
                let content = content.to_lowercase();
                NEEDLES.iter().any(|needle| content.contains(needle))
            })
            .unwrap_or(false)
    })
}

fn detect_virt_via_systemd() -> bool {
    Command::new("systemd-detect-virt").output().map(|o| o.status.success()).unwrap_or(false)
}

/// Falls back to GTK's built-in input method when IBus is selected but its
/// daemon cannot be reached; otherwise GTK queues every key press waiting for
/// IBus and nothing can be typed. Must run before GTK starts.
pub fn fix_unreachable_input_method() {
    if std::env::var("GTK_IM_MODULE").map(|v| v != "ibus").unwrap_or(true) || ibus_reachable() {
        return;
    }
    std::env::set_var("GTK_IM_MODULE", "gtk-im-context-simple");
}

// "unix:path=/run/user/1000/ibus/...,guid=..." -> the socket path.
fn socket_of(address: &str) -> Option<String> {
    let rest = address.strip_prefix("unix:")?;
    rest.split(',').find_map(|part| part.strip_prefix("path=")).map(str::to_string)
}

fn socket_exists(address: &str) -> bool {
    socket_of(address).map(|p| std::path::Path::new(&p).exists()).unwrap_or(false)
}

fn ibus_reachable() -> bool {
    if let Ok(address) = std::env::var("IBUS_ADDRESS") {
        return socket_exists(&address);
    }
    let Some(home) = std::env::var_os("HOME") else { return false };
    let Ok(entries) = fs::read_dir(std::path::Path::new(&home).join(".config/ibus/bus")) else { return false };
    entries.flatten().any(|entry| {
        fs::read_to_string(entry.path())
            .ok()
            .and_then(|c| c.lines().find_map(|l| l.strip_prefix("IBUS_ADDRESS=").map(str::to_string)))
            .map(|a| socket_exists(&a))
            .unwrap_or(false)
    })
}
