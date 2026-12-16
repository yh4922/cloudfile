use crate::config::{
    cache_dir, ensure_data_dir, mounts_path, slug, Connection, MountPrefs, Settings,
};
use crate::logbus;
use crate::rclone;
use crate::secrets::Secret;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
#[cfg(target_os = "macos")]
use std::io::Read;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

#[cfg(windows)]
use crate::rclone::CREATE_NO_WINDOW;
#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct MountSpec {
    pub id: String,
    pub storage_id: String,
    /// 云存储内的目录，"" 表示根。
    #[serde(default)]
    pub path: String,
    /// 显示名称，例如 "素材归档 · 2025"。
    pub label: String,
    #[serde(default)]
    pub prefs: MountPrefs,
    /// 上次成功挂载的目标：Windows 盘符或 macOS 路径。
    #[serde(default)]
    pub target: Option<String>,
    /// 软件启动时是否自动恢复挂载：
    /// - 新建 / 手动卸载后为 false，重启不自动挂载；
    /// - 用户手动挂载成功后为 true，下次启动自动恢复；
    /// - 旧版本配置没有该字段，按 true 兼容。
    #[serde(default = "default_auto_mount")]
    pub auto_mount: bool,
}

fn default_auto_mount() -> bool {
    true
}

struct Running {
    pid: u32,
    target: String,
    rc_port: Option<u16>,
}

static RUNNING: OnceLock<Mutex<HashMap<String, Running>>> = OnceLock::new();
/// 记录最近一次卸载时间，短时间内重新挂载同一配置时等旧进程完全退出。
static STOPPING: OnceLock<Mutex<HashMap<String, std::time::Instant>>> = OnceLock::new();
static SEQUENCE: AtomicU64 = AtomicU64::new(1);

fn stopping() -> &'static Mutex<HashMap<String, std::time::Instant>> {
    STOPPING.get_or_init(|| Mutex::new(HashMap::new()))
}

fn running() -> &'static Mutex<HashMap<String, Running>> {
    RUNNING.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn is_running(id: &str) -> bool {
    running()
        .lock()
        .map(|m| m.contains_key(id))
        .unwrap_or(false)
}

pub fn target_of(id: &str) -> Option<String> {
    running().lock().ok()?.get(id).map(|r| r.target.clone())
}

fn free_local_port() -> Option<u16> {
    std::net::TcpListener::bind("127.0.0.1:0")
        .ok()
        .and_then(|l| l.local_addr().ok())
        .map(|a| a.port())
}

/// 暂停或恢复某个挂载下的后台上传：通过 rclone RC 的 core/bwlimit 限速/解除。
pub fn set_paused(id: &str, paused: bool) -> Result<(), String> {
    let port = running()
        .lock()
        .ok()
        .and_then(|m| m.get(id).and_then(|r| r.rc_port))
        .ok_or_else(|| "该挂载没有可用的控制端口".to_string())?;
    let url = format!("http://127.0.0.1:{port}/core/bwlimit");
    let body = if paused {
        r#"{"rate":"1k"}"#
    } else {
        r#"{"rate":"off"}"#
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(12)))
        .build()
        .into();
    let mut last_err = String::new();
    for attempt in 0..3 {
        match agent
            .post(&url)
            .header("Content-Type", "application/json")
            .send(body)
        {
            Ok(_) => return Ok(()),
            Err(e) => {
                last_err = e.to_string();
                std::thread::sleep(std::time::Duration::from_millis(200 * (attempt + 1)));
            }
        }
    }
    Err(format!("调整上传速度失败：{last_err}"))
}

