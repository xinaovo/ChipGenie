#![forbid(unsafe_code)]
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]
//! Cross-platform GPUI desktop frontend for ChipGenie.

mod elevate;
mod tree;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use chipgenie_core::{Database, VendorProbeSelection};
use chipgenie_nusb::{
    inspect_device_descriptors, is_mass_storage, list_devices, parse_usbfs_bus_addr,
    probe_device_info_detailed, ProbeError,
};
use chipgenie_ui::{ChipGenieView, ProbeStatus};
use clap::Parser;
use gpui::{
    px, size, App, AppContext, Bounds, Context, QuitMode, Window, WindowBounds, WindowOptions,
};
use nusb::DeviceInfo;

use tree::{build_usb_tree, TreeDevice};

#[derive(Debug, Parser)]
#[command(name = "chipgenie-desktop", version, about = "ChipGenie desktop GUI")]
struct Args {
    /// Path to chips.toml database.
    #[arg(long, value_name = "PATH")]
    db: Option<PathBuf>,

    /// Hidden Linux usbfs node used for testing a specific device node.
    #[cfg(unix)]
    #[arg(long = "linux-usbfs-node", hide = true, value_name = "PATH")]
    linux_usbfs_node: Option<PathBuf>,
}

struct DesktopState {
    db: Option<Arc<Database>>,
    db_notice: Option<String>,
    usbfs_node: Option<PathBuf>,
    devices: HashMap<String, DeviceInfo>,
}

fn load_database(explicit: Option<&Path>) -> (Option<Arc<Database>>, Option<String>) {
    if let Some(path) = explicit {
        return match Database::from_file(path) {
            Ok(db) => (Some(Arc::new(db)), None),
            Err(err) => (
                None,
                Some(format!(
                    "Failed to load database {}: {err}",
                    path.display()
                )),
            ),
        };
    }

    let mut candidates = vec![
        PathBuf::from("chips.toml"),
        PathBuf::from("data/chips.toml"),
    ];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("chips.toml"));
            candidates.push(dir.join("data/chips.toml"));
            candidates.push(dir.join("../../data/chips.toml"));
        }
    }

    let mut last_error: Option<String> = None;
    for candidate in candidates {
        if !candidate.is_file() {
            continue;
        }
        match Database::from_file(&candidate) {
            Ok(db) => return (Some(Arc::new(db)), None),
            Err(err) => {
                last_error = Some(format!(
                    "Failed to load database {}: {err}",
                    candidate.display()
                ));
            }
        }
    }

    #[cfg(feature = "embedded-db")]
    {
        let db = Arc::new(Database::embedded());
        let notice = last_error.map(|err| format!("{err}; using embedded database"));
        (Some(db), notice)
    }
    #[cfg(not(feature = "embedded-db"))]
    {
        let notice = match last_error {
            Some(err) => format!("{err}; no embedded database in this build"),
            None => "No database loaded; place chips.toml next to the app or pass --db <path>."
                .to_string(),
        };
        (None, Some(notice))
    }
}

fn refresh_devices(state: &mut DesktopState, view: &mut ChipGenieView, cx: &mut Context<ChipGenieView>) {
    match list_devices() {
        Ok(infos) => {
            let mut map = HashMap::new();
            let mut tree_devices = Vec::with_capacity(infos.len());
            for info in infos {
                let td = TreeDevice::from_device_info(&info);
                map.insert(td.id.clone(), info);
                tree_devices.push(td);
            }
            state.devices = map;
            let nodes = build_usb_tree(&tree_devices);
            view.set_nodes(nodes, cx);
            view.set_notice(state.db_notice.clone(), cx);
        }
        Err(err) => {
            state.devices.clear();
            view.set_nodes(Vec::new(), cx);
            view.set_status(ProbeStatus::Error(err), cx);
        }
    }
}

