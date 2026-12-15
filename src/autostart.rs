//! 开机自启动：Windows 写入 HKCU Run，macOS 写入 LaunchAgent。

#[cfg(windows)]
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const VALUE_NAME: &str = "CloudFile";

#[cfg(windows)]
fn hidden(cmd: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(crate::rclone::CREATE_NO_WINDOW)
}

#[cfg(windows)]
fn current_exe_quoted() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法获取程序路径：{e}"))?;
    Ok(format!("\"{}\" --autostart", exe.display()))
}

#[cfg(windows)]
pub fn is_enabled() -> bool {
    let mut cmd = std::process::Command::new("reg");
    cmd.args(["query", RUN_KEY, "/v", VALUE_NAME])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    hidden(&mut cmd)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(windows)]
pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let mut cmd = std::process::Command::new("reg");
    if enabled {
        let value = current_exe_quoted()?;
        cmd.args([
            "add",
            RUN_KEY,
            "/v",
            VALUE_NAME,
            "/t",
            "REG_SZ",
            "/d",
            &value,
            "/f",
        ]);
    } else {
        cmd.args(["delete", RUN_KEY, "/v", VALUE_NAME, "/f"]);
    }
    cmd.stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let status = hidden(&mut cmd)
        .status()
        .map_err(|e| format!("无法修改开机自启设置：{e}"))?;
    if status.success() || !enabled {
        Ok(())
    } else {
        Err("修改注册表开机自启项失败".into())
    }
}

#[cfg(target_os = "macos")]
fn plist_path() -> Option<std::path::PathBuf> {
    let home = directories::BaseDirs::new()?.home_dir().to_path_buf();
    Some(
        home.join("Library")
            .join("LaunchAgents")
            .join("com.yh4922.cloudfile.plist"),
    )
}

#[cfg(target_os = "macos")]
pub fn is_enabled() -> bool {
    plist_path().map(|p| p.is_file()).unwrap_or(false)
}

#[cfg(target_os = "macos")]
pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let Some(path) = plist_path() else {
        return Err("无法定位用户目录".into());
    };
    if enabled {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.yh4922.cloudfile</string>
    <key>ProgramArguments</key>
    <array>
        <string>{}</string>
        <string>--autostart</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#,
            exe.display()
        );
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&path, plist).map_err(|e| format!("写入 LaunchAgent 失败：{e}"))?;
        let _ = std::process::Command::new("launchctl")
            .args(["load", "-w", &path.to_string_lossy()])
            .status();
        Ok(())
    } else {
        let _ = std::process::Command::new("launchctl")
            .args(["unload", "-w", &path.to_string_lossy()])
            .status();
        if path.exists() {
            std::fs::remove_file(&path).map_err(|e| format!("删除 LaunchAgent 失败：{e}"))?;
        }
        Ok(())
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn is_enabled() -> bool {
    false
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn set_enabled(_enabled: bool) -> Result<(), String> {
    Err("当前平台暂不支持开机自启动".into())
}
