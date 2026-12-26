#![forbid(unsafe_code)]
//! Vendor family identification and probe selection.
//!
//! ChipGenius selects a vendor-specific SCSI probe based on the controller
//! vendor/model associated with the USB VID/PID (and its own tables). We do the
//! same from the TOML database row, with an explicit CLI override for testing.

use std::fmt;

/// Controller/USB-bridge vendor families known to ChipGenius.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VendorFamily {
    /// Alcor Micro (AU698x / SC908x).
    Alcor,
    /// Phison (PS2251 and relatives).
    Phison,
    /// Chipsbank (CBM209x/219x).
    Chipsbank,
    /// Silicon Motion (SM325x/326x/328x).
    Smi,
    /// ITE/IT (UT167 / IT1167, UT311, CR311, ...).
    Ite,
    /// Innostor (IS902/IS903/IS916/IS917).
    Innostor,
    /// Skymedi (SK62xx).
    Skymedi,
    /// Solid State System / Toshiba controllers (SSS667x / TC58NC...).
    Sss,
    /// Micov / Maxio (MW8209, MXT6208, HUC...).
    Micov,
    /// SiliconGo / Yeestor.
    SiliconGo,
    /// iCreate.
    ICreate,
    /// FirstChip.
    FirstChip,
    /// IS918 / Innostor-derived controller family.
    Is918,
    /// HY6919 family.
    Hy6919,
    /// Unknown or not yet covered by a vendor-specific probe.
    Unknown,
}

