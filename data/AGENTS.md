# AGENTS.md — ChipGenie data

Inherits `../AGENTS.md`.

## Scope

`chips.toml` — the distributed UTF-8 TOML database embedded into
`chipgenie-core` at compile time.

## Rules

- Keep the file valid UTF-8 TOML with `format_version = 1`, `date =
  "YYYY-MM-DD"`, `[[usb]]` rows, and `[[flash]]` rows.
- Never add legacy binary `Chips.wdb` data or GBK encoding artifacts here.
- Prefer regenerating from a legacy file with:
  ```bash
  python3 scripts/convert_wdb_to_toml.py ../RE/sample/Chips.wdb -o data/chips.toml
  ```
- The checked-in database is expected to contain 596 USB entries and 1136 flash
  entries for date `2019-12-29`, valid UTF-8 with Chinese names intact, and
  converter output must match byte-for-byte.
- The file is parsed by the PyMeta macro at compile time; schema errors fail the
  Rust build. `build.rs` tracks this file for rebuilds.
- `decode-db data/chips.toml --flash-id 98DE94937650` and
  `--flash-id 98D7A03276D6` are useful lookup checks.
