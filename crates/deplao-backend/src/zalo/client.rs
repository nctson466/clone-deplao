use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use deplao_core::{
    AuthState, BackendEvent, ChatMessage, GroupMember, GroupRole, MentionSpan, QuotedMessage,
    StickerItem, ThreadKind, ThreadSummary, ZaloReaction,
};
use reqwest::header::{
    ACCEPT, CONTENT_TYPE, COOKIE, HeaderMap, HeaderValue, ORIGIN, REFERER, SET_COOKIE, USER_AGENT,
};
use reqwest::redirect::Policy;
use serde_json::{Value, json};
use thiserror::Error;
use tokio::sync::mpsc;

use crate::zalo::crypto::{
    DEFAULT_API_TYPE, DEFAULT_API_VERSION, DEFAULT_USER_AGENT, ParamsEncryptor, ZaloCryptoError,
    decode_zalo_aes, encode_zalo_aes, generate_zalo_imei, get_sign_key,
};
use crate::zalo::session::PersistedZaloSession;
use crate::zalo::ws_listener::{
    format_vn_time_label, parse_zalo_raw_message, value_to_i64, value_to_string,
};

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

#[derive(Debug, Clone)]
pub struct CloudMessagePage {
    pub messages: Vec<ChatMessage>,
    pub has_more: bool,
    pub next_is_old: bool,
    pub next_last_msg_id: Option<String>,
}

