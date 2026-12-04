pub mod media_cache;
pub mod mock;
pub mod store;
pub mod zalo;

use std::time::Duration;

use deplao_core::{
    AuthState, BackendCommand, BackendEvent, BackendMode, ChatMessage, ConnectionStatus,
    DeliveryStatus, FileAttachment, FileTransferState, GroupMember, GroupRole, GroupSystemEvent,
    MessageContent, PhotoAttachment, PinnedMessage, ReactionSummary, ThreadKind, ThreadSummary,
    UserProfile,
};
use tokio::sync::{mpsc, watch};
use tokio_stream::wrappers::UnboundedReceiverStream;

use crate::mock::{PAGE_WINDOW_SIZE, SELF_USER_ID, mock_self_profile, seed_mock_store_if_empty};
use crate::store::ChatStore;
use crate::zalo::client::{
    SharedCookieVault, ZaloWebClient, default_client_with_cookie, now_unix_ms,
};
use crate::zalo::crypto::DEFAULT_USER_AGENT;
use crate::zalo::session::{
    PersistedZaloSession, clear_saved_session, load_saved_session, save_session, sqlite_db_path,
};
use crate::zalo::ws_listener::run_zalo_ws_listener;

#[derive(Debug, Clone)]
pub struct BackendHandle {
    cmd_tx: mpsc::UnboundedSender<BackendCommand>,
}

impl BackendHandle {
    pub fn send(&self, cmd: BackendCommand) -> bool {
        self.cmd_tx.send(cmd).is_ok()
    }
}

#[derive(Debug, Clone)]
pub enum WorkerOutput {
    Connected(BackendHandle),
    Event(BackendEvent),
}