fn probe_selected(
    node_id: String,
    state: Rc<std::cell::RefCell<DesktopState>>,
    view: &mut ChipGenieView,
    _window: &mut Window,
    cx: &mut Context<ChipGenieView>,
) {
    let (info, db, usbfs_node) = {
        let borrowed = state.borrow();
        let Some(info) = borrowed.devices.get(&node_id).cloned() else {
            view.set_status(
                ProbeStatus::Error("Selected device is no longer connected.".to_string()),
                cx,
            );
            return;
        };
        let matching_node = borrowed.usbfs_node.as_ref().and_then(|node| {
            let (bus, addr) = parse_usbfs_bus_addr(node)?;
            let info_bus = info.bus_id().parse::<u32>().ok()?;
            if info_bus == bus && info.device_address() == addr {
                Some(node.clone())
            } else {
                None
            }
        });
        (info, borrowed.db.clone(), matching_node)
    };

    let label = format!("{:04X}:{:04X}", info.vendor_id(), info.product_id());
    view.set_status(ProbeStatus::Probing(label), cx);

    let all_msc_nodes: Vec<PathBuf> = {
        #[cfg(target_os = "linux")]
        {
            state
                .borrow()
                .devices
                .values()
                .filter(|dev| is_mass_storage(dev))
                .map(chipgenie_nusb::linux_device_node)
                .collect()
        }
        #[cfg(not(target_os = "linux"))]
        {
            Vec::new()
        }
    };

    let probe_task = cx.background_executor().spawn(async move {
        if is_mass_storage(&info) {
            match probe_device_info_detailed(
                &info,
                db.as_deref(),
                VendorProbeSelection::Auto,
                usbfs_node.as_deref(),
            ) {
                Ok(report) => Ok(report),
                Err(ProbeError::PermissionDenied {
                    device_node: Some(node),
                    message,
                }) => {
                    let mut nodes = all_msc_nodes;
                    if !nodes.contains(&node) {
                        nodes.push(node);
                    }
                    elevate::grant_usb_access_once(&nodes)
                        .map_err(|err| format!("{message}\n{err}"))?;
                    probe_device_info_detailed(
                        &info,
                        db.as_deref(),
                        VendorProbeSelection::Auto,
                        usbfs_node.as_deref(),
                    )
                    .map_err(String::from)
                }
                Err(err) => Err(err.to_string()),
            }
        } else {
            Ok(inspect_device_descriptors(
                &info,
                db.as_deref(),
                usbfs_node.as_deref(),
            ))
        }
    });

    cx.spawn(async move |this, cx| {
        let result = probe_task.await;
        let _ = this.update(cx, |view, cx| match result {
            Ok(report) => view.set_status(ProbeStatus::Ready(Box::new(report)), cx),
            Err(err) => view.set_status(ProbeStatus::Error(err), cx),
        });
    })
    .detach();
}

fn main() {
    let args = Args::parse();
    #[cfg(unix)]
    let usbfs_node = args.linux_usbfs_node;
    #[cfg(not(unix))]
    let usbfs_node: Option<PathBuf> = None;

    let (db, db_notice) = load_database(args.db.as_deref());
    let state = Rc::new(std::cell::RefCell::new(DesktopState {
        db,
        db_notice,
        usbfs_node,
        devices: HashMap::new(),
    }));

    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(980.0), px(640.0)), cx);
            let state_for_window = Rc::clone(&state);
            let opening = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some("ChipGenie".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                move |_window, cx| {
                    let entity = cx.new(|_| ChipGenieView::new(true));
                    let state_for_select = Rc::clone(&state_for_window);
                    let state_for_refresh = Rc::clone(&state_for_window);

                    entity.update(cx, |view, cx| {
                        view.set_on_select(Box::new(move |node_id, view, window, cx| {
                            probe_selected(
                                node_id,
                                Rc::clone(&state_for_select),
                                view,
                                window,
                                cx,
                            );
                        }));
                        view.set_on_refresh(Box::new(move |view, _window, cx| {
                            let mut st = state_for_refresh.borrow_mut();
                            refresh_devices(&mut st, view, cx);
                        }));

                        let mut st = state_for_window.borrow_mut();
                        refresh_devices(&mut st, view, cx);
                    });
                    entity
                },
            );

            cx.spawn(async move |cx| {
                if let Err(err) = opening.await {
                    eprintln!("chipgenie-desktop: failed to open window: {err}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
}
