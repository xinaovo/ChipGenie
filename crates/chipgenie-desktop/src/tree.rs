#![forbid(unsafe_code)]
//! USB topology tree builder for the desktop left pane.

use std::collections::BTreeMap;

use chipgenie_nusb::{is_hub, is_mass_storage};
use chipgenie_ui::UsbTreeNode;
use nusb::DeviceInfo;

/// Lightweight, platform-independent snapshot of a USB device used to construct
/// the desktop tree view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeDevice {
    pub id: String,
    pub bus: String,
    pub address: u8,
    pub port_chain: Vec<u8>,
    pub vendor_id: u16,
    pub product_id: u16,
    pub product: Option<String>,
    pub manufacturer: Option<String>,
    pub is_hub: bool,
    pub is_mass_storage: bool,
}

impl TreeDevice {
    pub fn from_device_info(info: &DeviceInfo) -> Self {
        let bus = info.bus_id().to_string();
        let address = info.device_address();
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        let port_chain = info.port_chain().to_vec();
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        let port_chain = Vec::new();

        Self {
            id: device_node_id(&bus, address),
            bus,
            address,
            port_chain,
            vendor_id: info.vendor_id(),
            product_id: info.product_id(),
            product: info.product_string().map(str::to_string),
            manufacturer: info.manufacturer_string().map(str::to_string),
            is_hub: is_hub(info),
            is_mass_storage: is_mass_storage(info),
        }
    }

    pub fn display_label(&self) -> String {
        let name = self
            .product
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| self.manufacturer.as_deref().filter(|s| !s.trim().is_empty()));
        let prefix = match self.port_chain.last() {
            Some(port) => format!("P{port}: "),
            None => String::new(),
        };
        match name {
            Some(name) => format!(
                "{prefix}{:04X}:{:04X} {}",
                self.vendor_id,
                self.product_id,
                name.trim()
            ),
            None if self.is_hub => {
                format!("{prefix}{:04X}:{:04X} USB Hub", self.vendor_id, self.product_id)
            }
            None => format!("{prefix}{:04X}:{:04X}", self.vendor_id, self.product_id),
        }
    }
}

/// Stable identifier linking a UI tree row back to a `(bus, address)` pair.
pub fn device_node_id(bus: &str, address: u8) -> String {
    format!("{bus}:{address}")
}

/// Build an indented list of [`UsbTreeNode`] rows grouped by bus and ordered by
/// `port_chain` hierarchy.
pub fn build_usb_tree(devices: &[TreeDevice], lang: chipgenie_ui::Language) -> Vec<UsbTreeNode> {
    let mut by_bus: BTreeMap<String, Vec<&TreeDevice>> = BTreeMap::new();
    for dev in devices {
        by_bus.entry(dev.bus.clone()).or_default().push(dev);
    }

    let mut bus_keys: Vec<String> = by_bus.keys().cloned().collect();
    bus_keys.sort_by(|a, b| match (a.parse::<u32>(), b.parse::<u32>()) {
        (Ok(an), Ok(bn)) => an.cmp(&bn),
        _ => a.cmp(b),
    });

    let mut nodes = Vec::new();
    for bus in bus_keys {
        let mut bus_devices = by_bus.remove(&bus).unwrap_or_default();
        bus_devices.sort_by(|a, b| {
            a.port_chain
                .cmp(&b.port_chain)
                .then_with(|| a.address.cmp(&b.address))
        });

        nodes.push(UsbTreeNode {
            id: format!("bus:{bus}"),
            depth: 0,
            label: lang.bus_label(&bus),
            selectable: false,
            is_mass_storage: false,
        });

        for dev in bus_devices {
            let depth = if dev.port_chain.is_empty() {
                1
            } else {
                dev.port_chain.len()
            };
            nodes.push(UsbTreeNode {
                id: dev.id.clone(),
                depth,
                label: dev.display_label(),
                selectable: true,
                is_mass_storage: dev.is_mass_storage,
            });
        }
    }

    nodes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(
        bus: &str,
        addr: u8,
        chain: &[u8],
        vid_pid: (u16, u16),
        product: Option<&str>,
        is_hub: bool,
        is_msc: bool,
    ) -> TreeDevice {
        TreeDevice {
            id: device_node_id(bus, addr),
            bus: bus.to_string(),
            address: addr,
            port_chain: chain.to_vec(),
            vendor_id: vid_pid.0,
            product_id: vid_pid.1,
            product: product.map(str::to_string),
            manufacturer: None,
            is_hub,
            is_mass_storage: is_msc,
        }
    }

    #[test]
    fn groups_by_bus_and_indents_by_port_chain() {
        let devices = vec![
            dev("2", 1, &[], (0x1d6b, 0x0003), Some("Root Hub 3.0"), true, false),
            dev("1", 7, &[1, 2], (0x058f, 0x6387), Some("Flash Disk"), false, true),
            dev("1", 5, &[1], (0x1a86, 0x8091), Some("USB HUB"), true, false),
            dev("1", 6, &[1, 1], (0x1e3d, 0x2093), None, false, true),
        ];

        let tree = build_usb_tree(&devices, chipgenie_ui::Language::En);
        assert_eq!(tree.len(), 6);
        assert_eq!(tree[0].label, "Bus 1");
        assert!(!tree[0].selectable);
        assert_eq!(tree[1].id, "1:5");
        assert_eq!(tree[1].depth, 1);
        assert_eq!(tree[1].label, "P1: 1A86:8091 USB HUB");
        assert_eq!(tree[2].id, "1:6");
        assert_eq!(tree[2].depth, 2);
        assert!(tree[2].is_mass_storage);
        assert_eq!(tree[3].id, "1:7");
        assert_eq!(tree[3].depth, 2);
        assert_eq!(tree[4].label, "Bus 2");
        assert_eq!(tree[5].id, "2:1");
        assert_eq!(tree[5].depth, 1);
    }
}
