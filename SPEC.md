# ChipGenie clean-room specification

ChipGenie is a clean-room Rust replacement for the USB flash-drive identification
tool ChipGenius. This specification is derived from behavioural/black-box analysis
only. Do **not** inspect or copy code from the original Windows executable or the
files under `RE/sample` / `RE/unpacked`. Implement from this document alone.

## Non-negotiable constraints

- Rust, no `unsafe` anywhere in our crates: put `#![forbid(unsafe_code)]` in every
  crate root and module root as appropriate. No `unsafe {}`, no raw pointers, no
  `transmute`.
- USB access must use the `nusb` crate (`=0.2.1`) in `chipgenie-nusb` (shared
  by `chipgenie-cli` and `chipgenie-desktop`). Do not shell out to `lsusb`,
  `sg_raw`, libusb, or use ioctls directly.
- Build works offline once dependencies are cached (`cargo build --offline`).
  Desktop UI (`gpui`, `gpui_platform`) and WebAssembly (`wasm-bindgen`,
  `wasm-bindgen-futures`, `js-sys`, `web-sys`) dependencies are permitted from
  crates.io for UI/web crates.
- Architecture must be portable to a future WebUSB backend:
  - Put all pure logic (UTF-8 TOML database parsing, descriptor/INQUIRY
    parsing, USB Bulk-Only Transport framing, vendor protocol parsing, database
    matching, result types, text/JSON rendering) in a transport-agnostic library
    crate `chipgenie-core`.
  - The OS/USB boundary is a small trait in `chipgenie-core`:
    ```rust
    pub trait UsbTransport {
        async fn control_in(&mut self, request: ControlInRequest) -> Result<Vec<u8>, TransportError>;
        async fn bulk_out(&mut self, endpoint: u8, data: &[u8]) -> Result<(), TransportError>;
        async fn bulk_in(&mut self, endpoint: u8, len: usize) -> Result<Vec<u8>, TransportError>;
    }
    ```
    (Rust 1.102 supports async fn in traits; keep methods object-safe not required;
    generic code is fine.) The CLI implements this trait using `nusb`; a future
    WebUSB implementation can implement the same trait using JS Promises/WebUSB.
    Core protocol functions are `async` and generic over `T: UsbTransport`.
    The CLI may use a small safe `block_on` (e.g. `std::task::Waker::noop()` plus
    polling, or `ThreadWaker` with `std::task::Wake`) because the nusb trait methods
    perform their blocking `wait_next_complete` internally and return immediately.
    No `unsafe`.
  - Keep byte-level command builders/parsers (`CBW`, `CSW`, `INQUIRY`, Alcor
    responses) as pure functions so they can be unit tested without hardware.

## Workspace layout

```
ChipGenie/
  Cargo.toml                 # workspace
  SPEC.md
  crates/
    chipgenie-core/
      Cargo.toml
      build.rs               # rerun-if-changed for data/chips.toml
      src/lib.rs             # public API + modules
      src/database.rs        # runtime TOML parser + PyMeta compile-time embedding
    chipgenie-nusb/
      Cargo.toml
      src/lib.rs             # shared nusb transport, enumeration, driver guard
    chipgenie-cli/
      Cargo.toml
      src/main.rs            # binary name: chipgenie
    chipgenie-ui/
      Cargo.toml
      src/lib.rs             # shared high-contrast GPUI view
    chipgenie-desktop/
      Cargo.toml
      src/main.rs            # binary name: chipgenie-desktop
      src/tree.rs            # USB bus/hub/port tree builder
    chipgenie-web/
      Cargo.toml
      src/lib.rs             # WASM entrypoint (reuses chipgenie-ui without tree)
      src/webusb.rs          # WebUSB UsbTransport + database fetch
  packaging/                 # Linux AppImage, macOS .app, Windows, Web scripts
  data/chips.toml            # UTF-8 runtime database (converted at compile time)
  scripts/
    convert_wdb_to_toml.py   # offline legacy Chips.wdb -> UTF-8 TOML converter
```

Runtime data is UTF-8 only: `chipgenie-core` parses UTF-8 TOML for external
`--db` files and contains no WDB parser, GBK decoder, or GBK table. The built-in
fallback database is converted from `data/chips.toml` into static safe-Rust
data structures at compile time with the `pymeta` macro (Python `tomllib`
validates and generates the structs; invalid rows fail the build). Building
therefore requires CPython >= 3.12 and its development headers/library. The
offline converter is the only place that touches the legacy encrypted/GBK source
format; it always writes UTF-8.

