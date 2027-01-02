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

use chipgenie_core::{convert_wdb_bytes, Database, VendorProbeSelection};
use chipgenie_nusb::{
    app_dir, chips_db_path, discover_valid_database, inspect_device_descriptors, is_mass_storage,
    list_devices, parse_usbfs_bus_addr, probe_device_info,
};
use chipgenie_ui::{set_active_locale, ChipGenieView, Language, ProbeStatus, VersionInfo};
use clap::Parser;
use gpui::{
    px, size, App, AppContext, Bounds, Context, PathPromptOptions, QuitMode, Window, WindowBounds,
    WindowOptions,
};
use nusb::DeviceInfo;

use prefs::{load_preferences, save_preferences, UiPreferences};
use tree::{build_usb_tree, TreeDevice};

const AUTO_REFRESH_INTERVAL: Duration = Duration::from_millis(1500);
const TOAST_DURATION: Duration = Duration::from_secs(3);

fn detect_os_info() -> String {
    #[cfg(target_os = "linux")]
    {
        let pretty = std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|text| {
                text.lines().find_map(|line| {
                    line.strip_prefix("PRETTY_NAME=")
                        .map(|v| v.trim().trim_matches('"').to_string())
                })
            })
            .filter(|s| !s.is_empty());
        let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        match (pretty, kernel) {
            (Some(name), Some(k)) => format!("{name} (kernel {k}, {})", std::env::consts::ARCH),
            (Some(name), None) => format!("{name} ({})", std::env::consts::ARCH),
            (None, Some(k)) => format!("Linux {k} ({})", std::env::consts::ARCH),
            (None, None) => format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH),
        }
    }
    #[cfg(target_os = "macos")]
    {
        let name = std::process::Command::new("sw_vers")
            .arg("-productName")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty());
        let ver = std::process::Command::new("sw_vers")
            .arg("-productVersion")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty());
        match (name, ver) {
            (Some(n), Some(v)) => format!("{n} {v} ({})", std::env::consts::ARCH),
            _ => format!("macOS ({})", std::env::consts::ARCH),
        }
    }
    #[cfg(target_os = "windows")]
    {
        format!("Windows ({})", std::env::consts::ARCH)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH)
    }
}

fn collect_version_info() -> VersionInfo {
    VersionInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        commit: env!("CHIPGENIE_BUILD_COMMIT").to_string(),
        target: env!("CHIPGENIE_BUILD_TARGET").to_string(),
        profile: env!("CHIPGENIE_BUILD_PROFILE").to_string(),
        rustc: env!("CHIPGENIE_RUSTC_VERSION").to_string(),
        os_info: detect_os_info(),
    }
}
const APP_ICON_PNG: &[u8] = include_bytes!("../../../packaging/linux/chipgenie.png");

fn load_window_icon() -> Option<Arc<image::RgbaImage>> {
    image::load_from_memory_with_format(APP_ICON_PNG, image::ImageFormat::Png)
        .ok()
        .map(|img| Arc::new(img.into_rgba8()))
}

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
    explicit_dbs: Vec<PathBuf>,
    chips_db: Option<Database>,
    chipgenie_db: Option<Database>,
    db: Option<Arc<Database>>,
    chipgenie_db_error: Option<String>,
    needs_chips_db: bool,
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

fn rebuild_merged_db(state: &mut DesktopState) {
    let merged = match (&state.chips_db, &state.chipgenie_db) {
        (Some(base), Some(overlay)) => Some(base.merge(overlay)),
        (Some(base), None) => Some(base.clone()),
        (None, Some(overlay)) => Some(overlay.clone()),
        (None, None) => None,
    };
    state.db = merged.map(Arc::new);
}

struct StartupDatabases {
    chips_db: Option<Database>,
    chipgenie_db: Option<Database>,
    merged: Option<Arc<Database>>,
    chipgenie_db_error: Option<String>,
    needs_chips_db: bool,
    notice: Option<String>,
}