/// Kho Cookie nhận biết tên miền (`id.zalo.me`, `jr.chat.zalo.me`, `chat.zalo.me`, `wpa.chat.zalo.me`, `.zalo.me`)
/// xử lý đúng cả trường hợp máy chủ xóa cookie cũ (`Max-Age=0` / giá trị rỗng) trong chuỗi `checksession`.
#[derive(Debug, Default, Clone)]
pub struct SharedCookieVault {
    /// Ánh xạ `(normalized_domain, cookie_name) -> cookie_value`.
    cookies: Arc<Mutex<BTreeMap<(String, String), String>>>,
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
                    if !key.is_empty() && !val.is_empty() {
                        map.insert(("zalo.me".to_string(), key.to_string()), val.to_string());
                    }
                }
            }
        }
    }

    pub fn capture_response_headers(&self, request_url: &str, headers: &HeaderMap) {
        let default_domain = url::Url::parse(request_url)
            .ok()
            .and_then(|u| u.host_str().map(normalize_cookie_domain))
            .unwrap_or_else(|| "zalo.me".to_string());

        if let Ok(mut map) = self.cookies.lock() {
            for val in headers.get_all(SET_COOKIE) {
                let Ok(raw_cookie) = val.to_str() else {
                    continue;
                };
                let mut segments = raw_cookie.split(';');
                let Some(first_pair) = segments.next() else {
                    continue;
                };
                let Some((raw_name, raw_value)) = first_pair.trim().split_once('=') else {
                    continue;
                };
                let name = raw_name.trim();
                if name.is_empty() {
                    continue;
                }
                let value = raw_value.trim();

                let mut domain = default_domain.clone();
                let mut should_delete = value.is_empty() || value.eq_ignore_ascii_case("deleted");

                for attr in segments {
                    if let Some((ak, av)) = attr.trim().split_once('=') {
                        let attr_key = ak.trim();
                        let attr_val = av.trim();
                        if attr_key.eq_ignore_ascii_case("domain") && !attr_val.is_empty() {
                            domain = normalize_cookie_domain(attr_val);
                        } else if attr_key.eq_ignore_ascii_case("max-age")
                            && attr_val.parse::<i64>().is_ok_and(|age| age <= 0)
                        {
                            should_delete = true;
                        }
                    }
                }

                let key_tuple = (domain, name.to_string());
                if should_delete {
                    map.remove(&key_tuple);
                } else {
                    map.insert(key_tuple, value.to_string());
                }
            }
        }
    }

    /// Trả về chuỗi `Cookie` phù hợp cho một URL hoặc tên miền cụ thể (ưu tiên miền con cụ thể hơn miền cha).
    pub fn cookie_header_for_url(&self, target_url: &str) -> String {
        let host = url::Url::parse(target_url)
            .ok()
            .and_then(|u| u.host_str().map(normalize_cookie_domain))
            .unwrap_or_else(|| "chat.zalo.me".to_string());
        self.cookie_header_for_host(&host)
    }

    pub fn cookie_header_for_host(&self, host: &str) -> String {
        let norm_host = normalize_cookie_domain(host);
        let Ok(map) = self.cookies.lock() else {
            return String::new();
        };

        // Chọn bản ghi có domain dài nhất (cụ thể nhất) cho từng tên cookie
        let mut resolved: BTreeMap<String, (usize, String)> = BTreeMap::new();
        for ((dom, name), val) in map.iter() {
            if domain_matches(&norm_host, dom) {
                let specificity = dom.len();
                let replace = resolved
                    .get(name)
                    .is_none_or(|(prev_len, _)| specificity >= *prev_len);
                if replace {
                    resolved.insert(name.clone(), (specificity, val.clone()));
                }
            }
        }

        resolved
            .into_iter()
            .map(|(k, (_, v))| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// Chuỗi Cookie đầy đủ dành cho `chat.zalo.me` và `wpa.chat.zalo.me` để lưu trữ phiên.
    pub fn serialize_chat_cookie_header(&self) -> String {
        self.cookie_header_for_host("wpa.chat.zalo.me")
    }
}

fn normalize_cookie_domain(raw: &str) -> String {
    raw.trim().trim_start_matches('.').to_ascii_lowercase()
}

fn domain_matches(host: &str, cookie_domain: &str) -> bool {
    host == cookie_domain || host.ends_with(&format!(".{cookie_domain}"))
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
    pub fn new(
        vault: SharedCookieVault,
        user_agent: impl Into<String>,
    ) -> Result<Self, ZaloClientError> {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let ua = user_agent.into();
        let http = reqwest::Client::builder()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(40))
            .build()?;

        Ok(Self {
            http,
            vault,
            user_agent: ua,
        })
    }

    fn headers_for(&self, target_url: &str, referer: &str, origin: Option<&str>) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(
            ACCEPT,
            HeaderValue::from_static("application/json, text/plain, */*"),
        );
        h.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/x-www-form-urlencoded"),
        );
        if let Some(orig) = origin
            && let Ok(v) = HeaderValue::from_str(orig)
        {
            h.insert(ORIGIN, v);
        }
        if let Ok(v) = HeaderValue::from_str(referer) {
            h.insert(REFERER, v);
        }
        if let Ok(v) = HeaderValue::from_str(&self.user_agent) {
            h.insert(USER_AGENT, v);
        }
        let cookie_str = self.vault.cookie_header_for_url(target_url);
        if !cookie_str.is_empty()
            && let Ok(v) = HeaderValue::from_str(&cookie_str)
        {
            h.insert(COOKIE, v);
        }
        h
    }

    /// Thực hiện trọn vẹn luồng Đăng nhập QR Code chuẩn Zalo (`id.zalo.me` -> `jr.chat.zalo.me` -> `wpa.chat.zalo.me`).
    pub async fn run_qr_login_flow(
        &self,
        evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    ) -> Result<PersistedZaloSession, ZaloClientError> {
        let login_referer = "https://id.zalo.me/account?continue=https%3A%2F%2Fchat.zalo.me%2F";

        // Bước 1: Tải trang đăng nhập để lấy phiên bản zlogin và cookie khởi tạo
        let page_resp = self
            .http
            .get(login_referer)
            .headers(self.headers_for(login_referer, "https://chat.zalo.me/", None))
            .send()
            .await?;
        self.vault
            .capture_response_headers(login_referer, page_resp.headers());
        let html = page_resp.text().await.unwrap_or_default();
        let login_ver = extract_zlogin_version(&html).unwrap_or_else(|| "2606161423".to_string());

        // Bước 2: Khởi tạo phiên logininfo trên id.zalo.me
        let logininfo_url = "https://id.zalo.me/account/logininfo";
        let logininfo_body = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("continue", "https://chat.zalo.me/")
            .append_pair("v", &login_ver)
            .finish();
        let info_resp = self
            .http
            .post(logininfo_url)
            .headers(self.headers_for(logininfo_url, login_referer, Some("https://id.zalo.me")))
            .body(logininfo_body)
            .send()
            .await?;
        self.vault
            .capture_response_headers(logininfo_url, info_resp.headers());

        // Bước 3: Yêu cầu máy chủ Zalo sinh ảnh mã QR chính thức (cliGenQR=0)
        let qr_gen_url = "https://id.zalo.me/account/authen/qr/generate";
        let qr_gen_body = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("cliGenQR", "0")
            .append_pair("continue", "https://chat.zalo.me/")
            .append_pair("v", &login_ver)
            .finish();
        let qr_resp = self
            .http
            .post(qr_gen_url)
            .headers(self.headers_for(qr_gen_url, login_referer, Some("https://id.zalo.me")))
            .body(qr_gen_body)
            .send()
            .await?;
        self.vault
            .capture_response_headers(qr_gen_url, qr_resp.headers());
        let qr_json: Value = qr_resp.json().await?;

        let mut qr_code_id = qr_json["data"]["code"]
            .as_str()
            .ok_or_else(|| {
                ZaloClientError::Protocol("Không nhận được mã QR từ máy chủ Zalo".into())
            })?
            .to_string();

        let qr_png_bytes = decode_data_uri_png(qr_json["data"]["image"].as_str().unwrap_or(""))
            .ok_or_else(|| {
                ZaloClientError::Protocol("Không giải mã được ảnh QR từ máy chủ Zalo".into())
            })?;

        let _ = evt_tx.send(BackendEvent::AuthStateChanged(AuthState::QrReady {
            qr_payload: String::new(),
            qr_image_png: Some(qr_png_bytes),
            remaining_secs: 100,
        }));

        // Bước 4: Long-polling chờ người dùng dùng ứng dụng Zalo trên điện thoại quét mã QR
        let wait_scan_url = "https://id.zalo.me/account/authen/qr/waiting-scan";
        let mut scanned_display_name = String::from("Người dùng Zalo");
        let mut scanned_avatar: Option<String> = None;
        let mut scan_completed = false;

        for _attempt in 0..15 {
            let scan_body = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("code", &qr_code_id)
                .append_pair("continue", "https://chat.zalo.me/")
                .append_pair("v", &login_ver)
                .finish();

            let scan_resp = self
                .http
                .post(wait_scan_url)
                .headers(self.headers_for(
                    wait_scan_url,
                    login_referer,
                    Some("https://id.zalo.me"),
                ))
                .body(scan_body)
                .send()
                .await;

            let Ok(resp) = scan_resp else {
                continue;
            };
            self.vault
                .capture_response_headers(wait_scan_url, resp.headers());
            if matches!(resp.status().as_u16(), 502 | 504) {
                continue;
            }
            let body: Value = resp.json().await.unwrap_or(Value::Null);
            let err_code = body["error_code"].as_i64().unwrap_or(-1);
            if err_code == 8 {
                continue;
            }
            if body["data"]["status"].as_i64() == Some(5) {
                return Err(ZaloClientError::Protocol(
                    "Phiên quét mã QR không thành công, vui lòng làm mới mã QR".into(),
                ));
            }
            // Trường hợp Zalo yêu cầu quét xác thực lớp 2 (status == 4)
            if body["data"]["status"].as_i64() == Some(4)
                && let Some(new_code) = body["data"]["code"].as_str()
            {
                qr_code_id = new_code.to_string();
                let next_png =
                    decode_data_uri_png(body["data"]["image"].as_str().unwrap_or(""));
                let _ = evt_tx.send(BackendEvent::AuthStateChanged(AuthState::QrReady {
                    qr_payload: String::new(),
                    qr_image_png: next_png,
                    remaining_secs: 100,
                }));
                continue;
            }
            if !body["data"].is_null() {
                scanned_display_name = body["data"]["display_name"]
                    .as_str()
                    .unwrap_or("Người dùng Zalo")
                    .to_string();
                scanned_avatar = body["data"]["avatar"].as_str().map(str::to_owned);
                let _ = evt_tx.send(BackendEvent::AuthStateChanged(AuthState::QrScanned {
                    scanner_name: scanned_display_name.clone(),
                    avatar_url: scanned_avatar.clone(),
                }));
                scan_completed = true;
                break;
            }
        }

        if !scan_completed {
            return Err(ZaloClientError::Protocol(
                "Mã QR đã hết thời gian chờ, vui lòng bấm Làm mới mã".into(),
            ));
        }

        // Bước 5: Long-polling chờ người dùng bấm "Đăng nhập" trên điện thoại Zalo
        let wait_confirm_url = "https://id.zalo.me/account/authen/qr/waiting-confirm";
        let mut confirm_url = String::from(
            "https://id.zalo.me/account/checksession?continue=https%3A%2F%2Fchat.zalo.me%2Findex.html",
        );
        let mut confirmed = false;

        for _attempt in 0..15 {
            let conf_body = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("code", &qr_code_id)
                .append_pair("continue", "https://chat.zalo.me/")
                .append_pair("v", &login_ver)
                .finish();

            let conf_resp = self
                .http
                .post(wait_confirm_url)
                .headers(self.headers_for(
                    wait_confirm_url,
                    login_referer,
                    Some("https://id.zalo.me"),
                ))
                .body(conf_body)
                .send()
                .await;

            let Ok(resp) = conf_resp else {
                continue;
            };
            self.vault
                .capture_response_headers(wait_confirm_url, resp.headers());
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
                return Err(ZaloClientError::Protocol(
                    "Mã QR đã hết hạn, vui lòng làm mới mã".into(),
                ));
            }
            if err_code == 0 {
                if let Some(u) = body["data"]["url"].as_str()
                    && !u.is_empty()
                {
                    confirm_url = u.to_string();
                }
                confirmed = true;
                break;
            }
        }

        if !confirmed {
            return Err(ZaloClientError::Protocol(
                "Hết thời gian chờ xác nhận trên điện thoại".into(),
            ));
        }

        // Bước 6: Đi theo chuỗi 302 redirect của checksession để thu thập đầy đủ zpsid & zpw_sek
        let mut current_url = confirm_url;
        let mut current_referer = login_referer.to_string();
        for _hop in 0..10 {
            let mut hdrs = self.headers_for(&current_url, &current_referer, None);
            hdrs.insert(
                ACCEPT,
                HeaderValue::from_static(
                    "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
                ),
            );
            hdrs.remove(CONTENT_TYPE);

            let hop_resp = self.http.get(&current_url).headers(hdrs).send().await?;
            self.vault
                .capture_response_headers(&current_url, hop_resp.headers());

            if let Some(loc) = hop_resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
            {
                let resolved = if loc.starts_with("http://") || loc.starts_with("https://") {
                    loc.to_string()
                } else if let Ok(base) = url::Url::parse(&current_url)
                    && let Ok(joined) = base.join(loc)
                {
                    joined.to_string()
                } else {
                    format!("https://chat.zalo.me{loc}")
                };
                current_referer = "https://id.zalo.me/".to_string();
                current_url = resolved;
            } else {
                break;
            }
        }

        // Bước 6b: Gọi jr.chat.zalo.me/jr/userinfo để kích hoạt & xác nhận phiên chat.zalo.me
        let jr_url = "https://jr.chat.zalo.me/jr/userinfo";
        if let Ok(jr_resp) = self
            .http
            .get(jr_url)
            .headers(self.headers_for(jr_url, "https://chat.zalo.me/", None))
            .send()
            .await
        {
            self.vault
                .capture_response_headers(jr_url, jr_resp.headers());
            if let Ok(jr_json) = jr_resp.json::<Value>().await
                && let Some(info) = jr_json["data"]["info"].as_object()
            {
                if let Some(name) = info.get("name").and_then(Value::as_str)
                    && !name.is_empty()
                {
                    scanned_display_name = name.to_string();
                }
                if let Some(avt) = info.get("avatar").and_then(Value::as_str)
                    && !avt.is_empty()
                {
                    scanned_avatar = Some(avt.to_string());
                }
            }
        }

        // Bước 7: Khởi tạo phiên mã hóa chat (tự phát hiện apiVersion mới nhất + getLoginInfo)
        let imei = generate_zalo_imei(&self.user_agent);
        self.bootstrap_session(&imei, Some(scanned_display_name), scanned_avatar, None)
            .await
    }

    /// Tự động phát hiện `(api_type, api_version)` trực tiếp từ gói bundle của `https://chat.zalo.me/`.
    async fn detect_live_api_version(&self) -> (u32, u32) {
        let chat_url = "https://chat.zalo.me/";
        let Ok(resp) = self
            .http
            .get(chat_url)
            .headers(self.headers_for(chat_url, chat_url, None))
            .send()
            .await
        else {
            return (DEFAULT_API_TYPE, DEFAULT_API_VERSION);
        };
        self.vault.capture_response_headers(chat_url, resp.headers());
        let Ok(html) = resp.text().await else {
            return (DEFAULT_API_TYPE, DEFAULT_API_VERSION);
        };

        let mut script_urls: Vec<String> = Vec::new();
        let mut cursor = html.as_str();
        while let Some(src_pos) = cursor.find("src=\"https://zalo-chat-static.") {
            let after = &cursor[src_pos + 5..];
            if let Some(end_q) = after.find('"') {
                let candidate = &after[..end_q];
                if candidate.ends_with(".js") {
                    script_urls.push(candidate.to_string());
                }
                cursor = &after[end_q + 1..];
            } else {
                break;
            }
        }

        // Ưu tiên gói default-embed-render chứa cấu hình apiVersion
        script_urls.sort_by_key(|u| usize::from(!u.contains("default-embed-render.")));

        for s_url in script_urls.into_iter().take(4) {
            let Ok(js_resp) = self
                .http
                .get(&s_url)
                .headers(self.headers_for(&s_url, chat_url, None))
                .send()
                .await
            else {
                continue;
            };
            let Ok(js_text) = js_resp.text().await else {
                continue;
            };
            if let Some(ver) = extract_digits_after(&js_text, "apiVersion:")
                && ver >= 600
            {
                return (DEFAULT_API_TYPE, ver);
            }
        }

        (DEFAULT_API_TYPE, DEFAULT_API_VERSION)
    }

    /// Khởi tạo phiên từ Cookie hiện có + IMEI (lấy `zpw_enk`, `zpw_ws`, `zpw_service_map_v3`).
    pub async fn bootstrap_session(
        &self,
        imei: &str,
        fallback_name: Option<String>,
        fallback_avatar: Option<String>,
        explicit_enk: Option<String>,
    ) -> Result<PersistedZaloSession, ZaloClientError> {
        let (api_type, api_version) = self.detect_live_api_version().await;

        // Lấy cấu hình dự phòng sp_mtn / bkt trước khi gọi getLoginInfo giống Zalo Web
        let (sp_mtn, bkt, _) = self
            .fetch_server_info(imei, api_type, api_version, -1, -1, false)
            .await
            .unwrap_or((-1, -1, 30_000));

        let now_ms = now_unix_ms();
        let enc = ParamsEncryptor::new(api_type, imei, now_ms)?;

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
        sign_map.insert("type".into(), api_type.to_string());
        sign_map.insert("client_version".into(), api_version.to_string());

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
            qp.append_pair("zpw_ver", &api_version.to_string());
            qp.append_pair("zpw_type", &api_type.to_string());
        }

        let url_str = url.to_string();
        let resp = self
            .http
            .get(url)
            .headers(self.headers_for(
                &url_str,
                "https://chat.zalo.me/",
                Some("https://chat.zalo.me"),
            ))
            .send()
            .await?;
        self.vault
            .capture_response_headers(&url_str, resp.headers());
        let outer: Value = resp.json().await?;

        let err_code = outer["error_code"].as_i64().unwrap_or(-1);
        if err_code != 0 {
            return Err(ZaloClientError::Api {
                code: err_code,
                message: outer["error_message"]
                    .as_str()
                    .unwrap_or("Không thể lấy thông tin phiên đăng nhập")
                    .to_string(),
            });
        }

        let encrypted_resp_str = outer["data"].as_str().unwrap_or("");
        let decrypted_text = enc.decrypt_login_response(encrypted_resp_str)?;
        let decoded_json: Value = serde_json::from_str(&decrypted_text)?;
        let login_data = &decoded_json["data"];

        let uid = login_data["uid"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| login_data["uid"].as_u64().map(|n| n.to_string()))
            .unwrap_or_else(|| "zalo-user".to_string());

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

        let (_, _, ping_interval_ms) = self
            .fetch_server_info(imei, api_type, api_version, sp_mtn, bkt, true)
            .await
            .unwrap_or((-1, -1, 30_000));

        Ok(PersistedZaloSession {
            uid,
            display_name: fallback_name.unwrap_or_else(|| "Tài khoản Zalo".to_string()),
            avatar_url: fallback_avatar,
            imei: imei.to_string(),
            user_agent: self.user_agent.clone(),
            cookie_header: self.vault.serialize_chat_cookie_header(),
            secret_key_b64,
            ws_urls,
            service_map,
            ping_interval_ms,
            api_type,
            api_version,
        })
    }

    async fn fetch_server_info(
        &self,
        imei: &str,
        api_type: u32,
        api_version: u32,
        sp_mtn: i64,
        bkt: i64,
        include_float_menu: bool,
    ) -> Option<(i64, i64, u64)> {
        let mut sign_map = BTreeMap::new();
        sign_map.insert("imei".into(), imei.to_string());
        sign_map.insert("type".into(), api_type.to_string());
        sign_map.insert("client_version".into(), api_version.to_string());
        sign_map.insert("computer_name".into(), "Web".into());
        sign_map.insert("sp_mtn".into(), sp_mtn.to_string());
        sign_map.insert("bkt".into(), bkt.to_string());
        if include_float_menu {
            sign_map.insert("floatMenuPos".into(), "null".into());
        }
        let signkey = get_sign_key("getserverinfo", &sign_map);

        let mut url = url::Url::parse("https://wpa.chat.zalo.me/api/login/getServerInfo").ok()?;
        {
            let mut qp = url.query_pairs_mut();
            for (k, v) in &sign_map {
                qp.append_pair(k, v);
            }
            qp.append_pair("signkey", &signkey);
        }

        let url_str = url.to_string();
        let resp = self
            .http
            .get(url)
            .headers(self.headers_for(
                &url_str,
                "https://chat.zalo.me/",
                Some("https://chat.zalo.me"),
            ))
            .send()
            .await
            .ok()?;
        self.vault
            .capture_response_headers(&url_str, resp.headers());
        let body: Value = resp.json().await.ok()?;
        let settings = body["data"]
            .get("setttings")
            .or_else(|| body["data"].get("settings"))?;

        let next_spm = settings["features"]["dr_config"]["supportMaintenance"]
            .as_i64()
            .unwrap_or(-1);
        let next_bkt = settings["features"]["dr_config"]["bucketId"]
            .as_i64()
            .unwrap_or(-1);
        let ping_ms = settings["features"]["socket"]["ping_interval"]
            .as_u64()
            .unwrap_or(30_000);

        Some((next_spm, next_bkt, ping_ms))
    }

    /// Tải danh sách Cloud cá nhân, Nhóm & Bạn bè thật từ Zalo Web kèm trạng thái Ghim, Tắt thông báo,
    /// Biệt danh (Alias) và Đánh dấu chưa đọc.
    pub async fn fetch_threads_from_zalo(
        &self,
        session: &PersistedZaloSession,
    ) -> Result<Vec<ThreadSummary>, ZaloClientError> {
        let mut threads = Vec::new();
        let now_ms = now_unix_ms() as i64;
        let ver = session.api_version;
        let tp = session.api_type;

        let pinned_ids = self.fetch_pinned_conversation_ids(session).await;
        let muted_ids = self.fetch_muted_conversation_ids(session).await;
        let alias_map = self.fetch_friend_aliases(session).await;
        let unread_ts_map = self.fetch_unread_marks(session).await;

        // Luôn ghim sẵn "Cloud của tôi" ở đầu danh sách giống Zalo PC
        threads.push(ThreadSummary {
            id: "dm-my-cloud".into(),
            name: "Cloud của tôi".into(),
            avatar_color: 0x0EA5E9,
            avatar_url: None,
            kind: ThreadKind::Direct {
                peer_id: session.uid.clone(),
                is_online: true,
                last_seen_label: "Lưu trữ và đồng bộ dữ liệu giữa các thiết bị".into(),
            },
            last_message_preview: "Lưu trữ ghi chú, hình ảnh và tệp cá nhân".into(),
            last_time_label: "".into(),
            last_timestamp_ms: now_ms + 1_000,
            unread_count: 0,
            is_pinned: true,
            is_muted: false,
            typing_users: Vec::new(),
            pinned_messages: Vec::new(),
        });

        // 1. Lấy toàn bộ danh sách Nhóm theo từng lô 50 nhóm
        if let (Some(poll_host), Some(group_host)) = (
            session.service_endpoint("group_poll"),
            session.service_endpoint("group"),
        ) {
            let lg_url = format!("{poll_host}/api/group/getlg/v4?zpw_ver={ver}&zpw_type={tp}");
            if let Ok(lg_val) = self.call_encrypted_get(session, &lg_url).await
                && let Some(grid_map) = lg_val["gridVerMap"].as_object()
            {
                let all_gids: Vec<String> = grid_map.keys().cloned().collect();
                let mg_url = format!("{group_host}/api/group/getmg-v2?zpw_ver={ver}&zpw_type={tp}");

                for chunk in all_gids.chunks(50) {
                    let mut zero_ver = serde_json::Map::new();
                    for gid in chunk {
                        zero_ver.insert(gid.clone(), json!(0));
                    }
                    let payload = json!({
                        "gridVerMap": Value::Object(zero_ver).to_string()
                    });
                    if let Ok(mg_val) = self
                        .call_encrypted_post_form(session, &mg_url, &payload)
                        .await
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
                                            let raw_mname =
                                                m["dName"].as_str().unwrap_or("Thành viên");
                                            let display_name = alias_map
                                                .get(&mid)
                                                .cloned()
                                                .unwrap_or_else(|| raw_mname.to_string());
                                            GroupMember {
                                                id: mid,
                                                display_name,
                                                role,
                                                is_online: true,
                                                avatar_color: 0x0068FF,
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

                            let unread_ts = unread_ts_map.get(gid).copied();
                            let ts_val = unread_ts.unwrap_or(now_ms - 5_000);
                            let time_lbl = unread_ts.map(format_vn_time_label).unwrap_or_default();
                            let is_pinned = pinned_ids.contains(gid)
                                || pinned_ids.contains(&format!("g{gid}"));
                            let is_muted =
                                muted_ids.contains(gid) || muted_ids.contains(&format!("g{gid}"));

                            threads.push(ThreadSummary {
                                id: gid.clone(),
                                name,
                                avatar_color: 0x0068FF,
                                avatar_url: ginfo["avt"].as_str().map(str::to_owned),
                                kind: ThreadKind::Group {
                                    members,
                                    my_role,
                                    topic: ginfo["desc"].as_str().map(str::to_owned),
                                },
                                last_message_preview: "Nhóm trò chuyện".into(),
                                last_time_label: time_lbl,
                                last_timestamp_ms: ts_val,
                                unread_count: u32::from(unread_ts.is_some()),
                                is_pinned,
                                is_muted,
                                typing_users: Vec::new(),
                                pinned_messages: Vec::new(),
                            });
                        }
                    }
                }
            }
        }

        // 2. Lấy danh sách Bạn bè kèm Biệt danh (Alias) & Trạng thái ghim/chưa đọc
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
                .append_pair("zpw_ver", &ver.to_string())
                .append_pair("zpw_type", &tp.to_string())
                .append_pair("params", &enc_p);

            if let Ok(fr_val) = self.call_encrypted_get(session, url.as_str()).await
                && let Some(arr) = fr_val.as_array()
            {
                for fr in arr.iter().take(200) {
                    let uid = fr["userId"].as_str().unwrap_or("").to_string();
                    if uid.is_empty() || uid == session.uid {
                        continue;
                    }
                    let dname = alias_map
                        .get(&uid)
                        .cloned()
                        .or_else(|| {
                            fr["displayName"]
                                .as_str()
                                .filter(|s| !s.is_empty())
                                .map(str::to_owned)
                        })
                        .or_else(|| {
                            fr["zaloName"]
                                .as_str()
                                .filter(|s| !s.is_empty())
                                .map(str::to_owned)
                        })
                        .unwrap_or_else(|| "Bạn bè Zalo".to_string());

                    let unread_ts = unread_ts_map.get(&uid).copied();
                    let ts_val = unread_ts.unwrap_or(now_ms - 60_000);
                    let time_lbl = unread_ts.map(format_vn_time_label).unwrap_or_default();

                    threads.push(ThreadSummary {
                        id: uid.clone(),
                        name: dname,
                        avatar_color: 0x10B981,
                        avatar_url: fr["avatar"].as_str().map(str::to_owned),
                        kind: ThreadKind::Direct {
                            peer_id: uid.clone(),
                            is_online: true,
                            last_seen_label: "Đang hoạt động".into(),
                        },
                        last_message_preview: fr["status"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .unwrap_or("Nhấn để trò chuyện")
                            .to_string(),
                        last_time_label: time_lbl,
                        last_timestamp_ms: ts_val,
                        unread_count: u32::from(unread_ts.is_some()),
                        is_pinned: pinned_ids.contains(&uid),
                        is_muted: muted_ids.contains(&uid),
                        typing_users: Vec::new(),
                        pinned_messages: Vec::new(),
                    });
                }
            }
        }

        Ok(threads)
    }

    /// Tải một trang lịch sử tin nhắn từ dịch vụ đám mây của Zalo (`group_cloud_message`):
    /// - Hỗ trợ cả **Cloud của tôi** (`thread_id == "dm-my-cloud"` -> `isOA = 1`, `groupId = session.uid`)
    /// - Và toàn bộ **Nhóm trò chuyện** (`/api/cm/getrecentv2` cho trang mới nhất, `/api/cm/getoldv2` khi tải tin cũ hơn).
    pub async fn fetch_cloud_messages(
        &self,
        session: &PersistedZaloSession,
        thread_id: &str,
        last_msg_id: Option<&str>,
        is_old: bool,
    ) -> Result<CloudMessagePage, ZaloClientError> {
        let host = session
            .service_endpoint("group_cloud_message")
            .ok_or_else(|| {
                ZaloClientError::Protocol("Thiếu service endpoint group_cloud_message".into())
            })?;

        let is_my_cloud = thread_id == "dm-my-cloud";
        let group_id_param = if is_my_cloud {
            session.uid.as_str()
        } else {
            thread_id.strip_prefix('g').unwrap_or(thread_id)
        };

        let mut params = json!({
            "groupId": group_id_param,
            "globalMsgId": last_msg_id.unwrap_or("0"),
            "count": 50,
            "msgIds": [],
            "imei": session.imei,
            "src": if last_msg_id.is_some() { 3 } else { 1 },
        });
        if is_my_cloud {
            params["isOA"] = json!(1);
        }

        let enc_params = encode_zalo_aes(&session.secret_key_b64, &params.to_string())?;
        let path = if is_old {
            "/api/cm/getoldv2"
        } else {
            "/api/cm/getrecentv2"
        };
        let mut url = url::Url::parse(&format!("{host}{path}"))
            .map_err(|e| ZaloClientError::Protocol(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("zpw_ver", &session.api_version.to_string())
            .append_pair("zpw_type", &session.api_type.to_string())
            .append_pair("params", &enc_params)
            .append_pair("nretry", "0");

        let raw_data = self.call_encrypted_get(session, url.as_str()).await?;
        let data_obj: Value = if let Some(s) = raw_data.as_str() {
            serde_json::from_str(s)?
        } else {
            raw_data
        };

        let is_group_parse = !is_my_cloud;
        let mut messages: Vec<ChatMessage> = data_obj["groupMsgs"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|raw| {
                        parse_zalo_raw_message(raw, is_group_parse, &session.uid, Some(thread_id))
                            .map(|item| item.message)
                    })
                    .collect()
            })
            .unwrap_or_default();

        messages.sort_by_key(|m| m.timestamp_ms);

        let has_more = value_to_i64(&data_obj["hasMore"]).unwrap_or(0) == 1;
        let next_is_old = value_to_i64(&data_obj["isOld"]).unwrap_or(0) == 1;
        let next_last_msg_id = value_to_string(&data_obj["lastMsgId"]).filter(|s| s != "0");

        Ok(CloudMessagePage {
            messages,
            has_more,
            next_is_old,
            next_last_msg_id,
        })
    }

    /// Tải dữ liệu nhị phân (ảnh thu nhỏ hoặc tệp đính kèm) từ CDN của Zalo.
    pub async fn download_raw_bytes(&self, url: &str) -> Result<Vec<u8>, ZaloClientError> {
        let resp = self
            .http
            .get(url)
            .headers(self.headers_for(url, "https://chat.zalo.me/", None))
            .send()
            .await?;
        Ok(resp.bytes().await?.to_vec())
    }

    async fn fetch_pinned_conversation_ids(&self, session: &PersistedZaloSession) -> HashSet<String> {
        let mut out = HashSet::new();
        let Some(host) = session.service_endpoint("conversation") else {
            return out;
        };
        let Ok(enc) = encode_zalo_aes(
            &session.secret_key_b64,
            &json!({ "imei": session.imei }).to_string(),
        ) else {
            return out;
        };
        let Ok(mut url) = url::Url::parse(&format!("{host}/api/pinconvers/list")) else {
            return out;
        };
        url.query_pairs_mut()
            .append_pair("zpw_ver", &session.api_version.to_string())
            .append_pair("zpw_type", &session.api_type.to_string())
            .append_pair("params", &enc);

        if let Ok(val) = self.call_encrypted_get(session, url.as_str()).await
            && let Some(arr) = val["conversations"].as_array()
        {
            for item in arr {
                if let Some(id) = value_to_string(item) {
                    let clean = id.strip_prefix('g').unwrap_or(&id).to_string();
                    out.insert(clean);
                    out.insert(id);
                }
            }
        }
        out
    }

    async fn fetch_muted_conversation_ids(&self, session: &PersistedZaloSession) -> HashSet<String> {
        let mut out = HashSet::new();
        let Some(host) = session.service_endpoint("profile") else {
            return out;
        };
        let Ok(enc) = encode_zalo_aes(
            &session.secret_key_b64,
            &json!({ "imei": session.imei }).to_string(),
        ) else {
            return out;
        };
        let Ok(mut url) = url::Url::parse(&format!("{host}/api/social/profile/getmute")) else {
            return out;
        };
        url.query_pairs_mut()
            .append_pair("zpw_ver", &session.api_version.to_string())
            .append_pair("zpw_type", &session.api_type.to_string())
            .append_pair("params", &enc);

        if let Ok(val) = self.call_encrypted_get(session, url.as_str()).await {
            for key in ["chatEntries", "groupChatEntries"] {
                if let Some(arr) = val[key].as_array() {
                    for entry in arr {
                        if let Some(id) = value_to_string(&entry["id"]) {
                            let clean = id.strip_prefix('g').unwrap_or(&id).to_string();
                            out.insert(clean);
                            out.insert(id);
                        }
                    }
                }
            }
        }
        out
    }

    async fn fetch_friend_aliases(&self, session: &PersistedZaloSession) -> HashMap<String, String> {
        let mut out = HashMap::new();
        let Some(host) = session.service_endpoint("alias") else {
            return out;
        };
        let Ok(enc) = encode_zalo_aes(
            &session.secret_key_b64,
            &json!({ "page": 1, "count": 200, "imei": session.imei }).to_string(),
        ) else {
            return out;
        };
        let Ok(mut url) = url::Url::parse(&format!("{host}/api/alias/list")) else {
            return out;
        };
        url.query_pairs_mut()
            .append_pair("zpw_ver", &session.api_version.to_string())
            .append_pair("zpw_type", &session.api_type.to_string())
            .append_pair("params", &enc);

        if let Ok(val) = self.call_encrypted_get(session, url.as_str()).await
            && let Some(items) = val["items"].as_array()
        {
            for item in items {
                if let (Some(uid), Some(alias)) = (
                    value_to_string(&item["userId"]),
                    item["alias"].as_str().map(str::trim).filter(|s| !s.is_empty()),
                ) {
                    out.insert(uid, alias.to_string());
                }
            }
        }
        out
    }

    async fn fetch_unread_marks(&self, session: &PersistedZaloSession) -> HashMap<String, i64> {
        let mut out = HashMap::new();
        let Some(host) = session.service_endpoint("conversation") else {
            return out;
        };
        let Ok(enc) = encode_zalo_aes(&session.secret_key_b64, "{}") else {
            return out;
        };
        let Ok(mut url) = url::Url::parse(&format!("{host}/api/conv/getUnreadMark")) else {
            return out;
        };
        url.query_pairs_mut()
            .append_pair("zpw_ver", &session.api_version.to_string())
            .append_pair("zpw_type", &session.api_type.to_string())
            .append_pair("params", &enc);

        if let Ok(val) = self.call_encrypted_get(session, url.as_str()).await {
            let inner: Value = if let Some(s) = val["data"].as_str() {
                serde_json::from_str(s).unwrap_or(Value::Null)
            } else if val.get("data").is_some() {
                val["data"].clone()
            } else {
                val
            };
            for key in ["convsGroup", "convsUser"] {
                if let Some(arr) = inner[key].as_array() {
                    for mark in arr {
                        if let (Some(id), Some(ts)) =
                            (value_to_string(&mark["id"]), value_to_i64(&mark["ts"]))
                        {
                            out.insert(id, ts);
                        }
                    }
                }
            }
        }
        out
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
        let ver = session.api_version;
        let tp = session.api_type;

        let target_id = if thread_id == "dm-my-cloud" {
            session.uid.as_str()
        } else {
            thread_id
        };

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
                    "grid": target_id,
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
                    format!("{group_host}/api/group/quote?nretry=0&zpw_ver={ver}&zpw_type={tp}"),
                    obj,
                )
            } else if let Some(mi) = mention_info {
                (
                    format!("{group_host}/api/group/mention?nretry=0&zpw_ver={ver}&zpw_type={tp}"),
                    json!({
                        "grid": target_id,
                        "message": text,
                        "clientId": client_id,
                        "visibility": 0,
                        "ttl": 0,
                        "mentionInfo": mi,
                    }),
                )
            } else {
                (
                    format!("{group_host}/api/group/sendmsg?nretry=0&zpw_ver={ver}&zpw_type={tp}"),
                    json!({
                        "grid": target_id,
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
                    format!("{chat_host}/api/message/quote?nretry=0&zpw_ver={ver}&zpw_type={tp}"),
                    json!({
                        "toid": target_id,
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
                    format!("{chat_host}/api/message/sms?nretry=0&zpw_ver={ver}&zpw_type={tp}"),
                    json!({
                        "toid": target_id,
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
        let ver = session.api_version;
        let tp = session.api_type;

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

        let target_id = if thread_id == "dm-my-cloud" {
            session.uid.as_str()
        } else {
            thread_id
        };

        let client_id = now_unix_ms();
        let (url, payload) = if is_group {
            (
                format!("{host}/api/group/reaction?zpw_ver={ver}&zpw_type={tp}"),
                json!({
                    "react_list": [{ "message": inner_msg, "clientId": client_id }],
                    "grid": target_id,
                    "imei": session.imei,
                }),
            )
        } else {
            (
                format!("{host}/api/message/reaction?zpw_ver={ver}&zpw_type={tp}"),
                json!({
                    "react_list": [{ "message": inner_msg, "clientId": client_id }],
                    "toid": target_id,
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
        let ver = session.api_version;
        let tp = session.api_type;
        let target_id = if thread_id == "dm-my-cloud" {
            session.uid.as_str()
        } else {
            thread_id
        };
        let (url, payload) = if is_group {
            let host = session
                .service_endpoint("group")
                .ok_or_else(|| ZaloClientError::Protocol("Thiếu service endpoint group".into()))?;
            (
                format!("{host}/api/group/sticker?nretry=0&zpw_ver={ver}&zpw_type={tp}"),
                json!({
                    "stickerId": sticker.sticker_id,
                    "cateId": sticker.cate_id,
                    "type": 7,
                    "clientId": client_id,
                    "imei": session.imei,
                    "zsource": 101,
                    "grid": target_id,
                }),
            )
        } else {
            let host = session
                .service_endpoint("chat")
                .ok_or_else(|| ZaloClientError::Protocol("Thiếu service endpoint chat".into()))?;
            (
                format!("{host}/api/message/sticker?nretry=0&zpw_ver={ver}&zpw_type={tp}"),
                json!({
                    "stickerId": sticker.sticker_id,
                    "cateId": sticker.cate_id,
                    "type": 7,
                    "clientId": client_id,
                    "imei": session.imei,
                    "zsource": 101,
                    "toid": target_id,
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
            .headers(self.headers_for(
                url,
                "https://chat.zalo.me/",
                Some("https://chat.zalo.me"),
            ))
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
            .headers(self.headers_for(
                url,
                "https://chat.zalo.me/",
                Some("https://chat.zalo.me"),
            ))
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

fn extract_digits_after(haystack: &str, marker: &str) -> Option<u32> {
    let start = haystack.find(marker)? + marker.len();
    let digits: String = haystack[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<u32>().ok()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookie_vault_respects_domain_specificity_and_deletions() {
        let vault = SharedCookieVault::default();
        let mut h1 = HeaderMap::new();
        h1.append(
            SET_COOKIE,
            HeaderValue::from_static("zpsid=abc123; Domain=.zalo.me; Path=/; HttpOnly"),
        );
        h1.append(
            SET_COOKIE,
            HeaderValue::from_static("zpw_sek=temp_old; Domain=.zalo.me; Path=/"),
        );
        vault.capture_response_headers("https://id.zalo.me/account/checksession", &h1);

        let mut h2 = HeaderMap::new();
        h2.append(
            SET_COOKIE,
            HeaderValue::from_static("zpw_sek=; Domain=.zalo.me; Max-Age=0"),
        );
        h2.append(
            SET_COOKIE,
            HeaderValue::from_static("zpw_sek=live_chat_token; Domain=.chat.zalo.me; Path=/"),
        );
        vault.capture_response_headers("https://jr.chat.zalo.me/jr/userinfo", &h2);

        let chat_ck = vault.serialize_chat_cookie_header();
        assert!(chat_ck.contains("zpsid=abc123"));
        assert!(chat_ck.contains("zpw_sek=live_chat_token"));
        assert!(!chat_ck.contains("temp_old"));
    }
}
