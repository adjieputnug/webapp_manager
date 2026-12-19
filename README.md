# WebApp Manager

A lightweight GTK 3 desktop application for creating and managing isolated Chromium-based Web Apps across Linux desktops (KDE Plasma, GNOME, XFCE, Cinnamon, etc.).

## Features

- **Isolated profiles:** Each Web App uses its own `--user-data-dir`, keeping cookies, sessions, and storage separate from your main browser.
- **Cross-distro & DE support:** Uses freedesktop.org `.desktop` entries (`~/.local/share/applications`), standard icon paths, and optional `kbuildsycoca6` / `update-desktop-database` refresh.
- **Optional X11/XWayland mode:** Toggle `--ozone-platform=x11` per Web App (enabled by default when `$DISPLAY` is present) so `StartupWMClass=webapp-<slug>` taskbar/dock icons stay consistent.
- **Broad browser detection:** Supports Google Chrome, Chromium, Brave, Microsoft Edge, and Vivaldi (Flatpak or native system packages).
- **Auto Icon Fetch:** Automatically downloads the site's favicon (with a clean fallback badge using system fonts via `fc-match` or common distro paths when offline) or lets you pick a custom icon.
- **Simple GUI:** Add, edit, launch, or delete Web Apps directly from one window.

## Requirements

- Python 3 with PyGObject (`Gtk 3.0`, `GdkPixbuf`) and `Pillow`
- One supported browser: Google Chrome, Chromium, Brave, Microsoft Edge, or Vivaldi (Flatpak or native package)

### Installing dependencies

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

```bash
chmod +x install.sh src/webapp-manager
./install.sh --install
```

Then open **WebApp Manager** from your application menu.

## Uninstall

```bash
./install.sh --uninstall
```