pub fn start_worker_stream() -> UnboundedReceiverStream<WorkerOutput> {
    let (out_tx, out_rx) = mpsc::unbounded_channel();

    tokio::spawn(async move {
        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<BackendCommand>();
        let (evt_tx, mut evt_rx) = mpsc::unbounded_channel::<BackendEvent>();

        let _ = out_tx.send(WorkerOutput::Connected(BackendHandle { cmd_tx }));

        // Chuyển tiếp toàn bộ BackendEvent sang WorkerOutput cho iced::Subscription
        let out_forward = out_tx.clone();
        tokio::spawn(async move {
            while let Some(ev) = evt_rx.recv().await {
                if out_forward.send(WorkerOutput::Event(ev)).is_err() {
                    break;
                }
            }
        });

        let mut store = ChatStore::open_file(&sqlite_db_path())
            .or_else(|_| ChatStore::open_in_memory())
            .expect("Khởi tạo SQLite store thành công");

        let mut mode = BackendMode::MockDemo;
        let mut mock_qr_stage: u8 = 0;
        let mut live_session: Option<PersistedZaloSession> = load_saved_session();
        let mut ws_stop_tx: Option<watch::Sender<bool>> = None;
        let mut seq_counter: u64 = 1;

        if let Some(ref saved) = live_session {
            mode = BackendMode::ZaloWebLive;
            let _ = evt_tx.send(BackendEvent::ModeChanged(mode));
            hydrate_authenticated_zalo(saved.clone(), &mut store, &evt_tx, &mut ws_stop_tx).await;
        } else {
            let _ = evt_tx.send(BackendEvent::ModeChanged(mode));
            let _ = evt_tx.send(BackendEvent::ConnectionChanged(
                ConnectionStatus::Disconnected,
            ));
            emit_mock_qr_ready(&evt_tx, &mut mock_qr_stage);
        }

        while let Some(cmd) = cmd_rx.recv().await {
            match cmd {
                BackendCommand::SwitchMode(new_mode) => {
                    stop_active_ws(&mut ws_stop_tx);
                    mode = new_mode;
                    let _ = evt_tx.send(BackendEvent::ModeChanged(mode));

                    match mode {
                        BackendMode::MockDemo => {
                            emit_mock_qr_ready(&evt_tx, &mut mock_qr_stage);
                        }
                        BackendMode::ZaloWebLive => {
                            spawn_live_qr_task(evt_tx.clone());
                        }
                    }
                }

                BackendCommand::StartQrLogin => {
                    stop_active_ws(&mut ws_stop_tx);
                    match mode {
                        BackendMode::MockDemo => {
                            emit_mock_qr_ready(&evt_tx, &mut mock_qr_stage);
                        }
                        BackendMode::ZaloWebLive => {
                            spawn_live_qr_task(evt_tx.clone());
                        }
                    }
                }

                BackendCommand::SimulateQrScanStep => {
                    if mode == BackendMode::MockDemo {
                        if mock_qr_stage == 0 {
                            mock_qr_stage = 1;
                            let _ =
                                evt_tx.send(BackendEvent::AuthStateChanged(AuthState::QrScanned {
                                    scanner_name: "Nguyễn Công Sơn".into(),
                                    avatar_url: None,
                                }));
                        } else {
                            mock_qr_stage = 2;
                            seed_mock_store_if_empty(&store);
                            let profile = mock_self_profile();
                            let _ = evt_tx.send(BackendEvent::ConnectionChanged(
                                ConnectionStatus::ConnectedMock,
                            ));
                            let _ = evt_tx.send(BackendEvent::AuthStateChanged(
                                AuthState::Authenticated(profile.clone()),
                            ));
                            emit_workspace_hydration(&store, profile, &evt_tx);
                        }
                    }
                }

                BackendCommand::LoginWithCredentials {
                    cookie_header,
                    imei,
                    secret_key_b64,
                } => {
                    stop_active_ws(&mut ws_stop_tx);
                    mode = BackendMode::ZaloWebLive;
                    let _ = evt_tx.send(BackendEvent::ModeChanged(mode));
                    let _ = evt_tx.send(BackendEvent::AuthStateChanged(AuthState::LoadingQr));

                    match default_client_with_cookie(&cookie_header) {
                        Ok(client) => {
                            match client
                                .bootstrap_session(&imei, None, None, secret_key_b64)
                                .await
                            {
                                Ok(sess) => {
                                    let _ = save_session(&sess);
                                    live_session = Some(sess.clone());
                                    hydrate_authenticated_zalo(
                                        sess,
                                        &mut store,
                                        &evt_tx,
                                        &mut ws_stop_tx,
                                    )
                                    .await;
                                }
                                Err(err) => {
                                    let _ = evt_tx.send(BackendEvent::AuthStateChanged(
                                        AuthState::Error(err.to_string()),
                                    ));
                                }
                            }
                        }
                        Err(err) => {
                            let _ = evt_tx.send(BackendEvent::AuthStateChanged(AuthState::Error(
                                err.to_string(),
                            )));
                        }
                    }
                }

                BackendCommand::Logout => {
                    stop_active_ws(&mut ws_stop_tx);
                    if mode == BackendMode::ZaloWebLive {
                        clear_saved_session();
                        live_session = None;
                    }
                    let _ = evt_tx.send(BackendEvent::ConnectionChanged(
                        ConnectionStatus::Disconnected,
                    ));
                    if mode == BackendMode::MockDemo {
                        emit_mock_qr_ready(&evt_tx, &mut mock_qr_stage);
                    } else {
                        spawn_live_qr_task(evt_tx.clone());
                    }
                }

                BackendCommand::SimulateSessionConflict => {
                    stop_active_ws(&mut ws_stop_tx);
                    let _ = evt_tx.send(BackendEvent::ConnectionChanged(
                        ConnectionStatus::SessionConflict,
                    ));
                }

                BackendCommand::ReconnectSession => match mode {
                    BackendMode::MockDemo => {
                        let _ = evt_tx.send(BackendEvent::ConnectionChanged(
                            ConnectionStatus::ConnectedMock,
                        ));
                        let _ = evt_tx.send(BackendEvent::BannerNotice(
                            "Đã khôi phục kết nối phiên thành công!".into(),
                        ));
                    }
                    BackendMode::ZaloWebLive => {
                        if let Some(ref sess) = live_session {
                            stop_active_ws(&mut ws_stop_tx);
                            let (tx, rx) = watch::channel(false);
                            ws_stop_tx = Some(tx);
                            tokio::spawn(run_zalo_ws_listener(sess.clone(), evt_tx.clone(), rx));
                        }
                    }
                },

                BackendCommand::SelectThread { thread_id } => {
                    if let Ok(mut threads) = store.load_threads() {
                        if let Some(t) = threads.iter_mut().find(|t| t.id == thread_id)
                            && t.unread_count > 0
                        {
                            t.unread_count = 0;
                            let _ = store.upsert_thread(t);
                        }
                        let _ = evt_tx.send(BackendEvent::ThreadsUpdated { threads });
                    }
                    if let Ok((messages, has_older)) =
                        store.load_recent_messages(&thread_id, PAGE_WINDOW_SIZE)
                    {
                        let total = store.count_total_messages().unwrap_or(0);
                        let _ = evt_tx.send(BackendEvent::ThreadMessagesLoaded {
                            thread_id,
                            messages,
                            has_older,
                            sqlite_total_messages: total,
                        });
                    }
                }

                BackendCommand::LoadOlderMessages {
                    thread_id,
                    before_timestamp_ms,
                } => {
                    if let Ok((mut older, has_older)) =
                        store.load_older_messages(&thread_id, before_timestamp_ms, 30)
                        && let Ok((recent, _)) =
                            store.load_recent_messages(&thread_id, PAGE_WINDOW_SIZE)
                    {
                        for m in recent {
                            if !older.iter().any(|x| x.id == m.id) {
                                older.push(m);
                            }
                        }
                        let total = store.count_total_messages().unwrap_or(0);
                        let _ = evt_tx.send(BackendEvent::ThreadMessagesLoaded {
                            thread_id,
                            messages: older,
                            has_older,
                            sqlite_total_messages: total,
                        });
                    }
                }

                BackendCommand::TogglePinThread { thread_id } => {
                    if let Ok(mut threads) = store.load_threads()
                        && let Some(target) = threads.iter_mut().find(|t| t.id == thread_id)
                    {
                        target.is_pinned = !target.is_pinned;
                        let _ = store.upsert_thread(target);
                        if let Ok(sorted) = store.load_threads() {
                            let _ = evt_tx.send(BackendEvent::ThreadsUpdated { threads: sorted });
                        }
                    }
                }

                BackendCommand::ToggleMuteThread { thread_id } => {
                    if let Ok(mut threads) = store.load_threads()
                        && let Some(target) = threads.iter_mut().find(|t| t.id == thread_id)
                    {
                        target.is_muted = !target.is_muted;
                        let _ = store.upsert_thread(target);
                        if let Ok(sorted) = store.load_threads() {
                            let _ = evt_tx.send(BackendEvent::ThreadsUpdated { threads: sorted });
                        }
                    }
                }

                BackendCommand::SendTextMessage {
                    thread_id,
                    text,
                    mentions,
                    quote,
                } => {
                    seq_counter += 1;
                    let ts_ms = now_unix_ms() as i64 + seq_counter as i64;
                    let msg_id = format!("local-msg-{ts_ms}");

                    let outgoing = ChatMessage {
                        id: msg_id.clone(),
                        thread_id: thread_id.clone(),
                        sender_id: SELF_USER_ID.into(),
                        sender_name: "Bạn".into(),
                        sender_avatar_color: 0x2563EB,
                        is_self: true,
                        timestamp_ms: ts_ms,
                        time_label: "Vừa xong".into(),
                        content: MessageContent::Text {
                            text: text.clone(),
                            mentions: mentions.clone(),
                        },
                        quote: quote.clone(),
                        reactions: Vec::new(),
                        status: DeliveryStatus::Sending,
                    };

                    persist_and_broadcast_message(&store, &outgoing, &evt_tx);

                    if mode == BackendMode::ZaloWebLive
                        && let Some(ref sess) = live_session
                    {
                        let is_grp = is_thread_group(&store, &thread_id);
                        let sess_clone = sess.clone();
                        let tid_clone = thread_id.clone();
                        let mid_clone = msg_id.clone();
                        let evt_clone = evt_tx.clone();
                        tokio::spawn(async move {
                            if let Ok(client) = default_client_with_cookie(&sess_clone.cookie_header) {
                                let status = match client
                                    .send_text_message(
                                        &sess_clone,
                                        &tid_clone,
                                        is_grp,
                                        &text,
                                        &mentions,
                                        quote.as_ref(),
                                    )
                                    .await
                                {
                                    Ok(_) => DeliveryStatus::Sent,
                                    Err(e) => DeliveryStatus::Failed(e.to_string()),
                                };
                                let _ = evt_clone.send(BackendEvent::MessageStatusUpdated {
                                    thread_id: tid_clone,
                                    msg_id: mid_clone,
                                    status,
                                });
                            }
                        });
                    } else {
                        // Trong chế độ Mock: cập nhật trạng thái Đã xem & mô phỏng phản hồi tự nhiên
                        let _ = evt_tx.send(BackendEvent::MessageStatusUpdated {
                            thread_id: thread_id.clone(),
                            msg_id: msg_id.clone(),
                            status: DeliveryStatus::Seen,
                        });
                        if let Ok(Some(mut saved)) = store.get_message(&msg_id) {
                            saved.status = DeliveryStatus::Seen;
                            let _ = store.upsert_message(&saved);
                        }
                        simulate_mock_peer_reply(&store, &thread_id, &text, seq_counter, &evt_tx);
                    }
                }

                BackendCommand::SendSticker {
                    thread_id,
                    sticker,
                    quote,
                } => {
                    seq_counter += 1;
                    let ts_ms = now_unix_ms() as i64 + seq_counter as i64;
                    let outgoing = ChatMessage {
                        id: format!("stk-{ts_ms}"),
                        thread_id: thread_id.clone(),
                        sender_id: SELF_USER_ID.into(),
                        sender_name: "Bạn".into(),
                        sender_avatar_color: 0x2563EB,
                        is_self: true,
                        timestamp_ms: ts_ms,
                        time_label: "Vừa xong".into(),
                        content: MessageContent::Sticker(sticker.clone()),
                        quote,
                        reactions: Vec::new(),
                        status: DeliveryStatus::Seen,
                    };
                    persist_and_broadcast_message(&store, &outgoing, &evt_tx);

                    if mode == BackendMode::ZaloWebLive
                        && let Some(ref sess) = live_session
                    {
                        let is_grp = is_thread_group(&store, &thread_id);
                        let sess_clone = sess.clone();
                        tokio::spawn(async move {
                            if let Ok(client) = default_client_with_cookie(&sess_clone.cookie_header) {
                                let _ = client
                                    .send_sticker(&sess_clone, &thread_id, is_grp, &sticker)
                                    .await;
                            }
                        });
                    }
                }

                BackendCommand::SendPhoto {
                    thread_id,
                    title,
                    width,
                    height,
                    png_bytes,
                    caption,
                    quote,
                } => {
                    seq_counter += 1;
                    let ts_ms = now_unix_ms() as i64 + seq_counter as i64;
                    let (thumb_w, thumb_h, thumb_png) =
                        media_cache::downscale_image_bytes_to_png(&png_bytes, 480)
                            .unwrap_or((width, height, png_bytes));

                    let outgoing = ChatMessage {
                        id: format!("img-{ts_ms}"),
                        thread_id,
                        sender_id: SELF_USER_ID.into(),
                        sender_name: "Bạn".into(),
                        sender_avatar_color: 0x2563EB,
                        is_self: true,
                        timestamp_ms: ts_ms,
                        time_label: "Vừa xong".into(),
                        content: MessageContent::Photos {
                            photos: vec![PhotoAttachment {
                                id: format!("p-{ts_ms}"),
                                title,
                                width: thumb_w,
                                height: thumb_h,
                                png_bytes: thumb_png,
                                remote_url: None,
                            }],
                            caption,
                        },
                        quote,
                        reactions: Vec::new(),
                        status: DeliveryStatus::Seen,
                    };
                    persist_and_broadcast_message(&store, &outgoing, &evt_tx);
                }

                BackendCommand::SendFile {
                    thread_id,
                    file_name,
                    size_bytes,
                    extension,
                    local_path,
                    quote,
                } => {
                    seq_counter += 1;
                    let ts_ms = now_unix_ms() as i64 + seq_counter as i64;
                    let outgoing = ChatMessage {
                        id: format!("file-{ts_ms}"),
                        thread_id,
                        sender_id: SELF_USER_ID.into(),
                        sender_name: "Bạn".into(),
                        sender_avatar_color: 0x2563EB,
                        is_self: true,
                        timestamp_ms: ts_ms,
                        time_label: "Vừa xong".into(),
                        content: MessageContent::File(FileAttachment {
                            id: format!("f-{ts_ms}"),
                            file_name,
                            size_bytes,
                            extension,
                            local_path,
                            remote_url: None,
                            transfer_state: FileTransferState::Ready,
                        }),
                        quote,
                        reactions: Vec::new(),
                        status: DeliveryStatus::Seen,
                    };
                    persist_and_broadcast_message(&store, &outgoing, &evt_tx);
                }

                BackendCommand::DownloadFile { thread_id, msg_id } => {
                    if let Ok(Some(mut msg)) = store.get_message(&msg_id)
                        && let MessageContent::File(ref mut f) = msg.content
                    {
                        let target_dir = crate::zalo::session::app_data_dir().join("downloads");
                        let _ = std::fs::create_dir_all(&target_dir);
                        let target_file = target_dir.join(&f.file_name);
                        let _ = std::fs::write(
                            &target_file,
                            format!("Tệp đính kèm được tải về bởi clone-deplao: {}", f.file_name),
                        );
                        f.transfer_state = FileTransferState::Downloaded(f.file_name.clone());
                        let _ = store.upsert_message(&msg);
                        let total = store.count_total_messages().unwrap_or(0);
                        let _ = evt_tx.send(BackendEvent::MessageUpserted {
                            thread_id,
                            message: Box::new(msg),
                            sqlite_total_messages: total,
                        });
                    }
                }

                BackendCommand::AddReaction {
                    thread_id,
                    msg_id,
                    reaction,
                } => {
                    if let Ok(Some(mut msg)) = store.get_message(&msg_id) {
                        if let Some(existing) =
                            msg.reactions.iter_mut().find(|r| r.reaction == reaction)
                        {
                            existing.count = existing.count.saturating_add(1);
                            existing.reacted_by_me = true;
                        } else {
                            msg.reactions.push(ReactionSummary {
                                reaction,
                                count: 1,
                                reacted_by_me: true,
                            });
                        }
                        let _ = store.upsert_message(&msg);
                        let _ = evt_tx.send(BackendEvent::MessageReactionsUpdated {
                            thread_id: thread_id.clone(),
                            msg_id: msg_id.clone(),
                            reactions: msg.reactions,
                        });
                    }

                    if mode == BackendMode::ZaloWebLive
                        && let Some(ref sess) = live_session
                    {
                        let is_grp = is_thread_group(&store, &thread_id);
                        let sess_clone = sess.clone();
                        tokio::spawn(async move {
                            if let Ok(client) = default_client_with_cookie(&sess_clone.cookie_header) {
                                let _ = client
                                    .send_reaction(&sess_clone, &thread_id, is_grp, &msg_id, reaction)
                                    .await;
                            }
                        });
                    }
                }

                BackendCommand::PinMessage { thread_id, msg_id } => {
                    if let (Ok(mut threads), Ok(Some(msg))) =
                        (store.load_threads(), store.get_message(&msg_id))
                        && let Some(t) = threads.iter_mut().find(|t| t.id == thread_id)
                    {
                        let preview = msg.content.summary_text();
                        t.pinned_messages.retain(|p| p.msg_id != msg_id);
                        t.pinned_messages.insert(
                            0,
                            PinnedMessage {
                                msg_id,
                                sender_name: msg.sender_name.clone(),
                                preview: preview.clone(),
                                pinned_by: "Bạn".into(),
                            },
                        );
                        let _ = store.upsert_thread(t);
                        if let Ok(sorted) = store.load_threads() {
                            let _ = evt_tx.send(BackendEvent::ThreadsUpdated { threads: sorted });
                        }

                        seq_counter += 1;
                        let sys_msg = ChatMessage {
                            id: format!("pin-sys-{}", now_unix_ms() + seq_counter),
                            thread_id,
                            sender_id: "system".into(),
                            sender_name: "Hệ thống".into(),
                            sender_avatar_color: 0x64748B,
                            is_self: false,
                            timestamp_ms: now_unix_ms() as i64 + seq_counter as i64,
                            time_label: "Vừa xong".into(),
                            content: MessageContent::System(GroupSystemEvent::MessagePinned {
                                actor: "Bạn".into(),
                                preview,
                            }),
                            quote: None,
                            reactions: Vec::new(),
                            status: DeliveryStatus::Seen,
                        };
                        persist_and_broadcast_message(&store, &sys_msg, &evt_tx);
                    }
                }

                BackendCommand::UnpinMessage { thread_id, msg_id } => {
                    if let Ok(mut threads) = store.load_threads()
                        && let Some(t) = threads.iter_mut().find(|t| t.id == thread_id)
                    {
                        t.pinned_messages.retain(|p| p.msg_id != msg_id);
                        let _ = store.upsert_thread(t);
                        if let Ok(sorted) = store.load_threads() {
                            let _ = evt_tx.send(BackendEvent::ThreadsUpdated { threads: sorted });
                        }
                    }
                }

                BackendCommand::CreateGroup { name, member_names } => {
                    let clean_name = if name.trim().is_empty() {
                        "Nhóm trò chuyện mới".to_string()
                    } else {
                        name.trim().to_string()
                    };
                    seq_counter += 1;
                    let ts_ms = now_unix_ms() as i64 + seq_counter as i64;
                    let new_gid = format!("grp-custom-{ts_ms}");

                    let mut members = vec![GroupMember {
                        id: SELF_USER_ID.into(),
                        display_name: "Nguyễn Công Sơn (Bạn)".into(),
                        role: GroupRole::Owner,
                        is_online: true,
                        avatar_color: 0x0068FF,
                    }];
                    for (idx, m_name) in member_names.into_iter().enumerate() {
                        members.push(GroupMember {
                            id: format!("u-new-{idx}-{ts_ms}"),
                            display_name: m_name,
                            role: GroupRole::Member,
                            is_online: true,
                            avatar_color: 0x10B981,
                        });
                    }

                    let new_thread = ThreadSummary {
                        id: new_gid.clone(),
                        name: clean_name.clone(),
                        avatar_color: 0x8B5CF6,
                        avatar_url: None,
                        kind: ThreadKind::Group {
                            members,
                            my_role: GroupRole::Owner,
                            topic: Some("Nhóm trò chuyện".into()),
                        },
                        last_message_preview: format!("Bạn đã tạo nhóm \"{clean_name}\""),
                        last_time_label: "Vừa xong".into(),
                        last_timestamp_ms: ts_ms,
                        unread_count: 0,
                        is_pinned: false,
                        is_muted: false,
                        typing_users: Vec::new(),
                        pinned_messages: Vec::new(),
                    };
                    let _ = store.upsert_thread(&new_thread);

                    let sys_msg = ChatMessage {
                        id: format!("grp-init-{ts_ms}"),
                        thread_id: new_gid.clone(),
                        sender_id: "system".into(),
                        sender_name: "Hệ thống".into(),
                        sender_avatar_color: 0x64748B,
                        is_self: false,
                        timestamp_ms: ts_ms,
                        time_label: "Vừa xong".into(),
                        content: MessageContent::System(GroupSystemEvent::GroupCreated {
                            creator: "Bạn".into(),
                            group_name: clean_name,
                        }),
                        quote: None,
                        reactions: Vec::new(),
                        status: DeliveryStatus::Seen,
                    };
                    let _ = store.upsert_message(&sys_msg);

                    if let Ok(threads) = store.load_threads() {
                        let _ = evt_tx.send(BackendEvent::ThreadsUpdated { threads });
                    }
                    let total = store.count_total_messages().unwrap_or(0);
                    let _ = evt_tx.send(BackendEvent::ThreadMessagesLoaded {
                        thread_id: new_gid,
                        messages: vec![sys_msg],
                        has_older: false,
                        sqlite_total_messages: total,
                    });
                }

                BackendCommand::SetGroupMemberRole {
                    thread_id,
                    member_id,
                    role,
                } => {
                    if let Ok(mut threads) = store.load_threads()
                        && let Some(t) = threads.iter_mut().find(|t| t.id == thread_id)
                        && let ThreadKind::Group { ref mut members, .. } = t.kind
                        && let Some(target_m) = members.iter_mut().find(|m| m.id == member_id)
                    {
                        let target_name = target_m.display_name.clone();
                        target_m.role = role;
                        let _ = store.upsert_thread(t);
                        if let Ok(sorted) = store.load_threads() {
                            let _ = evt_tx.send(BackendEvent::ThreadsUpdated { threads: sorted });
                        }

                        seq_counter += 1;
                        let sys_msg = ChatMessage {
                            id: format!("role-sys-{}", now_unix_ms() + seq_counter),
                            thread_id,
                            sender_id: "system".into(),
                            sender_name: "Hệ thống".into(),
                            sender_avatar_color: 0x64748B,
                            is_self: false,
                            timestamp_ms: now_unix_ms() as i64 + seq_counter as i64,
                            time_label: "Vừa xong".into(),
                            content: MessageContent::System(GroupSystemEvent::RoleChanged {
                                actor: "Bạn".into(),
                                target: target_name,
                                new_role: role,
                            }),
                            quote: None,
                            reactions: Vec::new(),
                            status: DeliveryStatus::Seen,
                        };
                        persist_and_broadcast_message(&store, &sys_msg, &evt_tx);
                    }
                }

                BackendCommand::AddGroupMember {
                    thread_id,
                    member_name,
                } => {
                    let clean = member_name.trim().to_string();
                    if !clean.is_empty()
                        && let Ok(mut threads) = store.load_threads()
                        && let Some(t) = threads.iter_mut().find(|t| t.id == thread_id)
                        && let ThreadKind::Group { ref mut members, .. } = t.kind
                    {
                        seq_counter += 1;
                        members.push(GroupMember {
                            id: format!("u-added-{seq_counter}"),
                            display_name: clean.clone(),
                            role: GroupRole::Member,
                            is_online: true,
                            avatar_color: 0x06B6D4,
                        });
                        let _ = store.upsert_thread(t);
                        if let Ok(sorted) = store.load_threads() {
                            let _ = evt_tx.send(BackendEvent::ThreadsUpdated { threads: sorted });
                        }

                        let sys_msg = ChatMessage {
                            id: format!("add-sys-{}", now_unix_ms() + seq_counter),
                            thread_id,
                            sender_id: "system".into(),
                            sender_name: "Hệ thống".into(),
                            sender_avatar_color: 0x64748B,
                            is_self: false,
                            timestamp_ms: now_unix_ms() as i64 + seq_counter as i64,
                            time_label: "Vừa xong".into(),
                            content: MessageContent::System(GroupSystemEvent::MemberAdded {
                                actor: "Bạn".into(),
                                target: clean,
                            }),
                            quote: None,
                            reactions: Vec::new(),
                            status: DeliveryStatus::Seen,
                        };
                        persist_and_broadcast_message(&store, &sys_msg, &evt_tx);
                    }
                }

                BackendCommand::RemoveGroupMember {
                    thread_id,
                    member_id,
                } => {
                    if let Ok(mut threads) = store.load_threads()
                        && let Some(t) = threads.iter_mut().find(|t| t.id == thread_id)
                        && let ThreadKind::Group { ref mut members, .. } = t.kind
                        && let Some(pos) = members.iter().position(|m| m.id == member_id)
                    {
                        let removed = members.remove(pos);
                        let _ = store.upsert_thread(t);
                        if let Ok(sorted) = store.load_threads() {
                            let _ = evt_tx.send(BackendEvent::ThreadsUpdated { threads: sorted });
                        }

                        seq_counter += 1;
                        let sys_msg = ChatMessage {
                            id: format!("rem-sys-{}", now_unix_ms() + seq_counter),
                            thread_id,
                            sender_id: "system".into(),
                            sender_name: "Hệ thống".into(),
                            sender_avatar_color: 0x64748B,
                            is_self: false,
                            timestamp_ms: now_unix_ms() as i64 + seq_counter as i64,
                            time_label: "Vừa xong".into(),
                            content: MessageContent::System(GroupSystemEvent::MemberRemoved {
                                actor: "Bạn".into(),
                                target: removed.display_name,
                            }),
                            quote: None,
                            reactions: Vec::new(),
                            status: DeliveryStatus::Seen,
                        };
                        persist_and_broadcast_message(&store, &sys_msg, &evt_tx);
                    }
                }
            }
        }
    });

    UnboundedReceiverStream::new(out_rx)
}