## CLI surface

Binary: `chipgenie` (in `chipgenie-cli`).

```
chipgenie list [--json]
chipgenie info [--device <vid:pid>] [--db <path>] [--json] [--no-vendor-probe]
chipgenie decode-db <path> [--json] [--flash-id <hex>]
```

- `list`: enumerate USB devices with `nusb::list_devices().wait()`; print bus/address,
  `VID:PID`, manufacturer/product/serial strings if available, speed, interface
  class summary. `--json` outputs an array.
- `info`: select target device. If `--device vid:pid` given (hex, case-insensitive),
  choose first matching. Otherwise choose the first device that has a USB mass
  storage interface (interface class `0x08`, subclass `0x06`, protocol `0x50`) or
  if none, the first device with class 8 at device level. Error clearly if not found.
  Default database path: `--db`, then `./chips.toml`, `./data/chips.toml`,
  next to the executable, workspace `data/chips.toml`, and finally the
  compile-time generated embedded database. If an explicit `--db` is invalid,
  fail.
- `decode-db`: validate/parse a UTF-8 TOML database, print header date, USB entry
  count, flash entry count, and if `--flash-id` given print the matching DB entry.
- Human output for `info` should closely mirror the reference ChipGenius report
  layout (labels and ordering below). `--json` outputs one structured object.

### Example target/reference output (device used as acceptance vector)

Device: USB ID `058f:6387`, serial `F7904119`, descriptor manufacturer `Generic`,
product `Mass Storage`, bcdUSB `0x0200`, bcdDevice `0x0101`, High Speed, config
`bMaxPower=100` (100 * 2 mA = 200 mA), interface class 8/subclass 6/protocol 0x50,
bulk OUT endpoint `0x01`, bulk IN endpoint `0x82`.

Reference report layout:

```
Description: USB Mass Storage Device(Generic Flash Disk)
Device Type:        Mass Storage Device

Protocal Version: USB 2.00
Current Speed: High Speed
Max Current: 200mA

USB Device ID: VID = 058F PID = 6387
Serial Number: F7904119

Device Vendor: Generic
Device Name: Mass Storage
Device Revision: 0101

Manufacturer: Generic
Product Model: Flash Disk
Product Revision: 8.07

Controller Vendor: Alcor Micro
Controller Part-Number: AU6989SN-GTA [EF01] - F/W FA00
Flash ID code:      98DE94937650 - KIOXIA TC58TEG6DDLTA00 - 1CE/Single Channel [MLC-16K] -> Total Capacity = 8GB
```

Notes:
- Keep the spelling `Protocal Version` to match the reference output (or emit both
  in JSON as `protocol_version`).
- `Device Type` from USB interface class: class 8 => `Mass Storage Device`.
- `Protocal Version`: format BCD `bcdUSB` as `{major:x}.{minor:02x}` where
  major=bcd>>8, minor=bcd&0xff (`0x0200` => `2.00`, `0x0210` => `2.10`,
  `0x0310` => `3.10`). `Current Speed`: nusb `Speed` mapped to
  `Low Speed` / `Full Speed` / `High Speed` / `SuperSpeed` / `SuperSpeedPlus`.
- `Device Vendor`/`Device Name`/`Device Revision`: USB descriptor manufacturer
  string, product string, and `bcdDevice` as 4 uppercase hex digits (`0101`).
- `Manufacturer`/`Product Model`/`Product Revision`: parsed from SCSI `INQUIRY`
  response (vendor bytes 8..16, product bytes 16..32, revision bytes 32..36,
  trimmed of spaces/NULs).
- Description can be `USB Mass Storage Device(<INQUIRY product>)`.
- The legacy `Tools on web` URL column (`dl.mydigit.*`) is intentionally omitted
  from reports and ignored by `convert_wdb_to_toml.py`.
