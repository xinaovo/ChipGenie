#![forbid(unsafe_code)]
//! WebAssembly entrypoint for ChipGenie reusing the shared GPUI UI without the
//! USB device tree pane.

#[cfg(target_arch = "wasm32")]
mod webusb;

#[cfg(target_arch = "wasm32")]
mod app {
    use std::cell::RefCell;
    use std::rc::Rc;

    use chipgenie_core::Database;
    use chipgenie_ui::{ChipGenieView, Language, ProbeStatus};
    use gpui::{App, AppContext, WindowOptions};
    use js_sys::Reflect;
    use wasm_bindgen::prelude::*;

    use crate::webusb;

    const LANG_STORAGE_KEY: &str = "chipgenie_language";

    fn local_storage() -> Option<JsValue> {
        let window = web_sys::window()?;
        let val = Reflect::get(&window, &JsValue::from_str("localStorage")).ok()?;
        if val.is_undefined() || val.is_null() {
            None
        } else {
            Some(val)
        }
    }

    fn load_saved_language() -> Option<Language> {
        let storage = local_storage()?;
        let get_item = Reflect::get(&storage, &JsValue::from_str("getItem")).ok()?;
        let func: &js_sys::Function = get_item.dyn_ref()?;
        let val = func.call1(&storage, &JsValue::from_str(LANG_STORAGE_KEY)).ok()?;
        val.as_string().and_then(|s| Language::from_code(&s))
    }

    fn save_language(lang: Language) {
        let Some(storage) = local_storage() else {
            return;
        };
        let Ok(set_item) = Reflect::get(&storage, &JsValue::from_str("setItem")) else {
            return;
        };
        let Some(func) = set_item.dyn_ref::<js_sys::Function>() else {
            return;
        };
        let _ = func.call2(
            &storage,
            &JsValue::from_str(LANG_STORAGE_KEY),
            &JsValue::from_str(lang.code()),
        );
    }

    fn detect_browser_language() -> Language {
        if let Some(window) = web_sys::window() {
            if let Some(lang) = window.navigator().language() {
                return Language::from_locale(&lang);
            }
        }
        Language::En
    }

    #[wasm_bindgen(start)]
    pub fn start() {
        gpui_platform::web_init();

        let initial_lang = load_saved_language().unwrap_or_else(detect_browser_language);
        let db: Rc<RefCell<Option<Rc<Database>>>> = Rc::new(RefCell::new(None));

        gpui_platform::single_threaded_web().run(move |cx: &mut App| {
            let db_for_window = Rc::clone(&db);
            let opening = cx.open_window(WindowOptions::default(), move |_window, cx| {
                let entity = cx.new(|_| {
                    let mut view = ChipGenieView::new(false);
                    view.set_version(env!("CARGO_PKG_VERSION"));
                    view.set_initial_language(initial_lang);
                    view
                });
                let db_for_pick = Rc::clone(&db_for_window);
                let db_for_fetch = Rc::clone(&db_for_window);

                entity.update(cx, |view, cx| {
                    view.set_on_language_change(Box::new(|lang, _view, _window, _cx| {
                        save_language(lang);
                    }));

                    view.set_on_pick_device(Box::new(move |view, _window, cx| {
                        view.set_status(ProbeStatus::Probing("WebUSB device".to_string()), cx);
                        let db_snapshot = db_for_pick.borrow().clone();
                        cx.spawn(async move |this, cx| {
                            let result = match webusb::request_usb_device().await {
                                Ok(device) => {
                                    webusb::probe_web_device(device, db_snapshot.as_deref()).await
                                }
                                Err(err) => Err(err),
                            };
                            let _ = this.update(cx, |view, cx| match result {
                                Ok(report) => {
                                    view.set_status(ProbeStatus::Ready(Box::new(report)), cx)
                                }
                                Err(err) => view.set_status(ProbeStatus::Error(err), cx),
                            });
                        })
                        .detach();
                    }));

                    cx.spawn(async move |this, cx| {
                        let base = webusb::fetch_database("./chips.toml").await.ok();
                        let overlay = webusb::fetch_database("./chipgenie.toml").await.ok();
                        let merged = match (base, overlay) {
                            (Some(b), Some(o)) => Some(b.merge(&o)),
                            (Some(b), None) => Some(b),
                            (None, Some(o)) => Some(o),
                            (None, None) => None,
                        };
                        match merged {
                            Some(loaded) => {
                                *db_for_fetch.borrow_mut() = Some(Rc::new(loaded));
                            }
                            None => {
                                let _ = this.update(cx, |view, cx| {
                                    view.set_notice(
                                        Some(
                                            "chips.toml / chipgenie.toml not found; running without database lookup."
                                                .to_string(),
                                        ),
                                        cx,
                                    );
                                });
                            }
                        }
                    })
                    .detach();
                });

                entity
            });

            cx.spawn(async move |cx| {
                if opening.await.is_err() {
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
    }
}
