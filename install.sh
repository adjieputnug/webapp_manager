#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="${HOME}/.local/bin"
APPS_DIR="${HOME}/.local/share/applications"
ICONS_DIR="${HOME}/.local/share/icons"
SKIP_DEPS=0

usage() {
  cat <<EOF
Usage: $0 [--install | --uninstall] [--skip-deps]
  --install     Build Rust release binaries and install to ~/.local/bin and Start Menu (default)
  --uninstall   Remove webapp-manager, webapp-launch, and Start Menu entry
  --skip-deps   Skip automatic Rust toolchain check/installation
EOF
}

ensure_cargo() {
  if command -v cargo >/dev/null 2>&1; then
    return 0
  fi

  if [[ "${SKIP_DEPS}" -eq 1 ]]; then
    echo "Error: cargo not found and --skip-deps was passed." >&2
    exit 1
  fi

  local SUDO=""
  if [[ "${EUID}" -ne 0 ]]; then
    if command -v sudo >/dev/null 2>&1; then
      SUDO="sudo"
    else
      echo "Error: cargo not found and sudo is unavailable. Install Rust (rustup) manually." >&2
      exit 1
    fi
  fi

  echo "Rust toolchain (cargo) not found. Installing..."
  if command -v apt-get >/dev/null 2>&1; then
    ${SUDO} apt-get update
    ${SUDO} apt-get install -y cargo rustc
  elif command -v rpm-ostree >/dev/null 2>&1; then
    ${SUDO} rpm-ostree install cargo rust
    echo "Note: A reboot may be required for newly layered packages on rpm-ostree."
  elif command -v dnf >/dev/null 2>&1; then
    ${SUDO} dnf install -y cargo rust
  elif command -v pacman >/dev/null 2>&1; then
    ${SUDO} pacman -Sy --noconfirm --needed rust
  elif command -v zypper >/dev/null 2>&1; then
    ${SUDO} zypper --non-interactive install cargo rust
  elif command -v apk >/dev/null 2>&1; then
    ${SUDO} apk add cargo rust
  else
    echo "Error: Unsupported package manager. Please install Rust via https://rustup.rs/." >&2
    exit 1
  fi
}

do_install() {
  ensure_cargo

  echo "Building WebApp Manager (release)..."
  cargo build --release --manifest-path "${SCRIPT_DIR}/Cargo.toml"

  mkdir -p "$BIN_DIR" "$APPS_DIR" "$ICONS_DIR"
  install -m 755 "${SCRIPT_DIR}/target/release/webapp-manager" "${BIN_DIR}/webapp-manager"
  install -m 755 "${SCRIPT_DIR}/target/release/webapp-launch" "${BIN_DIR}/webapp-launch"
  install -m 644 "${SCRIPT_DIR}/desktop/webapp-manager.png" "${ICONS_DIR}/webapp-manager.png"

  sed -e "s|^Exec=webapp-manager$|Exec=${BIN_DIR}/webapp-manager|" \
      -e "s|^Icon=webapp-manager$|Icon=${ICONS_DIR}/webapp-manager.png|" \
    "${SCRIPT_DIR}/desktop/webapp-manager.desktop" > "${APPS_DIR}/webapp-manager.desktop"
  chmod 644 "${APPS_DIR}/webapp-manager.desktop"

  rm -f "${HOME}/.cache/icon-cache.kcache" 2>/dev/null || true
  command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APPS_DIR" 2>/dev/null || true
  command -v kbuildsycoca6 >/dev/null 2>&1 && kbuildsycoca6 --noincremental 2>/dev/null || true

  echo "Installed WebApp Manager to ${BIN_DIR}/webapp-manager and Start Menu."
}

do_uninstall() {
  rm -f "${BIN_DIR}/webapp-manager" "${BIN_DIR}/webapp-launch" "${APPS_DIR}/webapp-manager.desktop" "${ICONS_DIR}/webapp-manager.png"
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
