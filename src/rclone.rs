use crate::config::{rclone_conf_path, Connection, ProtocolConfig, Secret};
use aes::cipher::{KeyIvInit, StreamCipher};
use base64::Engine;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn rclone_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("CLOUDFILE_RCLONE") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    let exe_name = if cfg!(windows) {
        "rclone.exe"
    } else {
        "rclone"
    };
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("resources").join("bin").join(exe_name));
            candidates.push(dir.join("bin").join(exe_name));
            if let Some(contents) = dir.parent() {
                // macOS .app 包：Contents/MacOS/cloudfile
                candidates.push(contents.join("Resources").join("bin").join(exe_name));
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("resources").join("bin").join(exe_name));
    }
    for c in candidates {
        if c.is_file() {
            return Some(c);
        }
    }
    // 最后在 PATH 中查找
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let p = dir.join(exe_name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

pub fn rclone_version() -> Option<String> {
    let exe = rclone_path()?;
    let mut cmd = Command::new(exe);
    cmd.arg("version")
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .next()
        .map(|l| l.trim().trim_start_matches("rclone").trim().to_string())
        .filter(|v| !v.is_empty())
}

fn remote_name(id: &str) -> String {
    let clean: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    format!("cf_{clean}")
}

/// rclone 对密码类配置值要求先做 obscure：AES-256-CTR(随机 16 字节 IV) → URL-safe Base64（无填充）。
/// 与 `rclone obscure` 完全兼容，解密由 rclone 在内存中完成。
pub fn obscure(value: &str) -> String {
    const KEY: [u8; 32] = [
        0x9c, 0x93, 0x5b, 0x48, 0x73, 0x0a, 0x55, 0x4d, 0x6b, 0xfd, 0x7c, 0x63, 0xc8, 0x86, 0xa9,
        0x2b, 0xd3, 0x90, 0x19, 0x8e, 0xb8, 0x12, 0x8a, 0xfb, 0xf4, 0xde, 0x16, 0x2b, 0x8b, 0x95,
        0xf6, 0x38,
    ];
    let mut iv = [0u8; 16];
    if getrandom::fill(&mut iv).is_err() {
        // 几乎不可能发生；退化为基于时间的 IV
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        iv.copy_from_slice(&now.to_le_bytes());
    }
    let mut data = value.as_bytes().to_vec();
    let mut cipher = ctr::Ctr128BE::<aes::Aes256>::new(&KEY.into(), &iv.into());
    cipher.apply_keystream(&mut data);
    let mut out = Vec::with_capacity(16 + data.len());
    out.extend_from_slice(&iv);
    out.extend_from_slice(&data);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(out)
}

/// 通过环境变量把连接配置交给 rclone，密钥不落盘。
pub fn apply_remote_env(cmd: &mut Command, conn: &Connection, secret: &Secret) {
    let name = remote_name(&conn.id).to_ascii_uppercase();
    cmd.env("RCLONE_CONFIG", rclone_conf_path());
    let mut set = |key: &str, value: &str| {
        cmd.env(format!("RCLONE_CONFIG_{name}_{key}"), value);
    };
    match &conn.config {
        ProtocolConfig::S3(c) => {
            set("TYPE", "s3");
            set("PROVIDER", "Other");
            set("ENV_AUTH", "false");
            set("ACCESS_KEY_ID", &secret.access_key);
            set("SECRET_ACCESS_KEY", &secret.secret_key);
            set("ENDPOINT", c.endpoint.trim());
            let region = c.region.trim();
            set("REGION", if region.is_empty() { "auto" } else { region });
            set(
                "FORCE_PATH_STYLE",
                if c.path_style { "true" } else { "false" },
            );
        }
        ProtocolConfig::Sftp(c) => {
            set("TYPE", "sftp");
            set("HOST", c.host.trim());
            set("USER", c.user.trim());
            set("PORT", &c.port.to_string());
            if c.auth == crate::config::SftpAuth::KeyFile {
                set("KEY_FILE", c.key_file.trim());
                if !secret.key_passphrase.is_empty() {
                    set("KEY_FILE_PASS", &obscure(&secret.key_passphrase));
                }
                if !secret.password.is_empty() {
                    set("PASS", &obscure(&secret.password));
                }
            } else {
                set("PASS", &obscure(&secret.password));
            }
        }
        ProtocolConfig::WebDav(c) => {
            set("TYPE", "webdav");
            set("URL", c.url.trim());
            set("VENDOR", "other");
            set("USER", &secret.access_key);
            set("PASS", &obscure(&secret.password));
        }
    }
}

pub fn join_remote(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|p| p.trim_matches('/'))
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

/// 连接根路径（不含远程名），例如 S3 固定桶：bucket/prefix
fn base_path(conn: &Connection) -> String {
    match &conn.config {
        ProtocolConfig::S3(c) => join_remote(&[&c.bucket, &c.prefix]),
        ProtocolConfig::Sftp(c) => c.remote_path.trim_matches('/').to_string(),
        ProtocolConfig::WebDav(c) => c.remote_path.trim_matches('/').to_string(),
    }
}

/// 规范化 SFTP 浏览路径：
/// - `~` / `~/x` 表示相对用户主目录
/// - `/x` 表示服务器绝对路径（“/”为服务器根）
pub fn normalize_sftp_path(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed == "~" || trimmed == "~/" {
        return "~".to_string();
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        let parts: Vec<&str> = rest
            .split('/')
            .filter(|s| !s.is_empty() && *s != ".")
            .collect();
        return if parts.is_empty() {
            "~".to_string()
        } else {
            format!("~/{}", parts.join("/"))
        };
    }
    let absolute = trimmed.starts_with('/');
    let parts: Vec<&str> = trimmed
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    if parts.is_empty() {
        return if absolute {
            "/".to_string()
        } else {
            "~".to_string()
        };
    }
    if absolute {
        format!("/{}", parts.join("/"))
    } else {
        format!("~/{}", parts.join("/"))
    }
}

/// 进入目录选择器时的起始位置。SFTP 从连接配置的远程路径开始（默认主目录）；
/// S3 固定桶与 WebDAV 从连接根开始。
pub fn initial_browse_path(conn: &Connection) -> String {
    match &conn.config {
        ProtocolConfig::Sftp(c) => normalize_sftp_path(&c.remote_path),
        _ => String::new(),
    }
}

/// 兼容旧挂载配置：把已保存的路径转换为浏览路径。
pub fn normalize_browse_path(conn: &Connection, sub: &str) -> String {
    if !matches!(conn.config, ProtocolConfig::Sftp(_)) {
        return sub.trim_matches('/').to_string();
    }
    if sub.starts_with('~') || sub.starts_with('/') {
        normalize_sftp_path(sub)
    } else if sub.is_empty() {
        initial_browse_path(conn)
    } else {
        join_browse_path(conn, &initial_browse_path(conn), sub)
    }
}

/// 在浏览路径下拼接一个子目录名。
pub fn join_browse_path(conn: &Connection, base: &str, name: &str) -> String {
    let name = name.trim_matches('/');
    if matches!(conn.config, ProtocolConfig::Sftp(_)) {
        let base = normalize_sftp_path(base);
        let joined = if base == "~" {
            format!("~/{name}")
        } else if base == "/" {
            format!("/{name}")
        } else {
            format!("{}/{name}", base.trim_end_matches('/'))
        };
        normalize_sftp_path(&joined)
    } else {
        join_remote(&[base, name])
    }
}

/// 上一层目录。SFTP 在主目录“~”时返回服务器根“/”，服务器根没有上一层。
pub fn browse_parent(conn: &Connection, sub: &str) -> Option<String> {
    if matches!(conn.config, ProtocolConfig::Sftp(_)) {
        let path = normalize_sftp_path(sub);
        if path == "/" {
            return None;
        }
        if path == "~" {
            return Some("/".to_string());
        }
        let (prefix, rest) = if let Some(rest) = path.strip_prefix("~/") {
            ("~", rest)
        } else {
            ("/", path.trim_start_matches('/'))
        };
        let mut parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
        parts.pop();
        if parts.is_empty() {
            Some(prefix.to_string())
        } else if prefix == "~" {
            Some(format!("~/{}", parts.join("/")))
        } else {
            Some(format!("/{}", parts.join("/")))
        }
    } else {
        let trimmed = sub.trim_matches('/');
        if trimmed.is_empty() {
            None
        } else {
            let mut parts: Vec<&str> = trimmed.split('/').filter(|s| !s.is_empty()).collect();
            parts.pop();
            Some(parts.join("/"))
        }
    }
}

/// 返回 `remote:path` 形式的 rclone 路径。
pub fn remote_spec(conn: &Connection, sub: &str) -> String {
    let name = remote_name(&conn.id);
    if matches!(conn.config, ProtocolConfig::Sftp(_)) {
        let path = if sub == "~" {
            String::new()
        } else if let Some(rest) = sub.strip_prefix("~/") {
            rest.to_string()
        } else if sub.starts_with('/') {
            // SFTP 以 / 开头表示服务器绝对路径，不能被裁剪
            sub.to_string()
        } else if sub.is_empty() {
            base_path(conn)
        } else {
            // 旧配置：相对 remote_path 的子路径
            join_remote(&[&base_path(conn), sub])
        };
        return format!("{name}:{path}");
    }
    let path = join_remote(&[&base_path(conn), sub]);
    format!("{name}:{path}")
}

/// 固定桶的根展示路径。
pub fn browse_root_label(conn: &Connection) -> String {
    match &conn.config {
        ProtocolConfig::S3(c) => c.bucket.clone(),
        _ => conn.name.clone(),
    }
}

fn command(conn: &Connection, secret: &Secret) -> Result<Command, String> {
    let exe = rclone_path().ok_or_else(|| {
        "未找到 rclone 引擎。请确认 resources/bin/rclone 已随应用打包，或将其加入 PATH。"
            .to_string()
    })?;
    let mut cmd = Command::new(exe);
    apply_remote_env(&mut cmd, conn, secret);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    Ok(cmd)
}

fn run_capture(mut cmd: Command) -> Result<String, String> {
    cmd.stdin(Stdio::null());
    let out = cmd.output().map_err(|e| format!("无法启动 rclone：{e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let msg = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("rclone 返回错误")
            .to_string();
        Err(msg)
    }
}

/// 列出某个目录下的子目录名（不含路径）。
pub fn list_dirs(conn: &Connection, secret: &Secret, sub: &str) -> Result<Vec<String>, String> {
    let mut cmd = command(conn, secret)?;
    cmd.arg("lsf")
        .arg("--dirs-only")
        .arg("--max-depth")
        .arg("1")
        .arg("--separator")
        .arg("/")
        .arg("--retries")
        .arg("1")
        .arg("--low-level-retries")
        .arg("1")
        .arg("--contimeout")
        .arg("8s")
        .arg("--timeout")
        .arg("15s")
        .arg(remote_spec(conn, sub));
    let out = run_capture(cmd)?;
    let mut dirs: Vec<String> = out
        .lines()
        .map(|l| l.trim().trim_end_matches('/').to_string())
        .filter(|l| !l.is_empty())
        .filter(|l| !l.contains('\u{0}'))
        .collect();
    sort_dir_names(&mut dirs);
    Ok(dirs)
}

/// 目录名排序：忽略大小写，同名前缀再按原始字符串稳定排序。
fn sort_dir_names(dirs: &mut Vec<String>) {
    dirs.sort_by(|a, b| {
        a.to_lowercase()
            .cmp(&b.to_lowercase())
            .then_with(|| a.cmp(b))
    });
    dirs.dedup();
}

/// 删除远端文件（用于取消上传时清理已经生成的部分文件或已上传文件）。
/// 文件不存在视为成功。
pub fn delete_file(conn: &Connection, secret: &Secret, sub: &str) -> Result<(), String> {
    let mut cmd = command(conn, secret)?;
    cmd.arg("deletefile")
        .arg("--retries")
        .arg("1")
        .arg("--low-level-retries")
        .arg("1")
        .arg(remote_spec(conn, sub));
    match run_capture(cmd) {
        Ok(_) => Ok(()),
        Err(e) => {
            let lower = e.to_lowercase();
            if lower.contains("not found")
                || lower.contains("no such file")
                || lower.contains("doesn't exist")
            {
                Ok(())
            } else {
                Err(e)
            }
        }
    }
}

/// 测试连接，返回耗时（毫秒）。
pub fn test_connection(conn: &Connection, secret: &Secret) -> Result<u128, String> {
    let mut cmd = command(conn, secret)?;
    let start_path = initial_browse_path(conn);
    cmd.arg("lsd")
        .arg("--max-depth")
        .arg("1")
        .arg("--retries")
        .arg("1")
        .arg("--low-level-retries")
        .arg("1")
        .arg("--contimeout")
        .arg("8s")
        .arg("--timeout")
        .arg("15s")
        .arg(remote_spec(conn, &start_path));
    let start = std::time::Instant::now();
    run_capture(cmd)?;
    Ok(start.elapsed().as_millis())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{S3Config, SftpAuth, SftpConfig, WebDavConfig};

    fn s3_conn() -> Connection {
        Connection::with_id(
            "abc123",
            "素材归档",
            crate::config::Protocol::S3,
            ProtocolConfig::S3(S3Config {
                endpoint: "https://s3.example.com".into(),
                region: "auto".into(),
                bucket: "studio-archive".into(),
                prefix: "archive/".into(),
                path_style: true,
            }),
        )
    }

    #[test]
    fn s3_remote_spec_joins_bucket_prefix_and_sub() {
        let c = s3_conn();
        assert_eq!(remote_spec(&c, ""), "cf_abc123:studio-archive/archive");
        assert_eq!(
            remote_spec(&c, "/2025/raw"),
            "cf_abc123:studio-archive/archive/2025/raw"
        );
    }

    #[test]
    fn env_vars_use_remote_name() {
        let c = s3_conn();
        let secret = Secret {
            access_key: "AK".into(),
            secret_key: "SK".into(),
            ..Default::default()
        };
        let mut cmd = Command::new("rclone");
        apply_remote_env(&mut cmd, &c, &secret);
        let envs: Vec<(String, String)> = cmd
            .get_envs()
            .filter_map(|(k, v)| {
                Some((
                    k.to_string_lossy().to_string(),
                    v?.to_string_lossy().to_string(),
                ))
            })
            .collect();
        assert!(envs
            .iter()
            .any(|(k, v)| k == "RCLONE_CONFIG_CF_ABC123_TYPE" && v == "s3"));
        assert!(envs
            .iter()
            .any(|(k, v)| k == "RCLONE_CONFIG_CF_ABC123_FORCE_PATH_STYLE" && v == "true"));
        assert!(envs
            .iter()
            .any(|(k, v)| k == "RCLONE_CONFIG_CF_ABC123_ACCESS_KEY_ID" && v == "AK"));
    }

    #[test]
    fn dir_names_sorted_case_insensitively() {
        let mut names = vec![
            "zeta".to_string(),
            "Beta".to_string(),
            "alpha".to_string(),
            ".ssh".to_string(),
            "Build".to_string(),
            "build".to_string(),
        ];
        sort_dir_names(&mut names);
        assert_eq!(
            names,
            vec![".ssh", "alpha", "Beta", "Build", "build", "zeta"]
        );
    }

    #[test]
    fn webdav_and_sftp_paths() {
        let w = Connection::with_id(
            "w1",
            "docs",
            crate::config::Protocol::WebDav,
            ProtocolConfig::WebDav(WebDavConfig {
                url: "https://dav.example.com".into(),
                remote_path: "/docs".into(),
            }),
        );
        assert_eq!(remote_spec(&w, "team"), "cf_w1:docs/team");

        let s = Connection::with_id(
            "s1",
            "box",
            crate::config::Protocol::Sftp,
            ProtocolConfig::Sftp(SftpConfig {
                host: "h".into(),
                port: 22,
                user: "u".into(),
                auth: SftpAuth::Password,
                key_file: String::new(),
                remote_path: "/var/releases".into(),
            }),
        );
        assert_eq!(initial_browse_path(&s), "/var/releases");
        assert_eq!(remote_spec(&s, "/var/releases"), "cf_s1:/var/releases");
        assert_eq!(
            remote_spec(&s, "/var/releases/v1"),
            "cf_s1:/var/releases/v1"
        );
        assert_eq!(remote_spec(&s, "~"), "cf_s1:");
        assert_eq!(remote_spec(&s, "~/docs"), "cf_s1:docs");
        assert_eq!(remote_spec(&s, "/"), "cf_s1:/".to_string());
        assert_eq!(remote_spec(&s, ""), "cf_s1:var/releases");
        assert_eq!(browse_parent(&s, "/var/releases"), Some("/var".into()));
        assert_eq!(browse_parent(&s, "/"), None);
        assert_eq!(browse_parent(&s, "~"), Some("/".into()));
        assert_eq!(browse_parent(&s, "~/docs"), Some("~".into()));
        assert_eq!(join_browse_path(&s, "~", "docs"), "~/docs");
        assert_eq!(join_browse_path(&s, "/", "home"), "/home");
        assert_eq!(join_browse_path(&s, "/home", "u"), "/home/u");

        let home = Connection::with_id(
            "s2",
            "box2",
            crate::config::Protocol::Sftp,
            ProtocolConfig::Sftp(SftpConfig {
                host: "h".into(),
                port: 22,
                user: "u".into(),
                auth: SftpAuth::Password,
                key_file: String::new(),
                remote_path: String::new(),
            }),
        );
        assert_eq!(initial_browse_path(&home), "~");
        assert_eq!(remote_spec(&home, "~"), "cf_s2:");
        assert_eq!(browse_parent(&home, "~"), Some("/".into()));
    }
}
