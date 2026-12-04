use std::time::Duration;

use deplao_core::{
    BackendEvent, ChatMessage, ConnectionStatus, DeliveryStatus, MentionSpan, MessageContent,
    ReactionSummary, ZaloReaction,
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;

use crate::zalo::client::now_unix_ms;
use crate::zalo::crypto::{DEFAULT_API_TYPE, DEFAULT_API_VERSION, decode_ws_event_payload};
use crate::zalo::session::PersistedZaloSession;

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

/// Vòng lặp lắng nghe sự kiện thời gian thực trên Zalo WebSocket:
/// - Tự động trao đổi khóa `cipher_key` (`cmd == 1, sub_cmd == 1`) và bắn Heartbeat Ping định kỳ.
/// - Phát hiện sự kiện mở trùng Zalo Web (`cmd == 3000` hoặc mã đóng `3000`/`3003`) -> dừng reconnect để bảo vệ tài khoản!
/// - Tự động kết nối lại theo cấp số nhân (Exponential Backoff) khi đứt mạng thông thường.
pub async fn run_zalo_ws_listener(
    session: PersistedZaloSession,
    evt_tx: mpsc::UnboundedSender<BackendEvent>,
    mut stop_rx: watch::Receiver<bool>,
) {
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
            "{ws_base}{sep}t={}&zpw_ver={DEFAULT_API_VERSION}&zpw_type={DEFAULT_API_TYPE}",
            now_unix_ms()
        );

        let Ok(mut req) = full_ws_url.into_client_request() else {
            break;
        };
        {
            let headers = req.headers_mut();
            headers.insert("Origin", HeaderValue::from_static("https://chat.zalo.me"));
            if let Ok(ua) = HeaderValue::from_str(&session.user_agent) {
                headers.insert("User-Agent", ua);
            }
            if let Ok(ck) = HeaderValue::from_str(&session.cookie_header) {
                headers.insert("Cookie", ck);
            }
        }

        match tokio_tungstenite::connect_async(req).await {
            Ok((ws_stream, _resp)) => {
                attempt = 0;
                let _ = evt_tx.send(BackendEvent::ConnectionChanged(
                    ConnectionStatus::ConnectedZalo,
                ));

                let (mut ws_sink, mut ws_source) = ws_stream.split();
                let mut cipher_key_b64: Option<String> = None;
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
                                                cipher_key_b64 = Some(k.to_string());
                                            }
                                        } else if cmd == 3000 {
                                            duplicate_session_detected = true;
                                            break;
                                        } else {
                                            handle_decoded_ws_command(
                                                cmd,
                                                json_str,
                                                cipher_key_b64.as_deref(),
                                                &session.uid,
                                                &evt_tx,
                                            );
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
                    let _ = evt_tx.send(BackendEvent::ConnectionChanged(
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
        let _ = evt_tx.send(BackendEvent::ConnectionChanged(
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

fn handle_decoded_ws_command(
    cmd: u16,
    outer_json_str: &str,
    cipher_key_b64: Option<&str>,
    self_uid: &str,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
) {
    let Ok(outer) = serde_json::from_str::<Value>(outer_json_str) else {
        return;
    };
    let encrypt_mode = outer["encrypt"].as_u64().unwrap_or(0) as u8;
    let Some(data_field) = outer["data"].as_str() else {
        return;
    };
    let Ok(decoded) = decode_ws_event_payload(encrypt_mode, data_field, cipher_key_b64) else {
        return;
    };
    let payload = &decoded["data"];

    match cmd {
        // Tin nhắn 1-1 mới
        501 | 551 => {
            if let Some(msgs) = payload["msgs"].as_array() {
                for raw in msgs {
                    if let Some((tid, chat_msg)) = parse_incoming_zalo_msg(raw, false, self_uid) {
                        if !chat_msg.is_self {
                            let _ = evt_tx.send(BackendEvent::DesktopNotification {
                                title: chat_msg.sender_name.clone(),
                                body: chat_msg.content.summary_text(),
                                thread_id: tid.clone(),
                            });
                        }
                        let _ = evt_tx.send(BackendEvent::MessageUpserted {
                            thread_id: tid,
                            message: Box::new(chat_msg),
                            sqlite_total_messages: 0,
                        });
                    }
                }
            }
        }
        // Tin nhắn Nhóm mới
        521 => {
            if let Some(msgs) = payload["groupMsgs"].as_array() {
                for raw in msgs {
                    if let Some((tid, chat_msg)) = parse_incoming_zalo_msg(raw, true, self_uid) {
                        if !chat_msg.is_self {
                            let _ = evt_tx.send(BackendEvent::DesktopNotification {
                                title: format!("Nhóm • {}", chat_msg.sender_name),
                                body: chat_msg.content.summary_text(),
                                thread_id: tid.clone(),
                            });
                        }
                        let _ = evt_tx.send(BackendEvent::MessageUpserted {
                            thread_id: tid,
                            message: Box::new(chat_msg),
                            sqlite_total_messages: 0,
                        });
                    }
                }
            }
        }
        // Sự kiện thả Reaction trực tiếp
        612 => {
            for key in ["reacts", "reactGroups"] {
                if let Some(arr) = payload[key].as_array() {
                    let is_grp = key == "reactGroups";
                    for item in arr {
                        if let Some(content_str) = item["content"].as_str()
                            && let Ok(c_val) = serde_json::from_str::<Value>(content_str)
                            && let Some(icon_str) = c_val["rIcon"].as_str()
                            && let Some(z_react) = ZaloReaction::from_zalo_icon(icon_str)
                        {
                            let uid_from = item["uidFrom"].as_str().unwrap_or("");
                            let id_to = item["idTo"].as_str().unwrap_or("");
                            let tid = if is_grp || uid_from == "0" {
                                id_to.to_string()
                            } else {
                                uid_from.to_string()
                            };
                            let target_mid = c_val["rMsg"][0]["gMsgID"]
                                .as_i64()
                                .map(|n| n.to_string())
                                .unwrap_or_default();
                            if !target_mid.is_empty() {
                                let _ = evt_tx.send(BackendEvent::MessageReactionsUpdated {
                                    thread_id: tid,
                                    msg_id: target_mid,
                                    reactions: vec![ReactionSummary {
                                        reaction: z_react,
                                        count: 1,
                                        reacted_by_me: uid_from == "0",
                                    }],
                                });
                            }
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
                        let wrapped = format!("{{{raw_kv}}}");
                        if let Ok(kv) = serde_json::from_str::<Value>(&wrapped) {
                            let act_kind = act["act"].as_str().unwrap_or("");
                            let tid = if act_kind == "gtyping" {
                                kv["gid"].as_str().unwrap_or("").to_string()
                            } else {
                                kv["uid"].as_str().unwrap_or("").to_string()
                            };
                            if !tid.is_empty() {
                                let _ = evt_tx.send(BackendEvent::TypingUpdated {
                                    thread_id: tid,
                                    typing_users: vec!["Thành viên".to_string()],
                                });
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

fn parse_incoming_zalo_msg(
    raw: &Value,
    is_group: bool,
    self_uid: &str,
) -> Option<(String, ChatMessage)> {
    if raw["content"].get("deleteMsg").is_some() {
        return None;
    }
    let msg_id = raw["msgId"].as_str()?.to_string();
    let raw_from = raw["uidFrom"].as_str().unwrap_or("");
    let raw_to = raw["idTo"].as_str().unwrap_or("");
    let is_self = raw_from == "0" || raw_from == self_uid;

    let thread_id = if is_group || is_self {
        raw_to.to_string()
    } else {
        raw_from.to_string()
    };

    let sender_id = if is_self {
        self_uid.to_string()
    } else {
        raw_from.to_string()
    };
    let sender_name = if is_self {
        "Bạn".to_string()
    } else {
        raw["dName"].as_str().unwrap_or("Zalo").to_string()
    };

    let ts_ms = raw["ts"]
        .as_str()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or_else(|| now_unix_ms() as i64);

    let mentions: Vec<MentionSpan> = raw["mentions"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|m| MentionSpan {
                    uid: m["uid"].as_str().unwrap_or("").to_string(),
                    display_name: "@mention".to_string(),
                    offset: m["pos"].as_u64().unwrap_or(0) as usize,
                    len: m["len"].as_u64().unwrap_or(0) as usize,
                })
                .collect()
        })
        .unwrap_or_default();

    let text_body = if let Some(s) = raw["content"].as_str() {
        s.to_string()
    } else if let Some(title) = raw["content"]["title"].as_str() {
        title.to_string()
    } else {
        "[Đính kèm đa phương tiện]".to_string()
    };

    Some((
        thread_id.clone(),
        ChatMessage {
            id: msg_id,
            thread_id,
            sender_id,
            sender_name,
            sender_avatar_color: 0x3B82F6,
            is_self,
            timestamp_ms: ts_ms,
            time_label: "Vừa xong".into(),
            content: MessageContent::Text {
                text: text_body,
                mentions,
            },
            quote: None,
            reactions: Vec::new(),
            status: DeliveryStatus::Delivered,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_frame_roundtrips_4_byte_header_and_json() {
        let frame = encode_ws_binary_frame(521, 0, &json!({"hello":"zalo"}));
        let (ver, cmd, sub, body) = parse_ws_binary_header(&frame).unwrap();
        assert_eq!(ver, 1);
        assert_eq!(cmd, 521);
        assert_eq!(sub, 0);
        assert_eq!(body, r#"{"hello":"zalo"}"#);
    }
}
