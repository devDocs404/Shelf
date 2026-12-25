#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${ROOT}/dist"
UNIVERSAL=0
SKIP_BUILD=0
ARCH="$(uname -m)"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --universal)
      UNIVERSAL=1
      shift
      ;;
    --arch)
      ARCH="$2"
      shift 2
      ;;
    --skip-build)
      SKIP_BUILD=1
      shift
      ;;
    --output-dir)
      OUT_DIR="$2"
      shift 2
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 1
      ;;
  esac
done

VERSION="$(sed -nE 's/^version[[:space:]]*=[[:space:]]*"([0-9]+\.[0-9]+\.[0-9]+)"/\1/p' "${ROOT}/Cargo.toml" | head -n 1)"
if [[ -z "${VERSION}" ]]; then
  echo "Could not determine version from Cargo.toml" >&2
  exit 1
fi

if [[ -n "${EXPECTED_RELEASE_TAG:-}" && "${EXPECTED_RELEASE_TAG}" != "v${VERSION}" ]]; then
  echo "Expected tag ${EXPECTED_RELEASE_TAG} does not match Cargo.toml version v${VERSION}" >&2
  exit 1
fi

mkdir -p "${OUT_DIR}"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "${WORK_DIR}"' EXIT

if [[ "${UNIVERSAL}" -eq 1 ]]; then
  ARCH_LABEL="universal"
  if [[ "${SKIP_BUILD}" -eq 0 ]]; then
    rustup target add aarch64-apple-darwin x86_64-apple-darwin
    cargo build --release --locked --target aarch64-apple-darwin
    cargo build --release --locked --target x86_64-apple-darwin
  fi
  BIN_ARM="${ROOT}/target/aarch64-apple-darwin/release/shelf"
  BIN_X64="${ROOT}/target/x86_64-apple-darwin/release/shelf"
  if [[ ! -f "${BIN_ARM}" || ! -f "${BIN_X64}" ]]; then
    echo "Missing macOS universal target binaries" >&2
    exit 1
  fi
  BIN_OUT="${WORK_DIR}/shelf"
  lipo -create -output "${BIN_OUT}" "${BIN_ARM}" "${BIN_X64}"
else
  case "${ARCH}" in
    arm64|aarch64)
      RUST_TARGET="aarch64-apple-darwin"
      ARCH_LABEL="aarch64"
      ;;
    x86_64|amd64)
      RUST_TARGET="x86_64-apple-darwin"
      ARCH_LABEL="x86_64"
      ;;
    *)
      echo "Unsupported macOS arch: ${ARCH}" >&2
      exit 1
      ;;
  esac
  if [[ "${SKIP_BUILD}" -eq 0 ]]; then
    cargo build --release --locked --target "${RUST_TARGET}"
  fi
  BIN_OUT="${ROOT}/target/${RUST_TARGET}/release/shelf"
  if [[ ! -f "${BIN_OUT}" ]]; then
    BIN_OUT="${ROOT}/target/release/shelf"
  fi
  if [[ ! -f "${BIN_OUT}" ]]; then
    echo "Missing macOS binary at ${BIN_OUT}" >&2
    exit 1
  fi
fi

# Generate shelf.icns from assets/shelf-256.png
ICONSET="${WORK_DIR}/shelf.iconset"
mkdir -p "${ICONSET}"
SRC_ICON="${ROOT}/assets/shelf-256.png"
for size in 16 32 64 128 256; do
  sips -z "${size}" "${size}" "${SRC_ICON}" --out "${ICONSET}/icon_${size}x${size}.png" >/dev/null
done
sips -z 32 32 "${SRC_ICON}" --out "${ICONSET}/icon_16x16@2x.png" >/dev/null
sips -z 64 64 "${SRC_ICON}" --out "${ICONSET}/icon_32x32@2x.png" >/dev/null
sips -z 256 256 "${SRC_ICON}" --out "${ICONSET}/icon_128x128@2x.png" >/dev/null
sips -z 512 512 "${SRC_ICON}" --out "${ICONSET}/icon_256x256@2x.png" >/dev/null
sips -z 512 512 "${SRC_ICON}" --out "${ICONSET}/icon_512x512.png" >/dev/null
iconutil -c icns "${ICONSET}" -o "${WORK_DIR}/shelf.icns"

