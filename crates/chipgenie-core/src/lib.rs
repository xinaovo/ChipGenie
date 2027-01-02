#![forbid(unsafe_code)]
//! Transport-agnostic core for ChipGenie.
//!
//! All protocol framing, UTF-8 TOML database parsing, `Chips.wdb` conversion,
//! PyMeta compile-time embedding of `data/chipgenie.toml`, device probing,
//! result types, and human/JSON rendering live here.

pub mod alcor;
pub mod bot;
pub mod chipsbank;
pub mod database;
pub mod firstchip;
pub mod icreate;
pub mod innostor;
pub mod is918;
pub mod ite;
pub mod micov;
pub mod netac;
pub mod phison;
pub mod probe;
pub mod report;
pub mod silicongo;
pub mod skymedi;
pub mod smi;
pub mod sss;
pub mod transport;
pub mod vendor;
pub mod wdb;

pub use alcor::{
    alcor_chip_part, alcor_flash_vendor, flash_id_hex, parse_alcor_firmware_response,
    parse_alcor_flash_response, parse_alcor_id_response, probe_alcor, AlcorError, AlcorId,
    AlcorProbe,
};
pub use bot::{
    build_cbw, extended_inquiry_cdb, inquiry_cdb, parse_capacity, parse_csw, parse_inquiry,
    read_capacity_10_cdb, scsi_extended_inquiry, scsi_inquiry, scsi_read_capacity,
    scsi_test_unit_ready, test_unit_ready_cdb, Bot, BotError, CapacityInfo, Csw, InquiryInfo,
    EXTENDED_INQUIRY_ALLOCATION, EXTENDED_INQUIRY_LEN,
};
pub use chipsbank::{
    parse_chipsbank_flag68_flash, parse_chipsbank_flag74_flash, parse_chipsbank_old_flash,
    parse_chipsbank_stage1, probe_chipsbank, ChipsbankError, ChipsbankInfo, ChipsbankProbe,
};
pub use database::{parse_toml_database, Database, DbError, FlashEntry, FlashPart, UsbEntry};
pub use firstchip::{
    needs_subversion_query, parse_firstchip_flash_response, parse_firstchip_info_response,
    parse_firstchip_u3_info_response, probe_firstchip, refine_firstchip_model, FirstChipError,
    FirstChipInfo, FirstChipProbe, FIRSTCHIP_CMD_FLASH, FIRSTCHIP_CMD_INFO,
    FIRSTCHIP_CMD_SUBVERSION, FIRSTCHIP_CMD_U3_INFO,
};
pub use icreate::{
    parse_icreate_flash, parse_icreate_inquiry, probe_icreate, ICreateError, ICreateProbe,
    ICREATE_CMD_FLASH,
};
pub use innostor::{
    format_innostor_firmware, innostor_cmd_firmware, innostor_cmd_nand,
    parse_innostor_inqu_response, parse_innostor_nand_response, probe_innostor, InnostorError,
    InnostorInfo, InnostorModel, InnostorProbe,
};
pub use is918::{
    is918_info_page_cdb, is_is919_extended_inquiry, parse_is918_asolid_page0,
    parse_is918_bw_response, parse_is918m_ga_flash, parse_is918m_ga_info, probe_is918_asolid,
    probe_is918_bw, probe_is918m_ga, Is918Error, Is918Probe, IS918M_GA_CMD_FLASH,
    IS918M_GA_CMD_INFO, IS918_BW_CMD,
};
pub use ite::{
    parse_ite_inquiry_response, parse_ite_it_flash_response, parse_ite_ut_flash_response,
    probe_ite, IteError, IteInfo, IteProbe,
};
pub use micov::{parse_micov_info_response, probe_micov, MicovError, MicovInfo, MicovProbe};
pub use netac::{
    parse_netac_flash_response, parse_netac_info_response, parse_netac_version_response,
    probe_netac, NetacError, NetacProbe, NETAC_CMD_FLASH, NETAC_CMD_INFO, NETAC_CMD_VERSION,
};
pub use phison::{
    parse_phison_flash_response, parse_phison_info_response, probe_phison, PhisonError, PhisonInfo,
    PhisonProbe, PHISON_CMD_FLASH, PHISON_CMD_INFO, PHISON_CMD_INIT, PHISON_FLASH_LEN,
    PHISON_INFO_LEN,
};
pub use probe::{
    format_gib, nand_capacity_mb, probe_device, probe_device_with_options, DeviceDetails, UsbSpeed,
    VendorProbeSelection,
};
pub use report::{
    decode_db_report, decode_db_to_json, list_to_json, needs_firstchip_u3_replug_note,
    render_decode_db_text, render_list_text, render_report_text, report_to_json, DecodeDbReport,
    DeviceReport, FlashInfo, FlashMatchReport, FlashPartReport, InterfaceSummary, UsbDeviceSummary,
};
pub use silicongo::{
    parse_silicongo_flash_response, parse_silicongo_info_response, probe_silicongo, SiliconGoError,
    SiliconGoProbe, SILICONGO_CMD_FLASH_PREFIX, SILICONGO_CMD_ID,
};
pub use skymedi::{
    parse_skymedi_flash_response, parse_skymedi_inquiry_response, probe_skymedi, SkymediError,
    SkymediInfo, SkymediProbe,
};
pub use smi::{parse_smi_model_fields, probe_smi, SmiError, SmiInfo, SmiProbe};
pub use sss::{
    parse_sss_flash_response, parse_sss_inquiry_response, probe_sss, SssError, SssInfo, SssProbe,
};
pub use transport::{ControlInRequest, ControlType, Recipient, TransportError, UsbTransport};
pub use vendor::{VendorFamily, VendorProbeResult};
pub use wdb::{
    convert_wdb_bytes, convert_wdb_to_database, convert_wdb_to_toml, WdbConversion,
    WdbConversionStats, WdbError,
};
