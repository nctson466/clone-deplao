use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use deplao_core::{
    AuthState, BackendEvent, ChatMessage, GroupMember, GroupRole, MentionSpan, QuotedMessage,
    StickerItem, StickerPack, ThreadKind, ThreadSummary, ZaloReaction,
};
use md5::{Digest, Md5};
use reqwest::header::{
    ACCEPT, CONTENT_TYPE, COOKIE, HeaderMap, HeaderValue, ORIGIN, REFERER, SET_COOKIE, USER_AGENT,
};
use reqwest::multipart::{Form as MultipartForm, Part as MultipartPart};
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
    /// Danh sách `(msg_id, cli_msg_id, timestamp_ms)` để phục vụ Trả lời trích dẫn & Thả cảm xúc chính xác.
    pub cli_ids: Vec<(String, String, i64)>,
    pub has_more: bool,
    pub next_is_old: bool,
    pub next_last_msg_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct UploadedFilePending {
    pub file_id: String,
    pub client_file_id: u64,
    pub checksum_hex: String,
    pub direct_file_url: Option<String>,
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
    /// Biệt danh (Alias), Đánh dấu chưa đọc và đầy đủ danh sách thành viên nhóm.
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

        // 1. Lấy danh sách Bạn bè trước để xây dựng bảng ánh xạ tên hiển thị -> áp dụng cho cả thành viên Nhóm
        let mut friend_name_map: HashMap<String, String> = alias_map.clone();
        let mut friend_threads: Vec<ThreadSummary> = Vec::new();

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
                    let uid = value_to_string(&fr["userId"]).unwrap_or_default();
                    if uid.is_empty() || uid == session.uid {
                        continue;
                    }
                    let dname = alias_map
                        .get(&uid)
                        .cloned()
                        .or_else(|| {
                            fr["displayName"]
                                .as_str()
                                .filter(|s| !s.trim().is_empty())
                                .map(str::to_owned)
                        })
                        .or_else(|| {
                            fr["zaloName"]
                                .as_str()
                                .filter(|s| !s.trim().is_empty())
                                .map(str::to_owned)
                        })
                        .unwrap_or_else(|| "Bạn bè Zalo".to_string());

                    friend_name_map.insert(uid.clone(), dname.clone());

                    let unread_ts = unread_ts_map.get(&uid).copied();
                    // Liên hệ chưa có tin nhắn đặt mốc 0 để mọi cuộc trò chuyện thật đều nổi lên trên đầu!
                    let ts_val = unread_ts.unwrap_or(0);
                    let time_lbl = unread_ts.map(format_vn_time_label).unwrap_or_default();

                    friend_threads.push(ThreadSummary {
                        id: uid.clone(),
                        name: dname,
                        avatar_color: 0x10B981,
                        avatar_url: fr["avatar"].as_str().map(str::to_owned),
                        kind: ThreadKind::Direct {
                            peer_id: uid.clone(),
                            is_online: true,
                            last_seen_label: "Đang hoạt động".into(),
                        },
                        last_message_preview: "Nhấn để trò chuyện".into(),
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

        // 2. Lấy toàn bộ danh sách Nhóm theo từng lô 50 nhóm (gom đủ cả currentMems + memVerList + memberIds)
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
                            let creator_id = value_to_string(&ginfo["creatorId"]).unwrap_or_default();
                            let admin_ids: HashSet<String> = ginfo["adminIds"]
                                .as_array()
                                .map(|a| a.iter().filter_map(value_to_string).collect())
                                .unwrap_or_default();

                            let mut seen_mids = HashSet::new();
                            let mut members: Vec<GroupMember> = Vec::new();

                            if let Some(arr) = ginfo["currentMems"].as_array() {
                                for m in arr {
                                    let Some(mid) = value_to_string(&m["id"]) else {
                                        continue;
                                    };
                                    if !seen_mids.insert(mid.clone()) {
                                        continue;
                                    }
                                    let role = if mid == creator_id {
                                        GroupRole::Owner
                                    } else if admin_ids.contains(&mid) {
                                        GroupRole::Deputy
                                    } else {
                                        GroupRole::Member
                                    };
                                    let raw_mname = m["dName"]
                                        .as_str()
                                        .filter(|s| !s.trim().is_empty())
                                        .or_else(|| {
                                            m["zaloName"].as_str().filter(|s| !s.trim().is_empty())
                                        });
                                    let display_name = if mid == session.uid {
                                        format!("{} (Bạn)", session.display_name)
                                    } else {
                                        friend_name_map
                                            .get(&mid)
                                            .cloned()
                                            .or_else(|| raw_mname.map(str::to_owned))
                                            .unwrap_or_else(|| "Thành viên".to_string())
                                    };
                                    members.push(GroupMember {
                                        id: mid,
                                        display_name,
                                        role,
                                        is_online: true,
                                        avatar_color: 0x0068FF,
                                    });
                                }
                            }

                            // Bổ sung đầy đủ thành viên từ memVerList / memberIds (tránh lỗi hiển thị "0 thành viên"!)
                            for list_key in ["memVerList", "memberIds"] {
                                if let Some(raw_ids) = ginfo[list_key].as_array() {
                                    for item in raw_ids {
                                        let Some(raw_str) = value_to_string(item) else {
                                            continue;
                                        };
                                        let mid = raw_str
                                            .split('_')
                                            .next()
                                            .unwrap_or(&raw_str)
                                            .to_string();
                                        if mid.is_empty() || !seen_mids.insert(mid.clone()) {
                                            continue;
                                        }
                                        let role = if mid == creator_id {
                                            GroupRole::Owner
                                        } else if admin_ids.contains(&mid) {
                                            GroupRole::Deputy
                                        } else {
                                            GroupRole::Member
                                        };
                                        let display_name = if mid == session.uid {
                                            format!("{} (Bạn)", session.display_name)
                                        } else {
                                            friend_name_map
                                                .get(&mid)
                                                .cloned()
                                                .unwrap_or_else(|| "Thành viên".to_string())
                                        };
                                        members.push(GroupMember {
                                            id: mid,
                                            display_name,
                                            role,
                                            is_online: true,
                                            avatar_color: 0x0068FF,
                                        });
                                    }
                                }
                            }

                            let my_role = if session.uid == creator_id {
                                GroupRole::Owner
                            } else if admin_ids.contains(&session.uid) {
                                GroupRole::Deputy
                            } else {
                                GroupRole::Member
                            };

                            let unread_ts = unread_ts_map.get(gid).copied();
                            let ts_val = unread_ts.unwrap_or(1);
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
                                    topic: ginfo["desc"]
                                        .as_str()
                                        .filter(|s| !s.trim().is_empty())
                                        .map(str::to_owned),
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

        threads.extend(friend_threads);
        Ok(threads)
    }

    /// Phân giải tên hiển thị thật của danh sách thành viên trong Nhóm qua `/api/social/group/members`.
    pub async fn fetch_group_member_profiles(
        &self,
        session: &PersistedZaloSession,
        member_ids: &[String],
    ) -> HashMap<String, String> {
        let mut resolved = HashMap::new();
        let Some(profile_host) = session.service_endpoint("profile") else {
            return resolved;
        };

        for chunk in member_ids.chunks(80) {
            let mapped: Vec<String> = chunk
                .iter()
                .map(|id| {
                    if id.contains('_') {
                        id.clone()
                    } else {
                        format!("{id}_0")
                    }
                })
                .collect();
            let params = json!({ "friend_pversion_map": mapped });
            let Ok(enc_p) = encode_zalo_aes(&session.secret_key_b64, &params.to_string()) else {
                continue;
            };
            let Ok(mut url) = url::Url::parse(&format!("{profile_host}/api/social/group/members"))
            else {
                continue;
            };
            url.query_pairs_mut()
                .append_pair("zpw_ver", &session.api_version.to_string())
                .append_pair("zpw_type", &session.api_type.to_string())
                .append_pair("params", &enc_p);

            if let Ok(val) = self.call_encrypted_get(session, url.as_str()).await
                && let Some(profiles) = val["profiles"].as_object()
            {
                for (raw_uid, pinfo) in profiles {
                    let clean_uid = raw_uid.split('_').next().unwrap_or(raw_uid).to_string();
                    if let Some(dname) = pinfo["displayName"]
                        .as_str()
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| pinfo["zaloName"].as_str().filter(|s| !s.trim().is_empty()))
                    {
                        resolved.insert(clean_uid, dname.to_string());
                    }
                }
            }
        }
        resolved
    }

    /// Tải một trang lịch sử tin nhắn từ dịch vụ đám mây của Zalo (`group_cloud_message`):
    /// - Hỗ trợ cả **Cloud của tôi** (`thread_id == "dm-my-cloud"` -> `isOA = 1`, `groupId = session.uid`)
    /// - Và toàn bộ **Nhóm trò chuyện** (`/api/cm/getrecentv2`, tự động chuyển tiếp sang `/api/cm/getoldv2` nếu kho nóng trống!).
    pub async fn fetch_cloud_messages(
        &self,
        session: &PersistedZaloSession,
        thread_id: &str,
        last_msg_id: Option<&str>,
        is_old: bool,
    ) -> Result<CloudMessagePage, ZaloClientError> {
        let first_page = self
            .fetch_cloud_messages_single_step(session, thread_id, last_msg_id, is_old)
            .await?;

        // Nếu trang getrecentv2 trống nhưng máy chủ báo còn tin trong kho cũ (isOld == 1 hoặc hasMore == 1),
        // tự động nối sang getoldv2 ngay lập tức để nhóm không bao giờ bị hiển thị trống!
        if !is_old
            && first_page.messages.is_empty()
            && (first_page.next_is_old || first_page.has_more)
        {
            return self
                .fetch_cloud_messages_single_step(
                    session,
                    thread_id,
                    first_page.next_last_msg_id.as_deref(),
                    true,
                )
                .await;
        }

        Ok(first_page)
    }

    async fn fetch_cloud_messages_single_step(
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
        let mut messages: Vec<ChatMessage> = Vec::new();
        let mut cli_ids: Vec<(String, String, i64)> = Vec::new();

        if let Some(arr) = data_obj["groupMsgs"].as_array() {
            for raw in arr {
                if let Some(item) =
                    parse_zalo_raw_message(raw, is_group_parse, &session.uid, Some(thread_id))
                {
                    if let Some(cid) = item.cli_msg_id {
                        cli_ids.push((item.message.id.clone(), cid, item.message.timestamp_ms));
                    }
                    messages.push(item.message);
                }
            }
        }

        messages.sort_by_key(|m| m.timestamp_ms);

        let has_more = value_to_i64(&data_obj["hasMore"]).unwrap_or(0) == 1;
        let next_is_old = value_to_i64(&data_obj["isOld"]).unwrap_or(0) == 1;
        let next_last_msg_id = value_to_string(&data_obj["lastMsgId"]).filter(|s| s != "0");

        Ok(CloudMessagePage {
            messages,
            cli_ids,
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

    /// Tải bộ nhãn dán Sticker thật từ máy chủ gợi ý của Zalo để đảm bảo 100% `stickerId` hợp lệ khi gửi.
    pub async fn fetch_live_sticker_packs(
        &self,
        session: &PersistedZaloSession,
    ) -> Vec<StickerPack> {
        let Some(sticker_host) = session.service_endpoint("sticker") else {
            return Vec::new();
        };
        let categories = [
            ("Xin chào & Thân thiện", "👋", "xin chào", 0xF59E0B_u32),
            ("Công việc & Đồng ý", "👍", "ok cảm ơn", 0x0068FF_u32),
            ("Vui vẻ & Hài hước", "😄", "haha vui", 0x10B981_u32),
        ];

        let mut packs = Vec::new();
        for (idx, (pack_title, icon_emj, keyword, accent)) in categories.into_iter().enumerate() {
            let p = json!({
                "keyword": keyword,
                "gif": 1,
                "guggy": 0,
                "imei": session.imei,
            });
            let Ok(enc_p) = encode_zalo_aes(&session.secret_key_b64, &p.to_string()) else {
                continue;
            };
            let Ok(mut suggest_url) = url::Url::parse(&format!(
                "{sticker_host}/api/message/sticker/suggest/stickers"
            )) else {
                continue;
            };
            suggest_url
                .query_pairs_mut()
                .append_pair("zpw_ver", &session.api_version.to_string())
                .append_pair("zpw_type", &session.api_type.to_string())
                .append_pair("params", &enc_p);

            let Ok(sugg_val) = self.call_encrypted_get(session, suggest_url.as_str()).await else {
                continue;
            };
            let Some(sugg_arr) = sugg_val["sugg_sticker"].as_array() else {
                continue;
            };

            let mut items = Vec::new();
            for st_raw in sugg_arr.iter().take(6) {
                let sid = value_to_i64(&st_raw["sticker_id"])
                    .or_else(|| value_to_i64(&st_raw["id"]))
                    .unwrap_or(0) as u32;
                if sid == 0 {
                    continue;
                }
                let detail = self.fetch_single_sticker_detail(session, sticker_host, sid).await;
                let (cate_id, st_type, text_lbl, sprite_url) = detail.unwrap_or_else(|| {
                    (
                        value_to_i64(&st_raw["cate_id"]).unwrap_or(1) as u32,
                        value_to_i64(&st_raw["type"]).unwrap_or(7) as u32,
                        keyword.to_string(),
                        None,
                    )
                });
                if cate_id == 0 {
                    continue;
                }
                items.push(StickerItem {
                    sticker_id: sid,
                    cate_id,
                    sticker_type: st_type.max(1),
                    pack_name: pack_title.to_string(),
                    label: text_lbl,
                    emoji_art: icon_emj.to_string(),
                    accent_color: accent,
                    sprite_url,
                });
            }

            if !items.is_empty() {
                packs.push(StickerPack {
                    cate_id: (idx as u32) + 1,
                    name: pack_title.to_string(),
                    icon_emoji: icon_emj.to_string(),
                    stickers: items,
                });
            }
        }
        packs
    }

    async fn fetch_single_sticker_detail(
        &self,
        session: &PersistedZaloSession,
        sticker_host: &str,
        sticker_id: u32,
    ) -> Option<(u32, u32, String, Option<String>)> {
        let enc = encode_zalo_aes(
            &session.secret_key_b64,
            &json!({ "sid": sticker_id }).to_string(),
        )
        .ok()?;
        let mut url =
            url::Url::parse(&format!("{sticker_host}/api/message/sticker/sticker_detail")).ok()?;
        url.query_pairs_mut()
            .append_pair("zpw_ver", &session.api_version.to_string())
            .append_pair("zpw_type", &session.api_type.to_string())
            .append_pair("params", &enc);
        let d = self.call_encrypted_get(session, url.as_str()).await.ok()?;
        let cate_id = value_to_i64(&d["cateId"]).unwrap_or(0) as u32;
        let st_type = value_to_i64(&d["type"]).unwrap_or(7) as u32;
        let label = d["text"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Nhãn dán Zalo")
            .to_string();
        let sprite_url = d["stickerUrl"]
            .as_str()
            .or_else(|| d["stickerSpriteUrl"].as_str())
            .map(str::to_owned);
        Some((cate_id, st_type, label, sprite_url))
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
                    let clean = id
                        .strip_prefix('g')
                        .or_else(|| id.strip_prefix('u'))
                        .unwrap_or(&id)
                        .to_string();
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
                            let clean = id
                                .strip_prefix('g')
                                .or_else(|| id.strip_prefix('u'))
                                .unwrap_or(&id)
                                .to_string();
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

    /// Gửi tin nhắn văn bản (tự định tuyến 1-1 / Nhóm / Reply Quote chuẩn `cliMsgId` + `qmsgAttach` / `@mention`).
    /// Trả về `(msg_id, cli_msg_id)`.
    #[allow(clippy::too_many_arguments)]
    pub async fn send_text_message(
        &self,
        session: &PersistedZaloSession,
        thread_id: &str,
        is_group: bool,
        text: &str,
        mentions: &[MentionSpan],
        quote: Option<&QuotedMessage>,
        quote_meta: Option<(&str, i64)>,
    ) -> Result<(String, String), ZaloClientError> {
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
                let (q_cli_id, q_ts) =
                    quote_meta.unwrap_or((q.msg_id.as_str(), client_id as i64));
                let q_owner = if q.sender_id.is_empty() || q.sender_id == "u-self" {
                    session.uid.as_str()
                } else {
                    q.sender_id.as_str()
                };
                let default_attach = json!({
                    "properties": {
                        "color": 0,
                        "size": 0,
                        "type": 0,
                        "subType": 0,
                        "ext": "{\"shouldParseLinkOrContact\":0}"
                    }
                })
                .to_string();

                let mut obj = json!({
                    "grid": target_id,
                    "message": text,
                    "clientId": client_id,
                    "visibility": 0,
                    "ttl": 0,
                    "qmsgOwner": q_owner,
                    "qmsgId": q.msg_id,
                    "qmsgCliId": q_cli_id,
                    "qmsgType": 1,
                    "qmsgTs": q_ts,
                    "qmsg": q.snippet,
                    "qmsgAttach": default_attach,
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
                let (q_cli_id, q_ts) =
                    quote_meta.unwrap_or((q.msg_id.as_str(), client_id as i64));
                let q_owner = if q.sender_id.is_empty() || q.sender_id == "u-self" {
                    session.uid.as_str()
                } else {
                    q.sender_id.as_str()
                };
                (
                    format!("{chat_host}/api/message/quote?nretry=0&zpw_ver={ver}&zpw_type={tp}"),
                    json!({
                        "toid": target_id,
                        "message": text,
                        "clientId": client_id,
                        "imei": session.imei,
                        "ttl": 0,
                        "qmsgOwner": q_owner,
                        "qmsgId": q.msg_id,
                        "qmsgCliId": q_cli_id,
                        "qmsgType": 1,
                        "qmsgTs": q_ts,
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
        let msg_id = value_to_string(&data["msgId"]).unwrap_or_else(|| client_id.to_string());
        Ok((msg_id, client_id.to_string()))
    }

    /// Tải ảnh lên máy chủ Zalo (`photo_original/upload`) và gửi trực tiếp vào hội thoại (`photo_original/send`).
    #[allow(clippy::too_many_arguments)]
    pub async fn upload_and_send_photo(
        &self,
        session: &PersistedZaloSession,
        thread_id: &str,
        is_group: bool,
        file_name: &str,
        width: u32,
        height: u32,
        png_bytes: Vec<u8>,
        caption: Option<&str>,
    ) -> Result<(String, String, Option<String>), ZaloClientError> {
        let file_host = session
            .service_endpoint("file")
            .ok_or_else(|| ZaloClientError::Protocol("Thiếu service endpoint file".into()))?;
        let ver = session.api_version;
        let tp = session.api_type;
        let target_id = if thread_id == "dm-my-cloud" {
            session.uid.as_str()
        } else {
            thread_id
        };
        let scope = if is_group { "group" } else { "message" };
        let type_param = if is_group { "11" } else { "2" };
        let client_id = now_unix_ms();
        let total_size = png_bytes.len();
        let safe_name = if file_name.trim().is_empty() {
            "image.png"
        } else {
            file_name.trim()
        };

        let mut upload_params = json!({
            "totalChunk": 1,
            "fileName": safe_name,
            "clientId": client_id,
            "totalSize": total_size,
            "imei": session.imei,
            "isE2EE": 0,
            "jxl": 0,
            "chunkId": 1,
        });
        if is_group {
            upload_params["grid"] = json!(target_id);
        } else {
            upload_params["toid"] = json!(target_id);
        }

        let enc_up = encode_zalo_aes(&session.secret_key_b64, &upload_params.to_string())?;
        let mut up_url =
            url::Url::parse(&format!("{file_host}/api/{scope}/photo_original/upload"))
                .map_err(|e| ZaloClientError::Protocol(e.to_string()))?;
        up_url
            .query_pairs_mut()
            .append_pair("zpw_ver", &ver.to_string())
            .append_pair("zpw_type", &tp.to_string())
            .append_pair("type", type_param)
            .append_pair("params", &enc_up);

        let part = MultipartPart::bytes(png_bytes)
            .file_name(safe_name.to_string())
            .mime_str("application/octet-stream")
            .map_err(|e| ZaloClientError::Protocol(e.to_string()))?;
        let form = MultipartForm::new().part("chunkContent", part);

        let up_str = up_url.to_string();
        let mut hdrs = self.headers_for(&up_str, "https://chat.zalo.me/", Some("https://chat.zalo.me"));
        hdrs.remove(CONTENT_TYPE);
        let up_resp = self
            .http
            .post(up_url)
            .headers(hdrs)
            .multipart(form)
            .send()
            .await?;
        let up_outer: Value = up_resp.json().await?;
        let up_data = self.unwrap_encrypted_envelope(session, &up_outer)?;

        let photo_id = value_to_string(&up_data["photoId"])
            .ok_or_else(|| ZaloClientError::Protocol("Máy chủ không trả về photoId".into()))?;
        let normal_url = up_data["normalUrl"].as_str().unwrap_or("").to_string();
        let hd_url = up_data["hdUrl"].as_str().unwrap_or(&normal_url).to_string();
        let thumb_url = up_data["thumbUrl"]
            .as_str()
            .unwrap_or(&normal_url)
            .to_string();

        let send_client_id = client_id + 1;
        let mut send_params = json!({
            "photoId": photo_id,
            "clientId": send_client_id.to_string(),
            "desc": caption.unwrap_or(""),
            "width": width,
            "height": height,
            "rawUrl": normal_url,
            "hdUrl": hd_url,
            "thumbUrl": thumb_url,
            "hdSize": total_size.to_string(),
            "zsource": -1,
            "ttl": 0,
            "jcp": "{\"convertible\":\"jxl\"}",
        });
        if is_group {
            send_params["grid"] = json!(target_id);
            send_params["oriUrl"] = json!(normal_url);
        } else {
            send_params["toid"] = json!(target_id);
            send_params["normalUrl"] = json!(normal_url);
        }

        let send_url = format!(
            "{file_host}/api/{scope}/photo_original/send?zpw_ver={ver}&zpw_type={tp}&nretry=0"
        );
        let send_res = self
            .call_encrypted_post_form(session, &send_url, &send_params)
            .await?;
        let msg_id =
            value_to_string(&send_res["msgId"]).unwrap_or_else(|| send_client_id.to_string());
        let remote_opt = (!normal_url.is_empty()).then_some(normal_url);
        Ok((msg_id, send_client_id.to_string(), remote_opt))
    }

    /// Tải các mảnh (chunk 2 MB) của tệp đính kèm lên dịch vụ `asyncfile/upload` của Zalo.
    pub async fn upload_file_chunks(
        &self,
        session: &PersistedZaloSession,
        thread_id: &str,
        is_group: bool,
        file_name: &str,
        raw_bytes: &[u8],
    ) -> Result<UploadedFilePending, ZaloClientError> {
        let file_host = session
            .service_endpoint("file")
            .ok_or_else(|| ZaloClientError::Protocol("Thiếu service endpoint file".into()))?;
        let ver = session.api_version;
        let tp = session.api_type;
        let target_id = if thread_id == "dm-my-cloud" {
            session.uid.as_str()
        } else {
            thread_id
        };
        let scope = if is_group { "group" } else { "message" };
        let type_param = if is_group { "11" } else { "2" };

        const CHUNK_SIZE: usize = 2 * 1024 * 1024;
        let total_size = raw_bytes.len();
        let total_chunks = total_size.div_ceil(CHUNK_SIZE).max(1);
        let client_id = now_unix_ms();

        let mut md5_hasher = Md5::new();
        md5_hasher.update(raw_bytes);
        let checksum_hex: String = md5_hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();

        let mut last_file_id = String::new();
        let mut last_client_file_id = client_id;
        let mut direct_url: Option<String> = None;

        for (idx, chunk) in raw_bytes.chunks(CHUNK_SIZE).enumerate() {
            let chunk_id = idx + 1;
            let mut p = json!({
                "totalChunk": total_chunks,
                "fileName": file_name,
                "clientId": client_id,
                "totalSize": total_size,
                "imei": session.imei,
                "isE2EE": 0,
                "jxl": 0,
                "chunkId": chunk_id,
            });
            if is_group {
                p["grid"] = json!(target_id);
            } else {
                p["toid"] = json!(target_id);
            }

            let enc = encode_zalo_aes(&session.secret_key_b64, &p.to_string())?;
            let mut up_url =
                url::Url::parse(&format!("{file_host}/api/{scope}/asyncfile/upload"))
                    .map_err(|e| ZaloClientError::Protocol(e.to_string()))?;
            up_url
                .query_pairs_mut()
                .append_pair("zpw_ver", &ver.to_string())
                .append_pair("zpw_type", &tp.to_string())
                .append_pair("type", type_param)
                .append_pair("params", &enc);

            let part = MultipartPart::bytes(chunk.to_vec())
                .file_name(file_name.to_string())
                .mime_str("application/octet-stream")
                .map_err(|e| ZaloClientError::Protocol(e.to_string()))?;
            let form = MultipartForm::new().part("chunkContent", part);

            let up_str = up_url.to_string();
            let mut hdrs =
                self.headers_for(&up_str, "https://chat.zalo.me/", Some("https://chat.zalo.me"));
            hdrs.remove(CONTENT_TYPE);
            let resp = self
                .http
                .post(up_url)
                .headers(hdrs)
                .multipart(form)
                .send()
                .await?;
            let outer: Value = resp.json().await?;
            let res_data = self.unwrap_encrypted_envelope(session, &outer)?;

            if let Some(fid) = value_to_string(&res_data["fileId"]).filter(|s| s != "-1") {
                last_file_id = fid;
            }
            if let Some(cfid) = value_to_i64(&res_data["clientFileId"]) {
                last_client_file_id = cfid as u64;
            }
            if let Some(u) = res_data["fileUrl"]
                .as_str()
                .or_else(|| res_data["url"].as_str())
                .filter(|s| !s.is_empty())
            {
                direct_url = Some(u.to_string());
            }
        }

        if last_file_id.is_empty() {
            return Err(ZaloClientError::Protocol(
                "Máy chủ Zalo không trả về fileId sau khi tải tệp lên".into(),
            ));
        }

        Ok(UploadedFilePending {
            file_id: last_file_id,
            client_file_id: last_client_file_id,
            checksum_hex,
            direct_file_url: direct_url,
        })
    }

    /// Hoàn tất gửi thông điệp tệp đính kèm (`asyncfile/msg`) sau khi nhận `fileUrl`.
    #[allow(clippy::too_many_arguments)]
    pub async fn send_uploaded_file_message(
        &self,
        session: &PersistedZaloSession,
        thread_id: &str,
        is_group: bool,
        file_id: &str,
        file_url: &str,
        file_name: &str,
        extension: &str,
        total_size: u64,
        client_file_id: u64,
        checksum_hex: &str,
    ) -> Result<(String, String), ZaloClientError> {
        let file_host = session
            .service_endpoint("file")
            .ok_or_else(|| ZaloClientError::Protocol("Thiếu service endpoint file".into()))?;
        let ver = session.api_version;
        let tp = session.api_type;
        let target_id = if thread_id == "dm-my-cloud" {
            session.uid.as_str()
        } else {
            thread_id
        };
        let scope = if is_group { "group" } else { "message" };

        let mut p = json!({
            "fileId": file_id,
            "checksum": checksum_hex,
            "checksumSha": "",
            "extention": extension.to_ascii_lowercase(),
            "totalSize": total_size,
            "fileName": file_name,
            "clientId": client_file_id,
            "fType": 1,
            "fileCount": 0,
            "fdata": "{}",
            "fileUrl": file_url,
            "zsource": -1,
            "ttl": 0,
        });
        if is_group {
            p["grid"] = json!(target_id);
        } else {
            p["toid"] = json!(target_id);
        }

        let send_url =
            format!("{file_host}/api/{scope}/asyncfile/msg?zpw_ver={ver}&zpw_type={tp}&nretry=0");
        let data = self.call_encrypted_post_form(session, &send_url, &p).await?;
        let msg_id =
            value_to_string(&data["msgId"]).unwrap_or_else(|| client_file_id.to_string());
        Ok((msg_id, client_file_id.to_string()))
    }

    /// Gửi biểu tượng cảm xúc (Reaction) chuẩn giao thức Zalo Web (sử dụng đúng cả `gMsgID` và `cMsgID`).
    pub async fn send_reaction(
        &self,
        session: &PersistedZaloSession,
        thread_id: &str,
        is_group: bool,
        msg_id: &str,
        cli_msg_id: Option<&str>,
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

        let g_id = msg_id.parse::<i64>().unwrap_or(0);
        let c_id = cli_msg_id
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(g_id);

        let inner_msg = json!({
            "rMsg": [{
                "gMsgID": g_id,
                "cMsgID": c_id,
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

    /// Gửi nhãn dán Sticker trên giao thức Zalo Web. Trả về `(msg_id, cli_msg_id)`.
    pub async fn send_sticker(
        &self,
        session: &PersistedZaloSession,
        thread_id: &str,
        is_group: bool,
        sticker: &StickerItem,
    ) -> Result<(String, String), ZaloClientError> {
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
                    "type": sticker.sticker_type.max(1),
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
                    "type": sticker.sticker_type.max(1),
                    "clientId": client_id,
                    "imei": session.imei,
                    "zsource": 101,
                    "toid": target_id,
                }),
            )
        };

        let data = self.call_encrypted_post_form(session, &url, &payload).await?;
        let msg_id = value_to_string(&data["msgId"]).unwrap_or_else(|| client_id.to_string());
        Ok((msg_id, client_id.to_string()))
    }

    /// Ghim hoặc bỏ ghim hội thoại đồng bộ trực tiếp lên máy chủ Zalo (`/api/pinconvers/updatev2`).
    pub async fn set_pinned_conversation(
        &self,
        session: &PersistedZaloSession,
        thread_id: &str,
        is_group: bool,
        pinned: bool,
    ) -> Result<(), ZaloClientError> {
        if thread_id == "dm-my-cloud" {
            return Ok(());
        }
        let host = session.service_endpoint("conversation").ok_or_else(|| {
            ZaloClientError::Protocol("Thiếu service endpoint conversation".into())
        })?;
        let prefixed = if is_group {
            format!("g{}", thread_id.strip_prefix('g').unwrap_or(thread_id))
        } else {
            format!("u{}", thread_id.strip_prefix('u').unwrap_or(thread_id))
        };
        let url = format!(
            "{host}/api/pinconvers/updatev2?zpw_ver={}&zpw_type={}",
            session.api_version, session.api_type
        );
        let payload = json!({
            "actionType": if pinned { 1 } else { 2 },
            "conversations": [prefixed],
        });
        let _ = self.call_encrypted_post_form(session, &url, &payload).await?;
        Ok(())
    }

    /// Tắt hoặc bật thông báo hội thoại trên máy chủ Zalo (`/api/social/profile/setmute`).
    pub async fn set_mute_conversation(
        &self,
        session: &PersistedZaloSession,
        thread_id: &str,
        is_group: bool,
        muted: bool,
    ) -> Result<(), ZaloClientError> {
        if thread_id == "dm-my-cloud" {
            return Ok(());
        }
        let host = session
            .service_endpoint("profile")
            .ok_or_else(|| ZaloClientError::Protocol("Thiếu service endpoint profile".into()))?;
        let url = format!(
            "{host}/api/social/profile/setmute?zpw_ver={}&zpw_type={}",
            session.api_version, session.api_type
        );
        let payload = json!({
            "toid": thread_id,
            "duration": -1,
            "action": if muted { 1 } else { 3 },
            "startTime": now_unix_ms() / 1000,
            "muteType": if is_group { 2 } else { 1 },
            "imei": session.imei,
        });
        let _ = self.call_encrypted_post_form(session, &url, &payload).await?;
        Ok(())
    }

    /// Tạo nhóm trò chuyện thật trên máy chủ Zalo (`/api/group/create/v2`). Trả về `groupId` mới.
    pub async fn create_remote_group(
        &self,
        session: &PersistedZaloSession,
        group_name: &str,
        member_uids: &[String],
    ) -> Result<String, ZaloClientError> {
        let host = session
            .service_endpoint("group")
            .ok_or_else(|| ZaloClientError::Protocol("Thiếu service endpoint group".into()))?;
        let types: Vec<i32> = member_uids.iter().map(|_| -1).collect();
        let params = json!({
            "clientId": now_unix_ms(),
            "gname": group_name,
            "gdesc": Value::Null,
            "members": member_uids,
            "membersTypes": types,
            "nameChanged": i32::from(!group_name.trim().is_empty()),
            "createLink": 1,
            "clientLang": "vi",
            "imei": session.imei,
            "zsource": 601,
        });
        let enc = encode_zalo_aes(&session.secret_key_b64, &params.to_string())?;
        let mut url = url::Url::parse(&format!("{host}/api/group/create/v2"))
            .map_err(|e| ZaloClientError::Protocol(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("zpw_ver", &session.api_version.to_string())
            .append_pair("zpw_type", &session.api_type.to_string())
            .append_pair("params", &enc);

        let url_str = url.to_string();
        let resp = self
            .http
            .post(url)
            .headers(self.headers_for(
                &url_str,
                "https://chat.zalo.me/",
                Some("https://chat.zalo.me"),
            ))
            .body(String::new())
            .send()
            .await?;
        let outer: Value = resp.json().await?;
        let data = self.unwrap_encrypted_envelope(session, &outer)?;
        value_to_string(&data["groupId"])
            .ok_or_else(|| ZaloClientError::Protocol("Không nhận được groupId khi tạo nhóm".into()))
    }

    /// Mời thêm thành viên vào Nhóm trên máy chủ Zalo (`/api/group/invite/v2`).
    pub async fn invite_users_to_group(
        &self,
        session: &PersistedZaloSession,
        group_id: &str,
        member_uids: &[String],
    ) -> Result<(), ZaloClientError> {
        let host = session
            .service_endpoint("group")
            .ok_or_else(|| ZaloClientError::Protocol("Thiếu service endpoint group".into()))?;
        let url = format!(
            "{host}/api/group/invite/v2?zpw_ver={}&zpw_type={}",
            session.api_version, session.api_type
        );
        let types: Vec<i32> = member_uids.iter().map(|_| -1).collect();
        let payload = json!({
            "grid": group_id,
            "members": member_uids,
            "memberTypes": types,
            "imei": session.imei,
            "clientLang": "vi",
        });
        let _ = self.call_encrypted_post_form(session, &url, &payload).await?;
        Ok(())
    }

    /// Mời thành viên rời khỏi Nhóm trên máy chủ Zalo (`/api/group/kickout`).
    pub async fn kick_user_from_group(
        &self,
        session: &PersistedZaloSession,
        group_id: &str,
        member_uid: &str,
    ) -> Result<(), ZaloClientError> {
        let host = session
            .service_endpoint("group")
            .ok_or_else(|| ZaloClientError::Protocol("Thiếu service endpoint group".into()))?;
        let url = format!(
            "{host}/api/group/kickout?zpw_ver={}&zpw_type={}",
            session.api_version, session.api_type
        );
        let payload = json!({
            "grid": group_id,
            "members": [member_uid],
            "imei": session.imei,
        });
        let _ = self.call_encrypted_post_form(session, &url, &payload).await?;
        Ok(())
    }

    /// Bổ nhiệm hoặc gỡ quyền Phó nhóm (`/api/group/admins/add` hoặc `/api/group/admins/remove`).
    pub async fn set_group_deputy(
        &self,
        session: &PersistedZaloSession,
        group_id: &str,
        member_uid: &str,
        is_deputy: bool,
    ) -> Result<(), ZaloClientError> {
        let host = session
            .service_endpoint("group")
            .ok_or_else(|| ZaloClientError::Protocol("Thiếu service endpoint group".into()))?;
        let action = if is_deputy { "add" } else { "remove" };
        let payload = json!({
            "grid": group_id,
            "members": [member_uid],
            "imei": session.imei,
        });
        let enc = encode_zalo_aes(&session.secret_key_b64, &payload.to_string())?;
        let mut url = url::Url::parse(&format!("{host}/api/group/admins/{action}"))
            .map_err(|e| ZaloClientError::Protocol(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("zpw_ver", &session.api_version.to_string())
            .append_pair("zpw_type", &session.api_type.to_string())
            .append_pair("params", &enc);
        let _ = self.call_encrypted_get(session, url.as_str()).await?;
        Ok(())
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
