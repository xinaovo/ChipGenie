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
    /// IS918 / IS919 controller family (Innostor / ASolid; legacy internal tag `BW`/`BWSE`).
    Is918,
    /// Netac (`F5` vendor probe).
    Netac,
    /// ASolid (`CA`/`AS` vendor probe).
    Asolid,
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
            VendorFamily::Netac => "netac",
            VendorFamily::Asolid => "asolid",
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
            VendorFamily::Netac => "Netac",
            VendorFamily::Asolid => "ASolid",
            VendorFamily::Hy6919 => "HY6919",
            VendorFamily::Unknown => "Unknown",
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
            "is918" | "is918bw" | "is918mga" | "bw" => Some(VendorFamily::Is918),
            "netac" => Some(VendorFamily::Netac),
            "asolid" => Some(VendorFamily::Asolid),
            "hy6919" => Some(VendorFamily::Hy6919),
            "none" | "off" | "unknown" => Some(VendorFamily::Unknown),
            _ => None,
        }
    }

    /// Specific IS918/IS919 sub-probe selected from extended INQUIRY.
    pub fn extended_inquiry_is918_variant(response: &[u8]) -> Option<Is918Variant> {
        if response.get(0x28..0x2e) == Some(b"ASolid") {
            let is_is919 = response.get(0x2e) == Some(&0x02)
                || (response.get(0x26) == Some(&0x23) && response.get(0x27) == Some(&0x01));
            return Some(if is_is919 {
                Is918Variant::Is919
            } else {
                Is918Variant::Asolid
            });
        }
        match response.get(0x28..0x2d) {
            Some(b"BWSE2") => Some(Is918Variant::Ga),
            Some(b"BWSE1") | Some(b"SPECF") => Some(Is918Variant::Bw),
            _ => None,
        }
    }

    /// Returns true when the extended INQUIRY specifically selects ChipGenius's
    /// `IS918M_GA` (`0x4c7601`, code `0x14`) sub-probe (`BWSE2` at `0x28..0x2d`).
    pub fn extended_inquiry_is_is918m_ga(response: &[u8]) -> bool {
        response.get(0x28..0x2d) == Some(b"BWSE2")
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

        // Innostor/ASolid IS918/IS919 signatures at offset 0x28.
        if Self::extended_inquiry_is918_variant(response).is_some() {
            return VendorFamily::Is918;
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
        let has_word = |needle: &str| {
            let mut start = 0;
            while let Some(rel) = haystack[start..].find(needle) {
                let pos = start + rel;
                let end = pos + needle.len();
                let before_ok = haystack[..pos]
                    .chars()
                    .next_back()
                    .map(|c| !c.is_ascii_alphabetic())
                    .unwrap_or(true);
                let after_ok = haystack[end..]
                    .chars()
                    .next()
                    .map(|c| !c.is_ascii_alphabetic())
                    .unwrap_or(true);
                if before_ok && after_ok {
                    return true;
                }
                start = end;
            }
            false
        };
        if has("alcor") || has("安国") {
            VendorFamily::Alcor
        } else if has("phison") || has("群联") {
            VendorFamily::Phison
        } else if has("chipsbank") || has("芯邦") || has("cbm") {
            VendorFamily::Chipsbank
        } else if has("silicon motion") || has("siliconmotion") || has_word("smi") || has("慧荣") {
            VendorFamily::Smi
        } else if has("innostor") || has("银灿") {
            VendorFamily::Innostor
        } else if has("skymedi") || has("擎泰") {
            VendorFamily::Skymedi
        } else if has_word("sss") || has("solid state system") || has("鑫创") {
            VendorFamily::Sss
        } else if has_word("ite") || has("itetech") || has("联阳") || has("ut167") || has("it1167") {
            VendorFamily::Ite
        } else if has("micov") || has("迈科微") || has("maxio") {
            VendorFamily::Micov
        } else if has("silicongo") || has("silicon go") || has("yeestor") || has("硅格") {
            VendorFamily::SiliconGo
        } else if has("icreate") {
            VendorFamily::ICreate
        } else if has("firstchip") || has("first chip") || has("一芯") {
            VendorFamily::FirstChip
        } else if has("is918")
            || has("is919")
            || has("is818")
            || has_word("bw")
            || has("建荣")
            || has("建榮")
            || has("buildwin")
        {
            VendorFamily::Is918
        } else if has("netac") || has("朗科") {
            VendorFamily::Netac
        } else if has("asolid") {
            VendorFamily::Asolid
        } else if has("hy6919") {
            VendorFamily::Hy6919
        } else {
            VendorFamily::Unknown
        }
    }
}

