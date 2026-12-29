#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
DIST_DIR="${ROOT_DIR}/dist"
APPDIR="${DIST_DIR}/ChipGenie.AppDir"
ARCH="${ARCH:-$(uname -m)}"
VERSION="${VERSION:-0.1.0}"
OUTPUT="${DIST_DIR}/ChipGenie-${VERSION}-${ARCH}.AppImage"

if [[ "${NO_EMBEDDED_DB:-0}" == "1" ]]; then
    cargo build --manifest-path "${ROOT_DIR}/Cargo.toml" --release -p chipgenie-desktop --no-default-features
else
    cargo build --manifest-path "${ROOT_DIR}/Cargo.toml" --release -p chipgenie-desktop
fi

rm -rf "${APPDIR}"
mkdir -p "${APPDIR}/usr/bin" "${APPDIR}/usr/share/applications" "${APPDIR}/usr/share/icons/hicolor/scalable/apps"

cp "${ROOT_DIR}/target/release/chipgenie-desktop" "${APPDIR}/usr/bin/chipgenie-desktop"
chmod 755 "${APPDIR}/usr/bin/chipgenie-desktop"

if [[ -f "${ROOT_DIR}/data/chips.toml" ]]; then
    cp "${ROOT_DIR}/data/chips.toml" "${APPDIR}/usr/bin/chips.toml"
fi

cp "${ROOT_DIR}/packaging/linux/chipgenie.desktop" "${APPDIR}/chipgenie.desktop"
cp "${ROOT_DIR}/packaging/linux/chipgenie.desktop" "${APPDIR}/usr/share/applications/chipgenie.desktop"
cp "${ROOT_DIR}/packaging/linux/chipgenie.svg" "${APPDIR}/chipgenie.svg"
cp "${ROOT_DIR}/packaging/linux/chipgenie.svg" "${APPDIR}/usr/share/icons/hicolor/scalable/apps/chipgenie.svg"

cat > "${APPDIR}/AppRun" <<'EOF'
#!/usr/bin/env bash
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
exec "${HERE}/usr/bin/chipgenie-desktop" "$@"
EOF
chmod 755 "${APPDIR}/AppRun"

if ! command -v appimagetool >/dev/null 2>&1; then
    echo "AppDir prepared at: ${APPDIR}"
    echo "appimagetool not found in PATH. Install appimagetool and run:"
    echo "  ARCH=${ARCH} appimagetool \"${APPDIR}\" \"${OUTPUT}\""
    exit 0
fi

ARCH="${ARCH}" appimagetool "${APPDIR}" "${OUTPUT}"
echo "Built AppImage: ${OUTPUT}"