- Include `Reported Capacity` from SCSI READ CAPACITY(10) in JSON and optionally
  in human output as diagnostic data only. For the ChipGenius-style
  `Total Capacity` in the flash line, ALWAYS derive capacity from NAND info
  (`flash-ID capacity table × CE count × channel factor`). NEVER fall back to
  READ CAPACITY / reported capacity; if NAND capacity is unknown, display
  `Unknown` (this tool is used to detect fake-capacity drives).

## Legacy Chips.wdb converter format (offline script only)

Header (16 bytes):

| Offset | Size | Value |
|---:|---:|---|
| 0x00 | 2 | `FF FE` BOM |
| 0x02 | 10 | ASCII date `YYYY-MM-DD` |
| 0x0c | 2 | `0D 0A` CRLF |
| 0x0e | 2 | ASCII magic `WR` |
| 0x10 | rest | XOR-encrypted payload |

Validation: file length >= 16, bytes 0..2 == `FF FE`, bytes 14..16 == `WR`.
(Be tolerant of non-CRLF date? Require CRLF per spec; return clear error otherwise.)

Decrypt payload: for payload index `i`, `plain[i] = cipher[i] ^ KEY[i % 4]` with
`KEY = [0x19, 0x86, 0x10, 0x18]`.

The offline converter decodes `plain` from the legacy GBK encoding, strips
trailing NUL(s), splits on `\r\n`, and ignores empty lines. It emits UTF-8 TOML
with the schema shown in `README.md`; the Rust core does not parse this format.

Two record kinds:
1. Lines containing `\t`: USB device table, exactly 8 tab-separated columns:
   `vid`, `pid` (`*` wildcard or 4 hex), `chip_vendor`, `chip_model`,
   `brand_vendor`, `description_or_note`, `url`, `tool_version`.
   Match VID/PID case-insensitively, prefer exact PID row over `*` row; if multiple
   exact rows, first wins.
2. Lines without `\t` and length > 11: flash table. Format:
   `{8 hex flash-id prefix}{kind}-{page_size}<spaces>{part list}` where
   `kind` is one of `SLC`, `MLC`, `TLC`, `QLC`, `page_size` e.g. `2K`, `16K`,
   and `part list` is `#[?]`-separated entries formatted `[<n>CE]<part-number>`
   (e.g. `[1CE]TC58TEG6DDLTA00#[2CE]TH58TEG7DDLBA4C`). Lookup key is first 8 hex
   chars of the flash ID, uppercase. Parse prefix, kind, page size, and each
   part entry's CE count + part number. (Ignore malformed trailing lines/NUL safely.)
   Store rows in insertion order.

## USB Bulk-Only Transport (BOT) in core

Implement pure CBW builder / CSW parser and an async helper:

- CBW is 31 bytes (little-endian): signature `0x43425355`, incrementing tag,
  `dCBWDataTransferLength` (data bytes expected), `bmCBWFlags` (`0x80` for IN,
  `0x00` for OUT), `bCBWLUN=0`, `bCBWCBLength = cdb.len()`, 16-byte CBWCB zero
  padded with CDB copied at start.
- Send CBW on bulk OUT. If data-in expected, read data on bulk IN (transport may
  request a packet-aligned length and return actual bytes); if data-out, send on
  bulk OUT. Then read 13-byte CSW on bulk IN: signature `0x53425355` (LE), echo tag,
  residue, status byte (`0` = pass, `1` = failed, `2` = phase error). Return data
  and abort on non-zero status/signature mismatch.
- SCSI commands needed:
  - TEST UNIT READY: CDB `[0x00;6]`, no data.
  - INQUIRY: CDB `[0x12,0,0,0,36,0]`, 36 bytes IN.
  - READ CAPACITY(10): CDB `[0x25,0,0,0,0,0,0,0,0,0]`, 8 bytes IN. Parse
    big-endian last LBA (u32) + block length (u32); capacity bytes =
    `(last_lba as u64 + 1) * block_length as u64`.
  - For all IN transfers request `data_in_len` (CLI adapter rounds up to endpoint
    max packet size, returns actual bytes). For 36-byte INQUIRY / 8-byte capacity
    and 13-byte CSW, actual lengths are 36/8/13, not 512.

## Vendor selection notes

Auto mode replicates ChipGenius's dispatcher order (`0x4a2bc9..0x4a89bd`):

