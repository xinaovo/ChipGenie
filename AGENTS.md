# AGENTS.md — ChipGenie

Inherits the workspace rules in `../AGENTS.md`.

## Scope

Rust workspace for the `chipgenie` CLI and `chipgenie-core` library, plus the
UTF-8 TOML database and offline legacy converter.

## Workspace rules

- Read `SPEC.md` and `README.md` before changing CLI behaviour or output shape.
- Keep the core transport-agnostic; only `crates/chipgenie-cli` may depend on
  `nusb` or OS-specific APIs.
- Every crate and module root keeps `#![forbid(unsafe_code)]`.
- Build/test offline:
  ```bash
  cargo test --offline
  cargo build --offline
  ```
- Building requires CPython >= 3.12 with development headers because PyMeta
  converts the embedded database at compile time.

## Database rules

- `data/chips.toml` is the runtime database (UTF-8 TOML, format_version 1).
- The embedded fallback is generated into static Rust data at compile time by
  the PyMeta macro in `crates/chipgenie-core/src/database.rs`; `build.rs` tracks
  `data/chips.toml` so edits trigger re-expansion.
- Runtime code parses UTF-8 TOML only for external `--db` files. Never add WDB
  parsing, XOR decryption, or GBK decoding to the Rust crates.
- Legacy conversion belongs solely in `scripts/convert_wdb_to_toml.py` and must
  write explicit UTF-8 bytes.
- Avoid hand-editing generated TOML; if the database must change, update the
  converter/regenerate and keep converter output deterministic.

## Detection rules

- Auto vendor selection must use the general ChipGenius extended SCSI INQUIRY
  signature detector when VID/PID is absent from the database; do not add
  per-controller detection hacks or rely on product/manufacturer strings.
- Flash `Total Capacity` is NAND-derived only (`NAND table × CE × channel`).
  Never fall back to `READ CAPACITY` / `reported_capacity`; keep reported
  capacity as separate diagnostic output for fake-drive detection.

## Layout

- `crates/` — Rust workspace members (`chipgenie-core`, `chipgenie-cli`).
- `data/` — shipped `chips.toml`.
- `scripts/` — offline converter.
