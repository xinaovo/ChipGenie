# AGENTS.md — ChipGenie scripts

Inherits `../AGENTS.md`.

## Scope

Offline tooling only. Currently `convert_wdb_to_toml.py` converts legacy
ChipGenius `Chips.wdb` databases into UTF-8 TOML.

## Rules

- This is the **only** place in `ChipGenie/` allowed to handle legacy
  encrypted/XOR `Chips.wdb` data and legacy GBK decoding.
- Output must be explicitly UTF-8 bytes whether writing a file or stdout; never
  emit locale-dependent or GBK output.
- Preserve deterministic output (stable ordering/formatting) so the shipped
  `data/chips.toml` can be reproduced byte-for-byte.
- Do not add runtime dependencies from Rust crates on this script; it is an
  offline maintainer tool only.
- When changing the converter, compare output with the built-in Rust
  converter (`chipgenie convert-wdb`) and run `cargo test --offline` in
  `ChipGenie/`.
