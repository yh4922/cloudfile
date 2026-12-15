use serde::Deserialize;
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::time::Duration;

pub const REPO: &str = "yh4922/cloudfile";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Deserialize, Clone, Debug)]
pub struct ReleaseInfo {
    pub tag: String,
    pub version: String,
    pub notes: String,
    pub asset_name: String,
    pub asset_url: String,
    pub size: u64,
    pub published_at: String,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

pub fn asset_name() -> &'static str {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "cloudfile-windows-x64.zip"
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "cloudfile-macos-arm64.zip"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "cloudfile-macos-x64.zip"
    }
    #[cfg(not(any(
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64")
    )))]
    {
        "cloudfile-unknown.zip"
    }
}

pub fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .build();
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent("CloudFile-Updater")
        .tls_config(tls)
        .build()
        .into()
}

fn fetch_release(repo: &str) -> Result<GhRelease, String> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let mut resp = agent()
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("检查更新失败：{e}"))?;
    resp.body_mut()
        .read_json::<GhRelease>()
        .map_err(|e| format!("解析更新信息失败：{e}"))
}

/// 检查最新版本；如果比当前版本新则返回 Some。
pub fn check() -> Result<Option<ReleaseInfo>, String> {
    let release = fetch_release(REPO)?;
    let tag = release.tag_name.trim().trim_start_matches('v').to_string();
    let latest = semver::Version::parse(&tag).map_err(|e| format!("版本号无效：{e}"))?;
    let current = semver::Version::parse(CURRENT_VERSION).map_err(|e| e.to_string())?;
    if latest <= current {
        return Ok(None);
    }
    let wanted = asset_name();
    let asset = release
        .assets
        .iter()
        .find(|a| a.name == wanted)
        .or_else(|| release.assets.iter().find(|a| a.name.ends_with(".zip")))
        .ok_or_else(|| {
            format!(
                "版本 {} 还没有当前平台的安装包（{wanted}）",
                release.tag_name
            )
        })?;
    Ok(Some(ReleaseInfo {
        tag: release.tag_name.clone(),
        version: tag,
        notes: release.body.clone(),
        asset_name: asset.name.clone(),
        asset_url: asset.browser_download_url.clone(),
        size: asset.size,
        published_at: release.published_at.clone(),
    }))
}

/// macOS 上获取 FUSE-T 官方安装包下载地址。
pub fn fuse_t_pkg_url() -> Result<String, String> {
    let release = fetch_release("macos-fuse-t/fuse-t")?;
    release
        .assets
        .iter()
        .find(|a| a.name.ends_with(".pkg"))
        .map(|a| a.browser_download_url.clone())
        .ok_or_else(|| "未找到 FUSE-T 安装包".to_string())
}

fn updates_dir() -> Result<PathBuf, String> {
    let dir = crate::config::data_dir().join("updates");
    fs::create_dir_all(&dir).map_err(|e| format!("无法创建更新目录：{e}"))?;
    Ok(dir)
}

/// 下载新版本并替换当前可执行文件。返回暂存路径；重启后新版本生效。
pub fn download_and_stage(info: &ReleaseInfo) -> Result<String, String> {
    let dir = updates_dir()?;
    let zip_path = dir.join(&info.asset_name);
    let mut resp = agent()
        .get(&info.asset_url)
        .call()
        .map_err(|e| format!("下载更新失败：{e}"))?;
    let body = resp
        .body_mut()
        .read_to_vec()
        .map_err(|e| format!("下载更新失败：{e}"))?;
    fs::write(&zip_path, &body).map_err(|e| format!("保存更新包失败：{e}"))?;

    let mut archive = zip::ZipArchive::new(Cursor::new(body))
        .map_err(|e| format!("更新包不是有效的 zip：{e}"))?;
    let exe_bin = if cfg!(windows) {
        "cloudfile.exe"
    } else {
        "cloudfile"
    };
    let staged_dir = dir.join("staged");
    let _ = fs::remove_dir_all(&staged_dir);
    fs::create_dir_all(&staged_dir).map_err(|e| format!("创建暂存目录失败：{e}"))?;

    let mut staged_path: Option<PathBuf> = None;
    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .map_err(|e| format!("读取更新包失败：{e}"))?;
        if file.is_dir() {
            continue;
        }
        let name = file
            .name()
            .map_err(|e| format!("读取更新包失败：{e}"))?
            .to_string();
        let base = name.rsplit('/').next().unwrap_or(&name);
        if base == exe_bin {
            let out_path = staged_dir.join(exe_bin);
            let mut out =
                fs::File::create(&out_path).map_err(|e| format!("写入新版本失败：{e}"))?;
            std::io::copy(&mut file, &mut out).map_err(|e| format!("写入新版本失败：{e}"))?;
            staged_path = Some(out_path);
            break;
        }
    }
    let staged = staged_path.ok_or_else(|| format!("更新包内未找到 {exe_bin}"))?;
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&staged, fs::Permissions::from_mode(0o755));
    }
    let msg = format!("已下载 v{}，将在退出后替换，下次启动生效", info.version);
    self_replace::self_replace(&staged).map_err(|e| format!("替换程序失败：{e}"))?;
    // macOS：替换 .app 内的可执行文件会使原 ad-hoc 签名失效，这里重新做一次 ad-hoc 签名
    #[cfg(target_os = "macos")]
    {
        if let Ok(exe) = std::env::current_exe() {
            let is_in_bundle = exe
                .parent()
                .and_then(|p| p.file_name())
                .map(|n| n == "MacOS")
                .unwrap_or(false);
            if is_in_bundle {
                if let Some(bundle) = exe
                    .parent()
                    .and_then(|p| p.parent())
                    .and_then(|p| p.parent())
                {
                    let _ = std::process::Command::new("codesign")
                        .args(["--force", "--deep", "--sign", "-"])
                        .arg(bundle)
                        .status();
                }
            }
        }
    }
    Ok(msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_version_parses() {
        assert!(semver::Version::parse(CURRENT_VERSION).is_ok());
    }

    #[test]
    fn asset_name_is_zip() {
        assert!(asset_name().ends_with(".zip"));
    }
}
