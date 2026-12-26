# AGENTS.md — chipgenie-core

Inherits `../AGENTS.md`.

## Scope

Pure safe-Rust, transport-agnostic core used by the CLI and intended for a
future WebUSB backend.

## Module guidance

- `transport.rs` — `UsbTransport` trait (`control_in`, `bulk_out`, `bulk_in`);
  keep it small and OS-independent.
- `bot.rs` — USB Bulk-Only Transport framing and SCSI commands. Use it for all
  vendor probes; do not add transport-specific shortcuts.
- `alcor.rs`, `phison.rs`, `chipsbank.rs`, `smi.rs`, `ite.rs`, `micov.rs`,
  `innostor.rs`, `sss.rs`, `skymedi.rs` — vendor-specific command sequences and
  response parsing. Keep constants, parsers, and synthetic/captured-vector tests
  alongside the implementation.
- `vendor.rs` — `VendorFamily` detection/selection and unified
  `VendorProbeResult`. Auto detection uses the VID/PID database row first, then
  ChipGenius's extended SCSI INQUIRY signature detector (`0x4b74cb`): bytes
  `5..8` or `0x35..0x38 == "smi"`, bytes `0x28..0x2d` for SPECF/BWSE1/BWSE2,
  bytes `0x24..0x2c` for APPOTECH/Phison/iCreate/SSS/ITE signatures. Keep this
  general; do not add controller-specific or product-string hacks.
- `probe.rs` — orchestrates INQUIRY, READ CAPACITY, extended-INQUIRY vendor
  detection, flash DB lookup, NAND-derived capacity, CE/channel labels, and
  report assembly.
- `report.rs` — JSON-serializable result types and ChipGenius-style text/JSON
  rendering. Preserve output labels/field names expected by tests/docs.
- `database.rs` — structs, UTF-8 TOML parser/validation/lookups for external
  `--db`, and PyMeta compile-time generation of the embedded database. Do not
  introduce WDB/GBK handling here.
- `build.rs` — declares `../../data/chips.toml` as a rebuild input for PyMeta.

## Constraints

- Keep all code `#![forbid(unsafe_code)]` and free of `nusb`/OS dependencies.
- Flash database lookups: exact USB PID beats `*` wildcard; duplicate CE parts
  resolve to the last matching part; 8-hex flash prefix lookup is case-insensitive.
- **Capacity rule:** flash `Total Capacity` must ALWAYS be derived from NAND
  info (flash ID capacity table × CE count × channel factor). NEVER fall back to
  SCSI READ CAPACITY / `reported_capacity`; keep `reported_capacity` only as a
  separate diagnostic for fake-drive detection. Unknown NAND capacity -> `Unknown`.
- Record hardware-validated protocol details and assumptions in
  `RE/VENDOR_PROBES.md` and `ChipGenie/SPEC.md`.
- Add unit/mock-transport tests for fixes; hardware-specific captures are best
  kept as compact synthetic vectors in tests.
