use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use deplao_core::{
    AuthState, BackendEvent, GroupMember, GroupRole, MentionSpan, QuotedMessage, StickerItem,
    ThreadKind, ThreadSummary, ZaloReaction,
};
use reqwest::header::{ACCEPT, CONTENT_TYPE, COOKIE, HeaderMap, HeaderValue, ORIGIN, REFERER, SET_COOKIE, USER_AGENT};
use reqwest::redirect::Policy;
use serde_json::{Value, json};
use thiserror::Error;
use tokio::sync::mpsc;

use crate::zalo::crypto::{
    DEFAULT_API_TYPE, DEFAULT_API_VERSION, DEFAULT_USER_AGENT, ParamsEncryptor, ZaloCryptoError,
    decode_zalo_aes, encode_zalo_aes, generate_zalo_imei, get_sign_key,
};
use crate::zalo::session::PersistedZaloSession;

#[derive(Debug, Error)]
pub enum ZaloClientError {
    #[error("Lỗi kết nối HTTP: {0}")]
    Http(#[from] reqwest::Error),
    #[error("Lỗi mã hóa giao thức: {0}")]
    Crypto(#[from] ZaloCryptoError),
    #[error("Lỗi dữ liệu JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Máy chủ Zalo trả lỗi ({code}): {message}")]
    Api { code: i64, message: String },
    #[error("{0}")]
    Protocol(String),
}

/// Kho Cookie chia sẻ liên miền giữa `id.zalo.me`, `jr.chat.zalo.me` và `*.chat.zalo.me`.
#[derive(Debug, Default, Clone)]
pub struct SharedCookieVault {
    cookies: Arc<Mutex<BTreeMap<String, String>>>,
}

impl SharedCookieVault {
    pub fn from_cookie_header(raw: &str) -> Self {
        let vault = Self::default();
        vault.ingest_cookie_header_str(raw);
        vault
    }

    pub fn ingest_cookie_header_str(&self, raw: &str) {
        if let Ok(mut map) = self.cookies.lock() {
            for part in raw.split(';') {
                if let Some((k, v)) = part.trim().split_once('=') {
                    let key = k.trim();
                    let val = v.trim();
                    if !key.is_empty() {
                        map.insert(key.to_string(), val.to_string());
                    }
                }
            }
        }
    }

    pub fn capture_response_headers(&self, headers: &HeaderMap) {
        if let Ok(mut map) = self.cookies.lock() {
            for val in headers.get_all(SET_COOKIE) {
                if let Ok(s) = val.to_str()
                    && let Some(first_pair) = s.split(';').next()
                    && let Some((k, v)) = first_pair.trim().split_once('=')
                {
                    let key = k.trim();
                    if !key.is_empty() {
                        map.insert(key.to_string(), v.trim().to_string());
                    }
                }
            }
        }
    }

    pub fn serialize_cookie_header(&self) -> String {
        if let Ok(map) = self.cookies.lock() {
            map.iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("; ")
        } else {
            String::new()
        }
    }
}

pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::from_secs(0))
        .as_millis() as u64
}

pub struct ZaloWebClient {
    http: reqwest::Client,
    vault: SharedCookieVault,
    user_agent: String,
}

impl ZaloWebClient {
    pub fn new(vault: SharedCookieVault, user_agent: impl Into<String>) -> Result<Self, ZaloClientError> {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let ua = user_agent.into();
        let http = reqwest::Client::builder()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(35))
            .build()?;

