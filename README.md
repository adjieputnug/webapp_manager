# WebApp Manager

A lightweight GTK 3 desktop application for creating and managing isolated Chromium-based Web Apps across Linux desktops (KDE Plasma, GNOME, XFCE, Cinnamon, etc.).

## Features

- **Isolated profiles:** Each Web App uses its own `--user-data-dir`, keeping cookies, sessions, and storage separate from your main browser.
- **Cross-distro & DE support:** Uses freedesktop.org `.desktop` entries (`~/.local/share/applications`), standard icon paths, and optional `kbuildsycoca6` / `update-desktop-database` refresh.
- **Optional X11/XWayland mode:** Toggle `--ozone-platform=x11` per Web App (enabled by default when `$DISPLAY` is present) so `StartupWMClass=webapp-<slug>` taskbar/dock icons stay consistent.
- **Broad browser detection:** Supports Google Chrome, Chromium, Brave, Microsoft Edge, and Vivaldi (Flatpak or native system packages).
- **Auto Icon Fetch:** Automatically downloads the site's favicon (with a clean fallback badge using system fonts via `fc-match` or common distro paths when offline) or lets you pick a custom icon.
- **Per-WebApp Password Lock & Idle Auto-Lock:** Optionally require a password (`kdialog` / `zenity` / GTK3 prompt) before launching any specific WebApp, and automatically lock it after inactivity (configurable globally via **Idle Lockout...** or per WebApp). Passwords are stored securely as salted PBKDF2-SHA256 hashes in `~/.config/webapp-manager/locks.json` (`0600`), and default idle settings in `~/.config/webapp-manager/config.json`.
- **Simple GUI:** Add, edit, launch, or delete Web Apps directly from one window.

## Password Lock & Idle Auto-Lock

1. Open **WebApp Manager**, click **Add WebApp** (or select an existing WebApp and click **Edit**).
2. Check **Require Password Lock on launch**, enter/confirm your password, and set **Idle Auto-Lock** in minutes (`0` disables idle auto-lock; default is `5` minutes).
3. Save — launching that WebApp from the Start Menu, Task Manager, or WebApp Manager will prompt for the password before opening the browser, and will close and re-prompt if the desktop session becomes idle for the configured duration.
4. To change the default idle timeout (or apply a timeout to all locked WebApps at once), click **Idle Lockout...** in the main window.
5. To change or remove the lock on a WebApp, select it and click **Edit**, enter your **Current Password**, and either set a new password (leave the new password fields blank to keep the existing password) or uncheck **Require Password Lock on launch** to remove it.

## Requirements

- Python 3 with PyGObject (`Gtk 3.0`, `GdkPixbuf`) and `Pillow`
- One supported browser: Google Chrome, Chromium, Brave, Microsoft Edge, or Vivaldi (Flatpak or native package)

### Manual dependency installation (optional)

> Dependencies are installed automatically by `./install.sh --install`. Manual installation is only needed if you use `--skip-deps` or an unsupported package manager.

**Fedora / Bazzite (rpm-ostree / dnf):**
```bash
sudo dnf install python3-gobject gtk3 python3-pillow
# (On immutable distros like Bazzite, these are usually preinstalled or can be layered via rpm-ostree)
```

**Ubuntu / Debian:**
```bash
sudo apt install python3-gi gir1.2-gtk-3.0 python3-pil
```

**Arch Linux:**
```bash
sudo pacman -S python-gobject gtk3 python-pillow
```

## Installation

The installer automatically detects and installs missing dependencies (`python3`, `PyGObject` / `GTK 3`, and `Pillow`) on Debian/Ubuntu, Fedora/Bazzite (`rpm-ostree`), Arch Linux, openSUSE, and Alpine Linux.

```bash
chmod +x install.sh src/webapp-manager src/webapp-launch
./install.sh --install
```

To skip automatic dependency installation, pass `--skip-deps`:

```bash
./install.sh --install --skip-deps
```

Then open **WebApp Manager** from your application menu.

## Uninstall

```bash
./install.sh --uninstall
```

## License & Attribution

This project is licensed under the **MIT License** — see [LICENSE](LICENSE) for details.

- **Original implementation:** Written from scratch in Python 3 + GTK 3 (`adjieputnug/webapp_manager`).
- **Inspiration:** Inspired by the desktop WebApp Manager concept (such as [Linux Mint's WebApp Manager](https://github.com/linuxmint/webapp-manager)).
- **Libraries & services used:**
  - [GTK 3](https://www.gtk.org/) / [PyGObject](https://pygobject.gnome.org/) (LGPL)
  - [Pillow](https://python-pillow.org/) (HPND)
  - Chromium-based browsers (Google Chrome, Chromium, Brave, Microsoft Edge, Vivaldi)
  - Google's favicon service (`https://www.google.com/s2/favicons`) for optional automatic website icon fetching