fn load_startup_databases(explicit: &[PathBuf], lang: Language) -> StartupDatabases {
    if !explicit.is_empty() {
        return match Database::from_files(explicit) {
            Ok(db) => StartupDatabases {
                chips_db: None,
                chipgenie_db: None,
                merged: Some(Arc::new(db)),
                chipgenie_db_error: None,
                needs_chips_db: false,
                notice: None,
            },
            Err(err) => StartupDatabases {
                chips_db: None,
                chipgenie_db: None,
                merged: None,
                chipgenie_db_error: None,
                needs_chips_db: false,
                notice: Some(format!("Failed to load database: {err}")),
            },
        };
    }

    let mut warnings = Vec::new();
    let mut chipgenie_db_error = None;

    // 1. Check for a valid converted ChipGenius TOML database (`chips.toml`).
    let chips_db = match discover_valid_database("chips.toml") {
        Ok(Some((_path, db))) => Some(db),
        Ok(None) => None,
        Err((_path, err)) => {
            warnings.push(format!("chips.toml: {err}"));
            None
        }
    };
    let needs_chips_db = chips_db.is_none();

    // 2. Check for ChipGenie's own database (`chipgenie.toml`, next to exe/AppImage or embedded).
    //    If it is missing (without embedded-db) or invalid on disk, prompt the user to
    //    reinstall or extract it from the distribution.
    let chipgenie_db = match discover_valid_database("chipgenie.toml") {
        Ok(Some((_path, db))) => Some(db),
        Ok(None) => {
            #[cfg(feature = "embedded-db")]
            {
                Some(Database::embedded())
            }
            #[cfg(not(feature = "embedded-db"))]
            {
                chipgenie_db_error = Some(lang.chipgenie_db_missing().to_string());
                None
            }
        }
        Err((path, err)) => {
            chipgenie_db_error = Some(format!(
                "{}\n{}",
                lang.chipgenie_db_invalid(&err),
                path.display()
            ));
            None
        }
    };

    let merged = match (&chips_db, &chipgenie_db) {
        (Some(base), Some(overlay)) => Some(Arc::new(base.merge(overlay))),
        (Some(base), None) => Some(Arc::new(base.clone())),
        (None, Some(overlay)) => Some(Arc::new(overlay.clone())),
        (None, None) => None,
    };

    let notice = if warnings.is_empty() {
        None
    } else {
        Some(warnings.join("\n"))
    };
    StartupDatabases {
        chips_db,
        chipgenie_db,
        merged,
        chipgenie_db_error,
        needs_chips_db,
        notice,
    }
}

#[cfg(target_os = "linux")]
fn is_running_as_root() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| elevate::parse_real_uid(&s))
        == Some(0)
}

#[cfg(target_os = "linux")]
fn pick_wdb_with_linux_dialog() -> Result<Option<PathBuf>, String> {
    let run_tool = |bin: &str, args: &[&str]| -> Option<Result<Option<PathBuf>, String>> {
        let output = std::process::Command::new(bin).args(args).output().ok()?;
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if text.is_empty() {
                Some(Ok(None))
            } else {
                Some(Ok(Some(PathBuf::from(text))))
            }
        } else if output.status.code() == Some(1) {
            // Standard cancel exit code for zenity and kdialog.
            Some(Ok(None))
        } else {
            let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
            Some(Err(if err.is_empty() {
                format!("{bin} exited with status {}", output.status)
            } else {
                format!("{bin}: {err}")
            }))
        }
    };

    if let Some(res) = run_tool(
        "zenity",
        &[
            "--file-selection",
            "--title=Select Chips.wdb",
            "--file-filter=ChipGenius DB (*.wdb *.WDB) | *.wdb *.WDB",
            "--file-filter=All files | *",
        ],
    ) {
        return res;
    }
    if let Some(res) = run_tool(
        "kdialog",
        &[
            "--getopenfilename",
            ".",
            "*.wdb *.WDB|ChipGenius DB",
        ],
    ) {
        return res;
    }
    Err("no supported file dialog found (install zenity or kdialog)".to_string())
}

