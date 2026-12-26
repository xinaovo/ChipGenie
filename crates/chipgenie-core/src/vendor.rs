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

    /// Detect a vendor family from ChipGenius's extended SCSI INQUIRY response.
    ///
    /// This mirrors the original hint detector at VA `0x4b74cb`: the probe
    /// requests a 0x4f-byte INQUIRY and checks controller signature bytes at
    /// fixed offsets instead of relying on VID/PID, controller models, or
    /// product strings.
    pub fn detect_from_extended_inquiry(response: &[u8]) -> Self {
        let bytes = |offset: usize, len: usize| response.get(offset..offset + len);

        // SMI places "smi" at bytes 5..8 and/or 0x35..0x38.
        if bytes(5, 3) == Some(b"smi") || bytes(0x35, 3) == Some(b"smi") {
            return VendorFamily::Smi;
        }

        // BW/IS918-style 5-byte device signatures at 0x28..0x2d.
        if let Some(code5) = bytes(0x28, 5) {
            if code5 == b"SPECF" || code5 == b"BWSE1" || code5 == b"BWSE2" {
                return VendorFamily::Is918;
            }
        }

        if let Some(code8) = bytes(0x24, 8) {
            if code8 == b"APPOTECH" {
                return VendorFamily::SiliconGo;
            }
            if code8 == b"PMAP1234" || code8 == b"FFAP1234" || code8 == b"SMHD4321" {
                return VendorFamily::Phison;
            }
            if code8 == b"iCreate " {
                return VendorFamily::ICreate;
            }
            for prefix in [
                b"3SDSK".as_slice(),
                b"HAGA",
                b"5SDSK",
                b"6SDS",
                b"FSDSK",
                b"TREKDSK",
                b"TESTK",
                b"HSDSK",
                b"HAGIWARA",
                b"disk2go",
            ] {
                if code8.starts_with(prefix) {
                    return VendorFamily::Sss;
                }
            }
            for prefix in [b"UTFF".as_slice(), b"Utff", b"ITEu"] {
                if code8.starts_with(prefix) {
                    return VendorFamily::Ite;
                }
            }
        }

        VendorFamily::Unknown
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

#[cfg(test)]
mod tests {
    use super::*;

    fn extended_response() -> Vec<u8> {
        vec![0u8; 0x40]
    }

    #[test]
    fn detects_smi_extended_inquiry_signatures() {
        let mut response = extended_response();
        response[5..8].copy_from_slice(b"smi");
        assert_eq!(
            VendorFamily::detect_from_extended_inquiry(&response),
            VendorFamily::Smi
        );

        let mut response = extended_response();
        response[0x35..0x38].copy_from_slice(b"smi");
        assert_eq!(
            VendorFamily::detect_from_extended_inquiry(&response),
            VendorFamily::Smi
        );
    }

    #[test]
    fn detects_other_chipgenius_extended_inquiry_signatures() {
        let cases: [(&[usize], &[u8], VendorFamily); 14] = [
            (&[0x28, 0x2d], b"SPECF", VendorFamily::Is918),
            (&[0x28, 0x2d], b"BWSE1", VendorFamily::Is918),
            (&[0x28, 0x2d], b"BWSE2", VendorFamily::Is918),
            (&[0x24, 0x2c], b"APPOTECH", VendorFamily::SiliconGo),
            (&[0x24, 0x2c], b"PMAP1234", VendorFamily::Phison),
            (&[0x24, 0x2c], b"FFAP1234", VendorFamily::Phison),
            (&[0x24, 0x2c], b"SMHD4321", VendorFamily::Phison),
            (&[0x24, 0x2c], b"iCreate ", VendorFamily::ICreate),
            (&[0x24, 0x2c], b"3SDSK001", VendorFamily::Sss),
            (&[0x24, 0x2c], b"HAGIWARA", VendorFamily::Sss),
            (&[0x24, 0x2c], b"disk2go!", VendorFamily::Sss),
            (&[0x24, 0x2c], b"UTFF1234", VendorFamily::Ite),
            (&[0x24, 0x2c], b"Utff 167", VendorFamily::Ite),
            (&[0x24, 0x2c], b"ITEu0000", VendorFamily::Ite),
        ];
        for (range, value, expected) in cases {
            let mut response = extended_response();
            response[range[0]..range[1]].copy_from_slice(value);
            assert_eq!(
                VendorFamily::detect_from_extended_inquiry(&response),
                expected,
                "signature {:?}",
                String::from_utf8_lossy(value)
            );
        }
        assert_eq!(
            VendorFamily::detect_from_extended_inquiry(&extended_response()),
            VendorFamily::Unknown
        );
        assert_eq!(
            VendorFamily::detect_from_extended_inquiry(&[0u8; 8]),
            VendorFamily::Unknown
        );
    }
}
