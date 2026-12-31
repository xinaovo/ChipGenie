#![forbid(unsafe_code)]
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]
//! Cross-platform GPUI desktop frontend for ChipGenie.

mod elevate;
mod prefs;
mod tree;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use chipgenie_core::{Database, VendorProbeSelection};
use chipgenie_nusb::{
    discover_database_files, inspect_device_descriptors, is_mass_storage, list_devices,
    parse_usbfs_bus_addr, probe_device_info,
};
use chipgenie_ui::{ChipGenieView, ProbeStatus};
use clap::Parser;
use gpui::{
    px, size, App, AppContext, Bounds, Context, QuitMode, Window, WindowBounds, WindowOptions,
};
use nusb::DeviceInfo;

use prefs::{load_preferences, save_preferences, UiPreferences};
use tree::{build_usb_tree, TreeDevice};

const AUTO_REFRESH_INTERVAL: Duration = Duration::from_millis(1500);

#[derive(Debug, Parser)]
#[command(name = "chipgenie-desktop", version, about = "ChipGenie desktop GUI")]
struct Args {
    /// Path to a chips.toml / chipgenie.toml database (repeatable; later files
    /// take precedence).
    #[arg(long, value_name = "PATH")]
    db: Vec<PathBuf>,

    /// Hidden Linux usbfs node used for testing a specific device node.
    #[cfg(unix)]
    #[arg(long = "linux-usbfs-node", hide = true, value_name = "PATH")]
    linux_usbfs_node: Option<PathBuf>,

    /// Do not re-launch as root via pkexec on Linux.
    #[cfg(target_os = "linux")]
    #[arg(long = "no-elevate")]
    no_elevate: bool,
}

type DeviceSignature = Vec<(String, u8, u16, u16)>;

struct DesktopState {
    db: Option<Arc<Database>>,
    db_notice: Option<String>,
    usbfs_node: Option<PathBuf>,
    devices: HashMap<String, DeviceInfo>,
    last_signature: DeviceSignature,
    prefs: UiPreferences,
}

fn device_signature(infos: &[DeviceInfo]) -> DeviceSignature {
    let mut sig: DeviceSignature = infos
        .iter()
        .map(|info| {
            (
                info.bus_id().to_string(),
                info.device_address(),
                info.vendor_id(),
                info.product_id(),
            )
        })
        .collect();
    sig.sort();
    sig
}

fn load_database(explicit: &[PathBuf]) -> (Option<Arc<Database>>, Option<String>) {
    if !explicit.is_empty() {
        return match Database::from_files(explicit) {
            Ok(db) => (Some(Arc::new(db)), None),
            Err(err) => (None, Some(format!("Failed to load database: {err}"))),
        };
    }

    let discovered = discover_database_files();
    if !discovered.is_empty() {
        let mut merged: Option<Database> = None;
        let mut last_error: Option<String> = None;
        for path in discovered {
            match Database::from_file(&path) {
                Ok(db) => {
                    merged = Some(match merged {
                        Some(base) => base.merge(&db),
                        None => db,
                    });
                }
                Err(err) => {
                    last_error = Some(format!(
                        "Failed to load database {}: {err}",
                        path.display()
                    ));
                }
            }
        }
        if let Some(db) = merged {
            return (Some(Arc::new(db)), last_error);
        }
        #[cfg(feature = "embedded-db")]
        {
            let db = Arc::new(Database::embedded());
            let notice = last_error.map(|err| format!("{err}; using embedded database"));
            return (Some(db), notice);
        }
        #[cfg(not(feature = "embedded-db"))]
        {
            let notice = match last_error {
                Some(err) => format!("{err}; no embedded database in this build"),
                None => "No database loaded; place chips.toml / chipgenie.toml next to the app or pass --db <path>."
                    .to_string(),
            };
            return (None, Some(notice));
        }
    }

    #[cfg(feature = "embedded-db")]
    {
        (Some(Arc::new(Database::embedded())), None)
    }
    #[cfg(not(feature = "embedded-db"))]
    {
        (
            None,
            Some(
                "No database loaded; place chips.toml / chipgenie.toml next to the app or pass --db <path>."
                    .to_string(),
            ),
        )
    }
}

fn apply_device_list(
    state: &mut DesktopState,
    infos: Vec<DeviceInfo>,
    view: &mut ChipGenieView,
    cx: &mut Context<ChipGenieView>,
) {
    state.last_signature = device_signature(&infos);
    let mut map = HashMap::new();
    let mut tree_devices = Vec::with_capacity(infos.len());
    for info in infos {
        let td = TreeDevice::from_device_info(&info);
        map.insert(td.id.clone(), info);
        tree_devices.push(td);
    }
    state.devices = map;
    let nodes = build_usb_tree(&tree_devices, view.language());
    view.set_nodes(nodes, cx);
    view.set_notice(state.db_notice.clone(), cx);
}

fn rebuild_tree_labels(
    state: &DesktopState,
    view: &mut ChipGenieView,
    cx: &mut Context<ChipGenieView>,
) {
    let tree_devices: Vec<TreeDevice> = state
        .devices
        .values()
        .map(TreeDevice::from_device_info)
        .collect();
    view.set_nodes(build_usb_tree(&tree_devices, view.language()), cx);
}

