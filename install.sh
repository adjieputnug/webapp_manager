#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="${HOME}/.local/bin"
APPS_DIR="${HOME}/.local/share/applications"

usage() {
  cat <<EOF
Usage: $0 [--install | --uninstall]
  --install     Install webapp-manager to ~/.local/bin and Start Menu (default)
  --uninstall   Remove webapp-manager binary and Start Menu entry
EOF
}

do_install() {
  mkdir -p "$BIN_DIR" "$APPS_DIR"
  install -m 755 "${SCRIPT_DIR}/src/webapp-manager" "${BIN_DIR}/webapp-manager"

  sed "s|^Exec=webapp-manager$|Exec=${BIN_DIR}/webapp-manager|" \
    "${SCRIPT_DIR}/desktop/webapp-manager.desktop" > "${APPS_DIR}/webapp-manager.desktop"
  chmod 644 "${APPS_DIR}/webapp-manager.desktop"

  command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APPS_DIR" 2>/dev/null || true
  command -v kbuildsycoca6 >/dev/null 2>&1 && kbuildsycoca6 --noincremental 2>/dev/null || true

  echo "Installed WebApp Manager to ${BIN_DIR}/webapp-manager and Start Menu."
}

do_uninstall() {
  rm -f "${BIN_DIR}/webapp-manager" "${APPS_DIR}/webapp-manager.desktop"
  command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APPS_DIR" 2>/dev/null || true
  command -v kbuildsycoca6 >/dev/null 2>&1 && kbuildsycoca6 --noincremental 2>/dev/null || true
  echo "Uninstalled WebApp Manager."
}

case "${1:---install}" in
  --install) do_install ;;
  --uninstall) do_uninstall ;;
  -h|--help) usage ;;
  *) usage; exit 1 ;;
esac
