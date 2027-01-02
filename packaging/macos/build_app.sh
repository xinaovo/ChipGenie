#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
DIST_DIR="${ROOT_DIR}/dist"
APP_BUNDLE="${DIST_DIR}/ChipGenie.app"
TARGET_TRIPLE="${TARGET_TRIPLE:-}"

BUILD_ARGS=(--manifest-path "${ROOT_DIR}/Cargo.toml" --release -p chipgenie-desktop)
if [[ -n "${TARGET_TRIPLE}" ]]; then
    BUILD_ARGS+=(--target "${TARGET_TRIPLE}")
    BIN_PATH="${ROOT_DIR}/target/${TARGET_TRIPLE}/release/chipgenie-desktop"
else
    BIN_PATH="${ROOT_DIR}/target/release/chipgenie-desktop"
fi
if [[ "${NO_EMBEDDED_DB:-0}" == "1" ]]; then
    BUILD_ARGS+=(--no-default-features)
fi

cargo build "${BUILD_ARGS[@]}"

rm -rf "${APP_BUNDLE}"
mkdir -p "${APP_BUNDLE}/Contents/MacOS" "${APP_BUNDLE}/Contents/Resources"

cp "${BIN_PATH}" "${APP_BUNDLE}/Contents/MacOS/chipgenie-desktop"
chmod 755 "${APP_BUNDLE}/Contents/MacOS/chipgenie-desktop"
cp "${ROOT_DIR}/packaging/macos/Info.plist" "${APP_BUNDLE}/Contents/Info.plist"
cp "${ROOT_DIR}/packaging/macos/chipgenie.icns" "${APP_BUNDLE}/Contents/Resources/chipgenie.icns"

if [[ ! -f "${ROOT_DIR}/data/chipgenie.toml" ]]; then
    echo "error: missing ${ROOT_DIR}/data/chipgenie.toml" >&2
    exit 1
fi
cp "${ROOT_DIR}/data/chipgenie.toml" "${APP_BUNDLE}/Contents/MacOS/chipgenie.toml"

echo "Built macOS app bundle: ${APP_BUNDLE}"
