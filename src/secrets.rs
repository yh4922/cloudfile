use serde::{Deserialize, Serialize};

const SERVICE: &str = "com.yh4922.cloudfile";

/// 一个连接的全部敏感字段，以 JSON 存入系统钥匙串（Windows 凭据管理器 / macOS 钥匙串）。
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Secret {
    #[serde(default)]
    pub access_key: String,
    #[serde(default)]
    pub secret_key: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub key_passphrase: String,
}

impl Secret {
    pub fn is_empty(&self) -> bool {
        self.access_key.is_empty()
            && self.secret_key.is_empty()
            && self.password.is_empty()
            && self.key_passphrase.is_empty()
    }
}

fn account(id: &str) -> String {
    format!("conn:{id}")
}

fn entry(id: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, &account(id)).map_err(|e| format!("无法访问系统钥匙串：{e}"))
}

pub fn store(id: &str, secret: &Secret) -> Result<(), String> {
    let entry = entry(id)?;
    if secret.is_empty() {
        let _ = entry.delete_credential();
        return Ok(());
    }
    let json = serde_json::to_string(secret).map_err(|e| e.to_string())?;
    entry
        .set_password(&json)
        .map_err(|e| format!("写入系统钥匙串失败：{e}"))
}

pub fn load(id: &str) -> Result<Secret, String> {
    let entry = entry(id)?;
    match entry.get_password() {
        Ok(json) => serde_json::from_str::<Secret>(&json)
            .map_err(|e| format!("钥匙串中的凭据格式无效：{e}")),
        Err(keyring::Error::NoEntry) => Ok(Secret::default()),
        Err(e) => Err(format!("读取系统钥匙串失败：{e}")),
    }
}

pub fn delete(id: &str) -> Result<(), String> {
    let entry = entry(id)?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("删除系统钥匙串凭据失败：{e}")),
    }
}
