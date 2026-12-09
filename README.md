# Soplos System Service 3.0

![Version](https://img.shields.io/badge/version-3.0.0--1-blue)
![License](https://img.shields.io/badge/license-GPL--3.0--or--later-green)
![Platform](https://img.shields.io/badge/platform-Linux-lightgrey)
![Tauri](https://img.shields.io/badge/Tauri-2-orange)
![Rust](https://img.shields.io/badge/Rust-1.80+-orange)
![Svelte](https://img.shields.io/badge/Svelte-4-red)

Systemd service manager for Soplos Linux.

Shows what the systemd services of the computer are doing and lets you control them without the command line: start, stop, restart, enable and disable services and timers, read the logs, see what slows the boot down, and find out what is broken and repair it. Every change is recorded and can be undone.

## Screenshots

| | |
|---|---|
| ![Overview](src-tauri/resources/screenshots/screenshot01.png) Overview: the state of the services at a glance | ![Services](src-tauri/resources/screenshots/screenshot02.png) Services: control, enable and inspect each one |
| ![Timers](src-tauri/resources/screenshots/screenshot03.png) Timers: the scheduled tasks, when they run and how often | ![Logs](src-tauri/resources/screenshots/screenshot04.png) Logs: the journal of the whole system or of one service |
| ![Diagnosis](src-tauri/resources/screenshots/screenshot05.png) Diagnosis: what is broken and what can be repaired | ![Optimization](src-tauri/resources/screenshots/screenshot06.png) Optimization: suggestions to turn off what this computer does not need |
| ![Boot analysis](src-tauri/resources/screenshots/screenshot07.png) Boot analysis: how long the system takes to boot and what slows it down | ![History](src-tauri/resources/screenshots/screenshot08.png) History of every change, with undo |

## Pages

- **Overview**: services running, inactive and failed, boot time, timers, memory use, and the errors the system logged in the last 24 hours.
- **Services**: every system and user service, with its state, memory and description. Start, stop, restart, enable and disable them, and read what `systemctl status` shows. Units the system needs to work are protected and cannot be stopped or disabled from here.
- **Timers**: the scheduled tasks, when they last ran and when they run next.
- **Logs**: the journal of the whole system or of one service, with a search box and export to a file.
- **Diagnosis**: see below.
- **Optimization**: suggestions to turn off what this computer does not need, each with the reason.
- **Boot analysis**: how long the last boots took, which phase and which services were slowest, and the critical chain. The earlier boots are read from the system journal: when your user is not in the `systemd-journal` group, a button adds it (administrator password), and the history shows after restarting the session.
- **History**: every change made from the program, with the result, and an Undo button where the change can be reverted.

## Diagnosis

It starts from what systemd and the package system report, not from the text of a log message, so it works the same on any computer and nothing in it is a list of known messages.

- **What is broken** is only what was measured: a unit systemd reports as failed, a program a unit starts that does not exist, files of a package that are missing or differ from the package (`dpkg -V`; files dpkg is configured to leave out, and documentation, are not damage), half-installed packages (`dpkg --audit`) and broken dependencies (`apt-get check`).
- **Why** comes from the same data: the state and result systemd gives, how many boots it fails in, the package that owns the files involved, the phase of the boot, and the lines the journal logged just before.
- **Repairs** use Debian's own tools and always show what will change first: reinstall a package, finish configuring packages (`dpkg --configure -a`), fix broken dependencies (`apt-get -f install`), restart or disable a unit. A reinstall is only offered when the package is damaged and the installed version is still in a repository.
- **Errors in the log with nothing wrong behind them** (no failed unit, no damaged package) are counted in a folded block, not shown as warnings. If Debian's `logcheck-database` is installed, the messages it lists as normal are recognized; the program offers to install it when it is missing.

When something has no repair, it says so.

## Architecture

Version 3.0 is a ground-up rewrite of Soplos System Service. The original application was written in Python 3 with GTK3. This version uses **Tauri 2**: a Rust backend and a Svelte 4 + Tailwind CSS frontend, rendered through the system's WebKitGTK.

```
soplos-system-service-3.0/
├── src/                        # Svelte 4 frontend
│   ├── i18n/                   # 8-language dictionaries (en, es, fr, de, pt, it, ro, ru)
│   └── lib/                    # Shared components and pages
├── src-tauri/                  # Tauri 2 / Rust backend
│   ├── src/
│   │   └── commands/
│   │       └── privileged.rs   # Polkit-gated helper (validates before running as root)
│   └── resources/
│       ├── appstream/          # AppStream metainfo (org.soplos.systemservice.metainfo.xml)
│       ├── debian/             # Desktop entry, DEP-5 copyright, manpage
│       ├── polkit/             # Polkit action (org.soplos.systemservice.policy)
│       └── screenshots/        # Application screenshots
└── package.sh                  # Build and package script
```

**Security model**: reading is done without privileges. Everything that needs root goes through one polkit-gated helper (`privileged.rs`) that receives named steps, never scripts, validates each one on the user's side, and validates it again as root before running it with a fixed command line, never through a shell. Several steps travel in one `pkexec` call, so one password covers a whole repair.

**History**: `~/.local/share/soplos-system-service/history.json`.

## Installation

```bash
sudo apt install soplos-system-service
```

Open Soplos System Service from the applications menu. Press **F1** for the About dialog.

## Keyboard shortcuts

| Shortcut | Action |
|---|---|
| F1 | About |
| F5 | Reload the page |
| Ctrl+I | Show or hide the notes of the page |
| Ctrl+Tab / Ctrl+Shift+Tab | Next or previous page |
| Ctrl+Q | Quit |

## Manual page

```bash
man soplos-system-service
```

## Building from source

Requirements: Rust 1.80+, Node.js 18+, `cargo-tauri` (Tauri CLI), WebKitGTK 4.1, `pkexec`.

```bash
git clone https://github.com/SoplosLinux/soplos-system-service-3.0.git
cd soplos-system-service-3.0
npm install
npm run tauri build
```

The `.deb` package is generated in `src-tauri/target/release/bundle/deb/`.

To build and package with the helper script:

```bash
bash package.sh
```

## Languages

The interface is available in English, Spanish, German, French, Italian, Portuguese, Romanian and Russian. It starts in the system language and falls back to English.

## License

GPL-3.0-or-later. Copyright © 2026 Sergi Perich. See `LICENSE`.
