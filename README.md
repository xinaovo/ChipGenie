# ChipGenie

Clean-room Rust replacement for ChipGenius (CLI and GPUI desktop GUI).

- Pure safe Rust (`#![forbid(unsafe_code)]` in every crate/module root)
- USB access through `nusb` (`=0.2.1`) in `chipgenie-nusb` (shared by CLI and desktop)
- Transport-agnostic `chipgenie-core` library with built-in `Chips.wdb` -> UTF-8
  TOML converter (`wdb.rs`, using `encoding_rs::GBK`)
- High-contrast dark GPUI interface (`chipgenie-ui`): left USB device tree and
  right categorized device info pane, localized at compile time with `rust-i18n`
  TOML files (`crates/chipgenie-ui/locales/`: `en`, `zh-CN`, `zh-TW`, `ru`,
  `es`, `ja`, `ko`)
- Licensed under **GNU GPL v2 (`GPL-2.0-only`)** (see [LICENSE](LICENSE));
  first launch presents a License & Risk Notice modal and records
  `"EULA": "accepted"` (default `"not-accepted"`) in `preferences.json`
- ChipGenie does **not** distribute or embed ChipGenius's `Chips.wdb` or any
  database derived from it (`chips.toml`). Only ChipGenie's own
  `data/chipgenie.toml` is embedded at compile time via
  [PyMeta](https://github.com/shBLOCK/pymeta) (CPython >= 3.12 required when
  building with default features)
- On startup, ChipGenie checks both for a valid converted `chips.toml` (if
  missing or invalid, the desktop app prompts the user to drag and drop or
  select `Chips.wdb` and converts it locally) and for ChipGenie's own
  `chipgenie.toml`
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
  - FirstChip (`F1 01 ... A0`, `F1 00 ... 40 ... A0`, `F1 00 ... B2`,
    `F1 00 ... A1`) — FC1178/FC1179/FC2199/FC2279/FC3379/ZC3270/ZC3271/ZC3281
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

Binary: `ChipGenie/target/debug/chipgenie` (CLI) and
`ChipGenie/target/debug/chipgenie-desktop` (GPUI desktop GUI).

## Desktop GUI & packaging

```bash
cd ChipGenie
cargo run -p chipgenie-desktop
cargo run -p chipgenie-desktop --no-default-features -- --db data/chips.toml
```

Packaging scripts under `packaging/`:

- **Linux (AppImage):** `./packaging/linux/build_appimage.sh` (prepares
  `dist/ChipGenie.AppDir` and builds `dist/ChipGenie-*.AppImage` when
  `appimagetool` is installed). On launch as a non-root user, `AppRun` and
  `chipgenie-desktop` authenticate once via `pkexec` and run as root (with
  display/session environment variables preserved and `APPIMAGE_EXTRACT_AND_RUN=1`
  for AppImages) so all USB devices are accessible without udev rules or
  `setfacl`. Pass `--no-elevate` (or `CHIPGENIE_NO_ELEVATE=1`) to skip
  elevation. The CLI never invokes `pkexec`.
- **macOS (`.app`):** `./packaging/macos/build_app.sh` (builds
  `dist/ChipGenie.app`).
- **Windows (`.exe`):** `./packaging/windows/build_windows.ps1` (pass
  `-NoEmbeddedDb` to build without the embedded database).

## Database

ChipGenie does **not** ship `Chips.wdb` or `chips.toml`. On startup it checks:

1. whether a valid converted ChipGenius database (`chips.toml`) exists next to
   the executable (or `.AppImage` file on Linux). If none is found,
   `chipgenie-desktop` prompts the user in a blocking modal to drag and drop or
   select `Chips.wdb` and converts it locally into UTF-8 TOML saved next to
   the executable (or `.AppImage`);
2. whether ChipGenie's own database (`chipgenie.toml`) exists and is valid
   (next to the executable / `.AppImage`, inside `ChipGenie.app/Contents/MacOS/`
   on macOS, or embedded when built with `embedded-db`). If it is invalid on
   disk—or missing in a build without `embedded-db`—`chipgenie-desktop` shows a
   blocking prompt asking the user to reinstall ChipGenie or extract
   `chipgenie.toml` from the distribution archive into the application
   directory (with `Retry` and `Quit` actions).