# Assemble Shelf.app bundle
APP_DIR="${WORK_DIR}/Shelf.app"
mkdir -p "${APP_DIR}/Contents/MacOS" "${APP_DIR}/Contents/Resources"
cp "${BIN_OUT}" "${APP_DIR}/Contents/MacOS/shelf"
chmod 0755 "${APP_DIR}/Contents/MacOS/shelf"
sed "s/__VERSION__/${VERSION}/g" "${ROOT}/installer/macos/Info.plist" > "${APP_DIR}/Contents/Info.plist"
cp "${WORK_DIR}/shelf.icns" "${APP_DIR}/Contents/Resources/shelf.icns"
cp "${ROOT}/LICENSE" "${APP_DIR}/Contents/Resources/LICENSE.txt"

# Sign bundle (ad-hoc by default, Developer ID when APPLE_SIGN_IDENTITY is provided)
SIGN_ID="${APPLE_SIGN_IDENTITY:--}"
if [[ "${SIGN_ID}" == "-" ]]; then
  codesign --force --deep --sign - "${APP_DIR}"
else
  codesign --force --deep --options runtime --timestamp --sign "${SIGN_ID}" "${APP_DIR}"
fi

# Package self-update tarball
TAR_NAME="Shelf-macos-${ARCH_LABEL}.tar.gz"
tar -C "${WORK_DIR}" -czf "${OUT_DIR}/${TAR_NAME}" "Shelf.app"

# Package DMG with /Applications shortcut
DMG_STAGE="${WORK_DIR}/dmg"
mkdir -p "${DMG_STAGE}"
cp -R "${APP_DIR}" "${DMG_STAGE}/Shelf.app"
ln -s /Applications "${DMG_STAGE}/Applications"
DMG_NAME="Shelf-v${VERSION}-macos-${ARCH_LABEL}.dmg"
hdiutil create -volname "Shelf" -srcfolder "${DMG_STAGE}" -ov -format UDZO "${OUT_DIR}/${DMG_NAME}" >/dev/null

# Optional notarization when Developer ID & notary credentials are configured
if [[ "${SIGN_ID}" != "-" ]]; then
  codesign --force --timestamp --sign "${SIGN_ID}" "${OUT_DIR}/${DMG_NAME}"
  if [[ -n "${APPLE_NOTARY_PROFILE:-}" ]]; then
    xcrun notarytool submit "${OUT_DIR}/${DMG_NAME}" --keychain-profile "${APPLE_NOTARY_PROFILE}" --wait
    xcrun stapler staple "${OUT_DIR}/${DMG_NAME}"
  elif [[ -n "${APPLE_ID:-}" && -n "${APPLE_TEAM_ID:-}" && -n "${APPLE_APP_PASSWORD:-}" ]]; then
    xcrun notarytool submit "${OUT_DIR}/${DMG_NAME}" \
      --apple-id "${APPLE_ID}" \
      --team-id "${APPLE_TEAM_ID}" \
      --password "${APPLE_APP_PASSWORD}" \
      --wait
    xcrun stapler staple "${OUT_DIR}/${DMG_NAME}"
  fi
fi

# Checksums
(
  cd "${OUT_DIR}"
  shasum -a 256 "${TAR_NAME}" > "${TAR_NAME}.sha256"
  shasum -a 256 "${DMG_NAME}" > "${DMG_NAME}.sha256"
)

echo "Packaged macOS Shelf v${VERSION} (${ARCH_LABEL}) in ${OUT_DIR}"
ls -lh "${OUT_DIR}/${TAR_NAME}" "${OUT_DIR}/${DMG_NAME}"
