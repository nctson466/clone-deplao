use std::collections::HashMap;
use std::path::PathBuf;

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::zalo::crypto::{DEFAULT_API_TYPE, DEFAULT_API_VERSION};

fn default_api_type() -> u32 {
    DEFAULT_API_TYPE
}

fn default_api_version() -> u32 {
    DEFAULT_API_VERSION
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedZaloSession {
    pub uid: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub imei: String,
    pub user_agent: String,
    pub cookie_header: String,
    pub secret_key_b64: String,
    pub ws_urls: Vec<String>,
    pub service_map: HashMap<String, Vec<String>>,
    pub ping_interval_ms: u64,
    #[serde(default = "default_api_type")]
    pub api_type: u32,
    #[serde(default = "default_api_version")]
    pub api_version: u32,
}

impl PersistedZaloSession {
    pub fn service_endpoint(&self, key: &str) -> Option<&str> {
        self.service_map
            .get(key)
            .and_then(|list| list.first())
            .map(String::as_str)
    }
}

pub fn app_data_dir() -> PathBuf {
    if let Some(proj) = ProjectDirs::from("vn", "deplao", "DepLao") {
        proj.data_local_dir().to_path_buf()
    } else {
        PathBuf::from(".deplao_data")
    }
}

pub fn sqlite_db_path() -> PathBuf {
    app_data_dir().join("zalo_live_v2.db")
}

/// Mỗi tài khoản Zalo (`uid`) sử dụng một tệp SQLite độc lập (`zalo_live_<uid>.db`)
/// để tuyệt đối không bao giờ trộn lẫn hội thoại/tin nhắn khi đăng xuất đổi tài khoản,
/// đồng thời khôi phục tức thì lịch sử đã lưu khi tài khoản cũ đăng nhập trở lại.
pub fn sqlite_db_path_for_uid(uid: &str) -> PathBuf {
    let clean: String = uid
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(48)
        .collect();
    let suffix = if clean.is_empty() {
        "default"
    } else {
        clean.as_str()
    };
    app_data_dir().join(format!("zalo_live_{suffix}.db"))
}

pub fn session_file_path() -> PathBuf {
    app_data_dir().join("zalo_session.json")
}

pub fn load_saved_session() -> Option<PersistedZaloSession> {
    let path = session_file_path();
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save_session(session: &PersistedZaloSession) -> std::io::Result<()> {
    let path = session_file_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(session).map_err(std::io::Error::other)?;
    std::fs::write(&path, json)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn clear_saved_session() {
    let _ = std::fs::remove_file(session_file_path());
}
