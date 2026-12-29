#![forbid(unsafe_code)]
//! WebUSB implementation of `chipgenie_core::UsbTransport` using minimal
//! `wasm-bindgen` bindings.
//!
//! Avoiding `web_sys_unstable_apis` globally keeps `gpui_platform_web`
//! compatible with `web-sys`'s stable `OffscreenCanvasRenderingContext2d`
//! signatures while still providing full WebUSB access.

use chipgenie_core::{
    probe_device_with_options, ControlInRequest, ControlType, Database, DeviceDetails,
    DeviceReport, Recipient, TransportError, UsbTransport, VendorProbeSelection,
};
use js_sys::{Array, DataView, Object, Promise, Reflect, Uint8Array};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = USB)]
    type JsUsb;

    #[wasm_bindgen(method, js_name = requestDevice)]
    fn request_device(this: &JsUsb, options: &JsValue) -> Promise;

    #[wasm_bindgen(js_name = USBDevice)]
    #[derive(Clone)]
    pub type JsUsbDevice;

    #[wasm_bindgen(method, getter, js_name = vendorId)]
    fn vendor_id(this: &JsUsbDevice) -> u16;

    #[wasm_bindgen(method, getter, js_name = productId)]
    fn product_id(this: &JsUsbDevice) -> u16;

    #[wasm_bindgen(method, getter, js_name = usbVersionMajor)]
    fn usb_version_major(this: &JsUsbDevice) -> u8;

    #[wasm_bindgen(method, getter, js_name = usbVersionMinor)]
    fn usb_version_minor(this: &JsUsbDevice) -> u8;

    #[wasm_bindgen(method, getter, js_name = usbVersionSubminor)]
    fn usb_version_subminor(this: &JsUsbDevice) -> u8;

    #[wasm_bindgen(method, getter, js_name = deviceVersionMajor)]
    fn device_version_major(this: &JsUsbDevice) -> u8;

    #[wasm_bindgen(method, getter, js_name = deviceVersionMinor)]
    fn device_version_minor(this: &JsUsbDevice) -> u8;

    #[wasm_bindgen(method, getter, js_name = deviceVersionSubminor)]
    fn device_version_subminor(this: &JsUsbDevice) -> u8;

    #[wasm_bindgen(method, getter, js_name = deviceClass)]
    fn device_class(this: &JsUsbDevice) -> u8;

    #[wasm_bindgen(method, getter, js_name = deviceSubclass)]
    fn device_subclass(this: &JsUsbDevice) -> u8;

    #[wasm_bindgen(method, getter, js_name = deviceProtocol)]
    fn device_protocol(this: &JsUsbDevice) -> u8;

    #[wasm_bindgen(method, getter, js_name = manufacturerName)]
    fn manufacturer_name(this: &JsUsbDevice) -> Option<String>;

    #[wasm_bindgen(method, getter, js_name = productName)]
    fn product_name(this: &JsUsbDevice) -> Option<String>;

    #[wasm_bindgen(method, getter, js_name = serialNumber)]
    fn serial_number(this: &JsUsbDevice) -> Option<String>;

    #[wasm_bindgen(method, getter)]
    fn configuration(this: &JsUsbDevice) -> Option<JsValue>;

    #[wasm_bindgen(method)]
    fn open(this: &JsUsbDevice) -> Promise;

    #[wasm_bindgen(method)]
    fn close(this: &JsUsbDevice) -> Promise;

    #[wasm_bindgen(method, js_name = selectConfiguration)]
    fn select_configuration(this: &JsUsbDevice, configuration_value: u8) -> Promise;

    #[wasm_bindgen(method, js_name = claimInterface)]
    fn claim_interface(this: &JsUsbDevice, interface_number: u8) -> Promise;

    #[wasm_bindgen(method, js_name = releaseInterface)]
    fn release_interface(this: &JsUsbDevice, interface_number: u8) -> Promise;

    #[wasm_bindgen(method, js_name = controlTransferIn)]
    fn control_transfer_in(this: &JsUsbDevice, setup: &JsValue, length: u16) -> Promise;

    #[wasm_bindgen(method, js_name = transferOut)]
    fn transfer_out(this: &JsUsbDevice, endpoint_number: u8, data: &Uint8Array) -> Promise;

    #[wasm_bindgen(method, js_name = transferIn)]
    fn transfer_in(this: &JsUsbDevice, endpoint_number: u8, length: u32) -> Promise;
}

fn js_err(context: &str, value: JsValue) -> String {
    let detail = value
        .as_string()
        .or_else(|| js_sys::JSON::stringify(&value).ok().and_then(|s| s.as_string()))
        .unwrap_or_else(|| "unknown JS error".to_string());
    format!("{context}: {detail}")
}

