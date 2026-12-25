#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${ROOT}/dist"
SKIP_BUILD=0
ARCH="$(uname -m)"

while [[ $# -gt 0 ]]; do
  case "$1" in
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

case "${ARCH}" in
  x86_64|amd64)
    ARCH="x86_64"
    DEB_ARCH="amd64"
    RPM_ARCH="x86_64"
    ;;
  aarch64|arm64)
    ARCH="aarch64"
    DEB_ARCH="arm64"
    RPM_ARCH="aarch64"
    ;;
  *)
    echo "Unsupported Linux arch: ${ARCH}" >&2
    exit 1
    ;;
esac

VERSION="$(sed -nE 's/^version[[:space:]]*=[[:space:]]*"([0-9]+\.[0-9]+\.[0-9]+)"/\1/p' "${ROOT}/Cargo.toml" | head -n 1)"
if [[ -z "${VERSION}" ]]; then
  echo "Could not determine version from Cargo.toml" >&2
  exit 1
fi

if [[ -n "${EXPECTED_RELEASE_TAG:-}" && "${EXPECTED_RELEASE_TAG}" != "v${VERSION}" ]]; then
  echo "Expected tag ${EXPECTED_RELEASE_TAG} does not match Cargo.toml version v${VERSION}" >&2
  exit 1
fi

if [[ "${SKIP_BUILD}" -eq 0 ]]; then
  cargo build --release --locked
fi

BIN="${ROOT}/target/release/shelf"
if [[ ! -f "${BIN}" ]]; then
  echo "Missing Linux release binary at ${BIN}" >&2
  exit 1
fi

mkdir -p "${OUT_DIR}"
WORK_DIR="$(mktemp -d)"
trap 'rm -rf "${WORK_DIR}"' EXIT

PRODUCED=()

# 1. Tarball (.tar.gz)
TAR_STAGE="${WORK_DIR}/shelf-tar"
mkdir -p "${TAR_STAGE}"
cp "${BIN}" "${TAR_STAGE}/shelf"
chmod 0755 "${TAR_STAGE}/shelf"
cp "${ROOT}/installer/linux/shelf.desktop" "${TAR_STAGE}/shelf.desktop"
cp "${ROOT}/assets/shelf-256.png" "${TAR_STAGE}/shelf-256.png"
cp "${ROOT}/LICENSE" "${TAR_STAGE}/LICENSE"
cp "${ROOT}/installer/linux/io.github.devdocs404.shelf.metainfo.xml" "${TAR_STAGE}/"
TAR_NAME="Shelf-linux-${ARCH}.tar.gz"
tar -C "${TAR_STAGE}" -czf "${OUT_DIR}/${TAR_NAME}" .
PRODUCED+=("${TAR_NAME}")

# 2. Debian package (.deb)
if command -v dpkg-deb >/dev/null 2>&1; then
  DEB_ROOT="${WORK_DIR}/deb"
  mkdir -p \
    "${DEB_ROOT}/DEBIAN" \
    "${DEB_ROOT}/usr/bin" \
    "${DEB_ROOT}/usr/share/applications" \
    "${DEB_ROOT}/usr/share/icons/hicolor/256x256/apps" \
    "${DEB_ROOT}/usr/share/metainfo" \
    "${DEB_ROOT}/usr/share/doc/shelf"
  install -m 0755 "${BIN}" "${DEB_ROOT}/usr/bin/shelf"
  install -m 0644 "${ROOT}/installer/linux/shelf.desktop" "${DEB_ROOT}/usr/share/applications/shelf.desktop"
  install -m 0644 "${ROOT}/assets/shelf-256.png" "${DEB_ROOT}/usr/share/icons/hicolor/256x256/apps/shelf.png"
  install -m 0644 "${ROOT}/installer/linux/io.github.devdocs404.shelf.metainfo.xml" "${DEB_ROOT}/usr/share/metainfo/io.github.devdocs404.shelf.metainfo.xml"
  install -m 0644 "${ROOT}/LICENSE" "${DEB_ROOT}/usr/share/doc/shelf/copyright"
  cat > "${DEB_ROOT}/DEBIAN/control" <<EOF
Package: shelf
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${DEB_ARCH}
Maintainer: devDocs404 <https://github.com/devDocs404/Shelf>
Depends: libc6 (>= 2.35), libgcc-s1, libdbus-1-3, libfontconfig1, libfreetype6, libvulkan1, libwayland-client0, libxcb1, libxkbcommon0, libxkbcommon-x11-0
Description: Ultra-light native Rust app catalog and launcher
 Discover open-source desktop apps from GitHub Releases, track personal
 repositories or sync a personal shelf.json, and manage updates cleanly.
