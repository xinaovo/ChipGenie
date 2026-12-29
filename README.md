# ChipGenie

Clean-room Rust replacement for ChipGenius (initial CLI version).

- Pure safe Rust (`#![forbid(unsafe_code)]` in every crate/module root)
- USB access through `nusb` (`=0.2.1`)
- Transport-agnostic `chipgenie-core` library designed for a future WebUSB backend
- Distributed database is **UTF-8 TOML** (`data/chips.toml`); ChipGenie's
  parser never reads the original binary/GBK `Chips.wdb` format. An offline
  Python converter handles legacy files and emits UTF-8 TOML
- The built-in database is converted from `data/chips.toml` into static Rust
  data structures **at compile time** using
  [PyMeta](https://github.com/shBLOCK/pymeta) (CPython >= 3.12 required at build
  time); external `--db` files are still parsed from UTF-8 TOML at runtime
- Implements USB Bulk-Only Transport, SCSI INQUIRY / READ CAPACITY, and
  vendor-specific probes selected from the database controller vendor:
  - Alcor Micro (`9A`, `FA 0E`, `FA 00`) — hardware-validated on AU6989SN-GTA
    (058F:6387)
  - Phison PS2251 (`06 1D ...`, `06 05`, `06 56`)
  - Chipsbank CBM (`E3`/`EA`/`E6` command families)
  - Silicon Motion SMI (`F0 04`/`F0 20`/`F0 2A`/`F0 06`) — hardware-validated
    on SM3265AB (18A5:0243) and SM3267AE (090C:1000)
  - ITE/IT (`INQUIRY`, `F2`, `FD 10`, `FD 80` loop)
  - Micov/Maxio (`D3` info + `D6` CE loop)
  - Innostor (`INQU`, `NFTL`, `NAND`)
  - SSS/Toshiba (`FF 02`/`FF 07`/reset/retry, CID parsing)
  - Skymedi (`CA` inquiry, register save/update, `C8` flash read)
  - FirstChip (`F1 01 ... A0`, `F1 00 ... A1`)
  - IS918 / Buildwin (`E0 10 06 90 ...` BW, `CA 00/0F ... AS` IS918M_GA)
  - iCreate (`12 00 00 00 4F 00`, `C2 01 90 ... 69 BA`)
  - SiliconGo / Yeestor (`A1`, `A5`)
  - Netac (`F5 01`, `F5 09`, `F5 00`)
  - extensible `VendorFamily`/`VendorProbeResult` framework for more families
- Auto vendor detection follows ChipGenius's dispatcher (`0x4a2bc9..0x4a89bd`):
  1. issue an extended SCSI INQUIRY (`12 00 00 00 4f 00`) first and classify
     controller signatures at fixed response byte offsets (`smi` at `5..8` or
     `0x35..0x38`, SPECF/BWSE1/BWSE2, APPOTECH, Phison/iCreate/SSS/ITE
     signatures);
  2. if no extended-INQUIRY probe succeeds, try the matched VID/PID database
     row (with word-boundary vendor matching to avoid false positives like
     `Logitech` -> `ITE`);
  3. otherwise walk ChipGenius's ordered fallback cascade (`Micov`,
     `Chipsbank`, `Alcor`, `SiliconGo`, `Skymedi`, `Innostor`, `Netac`,
     `FirstChip`), stopping at the first probe that succeeds
- Flash `Total Capacity` is always derived from NAND info (ChipGenius's
  `0x423ca7` device-code capacity table × CE count × channel factor), never
  from SCSI `READ CAPACITY`. Reported capacity is kept separately as diagnostic
  data for detecting fake-capacity drives; unknown NAND capacity is shown as
  `Unknown`

## Why TOML instead of SQLite?

The converted database has ~600 USB rows and ~1,100 flash rows and is static
and read-only at runtime. TOML is a better fit than SQLite here:

- plain UTF-8 text: reviewable, diffable, easy to edit and merge
- no native SQLite dependency/unsafe FFI; portable to WASM/WebUSB builds
- converted at compile time by the PyMeta macro into `&'static` arrays/strings
  (`Cow::Borrowed`) with no runtime TOML parsing or heap allocation for the
  embedded fallback; external files can still be loaded at runtime
- no schema migration/query engine overhead for a small lookup table

## Build and test

Building with the default `embedded-db` feature runs PyMeta, which embeds
CPython to convert `data/chips.toml` into Rust static data at compile time. You
need CPython **>= 3.12** and its development headers/library (PyO3 links against
it). The `build.rs` script declares `data/chips.toml` as a build input, and
invalid database rows fail compilation.

```bash
cd ChipGenie
python3 --version   # must be >= 3.12
cargo build --offline
cargo test --offline
```

To build **without** the embedded database (no PyMeta/CPython required at build
time; requires an external `chips.toml` via `--db` or one of the default search
paths at runtime):

```bash
cd ChipGenie
cargo build --offline --no-default-features -p chipgenie-cli
cargo test --offline --no-default-features --workspace
```

Lint with Clippy (workspace lints enforce `unsafe_code = "forbid"` and `clippy::all`):

```bash
cd ChipGenie
cargo clippy --offline --workspace --all-targets -- -D warnings
cargo clippy --offline --workspace --all-targets --no-default-features -- -D warnings
```

