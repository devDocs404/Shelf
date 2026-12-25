#!/usr/bin/env bash
# Installs a Linux package the way a person would, opens Shelf on a virtual screen, then removes
# it again. Run as root in a throwaway container. Usage: test-linux-package.sh <dist directory>
set -euo pipefail
trap 'echo "Stopped at line ${LINENO}: ${BASH_COMMAND}" >&2' ERR

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST="$(cd "$1" && pwd)"
# Not VERSION, which os-release sets as well.
SHELF_VERSION="$(sed -nE 's/^version[[:space:]]*=[[:space:]]*"([0-9.]+)"/\1/p' "${ROOT}/Cargo.toml" | head -n 1)"
BASE="${DIST}/Shelf-v${SHELF_VERSION}-linux-x86_64"
# shellcheck disable=SC1091
. /etc/os-release
echo "== ${PRETTY_NAME}"

# The package goes first and alone, so that a missing dependency is not hidden by the test tools.
case "${ID}" in
  ubuntu|debian)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq --no-install-recommends "${BASE}.deb" >/dev/null
    TOOLS=(apt-get install -y -qq --no-install-recommends xvfb mesa-vulkan-drivers)
    REMOVE=(apt-get remove -y -qq shelf)
    ;;
  fedora)
    dnf install -y -q --setopt=install_weak_deps=False "${BASE}.rpm"
    TOOLS=(dnf install -y -q --setopt=install_weak_deps=False xorg-x11-server-Xvfb mesa-vulkan-drivers)
    REMOVE=(dnf remove -y -q shelf)
    ;;
  opensuse*)
    zypper --non-interactive --quiet install --no-recommends --allow-unsigned-rpm "${BASE}.rpm"
    TOOLS=(zypper --non-interactive --quiet install --no-recommends xorg-x11-server-Xvfb libvulkan_lvp)
    REMOVE=(zypper --non-interactive --quiet remove shelf)
    ;;
  arch)
    pacman -Syu --noconfirm --quiet >/dev/null
    pacman -U --noconfirm "${BASE}.pkg.tar.zst"
    TOOLS=(pacman -S --noconfirm --quiet xorg-server-xvfb vulkan-swrast)
    REMOVE=(pacman -R --noconfirm shelf)
    ;;
  *)
    echo "No package for ${ID}" >&2
    exit 1
    ;;
esac

check_version() {
  local got
  got="$("$@" --version)"
  echo "${1##*/}: ${got}"
  [[ "${got}" == "shelf ${SHELF_VERSION}" ]]
}

check_version /usr/bin/shelf
test -s /usr/share/applications/shelf.desktop
test -s /usr/share/icons/hicolor/256x256/apps/shelf.png

"${TOOLS[@]}" >/dev/null
Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
XVFB=$!
trap 'kill "${XVFB}" 2>/dev/null || true' EXIT
sleep 2

# Shelf has to still be open after ten seconds.
opens() {
  local log status=0
  log="$(mktemp)"
  DISPLAY=:99 timeout 10 "$@" --data-dir "$(mktemp -d)" >"${log}" 2>&1 || status=$?
  if [[ "${status}" -ne 124 ]]; then
    echo "$* stopped by itself with status ${status}:" >&2
    cat "${log}" >&2
    return 1
  fi
  echo "${1##*/}: opens and stays open"
}
opens /usr/bin/shelf

# The two files that need no package manager.
PORTABLE="$(mktemp -d)"
tar -C "${PORTABLE}" -xzf "${DIST}/Shelf-linux-x86_64.tar.gz"
check_version "${PORTABLE}/shelf"
cp "${BASE}.AppImage" "${PORTABLE}/Shelf.AppImage"
chmod +x "${PORTABLE}/Shelf.AppImage"
# Containers have no FUSE to mount it with.
export APPIMAGE_EXTRACT_AND_RUN=1
check_version "${PORTABLE}/Shelf.AppImage"
opens "${PORTABLE}/Shelf.AppImage"

"${REMOVE[@]}" >/dev/null
test ! -e /usr/bin/shelf
test ! -e /usr/share/applications/shelf.desktop
echo "== ${PRETTY_NAME}: passed"
