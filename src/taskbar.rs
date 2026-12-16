//! Windows 任务栏按钮进度（ITaskbarList3）。其他平台为空实现。

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TaskbarState {
    Normal,
    Paused,
    Error,
    Indeterminate,
    None,
}

#[cfg(target_os = "windows")]
pub fn set_progress(window: &gpui::Window, completed: u64, total: u64, state: TaskbarState) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::core::Interface;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        ITaskbarList, ITaskbarList3, TaskbarList, TBPF_ERROR, TBPF_INDETERMINATE, TBPF_NOPROGRESS,
        TBPF_NORMAL, TBPF_PAUSED,
    };

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(win32.hwnd.get() as *mut core::ffi::c_void);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(taskbar) = CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_ALL)
        else {
            return;
        };
        if let Ok(base) = taskbar.cast::<ITaskbarList>() {
            let _ = base.HrInit();
        }
        match state {
            TaskbarState::None => {
                let _ = taskbar.SetProgressState(hwnd, TBPF_NOPROGRESS);
            }
            TaskbarState::Paused => {
                let _ = taskbar.SetProgressState(hwnd, TBPF_PAUSED);
                if total > 0 {
                    let _ = taskbar.SetProgressValue(hwnd, completed.min(total), total);
                }
            }
            TaskbarState::Error => {
                let _ = taskbar.SetProgressState(hwnd, TBPF_ERROR);
                if total > 0 {
                    let _ = taskbar.SetProgressValue(hwnd, completed.min(total), total);
                }
            }
            TaskbarState::Indeterminate => {
                let _ = taskbar.SetProgressState(hwnd, TBPF_INDETERMINATE);
            }
            TaskbarState::Normal => {
                let _ = taskbar.SetProgressState(hwnd, TBPF_NORMAL);
                let total = total.max(1);
                let _ = taskbar.SetProgressValue(hwnd, completed.min(total), total);
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn set_progress(_window: &gpui::Window, _completed: u64, _total: u64, _state: TaskbarState) {}