1. Run the general extended-INQUIRY hint detector (`0x4b74cb`): send SCSI
   INQUIRY with CDB `[0x12, 0, 0, 0, 0x4f, 0]` / 0x80-byte data-in, then
   classify fixed response byte offsets:
   - bytes `5..8` or `0x35..0x38` == `"smi"` -> SMI
   - bytes `0x28..0x2d` == `"SPECF"` / `"BWSE1"` -> IS918_BW; `"BWSE2"` ->
     IS918M_GA
   - bytes `0x24..0x2c` == `"APPOTECH"` -> SiliconGo
   - bytes `0x24..0x2c` == `"PMAP1234"` / `"FFAP1234"` / `"SMHD4321"` -> Phison
   - bytes `0x24..0x2c` == `"iCreate "` -> iCreate
   - bytes `0x24..0x2c` starts with `3SDSK`, `HAGA`, `5SDSK`, `6SDS`, `FSDSK`,
     `TREKDSK`, `TESTK`, `HSDSK`, `HAGIWARA`, or `disk2go` -> SSS
   - bytes `0x24..0x2c` starts with `UTFF`, `Utff`, or `ITEu` -> ITE
2. If no extended-INQUIRY probe succeeds, try the matched VID/PID database row
   (using word-boundary matching so names like `Logitech` do not false-match
   `ITE`).
3. Otherwise walk ChipGenius's ordered fallback cascade (`Micov`, `Chipsbank`,
   `Alcor`, `SiliconGo`, `Skymedi`, `Innostor`, `Netac`, `FirstChip`), stopping
   at the first probe that succeeds.

Do not add controller-specific detection hacks or rely on USB/product strings.

SMI (SM3265AB and SM3267AE hardware-validated): the call-1 compact model at
`0x4d` selects the fallback `F0 2A` -> `F0 06` path; call-3 `0x190` gives the
version. In the call-4 `SM326x` layout, repeated CE slots collapse to one
displayed 6-byte ID, erased `FFFF` suffix slots are ignored, CE count counts
matching masked slots, and channel factor 1 renders as `nCE/Single Channel`.
Controller display is `<model> - <version>`. Flash DB parts with duplicate CE
counts resolve to the last matching part; SuperSpeed `bMaxPower` is in 8 mA
units.

**Capacity rule:** NAND capacity is `per-chip capacity from flash-ID table ×
CE count × channel factor`; never use SCSI `READ CAPACITY` as flash capacity.
Reported capacity is diagnostic-only for fake-drive detection; unknown NAND
capacity renders as `Unknown`.

## Alcor vendor detection protocol (implement in core)

Only run if mass storage interface has bulk IN and OUT endpoints. Sequence (all
vendor commands are 512-byte data-IN, CDB transferred as given):

1. Command A: CDB length 1: `[0x9A]`. Response length >= 17 required.
   - Validate signature: `resp[6] == 0xA1 && resp[11] == 0xA2 && resp[16] == 0xA3`.
   - `chip_code = u16::from_be_bytes([resp[4], resp[5]])` (e.g. `0xEF01`).
   - Map chip code to Alcor controller name using the table below (default:
     `format!("Unknown(0x{:04X})", chip_code)`).
2. Command B: CDB length 8: `[0xFA, 0x0E, 0, 0, 0, 0, 0, 0]`.
   - `firmware = format!("{:04X}", u16::from_be_bytes([resp[6], resp[7]]))`
     (sample response: `resp[6]=0xFA, resp[7]=0x00` => `FA00`).
