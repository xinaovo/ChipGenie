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
- When changing SMI parsing, keep the hardware-validated SM3265AB/SM3267AE
  rules: duplicate CE slots collapse to one display ID, erased `FFFF` suffix
  slots are skipped, CE/multiplicity is counted separately, controller display
  is `<model> - <version>`, and single-channel labels read `nCE/Single Channel`.
- Vendor auto-detection must use `VendorFamily::detect_from_extended_inquiry`
  (extended INQUIRY CDB `12 00 00 00 4f 00`) and its fixed-offset signature
  checks; do not add controller-specific detection hacks or string matching.
- **Capacity rule:** NAND-derived capacity only (`nand_capacity_mb(prefix) *
  ce_count * channel_factor`); NEVER use SCSI reported capacity in the flash
  line or flash capacity field.
- `database.rs` embeds `data/chipgenie.toml` with `include_str!` and lazily
  parses it via `OnceLock`; runtime external DB loading uses `Cow::Owned`.
