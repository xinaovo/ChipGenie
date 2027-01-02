# AGENTS.md — ChipGenie

Inherits the workspace rules in `../AGENTS.md`.

## Scope

Rust workspace for `chipgenie-core`, the shared `chipgenie-nusb` helper, the
`chipgenie` CLI, the GPUI UI (`chipgenie-ui`), the desktop GUI
(`chipgenie-desktop`), ChipGenie's own UTF-8 TOML database (`data/chipgenie.toml`),
packaging scripts, and optional offline legacy converter.

## Workspace rules

- Read `SPEC.md` and `README.md` before changing CLI behaviour or output shape.
- Keep the core transport-agnostic; only `crates/chipgenie-nusb` (used by
  `chipgenie-cli` and `chipgenie-desktop`) may depend on `nusb` or OS-specific
  USB APIs.
- Every crate and module root keeps `#![forbid(unsafe_code)]`.
- Build/test offline once dependencies are cached:
  ```bash
  cargo test --offline --workspace
  cargo build --offline --workspace
  ```
- Desktop default builds require CPython >= 3.12 with development headers
  because PyMeta converts `data/chipgenie.toml` at compile time; pass
  `--no-default-features` to skip the embedded database.

## Database rules

- Never distribute, commit, embed, or package ChipGenius's `Chips.wdb` or any
  file derived from it (`chips.toml`).
- Only ChipGenie's own `data/chipgenie.toml` is embedded at compile time by the
  PyMeta macro in `crates/chipgenie-core/src/database.rs`; `build.rs` tracks
  `data/chipgenie.toml` so edits trigger re-expansion.
- The built-in Rust converter in `crates/chipgenie-core/src/wdb.rs` (using
  `encoding_rs::GBK`) converts a user-supplied `Chips.wdb` locally to UTF-8
  TOML (`format_version = 1`).
- On startup, check both whether a valid converted `chips.toml` exists (if not,
  prompt the user to drag-and-drop or select `Chips.wdb`) and whether
  ChipGenie's own `chipgenie.toml` exists.
- Keep `scripts/convert_wdb_to_toml.py` in sync with `wdb.rs` if the TOML
  schema changes.

## Detection rules

- Auto vendor selection must use the general ChipGenius extended SCSI INQUIRY
  signature detector when VID/PID is absent from the database; do not add
  per-controller detection hacks or rely on product/manufacturer strings.
- Flash `Total Capacity` is NAND-derived only (`NAND table × CE × channel`).
  Never fall back to `READ CAPACITY` / `reported_capacity`; keep reported
  capacity as separate diagnostic output for fake-drive detection.

## Layout

- `crates/` — Rust workspace members (`chipgenie-core`, `chipgenie-nusb`,
  `chipgenie-cli`, `chipgenie-ui`, `chipgenie-desktop`).
- `packaging/` — Windows, Linux (AppImage), and macOS (`.app`) scripts.
- `data/` — ChipGenie's own `chipgenie.toml` overlay (`chips.toml` is never
  distributed).
- `scripts/` — optional offline Python converter.
