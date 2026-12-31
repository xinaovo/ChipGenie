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
if [[ -f "${ROOT_DIR}/data/chipgenie.toml" ]]; then
    cp "${ROOT_DIR}/data/chipgenie.toml" "${APPDIR}/usr/bin/chipgenie.toml"
fi

cp "${ROOT_DIR}/packaging/linux/chipgenie.desktop" "${APPDIR}/chipgenie.desktop"
cp "${ROOT_DIR}/packaging/linux/chipgenie.desktop" "${APPDIR}/usr/share/applications/chipgenie.desktop"
cp "${ROOT_DIR}/packaging/linux/chipgenie.svg" "${APPDIR}/chipgenie.svg"
cp "${ROOT_DIR}/packaging/linux/chipgenie.svg" "${APPDIR}/usr/share/icons/hicolor/scalable/apps/chipgenie.svg"

cat > "${APPDIR}/AppRun" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

SKIP_ELEVATE="${CHIPGENIE_NO_ELEVATE:-0}"
for arg in "$@"; do
    if [[ "${arg}" == "--no-elevate" ]]; then
        SKIP_ELEVATE="1"
    fi
done

if [[ "$(id -u)" -ne 0 && "${SKIP_ELEVATE}" != "1" && "${CHIPGENIE_ELEVATE_ATTEMPTED:-0}" != "1" ]]; then
    if command -v pkexec >/dev/null 2>&1 && command -v env >/dev/null 2>&1; then
        ENV_BIN="$(command -v env)"
        ENV_ARGS=(CHIPGENIE_ELEVATE_ATTEMPTED=1 NO_AT_BRIDGE=1)
        for var in DISPLAY XAUTHORITY WAYLAND_DISPLAY XDG_RUNTIME_DIR DBUS_SESSION_BUS_ADDRESS XDG_SESSION_TYPE LANG LC_ALL LC_MESSAGES CHIPGENIE_CONFIG_DIR; do
            if [[ -n "${!var:-}" ]]; then
                ENV_ARGS+=("${var}=${!var}")
            fi
        done
        if [[ -z "${CHIPGENIE_CONFIG_DIR:-}" ]]; then
            if [[ -n "${XDG_CONFIG_HOME:-}" ]]; then
                ENV_ARGS+=("CHIPGENIE_CONFIG_DIR=${XDG_CONFIG_HOME}/chipgenie")
            elif [[ -n "${HOME:-}" ]]; then
                ENV_ARGS+=("CHIPGENIE_CONFIG_DIR=${HOME}/.config/chipgenie")
            fi
        fi
        if [[ -z "${XAUTHORITY:-}" && -n "${HOME:-}" && -f "${HOME}/.Xauthority" ]]; then
            ENV_ARGS+=("XAUTHORITY=${HOME}/.Xauthority")
        fi
        TARGET="${HERE}/usr/bin/chipgenie-desktop"
        if [[ -n "${APPIMAGE:-}" && -f "${APPIMAGE}" ]]; then
            ENV_ARGS+=(APPIMAGE_EXTRACT_AND_RUN=1)
            TARGET="${APPIMAGE}"
        fi
        exec pkexec "${ENV_BIN}" "${ENV_ARGS[@]}" "${TARGET}" "$@"
    fi
fi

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
