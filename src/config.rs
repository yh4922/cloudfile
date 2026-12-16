pub use crate::secrets::Secret;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

pub const APP_NAME: &str = "CloudFile";
pub const APP_QUALIFIER: &str = "com.yh4922";

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Protocol {
    S3,
    Sftp,
    WebDav,
}

impl Protocol {
    pub const ALL: [Protocol; 3] = [Protocol::S3, Protocol::Sftp, Protocol::WebDav];

    pub fn label(&self) -> &'static str {
        match self {
            Protocol::S3 => "S3 兼容",
            Protocol::Sftp => "SFTP",
            Protocol::WebDav => "WebDAV",
        }
    }

    pub fn badge(&self) -> &'static str {
        match self {
            Protocol::S3 => "S3",
            Protocol::Sftp => "SFTP",
            Protocol::WebDav => "WEBDAV",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct S3Config {
    pub endpoint: String,
    #[serde(default)]
    pub region: String,
    pub bucket: String,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub path_style: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SftpAuth {
    #[default]
    Password,
    KeyFile,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SftpConfig {
    pub host: String,
    #[serde(default = "default_sftp_port")]
    pub port: u16,
    pub user: String,
    #[serde(default)]
    pub auth: SftpAuth,
    #[serde(default)]
    pub key_file: String,
    #[serde(default)]
    pub remote_path: String,
}

fn default_sftp_port() -> u16 {
    22
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct WebDavConfig {
    pub url: String,
    #[serde(default)]
    pub remote_path: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "kind")]
pub enum ProtocolConfig {
    S3(S3Config),
    Sftp(SftpConfig),
    WebDav(WebDavConfig),
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum CacheMode {
    Off,
    Minimal,
    #[default]
    Full,
}

impl CacheMode {
    pub const ALL: [CacheMode; 3] = [CacheMode::Full, CacheMode::Minimal, CacheMode::Off];

    pub fn rclone_value(&self) -> &'static str {
        match self {
            CacheMode::Off => "off",
            CacheMode::Minimal => "minimal",
            CacheMode::Full => "full",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            CacheMode::Off => "直接上传",
            CacheMode::Minimal => "Minimal",
            CacheMode::Full => "Full",
        }
    }

    pub fn next(&self) -> Self {
        match self {
            CacheMode::Off => CacheMode::Minimal,
            CacheMode::Minimal => CacheMode::Full,
            CacheMode::Full => CacheMode::Off,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DriveType {
    #[default]
    Local,
    Network,
}

impl DriveType {
    pub fn label(&self) -> &'static str {
        match self {
            DriveType::Local => "本地盘",
            DriveType::Network => "网络驱动器",
        }
    }

    pub fn toggle(&self) -> Self {
        match self {
            DriveType::Local => DriveType::Network,
            DriveType::Network => DriveType::Local,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct MountPrefs {
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub cache_mode: CacheMode,
    #[serde(default)]
    pub drive_type: DriveType,
    /// Windows 盘符，例如 "X:"；留空则自动分配。
    #[serde(default)]
    pub win_drive: Option<String>,
    /// macOS 挂载路径；留空则使用设置中的根目录 + 连接名。
    #[serde(default)]
    pub mac_path: Option<String>,
}

impl Default for MountPrefs {
    fn default() -> Self {
        Self {
            read_only: false,
            cache_mode: CacheMode::Full,
            drive_type: DriveType::Local,
            win_drive: None,
            mac_path: None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Connection {
    pub id: String,
    pub name: String,
    pub protocol: Protocol,
    pub config: ProtocolConfig,
    #[serde(default)]
    pub mount: MountPrefs,
}

impl Connection {
    pub fn new(name: impl Into<String>, protocol: Protocol, config: ProtocolConfig) -> Self {
        Self {
            id: uuid::Uuid::new_v4().simple().to_string(),
            name: name.into(),
            protocol,
            config,
            mount: MountPrefs::default(),
        }
    }

    pub fn with_id(
        id: impl Into<String>,
        name: impl Into<String>,
        protocol: Protocol,
        config: ProtocolConfig,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            protocol,
            config,
            mount: MountPrefs::default(),
        }
    }

    /// 一行摘要，用于列表第二行。
    pub fn summary(&self) -> String {
        match &self.config {
            ProtocolConfig::S3(c) => {
                let prefix = c.prefix.trim_matches('/');
                if prefix.is_empty() {
                    format!("{} · 固定桶 {}", c.endpoint, c.bucket)
                } else {
                    format!("{} · {}/{}", c.endpoint, c.bucket, prefix)
                }
            }
            ProtocolConfig::Sftp(c) => {
                let path = if c.remote_path.is_empty() {
                    "~".to_string()
                } else {
                    c.remote_path.clone()
                };
                format!(
                    "{}@{}:{}/{}",
                    c.user,
                    c.host,
                    c.port,
                    path.trim_start_matches('/')
                )
            }
            ProtocolConfig::WebDav(c) => {
                let path = c.remote_path.trim_matches('/');
                if path.is_empty() {
                    c.url.clone()
                } else {
                    format!("{}/{}", c.url.trim_end_matches('/'), path)
                }
            }
        }
    }
}

fn default_mac_root() -> String {
    "~/CloudFile".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Settings {
    #[serde(default = "default_true")]
    pub auto_check_update: bool,
    #[serde(default)]
    pub default_read_only: bool,
    #[serde(default)]
    pub default_cache: CacheMode,
    #[serde(default)]
    pub default_drive_type: DriveType,
    #[serde(default = "default_mac_root")]
    pub mac_root: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto_check_update: true,
            default_read_only: false,
            default_cache: CacheMode::Full,
            default_drive_type: DriveType::Local,
            mac_root: default_mac_root(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct AppConfig {
    #[serde(default)]
    pub connections: Vec<Connection>,
    #[serde(default)]
    pub settings: Settings,
}

pub fn data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("CLOUDFILE_DATA_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    directories::BaseDirs::new()
        .map(|b| b.data_dir().join(APP_NAME))
        .unwrap_or_else(|| std::env::temp_dir().join(APP_NAME))
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

pub fn mounts_path() -> PathBuf {
    data_dir().join("mounts.json")
}

pub fn cache_dir() -> PathBuf {
    data_dir().join("cache")
}

pub fn rclone_conf_path() -> PathBuf {
    data_dir().join("rclone.conf")
}

pub fn ensure_data_dir() -> std::io::Result<PathBuf> {
    let dir = data_dir();
    fs::create_dir_all(&dir)?;
    fs::create_dir_all(cache_dir())?;
    // 空的 rclone.conf，避免 rclone 读取用户自己的配置。
    let conf = rclone_conf_path();
    if !conf.exists() {
        let _ = fs::write(&conf, "");
    }
    migrate_legacy_cache_modes(&dir);
    Ok(dir)
}

/// 一次性迁移：早期版本默认使用 rclone off（直接上传），复制可执行文件等随机写操作会失败。
/// 首次运行新版本时把已有的 Off 统一改为 Full；之后用户手动再选“直接上传”会保留。
fn migrate_legacy_cache_modes(dir: &std::path::Path) {
    let marker = dir.join("cache-mode-v2.migrated");
    if marker.exists() {
        return;
    }
    fn migrate_off(container: &mut serde_json::Value) -> bool {
        if container.get("cache_mode").and_then(|v| v.as_str()) == Some("Off") {
            container["cache_mode"] = serde_json::Value::String("Full".into());
            true
        } else {
            false
        }
    }

    // config.json：connections[].mount.cache_mode 与 settings.default_cache
    if let Ok(text) = fs::read_to_string(dir.join("config.json")) {
        if let Ok(mut value) =
            serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}'))
        {
            let mut changed = false;
            if let Some(connections) = value.get_mut("connections").and_then(|v| v.as_array_mut()) {
                for item in connections {
                    if let Some(mount) = item.get_mut("mount") {
                        changed |= migrate_off(mount);
                    }
                }
            }
            if let Some(settings) = value.get_mut("settings").and_then(|v| v.as_object_mut()) {
                if settings.get("default_cache").and_then(|v| v.as_str()) == Some("Off") {
                    settings.insert(
                        "default_cache".into(),
                        serde_json::Value::String("Full".into()),
                    );
                    changed = true;
                }
            }
            if changed {
                if let Ok(text) = serde_json::to_string_pretty(&value) {
                    let _ = fs::write(dir.join("config.json"), text);
                }
            }
        }
    }
    // mounts.json：[ { prefs: { cache_mode } } ]
    if let Ok(text) = fs::read_to_string(dir.join("mounts.json")) {
        if let Ok(mut value) =
            serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}'))
        {
            let mut changed = false;
            if let Some(items) = value.as_array_mut() {
                for item in items {
                    if let Some(prefs) = item.get_mut("prefs") {
                        changed |= migrate_off(prefs);
                    }
                }
            }
            if changed {
                if let Ok(text) = serde_json::to_string_pretty(&value) {
                    let _ = fs::write(dir.join("mounts.json"), text);
                }
            }
        }
    }
    let _ = fs::write(&marker, "1");
}

impl AppConfig {
    pub fn load() -> Self {
        let path = config_path();
        match fs::read_to_string(&path) {
            Ok(text) => {
                match serde_json::from_str::<AppConfig>(text.trim_start_matches('\u{feff}')) {
                    Ok(cfg) => cfg,
                    Err(err) => {
                        crate::logbus::push(
                            "system",
                            "WARN",
                            format!("配置文件解析失败，已使用默认配置：{err}"),
                        );
                        let _ = fs::rename(&path, path.with_extension("json.bak"));
                        Self::default()
                    }
                }
            }
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        ensure_data_dir().map_err(|e| format!("无法创建数据目录：{e}"))?;
        let path = config_path();
        let tmp = path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(&tmp, text).map_err(|e| format!("写入配置失败：{e}"))?;
        fs::rename(&tmp, &path).map_err(|e| format!("保存配置失败：{e}"))?;
        Ok(())
    }

    pub fn connection(&self, id: &str) -> Option<&Connection> {
        self.connections.iter().find(|c| c.id == id)
    }

    pub fn connection_mut(&mut self, id: &str) -> Option<&mut Connection> {
        self.connections.iter_mut().find(|c| c.id == id)
    }
}

/// 把连接名转换成安全的目录名 / 标识。
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for ch in name.trim().chars() {
        if ch.is_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else if ch == ' ' || ch == '.' {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "mount".to_string()
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_is_path_safe() {
        assert_eq!(slug("素材归档"), "素材归档");
        assert_eq!(slug("My Bucket / v1"), "My-Bucket--v1");
        assert_eq!(slug("   "), "mount");
    }

    #[test]
    fn s3_summary_shows_fixed_bucket() {
        let conn = Connection::new(
            "素材归档",
            Protocol::S3,
            ProtocolConfig::S3(S3Config {
                endpoint: "https://s3.example.com".into(),
                bucket: "studio-archive".into(),
                prefix: "archive/".into(),
                path_style: true,
                region: "auto".into(),
            }),
        );
        assert_eq!(
            conn.summary(),
            "https://s3.example.com · studio-archive/archive"
        );
    }

    #[test]
    fn config_roundtrip_json() {
        let cfg = AppConfig {
            connections: vec![Connection::new(
                "docs",
                Protocol::WebDav,
                ProtocolConfig::WebDav(WebDavConfig {
                    url: "https://dav.example.com/docs".into(),
                    remote_path: String::new(),
                }),
            )],
            settings: Settings::default(),
        };
        let text = serde_json::to_string(&cfg).unwrap();
        let back: AppConfig = serde_json::from_str(&text).unwrap();
        assert_eq!(back.connections.len(), 1);
        assert_eq!(back.connections[0].name, "docs");
        assert!(back.settings.auto_check_update);
    }
}