fn emit_mock_qr_ready(evt_tx: &mpsc::UnboundedSender<BackendEvent>, mock_qr_stage: &mut u8) {
    *mock_qr_stage = 0;
    let _ = evt_tx.send(BackendEvent::AuthStateChanged(AuthState::QrReady {
        qr_payload: format!(
            "https://zalo.me/qr/deplao-rust-demo?ts={}",
            now_unix_ms()
        ),
        qr_image_png: None,
        remaining_secs: 100,
    }));
}

fn spawn_live_qr_task(evt_tx: mpsc::UnboundedSender<BackendEvent>) {
    let _ = evt_tx.send(BackendEvent::AuthStateChanged(AuthState::LoadingQr));
    tokio::spawn(async move {
        let Ok(client) = ZaloWebClient::new(SharedCookieVault::default(), DEFAULT_USER_AGENT) else {
            let _ = evt_tx.send(BackendEvent::AuthStateChanged(AuthState::Error(
                "Không thể khởi tạo HTTP client TLS".into(),
            )));
            return;
        };

        match client.run_qr_login_flow(&evt_tx).await {
            Ok(session) => {
                let _ = save_session(&session);
                let profile = UserProfile {
                    id: session.uid.clone(),
                    display_name: session.display_name.clone(),
                    status_text: "Đã xác thực qua Zalo QR".into(),
                    avatar_color: 0x2563EB,
                    avatar_url: session.avatar_url.clone(),
                };
                let _ = evt_tx.send(BackendEvent::AuthStateChanged(AuthState::Authenticated(
                    profile.clone(),
                )));
                let threads = client
                    .fetch_threads_from_zalo(&session)
                    .await
                    .unwrap_or_default();
                let active_id = threads.first().map(|t| t.id.clone());
                let _ = evt_tx.send(BackendEvent::WorkspaceHydrated {
                    profile,
                    threads,
                    active_thread_id: active_id,
                    active_messages: Vec::new(),
                    has_older_messages: false,
                    sqlite_total_messages: 0,
                });
                let (_, rx) = watch::channel(false);
                tokio::spawn(run_zalo_ws_listener(session, evt_tx, rx));
            }
            Err(err) => {
                let _ = evt_tx.send(BackendEvent::AuthStateChanged(AuthState::Error(
                    err.to_string(),
                )));
            }
        }
    });
}

