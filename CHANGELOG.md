# Changelog

All notable changes to Soplos System Service are documented in this file.

## [3.0.0-1] - 2026-12-09

### Changed

- The fixed hero banner now uses the same layout as the other 3.0 Soplos
  applications: the active page icon, title and description stay at the head
  of the window, the window controls float at the top right, and page content
  scrolls below the banner. Notes and Reload stay in the banner controls.
- The screenshot set has been updated.

### Fixed

- On virtual machines, WebKitGTK 2.54 keeps the renderer active and uses
  shared-memory DMA-BUF instead of disabling DMA-BUF, avoiding blank or
  partially painted windows.

## [3.0.0] - 2026-11-16

First stable release.

### Added

- Boot analysis has a button to add the user to the `systemd-journal` group when the system journal cannot be read, so the history of the earlier boots is shown. It asks for the administrator password once, only adds the user who asked, and warns that the session or the computer must be restarted for it to take effect. Until then, the card says so instead of the button. The change is written in the history.

## [3.0.0-8-beta] - 2026-11-04

### Fixed

- The application metadata points to the launcher that the package installs, `soplos-system-service.desktop`, so the software centers link the entry of the menu with the program.
- The manual page of the program is the same text in the project and in the package.

## [3.0.0-7-beta] - 2026-10-29

### Changed

- The window no longer has the frame of the system: it is a card with rounded corners and its own minimize, maximize and close buttons at the top right. It can be moved from the top strip, the banner and the side bar, and double click on the strip maximizes it. The rounded corners need a compositing manager running, as the one of Xfce, Plasma or GNOME.

## [3.0.0-6-beta] - 2026-10-28

### Changed

- New application icon, in the sizes of the package, the window and the interface.
- New hero image, with the circuit style of the other Soplos 3.0 programs.
- New screenshots of every page, taken with the interface in English.

## [3.0.0-5-beta] - 2026-10-23

### Added

- The window follows the light or dark theme of the desktop. It starts in the theme of the desktop and notices when it changes. The theme is read from the XDG portal and, when that says nothing, from each desktop: the colors of `kdeglobals` on Plasma, the name of the GTK theme on Xfce (a guess from words such as "dark") and the color scheme of GNOME. The button of the sidebar still switches the theme and keeps what it chose; switching to the theme the desktop has goes back to following it.

## [3.0.0-4-beta] - 2026-10-22

### Added

- `CHANGELOG.md` is installed as `/usr/share/doc/soplos-system-service/changelog.gz`.
- AppStream metainfo: categories and keywords in the eight languages, the same ones as the desktop entry.
- The Debian copyright now declares Lucide (ISC), used for the interface icons.
- Four more screenshots (`screenshot05` to `screenshot08`: Diagnosis, Optimization, Boot analysis and History) are packaged to `/usr/share/doc/soplos-system-service/screenshots/` and listed in the README and the AppStream metainfo, with captions in the eight languages. All eight pages are now shown.

### Changed

- Manual page installed compressed, as `/usr/share/man/man1/soplos-system-service.1.gz`.

### Fixed

- AppStream metainfo: the developer and project group identifiers were `org.soploslinux`. They are now `org.soplos`, matching the soplos.org domain and the other Soplos apps. The developer name is now Sergi Perich, like the other apps, instead of Soplos Linux.
- The captions of `screenshot03` and `screenshot04` in the README and the metainfo described Diagnosis and History, but the images show Timers and Logs. Each screenshot now has the caption of the page it shows.

### Removed

- `docs/mockup/`, an unused HTML mockup.

## [3.0.0-3-beta] - 2026-10-19

### Added

- Unix manual page `soplos-system-service(1)`, installed to `/usr/share/man/man1/`.
- Screenshots packaged to `/usr/share/doc/soplos-system-service/`.
- Desktop entry translated to 8 languages (en, es, fr, de, pt, it, ro, ru): `GenericName`, `Comment` and `Keywords`.
- AppStream metainfo translated to 8 languages: `name`, `summary`, `description` and screenshot captions.

### Changed

- README updated with badges, architecture tree, security model, keyboard shortcuts table, `man` usage and build instructions.
- CHANGELOG updated with this entry.