fn get_string_prop(obj: &JsValue, key: &str) -> Option<String> {
    Reflect::get(obj, &JsValue::from_str(key)).ok()?.as_string()
}

fn get_u8_prop(obj: &JsValue, key: &str) -> Option<u8> {
    Reflect::get(obj, &JsValue::from_str(key))
        .ok()?
        .as_f64()
        .map(|v| v as u8)
}

fn get_usize_prop(obj: &JsValue, key: &str) -> Option<usize> {
    Reflect::get(obj, &JsValue::from_str(key))
        .ok()?
        .as_f64()
        .map(|v| v as usize)
}

fn data_view_to_vec(view: DataView) -> Vec<u8> {
    let len = view.byte_length();
    let mut out = vec![0u8; len];
    let slice = Uint8Array::new_with_byte_offset_and_length(
        &view.buffer(),
        view.byte_offset() as u32,
        len as u32,
    );
    slice.copy_to(&mut out);
    out
}

fn transfer_status(result: &JsValue) -> String {
    get_string_prop(result, "status").unwrap_or_default()
}

fn transfer_data(result: &JsValue) -> Vec<u8> {
    Reflect::get(result, &JsValue::from_str("data"))
        .ok()
        .and_then(|v| v.dyn_into::<DataView>().ok())
        .map(data_view_to_vec)
        .unwrap_or_default()
}

fn bcd_version(major: u8, minor: u8, subminor: u8) -> u16 {
    ((major as u16) << 8) | (((minor as u16) & 0x0F) << 4) | ((subminor as u16) & 0x0F)
}

/// Prompt the user via `navigator.usb.requestDevice({ filters: [] })`.
pub async fn request_usb_device() -> Result<JsUsbDevice, String> {
    let window = web_sys::window().ok_or_else(|| "Browser window is unavailable.".to_string())?;
    let navigator = window.navigator();
    let usb_val = Reflect::get(&navigator, &JsValue::from_str("usb"))
        .map_err(|err| js_err("navigator.usb unavailable", err))?;
    if usb_val.is_undefined() || usb_val.is_null() {
        return Err("WebUSB is not supported in this browser (use HTTPS or localhost in Chromium).".to_string());
    }
    let usb: JsUsb = usb_val.unchecked_into();

    let options = Object::new();
    Reflect::set(&options, &JsValue::from_str("filters"), &Array::new())
        .map_err(|err| js_err("Failed to build WebUSB options", err))?;

    let device = JsFuture::from(usb.request_device(&options))
        .await
        .map_err(|err| js_err("USB device selection cancelled or failed", err))?;
    Ok(device.unchecked_into())
}

struct WebUsbTransport {
    device: JsUsbDevice,
    in_max_packet: usize,
}

impl UsbTransport for WebUsbTransport {
    async fn control_in(&mut self, request: ControlInRequest) -> Result<Vec<u8>, TransportError> {
        let req_type = match request.control_type {
            ControlType::Standard => "standard",
            ControlType::Class => "class",
            ControlType::Vendor => "vendor",
        };
        let recipient = match request.recipient {
            Recipient::Device => "device",
            Recipient::Interface => "interface",
            Recipient::Endpoint => "endpoint",
            Recipient::Other => "other",
        };
        let setup = Object::new();
        let set = |k: &str, v: JsValue| {
            Reflect::set(&setup, &JsValue::from_str(k), &v)
                .map_err(|err| TransportError::Io(js_err("Failed to build control setup", err)))
        };
        set("requestType", JsValue::from_str(req_type))?;
        set("recipient", JsValue::from_str(recipient))?;
        set("request", JsValue::from_f64(request.request as f64))?;
        set("value", JsValue::from_f64(request.value as f64))?;
        set("index", JsValue::from_f64(request.index as f64))?;

        let result = JsFuture::from(self.device.control_transfer_in(&setup, request.length))
            .await
            .map_err(|err| TransportError::Io(js_err("WebUSB controlTransferIn failed", err)))?;
        match transfer_status(&result).as_str() {
            "ok" => Ok(transfer_data(&result)),
            "stall" => Err(TransportError::Io("control transfer stalled".to_string())),
            "babble" => Err(TransportError::Io("control transfer babble".to_string())),
            _ => Err(TransportError::Io("control transfer failed".to_string())),
        }
    }