/// 查询某个挂载缓存目录中对应文件的大小（用于上传进度总大小）。
/// 找不到时返回 0。
pub fn cached_file_size(mount_id: &str, file: &str) -> u64 {
    fn walk(dir: &Path, rel: &str, needle: &str, best: &mut u64) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else { continue };
            let name = entry.file_name().to_string_lossy().to_string();
            let next = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            if ft.is_dir() {
                walk(&entry.path(), &next, needle, best);
            } else if next == needle || next.ends_with(&format!("/{needle}")) {
                if let Ok(meta) = entry.metadata() {
                    *best = (*best).max(meta.len());
                }
            }
        }
    }
    let root = cache_dir().join(mount_id).join("vfs");
    if !root.exists() {
        return 0;
    }
    let needle = file.replace('\\', "/");
    let mut best = 0u64;
    walk(&root, "", &needle, &mut best);
    best
}

pub fn new_id() -> String {
    format!(
        "{:x}{:x}",
        chrono::Utc::now().timestamp_millis(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    )
}

pub fn load_mounts() -> Vec<MountSpec> {
    match fs::read_to_string(mounts_path()) {
        Ok(text) => serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

pub fn save_mounts(mounts: &[MountSpec]) -> Result<(), String> {
    ensure_data_dir().map_err(|e| format!("无法创建数据目录：{e}"))?;
    let path = mounts_path();
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(mounts).map_err(|e| e.to_string())?;
    fs::write(&tmp, text).map_err(|e| format!("写入挂载配置失败：{e}"))?;
    fs::rename(&tmp, &path).map_err(|e| format!("保存挂载配置失败：{e}"))?;
    Ok(())
}

/// 显示名称：存储名 + 末级目录，例如 "素材归档 · 2025"。
pub fn make_label(storage_name: &str, sub: &str) -> String {
    let sub = sub.trim_matches('/');
    if sub.is_empty() || sub == "~" {
        return storage_name.to_string();
    }
    let last = sub.rsplit('/').next().unwrap_or(sub);
    if last.is_empty() || last == "~" {
        return storage_name.to_string();
    }
    format!("{storage_name} · {last}")
}

/// 校验连接配置是否完整。
pub fn validate_connection(conn: &Connection) -> Result<(), String> {
    if conn.name.trim().is_empty() {
        return Err("请填写连接名称".into());
    }
    match &conn.config {
        crate::config::ProtocolConfig::S3(c) => {
            if c.endpoint.trim().is_empty() {
                return Err("请填写端点 Endpoint".into());
            }
            if c.bucket.trim().is_empty() {
                return Err("请填写固定桶 Bucket".into());
            }
        }
        crate::config::ProtocolConfig::Sftp(c) => {
            if c.host.trim().is_empty() {
                return Err("请填写 SFTP 主机".into());
            }
            if c.user.trim().is_empty() {
                return Err("请填写 SFTP 用户名".into());
            }
            if c.auth == crate::config::SftpAuth::KeyFile && c.key_file.trim().is_empty() {
                return Err("请选择 SSH 私钥文件".into());
            }
        }
        crate::config::ProtocolConfig::WebDav(c) => {
            if c.url.trim().is_empty() {
                return Err("请填写 WebDAV 地址".into());
            }
        }
    }
    Ok(())
}

// ───────────────────────── Windows ─────────────────────────

pub fn available_drives() -> Vec<String> {
    let mut out = Vec::new();
    for ch in ('D'..='Z').rev() {
        let letter = format!("{ch}:");
        if !Path::new(&format!("{letter}\\")).exists() {
            out.push(letter);
        }
    }
    out
}

pub fn pick_drive(preferred: Option<&str>) -> Option<String> {
    if let Some(pref) = preferred {
        let norm = normalize_drive(pref);
        if let Some(d) = norm {
            if !Path::new(&format!("{d}\\")).exists() {
                return Some(d);
            }
        }
    }
    available_drives().into_iter().next()
}

pub fn normalize_drive(input: &str) -> Option<String> {
    let ch = input.trim().chars().next()?.to_ascii_uppercase();
    if ch.is_ascii_uppercase() {
        Some(format!("{ch}:"))
    } else {
        None
    }
}

#[cfg(windows)]
pub fn winfsp_installed() -> bool {
    let paths = [
        r"C:\Program Files (x86)\WinFsp\bin\winfsp-x64.dll",
        r"C:\Program Files\WinFsp\bin\winfsp-x64.dll",
    ];
    paths.iter().any(|p| Path::new(p).is_file())
}

#[cfg(not(windows))]
pub fn winfsp_installed() -> bool {
    false
}

// ───────────────────────── macOS FUSE-T ─────────────────────────

#[cfg(target_os = "macos")]
pub fn fuse_t_installed() -> bool {
    [
        "/usr/local/lib/libfuse-t.dylib",
        "/usr/local/lib/libfuse.2.dylib",
        "/Library/Application Support/fuse-t",
    ]
    .iter()
    .any(|p| Path::new(p).exists())
}

#[cfg(not(target_os = "macos"))]
pub fn fuse_t_installed() -> bool {
    false
}

/// 在 macOS 上通过系统管理员密码框安装 FUSE-T（无需内核扩展）。
#[cfg(target_os = "macos")]
pub fn install_fuse_t() -> Result<(), String> {
    if fuse_t_installed() {
        return Ok(());
    }
    let dir = ensure_data_dir().map_err(|e| e.to_string())?;
    let pkg = dir.join("updates").join("fuse-t.pkg");
    if !pkg.is_file() {
        if let Some(parent) = pkg.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let url = crate::update::fuse_t_pkg_url()?;
        let response = crate::update::agent()
            .get(&url)
            .call()
            .map_err(|e| format!("下载 FUSE-T 失败：{e}"))?;
        let mut bytes = Vec::new();
        response
            .into_body()
            .into_reader()
            .read_to_end(&mut bytes)
            .map_err(|e| format!("下载 FUSE-T 失败：{e}"))?;
        fs::write(&pkg, bytes).map_err(|e| format!("保存 FUSE-T 安装包失败：{e}"))?;
    }
    let script = format!(
        "installer -pkg '{}' -target /",
        pkg.to_string_lossy().replace('\'', "'\\''")
    );
    let osa = format!(
        "do shell script \"{}\" with administrator privileges",
        script.replace('\\', "\\\\").replace('"', "\\\"")
    );
    let status = Command::new("osascript")
        .arg("-e")
        .arg(osa)
        .status()
        .map_err(|e| format!("无法启动系统授权对话框：{e}"))?;
    if !status.success() {
        return Err("FUSE-T 安装未完成（可能已取消授权）".into());
    }
    if !fuse_t_installed() {
        return Err("FUSE-T 安装后未检测到组件，请重试或手动安装".into());
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn install_fuse_t() -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "macos")]
fn ensure_dir_with_privileges(path: &Path) -> Result<(), String> {
    if fs::create_dir_all(path).is_ok() {
        return Ok(());
    }
    // 权限不足：弹出系统管理员密码框创建目录
    let p = path.to_string_lossy();
    let osa = format!(
        "do shell script \"mkdir -p '{}'\" with administrator privileges",
        p.replace('\'', "'\\''")
    );
    let status = Command::new("osascript")
        .arg("-e")
        .arg(osa)
        .status()
        .map_err(|e| format!("无法创建挂载目录：{e}"))?;
    if !status.success() {
        return Err(format!("无法创建挂载目录：{}", path.display()));
    }
    Ok(())
}

#[allow(dead_code)]
#[cfg(not(target_os = "macos"))]
fn ensure_dir_with_privileges(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|e| format!("无法创建挂载目录：{e}"))
}

pub fn expand_tilde(input: &str) -> PathBuf {
    let trimmed = input.trim();
    if trimmed == "~" || trimmed.starts_with("~/") || trimmed.starts_with("~\\") {
        if let Some(home) = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf()) {
            let rest = trimmed
                .trim_start_matches('~')
                .trim_start_matches(['/', '\\']);
            return home.join(rest);
        }
    }
    PathBuf::from(trimmed)
}

/// 解析最终挂载目标。
pub fn resolve_target(
    spec: &MountSpec,
    conn: &Connection,
    settings: &Settings,
) -> Result<String, String> {
    #[cfg(windows)]
    {
        let _ = (conn, settings);
        if spec.prefs.drive_type == crate::config::DriveType::Network {
            // 网络驱动器必须使用盘符
        }
        pick_drive(spec.prefs.win_drive.as_deref())
            .ok_or_else(|| "没有可用的盘符，请先释放一个驱动器号".to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = spec.prefs.drive_type;
        let custom = spec.prefs.mac_path.clone().unwrap_or_default();
        let custom = custom.trim();
        if !custom.is_empty() {
            return Ok(expand_tilde(custom).to_string_lossy().to_string());
        }
        let root = if settings.mac_root.trim().is_empty() {
            "~/CloudFile"
        } else {
            settings.mac_root.trim()
        };
        let base = expand_tilde(root);
        Ok(base.join(slug(&spec.label)).to_string_lossy().to_string())
    }
}

fn log_level(line: &str) -> &'static str {
    // rclone 默认行格式：2026/12/16 00:23:12 ERROR : message
    let parts: Vec<&str> = line.splitn(3, ' ').collect();
    if parts.len() == 3
        && parts[0].len() == 10
        && parts[0].chars().all(|c| c.is_ascii_digit() || c == '/')
        && parts[1].len() == 8
        && parts[1].chars().all(|c| c.is_ascii_digit() || c == ':')
    {
        let rest = parts[2].trim_start();
        if rest.starts_with("ERROR") || rest.starts_with("FATAL") {
            return "ERROR";
        }
        if rest.starts_with("WARN") {
            return "WARN";
        }
        return "INFO";
    }
    let upper = line.to_ascii_uppercase();
    if upper.contains("ERROR") || upper.contains("FATAL") || upper.contains("FAILED") {
        "ERROR"
    } else if upper.contains("WARN") {
        "WARN"
    } else {
        "INFO"
    }
}

fn spawn_reader<R: std::io::Read + Send + 'static>(reader: R, mount_id: String, label: String) {
    std::thread::spawn(move || {
        let buf = BufReader::new(reader);
        for line in buf.lines() {
            match line {
                Ok(l) if !l.trim().is_empty() => {
                    // WebDAV 服务器普遍不支持配额查询，rclone 的 Statfs 失败只是提示，不影响读写
                    if !l.contains("Statfs failed")
                        && !crate::transfers::observe(&mount_id, &label, &l)
                    {
                        logbus::push(&label, log_level(&l), l);
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    });
}

/// 挂载一个已保存的 MountSpec。返回最终挂载目标。
pub fn mount(
    spec: &MountSpec,
    conn: &Connection,
    secret: &Secret,
    settings: &Settings,
) -> Result<String, String> {
    if is_running(&spec.id) {
        return Err("该挂载已经在运行".into());
    }
    // 若刚刚卸载，等待旧进程释放挂载点
    if let Ok(mut map) = stopping().lock() {
        if let Some(at) = map.remove(&spec.id) {
            let elapsed = at.elapsed();
            let settle = Duration::from_millis(700);
            if elapsed < settle {
                drop(map);
                std::thread::sleep(settle - elapsed);
            }
        }
    }
    validate_connection(conn)?;
    let exe = rclone::rclone_path().ok_or_else(|| {
        "未找到 rclone 引擎，无法挂载。请确认 resources/bin/rclone 已随应用打包。".to_string()
    })?;

    #[cfg(windows)]
    {
        if !winfsp_installed() {
            return Err(
                "未检测到 WinFsp 驱动。请先安装 WinFsp 2.x（https://winfsp.dev/rel/）后再挂载。"
                    .into(),
            );
        }
    }

    let target = resolve_target(spec, conn, settings)?;

    #[cfg(windows)]
    {
        if Path::new(&format!("{target}\\")).exists() {
            return Err(format!("盘符 {target} 已被占用"));
        }
    }
    #[cfg(not(windows))]
    {
        ensure_dir_with_privileges(Path::new(&target))?;
    }

    #[cfg(target_os = "macos")]
    if !fuse_t_installed() {
        logbus::push(
            &spec.label,
            "INFO",
            "未检测到 FUSE-T，正在下载并请求管理员授权安装…",
        );
        install_fuse_t()?;
    }

    let cache = cache_dir().join(&spec.id);
    let _ = fs::create_dir_all(&cache);
    let rc_port = free_local_port();

    let mut cmd = Command::new(&exe);
    rclone::apply_remote_env(&mut cmd, conn, secret);
    cmd.arg("mount")
        .arg(rclone::remote_spec(conn, &spec.path))
        .arg(&target)
        .arg("--vfs-cache-mode")
        .arg(spec.prefs.cache_mode.rclone_value())
        .arg("--cache-dir")
        .arg(&cache)
        .arg("--log-level")
        .arg("INFO")
        .arg("--stats")
        .arg("1s")
        .arg("--stats-one-line")
        .arg("--stats-log-level")
        .arg("NOTICE")
        .arg("--vfs-write-back")
        .arg("1s")
        .arg("--dir-cache-time")
        .arg("1s")
        .arg(format!("--volname={}", slug(&spec.label)));
    if let Some(port) = rc_port {
        cmd.arg("--rc")
            .arg("--rc-no-auth")
            .arg("--rc-addr")
            .arg(format!("127.0.0.1:{port}"));
    }
    if spec.prefs.read_only {
        cmd.arg("--read-only");
    }
    #[cfg(windows)]
    {
        if spec.prefs.drive_type == crate::config::DriveType::Network {
            cmd.arg("--network-mode");
        }
        // WinFsp 默认卷文件系统名为 FUSE-rclone，资源管理器会把它当作 FAT32，
        // 从而在复制较大文件时误报“无法存放超过 4 GB 的文件”。将卷名报告为 NTFS 以走 NTFS 逻辑。
        cmd.arg("--fuse-flag").arg("--ExactFileSystemName=NTFS");
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("启动 rclone 挂载失败：{e}"))?;
    let pid = child.id();
    if let Some(out) = child.stdout.take() {
        spawn_reader(out, spec.id.clone(), spec.label.clone());
    }
    if let Some(err) = child.stderr.take() {
        spawn_reader(err, spec.id.clone(), spec.label.clone());
    }

    // 短暂等待，捕获参数错误导致的立即退出
    std::thread::sleep(Duration::from_millis(900));
    if let Ok(Some(status)) = child.try_wait() {
        let msg = if status.success() {
            "挂载进程已退出".to_string()
        } else {
            format!(
                "挂载进程启动后立即退出（退出码 {:?}），请查看事件日志",
                status.code()
            )
        };
        logbus::push(&spec.label, "ERROR", msg.clone());
        return Err(msg);
    }

    running()
        .lock()
        .map_err(|_| "挂载状态锁异常".to_string())?
        .insert(
            spec.id.clone(),
            Running {
                pid,
                target: target.clone(),
                rc_port,
            },
        );
    logbus::push(
        &spec.label,
        "INFO",
        format!("已挂载到 {target}（{}）", target_kind(&spec.prefs)),
    );

    let id = spec.id.clone();
    let label = spec.label.clone();
    std::thread::spawn(move || {
        let status = child.wait();
        if let Ok(mut map) = running().lock() {
            if map.get(&id).map(|r| r.pid) == Some(pid) {
                map.remove(&id);
                let code = status.ok().and_then(|s| s.code());
                logbus::push(
                    &label,
                    "INFO",
                    format!("已卸载（挂载进程退出，退出码 {}）", code.unwrap_or(-1)),
                );
            }
        }
    });

    Ok(target)
}

fn target_kind(prefs: &MountPrefs) -> &'static str {
    #[cfg(windows)]
    {
        prefs.drive_type.label()
    }
    #[cfg(not(windows))]
    {
        let _ = prefs;
        "目录"
    }
}

/// 卸载指定挂载。
pub fn unmount(id: &str, label: &str) -> Result<(), String> {
    let running_info = running().lock().ok().and_then(|mut m| m.remove(id));
    let Some(info) = running_info else {
        return Err("该挂载当前没有运行".into());
    };
    #[cfg(windows)]
    {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/PID", &info.pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        let _ = cmd.status();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("kill")
            .args(["-TERM", &info.pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        std::thread::sleep(Duration::from_millis(600));
        let _ = Command::new("diskutil")
            .args(["unmount", "force", &info.target])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let _ = Command::new("kill")
            .args(["-TERM", &info.pid.to_string()])
            .status();
    }
    logbus::push(label, "INFO", format!("已卸载 {}", info.target));
    crate::transfers::mount_stopped(id);
    if let Ok(mut map) = stopping().lock() {
        map.insert(id.to_string(), std::time::Instant::now());
    }
    Ok(())
}

/// 仅结束挂载进程，不标记传输失败（供“继续上传”重新挂载时使用）。
/// 本地缓存中的脏文件会保留，重新挂载后 rclone 会继续上传。
pub fn stop_process_only(id: &str) -> Result<(), String> {
    let info = running()
        .lock()
        .ok()
        .and_then(|mut m| m.remove(id))
        .ok_or_else(|| "挂载没有在运行".to_string())?;
    #[cfg(windows)]
    {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/PID", &info.pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        let _ = cmd.status();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("kill")
            .args(["-TERM", &info.pid.to_string()])
            .status();
    }
    if let Ok(mut map) = stopping().lock() {
        map.insert(id.to_string(), std::time::Instant::now());
    }
    Ok(())
}

/// 打开挂载目标（资源管理器 / Finder）。
pub fn open_target(target: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        Command::new("explorer")
            .arg(target)
            .spawn()
            .map_err(|e| format!("无法打开 {target}：{e}"))?;
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(target)
            .spawn()
            .map_err(|e| format!("无法打开 {target}：{e}"))?;
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let _ = target;
    }
    Ok(())
}

/// 关闭应用前清理所有挂载进程。
pub fn unmount_all() {
    let ids: Vec<(String, u32)> = running()
        .lock()
        .ok()
        .map(|m| m.iter().map(|(k, r)| (k.clone(), r.pid)).collect())
        .unwrap_or_default();
    for (id, _pid) in ids {
        let _ = unmount(&id, "system");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_from_storage_and_subdir() {
        assert_eq!(make_label("素材归档", ""), "素材归档");
        assert_eq!(make_label("素材归档", "/archive/2025/"), "素材归档 · 2025");
    }

    #[test]
    fn drive_normalization() {
        assert_eq!(normalize_drive("x"), Some("X:".to_string()));
        assert_eq!(normalize_drive(" Z: "), Some("Z:".to_string()));
        assert_eq!(normalize_drive("1"), None);
    }

    #[test]
    fn tilde_expands_to_home() {
        let p = expand_tilde("~/CloudFile");
        assert!(p.is_absolute());
        assert!(p.ends_with("CloudFile"));
    }

    #[test]
    fn auto_mount_defaults_true_for_legacy_configs() {
        let legacy = r#"{"id":"a","storage_id":"s","path":"docs","label":"旧挂载"}"#;
        let spec: MountSpec = serde_json::from_str(legacy).unwrap();
        assert!(spec.auto_mount);

        let stopped =
            r#"{"id":"b","storage_id":"s","path":"docs","label":"手动卸载","auto_mount":false}"#;
        let spec: MountSpec = serde_json::from_str(stopped).unwrap();
        assert!(!spec.auto_mount);
    }
}