impl VendorFamily {
    /// Stable lowercase identifier used in JSON and CLI options.
    pub fn id(self) -> &'static str {
        match self {
            VendorFamily::Alcor => "alcor",
            VendorFamily::Phison => "phison",
            VendorFamily::Chipsbank => "chipsbank",
            VendorFamily::Smi => "smi",
            VendorFamily::Ite => "ite",
            VendorFamily::Innostor => "innostor",
            VendorFamily::Skymedi => "skymedi",
            VendorFamily::Sss => "sss",
            VendorFamily::Micov => "micov",
            VendorFamily::SiliconGo => "silicon-go",
            VendorFamily::ICreate => "icreate",
            VendorFamily::FirstChip => "firstchip",
            VendorFamily::Is918 => "is918",
            VendorFamily::Hy6919 => "hy6919",
            VendorFamily::Unknown => "unknown",
        }
    }

    /// Controller vendor label shown in the reference report.
    pub fn controller_vendor(self) -> &'static str {
        match self {
            VendorFamily::Alcor => "Alcor Micro",
            VendorFamily::Phison => "Phison",
            VendorFamily::Chipsbank => "Chipsbank",
            VendorFamily::Smi => "SMI",
            VendorFamily::Ite => "ITE",
            VendorFamily::Innostor => "Innostor",
            VendorFamily::Skymedi => "Skymedi",
            VendorFamily::Sss => "SSS",
            VendorFamily::Micov => "Micov",
            VendorFamily::SiliconGo => "SiliconGo",
            VendorFamily::ICreate => "iCreate",
            VendorFamily::FirstChip => "FirstChip",
            VendorFamily::Is918 => "Innostor",
            VendorFamily::Hy6919 => "HY6919",
            VendorFamily::Unknown => "Unknown",
        }
    }

    /// ChipGenius-style "Tools on web" URL for the vendor, if known.
    pub fn tools_url(self) -> Option<&'static str> {
        match self {
            VendorFamily::Alcor => Some("http://dl.mydigit.net/special/up/alcor.html"),
            VendorFamily::Phison => Some("http://dl.mydigit.net/special/up/phison.html"),
            VendorFamily::Chipsbank => Some("http://dl.mydigit.net/special/up/chipsbank.html"),
            VendorFamily::Smi => Some("http://dl.mydigit.net/special/up/smi.html"),
            VendorFamily::Ite => Some("http://dl.mydigit.net/special/up/ite.html"),
            VendorFamily::Innostor => Some("http://dl.mydigit.net/special/up/innostor.html"),
            VendorFamily::Skymedi => Some("http://dl.mydigit.net/special/up/skymedi.html"),
            VendorFamily::Sss => Some("http://dl.mydigit.net/special/up/sss.html"),
            VendorFamily::Micov => Some("http://dl.mydigit.net/special/up/micov.html"),
            VendorFamily::SiliconGo => Some("http://dl.mydigit.net/search/?type=all&q=SiliconGo"),
            VendorFamily::ICreate => Some("http://dl.mydigit.net/search/?type=all&q=iCreate"),
            VendorFamily::FirstChip => Some("http://dl.mydigit.net/search/?type=all&q=FirstChip"),
            VendorFamily::Is918 | VendorFamily::Hy6919 | VendorFamily::Unknown => None,
        }
    }

    /// Parse a vendor id accepted by `--probe-vendor`.
    pub fn from_id(text: &str) -> Option<Self> {
        let normalized: String = text
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect();
        match normalized.as_str() {
            "alcor" | "alcormicro" => Some(VendorFamily::Alcor),
            "phison" => Some(VendorFamily::Phison),
            "chipsbank" | "cbm" => Some(VendorFamily::Chipsbank),
            "smi" | "siliconmotion" => Some(VendorFamily::Smi),
            "ite" | "itetech" | "it" => Some(VendorFamily::Ite),
            "innostor" => Some(VendorFamily::Innostor),
            "skymedi" => Some(VendorFamily::Skymedi),
            "sss" | "solidstatessystem" => Some(VendorFamily::Sss),
            "micov" | "maxio" => Some(VendorFamily::Micov),
            "silicongo" | "yeestor" => Some(VendorFamily::SiliconGo),
            "icreate" => Some(VendorFamily::ICreate),
            "firstchip" => Some(VendorFamily::FirstChip),
            "is918" => Some(VendorFamily::Is918),
            "hy6919" => Some(VendorFamily::Hy6919),
            "none" | "off" | "unknown" => Some(VendorFamily::Unknown),
            _ => None,
        }
    }

    /// Infer a vendor family from database `chip_vendor` / `chip_model` text.
    pub fn detect_from_database(chip_vendor: &str, chip_model: &str) -> Self {
        let haystack = format!("{} {}", chip_vendor, chip_model).to_lowercase();
        let has = |needle: &str| haystack.contains(needle);
        if has("alcor") || has("安国") {
            VendorFamily::Alcor
        } else if has("phison") || has("群联") {
            VendorFamily::Phison
        } else if has("chipsbank") || has("芯邦") || has("cbm") || has("cbm20") {
            VendorFamily::Chipsbank
        } else if has("silicon motion") || has("siliconmotion") || has("smi") || has("慧荣") {
            VendorFamily::Smi
        } else if has("innostor") || has("银灿") {
            VendorFamily::Innostor
        } else if has("skymedi") || has("擎泰") {
            VendorFamily::Skymedi
        } else if has("sss") || has("solid state system") || has("鑫创") {
            VendorFamily::Sss
        } else if has("ite") || has("联阳") || has("ut167") || has("it1167") {
            VendorFamily::Ite
        } else if has("micov") || has("迈科微") || has("maxio") {
            VendorFamily::Micov
        } else if has("silicongo") || has("silicon go") || has("yeestor") || has("硅格") {
            VendorFamily::SiliconGo
        } else if has("icreate") {
            VendorFamily::ICreate
        } else if has("firstchip") || has("first chip") || has("firstchip") || has("一芯") {
            VendorFamily::FirstChip
        } else if has("is918") {
            VendorFamily::Is918
        } else if has("hy6919") {
            VendorFamily::Hy6919
        } else {
            VendorFamily::Unknown
        }
    }
}

impl fmt::Display for VendorFamily {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

/// Result of a vendor-specific probe, normalized across manufacturers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VendorProbeResult {
    /// Detected vendor family.
    pub family: VendorFamily,
    /// Controller vendor label (e.g. `Phison`, `Alcor Micro`).
    pub controller_vendor: String,
    /// Controller part/model without suffix.
    pub controller_part: Option<String>,
    /// Fully formatted controller part display string.
    pub controller_part_number: Option<String>,
    /// Optional chip code (hex string, without `0x`).
    pub chip_code: Option<String>,
    /// Optional firmware revision string.
    pub firmware: Option<String>,
    /// Valid flash IDs (4 or 6 bytes each), in controller-reported order.
    pub flash_ids: Vec<Vec<u8>>,
    /// Number of valid chip-enable/flash slots reported by the controller.
    pub ce_count: u32,
    /// Channel multiplier factor (1 = single, 2 = dual).
    pub channel_factor: u32,
}
