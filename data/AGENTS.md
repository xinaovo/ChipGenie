# AGENTS.md — ChipGenie data

Inherits `../AGENTS.md`.

## Scope

`chipgenie.toml` — ChipGenie's own UTF-8 TOML database overlay, embedded into
`chipgenie-core` at compile time when built with `embedded-db`.

## Rules

- Never commit, distribute, embed, or package ChipGenius's `Chips.wdb` or any
  TOML derived from it (`chips.toml`).
- Keep `chipgenie.toml` valid UTF-8 TOML with `format_version = 1`, `date =
  "YYYY-MM-DD"`, `[[usb]]` rows, and optional `[[flash]]` rows.
- `chipgenie.toml` is parsed by the PyMeta macro at compile time; schema errors
  fail the Rust build. `build.rs` tracks this file for rebuilds.
- Users generate their local `chips.toml` from their own `Chips.wdb` via the
  built-in converter (desktop drag-and-drop / file picker or
  `chipgenie convert-wdb <Chips.wdb>`).
