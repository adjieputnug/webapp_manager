# WebApp Manager

A lightweight GTK 3 desktop application for creating and managing isolated Chrome/Chromium Web Apps on KDE Plasma (with stable Task Manager / taskbar icons).

## Features

- **Isolated profiles:** Each Web App uses its own `--user-data-dir`, keeping cookies, sessions, and storage separate from your main browser.
- **Stable KDE Taskbar Icons:** Launches with `--ozone-platform=x11 --class=webapp-<slug>` and `StartupWMClass=webapp-<slug>` so pinned and running icons stay consistent.
- **Auto Icon Fetch:** Automatically downloads the site's favicon (with a clean fallback badge if offline) or lets you pick a custom icon.
- **Simple GUI:** Add, edit, launch, or delete Web Apps directly from one window.

## Requirements

- Python 3 with PyGObject (`Gtk 3.0`, `GdkPixbuf`) and `Pillow`
- Google Chrome, Brave, or Chromium (Flatpak or system package)

## Installation

```bash
chmod +x install.sh src/webapp-manager
./install.sh --install
```

Then open **WebApp Manager** from your Start Menu.

## Uninstall

```bash
./install.sh --uninstall
```