async fn hydrate_authenticated_zalo(
    session: PersistedZaloSession,
    store: &mut ChatStore,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    ws_stop_tx: &mut Option<watch::Sender<bool>>,
) {
    let profile = UserProfile {
        id: session.uid.clone(),
        display_name: session.display_name.clone(),
        status_text: "Phiên Zalo lưu tự động".into(),
        avatar_color: 0x2563EB,
        avatar_url: session.avatar_url.clone(),
    };
    let _ = evt_tx.send(BackendEvent::ConnectionChanged(
        ConnectionStatus::Connecting,
    ));
    let _ = evt_tx.send(BackendEvent::AuthStateChanged(AuthState::Authenticated(
        profile.clone(),
    )));

    if let Ok(client) = default_client_with_cookie(&session.cookie_header)
        && let Ok(remote_threads) = client.fetch_threads_from_zalo(&session).await
    {
        for t in &remote_threads {
            let _ = store.upsert_thread(t);
        }
    }

    emit_workspace_hydration(store, profile, evt_tx);

    stop_active_ws(ws_stop_tx);
    let (tx, rx) = watch::channel(false);
    *ws_stop_tx = Some(tx);
    tokio::spawn(run_zalo_ws_listener(session, evt_tx.clone(), rx));
}

fn emit_workspace_hydration(
    store: &ChatStore,
    profile: UserProfile,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
) {
    let threads = store.load_threads().unwrap_or_default();
    let active_id = threads.first().map(|t| t.id.clone());
    let (active_messages, has_older) = active_id
        .as_deref()
        .and_then(|tid| store.load_recent_messages(tid, PAGE_WINDOW_SIZE).ok())
        .unwrap_or_default();
    let total = store.count_total_messages().unwrap_or(0);

    let _ = evt_tx.send(BackendEvent::WorkspaceHydrated {
        profile,
        threads,
        active_thread_id: active_id,
        active_messages,
        has_older_messages: has_older,
        sqlite_total_messages: total,
    });
}