EOF
  DEB_NAME="Shelf-v${VERSION}-linux-${ARCH}.deb"
  dpkg-deb --build --root-owner-group "${DEB_ROOT}" "${OUT_DIR}/${DEB_NAME}" >/dev/null
  PRODUCED+=("${DEB_NAME}")
else
  echo "WARNING: dpkg-deb not found; skipping .deb package" >&2
fi

# 3. RPM package (.rpm)
if command -v rpmbuild >/dev/null 2>&1; then
  RPM_TOP="${WORK_DIR}/rpmbuild"
  mkdir -p "${RPM_TOP}/"{BUILD,RPMS,SOURCES,SPECS,SRPMS}
  rpmbuild -bb \
    --define "_topdir ${RPM_TOP}" \
    --define "_version ${VERSION}" \
    --define "_arch ${RPM_ARCH}" \
    --define "_bin_path ${BIN}" \
    --define "_repo_root ${ROOT}" \
    "${ROOT}/installer/linux/shelf.spec" >/dev/null
  RPM_BUILT="$(find "${RPM_TOP}/RPMS" -name '*.rpm' -type f | head -n 1)"
  if [[ -n "${RPM_BUILT}" ]]; then
    RPM_NAME="Shelf-v${VERSION}-linux-${ARCH}.rpm"
    cp "${RPM_BUILT}" "${OUT_DIR}/${RPM_NAME}"
    PRODUCED+=("${RPM_NAME}")
  fi
else
  echo "WARNING: rpmbuild not found; skipping .rpm package" >&2
fi

# 4. AppImage (.AppImage)
APPIMAGETOOL="${APPIMAGETOOL:-}"
if [[ -z "${APPIMAGETOOL}" ]]; then
  if command -v appimagetool >/dev/null 2>&1; then
    APPIMAGETOOL="$(command -v appimagetool)"
  else
    TOOL_DIR="${ROOT}/.tools/appimage"
    mkdir -p "${TOOL_DIR}"
    CAND="${TOOL_DIR}/appimagetool-${ARCH}.AppImage"
    if [[ ! -f "${CAND}" ]]; then
      curl -fsSL -o "${CAND}" "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-${ARCH}.AppImage"
      chmod 0755 "${CAND}"
    fi
    APPIMAGETOOL="${CAND}"
  fi
fi

APPDIR="${WORK_DIR}/Shelf.AppDir"
mkdir -p "${APPDIR}/usr/bin" "${APPDIR}/usr/share/applications" "${APPDIR}/usr/share/icons/hicolor/256x256/apps"
install -m 0755 "${BIN}" "${APPDIR}/usr/bin/shelf"
install -m 0644 "${ROOT}/installer/linux/shelf.desktop" "${APPDIR}/shelf.desktop"
install -m 0644 "${ROOT}/installer/linux/shelf.desktop" "${APPDIR}/usr/share/applications/shelf.desktop"
install -m 0644 "${ROOT}/assets/shelf-256.png" "${APPDIR}/shelf.png"
install -m 0644 "${ROOT}/assets/shelf-256.png" "${APPDIR}/usr/share/icons/hicolor/256x256/apps/shelf.png"
cat > "${APPDIR}/AppRun" <<'EOF'
#!/usr/bin/env bash
HERE="$(dirname "$(readlink -f "$0")")"
exec "${HERE}/usr/bin/shelf" "$@"
EOF
chmod 0755 "${APPDIR}/AppRun"

APPIMAGE_NAME="Shelf-v${VERSION}-linux-${ARCH}.AppImage"
ARCH="${ARCH}" "${APPIMAGETOOL}" --appimage-extract-and-run "${APPDIR}" "${OUT_DIR}/${APPIMAGE_NAME}" >/dev/null
PRODUCED+=("${APPIMAGE_NAME}")

# Write individual SHA-256 checksums
(
  cd "${OUT_DIR}"
  for file in "${PRODUCED[@]}"; do
    sha256sum "${file}" > "${file}.sha256"
  done
)

echo "Packaged Linux Shelf v${VERSION} (${ARCH}) in ${OUT_DIR}:"
for file in "${PRODUCED[@]}"; do
  ls -lh "${OUT_DIR}/${file}"
done