3. Command C: CDB length 8: `[0xFA, 0x00, 0, 0, 0, 0, 0, 0]`.
   - Response 512 bytes = 8 blocks of 16 bytes. For each block, candidate flash
     ID is first 6 bytes. A block is valid if the first 6 bytes are not all
     `0xFF` and not all `0x00` (this device: block0 `98 de 94 93 76 50` valid,
     blocks 1..7 begin `ff ff ff ff ff ff`).
   - Flash ID code string = uppercase hex of the 6 bytes (e.g.
     `98DE94937650`). Number of valid blocks = `ce_count`; single-channel
     labels are `{n}CE/Single Channel` (dual-channel `{n}CE/Dual Channel`).
   - For each valid flash ID, look up its first 8 uppercase hex chars in the
     database flash table. If found:
     - choose part whose parsed CE count equals valid-block count, else first part;
     - display `{flash_id} - {flash_vendor} {part_number} - {ce_label} [{kind}-{page_size}] -> Total Capacity = {capacity}`.
     - `flash_vendor` from first byte of flash ID: at minimum `0x98 => KIOXIA`;
       include common IDs (`0x2C=>Micron`, `0xAD=>SK hynix`, `0xEC=>Samsung`,
       `0x45=>SanDisk`, `0x89=>Intel`) else omit/`Unknown`.
     - Capacity: derive from NAND info only using a per-chip flash-ID capacity
       table multiplied by CE count and channel factor (e.g.
       `98DE9493` => 8 GiB/chip, `98D7A032` => 4 GiB/chip,
       `2CA40832` => 32 GiB/chip). NEVER use READ CAPACITY reported capacity;
       unknown NAND capacity renders as `Unknown`.
   - If vendor commands fail, still produce descriptor/INQUIRY/database report and
     record the vendor probe error; do not fail the whole `info` command.
   - Controller vendor for Alcor is `Alcor Micro`; Controller Part-Number display
     is `"{part} [{chip_code:04X}] - F/W {firmware}"`.

### Alcor chip-code -> part mapping

Include this table (extracted from black-box/switch analysis):
```
0x7660 SC908L/AU6989L
0x7662 AU6998N
0xa101 AU3151
0xab41 SC908L/AU6989L
0xac43 AU9387
0xae42 AU6384
0xaf05 AU6384
0xba01 AU6983/FC8308
0xbb07 AU6984
0xbb09 AU6984
0xbc01 AU6986
0xbc07 AU6986
0xbd01 AU6988
0xbd02 AU6988/AU6986
0xbd05 AU6984/AU6988
0xca07 SC708AN/AU6987AN
0xca08 SC908AN/AU6989AN
0xca09 SC708AN/AU6987AN
0xcc01 SC908NL/AU6989NL
0xcd03 SC908/AU6989
0xce02 SC908(N)L/AU6989(N)L
0xcf02 SC908(N)L/AU6989(N)L
0xd002 SC908/AU6989
0xd203 SC508B(FC8508B)/AU6985B
0xd403 SC508B(FC8508B)/AU6985B
0xe001 SC908/AU6989
0xe204 SC908AN(L)/AU6989AN(L)
0xe302 SC908AN(L)/AU6989AN(L)
0xe304 SC908AN(L)/AU6989AN(L)
0xe306 SC908AN/AU6989AN
0xe505 SC908SN/AU6989SN
0xe509 SC908SN/AU6989SN
0xe50b AU6989SN/AU6989ANL
0xe50e SC908SN/AU6989SN
0xe512 SC908SN/AU6989SN
0xe802 SC908SN/AU6989SN
0xeb02 SC908SN/AU6989SN
0xec05 AU6989SN-GT
0xec07 AU6989SN-GT
0xef00 AU6989SNL
0xef01 AU6989SN-GTA
0xf101 AU6989SNL-B
0xf204 AU6989SN-GTB
0xf206 AU6989SN-GTB
0xf401 AU3150
0xf402 AU3150C
0xf500 AU6989SN-GTC
0xf502 AU6989SN-GTC
0xf700 AU6989SN-GTD
0xf800 AU6989SN-GTE
0xf880 AU6989SN-GTE
0xf8c0 AU6989SN-GTE
0xf980 AU6989SN-GTF
0xfa80 AU6989SN-GTF
```
Special codes (`0xddb8`/`0xdddc` descriptions in analysis) are optional; add if
desired as `SC908 <Special>` / `SC908N <Special>` when tests don't conflict.

## Captured hardware test vectors (use in unit tests)

Descriptor/config of target (from nusb/sysfs):
- VID 0x058F, PID 0x6387, bcdDevice 0x0101, bcdUSB 0x0200
- manufacturer "Generic", product "Mass Storage", serial "F7904119"
- config: bMaxPower raw 100 (=> 200 mA), interface 0 class 8 subclass 6 protocol 0x50
- endpoints: bulk OUT 0x01, bulk IN 0x82, max packet 512

SCSI INQUIRY response (36 bytes):
```
00 80 04 02 1f 00 00 00 47 65 6e 65 72 69 63 20
46 6c 61 73 68 20 44 69 73 6b 20 20 20 20 20 20
38 2e 30 37
```
=> vendor `Generic`, product `Flash Disk`, revision `8.07`.