/// Sub-probe hint for `VendorFamily::Is918`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Is918Variant {
    /// Legacy Innostor `SPECF` / `BWSE1` signature.
    Bw,
    /// Innostor `BWSE2` (`IS918M_GA` / `IS918-GA`) signature.
    Ga,
    /// ASolid `ASolid` signature (`IS918-EN` / `IS918-ENX` / `IS818-EN`).
    Asolid,
    /// ASolid `ASolid` signature with `IS919` marker bytes.
    Is919,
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

        let mut bwse2 = extended_response();
        bwse2[0x28..0x2d].copy_from_slice(b"BWSE2");
        assert!(VendorFamily::extended_inquiry_is_is918m_ga(&bwse2));
        let mut bwse1 = extended_response();
        bwse1[0x28..0x2d].copy_from_slice(b"BWSE1");
        assert!(!VendorFamily::extended_inquiry_is_is918m_ga(&bwse1));
        assert_eq!(
            VendorFamily::extended_inquiry_is918_variant(&bwse1),
            Some(Is918Variant::Bw)
        );
        assert_eq!(
            VendorFamily::extended_inquiry_is918_variant(&bwse2),
            Some(Is918Variant::Ga)
        );

        let mut asolid = extended_response();
        asolid[0x28..0x2e].copy_from_slice(b"ASolid");
        assert_eq!(
            VendorFamily::detect_from_extended_inquiry(&asolid),
            VendorFamily::Is918
        );
        assert_eq!(
            VendorFamily::extended_inquiry_is918_variant(&asolid),
            Some(Is918Variant::Asolid)
        );

        asolid[0x2e] = 0x02;
        assert_eq!(
            VendorFamily::extended_inquiry_is918_variant(&asolid),
            Some(Is918Variant::Is919)
        );
    }

    #[test]
    fn database_vendor_detection_avoids_substring_false_positives() {
        assert_eq!(
            VendorFamily::detect_from_database("Logitech(罗技)", "A2051/CP5928AM"),
            VendorFamily::Unknown
        );
        assert_eq!(
            VendorFamily::detect_from_database("ITE(联阳)", "IT8907E"),
            VendorFamily::Ite
        );
        assert_eq!(
            VendorFamily::detect_from_database("iTE(联阳)", "test"),
            VendorFamily::Ite
        );
        assert_eq!(
            VendorFamily::detect_from_database("BW(建榮)", ""),
            VendorFamily::Is918
        );
        assert_eq!(
            VendorFamily::detect_from_database("Netac(朗科)", ""),
            VendorFamily::Netac
        );
        assert_eq!(
            VendorFamily::detect_from_database("ASolid", "AS3257ENLT"),
            VendorFamily::Asolid
        );
        assert_eq!(
            VendorFamily::detect_from_database("ASolid", "IS918-EN"),
            VendorFamily::Is918
        );
        assert_eq!(
            VendorFamily::detect_from_database("ASolid", "IS919"),
            VendorFamily::Is918
        );
        assert_eq!(
            VendorFamily::detect_from_database("FirstChip(一芯)", "FC1179"),
            VendorFamily::FirstChip
        );
    }
}
