use std::time::Duration;

use deplao_core::{
    ChatMessage, ConnectionStatus, DeliveryStatus, FileAttachment, FileTransferState, MentionSpan,
    MessageContent, PhotoAttachment, QuotedMessage, ReactionSummary, StickerItem, ZaloReaction,
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::{COOKIE, ORIGIN, USER_AGENT};
use tokio_tungstenite::tungstenite::http::{HeaderValue, Request};

use crate::zalo::client::now_unix_ms;
use crate::zalo::crypto::decode_ws_event_payload;
use crate::zalo::session::PersistedZaloSession;

/// Một tin nhắn Zalo đã phân giải từ JSON giao thức WebSocket hoặc Cloud History.
#[derive(Debug, Clone)]
pub struct SyncedZaloMessage {
    pub thread_id: String,
    pub is_group: bool,
    pub peer_display_name: Option<String>,
    pub cli_msg_id: Option<String>,
    pub message: ChatMessage,
}

/// Sự kiện đồng bộ từ WebSocket Zalo đẩy về vòng lặp quản lý SQLite `ChatStore`.
#[derive(Debug, Clone)]
pub enum WsSyncSignal {
    ConnectionChanged(ConnectionStatus),
    HistoricalBatch {
        items: Vec<SyncedZaloMessage>,
    },
    LiveMessage(Box<SyncedZaloMessage>),
    ReactionUpdated {
        thread_id: String,
        msg_id: String,
        reaction: ReactionSummary,
    },
    Typing {
        thread_id: String,
        typing_users: Vec<String>,
    },
    FileUploadDone {
        file_id: String,
        file_url: String,
    },
}

/// Xây dựng frame nhị phân chuẩn 4-byte header của Zalo WebSocket:
/// `[version: u8 = 1, cmd_lo: u8, cmd_hi: u8, sub_cmd: u8, ...utf8_json]`.
pub fn encode_ws_binary_frame(cmd: u16, sub_cmd: u8, json_payload: &Value) -> Vec<u8> {
    let payload_str = json_payload.to_string();
    let cmd_bytes = cmd.to_le_bytes();
    let mut frame = Vec::with_capacity(4 + payload_str.len());
    frame.push(1);
    frame.push(cmd_bytes[0]);
    frame.push(cmd_bytes[1]);
    frame.push(sub_cmd);
    frame.extend_from_slice(payload_str.as_bytes());
    frame
}

/// Phân tách header 4 byte của frame nhị phân Zalo WebSocket.
pub fn parse_ws_binary_header(buf: &[u8]) -> Option<(u8, u16, u8, &str)> {
    if buf.len() < 4 {
        return None;
    }
    let version = buf[0];
    let cmd = u16::from_le_bytes([buf[1], buf[2]]);
    let sub_cmd = buf[3];
    let body_str = std::str::from_utf8(&buf[4..]).ok()?;
    Some((version, cmd, sub_cmd, body_str))
}

/// Tạo HTTP Upgrade `Request` an toàn với hằng số `HeaderName` chuẩn (`ORIGIN`, `USER_AGENT`, `COOKIE`).
pub fn build_ws_client_request(
    full_ws_url: &str,
    user_agent: &str,
    cookie_header: &str,
) -> Option<Request<()>> {
    let mut req = full_ws_url.into_client_request().ok()?;
    let headers = req.headers_mut();
    headers.insert(ORIGIN, HeaderValue::from_static("https://chat.zalo.me"));
    if let Ok(ua) = HeaderValue::from_str(user_agent) {
        headers.insert(USER_AGENT, ua);
    }
    if !cookie_header.trim().is_empty()
        && let Ok(ck) = HeaderValue::from_str(cookie_header)
    {
        headers.insert(COOKIE, ck);
    }
    Some(req)
}

/// Vòng lặp lắng nghe và đồng bộ tin nhắn trên Zalo WebSocket:
/// - Tự động trao đổi khóa `cipher_key` (`cmd == 1, sub_cmd == 1`), sau đó yêu cầu ngay gói tin nhắn gần đây
///   (`cmd == 510` cho 1-1/Cloud và `cmd == 511` cho Nhóm) để đồng bộ lịch sử lên máy tính.
/// - Bắn Heartbeat Ping định kỳ (`cmd == 2, sub_cmd == 1`).
/// - Phát hiện sự kiện mở trùng Zalo Web (`cmd == 3000` hoặc mã đóng `3000`/`3003`) -> dừng reconnect để bảo vệ tài khoản.
/// - Tự động kết nối lại theo cấp số nhân (Exponential Backoff) khi đứt mạng thông thường.
pub async fn run_zalo_ws_listener(
    session: PersistedZaloSession,
    sync_tx: mpsc::UnboundedSender<WsSyncSignal>,
    mut stop_rx: watch::Receiver<bool>,
) {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    if session.ws_urls.is_empty() {
        return;
    }

    let mut attempt: u32 = 0;

    loop {
        if *stop_rx.borrow() {
            break;
        }

        let ws_base = &session.ws_urls[(attempt as usize) % session.ws_urls.len()];
        let sep = if ws_base.contains('?') { '&' } else { '?' };
        let full_ws_url = format!(
            "{ws_base}{sep}t={}&zpw_ver={}&zpw_type={}",
            now_unix_ms(),
            session.api_version,
            session.api_type
        );

        let Some(req) =
            build_ws_client_request(&full_ws_url, &session.user_agent, &session.cookie_header)
        else {
            break;
        };

        match tokio_tungstenite::connect_async(req).await {
            Ok((mut ws_stream, _resp)) => {
                if *stop_rx.borrow() {
                    let _ = ws_stream.close(None).await;
                    break;
                }
                attempt = 0;
                let _ = sync_tx.send(WsSyncSignal::ConnectionChanged(
                    ConnectionStatus::ConnectedZalo,
                ));

                let (mut ws_sink, mut ws_source) = ws_stream.split();
                let mut cipher_key_b64: Option<String> = None;
                let mut req_seq: u64 = 0;
                let mut old_dm_pages: u8 = 0;
                let mut old_grp_pages: u8 = 0;

                let mut ping_ticker = tokio::time::interval(Duration::from_millis(
                    session.ping_interval_ms.max(15_000),
                ));
                // Bỏ qua nhịp tick 0ms đầu tiên trước khi bắt tay xong
                ping_ticker.tick().await;

                let mut duplicate_session_detected = false;

                loop {
                    tokio::select! {
                        changed = stop_rx.changed() => {
                            if changed.is_err() || *stop_rx.borrow() {
                                let _ = ws_sink.close().await;
                                return;
                            }
                        }
                        _ = ping_ticker.tick(), if cipher_key_b64.is_some() => {
                            let ping_frame = encode_ws_binary_frame(2, 1, &json!({ "eventId": now_unix_ms() }));
                            if ws_sink.send(WsMessage::Binary(ping_frame.into())).await.is_err() {
                                break;
                            }
                        }
                        incoming = ws_source.next() => {
                            let Some(Ok(msg)) = incoming else {
                                break;
                            };
                            match msg {
                                WsMessage::Binary(bytes) => {
                                    if let Some((_ver, cmd, sub_cmd, json_str)) = parse_ws_binary_header(&bytes) {
                                        if cmd == 1 && sub_cmd == 1 {
                                            if let Ok(handshake) = serde_json::from_str::<Value>(json_str)
                                                && let Some(k) = handshake["key"].as_str()
                                            {
                                                let first_handshake = cipher_key_b64.is_none();
                                                cipher_key_b64 = Some(k.to_string());

                                                // Ngay khi có cipher_key, yêu cầu đồng bộ tin nhắn gần đây cho cả 1-1/Cloud (510) và Nhóm (511)
                                                if first_handshake {
                                                    let dm_req = encode_ws_binary_frame(
                                                        510,
                                                        1,
                                                        &json!({
                                                            "first": true,
                                                            "lastId": Value::Null,
                                                            "preIds": [],
                                                            "req_id": format!("req_{req_seq}")
                                                        }),
                                                    );
                                                    req_seq += 1;
                                                    let grp_req = encode_ws_binary_frame(
                                                        511,
                                                        1,
                                                        &json!({
                                                            "first": true,
                                                            "lastId": Value::Null,
                                                            "preIds": [],
                                                            "req_id": format!("req_{req_seq}")
                                                        }),
                                                    );
                                                    req_seq += 1;
                                                    let _ = ws_sink.send(WsMessage::Binary(dm_req.into())).await;
                                                    let _ = ws_sink.send(WsMessage::Binary(grp_req.into())).await;
                                                }
                                            }
                                        } else if cmd == 3000 {
                                            duplicate_session_detected = true;
                                            break;
                                        } else if let Some(next_page_frame) = handle_decoded_ws_command(
                                            cmd,
                                            sub_cmd,
                                            json_str,
                                            cipher_key_b64.as_deref(),
                                            &session.uid,
                                            &sync_tx,
                                            &mut req_seq,
                                            &mut old_dm_pages,
                                            &mut old_grp_pages,
                                        ) {
                                            let _ = ws_sink.send(WsMessage::Binary(next_page_frame.into())).await;
                                        }
                                    }
                                }
                                WsMessage::Close(close_opt) => {
                                    if let Some(frame) = close_opt {
                                        let code: u16 = frame.code.into();
                                        if code == 3000 || code == 3003 {
                                            duplicate_session_detected = true;
                                        }
                                    }
                                    break;
                                }
                                _ => {}
                            }
                        }
                    }
                }

                if duplicate_session_detected {
                    let _ = sync_tx.send(WsSyncSignal::ConnectionChanged(
                        ConnectionStatus::SessionConflict,
                    ));
                    return;
                }
            }
            Err(err) => {
                tracing::warn!("Kết nối Zalo WebSocket thất bại: {err}");
            }
        }

        attempt = attempt.saturating_add(1);
        let _ = sync_tx.send(WsSyncSignal::ConnectionChanged(
            ConnectionStatus::Reconnecting { attempt },
        ));

        // Exponential backoff an toàn (từ 2s tối đa 30s)
        let delay_secs = (2u64 << attempt.min(4)).min(30);
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(delay_secs)) => {}
            _ = stop_rx.changed() => {
                if *stop_rx.borrow() {
                    break;
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_decoded_ws_command(
    cmd: u16,
    _sub_cmd: u8,
    outer_json_str: &str,
    cipher_key_b64: Option<&str>,
    self_uid: &str,
    sync_tx: &mpsc::UnboundedSender<WsSyncSignal>,
    req_seq: &mut u64,
    old_dm_pages: &mut u8,
    old_grp_pages: &mut u8,
) -> Option<Vec<u8>> {
    let outer: Value = serde_json::from_str(outer_json_str).ok()?;
    let encrypt_mode = outer["encrypt"].as_u64().unwrap_or(0) as u8;
    let data_field = outer["data"].as_str()?;
    let decoded = decode_ws_event_payload(encrypt_mode, data_field, cipher_key_b64).ok()?;
    let payload = if decoded.get("data").is_some_and(|v| !v.is_null()) {
        &decoded["data"]
    } else {
        &decoded
    };

    match cmd {
        // Tin nhắn 1-1 / Cloud thời gian thực
        501 | 551 => {
            if let Some(msgs) = payload["msgs"].as_array() {
                for raw in msgs {
                    if let Some(item) = parse_zalo_raw_message(raw, false, self_uid, None) {
                        let _ = sync_tx.send(WsSyncSignal::LiveMessage(Box::new(item)));
                    }
                }
            }
        }
        // Tin nhắn Nhóm thời gian thực
        521 => {
            if let Some(msgs) = payload["groupMsgs"].as_array() {
                for raw in msgs {
                    if let Some(item) = parse_zalo_raw_message(raw, true, self_uid, None) {
                        let _ = sync_tx.send(WsSyncSignal::LiveMessage(Box::new(item)));
                    }
                }
            }
        }
        // Đồng bộ lịch sử tin nhắn 1-1 & Cloud gần đây trên máy chủ Zalo
        510 => {
            *old_dm_pages = old_dm_pages.saturating_add(1);
            let mut batch = Vec::new();
            let mut oldest_cursor: Option<String> = None;
            if let Some(msgs) = payload["msgs"].as_array() {
                if let Some(last_raw) = msgs.last() {
                    oldest_cursor = value_to_string(&last_raw["actionId"])
                        .or_else(|| value_to_string(&last_raw["msgId"]));
                }
                for raw in msgs {
                    if let Some(item) = parse_zalo_raw_message(raw, false, self_uid, None) {
                        batch.push(item);
                    }
                }
            }
            if !batch.is_empty() {
                let _ = sync_tx.send(WsSyncSignal::HistoricalBatch { items: batch });
            }
            let has_more = value_to_i64(&payload["more"]).unwrap_or(0) == 1;
            if has_more
                && *old_dm_pages < 3
                && let Some(last_id) = oldest_cursor
            {
                let frame = encode_ws_binary_frame(
                    510,
                    1,
                    &json!({
                        "first": false,
                        "lastId": last_id,
                        "preIds": [],
                        "req_id": format!("req_{}", *req_seq)
                    }),
                );
                *req_seq += 1;
                return Some(frame);
            }
        }
        // Đồng bộ lịch sử tin nhắn Nhóm gần đây trên máy chủ Zalo
        511 => {
            *old_grp_pages = old_grp_pages.saturating_add(1);
            let mut batch = Vec::new();
            let mut oldest_cursor: Option<String> = None;
            if let Some(msgs) = payload["groupMsgs"].as_array() {
                if let Some(last_raw) = msgs.last() {
                    oldest_cursor = value_to_string(&last_raw["actionId"])
                        .or_else(|| value_to_string(&last_raw["msgId"]));
                }
                for raw in msgs {
                    if let Some(item) = parse_zalo_raw_message(raw, true, self_uid, None) {
                        batch.push(item);
                    }
                }
            }
            if !batch.is_empty() {
                let _ = sync_tx.send(WsSyncSignal::HistoricalBatch { items: batch });
            }
            let has_more = value_to_i64(&payload["more"]).unwrap_or(0) == 1;
            if has_more
                && *old_grp_pages < 3
                && let Some(last_id) = oldest_cursor
            {
                let frame = encode_ws_binary_frame(
                    511,
                    1,
                    &json!({
                        "first": false,
                        "lastId": last_id,
                        "preIds": [],
                        "req_id": format!("req_{}", *req_seq)
                    }),
                );
                *req_seq += 1;
                return Some(frame);
            }
        }
        // Sự kiện thả Reaction trực tiếp & lịch sử
        610..=612 => {
            for key in ["reacts", "reactGroups"] {
                if let Some(arr) = payload[key].as_array() {
                    let is_grp = key == "reactGroups";
                    for item in arr {
                        let parsed_content: Option<Value> = item["content"]
                            .as_str()
                            .and_then(|s| serde_json::from_str::<Value>(s).ok())
                            .or_else(|| {
                                item["content"]
                                    .is_object()
                                    .then(|| item["content"].clone())
                            });
                        if let Some(c_val) = parsed_content
                            && let Some(icon_str) = c_val["rIcon"].as_str()
                            && let Some(z_react) = ZaloReaction::from_zalo_icon(icon_str)
                        {
                            let uid_from = value_to_string(&item["uidFrom"]).unwrap_or_default();
                            let id_to = value_to_string(&item["idTo"]).unwrap_or_default();
                            let is_me = uid_from == "0" || uid_from == self_uid;
                            let tid = if is_grp {
                                id_to
                            } else if is_me && (id_to == "0" || id_to == self_uid) {
                                "dm-my-cloud".to_string()
                            } else if is_me {
                                id_to
                            } else {
                                uid_from
                            };
                            let target_mid = value_to_string(&c_val["rMsg"][0]["gMsgID"])
                                .or_else(|| value_to_string(&c_val["rMsg"][0]["cMsgID"]))
                                .unwrap_or_default();
                            if !tid.is_empty() && !target_mid.is_empty() {
                                let _ = sync_tx.send(WsSyncSignal::ReactionUpdated {
                                    thread_id: tid,
                                    msg_id: target_mid,
                                    reaction: ReactionSummary {
                                        reaction: z_react,
                                        count: 1,
                                        reacted_by_me: is_me,
                                    },
                                });
                            }
                        }
                    }
                }
            }
        }
        // Sự kiện điều khiển (hoàn tất tải tệp lên đám mây `file_done`)
        601 => {
            if let Some(controls) = payload["controls"].as_array() {
                for ctrl in controls {
                    let act_type = ctrl["content"]["act_type"].as_str().unwrap_or("");
                    if act_type == "file_done" {
                        let file_id =
                            value_to_string(&ctrl["content"]["fileId"]).unwrap_or_default();
                        let file_url = ctrl["content"]["data"]["url"]
                            .as_str()
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        if !file_id.is_empty() && !file_url.is_empty() {
                            let _ = sync_tx.send(WsSyncSignal::FileUploadDone { file_id, file_url });
                        }
                    }
                }
            }
        }
        // Sự kiện đang gõ phím (Typing)
        602 => {
            if let Some(actions) = payload["actions"].as_array() {
                for act in actions {
                    if let Some(raw_kv) = act["data"].as_str() {
                        let trimmed = raw_kv.trim();
                        let wrapped = if trimmed.starts_with('{') {
                            trimmed.to_string()
                        } else {
                            format!("{{{trimmed}}}")
                        };
                        if let Ok(kv) = serde_json::from_str::<Value>(&wrapped) {
                            let act_kind = act["act"].as_str().unwrap_or("");
                            let tid = if act_kind == "gtyping" {
                                value_to_string(&kv["gid"]).unwrap_or_default()
                            } else {
                                value_to_string(&kv["uid"]).unwrap_or_default()
                            };
                            if !tid.is_empty() {
                                let _ = sync_tx.send(WsSyncSignal::Typing {
                                    thread_id: tid,
                                    typing_users: vec!["Đang soạn".to_string()],
                                });
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }

    None
}

/// Phân giải một gói tin nhắn thô của Zalo (từ WebSocket `501`/`521`/`510`/`511` hoặc HTTP `getCloudMessage`)
/// sang cấu trúc `SyncedZaloMessage` thống nhất.
pub fn parse_zalo_raw_message(
    raw: &Value,
    is_group: bool,
    self_uid: &str,
    fallback_thread_id: Option<&str>,
) -> Option<SyncedZaloMessage> {
    let cli_msg_id = value_to_string(&raw["cliMsgId"]);
    let msg_id = value_to_string(&raw["msgId"])
        .or_else(|| value_to_string(&raw["globalMsgId"]))
        .or_else(|| cli_msg_id.clone())?;

    let raw_from = value_to_string(&raw["uidFrom"]).unwrap_or_default();
    let raw_to = value_to_string(&raw["idTo"]).unwrap_or_default();
    let is_self = raw_from == "0" || (!self_uid.is_empty() && raw_from == self_uid);

    let thread_id = if let Some(explicit_tid) = fallback_thread_id {
        explicit_tid.to_string()
    } else if is_group {
        if raw_to.is_empty() || raw_to == "0" {
            return None;
        }
        raw_to.clone()
    } else if is_self && (raw_to.is_empty() || raw_to == "0" || raw_to == self_uid) {
        "dm-my-cloud".to_string()
    } else if is_self {
        raw_to.clone()
    } else if raw_from.is_empty() || raw_from == "0" || raw_from == self_uid {
        "dm-my-cloud".to_string()
    } else {
        raw_from.clone()
    };

    if thread_id.is_empty() {
        return None;
    }

    let sender_id = if is_self {
        self_uid.to_string()
    } else {
        raw_from
    };

    let raw_dname = raw["dName"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let sender_name = if is_self {
        "Bạn".to_string()
    } else {
        raw_dname.unwrap_or("Thành viên Zalo").to_string()
    };

    let peer_display_name = if !is_group && !is_self {
        raw_dname.map(str::to_owned)
    } else {
        None
    };

    let ts_ms = value_to_i64(&raw["ts"]).unwrap_or_else(|| now_unix_ms() as i64);
    let time_label = format_vn_time_label(ts_ms);

    let mentions: Vec<MentionSpan> = raw["mentions"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|m| MentionSpan {
                    uid: value_to_string(&m["uid"]).unwrap_or_default(),
                    display_name: "@mention".to_string(),
                    offset: value_to_i64(&m["pos"]).unwrap_or(0).max(0) as usize,
                    len: value_to_i64(&m["len"]).unwrap_or(0).max(0) as usize,
                })
                .collect()
        })
        .unwrap_or_default();

    let quote = parse_zalo_quote(&raw["quote"]);
    let msg_type = raw["msgType"].as_str().unwrap_or("webchat");
    let content = parse_zalo_content(msg_type, &raw["content"], &msg_id, mentions);

    let avatar_color = deterministic_avatar_color(&sender_id);

    Some(SyncedZaloMessage {
        thread_id: thread_id.clone(),
        is_group,
        peer_display_name,
        cli_msg_id,
        message: ChatMessage {
            id: msg_id,
            thread_id,
            sender_id,
            sender_name,
            sender_avatar_color: avatar_color,
            is_self,
            timestamp_ms: ts_ms,
            time_label,
            content,
            quote,
            reactions: Vec::new(),
            status: if is_self {
                DeliveryStatus::Seen
            } else {
                DeliveryStatus::Delivered
            },
        },
    })
}

fn parse_zalo_quote(q_val: &Value) -> Option<QuotedMessage> {
    if !q_val.is_object() {
        return None;
    }
    let msg_id = value_to_string(&q_val["globalMsgId"])
        .or_else(|| value_to_string(&q_val["cliMsgId"]))
        .unwrap_or_default();
    let sender_id = value_to_string(&q_val["ownerId"]).unwrap_or_default();
    let sender_name = q_val["fromD"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Tin nhắn gốc")
        .to_string();
    let snippet = q_val["msg"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("[Đính kèm]")
        .to_string();

    Some(QuotedMessage {
        msg_id,
        sender_id,
        sender_name,
        snippet,
    })
}

fn parse_zalo_content(
    msg_type: &str,
    content_val: &Value,
    msg_id: &str,
    mentions: Vec<MentionSpan>,
) -> MessageContent {
    if content_val.is_object() && content_val.get("deleteMsg").is_some() {
        return MessageContent::Text {
            text: "Tin nhắn đã được thu hồi".to_string(),
            mentions: Vec::new(),
        };
    }

    let extra_params: Value = content_val["params"]
        .as_str()
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .unwrap_or(Value::Null);

    match msg_type {
        "chat.sticker" => {
            let sticker_id = value_to_i64(&content_val["id"]).unwrap_or(0).max(0) as u32;
            let cate_id = value_to_i64(&content_val["catId"]).unwrap_or(0).max(0) as u32;
            let sticker_type = value_to_i64(&content_val["type"]).unwrap_or(7).max(1) as u32;
            let label = content_val["text"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Nhãn dán Zalo")
                .to_string();
            MessageContent::Sticker(StickerItem {
                sticker_id,
                cate_id,
                sticker_type,
                pack_name: "Zalo Sticker".to_string(),
                label,
                emoji_art: "😊".to_string(),
                accent_color: 0x0068FF,
                sprite_url: content_val["stickerUrl"]
                    .as_str()
                    .or_else(|| content_val["href"].as_str())
                    .map(str::to_owned),
            })
        }
        "chat.photo" => {
            let remote_url = content_val["thumb"]
                .as_str()
                .filter(|s| !s.is_empty())
                .or_else(|| content_val["hd"].as_str().filter(|s| !s.is_empty()))
                .or_else(|| content_val["href"].as_str().filter(|s| !s.is_empty()))
                .map(str::to_owned);
            let width = value_to_i64(&extra_params["width"])
                .unwrap_or(640)
                .clamp(120, 4096) as u32;
            let height = value_to_i64(&extra_params["height"])
                .unwrap_or(420)
                .clamp(90, 4096) as u32;
            let title = content_val["title"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Hình ảnh Zalo")
                .to_string();
            let caption = content_val["description"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);

            MessageContent::Photos {
                photos: vec![PhotoAttachment {
                    id: format!("zphoto-{msg_id}"),
                    title,
                    width,
                    height,
                    png_bytes: Vec::new(),
                    remote_url,
                }],
                caption,
            }
        }
        "share.file" => {
            let file_name = content_val["title"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Tệp đính kèm")
                .to_string();
            let size_bytes = value_to_i64(&extra_params["fileSize"]).unwrap_or(0).max(0) as u64;
            let extension = extra_params["fileExt"]
                .as_str()
                .map(|s| s.trim_start_matches('.').to_string())
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    file_name
                        .rsplit_once('.')
                        .map(|(_, ext)| ext.to_ascii_lowercase())
                })
                .unwrap_or_else(|| "file".to_string());
            let remote_url = content_val["href"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned);

            MessageContent::File(FileAttachment {
                id: format!("zfile-{msg_id}"),
                file_name,
                size_bytes,
                extension,
                local_path: None,
                remote_url,
                transfer_state: FileTransferState::Ready,
            })
        }
        _ => {
            let text_body = if let Some(s) = content_val.as_str() {
                s.to_string()
            } else if content_val.is_object() {
                let title = content_val["title"].as_str().unwrap_or("").trim();
                let desc = content_val["description"].as_str().unwrap_or("").trim();
                let href = content_val["href"].as_str().unwrap_or("").trim();

                let mut lines = Vec::new();
                if !title.is_empty() {
                    lines.push(title.to_string());
                }
                if !desc.is_empty() && desc != title {
                    lines.push(desc.to_string());
                }
                if !href.is_empty() && href != title {
                    lines.push(href.to_string());
                }
                if lines.is_empty() {
                    match msg_type {
                        "chat.voice" => "[Tin nhắn thoại]".to_string(),
                        "chat.video.msg" => "[Video]".to_string(),
                        "chat.gif" => "[Ảnh động GIF]".to_string(),
                        "chat.location.new" => "[Vị trí]".to_string(),
                        _ => "[Tin nhắn đa phương tiện]".to_string(),
                    }
                } else {
                    lines.join("\n")
                }
            } else {
                value_to_string(content_val).unwrap_or_default()
            };

            MessageContent::Text {
                text: text_body,
                mentions,
            }
        }
    }
}

pub fn value_to_string(v: &Value) -> Option<String> {
    if let Some(s) = v.as_str() {
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
        return None;
    }
    if let Some(i) = v.as_i64() {
        return Some(i.to_string());
    }
    if let Some(u) = v.as_u64() {
        return Some(u.to_string());
    }
    None
}

pub fn value_to_i64(v: &Value) -> Option<i64> {
    if let Some(i) = v.as_i64() {
        return Some(i);
    }
    if let Some(u) = v.as_u64() {
        return i64::try_from(u).ok();
    }
    if let Some(s) = v.as_str() {
        return s.trim().parse::<i64>().ok();
    }
    None
}

/// Định dạng nhãn thời gian chuẩn múi giờ Việt Nam (`UTC+7`):
/// - Cùng ngày hôm nay: `HH:MM`
/// - Khác ngày: `DD/MM HH:MM`
pub fn format_vn_time_label(ts_ms: i64) -> String {
    const VN_OFFSET_SECS: i64 = 7 * 3600;
    if ts_ms <= 0 {
        return String::new();
    }
    let total_secs = (ts_ms / 1000) + VN_OFFSET_SECS;
    let now_secs = ((now_unix_ms() as i64) / 1000) + VN_OFFSET_SECS;

    let day_num = total_secs.div_euclid(86_400);
    let now_day_num = now_secs.div_euclid(86_400);
    let sec_of_day = total_secs.rem_euclid(86_400);
    let hour = sec_of_day / 3600;
    let minute = (sec_of_day % 3600) / 60;

    if day_num == now_day_num {
        format!("{hour:02}:{minute:02}")
    } else {
        let (_, month, day) = civil_from_days(day_num);
        format!("{day:02}/{month:02} {hour:02}:{minute:02}")
    }
}

/// Thuật toán Howard Hinnant chuyển số ngày kể từ `1970-01-01` sang `(year, month, day)`.
fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32)
}

fn deterministic_avatar_color(seed: &str) -> u32 {
    const PALETTE: [u32; 6] = [0x0068FF, 0x10B981, 0x8B5CF6, 0xF59E0B, 0xEC4899, 0x06B6D4];
    let hash = seed
        .bytes()
        .fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(u32::from(b)));
    PALETTE[(hash as usize) % PALETTE.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zalo::crypto::DEFAULT_USER_AGENT;

    #[test]
    fn binary_frame_roundtrips_4_byte_header_and_json() {
        let frame = encode_ws_binary_frame(521, 0, &json!({"hello":"zalo"}));
        let (ver, cmd, sub, body) = parse_ws_binary_header(&frame).unwrap();
        assert_eq!(ver, 1);
        assert_eq!(cmd, 521);
        assert_eq!(sub, 0);
        assert_eq!(body, r#"{"hello":"zalo"}"#);
    }

    #[test]
    fn ws_client_request_builds_valid_headers_without_panicking() {
        let req = build_ws_client_request(
            "wss://ws1.chat.zalo.me/?t=1764830000&zpw_ver=699&zpw_type=30",
            DEFAULT_USER_AGENT,
            "zpsid=abc; zpw_sek=xyz",
        )
        .expect("Khởi tạo WebSocket Request hợp lệ");

        assert_eq!(
            req.headers().get(ORIGIN).unwrap().to_str().unwrap(),
            "https://chat.zalo.me"
        );
        assert_eq!(
            req.headers().get(COOKIE).unwrap().to_str().unwrap(),
            "zpsid=abc; zpw_sek=xyz"
        );
    }

    #[test]
    fn parses_numeric_msg_ids_and_routes_my_cloud_and_quotes() {
        let raw_cloud = json!({
            "msgId": 6192837465123_i64,
            "uidFrom": "0",
            "idTo": "0",
            "ts": 1_764_830_000_000_i64,
            "msgType": "webchat",
            "content": "Ghi chú Cloud của tôi",
            "quote": {
                "ownerId": "100200300",
                "globalMsgId": 555666777_i64,
                "fromD": "Nguyễn Văn A",
                "msg": "Nội dung trích dẫn"
            }
        });
        let parsed = parse_zalo_raw_message(&raw_cloud, false, "999888777", None).unwrap();
        assert_eq!(parsed.thread_id, "dm-my-cloud");
        assert!(parsed.message.is_self);
        assert_eq!(parsed.message.id, "6192837465123");
        assert_eq!(
            parsed.message.quote.as_ref().unwrap().sender_name,
            "Nguyễn Văn A"
        );
    }
}