READ CAPACITY(10) response (8 bytes):
```
00 78 07 ff 00 00 02 00
```
=> last LBA 0x007807FF, block size 512.

Alcor 0x9A response first 64 bytes (512 total):
```
00 78 08 00 ef 01 a1 00 00 00 00 a2 00 00 00 00
a3 00 01 a4 00 00 00 00 00 a5 00 00 00 00 00 01
a6 00 00 a7 00 00 a8 01 a9 00 00 aa 01 cc 00 ab
00 00 00 00 00 00 01 00 50 00 00 00 00 00 00 00
```
=> signature bytes 6/11/16 = A1/A2/A3, chip code bytes 4..6 = EF01.

Alcor 0xFA 0x0E response first 64 bytes (512 total):
```
00 00 98 01 04 02 fa 00 4a ef 01 cc 01 40 00 00
4a 00 00 40 22 00 0c 00 00 00 00 00 00 00 00 00
4f 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
48 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
4e 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
```
=> firmware bytes 6..8 = FA 00.

Alcor 0xFA 0x00 response: 512 bytes, block0 first 16 bytes:
```
98 de 94 93 76 50 fd e4 00 00 00 00 00 00 90 90
```
blocks 1..7 first 6 bytes are all `FF`. => valid flash ID `98DE94937650`.

Database test facts (converted `data/chips.toml`):
- Header date `2019-12-29`; the file is valid UTF-8 TOML
- USB entries: 596 (all 8 columns), Flash entries: 1136
- VID `058F` PID `*` -> row: `058F * Alcor(安国)` (legacy tool URL column ignored)
- Flash lookup `98DE94937650` (prefix `98DE9493`) ->
  `98DE9493MLC-16K [1CE]TC58TEG6DDLTA00#[2CE]TH58TEG7DDLBA4C`
  => kind MLC, page 16K, part 1CE TC58TEG6DDLTA00 (selected for ce_count=1).

## CLI Linux testing helper and cleanup

When opening via nusb on Linux, after opening the device detach the kernel driver
for the selected interface before claiming it, and **always reattach it on all
exit paths** (implement a safe RAII guard and/or explicit cleanup; do not leave the
device unusable). Support an optional hidden/global CLI flag
`--linux-usbfs-node <path>` (cfg(unix)): open that character-device path with
`std::fs::OpenOptions::new().read(true).write(true)`, convert the `File` into
`std::os::fd::OwnedFd` safely, and call `nusb::Device::from_fd(fd).wait()`. This is
needed because on this test machine normal `/dev/bus/usb/...` is root-only but
`/dev/vboxusb/...` is group-readable. Keep this out of core. Also select device
by `--device vid:pid` before opening.

## Deliverables / verification

- Working workspace in `ChipGenie/` with `cargo test --offline` passing and
  `cargo build --offline` producing `target/debug/chipgenie` (or release).
- Unit tests covering: UTF-8 TOML database parsing, USB/flash lookup, BOT CBW/CSW
  encode/parse, INQUIRY + capacity
  parsing, Alcor responses (captured vectors above), chip-code mapping, flash DB
  line parsing + CE selection, JSON serialisation shape.
- `chipgenie decode-db data/chips.toml` must report date 2019-12-29, 596 USB
  entries, 1136 flash entries; `--flash-id 98DE94937650` shows the match.
- If hardware accessible via `--linux-usbfs-node`, `chipgenie info --device
  058f:6387 --linux-usbfs-node /dev/vboxusb/001/00X --db data/chips.toml`
  should produce the reference fields/values listed above (same controller part,
  firmware FA00, flash ID 98DE94937650, part TC58TEG6DDLTA00, 1CE/Single Channel
  MLC-16K, capacity 8GB).
- Keep code idiomatic, documented, and strictly safe Rust.

## Update: TOML database replacement

The runtime database format is UTF-8 TOML (`data/chips.toml`), as described in
`README.md`. The legacy `Chips.wdb` reader and in-crate GBK decoder have been
removed from `chipgenie-core`; only `scripts/convert_wdb_to_toml.py` handles
legacy source files offline and converts them to UTF-8 TOML. The CLI resolves
TOML files by default and embeds `data/chips.toml` as a fallback.