fn persist_and_broadcast_message(
    store: &ChatStore,
    msg: &ChatMessage,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
) {
    let _ = store.upsert_message(msg);
    if let Ok(mut threads) = store.load_threads()
        && let Some(t) = threads.iter_mut().find(|t| t.id == msg.thread_id)
    {
        let prefix = if msg.is_self { "Bạn: " } else { "" };
        t.last_message_preview = format!("{prefix}{}", msg.content.summary_text());
        t.last_time_label = msg.time_label.clone();
        t.last_timestamp_ms = msg.timestamp_ms;
        let _ = store.upsert_thread(t);
        if let Ok(sorted) = store.load_threads() {
            let _ = evt_tx.send(BackendEvent::ThreadsUpdated { threads: sorted });
        }
    }
    let total = store.count_total_messages().unwrap_or(0);
    let _ = evt_tx.send(BackendEvent::MessageUpserted {
        thread_id: msg.thread_id.clone(),
        message: Box::new(msg.clone()),
        sqlite_total_messages: total,
    });
}

fn simulate_mock_peer_reply(
    store: &ChatStore,
    thread_id: &str,
    sent_text: &str,
    seq: u64,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
) {
    let Some(thread) = store
        .load_threads()
        .ok()
        .and_then(|list| list.into_iter().find(|t| t.id == thread_id))
    else {
        return;
    };

    if thread_id == "dm-my-cloud" {
        return;
    }

    let (peer_id, peer_name, peer_color) = match &thread.kind {
        ThreadKind::Direct { peer_id, .. } => {
            (peer_id.clone(), thread.name.clone(), thread.avatar_color)
        }
        ThreadKind::Group { members, .. } => members
            .iter()
            .find(|m| m.id != SELF_USER_ID)
            .map(|m| (m.id.clone(), m.display_name.clone(), m.avatar_color))
            .unwrap_or_else(|| ("u-peer".into(), "Thành viên".into(), 0x10B981)),
    };

    let reply_msg = ChatMessage {
        id: format!("mock-reply-{}-{seq}", now_unix_ms()),
        thread_id: thread_id.to_string(),
        sender_id: peer_id,
        sender_name: peer_name.clone(),
        sender_avatar_color: peer_color,
        is_self: false,
        timestamp_ms: now_unix_ms() as i64 + (seq as i64) + 50,
        time_label: "Vừa xong".into(),
        content: MessageContent::Text {
            text: format!("Đã nhận tin nhắn của bạn: \"{sent_text}\" 👍"),
            mentions: Vec::new(),
        },
        quote: None,
        reactions: Vec::new(),
        status: DeliveryStatus::Delivered,
    };
    let _ = store.upsert_message(&reply_msg);
    let total = store.count_total_messages().unwrap_or(0);

    let tid = thread_id.to_string();
    let tx = evt_tx.clone();
    tokio::spawn(async move {
        let _ = tx.send(BackendEvent::TypingUpdated {
            thread_id: tid.clone(),
            typing_users: vec![peer_name.clone()],
        });
        tokio::time::sleep(Duration::from_millis(650)).await;
        let _ = tx.send(BackendEvent::TypingUpdated {
            thread_id: tid.clone(),
            typing_users: Vec::new(),
        });
        let _ = tx.send(BackendEvent::MessageUpserted {
            thread_id: tid,
            message: Box::new(reply_msg),
            sqlite_total_messages: total,
        });
    });
}

fn is_thread_group(store: &ChatStore, thread_id: &str) -> bool {
    store
        .load_threads()
        .ok()
        .and_then(|list| list.into_iter().find(|t| t.id == thread_id))
        .is_some_and(|t| t.kind.is_group())
}

fn stop_active_ws(ws_stop_tx: &mut Option<watch::Sender<bool>>) {
    if let Some(tx) = ws_stop_tx.take() {
        let _ = tx.send(true);
    }
}
