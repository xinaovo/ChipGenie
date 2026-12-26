# AGENTS.md — chipgenie-core/src

Inherits `../AGENTS.md`.

## Rules

- All modules are safe Rust and start with `#![forbid(unsafe_code)]` where they
  are module roots. No `unsafe`, raw pointers, `transmute`, or FFI here.
- No `nusb`, USB fd handling, OS ioctls, or CLI concerns in this directory.
- Vendor probes communicate only through `Bot` and `UsbTransport`; keep command
  builders and response parsers as testable functions.
- When changing report text or JSON, update the corresponding assertions in
  `report.rs` and `probe.rs` tests and keep CLI output compatible.
- When changing SMI parsing, remember the hardware-validated SM3267AE rules:
  duplicate CE slots collapse to one display ID, erased `FFFF` suffix slots are
  skipped, CE/multiplicity is counted separately, and single-channel labels read
  `nCE/Single Channel`.
- `database.rs` contains the only PyMeta compile-time macro usage; static data
  uses `Cow::Borrowed`, runtime external DB loading uses `Cow::Owned`.
