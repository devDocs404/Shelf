#!/usr/bin/env bash
# Builds the Arch Linux package from the released tarball. Run as root on Arch, for example in the
# archlinux:base-devel container. Usage: package-arch.sh <directory with Shelf-linux-x86_64.tar.gz>
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST="$(cd "$1" && pwd)"
TARBALL="Shelf-linux-x86_64.tar.gz"
VERSION="$(sed -nE 's/^version[[:space:]]*=[[:space:]]*"([0-9.]+)"/\1/p' "${ROOT}/Cargo.toml" | head -n 1)"
NAME="Shelf-v${VERSION}-linux-x86_64.pkg.tar.zst"

WORK_DIR="$(mktemp -d)"
trap 'rm -rf "${WORK_DIR}"' EXIT
# makepkg takes a file that is already there instead of downloading it.
cp "${DIST}/${TARBALL}" "${WORK_DIR}/"
SHA256="$(sha256sum "${DIST}/${TARBALL}" | cut -d' ' -f1)"
sed -e "s/__VERSION__/${VERSION}/" -e "s/__SHA256__/${SHA256}/" \
  "${ROOT}/installer/linux/PKGBUILD" > "${WORK_DIR}/PKGBUILD"

# makepkg refuses to run as root. The dependencies are checked when the package is installed.
id builder >/dev/null 2>&1 || useradd --system --no-create-home builder
chown -R builder "${WORK_DIR}"
(
  cd "${WORK_DIR}"
  runuser -u builder -- env HOME="${WORK_DIR}" PKGEXT=.pkg.tar.zst \
    PACKAGER="devDocs404 <https://github.com/devDocs404/Shelf>" makepkg --nodeps --noconfirm
)

cp "${WORK_DIR}/shelf-${VERSION}-1-x86_64.pkg.tar.zst" "${DIST}/${NAME}"
(cd "${DIST}" && sha256sum "${NAME}" > "${NAME}.sha256")
ls -lh "${DIST}/${NAME}"
