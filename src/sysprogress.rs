//! 系统级传输进度：上传进行时显示 Windows 原生进度对话框（IProgressDialog，
//! 即资源管理器文件复制使用的系统进度窗口），独立于主窗口，关闭主窗口驻留托盘时同样可见。

#[cfg(target_os = "windows")]
pub fn start() {
    std::thread::Builder::new()
        .name("cf-sysprogress".into())
        .spawn(|| imp::run())
        .ok();
}

#[cfg(target_os = "macos")]
pub fn start() {
    imp::run();
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn start() {}

#[cfg(target_os = "windows")]
mod imp {
    use crate::transfers::{format_bytes, snapshot, TransferStatus};
    use std::time::{Duration, Instant};
    use windows::core::{IUnknown, HSTRING};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        CLSID_ProgressDialog, IProgressDialog, PROGDLG_AUTOTIME, PROGDLG_NOCANCEL,
        PROGDLG_NOMINIMIZE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
    };

    fn pump_messages() {
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    fn create_dialog() -> Option<IProgressDialog> {
        let dialog: IProgressDialog =
            unsafe { CoCreateInstance(&CLSID_ProgressDialog, None, CLSCTX_ALL) }.ok()?;
        unsafe {
            let _ = dialog.SetTitle(&HSTRING::from("CloudFile 云存储上传"));
            let _ = dialog.SetLine(1, &HSTRING::from("正在准备上传…"), false, None);
            let _ = dialog.SetLine(2, &HSTRING::from(""), false, None);
            dialog
                .StartProgressDialog(
                    None,
                    None::<&IUnknown>,
                    PROGDLG_AUTOTIME | PROGDLG_NOMINIMIZE | PROGDLG_NOCANCEL,
                    None,
                )
                .ok()?;
        }
        Some(dialog)
    }

    fn build_lines(active: usize, file: &str, detail: &str) -> (String, String) {
        let line1 = if active > 1 {
            format!("正在上传 {} 个文件到云端", active)
        } else if file.is_empty() {
            "正在上传文件到云端".to_string()
        } else {
            format!("正在上传：{file}")
        };
        (line1, detail.to_string())
    }

    pub fn run() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let mut dialog: Option<IProgressDialog> = None;
        let mut finish_at: Option<Instant> = None;
        let mut last_line1 = String::new();
        let mut last_line2 = String::new();
        let mut dismissed_for_batch = false;

        loop {
            let snap = snapshot();
            if snap.active == 0 {
                dismissed_for_batch = false;
            }
            if snap.active > 0 && !dismissed_for_batch {
                finish_at = None;
                if dialog.is_none() {
                    dialog = create_dialog();
                    last_line1.clear();
                    last_line2.clear();
                }
                if let Some(d) = dialog.as_ref() {
                    if unsafe { d.HasUserCancelled().as_bool() } {
                        unsafe {
                            let _ = d.StopProgressDialog();
                        }
                        dialog = None;
                        dismissed_for_batch = true;
                        std::thread::sleep(Duration::from_millis(300));
                        continue;
                    }
                    let agg = &snap.aggregate;
                    let active_item = snap.items.iter().find(|i| {
                        matches!(i.status, TransferStatus::Uploading | TransferStatus::Queued)
                    });
                    let file = active_item.map(|i| i.file.clone()).unwrap_or_default();
                    let mut detail = if agg.total_bytes > 0 {
                        format!(
                            "{} / {}",
                            format_bytes(agg.done_bytes),
                            format_bytes(agg.total_bytes)
                        )
                    } else {
                        "文件已写入本地缓存，等待开始上传".to_string()
                    };
                    if !agg.speed.is_empty() && agg.total_bytes > 0 {
                        detail.push_str(&format!(" · {}", agg.speed));
                        if !agg.eta.is_empty() && agg.eta != "-" {
                            detail.push_str(&format!(" · 剩余 {}", agg.eta));
                        }
                    } else if snap.active == 1
                        && active_item.map(|i| i.status) == Some(TransferStatus::Queued)
                    {
                        detail.push_str("（约 1 秒后开始）");
                    }
                    let (line1, line2) = build_lines(snap.active, &file, &detail);
                    unsafe {
                        if line1 != last_line1 {
                            let _ = d.SetLine(1, &HSTRING::from(line1.clone()), false, None);
                            last_line1 = line1;
                        }
                        if line2 != last_line2 {
                            let _ = d.SetLine(2, &HSTRING::from(line2.clone()), false, None);
                            last_line2 = line2;
                        }
                        if agg.total_bytes > 0 {
                            let _ = d.SetProgress64(
                                agg.done_bytes.min(agg.total_bytes),
                                agg.total_bytes,
                            );
                        }
                    }
                }
                pump_messages();
            } else if let Some(d) = dialog.as_ref() {
                // 全部完成：短暂停留在 100%，然后关闭系统进度窗口
                let first = snap.items.first();
                let done_text = match first.map(|i| i.status) {
                    Some(TransferStatus::Failed) => {
                        "部分文件上传失败，请打开 CloudFile 查看事件日志"
                    }
                    _ => "上传完成",
                };
                unsafe {
                    if last_line1 != done_text {
                        let _ = d.SetLine(1, &HSTRING::from(done_text), false, None);
                        let _ = d.SetLine(2, &HSTRING::from(""), false, None);
                        if let Some(item) = first {
                            if item.total_bytes > 0 {
                                let _ = d.SetProgress64(item.total_bytes, item.total_bytes);
                            }
                        }
                        last_line1 = done_text.to_string();
                    }
                }
                pump_messages();
                let start_at = *finish_at.get_or_insert_with(Instant::now);
                if start_at.elapsed() >= Duration::from_millis(900) {
                    unsafe {
                        let _ = d.StopProgressDialog();
                    }
                    dialog = None;
                    finish_at = None;
                }
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    // macOS 暂无系统级进度对话框 API 可直接复用，保留占位；
    // 上传进度仍写入事件日志，后续可接入 NSProgress / 通知中心。
    pub fn run() {}
}