When both are present, `chipgenie.toml` overlays `chips.toml` (taking
precedence on matching USB VID/PID and flash ID prefixes). Pass `--db <path>`
multiple times on the CLI/desktop to load and merge explicit TOML files.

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

The original `Chips.wdb` and any database derived from it are not distributed
with ChipGenie. Supply your own copy using either:

- **Desktop GUI:** drag and drop `Chips.wdb` onto the window or click
  `Select Chips.wdb...` when prompted on startup.
- **CLI:**
  ```bash
  # Save to chips.toml next to the chipgenie executable
  chipgenie convert-wdb /path/to/Chips.wdb

  # Or write to a specific path (or "-" for stdout)
  chipgenie convert-wdb /path/to/Chips.wdb -o /path/to/chips.toml
  ```
- **Optional Python helper:**
  ```bash
  python3 scripts/convert_wdb_to_toml.py /path/to/Chips.wdb -o /path/to/chips.toml
  ```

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

## Architecture

```
crates/chipgenie-core/
  build.rs       # tracks data/chipgenie.toml so PyMeta re-expands on changes
  transport.rs   # UsbTransport async trait (control_in / bulk_out / bulk_in / clear_halt)
  database.rs    # UTF-8 TOML parser, PyMeta embedding of data/chipgenie.toml, lookups
  wdb.rs         # built-in Chips.wdb -> UTF-8 TOML converter (encoding_rs::GBK)
  bot.rs         # CBW/CSW framing, stall recovery, SCSI commands
  alcor.rs       # Alcor response parsing, chip-code map, vendor probe
  phison.rs      # Phison PS2251 probe/response parsing
  chipsbank.rs   # Chipsbank CBM probe
  smi.rs         # Silicon Motion probe
  ite.rs         # ITE/IT probe
  micov.rs       # Micov/Maxio probe
  innostor.rs    # Innostor probe (INQU/NFTL/NAND)
  sss.rs         # SSS/Toshiba probe
  skymedi.rs     # Skymedi common probe path
  firstchip.rs   # FirstChip FC1178/FC1179/ZC3270/FC3379/ZC3281 probe
  is918.rs       # IS918/IS919 family probes
  icreate.rs     # iCreate i5128/i5188 probe
  silicongo.rs   # SiliconGo / Yeestor probe
  netac.rs       # Netac F5 probe
  vendor.rs      # VendorFamily detection, DB-based probe selection, common result type
  probe.rs       # transport-agnostic probing + report assembly
  report.rs      # result structs, human and JSON rendering
crates/chipgenie-nusb/
  lib.rs         # shared nusb transport, enumeration, config inspection, driver guard
crates/chipgenie-cli/
  main.rs        # clap CLI frontend (list, info, decode-db, convert-wdb)
crates/chipgenie-ui/
  lib.rs         # high-contrast GPUI desktop view (tree, info, modals)
  i18n.rs        # rust-i18n TOML helpers and locale detection
  locales/       # compile-time TOML translations (en, zh-CN, zh-TW, ru, es, ja, ko)
crates/chipgenie-desktop/
  main.rs        # GPUI desktop app entrypoint
  prefs.rs       # saved UI preferences (in OS config dir)
  elevate.rs     # Linux launch-time pkexec elevation
  tree.rs        # USB bus/hub/port tree builder
packaging/
  linux/         # .desktop entry, icon, AppImage build script
  macos/         # Info.plist, .app bundle build script
  windows/       # Windows packaging script
data/
  chipgenie.toml # ChipGenie's own database overlay (embedded at build time)
scripts/
  convert_wdb_to_toml.py # optional offline Chips.wdb -> UTF-8 TOML converter
```

Only `chipgenie-nusb` (used by `chipgenie-cli` and `chipgenie-desktop`) knows
about `nusb`/OS USB details. Protocol framing, WDB conversion, TOML database
logic, matching, and rendering stay transport-agnostic inside `chipgenie-core`.

See `SPEC.md` for the original clean-room behaviour specification and
`../RE/VENDOR_PROBES.md` for reverse-engineering notes on the vendor protocols.