Binary: `ChipGenie/target/debug/chipgenie`

## Database

The runtime database is `ChipGenie/data/chips.toml`. The CLI resolves a database
in this order:

1. `--db <path>`
2. `./chips.toml`, then `./data/chips.toml`
3. `chips.toml` / `data/chips.toml` next to the executable
4. `data/chips.toml` in the workspace layout
5. fallback: the static Rust data generated at compile time from
   `data/chips.toml` by the PyMeta macro in `database.rs` (no runtime TOML
   parsing is involved)

Schema (see `data/chips.toml`):

```toml
format_version = 1
date = "2019-12-29"
source = "ChipGenius Chips.wdb (converted)"

[[usb]]
vid = "058F"
pid = "*"                 # or exact 4-hex PID
chip_vendor = "Alcor(安国)"
chip_model = "AU6989"
brand_vendor = ""
description = ""
tool_version = ""

[[flash]]
flash_id = "98DE9493"     # first 8 hex digits of the 6-byte flash ID
kind = "MLC"              # SLC/MLC/TLC/QLC
page_size = "16K"
parts = [
  { ce = 1, part = "TC58TEG6DDLTA00" },
  { ce = 2, part = "TH58TEG7DDLBA4C" },
]
```

### Converting a legacy `Chips.wdb`

The original `Chips.wdb` is not distributed with ChipGenie. If you have a
legally obtained copy, regenerate `data/chips.toml` with the included offline
converter. The script performs the legacy header check, XOR decryption, GBK
input decoding, and writes UTF-8 TOML; the runtime has no WDB parser, no GBK
decoder, and no GBK lookup table:

```bash
python3 scripts/convert_wdb_to_toml.py /path/to/Chips.wdb -o data/chips.toml
```

The converter reports entry counts and skips malformed rows with a warning.
The checked-in `data/chips.toml` was generated from the sample originally
supplied for analysis (`596` USB entries, `1136` flash entries, date
`2019-12-29`).

## Usage

```bash
# List USB devices
./target/debug/chipgenie list
./target/debug/chipgenie list --json

# Inspect a mass-storage device (auto-selects first mass-storage device)
./target/debug/chipgenie info
./target/debug/chipgenie info --device 058f:6387 --db data/chips.toml
./target/debug/chipgenie info --device 058f:6387 --json --no-vendor-probe
./target/debug/chipgenie info --device 13fe:4200 --probe-vendor phison

# Validate/inspect the TOML database and look up a flash ID
./target/debug/chipgenie decode-db data/chips.toml
./target/debug/chipgenie decode-db data/chips.toml --flash-id 98DE94937650
```

On Linux, if the normal `/dev/bus/usb/...` node is not writable, the CLI has a
hidden testing helper (still using `nusb::Device::from_fd`):

```bash
./target/debug/chipgenie --linux-usbfs-node /dev/vboxusb/001/008 \
  info --device 058f:6387
```

The CLI detaches the Linux kernel driver for the selected interface before
claiming it and reattaches it on every exit path.

## Architecture / WebUSB portability

```
crates/chipgenie-core/
  build.rs       # tracks data/chips.toml so PyMeta re-expands on changes
  transport.rs   # UsbTransport async trait (control_in / bulk_out / bulk_in)
  database.rs    # UTF-8 TOML runtime parser, PyMeta compile-time embedded data, lookups
  bot.rs         # CBW/CSW framing, SCSI INQUIRY/READ CAPACITY
  alcor.rs       # Alcor response parsing, chip-code map, vendor probe
  phison.rs      # Phison PS2251 probe/response parsing
  chipsbank.rs   # Chipsbank CBM probe
  smi.rs         # Silicon Motion probe
  ite.rs         # ITE/IT probe
  micov.rs       # Micov/Maxio probe
  innostor.rs    # Innostor probe (INQU/NFTL/NAND)
  sss.rs         # SSS/Toshiba probe
  skymedi.rs     # Skymedi common probe path
  firstchip.rs   # FirstChip FC1178/FC1179/ZC3270 probe
  is918.rs       # IS918_BW and IS918M_GA probes
  icreate.rs     # iCreate i5128/i5188 probe
  silicongo.rs   # SiliconGo / Yeestor probe
  netac.rs       # Netac F5 probe
  vendor.rs      # VendorFamily detection, DB-based probe selection, common result type
  probe.rs       # transport-agnostic probing + report assembly
  report.rs      # result structs, human and JSON rendering
crates/chipgenie-cli/
  main.rs        # clap CLI, nusb backend adapter, safe block_on, driver guard
data/
  chips.toml     # distributed ChipGenie database (TOML, embedded at build time)
scripts/
  convert_wdb_to_toml.py # offline legacy Chips.wdb -> UTF-8 TOML converter
```

Only `chipgenie-cli` knows about `nusb`/OS details. A WebUSB build can depend on
`chipgenie-core` and implement `UsbTransport` with WebUSB transfer promises;
protocol framing, TOML database logic, matching, and rendering stay unchanged.
The embedded/static TOML database is also easy to ship or fetch on the web.

See `SPEC.md` for the original clean-room behaviour specification and
`../RE/VENDOR_PROBES.md` for reverse-engineering notes on the vendor protocols.