fn refresh_devices(
    state: &mut DesktopState,
    view: &mut ChipGenieView,
    cx: &mut Context<ChipGenieView>,
) {
    match list_devices() {
        Ok(infos) => apply_device_list(state, infos, view, cx),
        Err(err) => {
            state.devices.clear();
            state.last_signature.clear();
            view.set_nodes(Vec::new(), cx);
            view.set_status(ProbeStatus::Error(err), cx);
        }
    }
}

fn probe_selected(
    node_id: String,
    state: Rc<RefCell<DesktopState>>,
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

    let probe_task = cx.background_executor().spawn(async move {
        if is_mass_storage(&info) {
            probe_device_info(
                &info,
                db.as_deref(),
                VendorProbeSelection::Auto,
                usbfs_node.as_deref(),
            )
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
    #[cfg(target_os = "linux")]
    {
        match elevate::reexec_as_root_if_needed(args.no_elevate) {
            Ok(Some(code)) => std::process::exit(code),
            Ok(None) => {}
            Err(err) => {
                eprintln!("chipgenie-desktop: elevation error: {err}");
                std::process::exit(1);
            }
        }
    }
    #[cfg(unix)]
    let usbfs_node = args.linux_usbfs_node;
    #[cfg(not(unix))]
    let usbfs_node: Option<PathBuf> = None;

    let initial_prefs = load_preferences();
    let initial_lang = initial_prefs.effective_language();
    let initial_win_size = size(px(initial_prefs.window_width), px(initial_prefs.window_height));

    let (db, db_notice) = load_database(&args.db);
    let state = Rc::new(RefCell::new(DesktopState {
        db,
        db_notice,
        usbfs_node,
        devices: HashMap::new(),
        last_signature: Vec::new(),
        prefs: initial_prefs,
    }));

    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            let bounds = Bounds::centered(None, initial_win_size, cx);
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
                move |window, cx| {
                    let entity = cx.new(|_| {
                        let mut view = ChipGenieView::new(true);
                        let st = state_for_window.borrow();
                        view.set_version(env!("CARGO_PKG_VERSION"));
                        view.set_initial_language(initial_lang);
                        view.set_initial_auto_refresh(st.prefs.auto_refresh);
                        view.set_initial_tree_width(st.prefs.tree_width);
                        view
                    });

                    let state_for_select = Rc::clone(&state_for_window);
                    let state_for_refresh = Rc::clone(&state_for_window);
                    let state_for_lang = Rc::clone(&state_for_window);
                    let state_for_auto = Rc::clone(&state_for_window);
                    let state_for_width = Rc::clone(&state_for_window);
                    let state_for_bounds = Rc::clone(&state_for_window);
                    let state_for_poll = Rc::clone(&state_for_window);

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
                        view.set_on_language_change(Box::new(move |lang, view, _window, cx| {
                            let mut st = state_for_lang.borrow_mut();
                            st.prefs.language = Some(lang.code().to_string());
                            save_preferences(&st.prefs);
                            rebuild_tree_labels(&st, view, cx);
                        }));
                        view.set_on_auto_refresh_change(Box::new(
                            move |enabled, _view, _window, _cx| {
                                let mut st = state_for_auto.borrow_mut();
                                st.prefs.auto_refresh = enabled;
                                save_preferences(&st.prefs);
                            },
                        ));
                        view.set_on_tree_width_change(Box::new(
                            move |width, _view, _window, _cx| {
                                let mut st = state_for_width.borrow_mut();
                                st.prefs.tree_width = width;
                                save_preferences(&st.prefs);
                            },
                        ));

                        // Save window size when resized.
                        cx.observe_window_bounds(window, move |_view, window, _cx| {
                            let vp = window.viewport_size();
                            let w = f32::from(vp.width);
                            let h = f32::from(vp.height);
                            if w >= prefs::MIN_WINDOW_WIDTH && h >= prefs::MIN_WINDOW_HEIGHT {
                                let mut st = state_for_bounds.borrow_mut();
                                if (st.prefs.window_width - w).abs() > 1.0
                                    || (st.prefs.window_height - h).abs() > 1.0
                                {
                                    st.prefs.window_width = w;
                                    st.prefs.window_height = h;
                                    save_preferences(&st.prefs);
                                }
                            }
                        })
                        .detach();

                        // Initial device list load.
                        {
                            let mut st = state_for_window.borrow_mut();
                            refresh_devices(&mut st, view, cx);
                        }

                        // Background auto-refresh loop (only updates when USB topology changes).
                        cx.spawn(async move |this, cx| loop {
                            cx.background_executor().timer(AUTO_REFRESH_INTERVAL).await;
                            let enabled = match this.read_with(cx, |view, _| view.auto_refresh()) {
                                Ok(val) => val,
                                Err(_) => break,
                            };
                            if !enabled {
                                continue;
                            }
                            let Ok(infos) = cx
                                .background_executor()
                                .spawn(async { list_devices() })
                                .await
                            else {
                                continue;
                            };
                            let sig = device_signature(&infos);
                            let changed = state_for_poll.borrow().last_signature != sig;
                            if changed {
                                let _ = this.update(cx, |view, cx| {
                                    let mut st = state_for_poll.borrow_mut();
                                    apply_device_list(&mut st, infos, view, cx);
                                });
                            }
                        })
                        .detach();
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