fn convert_and_install_wdb(
    source_path: PathBuf,
    state: Rc<RefCell<DesktopState>>,
    view: &mut ChipGenieView,
    cx: &mut Context<ChipGenieView>,
) {
    let lang = view.language();
    let target_path = match chips_db_path() {
        Some(path) => path,
        None => {
            view.set_db_setup_state(
                true,
                false,
                Some(lang.wdb_convert_failed("could not determine executable directory")),
                cx,
            );
            return;
        }
    };

    view.set_db_setup_state(true, true, None, cx);

    let task = cx.background_executor().spawn(async move {
        let bytes = std::fs::read(&source_path)
            .map_err(|err| format!("failed to read {}: {err}", source_path.display()))?;
        let converted = convert_wdb_bytes(&bytes).map_err(|err| err.to_string())?;
        if let Some(parent) = target_path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| {
                format!("failed to create directory {}: {err}", parent.display())
            })?;
        }
        std::fs::write(&target_path, converted.toml.as_bytes()).map_err(|err| {
            format!("failed to write {}: {err}", target_path.display())
        })?;
        let parsed = Database::from_toml_str(&converted.toml).map_err(|err| err.to_string())?;
        Ok::<_, String>((parsed, converted.stats))
    });

    cx.spawn(async move |this, cx| {
        let result = task.await;
        let _ = this.update(cx, |view, cx| {
            let lang = view.language();
            match result {
                Ok((db, stats)) => {
                    let msg =
                        lang.chips_db_converted(&stats.date, stats.usb_count, stats.flash_count);
                    let mut st = state.borrow_mut();
                    st.chips_db = Some(db);
                    st.needs_chips_db = false;
                    rebuild_merged_db(&mut st);
                    let notice = st
                        .chipgenie_db
                        .is_none()
                        .then(|| lang.chipgenie_db_missing().to_string());
                    st.db_notice = notice.clone();
                    view.set_db_setup_state(false, false, None, cx);
                    view.set_notice(notice, cx);
                    let toast_id = view.show_toast(msg, cx);
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(TOAST_DURATION).await;
                        let _ = this.update(cx, |view, cx| {
                            view.dismiss_toast(Some(toast_id), cx);
                        });
                    })
                    .detach();
                }
                Err(err) => {
                    view.set_db_setup_state(true, false, Some(lang.wdb_convert_failed(&err)), cx);
                }
            }
        });
    })
    .detach();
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
    set_active_locale(initial_lang);
    let initial_win_size = size(px(initial_prefs.window_width), px(initial_prefs.window_height));

    let startup_dbs = load_startup_databases(&args.db, initial_lang);
    let state = Rc::new(RefCell::new(DesktopState {
        explicit_dbs: args.db,
        chips_db: startup_dbs.chips_db,
        chipgenie_db: startup_dbs.chipgenie_db,
        db: startup_dbs.merged,
        chipgenie_db_error: startup_dbs.chipgenie_db_error,
        needs_chips_db: startup_dbs.needs_chips_db,
        db_notice: startup_dbs.notice,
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
                    app_id: Some("chipgenie-desktop".to_string()),
                    icon: load_window_icon(),
                    ..Default::default()
                },
                move |window, cx| {
                    let entity = cx.new(|_| {
                        let mut view = ChipGenieView::new();
                        let st = state_for_window.borrow();
                        view.set_version_info(collect_version_info());
                        view.set_app_dir_hint(
                            app_dir()
                                .map(|p| p.display().to_string())
                                .unwrap_or_else(|| ".".to_string()),
                        );
                        view.set_system_language(prefs::detect_os_language());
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
                    let state_for_drop = Rc::clone(&state_for_window);
                    let state_for_select_wdb = Rc::clone(&state_for_window);
                    let state_for_retry_db = Rc::clone(&state_for_window);
                    let state_for_accept_eula = Rc::clone(&state_for_window);

                    entity.update(cx, |view, cx| {
                        let (initial_eula_req, initial_missing, initial_cg_err) = {
                            let st = state_for_window.borrow();
                            (
                                !st.prefs.is_eula_accepted(),
                                st.needs_chips_db,
                                st.chipgenie_db_error.clone(),
                            )
                        };
                        if initial_eula_req {
                            view.set_eula_required(true, cx);
                        }
                        if initial_cg_err.is_some() {
                            view.set_chipgenie_db_error(initial_cg_err, cx);
                        }
                        if initial_missing {
                            view.set_db_setup_state(true, false, None, cx);
                        }
                        view.set_on_quit(Box::new(|_view, _window, cx| {
                            cx.quit();
                        }));
                        view.set_on_accept_eula(Box::new(move |view, _window, cx| {
                            {
                                let mut st = state_for_accept_eula.borrow_mut();
                                st.prefs.accept_eula();
                                save_preferences(&st.prefs);
                            }
                            view.set_eula_required(false, cx);
                        }));
                        view.set_on_retry_chipgenie_db(Box::new(move |view, _window, cx| {
                            let lang = view.language();
                            let explicit = state_for_retry_db.borrow().explicit_dbs.clone();
                            let dbs = load_startup_databases(&explicit, lang);
                            let cg_err = dbs.chipgenie_db_error.clone();
                            let missing_chips = dbs.needs_chips_db;
                            let notice = dbs.notice.clone();
                            {
                                let mut st = state_for_retry_db.borrow_mut();
                                st.chips_db = dbs.chips_db;
                                st.chipgenie_db = dbs.chipgenie_db;
                                st.db = dbs.merged;
                                st.chipgenie_db_error = dbs.chipgenie_db_error;
                                st.needs_chips_db = dbs.needs_chips_db;
                                st.db_notice = dbs.notice;
                            }
                            view.set_chipgenie_db_error(cg_err, cx);
                            view.set_db_setup_state(missing_chips, false, None, cx);
                            view.set_notice(notice, cx);
                        }));
                        view.set_on_drop_wdb(Box::new(move |path, view, _window, cx| {
                            convert_and_install_wdb(path, Rc::clone(&state_for_drop), view, cx);
                        }));
                        view.set_on_select_wdb(Box::new(move |_view, _window, cx| {
                            let state = Rc::clone(&state_for_select_wdb);
                            #[cfg(target_os = "linux")]
                            {
                                // When elevated via pkexec, XDG Desktop Portal (D-Bus)
                                // rejects connections from UID 0 to the user's session
                                // bus, so prefer zenity/kdialog directly.
                                if is_running_as_root() {
                                    let task = cx
                                        .background_executor()
                                        .spawn(async { pick_wdb_with_linux_dialog() });
                                    cx.spawn(async move |this, cx| {
                                        let result = task.await;
                                        let _ = this.update(cx, |view, cx| match result {
                                            Ok(Some(path)) => {
                                                convert_and_install_wdb(path, state, view, cx);
                                            }
                                            Ok(None) => {}
                                            Err(err) => {
                                                let lang = view.language();
                                                view.set_db_setup_state(
                                                    true,
                                                    false,
                                                    Some(lang.wdb_convert_failed(&err)),
                                                    cx,
                                                );
                                            }
                                        });
                                    })
                                    .detach();
                                    return;
                                }
                            }
                            let rx = cx.prompt_for_paths(PathPromptOptions {
                                files: true,
                                directories: false,
                                multiple: false,
                                prompt: Some("Select Chips.wdb".into()),
                            });
                            cx.spawn(async move |this, cx| {
                                let picked = match rx.await {
                                    Ok(Ok(Some(paths))) => Ok(paths.into_iter().next()),
                                    Ok(Ok(None)) => Ok(None),
                                    Ok(Err(err)) => Err(err.to_string()),
                                    Err(_) => Err("file dialog channel closed".to_string()),
                                };
                                #[cfg(target_os = "linux")]
                                let picked = match picked {
                                    Err(_) => cx
                                        .background_executor()
                                        .spawn(async { pick_wdb_with_linux_dialog() })
                                        .await,
                                    other => other,
                                };
                                let _ = this.update(cx, |view, cx| match picked {
                                    Ok(Some(path)) => {
                                        convert_and_install_wdb(path, state, view, cx);
                                    }
                                    Ok(None) => {}
                                    Err(err) => {
                                        let lang = view.language();
                                        view.set_db_setup_state(
                                            true,
                                            false,
                                            Some(lang.wdb_convert_failed(&err)),
                                            cx,
                                        );
                                    }
                                });
                            })
                            .detach();
                        }));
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

#[cfg(test)]
mod tests {
    use super::{collect_version_info, load_window_icon};

    #[test]
    fn loads_embedded_window_icon() {
        let icon = load_window_icon().expect("embedded PNG icon should decode");
        assert_eq!(icon.dimensions(), (256, 256));
    }

    #[test]
    fn collects_non_empty_version_info() {
        let info = collect_version_info();
        assert!(!info.version.is_empty());
        assert!(!info.commit.is_empty());
        assert!(!info.target.is_empty());
        assert!(!info.profile.is_empty());
        assert!(!info.rustc.is_empty());
        assert!(!info.os_info.is_empty());
    }
}
