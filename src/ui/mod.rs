mod app;
mod icon_data;
mod input;

pub use app::AppView;

use gpui::{
    prelude::*, px, size, App, AssetSource, Bounds, Point, SharedString, TitlebarOptions,
    WindowBounds, WindowOptions,
};
use std::borrow::Cow;

struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if let Some(rest) = path.strip_prefix("lucide/") {
            if let Some(name) = rest.strip_suffix(".svg") {
                if let Some(data) = icon_data::load(name) {
                    return Ok(Some(Cow::Borrowed(data)));
                }
            }
        }
        Ok(match path {
            "icons/icon.png" => Some(Cow::Borrowed(
                include_bytes!("../../assets/icons/icon-128.png").as_slice(),
            )),
            "icons/tray.png" => Some(Cow::Borrowed(
                include_bytes!("../../assets/icons/tray-64.png").as_slice(),
            )),
            _ => None,
        })
    }

    fn list(&self, _path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(vec![])
    }
}

#[cfg(target_os = "macos")]
fn hide_native_traffic_lights() {
    use std::ffi::{c_char, c_void};

    #[link(name = "objc")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_msgSend();
    }

    type SendPtr = extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
    type SendUsize = extern "C" fn(*mut c_void, *mut c_void) -> usize;
    type SendIndex = extern "C" fn(*mut c_void, *mut c_void, usize) -> *mut c_void;
    type SendVoid = extern "C" fn(*mut c_void, *mut c_void, i8);

    unsafe {
        let msg: *const () = objc_msgSend as *const ();
        let send_ptr: SendPtr = std::mem::transmute(msg);
        let send_usize: SendUsize = std::mem::transmute(msg);
        let send_index: SendIndex = std::mem::transmute(msg);
        let send_void: SendVoid = std::mem::transmute(msg);

        let class = objc_getClass(b"NSApplication\0".as_ptr() as *const c_char);
        if class.is_null() {
            return;
        }
        let sel_shared = sel_registerName(b"sharedApplication\0".as_ptr() as *const c_char);
        let app = send_ptr(class, sel_shared);
        if app.is_null() {
            return;
        }
        let sel_windows = sel_registerName(b"windows\0".as_ptr() as *const c_char);
        let windows = send_ptr(app, sel_windows);
        if windows.is_null() {
            return;
        }
        let sel_count = sel_registerName(b"count\0".as_ptr() as *const c_char);
        let count = send_usize(windows, sel_count);
        let sel_object = sel_registerName(b"objectAtIndex:\0".as_ptr() as *const c_char);
        let sel_button = sel_registerName(b"standardWindowButton:\0".as_ptr() as *const c_char);
        let sel_hidden = sel_registerName(b"setHidden:\0".as_ptr() as *const c_char);
        for i in 0..count {
            let window = send_index(windows, sel_object, i);
            if window.is_null() {
                continue;
            }
            // NSWindowCloseButton / NSWindowMiniaturizeButton / NSWindowZoomButton
            for button in 0..3usize {
                let view = send_index(window, sel_button, button);
                if !view.is_null() {
                    send_void(view, sel_hidden, 1);
                }
            }
        }
    }
}

pub fn run(start_hidden: bool) {
    crate::sysprogress::start();
    gpui::Application::new()
        .with_assets(Assets)
        .run(move |cx: &mut App| {
            cx.bind_keys(input::key_bindings());
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    crate::mounts::unmount_all();
                    cx.quit();
                }
            })
            .detach();

            // 无系统标题栏 / 无系统边框：标题栏由应用自绘，内容区占满窗口
            let bounds = Bounds {
                origin: Point {
                    x: px(60.),
                    y: px(20.),
                },
                size: size(px(1240.), px(840.)),
            };
            let window_handle = cx
                .open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        titlebar: Some(TitlebarOptions {
                            title: Some("CloudFile · 云存储挂载".into()),
                            appears_transparent: true,
                            traffic_light_position: None,
                        }),
                        window_min_size: Some(size(px(1080.), px(760.))),
                        ..Default::default()
                    },
                    |window, cx| {
                        let native = crate::tray::NativeWindow::from_window(window);
                        // 点击关闭（Alt+F4 / 系统关闭）时：托盘可用则隐藏窗口，不退出程序
                        window.on_window_should_close(cx, |window, _cx| {
                            !crate::tray::hide_window_if_tray_active(window)
                        });
                        cx.new(|cx| app::AppView::new(cx, native))
                    },
                )
                .expect("无法打开 CloudFile 窗口");

            // 自绘标题栏（无系统边框）时，GPUI 0.2.2 在 Windows 上不会自动显示窗口，这里显式显示。
            #[cfg(target_os = "windows")]
            {
                use raw_window_handle::{HasWindowHandle, RawWindowHandle};

                #[link(name = "user32")]
                extern "system" {
                    fn ShowWindow(hwnd: *mut core::ffi::c_void, cmd: i32) -> i32;
                    fn SetForegroundWindow(hwnd: *mut core::ffi::c_void) -> i32;
                }

                let hwnd = window_handle
                    .update(cx, |_, window, _| {
                        match HasWindowHandle::window_handle(window)
                            .ok()
                            .map(|h| h.as_raw())
                        {
                            Some(RawWindowHandle::Win32(h)) => Some(h.hwnd.get()),
                            _ => None,
                        }
                    })
                    .ok()
                    .flatten();
                if let Some(hwnd) = hwnd {
                    let hwnd = hwnd as *mut core::ffi::c_void;
                    unsafe {
                        if start_hidden {
                            ShowWindow(hwnd, 0);
                        } else {
                            ShowWindow(hwnd, 5);
                            SetForegroundWindow(hwnd);
                        }
                    }
                }
            }

            #[cfg(target_os = "macos")]
            {
                hide_native_traffic_lights();
                let handle = window_handle;
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(350))
                        .await;
                    hide_native_traffic_lights();
                    if start_hidden {
                        let _ = handle.update(cx, |_, window, _| {
                            if let Some(native) = crate::tray::NativeWindow::from_window(window) {
                                native.hide();
                            }
                        });
                    }
                })
                .detach();
            }

            cx.activate(!start_hidden);
        });
}
