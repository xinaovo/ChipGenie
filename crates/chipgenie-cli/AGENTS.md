# AGENTS.md — chipgenie-cli

Inherits `../AGENTS.md`.

## Scope

The `chipgenie` binary: clap CLI, `nusb` transport adapter, device selection,
safe async block_on, kernel-driver guard, and top-level error handling.

## Rules

- Keep all `nusb` and OS-specific code in this crate; do not move protocol
  parsing or database logic here.
- Use only safe Rust (`#![forbid(unsafe_code)]`); implement `block_on` with
  `std::task::Wake`/safe polling, never `unsafe` or raw polling hacks.
- Preserve CLI surface: `list`, `info` (`--device`, `--db`, `--json`,
  `--no-vendor-probe`, `--probe-vendor`), `decode-db` (`--json`, `--flash-id`),
  and the hidden Linux `--linux-usbfs-node` helper.
- On opening a mass-storage interface, detach the Linux kernel driver via
  `DriverGuard` and always reattach on all exit paths.
- Database loading order remains: explicit `--db`, local `chips.toml`/
  `data/chips.toml`, executable-adjacent files, workspace layout, then the
  compile-time embedded database. Explicit invalid `--db` is a hard error.
- Keep CLI tests/build offline: `cargo test --offline`, `cargo build --offline`.
- Preserve the distinction between NAND-derived `flash_capacity` / flash line
  capacity and diagnostic-only SCSI `reported_capacity`; never merge reported
  capacity into the flash capacity field.
