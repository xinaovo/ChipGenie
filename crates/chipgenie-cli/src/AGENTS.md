# AGENTS.md — chipgenie-cli/src

Inherits `../AGENTS.md`.

## Rules

- `main.rs` is the CLI entry point and transport adapter only. Call into
  `chipgenie_core` exports for probing/report formatting; do not duplicate core
  logic.
- Keep `#![forbid(unsafe_code)]`; no libusb, `lsusb`, `sg_raw`, direct ioctls,
  or raw pointer tricks.
- Use the safe `nusb`/`Device::from_fd` path for optional `--linux-usbfs-node`
  testing and preserve RAII driver detach/reattach behaviour.
- Do not change human-output labels or JSON field names without updating
  `chipgenie-core` report code, tests, and docs.
- Do not derive or overwrite flash capacity from SCSI reported capacity in the
  CLI; core owns NAND-derived capacity, and reported capacity stays diagnostic.