        Ok(Self {
            http,
            vault,
            user_agent: ua,
        })
    }

    fn base_headers(&self, referer: &str, origin: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(
            ACCEPT,
            HeaderValue::from_static("application/json, text/plain, */*"),
        );
        h.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/x-www-form-urlencoded"),
        );
        if let Ok(v) = HeaderValue::from_str(origin) {
            h.insert(ORIGIN, v);
        }
        if let Ok(v) = HeaderValue::from_str(referer) {
            h.insert(REFERER, v);
        }
        if let Ok(v) = HeaderValue::from_str(&self.user_agent) {
            h.insert(USER_AGENT, v);
        }
        let cookie_str = self.vault.serialize_cookie_header();
        if !cookie_str.is_empty()
            && let Ok(v) = HeaderValue::from_str(&cookie_str)
        {
            h.insert(COOKIE, v);
        }
        h
    }

    /// Thực hiện trọn vẹn luồng Đăng nhập QR Code chuẩn Zalo Web (`id.zalo.me` -> `chat.zalo.me`).
    pub async fn run_qr_login_flow(
        &self,
        evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    ) -> Result<PersistedZaloSession, ZaloClientError> {
        let login_referer = "https://id.zalo.me/account?continue=https%3A%2F%2Fchat.zalo.me%2F";

        // Bước 1: Tải trang đăng nhập để lấy login_version và cookie khởi tạo
        let page_resp = self
            .http
            .get(login_referer)
            .headers(self.base_headers("https://chat.zalo.me/", "https://id.zalo.me"))
            .send()
            .await?;
        self.vault.capture_response_headers(page_resp.headers());
        let html = page_resp.text().await.unwrap_or_default();
        let login_ver = extract_zlogin_version(&html).unwrap_or_else(|| "2.23.0".to_string());

        // Bước 2: Khởi tạo logininfo
        let info_resp = self
            .http
            .post("https://id.zalo.me/account/logininfo")
            .headers(self.base_headers(login_referer, "https://id.zalo.me"))
            .body(format!(
                "continue=https%3A%2F%2Fchat.zalo.me%2F&v={login_ver}"
            ))
            .send()
            .await?;
        self.vault.capture_response_headers(info_resp.headers());

        // Bước 3: Yêu cầu sinh mã QR
        let qr_resp = self
            .http
            .post("https://id.zalo.me/account/authen/qr/generate")
            .headers(self.base_headers(login_referer, "https://id.zalo.me"))
            .body(format!(
                "cliGenQR=0&continue=https%3A%2F%2Fchat.zalo.me%2F&v={login_ver}"
            ))
            .send()
            .await?;
        self.vault.capture_response_headers(qr_resp.headers());
        let qr_json: Value = qr_resp.json().await?;

        let mut qr_code_id = qr_json["data"]["code"]
            .as_str()
            .ok_or_else(|| {
                ZaloClientError::Protocol("Không nhận được mã QR từ id.zalo.me".into())
            })?
            .to_string();

        let qr_png_bytes = decode_data_uri_png(qr_json["data"]["image"].as_str().unwrap_or(""));

        let _ = evt_tx.send(BackendEvent::AuthStateChanged(AuthState::QrReady {
            qr_payload: format!("https://zalo.me/qr/login/{qr_code_id}"),
            qr_image_png: qr_png_bytes,
            remaining_secs: 100,
        }));

        // Bước 4: Long-polling chờ điện thoại quét mã QR
        let mut scanned_display_name = String::from("Người dùng Zalo");
        let mut scanned_avatar: Option<String> = None;

        for _attempt in 0..12 {
            let scan_resp = self
                .http
                .post("https://id.zalo.me/account/authen/qr/waiting-scan")
                .headers(self.base_headers(login_referer, "https://id.zalo.me"))
                .body(format!(
                    "code={qr_code_id}&continue=https%3A%2F%2Fchat.zalo.me%2F&v={login_ver}"
                ))
                .send()
                .await;

            let Ok(resp) = scan_resp else {
                continue;
            };
            self.vault.capture_response_headers(resp.headers());
            if matches!(resp.status().as_u16(), 502 | 504) {
                continue;
            }
            let body: Value = resp.json().await.unwrap_or(Value::Null);
            let err_code = body["error_code"].as_i64().unwrap_or(-1);
            if err_code == 8 {
                continue;
            }
            if body["data"]["status"].as_i64() == Some(4)
                && let Some(new_code) = body["data"]["code"].as_str()
            {
                qr_code_id = new_code.to_string();
                let next_png =
                    decode_data_uri_png(body["data"]["image"].as_str().unwrap_or(""));
                let _ = evt_tx.send(BackendEvent::AuthStateChanged(AuthState::QrReady {
                    qr_payload: format!("https://zalo.me/qr/login/{qr_code_id}"),
                    qr_image_png: next_png,
                    remaining_secs: 100,
                }));
                continue;
            }
            if !body["data"].is_null() {
                scanned_display_name = body["data"]["display_name"]
                    .as_str()
                    .unwrap_or("Tài khoản Zalo")
                    .to_string();
                scanned_avatar = body["data"]["avatar"].as_str().map(str::to_owned);
                let _ = evt_tx.send(BackendEvent::AuthStateChanged(AuthState::QrScanned {
                    scanner_name: scanned_display_name.clone(),
                    avatar_url: scanned_avatar.clone(),
                }));
                break;
            }
        }

        // Bước 5: Long-polling chờ người dùng bấm "Xác nhận" trên điện thoại
        let mut confirm_url = String::from(
            "https://id.zalo.me/account/checksession?continue=https%3A%2F%2Fchat.zalo.me%2Findex.html",
        );
        let mut confirmed = false;

        for _attempt in 0..12 {
            let conf_resp = self
                .http
                .post("https://id.zalo.me/account/authen/qr/waiting-confirm")
                .headers(self.base_headers(login_referer, "https://id.zalo.me"))
                .body(format!(
                    "code={qr_code_id}&continue=https%3A%2F%2Fchat.zalo.me%2F&v={login_ver}"
                ))
                .send()
                .await;

            let Ok(resp) = conf_resp else {
                continue;
            };
            self.vault.capture_response_headers(resp.headers());
            if matches!(resp.status().as_u16(), 502 | 504) {
                continue;
            }
            let body: Value = resp.json().await.unwrap_or(Value::Null);
            let err_code = body["error_code"].as_i64().unwrap_or(-1);
            if err_code == 8 {
                continue;
            }
            if err_code == -13 {
                return Err(ZaloClientError::Protocol(
                    "Bạn đã từ chối đăng nhập trên điện thoại".into(),
                ));
            }
            if err_code == -14 {
                return Err(ZaloClientError::Protocol("Mã QR đã hết hạn".into()));
            }
            if err_code == 0 {
                if let Some(u) = body["data"]["url"].as_str() {
                    confirm_url = u.to_string();
                }
                confirmed = true;
                break;
            }
        }

        if !confirmed {
            return Err(ZaloClientError::Protocol(
                "Hết thời gian chờ xác nhận mã QR".into(),
            ));
        }

        // Bước 6: Đi theo chuỗi 302 redirect của checksession để thu thập zpw_sek & zpsid
        let mut next_hop = confirm_url;
        for _hop in 0..8 {
            let hop_resp = self
                .http
                .get(&next_hop)
                .headers(self.base_headers("https://id.zalo.me/", "https://id.zalo.me"))
                .send()
                .await?;
            self.vault.capture_response_headers(hop_resp.headers());
            if hop_resp.status().is_redirection()
                && let Some(loc) = hop_resp
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
            {
                next_hop = if loc.starts_with("http") {
                    loc.to_string()
                } else {
                    format!("https://chat.zalo.me{loc}")
                };
            } else {
                break;
            }
        }

        // Bước 7: Lấy thông tin người dùng & gọi getLoginInfo nhận khóa giải mã zpw_enk
        let imei = generate_zalo_imei(&self.user_agent);
        self.bootstrap_session(&imei, Some(scanned_display_name), scanned_avatar, None)
            .await
    }

    /// Khởi tạo phiên từ Cookie hiện có + IMEI (lấy `zpw_enk`, `zpw_ws`, `zpw_service_map_v3`).
    pub async fn bootstrap_session(
        &self,
        imei: &str,
        fallback_name: Option<String>,
        fallback_avatar: Option<String>,
        explicit_enk: Option<String>,
    ) -> Result<PersistedZaloSession, ZaloClientError> {
        let now_ms = now_unix_ms();
        let enc = ParamsEncryptor::new(DEFAULT_API_TYPE, imei, now_ms)?;

        let inner_payload = json!({
            "computer_name": "Web",
            "imei": imei,
            "language": "vi",
            "ts": now_ms,
        })
        .to_string();

        let encrypted_params = enc.encrypt_login_params(&inner_payload)?;

        let mut sign_map = BTreeMap::new();
        sign_map.insert("zcid".into(), enc.zcid.clone());
        sign_map.insert("zcid_ext".into(), enc.zcid_ext.clone());
        sign_map.insert("enc_ver".into(), enc.enc_ver.to_string());
        sign_map.insert("params".into(), encrypted_params.clone());
        sign_map.insert("type".into(), DEFAULT_API_TYPE.to_string());
        sign_map.insert("client_version".into(), DEFAULT_API_VERSION.to_string());

        let signkey = get_sign_key("getlogininfo", &sign_map);

        let mut url = url::Url::parse("https://wpa.chat.zalo.me/api/login/getLoginInfo")
            .expect("URL hợp lệ");
        {
            let mut qp = url.query_pairs_mut();
            for (k, v) in &sign_map {
                qp.append_pair(k, v);
            }
            qp.append_pair("signkey", &signkey);
            qp.append_pair("nretry", "0");
            qp.append_pair("zpw_ver", &DEFAULT_API_VERSION.to_string());
            qp.append_pair("zpw_type", &DEFAULT_API_TYPE.to_string());
        }

        let resp = self
            .http
            .get(url)
            .headers(self.base_headers("https://chat.zalo.me/", "https://chat.zalo.me"))
            .send()
            .await?;
        self.vault.capture_response_headers(resp.headers());
        let outer: Value = resp.json().await?;

        let err_code = outer["error_code"].as_i64().unwrap_or(-1);
        if err_code != 0 {
            return Err(ZaloClientError::Api {
                code: err_code,
                message: outer["error_message"]
                    .as_str()
                    .unwrap_or("Không thể lấy thông tin phiên")
                    .to_string(),
            });
        }

        let encrypted_resp_str = outer["data"].as_str().unwrap_or("");
        let decrypted_text = enc.decrypt_login_response(encrypted_resp_str)?;
        let decoded_json: Value = serde_json::from_str(&decrypted_text)?;
        let login_data = &decoded_json["data"];

        let uid = login_data["uid"]
            .as_str()
            .unwrap_or("zalo-user")
            .to_string();
        let secret_key_b64 = explicit_enk
            .filter(|s| !s.trim().is_empty())
            .or_else(|| login_data["zpw_enk"].as_str().map(str::to_owned))
            .ok_or_else(|| ZaloClientError::Protocol("Thiếu khóa giải mã zpw_enk".into()))?;

        let ws_urls: Vec<String> = login_data["zpw_ws"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();

        let service_map: HashMap<String, Vec<String>> =
            serde_json::from_value(login_data["zpw_service_map_v3"].clone()).unwrap_or_default();

        // Lấy thêm ping_interval từ getServerInfo
        let ping_interval_ms = self.fetch_ping_interval(imei).await.unwrap_or(30_000);

        Ok(PersistedZaloSession {
            uid,
            display_name: fallback_name.unwrap_or_else(|| "Tài khoản Zalo".to_string()),
            avatar_url: fallback_avatar,
            imei: imei.to_string(),
            user_agent: self.user_agent.clone(),
            cookie_header: self.vault.serialize_cookie_header(),
            secret_key_b64,
            ws_urls,
            service_map,
            ping_interval_ms,
        })
    }

    async fn fetch_ping_interval(&self, imei: &str) -> Option<u64> {
        let mut sign_map = BTreeMap::new();
        sign_map.insert("imei".into(), imei.to_string());
        sign_map.insert("type".into(), DEFAULT_API_TYPE.to_string());
        sign_map.insert("client_version".into(), DEFAULT_API_VERSION.to_string());
        sign_map.insert("computer_name".into(), "Web".into());
        sign_map.insert("sp_mtn".into(), "-1".into());
        sign_map.insert("bkt".into(), "-1".into());
        sign_map.insert("floatMenuPos".into(), "null".into());
        let signkey = get_sign_key("getserverinfo", &sign_map);

        let mut url = url::Url::parse("https://wpa.chat.zalo.me/api/login/getServerInfo").ok()?;
        {
            let mut qp = url.query_pairs_mut();
            for (k, v) in &sign_map {
                qp.append_pair(k, v);
            }
            qp.append_pair("signkey", &signkey);
        }

        let resp = self
            .http
            .get(url)
            .headers(self.base_headers("https://chat.zalo.me/", "https://chat.zalo.me"))
            .send()
            .await
            .ok()?;
        let body: Value = resp.json().await.ok()?;
        let settings = body["data"]
            .get("setttings")
            .or_else(|| body["data"].get("settings"))?;
        settings["features"]["socket"]["ping_interval"].as_u64()
    }

    /// Tải danh sách bạn bè & nhóm thật từ Zalo Web.
    pub async fn fetch_threads_from_zalo(
        &self,
        session: &PersistedZaloSession,
    ) -> Result<Vec<ThreadSummary>, ZaloClientError> {
        let mut threads = Vec::new();
        let now_ms = now_unix_ms() as i64;

        // 1. Lấy danh sách Nhóm
        if let (Some(poll_host), Some(group_host)) = (
            session.service_endpoint("group_poll"),
            session.service_endpoint("group"),
        ) {
            let lg_url = format!(
                "{poll_host}/api/group/getlg/v4?zpw_ver={DEFAULT_API_VERSION}&zpw_type={DEFAULT_API_TYPE}"
            );
            if let Ok(lg_val) = self.call_encrypted_get(session, &lg_url).await
                && let Some(grid_map) = lg_val["gridVerMap"].as_object()
            {
                let mut zero_ver = serde_json::Map::new();
                for gid in grid_map.keys().take(40) {
                    zero_ver.insert(gid.clone(), json!(0));
                }
                if !zero_ver.is_empty() {
                    let mg_url = format!(
                        "{group_host}/api/group/getmg-v2?zpw_ver={DEFAULT_API_VERSION}&zpw_type={DEFAULT_API_TYPE}"
                    );
                    let payload = json!({
                        "gridVerMap": Value::Object(zero_ver).to_string()
                    });
                    if let Ok(mg_val) = self.call_encrypted_post_form(session, &mg_url, &payload).await
                        && let Some(info_map) = mg_val["gridInfoMap"].as_object()
                    {
                        for (gid, ginfo) in info_map {
                            let name = ginfo["name"].as_str().unwrap_or("Nhóm Zalo").to_string();
                            let creator_id = ginfo["creatorId"].as_str().unwrap_or("");
                            let admin_ids: Vec<&str> = ginfo["adminIds"]
                                .as_array()
                                .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
                                .unwrap_or_default();

                            let members: Vec<GroupMember> = ginfo["currentMems"]
                                .as_array()
                                .map(|arr| {
                                    arr.iter()
                                        .map(|m| {
                                            let mid = m["id"].as_str().unwrap_or("").to_string();
                                            let role = if mid == creator_id {
                                                GroupRole::Owner
                                            } else if admin_ids.contains(&mid.as_str()) {
                                                GroupRole::Deputy
                                            } else {
                                                GroupRole::Member
                                            };
                                            GroupMember {
                                                id: mid,
                                                display_name: m["dName"]
                                                    .as_str()
                                                    .unwrap_or("Thành viên")
                                                    .to_string(),
                                                role,
                                                is_online: true,
                                                avatar_color: 0x2563EB,
                                            }
                                        })
                                        .collect()
                                })
                                .unwrap_or_default();

                            let my_role = if session.uid == creator_id {
                                GroupRole::Owner
                            } else if admin_ids.contains(&session.uid.as_str()) {
                                GroupRole::Deputy
                            } else {
                                GroupRole::Member
                            };

                            threads.push(ThreadSummary {
                                id: gid.clone(),
                                name,
                                avatar_color: 0x2563EB,
                                avatar_url: ginfo["avt"].as_str().map(str::to_owned),
                                kind: ThreadKind::Group {
                                    members,
                                    my_role,
                                    topic: ginfo["desc"].as_str().map(str::to_owned),
                                },
                                last_message_preview: "Nhóm trò chuyện Zalo".into(),
                                last_time_label: "Trực tuyến".into(),
                                last_timestamp_ms: now_ms,
                                unread_count: 0,
                                is_pinned: false,
                                is_muted: false,
                                typing_users: Vec::new(),
                                pinned_messages: Vec::new(),
                            });
                        }
                    }
                }
            }
        }

        // 2. Lấy danh sách Bạn bè
        if let Some(profile_host) = session.service_endpoint("profile") {
            let p = json!({
                "incInvalid": 1,
                "page": 1,
                "count": 200,
                "avatar_size": 120,
                "actiontime": 0,
                "imei": session.imei,
            });
            let enc_p = encode_zalo_aes(&session.secret_key_b64, &p.to_string())?;
            let mut url = url::Url::parse(&format!("{profile_host}/api/social/friend/getfriends"))
                .map_err(|e| ZaloClientError::Protocol(e.to_string()))?;
            url.query_pairs_mut()
                .append_pair("zpw_ver", &DEFAULT_API_VERSION.to_string())
                .append_pair("zpw_type", &DEFAULT_API_TYPE.to_string())
                .append_pair("params", &enc_p);

            if let Ok(fr_val) = self.call_encrypted_get(session, url.as_str()).await
                && let Some(arr) = fr_val.as_array()
            {
                for fr in arr.iter().take(60) {
                    let uid = fr["userId"].as_str().unwrap_or("").to_string();
                    if uid.is_empty() {
                        continue;
                    }
                    let dname = fr["displayName"]
                        .as_str()
                        .or_else(|| fr["zaloName"].as_str())
                        .unwrap_or("Bạn bè Zalo")
                        .to_string();
                    threads.push(ThreadSummary {
                        id: uid.clone(),
                        name: dname,
                        avatar_color: 0x10B981,
                        avatar_url: fr["avatar"].as_str().map(str::to_owned),
                        kind: ThreadKind::Direct {
                            peer_id: uid,
                            is_online: true,
                            last_seen_label: "Bạn bè Zalo".into(),
                        },
                        last_message_preview: fr["status"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .unwrap_or("Nhấn để bắt đầu trò chuyện")
                            .to_string(),
                        last_time_label: "".into(),
                        last_timestamp_ms: now_ms - 10_000,
                        unread_count: 0,
                        is_pinned: false,
                        is_muted: false,
                        typing_users: Vec::new(),
                        pinned_messages: Vec::new(),
                    });
                }
            }
        }

        Ok(threads)
    }

    /// Gửi tin nhắn văn bản (tự định tuyến 1-1 / Nhóm / Reply Quote / `@mention`).
    pub async fn send_text_message(
        &self,
        session: &PersistedZaloSession,
        thread_id: &str,
        is_group: bool,
        text: &str,
        mentions: &[MentionSpan],
        quote: Option<&QuotedMessage>,
    ) -> Result<String, ZaloClientError> {
        let client_id = now_unix_ms();

        let (endpoint_url, payload) = if is_group {
            let group_host = session
                .service_endpoint("group")
                .ok_or_else(|| ZaloClientError::Protocol("Thiếu service endpoint group".into()))?;

            let mention_info = if !mentions.is_empty() {
                let arr: Vec<Value> = mentions
                    .iter()
                    .map(|m| {
                        let uid = if m.uid == "all" { "-1" } else { m.uid.as_str() };
                        let mtype = i32::from(uid == "-1");
                        json!({
                            "pos": m.offset,
                            "uid": uid,
                            "len": m.len,
                            "type": mtype,
                        })
                    })
                    .collect();
                Some(Value::Array(arr).to_string())
            } else {
                None
            };

            if let Some(q) = quote {
                let mut obj = json!({
                    "grid": thread_id,
                    "message": text,
                    "clientId": client_id,
                    "visibility": 0,
                    "ttl": 0,
                    "qmsgOwner": q.sender_id,
                    "qmsgId": q.msg_id,
                    "qmsgCliId": q.msg_id,
                    "qmsgType": 1,
                    "qmsgTs": client_id.to_string(),
                    "qmsg": q.snippet,
                    "qmsgTTL": 0,
                });
                if let Some(mi) = mention_info {
                    obj["mentionInfo"] = Value::String(mi);
                }
                (
                    format!(
                        "{group_host}/api/group/quote?nretry=0&zpw_ver={DEFAULT_API_VERSION}&zpw_type={DEFAULT_API_TYPE}"
                    ),
                    obj,
                )
            } else if let Some(mi) = mention_info {
                (
                    format!(
                        "{group_host}/api/group/mention?nretry=0&zpw_ver={DEFAULT_API_VERSION}&zpw_type={DEFAULT_API_TYPE}"
                    ),
                    json!({
                        "grid": thread_id,
                        "message": text,
                        "clientId": client_id,
                        "visibility": 0,
                        "ttl": 0,
                        "mentionInfo": mi,
                    }),
                )
            } else {
                (
                    format!(
                        "{group_host}/api/group/sendmsg?nretry=0&zpw_ver={DEFAULT_API_VERSION}&zpw_type={DEFAULT_API_TYPE}"
                    ),
                    json!({
                        "grid": thread_id,
                        "message": text,
                        "clientId": client_id,
                        "visibility": 0,
                        "ttl": 0,
                    }),
                )
            }
        } else {
            let chat_host = session
                .service_endpoint("chat")
                .ok_or_else(|| ZaloClientError::Protocol("Thiếu service endpoint chat".into()))?;
            if let Some(q) = quote {
                (
                    format!(
                        "{chat_host}/api/message/quote?nretry=0&zpw_ver={DEFAULT_API_VERSION}&zpw_type={DEFAULT_API_TYPE}"
                    ),
                    json!({
                        "toid": thread_id,
                        "message": text,
                        "clientId": client_id,
                        "imei": session.imei,
                        "ttl": 0,
                        "qmsgOwner": q.sender_id,
                        "qmsgId": q.msg_id,
                        "qmsgCliId": q.msg_id,
                        "qmsgType": 1,
                        "qmsgTs": client_id.to_string(),
                        "qmsg": q.snippet,
                        "qmsgTTL": 0,
                    }),
                )
            } else {
                (
                    format!(
                        "{chat_host}/api/message/sms?nretry=0&zpw_ver={DEFAULT_API_VERSION}&zpw_type={DEFAULT_API_TYPE}"
                    ),
                    json!({
                        "toid": thread_id,
                        "message": text,
                        "clientId": client_id,
                        "imei": session.imei,
                        "ttl": 0,
                    }),
                )
            }
        };

        let data = self
            .call_encrypted_post_form(session, &endpoint_url, &payload)
            .await?;
        let msg_id = data["msgId"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| data["msgId"].as_u64().map(|n| n.to_string()))
            .unwrap_or_else(|| client_id.to_string());
        Ok(msg_id)
    }

    /// Gửi biểu tượng cảm xúc (Reaction) chuẩn giao thức Zalo Web.
    pub async fn send_reaction(
        &self,
        session: &PersistedZaloSession,
        thread_id: &str,
        is_group: bool,
        msg_id: &str,
        reaction: ZaloReaction,
    ) -> Result<(), ZaloClientError> {
        let host = session
            .service_endpoint("reaction")
            .ok_or_else(|| ZaloClientError::Protocol("Thiếu service endpoint reaction".into()))?;

        let (r_icon, r_type) = match reaction {
            ZaloReaction::Heart => ("/-heart", 5),
            ZaloReaction::Like => ("/-strong", 3),
            ZaloReaction::Haha => (":>", 0),
            ZaloReaction::Wow => (":o", 32),
            ZaloReaction::Sad => (":-((", 2),
            ZaloReaction::Angry => (":-h", 20),
        };

        let numeric_id = msg_id.parse::<i64>().unwrap_or(0);
        let inner_msg = json!({
            "rMsg": [{
                "gMsgID": numeric_id,
                "cMsgID": numeric_id,
                "msgType": 1
            }],
            "rIcon": r_icon,
            "rType": r_type,
            "source": 6
        })
        .to_string();

        let client_id = now_unix_ms();
        let (url, payload) = if is_group {
            (
                format!(
                    "{host}/api/group/reaction?zpw_ver={DEFAULT_API_VERSION}&zpw_type={DEFAULT_API_TYPE}"
                ),
                json!({
                    "react_list": [{ "message": inner_msg, "clientId": client_id }],
                    "grid": thread_id,
                    "imei": session.imei,
                }),
            )
        } else {
            (
                format!(
                    "{host}/api/message/reaction?zpw_ver={DEFAULT_API_VERSION}&zpw_type={DEFAULT_API_TYPE}"
                ),
                json!({
                    "react_list": [{ "message": inner_msg, "clientId": client_id }],
                    "toid": thread_id,
                }),
            )
        };

        let _ = self.call_encrypted_post_form(session, &url, &payload).await?;
        Ok(())
    }

    /// Gửi nhãn dán Sticker trên giao thức Zalo Web.
    pub async fn send_sticker(
        &self,
        session: &PersistedZaloSession,
        thread_id: &str,
        is_group: bool,
        sticker: &StickerItem,
    ) -> Result<String, ZaloClientError> {
        let client_id = now_unix_ms();
        let (url, payload) = if is_group {
            let host = session
                .service_endpoint("group")
                .ok_or_else(|| ZaloClientError::Protocol("Thiếu service endpoint group".into()))?;
            (
                format!(
                    "{host}/api/group/sticker?nretry=0&zpw_ver={DEFAULT_API_VERSION}&zpw_type={DEFAULT_API_TYPE}"
                ),
                json!({
                    "stickerId": sticker.sticker_id,
                    "cateId": sticker.cate_id,
                    "type": 7,
                    "clientId": client_id,
                    "imei": session.imei,
                    "zsource": 101,
                    "grid": thread_id,
                }),
            )
        } else {
            let host = session
                .service_endpoint("chat")
                .ok_or_else(|| ZaloClientError::Protocol("Thiếu service endpoint chat".into()))?;
            (
                format!(
                    "{host}/api/message/sticker?nretry=0&zpw_ver={DEFAULT_API_VERSION}&zpw_type={DEFAULT_API_TYPE}"
                ),
                json!({
                    "stickerId": sticker.sticker_id,
                    "cateId": sticker.cate_id,
                    "type": 7,
                    "clientId": client_id,
                    "imei": session.imei,
                    "zsource": 101,
                    "toid": thread_id,
                }),
            )
        };

        let data = self.call_encrypted_post_form(session, &url, &payload).await?;
        Ok(data["msgId"]
            .as_u64()
            .map(|v| v.to_string())
            .unwrap_or_else(|| client_id.to_string()))
    }

    async fn call_encrypted_get(
        &self,
        session: &PersistedZaloSession,
        url: &str,
    ) -> Result<Value, ZaloClientError> {
        let resp = self
            .http
            .get(url)
            .headers(self.base_headers("https://chat.zalo.me/", "https://chat.zalo.me"))
            .send()
            .await?;
        let outer: Value = resp.json().await?;
        self.unwrap_encrypted_envelope(session, &outer)
    }

    async fn call_encrypted_post_form(
        &self,
        session: &PersistedZaloSession,
        url: &str,
        plain_json: &Value,
    ) -> Result<Value, ZaloClientError> {
        let enc_params = encode_zalo_aes(&session.secret_key_b64, &plain_json.to_string())?;
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("params", &enc_params)
            .finish();

        let resp = self
            .http
            .post(url)
            .headers(self.base_headers("https://chat.zalo.me/", "https://chat.zalo.me"))
            .body(form)
            .send()
            .await?;
        let outer: Value = resp.json().await?;
        self.unwrap_encrypted_envelope(session, &outer)
    }

    fn unwrap_encrypted_envelope(
        &self,
        session: &PersistedZaloSession,
        outer: &Value,
    ) -> Result<Value, ZaloClientError> {
        let outer_code = outer["error_code"].as_i64().unwrap_or(-1);
        if outer_code != 0 {
            return Err(ZaloClientError::Api {
                code: outer_code,
                message: outer["error_message"]
                    .as_str()
                    .unwrap_or("Lỗi API Zalo")
                    .to_string(),
            });
        }
        let Some(data_str) = outer["data"].as_str() else {
            return Ok(outer["data"].clone());
        };
        let inner_text = decode_zalo_aes(&session.secret_key_b64, data_str)?;
        let inner: Value = serde_json::from_str(&inner_text)?;
        let inner_code = inner["error_code"].as_i64().unwrap_or(0);
        if inner_code != 0 {
            return Err(ZaloClientError::Api {
                code: inner_code,
                message: inner["error_message"]
                    .as_str()
                    .unwrap_or("Lỗi nội bộ API Zalo")
                    .to_string(),
            });
        }
        Ok(inner["data"].clone())
    }
}

pub fn default_client_with_cookie(cookie: &str) -> Result<ZaloWebClient, ZaloClientError> {
    ZaloWebClient::new(
        SharedCookieVault::from_cookie_header(cookie),
        DEFAULT_USER_AGENT,
    )
}

fn extract_zlogin_version(html: &str) -> Option<String> {
    let marker = "https://stc-zlogin.zdn.vn/main-";
    let start = html.find(marker)? + marker.len();
    let rest = &html[start..];
    let end = rest.find(".js")?;
    Some(rest[..end].to_string())
}

fn decode_data_uri_png(data_uri: &str) -> Option<Vec<u8>> {
    let trimmed = data_uri.trim();
    if trimmed.is_empty() {
        return None;
    }
    let b64_part = trimmed
        .strip_prefix("data:image/png;base64,")
        .unwrap_or(trimmed);
    BASE64_STANDARD.decode(b64_part).ok()
}
