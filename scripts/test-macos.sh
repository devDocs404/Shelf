#!/usr/bin/env bash
# Checks the packaged macOS app: opens the disk image, checks its signature and both processor
# types, and starts it. Usage: test-macos.sh <dist directory>
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST="$(cd "$1" && pwd)"
VERSION="$(sed -nE 's/^version[[:space:]]*=[[:space:]]*"([0-9.]+)"/\1/p' "${ROOT}/Cargo.toml" | head -n 1)"
WORK_DIR="$(mktemp -d)"
MOUNT="${WORK_DIR}/image"
trap 'hdiutil detach "${MOUNT}" -quiet 2>/dev/null || true; rm -rf "${WORK_DIR}"' EXIT

hdiutil attach "${DIST}/Shelf-v${VERSION}-macos-universal.dmg" -nobrowse -readonly -mountpoint "${MOUNT}" -quiet
test -L "${MOUNT}/Applications"
mkdir "${WORK_DIR}/dmg" "${WORK_DIR}/tar"
cp -R "${MOUNT}/Shelf.app" "${WORK_DIR}/dmg/"
tar -C "${WORK_DIR}/tar" -xzf "${DIST}/Shelf-macos-universal.tar.gz"

for kind in dmg tar; do
  APP="${WORK_DIR}/${kind}/Shelf.app"
  codesign --verify --deep --strict "${APP}"
  plutil -lint "${APP}/Contents/Info.plist"
  test -s "${APP}/Contents/Resources/shelf.icns"
  lipo "${APP}/Contents/MacOS/shelf" -verify_arch arm64 x86_64
  test "$("${APP}/Contents/MacOS/shelf" --version)" = "shelf ${VERSION}"
  echo "${kind}: signature, both processor types and version are right"
done

"${WORK_DIR}/dmg/Shelf.app/Contents/MacOS/shelf" --data-dir "${WORK_DIR}/data" >"${WORK_DIR}/log" 2>&1 &
PID=$!
sleep 10
if ! kill -0 "${PID}" 2>/dev/null; then
  echo "Shelf stopped by itself:" >&2
  cat "${WORK_DIR}/log" >&2
  exit 1
fi
kill "${PID}"
echo "Shelf opens and stays open"
