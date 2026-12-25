#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="${HOME}/.local/bin"
APPS_DIR="${HOME}/.local/share/applications"
SKIP_DEPS=0

usage() {
  cat <<EOF
Usage: $0 [--install | --uninstall] [--skip-deps]
  --install     Install webapp-manager to ~/.local/bin and Start Menu (default)
  --uninstall   Remove webapp-manager binary and Start Menu entry
  --skip-deps   Skip automatic dependency installation
EOF
}

check_deps() {
  command -v python3 >/dev/null 2>&1 || return 1
  python3 -c '
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, GdkPixbuf
from PIL import Image
' >/dev/null 2>&1
}

check_gtk_only() {
  command -v python3 >/dev/null 2>&1 || return 1
  python3 -c '
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, GdkPixbuf
' >/dev/null 2>&1
}

install_deps() {
  if check_deps; then
    echo "All required dependencies are already installed."
    return 0
  fi

  local SUDO=""
  if [[ "${EUID}" -ne 0 ]]; then
    if command -v sudo >/dev/null 2>&1; then
      SUDO="sudo"
    else
      echo "Warning: sudo not found. Please install python3, PyGObject (GTK 3), and Pillow manually." >&2
      return 0
    fi
  fi

  if check_gtk_only && python3 -m pip --version >/dev/null 2>&1; then
    echo "GTK 3 / PyGObject found; attempting to install Pillow via pip..."
    if python3 -m pip install --user Pillow; then
      check_deps && { echo "Dependencies installed successfully."; return 0; }
    fi
  fi

  echo "Installing missing dependencies..."
  if command -v apt-get >/dev/null 2>&1; then
    ${SUDO} apt-get update
    ${SUDO} apt-get install -y python3 python3-gi gir1.2-gtk-3.0 python3-pil
  elif command -v rpm-ostree >/dev/null 2>&1; then
    echo "Detected immutable rpm-ostree system (e.g. Bazzite/Silverblue/Kinoite)."
    ${SUDO} rpm-ostree install python3-gobject gtk3 python3-pillow
    echo "Note: A reboot may be required for newly layered packages to take effect."
  elif command -v dnf >/dev/null 2>&1; then
    ${SUDO} dnf install -y python3 python3-gobject gtk3 python3-pillow
  elif command -v pacman >/dev/null 2>&1; then
    ${SUDO} pacman -Sy --noconfirm --needed python python-gobject gtk3 python-pillow
  elif command -v zypper >/dev/null 2>&1; then
    ${SUDO} zypper --non-interactive install python3 python3-gobject python3-gobject-Gdk typelib-1_0-Gtk-3_0 python3-Pillow
  elif command -v apk >/dev/null 2>&1; then
    ${SUDO} apk add python3 py3-gobject3 gtk+3.0 py3-pillow
  else
    echo "Warning: Unsupported package manager. Please install python3, PyGObject (GTK 3), and Pillow manually." >&2
    return 0
  fi
}

do_install() {
  if [[ "${SKIP_DEPS}" -eq 0 ]]; then
    install_deps
  fi

  mkdir -p "$BIN_DIR" "$APPS_DIR"
  install -m 755 "${SCRIPT_DIR}/src/webapp-manager" "${BIN_DIR}/webapp-manager"
  install -m 755 "${SCRIPT_DIR}/src/webapp-launch" "${BIN_DIR}/webapp-launch"

  sed "s|^Exec=webapp-manager$|Exec=${BIN_DIR}/webapp-manager|" \
    "${SCRIPT_DIR}/desktop/webapp-manager.desktop" > "${APPS_DIR}/webapp-manager.desktop"
  chmod 644 "${APPS_DIR}/webapp-manager.desktop"

  command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APPS_DIR" 2>/dev/null || true
  command -v kbuildsycoca6 >/dev/null 2>&1 && kbuildsycoca6 --noincremental 2>/dev/null || true

  echo "Installed WebApp Manager to ${BIN_DIR}/webapp-manager and Start Menu."
}

do_uninstall() {
  rm -f "${BIN_DIR}/webapp-manager" "${BIN_DIR}/webapp-launch" "${APPS_DIR}/webapp-manager.desktop"
  command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APPS_DIR" 2>/dev/null || true
  command -v kbuildsycoca6 >/dev/null 2>&1 && kbuildsycoca6 --noincremental 2>/dev/null || true
  echo "Uninstalled WebApp Manager."
}

ACTION="--install"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --install|--uninstall) ACTION="$1" ;;
    --skip-deps) SKIP_DEPS=1 ;;
    -h|--help) usage; exit 0 ;;
    *) usage; exit 1 ;;
  esac
  shift
done

case "${ACTION}" in
  --install) do_install ;;
  --uninstall) do_uninstall ;;
esac