## [3.0.0-2-beta] - 2026-10-16

### Added

- Orphaned services. A user's service made from an autostart entry (`~/.config/autostart/*.desktop`) whose program is gone, such as a Flatpak that was uninstalled, failed at every login and could not be stopped or deleted, because systemd makes the unit again from the entry each time. Diagnosis finds it (the unit has failed, the entry names a Flatpak that flatpak says is not installed or a program that does not exist) and deletes the entry, and the Services page shows an "Remove orphaned service" button on it. The entry is deleted for good: its program no longer exists, so there is nothing to put back. The privileged side is not involved; it is the user's own file and only a plain file of the autostart folder is ever deleted.
- Diagnosis finds the links of `/etc/systemd/system` that point to nothing (what a removed service leaves behind) and deletes them. The privileged helper looks at each one again as root and refuses anything that is not a link, that leads somewhere, or that is outside `/etc/systemd/system`. Links into `/run`, `/proc`, `/sys` and `/dev` are left alone, because they may only be missing at that moment.
- Diagnosis finds a graphical system whose display manager is not started because `/etc/systemd/system/display-manager.service` is missing, and enables the installed display manager (the unit with `Alias=display-manager.service`) to put it back. When several are installed it says so and offers nothing.
- Diagnosis looks at the user's failed units too, not only the system's, so the page no longer says everything works while the Services page shows failed units.

### Changed

- The Diagnosis verdict (everything works) now also requires no broken links, no failed user units and a display manager that is linked.

### Fixed

- Diagnosis reported a package as damaged when only its translations were missing (`sudo`, on a computer whose languages had been cleaned) and offered to reinstall it, which did not clear it. Translations (`/usr/share/locale`) are now left out of the check like documentation, and the rules apt gives to dpkg (`Dpkg::Options` in `/etc/apt`) are read as well as those of `/etc/dpkg`.

## [3.0.0-1-beta] - 2026-10-15

### Fixed

- Applying a selection on the Optimization page failed with "Invalid unit name: cups.socket". The page sends the sockets and paths that start a service (`cups.socket`, `cups.path`, `rpcbind.socket`, `snapd.socket`) together with the service, and the privileged helper only accepted `.service` and `.timer` units, so the whole request was refused before anything ran. It now accepts `.socket` and `.path` units.
- The sockets and paths that start a protected unit are protected too (`dbus.socket`, `systemd-udevd-control.socket`, `systemd-journald-dev-log.socket`...), so accepting them does not let anyone switch off what the system needs.

## [3.0.0-beta] - 2026-10-15

### Added

- Diagnosis page rebuilt from scratch. It starts from the units systemd reports as failed and from the state of the package system, not from the text of the log. For each unit it reports the state and result systemd gives, whether the program it starts exists, how many boots it fails in, the package that owns its files and whether that package is damaged (`dpkg -V`), the phase of the boot and the lines logged just before.
- Repairs with Debian's own tools, each shown before it is applied: reinstall a package, finish configuring packages (`dpkg --configure -a`), fix broken dependencies (`apt-get -f install`), install a package, and restart or disable a unit. A reinstall is only offered when the package is damaged and the installed version is still in a repository. The privileged helper validates the package names again as root and refuses a package that is not installed (or, to install, not offered by a repository).
- Messages that Debian's `logcheck-database` lists as normal are recognized when the package is installed, read from `/etc/logcheck` and never copied into the program. The Diagnosis page offers to install it when it is missing, and the package recommends it.
- Release files: `LICENSE`, `README.md`, AppStream metainfo, Debian copyright, desktop entry, polkit policy and `package.sh`.

### Changed

- Diagnosis tells the system is working when no service has failed and no package is half-installed or has broken dependencies. Errors in the log with nothing wrong behind them are counted in a folded block instead of being shown as warnings.
- Files that dpkg is configured to leave out (`path-exclude`) and documentation are not counted as damaged package files.
- The privileged helper now has its own polkit action.

### Removed

- The previous Diagnosis page, with its knowledge base of messages and its repairs for kernel modules, PAM files and inotify limits, and the copy of the logcheck rules that came with the program.