    async fn bulk_out(&mut self, endpoint: u8, data: &[u8]) -> Result<(), TransportError> {
        let ep_num = endpoint & 0x0F;
        let payload = Uint8Array::from(data);
        let result = JsFuture::from(self.device.transfer_out(ep_num, &payload))
            .await
            .map_err(|err| TransportError::Io(js_err("WebUSB transferOut failed", err)))?;
        match transfer_status(&result).as_str() {
            "ok" => Ok(()),
            "stall" => Err(TransportError::Io("bulk OUT stalled".to_string())),
            _ => Err(TransportError::Io("bulk OUT failed".to_string())),
        }
    }

    async fn bulk_in(&mut self, endpoint: u8, len: usize) -> Result<Vec<u8>, TransportError> {
        let ep_num = endpoint & 0x0F;
        let max_packet = self.in_max_packet.max(1);
        let requested = if len == 0 {
            max_packet
        } else {
            len.div_ceil(max_packet) * max_packet
        };
        let result = JsFuture::from(self.device.transfer_in(ep_num, requested as u32))
            .await
            .map_err(|err| TransportError::Io(js_err("WebUSB transferIn failed", err)))?;
        match transfer_status(&result).as_str() {
            "ok" => Ok(transfer_data(&result)),
            "stall" => Err(TransportError::Io("bulk IN stalled".to_string())),
            "babble" => Err(TransportError::Io("bulk IN babble".to_string())),
            _ => Err(TransportError::Io("bulk IN failed".to_string())),
        }
    }
}

struct ChosenInterface {
    interface_number: u8,
    interface_class: u8,
    interface_subclass: u8,
    interface_protocol: u8,
    bulk_out_endpoint: Option<u8>,
    bulk_in_endpoint: Option<u8>,
    bulk_out_max_packet: Option<usize>,
    bulk_in_max_packet: Option<usize>,
}

fn select_interface(device: &JsUsbDevice) -> Result<ChosenInterface, String> {
    let config = device
        .configuration()
        .ok_or_else(|| "Selected USB device has no active configuration.".to_string())?;
    let interfaces_val = Reflect::get(&config, &JsValue::from_str("interfaces"))
        .map_err(|err| js_err("Missing configuration.interfaces", err))?;
    let interfaces = Array::from(&interfaces_val);

    let mut preferred: Option<(u8, JsValue)> = None;
    let mut class_eight: Option<(u8, JsValue)> = None;
    let mut first: Option<(u8, JsValue)> = None;

    for iface in interfaces.iter() {
        let Some(iface_num) = get_u8_prop(&iface, "interfaceNumber") else {
            continue;
        };
        let Ok(alts_val) = Reflect::get(&iface, &JsValue::from_str("alternates")) else {
            continue;
        };
        let alts = Array::from(&alts_val);
        for alt in alts.iter() {
            let class = get_u8_prop(&alt, "interfaceClass").unwrap_or(0);
            let subclass = get_u8_prop(&alt, "interfaceSubclass").unwrap_or(0);
            let protocol = get_u8_prop(&alt, "interfaceProtocol").unwrap_or(0);
            if first.is_none() {
                first = Some((iface_num, alt.clone()));
            }
            if class == 0x08 && subclass == 0x06 && protocol == 0x50 {
                if preferred.is_none() {
                    preferred = Some((iface_num, alt.clone()));
                }
            } else if class == 0x08 && class_eight.is_none() {
                class_eight = Some((iface_num, alt));
            }
        }
    }

    let (interface_number, alt) = preferred
        .or(class_eight)
        .or(first)
        .ok_or_else(|| "Selected USB device exposes no interfaces.".to_string())?;

    let interface_class = get_u8_prop(&alt, "interfaceClass").unwrap_or(0);
    let interface_subclass = get_u8_prop(&alt, "interfaceSubclass").unwrap_or(0);
    let interface_protocol = get_u8_prop(&alt, "interfaceProtocol").unwrap_or(0);

    let mut bulk_out_endpoint = None;
    let mut bulk_in_endpoint = None;
    let mut bulk_out_max_packet = None;
    let mut bulk_in_max_packet = None;

    if let Ok(eps_val) = Reflect::get(&alt, &JsValue::from_str("endpoints")) {
        for ep in Array::from(&eps_val).iter() {
            if get_string_prop(&ep, "type").as_deref() != Some("bulk") {
                continue;
            }
            let Some(ep_num) = get_u8_prop(&ep, "endpointNumber") else {
                continue;
            };
            let max_packet = get_usize_prop(&ep, "packetSize").unwrap_or(512);
            match get_string_prop(&ep, "direction").as_deref() {
                Some("out") if bulk_out_endpoint.is_none() => {
                    bulk_out_endpoint = Some(ep_num);
                    bulk_out_max_packet = Some(max_packet);
                }
                Some("in") if bulk_in_endpoint.is_none() => {
                    bulk_in_endpoint = Some(0x80 | ep_num);
                    bulk_in_max_packet = Some(max_packet);
                }
                _ => {}
            }
        }
    }

    Ok(ChosenInterface {
        interface_number,
        interface_class,
        interface_subclass,
        interface_protocol,
        bulk_out_endpoint,
        bulk_in_endpoint,
        bulk_out_max_packet,
        bulk_in_max_packet,
    })
}

