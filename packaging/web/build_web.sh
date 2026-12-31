#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
DIST_DIR="${ROOT_DIR}/dist/web"

cargo build \
    --manifest-path "${ROOT_DIR}/Cargo.toml" \
    --release \
    --target wasm32-unknown-unknown \
    -p chipgenie-web

mkdir -p "${DIST_DIR}"
cp "${ROOT_DIR}/packaging/web/index.html" "${DIST_DIR}/index.html"

if [[ -f "${ROOT_DIR}/data/chips.toml" ]]; then
    cp "${ROOT_DIR}/data/chips.toml" "${DIST_DIR}/chips.toml"
fi
if [[ -f "${ROOT_DIR}/data/chipgenie.toml" ]]; then
    cp "${ROOT_DIR}/data/chipgenie.toml" "${DIST_DIR}/chipgenie.toml"
fi

if ! command -v wasm-bindgen >/dev/null 2>&1; then
    echo "WASM binary built at: ${ROOT_DIR}/target/wasm32-unknown-unknown/release/chipgenie_web.wasm"
    echo "wasm-bindgen CLI not found. Install it and run:"
    echo "  wasm-bindgen --target web --out-dir \"${DIST_DIR}\" \"${ROOT_DIR}/target/wasm32-unknown-unknown/release/chipgenie_web.wasm\""
    exit 0
fi

wasm-bindgen \
    --target web \
    --out-dir "${DIST_DIR}" \
    "${ROOT_DIR}/target/wasm32-unknown-unknown/release/chipgenie_web.wasm"

echo "Built web bundle at: ${DIST_DIR}"
