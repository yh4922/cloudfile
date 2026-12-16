//! 系统托盘：关闭窗口后保持后台运行，提供“打开主窗口 / 退出”菜单。
//! Windows 使用 tray-icon 的 Win32 实现，macOS 使用 NSStatusBar 实现。

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

static TRAY_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn is_active() -> bool {
    TRAY_ACTIVE.load(Ordering::Relaxed)
}

#[derive(Clone, Copy)]
pub struct NativeWindow {
    #[cfg(target_os = "windows")]
    hwnd: isize,
    #[cfg(target_os = "macos")]
    ns_window: usize,
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    _empty: (),
}

impl NativeWindow {
    pub fn from_window(window: &gpui::Window) -> Option<Self> {
        let handle = HasWindowHandle::window_handle(window).ok()?.as_raw();
        match handle {
            #[cfg(target_os = "windows")]
            RawWindowHandle::Win32(h) => Some(Self { hwnd: h.hwnd.get() }),
            #[cfg(target_os = "macos")]
            RawWindowHandle::AppKit(h) => {
                let ns_window = mac::ns_window_of_view(h.ns_view.as_ptr() as *mut std::ffi::c_void);
                if ns_window.is_null() {
                    None
                } else {
                    Some(Self {
                        ns_window: ns_window as usize,
                    })
                }
            }
            _ => None,
        }
    }

    pub fn hide(&self) {
        #[cfg(target_os = "windows")]
        unsafe {
            // SW_HIDE
            ShowWindow(self.hwnd as *mut core::ffi::c_void, 0);
        }
        #[cfg(target_os = "macos")]
        mac::order_out(self.ns_window as *mut std::ffi::c_void);
    }

    /// 禁用系统标题栏的关闭按钮（上传进度窗口只能由程序自动关闭）。
    pub fn disable_close_button(&self) {
        #[cfg(target_os = "windows")]
        unsafe {
            let hwnd = self.hwnd as *mut core::ffi::c_void;
            let menu = GetSystemMenu(hwnd, 0);
            if !menu.is_null() {
                // SC_CLOSE = 0xF060, MF_BYCOMMAND | MF_GRAYED
                EnableMenuItem(menu, 0xF060, 0x0000_0001);
                DrawMenuBar(hwnd);
            }
        }
        #[cfg(target_os = "macos")]
        {
            // macOS 由 should_close 回调阻止关闭，红绿灯外观保持不变
        }
    }

    pub fn show(&self) {
        #[cfg(target_os = "windows")]
        unsafe {
            let hwnd = self.hwnd as *mut core::ffi::c_void;
            // SW_SHOW：恢复显示且不改变最大化状态
            ShowWindow(hwnd, 5);
            SetForegroundWindow(hwnd);
        }
        #[cfg(target_os = "macos")]
        mac::show_and_activate(self.ns_window as *mut std::ffi::c_void);
    }

    /// 把窗口唤醒到最前端并获取焦点（不置顶）。Windows 下通过附加到前台线程绕过前台锁。
    pub fn focus_foreground(&self) {
        #[cfg(target_os = "windows")]
        unsafe {
            let hwnd = self.hwnd as *mut core::ffi::c_void;
            ShowWindow(hwnd, 9); // SW_RESTORE：还原最小化窗口，不改变最大化窗口的状态
            let fg = GetForegroundWindow();
            let fg_thread = if fg.is_null() {
                0
            } else {
                GetWindowThreadProcessId(fg, std::ptr::null_mut())
            };
            let cur_thread = GetCurrentThreadId();
            let attached = fg_thread != 0
                && fg_thread != cur_thread
                && AttachThreadInput(cur_thread, fg_thread, 1) != 0;
            BringWindowToTop(hwnd);
            SetForegroundWindow(hwnd);
            SetFocus(hwnd);
            SetActiveWindow(hwnd);
            if attached {
                AttachThreadInput(cur_thread, fg_thread, 0);
            }
        }
        #[cfg(not(target_os = "windows"))]
        self.show();
    }
}

pub enum TrayCommand {
    Show,
    Hide,
    Quit,
}

pub struct TrayHandle {
    _icon: TrayIcon,
    show_item: MenuItem,
    status_item: MenuItem,
    quit_item: MenuItem,
    native: NativeWindow,
    last_status: String,
}

impl TrayHandle {
    pub fn create(native: NativeWindow) -> Result<Self, String> {
        let icon = load_tray_icon()?;
        let menu = Menu::new();
        let show_item = MenuItem::with_id("cf-show-window", "打开 CloudFile", true, None);
        let status_item = MenuItem::with_id("cf-status", "已挂载 0 个", false, None);
        let quit_item =
            MenuItem::with_id("cf-quit", "退出 CloudFile（并卸载全部挂载）", true, None);
        let sep1 = PredefinedMenuItem::separator();
        let sep2 = PredefinedMenuItem::separator();
        menu.append_items(&[&show_item, &sep1, &status_item, &sep2, &quit_item])
            .map_err(|e| format!("构建托盘菜单失败：{e}"))?;

        let tray = TrayIconBuilder::new()
            .with_tooltip("CloudFile · 云存储挂载")
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_menu_on_right_click(true)
            .build()
            .map_err(|e| format!("创建托盘图标失败：{e}"))?;

        TRAY_ACTIVE.store(true, Ordering::Relaxed);
        Ok(Self {
            _icon: tray,
            show_item,
            status_item,
            quit_item,
            native,
            last_status: String::new(),
        })
    }