/// Open, claim, probe, and close a browser-selected WebUSB device.
pub async fn probe_web_device(
    device: JsUsbDevice,
    db: Option<&Database>,
) -> Result<DeviceReport, String> {
    JsFuture::from(device.open())
        .await
        .map_err(|err| js_err("Failed to open WebUSB device", err))?;

    if device.configuration().is_none() {
        let _ = JsFuture::from(device.select_configuration(1)).await;
    }

    let chosen = match select_interface(&device) {
        Ok(c) => c,
        Err(err) => {
            let _ = JsFuture::from(device.close()).await;
            return Err(err);
        }
    };

    let details = DeviceDetails {
        vendor_id: device.vendor_id(),
        product_id: device.product_id(),
        usb_version: bcd_version(
            device.usb_version_major(),
            device.usb_version_minor(),
            device.usb_version_subminor(),
        ),
        device_version: bcd_version(
            device.device_version_major(),
            device.device_version_minor(),
            device.device_version_subminor(),
        ),
        device_class: device.device_class(),
        device_subclass: device.device_subclass(),
        device_protocol: device.device_protocol(),
        speed: None,
        usb_manufacturer: device.manufacturer_name(),
        usb_product: device.product_name(),
        usb_serial: device.serial_number(),
        interface_number: chosen.interface_number,
        interface_class: chosen.interface_class,
        interface_subclass: chosen.interface_subclass,
        interface_protocol: chosen.interface_protocol,
        max_power_raw: None,
        bulk_out_endpoint: chosen.bulk_out_endpoint,
        bulk_in_endpoint: chosen.bulk_in_endpoint,
        bulk_in_max_packet: chosen.bulk_in_max_packet,
        bulk_out_max_packet: chosen.bulk_out_max_packet,
    };

    let is_msc = chosen.interface_class == 0x08;
    let can_probe =
        is_msc && chosen.bulk_out_endpoint.is_some() && chosen.bulk_in_endpoint.is_some();

    let report = if can_probe {
        if let Err(err) = JsFuture::from(device.claim_interface(chosen.interface_number)).await {
            let _ = JsFuture::from(device.close()).await;
            return Err(js_err(
                "Failed to claim WebUSB interface (browser/OS may restrict mass-storage interfaces)",
                err,
            ));
        }

        let mut transport = WebUsbTransport {
            device: device.clone(),
            in_max_packet: chosen.bulk_in_max_packet.unwrap_or(512),
        };
        let report =
            probe_device_with_options(&mut transport, &details, db, VendorProbeSelection::Auto)
                .await;
        let _ = JsFuture::from(device.release_interface(chosen.interface_number)).await;
        report
    } else {
        let mut transport = WebUsbTransport {
            device: device.clone(),
            in_max_packet: 512,
        };
        probe_device_with_options(&mut transport, &details, db, VendorProbeSelection::None).await
    };

    let _ = JsFuture::from(device.close()).await;
    Ok(report)
}

/// Fetch and parse `./chips.toml` from the hosting web server, if available.
pub async fn fetch_database(url: &str) -> Result<Database, String> {
    let window = web_sys::window().ok_or_else(|| "Browser window is unavailable.".to_string())?;
    let resp_value = JsFuture::from(window.fetch_with_str(url))
        .await
        .map_err(|err| js_err("Failed to fetch database", err))?;
    let resp: web_sys::Response = resp_value
        .dyn_into()
        .map_err(|_| "Unexpected response object while fetching database.".to_string())?;
    if !resp.ok() {
        return Err(format!("Database HTTP error {}", resp.status()));
    }
    let text_promise = resp
        .text()
        .map_err(|err| js_err("Failed to read database response", err))?;
    let text_val = JsFuture::from(text_promise)
        .await
        .map_err(|err| js_err("Failed to decode database response", err))?;
    let text = text_val
        .as_string()
        .ok_or_else(|| "Database response was not UTF-8 text.".to_string())?;
    chipgenie_core::parse_toml_database(&text).map_err(|err| format!("Invalid database TOML: {err}"))
}
