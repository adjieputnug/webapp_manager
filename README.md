# WebApp Manager

A lightweight **Rust** (`eframe`/`egui`) desktop application for creating and managing isolated Chromium-based Web Apps across Linux desktops (KDE Plasma, GNOME, XFCE, Cinnamon, etc.) with **zero Python runtime dependencies**.

## Features

- **Isolated profiles:** Each Web App uses its own `--user-data-dir`, keeping cookies, sessions, and storage separate from your main browser.
- **Native Rust binaries:** Compiled to standalone `webapp-manager` and `webapp-launch` executables (`eframe`/`egui` over Wayland/X11) — no Python, PyGObject, or GTK development headers required.
- **Cross-distro & DE support:** Uses freedesktop.org `.desktop` entries (`~/.local/share/applications`), standard icon paths, and optional `kbuildsycoca6` / `update-desktop-database` refresh.
- **Optional X11/XWayland mode:** Toggle `--ozone-platform=x11` per Web App (enabled by default when `$DISPLAY` is present) so `StartupWMClass=webapp-<slug>` taskbar/dock icons stay consistent.
- **Per-WebApp Mute Audio:** Optionally pass `--mute-audio` per Web App to silence notification sounds and media audio.
- **WhatsApp Auto-Blur (Privacy Blur):** Toggleable directly from the main WebApp Manager list (**Blur** `On`/`Off`) or Edit dialog for WhatsApp Web — blurs chat lists, archived/locked chats, messages, headers, and compose input automatically on launch (hover to reveal, `Alt+B` to toggle temporarily, and automatically re-blurs when the window loses focus).
- **Close to System Tray & Single-Instance Restore (optional per WebApp):** Toggleable via the **Tray** (`On`/`Off`) column in the main list or in Add/Edit. When enabled, closing the WebApp (`X`) keeps it accessible in the System Tray (StatusNotifierItem); re-open it by clicking the tray icon, launching from the Start Menu, or clicking its Task Manager shortcut, or right-click → **Quit** to exit completely.
- **Mobile Web Mode (Auto-Detect):** Automatically detects mobile web apps (such as `m.*`, `mobile.*`, `/mobile/`, or pages with `"Mobile"` in their `<title>`) and launches them in a crisp portrait phone window (`430×800`) with a mobile User-Agent, resetting saved desktop window bounds so nothing gets clipped or padded with whitespace. Toggleable inline via the **Mobile** (`On`/`Off`) column or in Add/Edit.
- **Broad browser detection:** Supports Google Chrome, Chromium, Brave, Microsoft Edge, and Vivaldi (Flatpak or native system packages).
- **Auto Icon Fetch:** Automatically downloads the site's favicon (with a clean fallback badge using system fonts via `fc-match` or common distro paths when offline) or lets you pick a custom icon.
- **Per-WebApp Password Lock & Idle Auto-Lock:** Optionally protect any WebApp with a built-in full-window dark lock screen (matching the WebApp's own name and icon, inspired by Whatsie) on both initial launch and idle lockout — no system popup dialogs required (configurable globally via **Idle Lockout...** or per WebApp). Passwords are stored securely as salted PBKDF2-SHA256 hashes in `~/.config/webapp-manager/locks.json` (`0600`), and default idle settings in `~/.config/webapp-manager/config.json`.
- **Simple GUI with About dialog:** Add, edit, launch, or delete Web Apps, toggle Tray/Blur inline, configure Idle Lockout defaults, and inspect author/license/GitHub/references in **About**.

## Password Lock & Idle Auto-Lock

1. Open **WebApp Manager**, click **Add WebApp** (or select an existing WebApp and click **Edit**).
2. Check **Require Password Lock on launch**, enter/confirm your password, and set **Idle Auto-Lock** in minutes (`0` disables idle auto-lock; default is `5` minutes).
3. Save — launching that WebApp from the Start Menu, Task Manager, or WebApp Manager will show the full-window lock screen before opening the browser, and will close the browser and show the lock screen again if the desktop session becomes idle for the configured duration. Active voice/video calls (microphone, camera, or power-management inhibit) automatically defer idle auto-lock until the call ends.
4. To change the default idle timeout (or apply a timeout to all locked WebApps at once), click **Idle Lockout...** in the main window.
5. To change or remove the lock on a WebApp, select it and click **Edit**, enter your **Current Password**, and either set a new password (leave the new password fields blank to keep the existing password) or uncheck **Require Password Lock on launch** to remove it.

## Requirements

- One supported browser: Google Chrome, Chromium, Brave, Microsoft Edge, or Vivaldi (Flatpak or native package)
- To build from source: Rust toolchain (`cargo` / `rustc`) — automatically checked/installed by `install.sh` if missing

## Installation

```bash
chmod +x install.sh
./install.sh --install
```

To skip automatic toolchain installation (if `cargo` is already available via `rustup` or Homebrew), pass `--skip-deps`:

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

- **Original implementation:** Rewritten in Rust (`adjieputnug/webapp_manager`).
- **Inspiration:** Inspired by the desktop WebApp Manager concept (such as [Linux Mint's WebApp Manager](https://github.com/linuxmint/webapp-manager)).
- **Libraries & services used:**
  - [egui / eframe](https://github.com/emilk/egui) (MIT / Apache-2.0)
  - [serde / serde_json](https://serde.rs/) (MIT / Apache-2.0)
  - [pbkdf2 / sha2 / hmac / subtle / rand / hex](https://github.com/RustCrypto) (MIT / Apache-2.0)
  - [image](https://github.com/image-rs/image) & [ab_glyph](https://github.com/alexheretic/ab-glyph) (MIT / Apache-2.0)
  - [ureq](https://github.com/algesten/ureq) (MIT / Apache-2.0)
  - [ksni](https://github.com/iovxw/ksni) / [zbus](https://github.com/dbus2/zbus) (MIT) for System Tray (StatusNotifierItem) integration
  - Chromium-based browsers (Google Chrome, Chromium, Brave, Microsoft Edge, Vivaldi)
  - Google's favicon service (`https://www.google.com/s2/favicons`) for optional automatic website icon fetching