    pub fn hide_window(&self) {
        self.native.hide();
    }

    pub fn show_window(&self) {
        self.native.show();
    }

    /// 更新托盘菜单里的挂载状态与提示文字。
    pub fn update_status(&mut self, running: usize, total: usize, engine_ready: bool) {
        let status = if !engine_ready {
            "引擎未就绪".to_string()
        } else if running == 0 {
            "当前没有挂载".to_string()
        } else {
            format!("已挂载 {running} / {total} 个")
        };
        if status != self.last_status {
            self.status_item.set_text(&status);
            let tooltip = format!("CloudFile · {}", status.trim_start_matches("当前"));
            let _ = self._icon.set_tooltip(Some(tooltip));
            self.last_status = status;
        }
    }

    pub fn poll(&self) -> Vec<TrayCommand> {
        let mut cmds = Vec::new();
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            let id = event.id();
            if id == self.show_item.id() {
                cmds.push(TrayCommand::Show);
            } else if id == self.quit_item.id() {
                cmds.push(TrayCommand::Quit);
            }
        }
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            match event {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
                | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => cmds.push(TrayCommand::Show),
                _ => {}
            }
        }
        cmds
    }
}

/// 关闭窗口时隐藏到托盘；若托盘不可用则返回 false（允许正常关闭）。
pub fn hide_window_if_tray_active(window: &gpui::Window) -> bool {
    if !is_active() {
        return false;
    }
    if let Some(native) = NativeWindow::from_window(window) {
        native.hide();
        return true;
    }
    false
}

fn load_tray_icon() -> Result<Icon, String> {
    // 使用较高分辨率的版本，Windows/macOS 会按 DPI 缩放
    let bytes: &[u8] = include_bytes!("../assets/icons/tray-64.png");
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("读取托盘图标失败：{e}"))?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("解码托盘图标失败：{e}"))?;
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf[..info.buffer_size()].to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity(info.width as usize * info.height as usize * 4);
            for px in buf[..info.buffer_size()].chunks_exact(3) {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            out
        }
        other => return Err(format!("不支持的托盘图标颜色格式：{other:?}")),
    };
    Icon::from_rgba(rgba, info.width, info.height).map_err(|e| format!("托盘图标无效：{e}"))
}

#[cfg(target_os = "windows")]
#[link(name = "user32")]
extern "system" {
    fn ShowWindow(hwnd: *mut core::ffi::c_void, cmd: i32) -> i32;
    fn SetForegroundWindow(hwnd: *mut core::ffi::c_void) -> i32;
    fn GetForegroundWindow() -> *mut core::ffi::c_void;
    fn GetWindowThreadProcessId(hwnd: *mut core::ffi::c_void, pid: *mut u32) -> u32;
    fn GetCurrentThreadId() -> u32;
    fn AttachThreadInput(id_attach: u32, id_attach_to: u32, attach: i32) -> i32;
    fn BringWindowToTop(hwnd: *mut core::ffi::c_void) -> i32;
    fn SetFocus(hwnd: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    fn SetActiveWindow(hwnd: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    fn GetSystemMenu(hwnd: *mut core::ffi::c_void, revert: i32) -> *mut core::ffi::c_void;
    fn EnableMenuItem(menu: *mut core::ffi::c_void, item: u32, enable: u32) -> i32;
    fn DrawMenuBar(hwnd: *mut core::ffi::c_void) -> i32;
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{c_char, c_void};

    #[link(name = "objc")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_msgSend();
    }

    type SendPtr = extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
    type SendVoid = extern "C" fn(*mut c_void, *mut c_void, *mut c_void);
    type SendBool = extern "C" fn(*mut c_void, *mut c_void, i8);

    fn sel(name: &[u8]) -> *mut c_void {
        unsafe { sel_registerName(name.as_ptr() as *const c_char) }
    }

    fn msg_ptr() -> *const () {
        objc_msgSend as *const ()
    }

    pub fn ns_window_of_view(ns_view: *mut c_void) -> *mut c_void {
        let send: SendPtr = unsafe { std::mem::transmute(msg_ptr()) };
        unsafe { send(ns_view, sel(b"window\0")) }
    }

    pub fn order_out(ns_window: *mut c_void) {
        let send: SendVoid = unsafe { std::mem::transmute(msg_ptr()) };
        unsafe { send(ns_window, sel(b"orderOut:\0"), std::ptr::null_mut()) }
    }

    pub fn show_and_activate(ns_window: *mut c_void) {
        let send_ptr: SendPtr = unsafe { std::mem::transmute(msg_ptr()) };
        let send_void: SendVoid = unsafe { std::mem::transmute(msg_ptr()) };
        let send_bool: SendBool = unsafe { std::mem::transmute(msg_ptr()) };
        unsafe {
            let app_class = objc_getClass(b"NSApplication\0".as_ptr() as *const c_char);
            if !app_class.is_null() {
                let app = send_ptr(app_class, sel(b"sharedApplication\0"));
                if !app.is_null() {
                    send_bool(app, sel(b"activateIgnoringOtherApps:\0"), 1);
                }
            }
            send_void(
                ns_window,
                sel(b"makeKeyAndOrderFront:\0"),
                std::ptr::null_mut(),
            );
        }
    }
}
