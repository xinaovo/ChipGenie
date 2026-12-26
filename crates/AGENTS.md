# AGENTS.md — ChipGenie crates

Inherits `../AGENTS.md`.

## Scope

Cargo workspace members:

- `chipgenie-core/` — transport-agnostic protocol, database, probing, reports.
- `chipgenie-cli/` — `chipgenie` binary, `nusb` transport adapter, CLI parsing.

## Rules

- Keep the dependency direction one-way: `chipgenie-cli` depends on
  `chipgenie-core`; core never depends on CLI or `nusb`.
- Only use crates already present in the local Cargo cache.
- Every crate root and module root keeps `#![forbid(unsafe_code)]`.
- Protocol/data logic belongs in core with pure tests; CLI contains only
  argument parsing, device selection, transport wiring, and output dispatch.
- Core flash capacity must always come from NAND info, never from SCSI reported
  capacity; core vendor auto-detection must use ChipGenius's extended-INQUIRY
  signature algorithm, not controller-specific or string-matching hacks.
- Run `cargo test --offline` and `cargo build --offline` from `ChipGenie/`.
