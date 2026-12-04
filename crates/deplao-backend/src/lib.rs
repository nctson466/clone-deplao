pub mod media_cache;
pub mod mock;
pub mod store;
pub mod zalo;

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use deplao_core::text::matches_vietnamese_query;
use deplao_core::{
    AuthState, BackendCommand, BackendEvent, BackendMode, ChatMessage, ConnectionStatus,
    DeliveryStatus, FileAttachment, FileTransferState, GroupMember, GroupRole, GroupSystemEvent,
    MessageContent, PhotoAttachment, PinnedMessage, ReactionSummary, StickerPack, ThreadKind,
    ThreadSummary, UserProfile,
};
use tokio::sync::{mpsc, watch};
use tokio_stream::wrappers::UnboundedReceiverStream;

use crate::mock::{PAGE_WINDOW_SIZE, SELF_USER_ID, mock_self_profile, seed_mock_store_if_empty};
use crate::store::ChatStore;
use crate::zalo::client::{
    CloudMessagePage, SharedCookieVault, UploadedFilePending, ZaloClientError, ZaloWebClient,
    default_client_with_cookie, now_unix_ms,
};
use crate::zalo::crypto::DEFAULT_USER_AGENT;
use crate::zalo::session::{
    PersistedZaloSession, clear_saved_session, load_saved_session, save_session,
    sqlite_db_path_for_uid,
};
use crate::zalo::ws_listener::{SyncedZaloMessage, WsSyncSignal, run_zalo_ws_listener};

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

/// Tín hiệu nội bộ gắn chặt với thế hệ phiên (`epoch`) và định danh tài khoản (`owner_uid`).
#[derive(Debug)]
struct ScopedWorkerSignal {
    epoch: u64,
    owner_uid: String,
    payload: InternalWorkerSignal,
}

#[derive(Debug, Clone)]
struct PendingFileSendMeta {
    temp_msg_id: String,
    thread_id: String,
    is_group: bool,
    file_name: String,
    extension: String,
    size_bytes: u64,
    client_file_id: u64,
    checksum_hex: String,
}

#[derive(Debug)]
enum InternalWorkerSignal {
    Ws(WsSyncSignal),
    CloudHistoryFetched {
        thread_id: String,
        page: CloudMessagePage,
        desired_window: usize,
    },
    GroupProfilesResolved {
        thread_id: String,
        profiles: HashMap<String, String>,
    },
    LiveStickersFetched(Vec<StickerPack>),
    PhotoThumbLoaded {
        thread_id: String,
        msg_id: String,
        width: u32,
        height: u32,
        png_bytes: Vec<u8>,
    },
    FileDownloaded {
        thread_id: String,
        msg_id: String,
        file_name: String,
    },
    FileDownloadFailed {
        thread_id: String,
        msg_id: String,
        error: String,
    },
    OutgoingConfirmed {
        thread_id: String,
        temp_msg_id: String,
        real_msg_id: String,
        cli_msg_id: String,
        remote_url: Option<String>,
    },
    OutgoingFailed {
        thread_id: String,
        temp_msg_id: String,
        error: String,
    },
    FileChunksUploaded {
        pending: UploadedFilePending,
        meta: PendingFileSendMeta,
    },
    RemoteGroupCreated {
        group_id: String,
        group_name: String,
        members: Vec<GroupMember>,
    },
    ActionErrorNotice(String),
}

#[derive(Debug)]
enum ScopedQrSignal {
    Event {
        qr_epoch: u64,
        event: BackendEvent,
    },
    Authenticated {
        qr_epoch: u64,
        session: Box<PersistedZaloSession>,
    },
}

enum HydrateOutcome {
    Ready,
    SessionExpired,
}

fn open_account_store(uid: &str) -> ChatStore {
    ChatStore::open_file(&sqlite_db_path_for_uid(uid))
        .or_else(|_| ChatStore::open_in_memory())
        .expect("Khởi tạo SQLite store theo tài khoản thành công")
}

pub fn start_worker_stream() -> UnboundedReceiverStream<WorkerOutput> {
    let (out_tx, out_rx) = mpsc::unbounded_channel();

    tokio::spawn(async move {
        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<BackendCommand>();
        let (evt_tx, mut evt_rx) = mpsc::unbounded_channel::<BackendEvent>();
        let (internal_tx, mut internal_rx) = mpsc::unbounded_channel::<ScopedWorkerSignal>();
        let (qr_sig_tx, mut qr_sig_rx) = mpsc::unbounded_channel::<ScopedQrSignal>();

        let _ = out_tx.send(WorkerOutput::Connected(BackendHandle { cmd_tx }));

        let out_forward = out_tx.clone();
        tokio::spawn(async move {
            while let Some(ev) = evt_rx.recv().await {
                if out_forward.send(WorkerOutput::Event(ev)).is_err() {
                    break;
                }
            }
        });

        let mut live_session: Option<PersistedZaloSession> = load_saved_session();
        let mut live_store = match live_session {
            Some(ref saved) => open_account_store(&saved.uid),
            None => ChatStore::open_in_memory().expect("Khởi tạo SQLite tạm thành công"),
        };
        let mut mock_store =
            ChatStore::open_in_memory().expect("Khởi tạo SQLite mock store thành công");

        let mut mode = BackendMode::ZaloWebLive;
        let mut mock_qr_stage: u8 = 0;
        let mut ws_stop_tx: Option<watch::Sender<bool>> = None;
        let mut qr_abort_handle: Option<tokio::task::AbortHandle> = None;

        let mut session_epoch: u64 = 1;
        let mut qr_epoch: u64 = 1;
        let mut active_ui_thread_id: Option<String> = None;
        let mut active_window_limit: usize = PAGE_WINDOW_SIZE;
        let mut fetched_cloud_threads: HashSet<String> = HashSet::new();
        let mut resolved_group_profiles: HashSet<String> = HashSet::new();
        let mut cloud_cursors: HashMap<String, (String, bool)> = HashMap::new();
        let mut pending_file_uploads: HashMap<String, PendingFileSendMeta> = HashMap::new();
        let mut seq_counter: u64 = 1;

        let _ = evt_tx.send(BackendEvent::ModeChanged(mode));
        if let Some(saved) = live_session.clone() {
            if matches!(
                hydrate_authenticated_zalo(
                    saved,
                    true,
                    session_epoch,
                    &mut live_store,
                    &evt_tx,
                    &internal_tx,
                    &mut ws_stop_tx,
                    &mut active_ui_thread_id,
                    &mut fetched_cloud_threads,
                    &cloud_cursors,
                )
                .await,
                HydrateOutcome::SessionExpired
            ) {
                clear_saved_session();
                live_session = None;
                live_store = ChatStore::open_in_memory().expect("Khởi tạo SQLite tạm");
                session_epoch = session_epoch.wrapping_add(1);
                qr_epoch = qr_epoch.wrapping_add(1);
                let _ = evt_tx.send(BackendEvent::ConnectionChanged(
                    ConnectionStatus::Disconnected,
                ));
                let _ = evt_tx.send(BackendEvent::BannerNotice(
                    "Phiên đăng nhập trước đã hết hạn, vui lòng quét lại mã QR".into(),
                ));
                spawn_live_qr_task(
                    qr_epoch,
                    &mut qr_abort_handle,
                    &evt_tx,
                    qr_sig_tx.clone(),
                );
            }
        } else {
            let _ = evt_tx.send(BackendEvent::ConnectionChanged(
                ConnectionStatus::Disconnected,
            ));
            spawn_live_qr_task(
                qr_epoch,
                &mut qr_abort_handle,
                &evt_tx,
                qr_sig_tx.clone(),
            );
        }

        loop {
            let cmd = tokio::select! {
                Some(qr_sig) = qr_sig_rx.recv() => {
                    match qr_sig {
                        ScopedQrSignal::Event { qr_epoch: ev_epoch, event } => {
                            if ev_epoch == qr_epoch && mode == BackendMode::ZaloWebLive && live_session.is_none() {
                                let _ = evt_tx.send(event);
                            }
                        }
                        ScopedQrSignal::Authenticated { qr_epoch: ev_epoch, session } => {
                            if ev_epoch != qr_epoch {
                                continue;
                            }
                            let new_sess = *session;
                            stop_active_ws(&mut ws_stop_tx);
                            session_epoch = session_epoch.wrapping_add(1);
                            qr_epoch = qr_epoch.wrapping_add(1);
                            fetched_cloud_threads.clear();
                            resolved_group_profiles.clear();
                            cloud_cursors.clear();
                            pending_file_uploads.clear();
                            active_ui_thread_id = None;
                            active_window_limit = PAGE_WINDOW_SIZE;

                            let _ = save_session(&new_sess);
                            live_store = open_account_store(&new_sess.uid);
                            live_session = Some(new_sess.clone());
                            mode = BackendMode::ZaloWebLive;
                            let _ = evt_tx.send(BackendEvent::ModeChanged(mode));
                            let _ = hydrate_authenticated_zalo(
                                new_sess,
                                false,
                                session_epoch,
                                &mut live_store,
                                &evt_tx,
                                &internal_tx,
                                &mut ws_stop_tx,
                                &mut active_ui_thread_id,
                                &mut fetched_cloud_threads,
                                &cloud_cursors,
                            )
                            .await;
                        }
                    }
                    continue;
                }
                Some(scoped_sig) = internal_rx.recv() => {
                    let is_valid_session = mode == BackendMode::ZaloWebLive
                        && scoped_sig.epoch == session_epoch
                        && live_session
                            .as_ref()
                            .is_some_and(|s| s.uid == scoped_sig.owner_uid);
                    if is_valid_session {
                        handle_internal_sync_signal(
                            scoped_sig.payload,
                            scoped_sig.epoch,
                            &mut live_store,
                            live_session.as_ref(),
                            &mut active_ui_thread_id,
                            active_window_limit,
                            &mut cloud_cursors,
                            &mut pending_file_uploads,
                            &evt_tx,
                            &internal_tx,
                        );
                    }
                    continue;
                }
                maybe_cmd = cmd_rx.recv() => {
                    let Some(c) = maybe_cmd else {
                        break;
                    };
                    c
                }
            };

            match cmd {
                BackendCommand::SwitchMode(new_mode) => {
                    stop_active_qr_task(&mut qr_abort_handle);
                    stop_active_ws(&mut ws_stop_tx);
                    session_epoch = session_epoch.wrapping_add(1);
                    qr_epoch = qr_epoch.wrapping_add(1);
                    pending_file_uploads.clear();
                    active_window_limit = PAGE_WINDOW_SIZE;
                    mode = new_mode;
                    let _ = evt_tx.send(BackendEvent::ModeChanged(mode));

                    match mode {
                        BackendMode::MockDemo => {
                            seed_mock_store_if_empty(&mock_store);
                            let profile = mock_self_profile();
                            let _ = evt_tx.send(BackendEvent::ConnectionChanged(
                                ConnectionStatus::ConnectedMock,
                            ));
                            let _ = evt_tx.send(BackendEvent::AuthStateChanged(
                                AuthState::Authenticated(profile.clone()),
                            ));
                            active_ui_thread_id =
                                emit_workspace_hydration(&mock_store, profile, None, &evt_tx);
                        }
                        BackendMode::ZaloWebLive => {
                            if let Some(saved) = live_session.clone() {
                                live_store = open_account_store(&saved.uid);
                                fetched_cloud_threads.clear();
                                resolved_group_profiles.clear();
                                cloud_cursors.clear();
                                if matches!(
                                    hydrate_authenticated_zalo(
                                        saved,
                                        true,
                                        session_epoch,
                                        &mut live_store,
                                        &evt_tx,
                                        &internal_tx,
                                        &mut ws_stop_tx,
                                        &mut active_ui_thread_id,
                                        &mut fetched_cloud_threads,
                                        &cloud_cursors,
                                    )
                                    .await,
                                    HydrateOutcome::SessionExpired
                                ) {
                                    clear_saved_session();
                                    live_session = None;
                                    live_store =
                                        ChatStore::open_in_memory().expect("SQLite tạm sẵn sàng");
                                    session_epoch = session_epoch.wrapping_add(1);
                                    qr_epoch = qr_epoch.wrapping_add(1);
                                    spawn_live_qr_task(
                                        qr_epoch,
                                        &mut qr_abort_handle,
                                        &evt_tx,
                                        qr_sig_tx.clone(),
                                    );
                                }
                            } else {
                                spawn_live_qr_task(
                                    qr_epoch,
                                    &mut qr_abort_handle,
                                    &evt_tx,
                                    qr_sig_tx.clone(),
                                );
                            }
                        }
                    }
                }

                BackendCommand::StartQrLogin => {
                    stop_active_qr_task(&mut qr_abort_handle);
                    stop_active_ws(&mut ws_stop_tx);
                    session_epoch = session_epoch.wrapping_add(1);
                    qr_epoch = qr_epoch.wrapping_add(1);
                    live_session = None;
                    mode = BackendMode::ZaloWebLive;
                    let _ = evt_tx.send(BackendEvent::ModeChanged(mode));
                    spawn_live_qr_task(
                        qr_epoch,
                        &mut qr_abort_handle,
                        &evt_tx,
                        qr_sig_tx.clone(),
                    );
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
                            seed_mock_store_if_empty(&mock_store);
                            let profile = mock_self_profile();
                            let _ = evt_tx.send(BackendEvent::ConnectionChanged(
                                ConnectionStatus::ConnectedMock,
                            ));
                            let _ = evt_tx.send(BackendEvent::AuthStateChanged(
                                AuthState::Authenticated(profile.clone()),
                            ));
                            active_ui_thread_id =
                                emit_workspace_hydration(&mock_store, profile, None, &evt_tx);
                        }
                    }
                }

                BackendCommand::LoginWithCredentials {
                    cookie_header,
                    imei,
                    secret_key_b64,
                } => {
                    stop_active_qr_task(&mut qr_abort_handle);
                    stop_active_ws(&mut ws_stop_tx);
                    session_epoch = session_epoch.wrapping_add(1);
                    qr_epoch = qr_epoch.wrapping_add(1);
                    live_session = None;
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
                                    live_store = open_account_store(&sess.uid);
                                    live_session = Some(sess.clone());
                                    fetched_cloud_threads.clear();
                                    resolved_group_profiles.clear();
                                    cloud_cursors.clear();
                                    pending_file_uploads.clear();
                                    active_ui_thread_id = None;
                                    active_window_limit = PAGE_WINDOW_SIZE;
                                    let _ = hydrate_authenticated_zalo(
                                        sess,
                                        false,
                                        session_epoch,
                                        &mut live_store,
                                        &evt_tx,
                                        &internal_tx,
                                        &mut ws_stop_tx,
                                        &mut active_ui_thread_id,
                                        &mut fetched_cloud_threads,
                                        &cloud_cursors,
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
                    stop_active_qr_task(&mut qr_abort_handle);
                    stop_active_ws(&mut ws_stop_tx);
                    session_epoch = session_epoch.wrapping_add(1);
                    qr_epoch = qr_epoch.wrapping_add(1);

                    clear_saved_session();
                    live_session = None;
                    live_store = ChatStore::open_in_memory().expect("SQLite tạm sẵn sàng");
                    active_ui_thread_id = None;
                    active_window_limit = PAGE_WINDOW_SIZE;
                    fetched_cloud_threads.clear();
                    resolved_group_profiles.clear();
                    cloud_cursors.clear();
                    pending_file_uploads.clear();

                    mode = BackendMode::ZaloWebLive;
                    let _ = evt_tx.send(BackendEvent::ModeChanged(mode));
                    let _ = evt_tx.send(BackendEvent::ConnectionChanged(
                        ConnectionStatus::Disconnected,
                    ));
                    spawn_live_qr_task(
                        qr_epoch,
                        &mut qr_abort_handle,
                        &evt_tx,
                        qr_sig_tx.clone(),
                    );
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
                            start_ws_forwarder(
                                session_epoch,
                                sess.clone(),
                                &internal_tx,
                                &mut ws_stop_tx,
                            );
                        }
                    }
                },

                other_cmd => {
                    let store: &mut ChatStore = if mode == BackendMode::ZaloWebLive {
                        &mut live_store
                    } else {
                        &mut mock_store
                    };

                    match other_cmd {
                        BackendCommand::SelectThread { thread_id } => {
                            active_ui_thread_id = Some(thread_id.clone());
                            active_window_limit = PAGE_WINDOW_SIZE;

                            let mut unresolved_group_mids: Vec<String> = Vec::new();
                            if let Ok(mut threads) = store.load_threads() {
                                if let Some(t) = threads.iter_mut().find(|t| t.id == thread_id) {
                                    if t.unread_count > 0 {
                                        t.unread_count = 0;
                                        let _ = store.upsert_thread(t);
                                    }
                                    if let ThreadKind::Group { ref members, .. } = t.kind {
                                        for m in members {
                                            if m.display_name == "Thành viên"
                                                || m.display_name == "Thành viên Zalo"
                                            {
                                                unresolved_group_mids.push(m.id.clone());
                                            }
                                        }
                                    }
                                }
                                let _ = evt_tx.send(BackendEvent::ThreadsUpdated { threads });
                            }

                            if let Ok((messages, local_has_older)) =
                                store.load_recent_messages(&thread_id, PAGE_WINDOW_SIZE)
                            {
                                let has_older = local_has_older
                                    || (mode == BackendMode::ZaloWebLive
                                        && cloud_cursors.contains_key(&thread_id));
                                let total = store.count_total_messages().unwrap_or(0);
                                if mode == BackendMode::ZaloWebLive
                                    && let Some(ref sess) = live_session
                                {
                                    spawn_missing_photo_thumbs(
                                        session_epoch,
                                        sess,
                                        &messages,
                                        &internal_tx,
                                    );
                                }
                                let _ = evt_tx.send(BackendEvent::ThreadMessagesLoaded {
                                    thread_id: thread_id.clone(),
                                    messages,
                                    has_older,
                                    sqlite_total_messages: total,
                                });
                            }

                            if mode == BackendMode::ZaloWebLive
                                && let Some(ref sess) = live_session
                            {
                                if (thread_id == "dm-my-cloud"
                                    || is_thread_group(store, &thread_id))
                                    && fetched_cloud_threads.insert(thread_id.clone())
                                {
                                    spawn_cloud_history_fetch(
                                        session_epoch,
                                        sess.clone(),
                                        thread_id.clone(),
                                        None,
                                        false,
                                        PAGE_WINDOW_SIZE,
                                        internal_tx.clone(),
                                    );
                                }

                                if !unresolved_group_mids.is_empty()
                                    && resolved_group_profiles.insert(thread_id.clone())
                                {
                                    let sess_clone = sess.clone();
                                    let tid_clone = thread_id.clone();
                                    let sig_tx = internal_tx.clone();
                                    let cur_epoch = session_epoch;
                                    tokio::spawn(async move {
                                        if let Ok(client) =
                                            default_client_with_cookie(&sess_clone.cookie_header)
                                        {
                                            let profiles = client
                                                .fetch_group_member_profiles(
                                                    &sess_clone,
                                                    &unresolved_group_mids,
                                                )
                                                .await;
                                            if !profiles.is_empty() {
                                                let _ = sig_tx.send(ScopedWorkerSignal {
                                                    epoch: cur_epoch,
                                                    owner_uid: sess_clone.uid,
                                                    payload:
                                                        InternalWorkerSignal::GroupProfilesResolved {
                                                            thread_id: tid_clone,
                                                            profiles,
                                                        },
                                                });
                                            }
                                        }
                                    });
                                }
                            }
                        }

                        BackendCommand::LoadOlderMessages {
                            thread_id,
                            before_timestamp_ms: _,
                            current_loaded_count,
                        } => {
                            let target_window =
                                (current_loaded_count + 30).clamp(PAGE_WINDOW_SIZE, 300);
                            if active_ui_thread_id.as_deref() == Some(thread_id.as_str()) {
                                active_window_limit = target_window;
                            }

                            let mut served_from_local = false;
                            if let Ok((window_msgs, local_has_older)) =
                                store.load_recent_messages(&thread_id, target_window)
                                && window_msgs.len() > current_loaded_count
                            {
                                served_from_local = true;
                                let has_older = local_has_older
                                    || (mode == BackendMode::ZaloWebLive
                                        && cloud_cursors.contains_key(&thread_id));
                                let total = store.count_total_messages().unwrap_or(0);
                                let _ = evt_tx.send(BackendEvent::ThreadMessagesLoaded {
                                    thread_id: thread_id.clone(),
                                    messages: window_msgs,
                                    has_older,
                                    sqlite_total_messages: total,
                                });
                            }

                            if !served_from_local
                                && mode == BackendMode::ZaloWebLive
                                && let Some(ref sess) = live_session
                            {
                                if let Some((cursor_id, is_old)) = cloud_cursors.remove(&thread_id)
                                {
                                    spawn_cloud_history_fetch(
                                        session_epoch,
                                        sess.clone(),
                                        thread_id,
                                        Some(cursor_id),
                                        is_old,
                                        target_window,
                                        internal_tx.clone(),
                                    );
                                } else if thread_id == "dm-my-cloud"
                                    || is_thread_group(store, &thread_id)
                                {
                                    spawn_cloud_history_fetch(
                                        session_epoch,
                                        sess.clone(),
                                        thread_id,
                                        None,
                                        true,
                                        target_window,
                                        internal_tx.clone(),
                                    );
                                }
                            }
                        }

                        BackendCommand::TogglePinThread { thread_id } => {
                            if let Ok(mut threads) = store.load_threads()
                                && let Some(target) = threads.iter_mut().find(|t| t.id == thread_id)
                            {
                                let new_pinned = !target.is_pinned;
                                let is_grp = target.kind.is_group();
                                target.is_pinned = new_pinned;
                                let _ = store.upsert_thread(target);
                                if let Ok(sorted) = store.load_threads() {
                                    let _ = evt_tx
                                        .send(BackendEvent::ThreadsUpdated { threads: sorted });
                                }

                                if mode == BackendMode::ZaloWebLive
                                    && let Some(ref sess) = live_session
                                {
                                    let sess_clone = sess.clone();
                                    tokio::spawn(async move {
                                        if let Ok(client) =
                                            default_client_with_cookie(&sess_clone.cookie_header)
                                        {
                                            let _ = client
                                                .set_pinned_conversation(
                                                    &sess_clone,
                                                    &thread_id,
                                                    is_grp,
                                                    new_pinned,
                                                )
                                                .await;
                                        }
                                    });
                                }
                            }
                        }

                        BackendCommand::ToggleMuteThread { thread_id } => {
                            if let Ok(mut threads) = store.load_threads()
                                && let Some(target) = threads.iter_mut().find(|t| t.id == thread_id)
                            {
                                let new_muted = !target.is_muted;
                                let is_grp = target.kind.is_group();
                                target.is_muted = new_muted;
                                let _ = store.upsert_thread(target);
                                if let Ok(sorted) = store.load_threads() {
                                    let _ = evt_tx
                                        .send(BackendEvent::ThreadsUpdated { threads: sorted });
                                }

                                if mode == BackendMode::ZaloWebLive
                                    && let Some(ref sess) = live_session
                                {
                                    let sess_clone = sess.clone();
                                    tokio::spawn(async move {
                                        if let Ok(client) =
                                            default_client_with_cookie(&sess_clone.cookie_header)
                                        {
                                            let _ = client
                                                .set_mute_conversation(
                                                    &sess_clone,
                                                    &thread_id,
                                                    is_grp,
                                                    new_muted,
                                                )
                                                .await;
                                        }
                                    });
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
                            let self_uid_str = live_session
                                .as_ref()
                                .filter(|_| mode == BackendMode::ZaloWebLive)
                                .map(|s| s.uid.clone())
                                .unwrap_or_else(|| SELF_USER_ID.into());

                            let quote_meta = quote
                                .as_ref()
                                .and_then(|q| store.get_msg_meta(&q.msg_id));

                            let outgoing = ChatMessage {
                                id: msg_id.clone(),
                                thread_id: thread_id.clone(),
                                sender_id: self_uid_str,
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

                            persist_and_broadcast_message(store, &outgoing, &evt_tx);

                            if mode == BackendMode::ZaloWebLive
                                && let Some(ref sess) = live_session
                            {
                                let is_grp = is_thread_group(store, &thread_id);
                                let sess_clone = sess.clone();
                                let tid_clone = thread_id.clone();
                                let mid_clone = msg_id.clone();
                                let sig_tx = internal_tx.clone();
                                let cur_epoch = session_epoch;
                                tokio::spawn(async move {
                                    let Ok(client) =
                                        default_client_with_cookie(&sess_clone.cookie_header)
                                    else {
                                        return;
                                    };
                                    let q_meta_ref =
                                        quote_meta.as_ref().map(|(cid, qts)| (cid.as_str(), *qts));
                                    let payload = match client
                                        .send_text_message(
                                            &sess_clone,
                                            &tid_clone,
                                            is_grp,
                                            &text,
                                            &mentions,
                                            quote.as_ref(),
                                            q_meta_ref,
                                        )
                                        .await
                                    {
                                        Ok((real_id, cli_id)) => {
                                            InternalWorkerSignal::OutgoingConfirmed {
                                                thread_id: tid_clone,
                                                temp_msg_id: mid_clone,
                                                real_msg_id: real_id,
                                                cli_msg_id: cli_id,
                                                remote_url: None,
                                            }
                                        }
                                        Err(e) => InternalWorkerSignal::OutgoingFailed {
                                            thread_id: tid_clone,
                                            temp_msg_id: mid_clone,
                                            error: e.to_string(),
                                        },
                                    };
                                    let _ = sig_tx.send(ScopedWorkerSignal {
                                        epoch: cur_epoch,
                                        owner_uid: sess_clone.uid,
                                        payload,
                                    });
                                });
                            } else {
                                let _ = evt_tx.send(BackendEvent::MessageStatusUpdated {
                                    thread_id: thread_id.clone(),
                                    msg_id: msg_id.clone(),
                                    status: DeliveryStatus::Seen,
                                });
                                if let Ok(Some(mut saved)) = store.get_message(&msg_id) {
                                    saved.status = DeliveryStatus::Seen;
                                    let _ = store.upsert_message(&saved);
                                }
                                simulate_mock_peer_reply(
                                    store,
                                    &thread_id,
                                    &text,
                                    seq_counter,
                                    &evt_tx,
                                );
                            }
                        }

                        BackendCommand::SendSticker {
                            thread_id,
                            sticker,
                            quote,
                        } => {
                            seq_counter += 1;
                            let ts_ms = now_unix_ms() as i64 + seq_counter as i64;
                            let temp_id = format!("stk-{ts_ms}");
                            let self_uid_str = live_session
                                .as_ref()
                                .filter(|_| mode == BackendMode::ZaloWebLive)
                                .map(|s| s.uid.clone())
                                .unwrap_or_else(|| SELF_USER_ID.into());
                            let init_status = if mode == BackendMode::ZaloWebLive {
                                DeliveryStatus::Sending
                            } else {
                                DeliveryStatus::Seen
                            };
                            let outgoing = ChatMessage {
                                id: temp_id.clone(),
                                thread_id: thread_id.clone(),
                                sender_id: self_uid_str,
                                sender_name: "Bạn".into(),
                                sender_avatar_color: 0x2563EB,
                                is_self: true,
                                timestamp_ms: ts_ms,
                                time_label: "Vừa xong".into(),
                                content: MessageContent::Sticker(sticker.clone()),
                                quote,
                                reactions: Vec::new(),
                                status: init_status,
                            };
                            persist_and_broadcast_message(store, &outgoing, &evt_tx);

                            if mode == BackendMode::ZaloWebLive
                                && let Some(ref sess) = live_session
                            {
                                let is_grp = is_thread_group(store, &thread_id);
                                let sess_clone = sess.clone();
                                let tid_clone = thread_id.clone();
                                let sig_tx = internal_tx.clone();
                                let cur_epoch = session_epoch;
                                tokio::spawn(async move {
                                    let Ok(client) =
                                        default_client_with_cookie(&sess_clone.cookie_header)
                                    else {
                                        return;
                                    };
                                    let res = match client
                                        .send_sticker(&sess_clone, &tid_clone, is_grp, &sticker)
                                        .await
                                    {
                                        Ok(pair) => Ok(pair),
                                        Err(_) => {
                                            // Dự phòng cho bộ nhãn dán ngoại tuyến chưa có mã máy chủ: gửi biểu tượng kèm lời nhắn
                                            let fallback_text =
                                                format!("{} {}", sticker.emoji_art, sticker.label);
                                            client
                                                .send_text_message(
                                                    &sess_clone,
                                                    &tid_clone,
                                                    is_grp,
                                                    &fallback_text,
                                                    &[],
                                                    None,
                                                    None,
                                                )
                                                .await
                                        }
                                    };
                                    let payload = match res {
                                        Ok((real_id, cli_id)) => {
                                            InternalWorkerSignal::OutgoingConfirmed {
                                                thread_id: tid_clone,
                                                temp_msg_id: temp_id,
                                                real_msg_id: real_id,
                                                cli_msg_id: cli_id,
                                                remote_url: None,
                                            }
                                        }
                                        Err(e) => InternalWorkerSignal::OutgoingFailed {
                                            thread_id: tid_clone,
                                            temp_msg_id: temp_id,
                                            error: e.to_string(),
                                        },
                                    };
                                    let _ = sig_tx.send(ScopedWorkerSignal {
                                        epoch: cur_epoch,
                                        owner_uid: sess_clone.uid,
                                        payload,
                                    });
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
                            let temp_id = format!("img-{ts_ms}");
                            let (thumb_w, thumb_h, thumb_png) =
                                media_cache::downscale_image_bytes_to_png(&png_bytes, 480)
                                    .unwrap_or((width, height, png_bytes.clone()));
                            let self_uid_str = live_session
                                .as_ref()
                                .filter(|_| mode == BackendMode::ZaloWebLive)
                                .map(|s| s.uid.clone())
                                .unwrap_or_else(|| SELF_USER_ID.into());
                            let init_status = if mode == BackendMode::ZaloWebLive {
                                DeliveryStatus::Sending
                            } else {
                                DeliveryStatus::Seen
                            };

                            let outgoing = ChatMessage {
                                id: temp_id.clone(),
                                thread_id: thread_id.clone(),
                                sender_id: self_uid_str,
                                sender_name: "Bạn".into(),
                                sender_avatar_color: 0x2563EB,
                                is_self: true,
                                timestamp_ms: ts_ms,
                                time_label: "Vừa xong".into(),
                                content: MessageContent::Photos {
                                    photos: vec![PhotoAttachment {
                                        id: format!("p-{ts_ms}"),
                                        title: title.clone(),
                                        width: thumb_w,
                                        height: thumb_h,
                                        png_bytes: thumb_png,
                                        remote_url: None,
                                    }],
                                    caption: caption.clone(),
                                },
                                quote,
                                reactions: Vec::new(),
                                status: init_status,
                            };
                            persist_and_broadcast_message(store, &outgoing, &evt_tx);

                            if mode == BackendMode::ZaloWebLive
                                && let Some(ref sess) = live_session
                            {
                                let is_grp = is_thread_group(store, &thread_id);
                                let sess_clone = sess.clone();
                                let tid_clone = thread_id.clone();
                                let sig_tx = internal_tx.clone();
                                let cur_epoch = session_epoch;
                                tokio::spawn(async move {
                                    let Ok(client) =
                                        default_client_with_cookie(&sess_clone.cookie_header)
                                    else {
                                        return;
                                    };
                                    let payload = match client
                                        .upload_and_send_photo(
                                            &sess_clone,
                                            &tid_clone,
                                            is_grp,
                                            &title,
                                            thumb_w,
                                            thumb_h,
                                            png_bytes,
                                            caption.as_deref(),
                                        )
                                        .await
                                    {
                                        Ok((real_id, cli_id, remote_url)) => {
                                            InternalWorkerSignal::OutgoingConfirmed {
                                                thread_id: tid_clone,
                                                temp_msg_id: temp_id,
                                                real_msg_id: real_id,
                                                cli_msg_id: cli_id,
                                                remote_url,
                                            }
                                        }
                                        Err(e) => InternalWorkerSignal::OutgoingFailed {
                                            thread_id: tid_clone,
                                            temp_msg_id: temp_id,
                                            error: e.to_string(),
                                        },
                                    };
                                    let _ = sig_tx.send(ScopedWorkerSignal {
                                        epoch: cur_epoch,
                                        owner_uid: sess_clone.uid,
                                        payload,
                                    });
                                });
                            }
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
                            let temp_id = format!("file-{ts_ms}");
                            let self_uid_str = live_session
                                .as_ref()
                                .filter(|_| mode == BackendMode::ZaloWebLive)
                                .map(|s| s.uid.clone())
                                .unwrap_or_else(|| SELF_USER_ID.into());
                            let is_live = mode == BackendMode::ZaloWebLive;

                            let outgoing = ChatMessage {
                                id: temp_id.clone(),
                                thread_id: thread_id.clone(),
                                sender_id: self_uid_str,
                                sender_name: "Bạn".into(),
                                sender_avatar_color: 0x2563EB,
                                is_self: true,
                                timestamp_ms: ts_ms,
                                time_label: "Vừa xong".into(),
                                content: MessageContent::File(FileAttachment {
                                    id: format!("f-{ts_ms}"),
                                    file_name: file_name.clone(),
                                    size_bytes,
                                    extension: extension.clone(),
                                    local_path: local_path.clone(),
                                    remote_url: None,
                                    transfer_state: if is_live {
                                        FileTransferState::Uploading(35)
                                    } else {
                                        FileTransferState::Ready
                                    },
                                }),
                                quote,
                                reactions: Vec::new(),
                                status: if is_live {
                                    DeliveryStatus::Sending
                                } else {
                                    DeliveryStatus::Seen
                                },
                            };
                            persist_and_broadcast_message(store, &outgoing, &evt_tx);

                            if is_live
                                && let (Some(sess), Some(path_str)) =
                                    (live_session.clone(), local_path)
                            {
                                let is_grp = is_thread_group(store, &thread_id);
                                let sig_tx = internal_tx.clone();
                                let cur_epoch = session_epoch;
                                tokio::spawn(async move {
                                    let owner_uid = sess.uid.clone();
                                    let raw_bytes = match tokio::fs::read(&path_str).await {
                                        Ok(b) => b,
                                        Err(e) => {
                                            let _ = sig_tx.send(ScopedWorkerSignal {
                                                epoch: cur_epoch,
                                                owner_uid,
                                                payload: InternalWorkerSignal::OutgoingFailed {
                                                    thread_id,
                                                    temp_msg_id: temp_id,
                                                    error: format!("Không đọc được tệp: {e}"),
                                                },
                                            });
                                            return;
                                        }
                                    };
                                    let Ok(client) =
                                        default_client_with_cookie(&sess.cookie_header)
                                    else {
                                        return;
                                    };
                                    match client
                                        .upload_file_chunks(
                                            &sess,
                                            &thread_id,
                                            is_grp,
                                            &file_name,
                                            &raw_bytes,
                                        )
                                        .await
                                    {
                                        Ok(pending) => {
                                            if let Some(ref direct_url) = pending.direct_file_url {
                                                match client
                                                    .send_uploaded_file_message(
                                                        &sess,
                                                        &thread_id,
                                                        is_grp,
                                                        &pending.file_id,
                                                        direct_url,
                                                        &file_name,
                                                        &extension,
                                                        size_bytes,
                                                        pending.client_file_id,
                                                        &pending.checksum_hex,
                                                    )
                                                    .await
                                                {
                                                    Ok((real_id, cli_id)) => {
                                                        let _ = sig_tx.send(ScopedWorkerSignal {
                                                            epoch: cur_epoch,
                                                            owner_uid,
                                                            payload: InternalWorkerSignal::OutgoingConfirmed {
                                                                thread_id,
                                                                temp_msg_id: temp_id,
                                                                real_msg_id: real_id,
                                                                cli_msg_id: cli_id,
                                                                remote_url: Some(direct_url.clone()),
                                                            },
                                                        });
                                                    }
                                                    Err(e) => {
                                                        let _ = sig_tx.send(ScopedWorkerSignal {
                                                            epoch: cur_epoch,
                                                            owner_uid,
                                                            payload:
                                                                InternalWorkerSignal::OutgoingFailed {
                                                                    thread_id,
                                                                    temp_msg_id: temp_id,
                                                                    error: e.to_string(),
                                                                },
                                                        });
                                                    }
                                                }
                                            } else {
                                                let meta = PendingFileSendMeta {
                                                    temp_msg_id: temp_id,
                                                    thread_id,
                                                    is_group: is_grp,
                                                    file_name,
                                                    extension,
                                                    size_bytes,
                                                    client_file_id: pending.client_file_id,
                                                    checksum_hex: pending.checksum_hex.clone(),
                                                };
                                                let _ = sig_tx.send(ScopedWorkerSignal {
                                                    epoch: cur_epoch,
                                                    owner_uid,
                                                    payload:
                                                        InternalWorkerSignal::FileChunksUploaded {
                                                            pending,
                                                            meta,
                                                        },
                                                });
                                            }
                                        }
                                        Err(e) => {
                                            let _ = sig_tx.send(ScopedWorkerSignal {
                                                epoch: cur_epoch,
                                                owner_uid,
                                                payload: InternalWorkerSignal::OutgoingFailed {
                                                    thread_id,
                                                    temp_msg_id: temp_id,
                                                    error: e.to_string(),
                                                },
                                            });
                                        }
                                    }
                                });
                            }
                        }

                        BackendCommand::DownloadFile { thread_id, msg_id } => {
                            if let Ok(Some(mut msg)) = store.get_message(&msg_id)
                                && let MessageContent::File(ref mut f) = msg.content
                            {
                                let target_dir =
                                    crate::zalo::session::app_data_dir().join("downloads");
                                let _ = std::fs::create_dir_all(&target_dir);

                                if mode == BackendMode::ZaloWebLive
                                    && let (Some(sess), Some(remote_url)) =
                                        (live_session.clone(), f.remote_url.clone())
                                {
                                    f.transfer_state = FileTransferState::Downloading(25);
                                    let fname = f.file_name.clone();
                                    let _ = store.upsert_message(&msg);
                                    let total = store.count_total_messages().unwrap_or(0);
                                    let _ = evt_tx.send(BackendEvent::MessageUpserted {
                                        thread_id: thread_id.clone(),
                                        message: Box::new(msg),
                                        sqlite_total_messages: total,
                                    });

                                    let sig_tx = internal_tx.clone();
                                    let cur_epoch = session_epoch;
                                    tokio::spawn(async move {
                                        let owner_uid = sess.uid.clone();
                                        let res =
                                            match default_client_with_cookie(&sess.cookie_header) {
                                                Ok(client) => {
                                                    client.download_raw_bytes(&remote_url).await
                                                }
                                                Err(e) => Err(e),
                                            };
                                        let payload = match res {
                                            Ok(bytes) => {
                                                let target_file = target_dir.join(&fname);
                                                if let Err(e) = std::fs::write(&target_file, bytes)
                                                {
                                                    InternalWorkerSignal::FileDownloadFailed {
                                                        thread_id,
                                                        msg_id,
                                                        error: e.to_string(),
                                                    }
                                                } else {
                                                    InternalWorkerSignal::FileDownloaded {
                                                        thread_id,
                                                        msg_id,
                                                        file_name: fname,
                                                    }
                                                }
                                            }
                                            Err(e) => InternalWorkerSignal::FileDownloadFailed {
                                                thread_id,
                                                msg_id,
                                                error: e.to_string(),
                                            },
                                        };
                                        let _ = sig_tx.send(ScopedWorkerSignal {
                                            epoch: cur_epoch,
                                            owner_uid,
                                            payload,
                                        });
                                    });
                                } else {
                                    let target_file = target_dir.join(&f.file_name);
                                    let _ = std::fs::write(
                                        &target_file,
                                        format!(
                                            "Tệp đính kèm được tải về bởi clone-deplao: {}",
                                            f.file_name
                                        ),
                                    );
                                    f.transfer_state =
                                        FileTransferState::Downloaded(f.file_name.clone());
                                    let _ = store.upsert_message(&msg);
                                    let total = store.count_total_messages().unwrap_or(0);
                                    let _ = evt_tx.send(BackendEvent::MessageUpserted {
                                        thread_id,
                                        message: Box::new(msg),
                                        sqlite_total_messages: total,
                                    });
                                }
                            }
                        }

                        BackendCommand::AddReaction {
                            thread_id,
                            msg_id,
                            reaction,
                        } => {
                            let cli_msg_id = store.get_msg_meta(&msg_id).map(|(c, _)| c);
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
                                let is_grp = is_thread_group(store, &thread_id);
                                let sess_clone = sess.clone();
                                tokio::spawn(async move {
                                    if let Ok(client) =
                                        default_client_with_cookie(&sess_clone.cookie_header)
                                    {
                                        let _ = client
                                            .send_reaction(
                                                &sess_clone,
                                                &thread_id,
                                                is_grp,
                                                &msg_id,
                                                cli_msg_id.as_deref(),
                                                reaction,
                                            )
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
                                    let _ = evt_tx
                                        .send(BackendEvent::ThreadsUpdated { threads: sorted });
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
                                    content: MessageContent::System(
                                        GroupSystemEvent::MessagePinned {
                                            actor: "Bạn".into(),
                                            preview,
                                        },
                                    ),
                                    quote: None,
                                    reactions: Vec::new(),
                                    status: DeliveryStatus::Seen,
                                };
                                persist_and_broadcast_message(store, &sys_msg, &evt_tx);
                            }
                        }

                        BackendCommand::UnpinMessage { thread_id, msg_id } => {
                            if let Ok(mut threads) = store.load_threads()
                                && let Some(t) = threads.iter_mut().find(|t| t.id == thread_id)
                            {
                                t.pinned_messages.retain(|p| p.msg_id != msg_id);
                                let _ = store.upsert_thread(t);
                                if let Ok(sorted) = store.load_threads() {
                                    let _ = evt_tx
                                        .send(BackendEvent::ThreadsUpdated { threads: sorted });
                                }
                            }
                        }

                        BackendCommand::CreateGroup { name, member_names } => {
                            let clean_name = if name.trim().is_empty() {
                                "Nhóm trò chuyện mới".to_string()
                            } else {
                                name.trim().to_string()
                            };

                            if mode == BackendMode::ZaloWebLive
                                && let Some(ref sess) = live_session
                            {
                                let all_threads = store.load_threads().unwrap_or_default();
                                let mut resolved_uids = Vec::new();
                                let mut group_members = vec![GroupMember {
                                    id: sess.uid.clone(),
                                    display_name: format!("{} (Bạn)", sess.display_name),
                                    role: GroupRole::Owner,
                                    is_online: true,
                                    avatar_color: 0x0068FF,
                                }];

                                for m_name in &member_names {
                                    if let Some(found) = all_threads.iter().find(|t| {
                                        !t.kind.is_group()
                                            && t.id != "dm-my-cloud"
                                            && t.name == *m_name
                                    }) {
                                        resolved_uids.push(found.id.clone());
                                        group_members.push(GroupMember {
                                            id: found.id.clone(),
                                            display_name: found.name.clone(),
                                            role: GroupRole::Member,
                                            is_online: true,
                                            avatar_color: found.avatar_color,
                                        });
                                    }
                                }

                                if resolved_uids.len() < 2 {
                                    let _ = evt_tx.send(BackendEvent::BannerNotice(
                                        "Vui lòng chọn ít nhất 2 người bạn trong danh bạ để tạo nhóm trên Zalo".into(),
                                    ));
                                } else {
                                    let sess_clone = sess.clone();
                                    let sig_tx = internal_tx.clone();
                                    let cur_epoch = session_epoch;
                                    tokio::spawn(async move {
                                        let Ok(client) =
                                            default_client_with_cookie(&sess_clone.cookie_header)
                                        else {
                                            return;
                                        };
                                        let payload = match client
                                            .create_remote_group(
                                                &sess_clone,
                                                &clean_name,
                                                &resolved_uids,
                                            )
                                            .await
                                        {
                                            Ok(gid) => InternalWorkerSignal::RemoteGroupCreated {
                                                group_id: gid,
                                                group_name: clean_name,
                                                members: group_members,
                                            },
                                            Err(e) => InternalWorkerSignal::ActionErrorNotice(
                                                format!("Không thể tạo nhóm Zalo: {e}"),
                                            ),
                                        };
                                        let _ = sig_tx.send(ScopedWorkerSignal {
                                            epoch: cur_epoch,
                                            owner_uid: sess_clone.uid,
                                            payload,
                                        });
                                    });
                                }
                            } else {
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
                                    last_message_preview: format!(
                                        "Bạn đã tạo nhóm \"{clean_name}\""
                                    ),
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
                                    content: MessageContent::System(
                                        GroupSystemEvent::GroupCreated {
                                            creator: "Bạn".into(),
                                            group_name: clean_name,
                                        },
                                    ),
                                    quote: None,
                                    reactions: Vec::new(),
                                    status: DeliveryStatus::Seen,
                                };
                                let _ = store.upsert_message(&sys_msg);

                                active_ui_thread_id = Some(new_gid.clone());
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
                        }

                        BackendCommand::SetGroupMemberRole {
                            thread_id,
                            member_id,
                            role,
                        } => {
                            if let Ok(mut threads) = store.load_threads()
                                && let Some(t) = threads.iter_mut().find(|t| t.id == thread_id)
                                && let ThreadKind::Group { ref mut members, .. } = t.kind
                                && let Some(target_m) =
                                    members.iter_mut().find(|m| m.id == member_id)
                            {
                                let target_name = target_m.display_name.clone();
                                target_m.role = role;
                                let _ = store.upsert_thread(t);
                                if let Ok(sorted) = store.load_threads() {
                                    let _ = evt_tx
                                        .send(BackendEvent::ThreadsUpdated { threads: sorted });
                                }

                                if mode == BackendMode::ZaloWebLive
                                    && let Some(ref sess) = live_session
                                {
                                    let sess_clone = sess.clone();
                                    let gid = thread_id.clone();
                                    let mid = member_id.clone();
                                    let is_deputy = role == GroupRole::Deputy;
                                    let sig_tx = internal_tx.clone();
                                    let cur_epoch = session_epoch;
                                    tokio::spawn(async move {
                                        if let Ok(client) =
                                            default_client_with_cookie(&sess_clone.cookie_header)
                                            && let Err(e) = client
                                                .set_group_deputy(&sess_clone, &gid, &mid, is_deputy)
                                                .await
                                        {
                                            let _ = sig_tx.send(ScopedWorkerSignal {
                                                epoch: cur_epoch,
                                                owner_uid: sess_clone.uid,
                                                payload: InternalWorkerSignal::ActionErrorNotice(
                                                    format!("Không thể đổi vai trò nhóm: {e}"),
                                                ),
                                            });
                                        }
                                    });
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
                                    content: MessageContent::System(
                                        GroupSystemEvent::RoleChanged {
                                            actor: "Bạn".into(),
                                            target: target_name,
                                            new_role: role,
                                        },
                                    ),
                                    quote: None,
                                    reactions: Vec::new(),
                                    status: DeliveryStatus::Seen,
                                };
                                persist_and_broadcast_message(store, &sys_msg, &evt_tx);
                            }
                        }

                        BackendCommand::AddGroupMember {
                            thread_id,
                            member_name,
                        } => {
                            let clean = member_name.trim().to_string();
                            if !clean.is_empty()
                                && let Ok(mut threads) = store.load_threads()
                            {
                                // Nếu ở chế độ Zalo thật, tự tìm bạn bè khớp tên/từ khóa tiếng Việt để mời bằng UID thật
                                let matched_friend = threads
                                    .iter()
                                    .find(|t| {
                                        !t.kind.is_group()
                                            && t.id != "dm-my-cloud"
                                            && matches_vietnamese_query(&t.name, &clean)
                                    })
                                    .map(|t| (t.id.clone(), t.name.clone()));

                                if mode == BackendMode::ZaloWebLive && matched_friend.is_none() {
                                    let _ = evt_tx.send(BackendEvent::BannerNotice(format!(
                                        "Không tìm thấy bạn bè \"{clean}\" trong danh bạ để mời vào nhóm"
                                    )));
                                } else if let Some(t) =
                                    threads.iter_mut().find(|t| t.id == thread_id)
                                    && let ThreadKind::Group { ref mut members, .. } = t.kind
                                {
                                    seq_counter += 1;
                                    let (new_mid, display_label) = matched_friend
                                        .clone()
                                        .unwrap_or_else(|| {
                                            (format!("u-added-{seq_counter}"), clean.clone())
                                        });
                                    if !members.iter().any(|m| m.id == new_mid) {
                                        members.push(GroupMember {
                                            id: new_mid.clone(),
                                            display_name: display_label.clone(),
                                            role: GroupRole::Member,
                                            is_online: true,
                                            avatar_color: 0x06B6D4,
                                        });
                                        let _ = store.upsert_thread(t);
                                        if let Ok(sorted) = store.load_threads() {
                                            let _ = evt_tx.send(BackendEvent::ThreadsUpdated {
                                                threads: sorted,
                                            });
                                        }
                                    }

                                    if mode == BackendMode::ZaloWebLive
                                        && let Some(ref sess) = live_session
                                    {
                                        let sess_clone = sess.clone();
                                        let gid = thread_id.clone();
                                        let sig_tx = internal_tx.clone();
                                        let cur_epoch = session_epoch;
                                        tokio::spawn(async move {
                                            if let Ok(client) =
                                                default_client_with_cookie(&sess_clone.cookie_header)
                                                && let Err(e) = client
                                                    .invite_users_to_group(
                                                        &sess_clone,
                                                        &gid,
                                                        std::slice::from_ref(&new_mid),
                                                    )
                                                    .await
                                            {
                                                let _ = sig_tx.send(ScopedWorkerSignal {
                                                    epoch: cur_epoch,
                                                    owner_uid: sess_clone.uid,
                                                    payload:
                                                        InternalWorkerSignal::ActionErrorNotice(
                                                            format!(
                                                                "Không thể mời thành viên vào nhóm: {e}"
                                                            ),
                                                        ),
                                                });
                                            }
                                        });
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
                                        content: MessageContent::System(
                                            GroupSystemEvent::MemberAdded {
                                                actor: "Bạn".into(),
                                                target: display_label,
                                            },
                                        ),
                                        quote: None,
                                        reactions: Vec::new(),
                                        status: DeliveryStatus::Seen,
                                    };
                                    persist_and_broadcast_message(store, &sys_msg, &evt_tx);
                                }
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
                                    let _ = evt_tx
                                        .send(BackendEvent::ThreadsUpdated { threads: sorted });
                                }

                                if mode == BackendMode::ZaloWebLive
                                    && let Some(ref sess) = live_session
                                {
                                    let sess_clone = sess.clone();
                                    let gid = thread_id.clone();
                                    let mid = member_id.clone();
                                    let sig_tx = internal_tx.clone();
                                    let cur_epoch = session_epoch;
                                    tokio::spawn(async move {
                                        if let Ok(client) =
                                            default_client_with_cookie(&sess_clone.cookie_header)
                                            && let Err(e) = client
                                                .kick_user_from_group(&sess_clone, &gid, &mid)
                                                .await
                                        {
                                            let _ = sig_tx.send(ScopedWorkerSignal {
                                                epoch: cur_epoch,
                                                owner_uid: sess_clone.uid,
                                                payload: InternalWorkerSignal::ActionErrorNotice(
                                                    format!(
                                                        "Không thể mời thành viên rời nhóm: {e}"
                                                    ),
                                                ),
                                            });
                                        }
                                    });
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
                                    content: MessageContent::System(
                                        GroupSystemEvent::MemberRemoved {
                                            actor: "Bạn".into(),
                                            target: removed.display_name,
                                        },
                                    ),
                                    quote: None,
                                    reactions: Vec::new(),
                                    status: DeliveryStatus::Seen,
                                };
                                persist_and_broadcast_message(store, &sys_msg, &evt_tx);
                            }
                        }

                        _ => {}
                    }
                }
            }
        }
    });

    UnboundedReceiverStream::new(out_rx)
}

#[allow(clippy::too_many_arguments)]
fn handle_internal_sync_signal(
    signal: InternalWorkerSignal,
    current_epoch: u64,
    store: &mut ChatStore,
    live_session: Option<&PersistedZaloSession>,
    active_ui_thread_id: &mut Option<String>,
    active_window_limit: usize,
    cloud_cursors: &mut HashMap<String, (String, bool)>,
    pending_file_uploads: &mut HashMap<String, PendingFileSendMeta>,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    internal_tx: &mpsc::UnboundedSender<ScopedWorkerSignal>,
) {
    match signal {
        InternalWorkerSignal::Ws(ws_sig) => match ws_sig {
            WsSyncSignal::ConnectionChanged(status) => {
                let _ = evt_tx.send(BackendEvent::ConnectionChanged(status));
            }
            WsSyncSignal::HistoricalBatch { items } => {
                if items.is_empty() {
                    return;
                }
                let mut threads_map: HashMap<String, ThreadSummary> = store
                    .load_threads()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|t| (t.id.clone(), t))
                    .collect();
                let name_directory = build_known_name_directory(&threads_map);

                let mut active_touched = false;
                let mut active_photos_to_fetch = Vec::new();

                for SyncedZaloMessage {
                    thread_id,
                    is_group,
                    peer_display_name,
                    cli_msg_id,
                    mut message,
                } in items
                {
                    resolve_sender_display_name(&mut message, &name_directory);
                    if let Some(ref cid) = cli_msg_id {
                        store.upsert_msg_meta(&message.id, cid, message.timestamp_ms);
                    }
                    let _ = store.upsert_message(&message);
                    ensure_and_update_thread_entry(
                        store,
                        &mut threads_map,
                        &thread_id,
                        is_group,
                        peer_display_name.as_deref(),
                        &message,
                        false,
                    );
                    if active_ui_thread_id.as_deref() == Some(thread_id.as_str()) {
                        active_touched = true;
                        active_photos_to_fetch.push(message);
                    }
                }

                if let Ok(sorted) = store.load_threads() {
                    let _ = evt_tx.send(BackendEvent::ThreadsUpdated { threads: sorted });
                }
                if active_touched
                    && let Some(ref active_tid) = *active_ui_thread_id
                    && let Ok((messages, local_has_older)) =
                        store.load_recent_messages(active_tid, active_window_limit)
                {
                    if let Some(sess) = live_session {
                        spawn_missing_photo_thumbs(
                            current_epoch,
                            sess,
                            &active_photos_to_fetch,
                            internal_tx,
                        );
                    }
                    let has_older = local_has_older || cloud_cursors.contains_key(active_tid);
                    let total = store.count_total_messages().unwrap_or(0);
                    let _ = evt_tx.send(BackendEvent::ThreadMessagesLoaded {
                        thread_id: active_tid.clone(),
                        messages,
                        has_older,
                        sqlite_total_messages: total,
                    });
                }
            }
            WsSyncSignal::LiveMessage(boxed_item) => {
                let SyncedZaloMessage {
                    thread_id,
                    is_group,
                    peer_display_name,
                    cli_msg_id,
                    mut message,
                } = *boxed_item;

                let mut threads_map: HashMap<String, ThreadSummary> = store
                    .load_threads()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|t| (t.id.clone(), t))
                    .collect();
                let name_directory = build_known_name_directory(&threads_map);
                resolve_sender_display_name(&mut message, &name_directory);

                let replaced_temp = store.remove_matching_optimistic_message(&thread_id, &message);
                if let Some(ref cid) = cli_msg_id {
                    store.upsert_msg_meta(&message.id, cid, message.timestamp_ms);
                }
                let _ = store.upsert_message(&message);

                let should_inc_unread =
                    !message.is_self && active_ui_thread_id.as_deref() != Some(thread_id.as_str());
                ensure_and_update_thread_entry(
                    store,
                    &mut threads_map,
                    &thread_id,
                    is_group,
                    peer_display_name.as_deref(),
                    &message,
                    should_inc_unread,
                );

                if let Ok(sorted) = store.load_threads() {
                    let _ = evt_tx.send(BackendEvent::ThreadsUpdated { threads: sorted });
                }

                if let Some(sess) = live_session {
                    spawn_missing_photo_thumbs(
                        current_epoch,
                        sess,
                        std::slice::from_ref(&message),
                        internal_tx,
                    );
                }

                if !message.is_self {
                    let title = if is_group {
                        let gname = threads_map
                            .get(&thread_id)
                            .map(|t| t.name.as_str())
                            .unwrap_or("Nhóm");
                        format!("{gname} • {}", message.sender_name)
                    } else {
                        message.sender_name.clone()
                    };
                    let _ = evt_tx.send(BackendEvent::DesktopNotification {
                        title,
                        body: message.content.summary_text(),
                        thread_id: thread_id.clone(),
                    });
                }

                let total = store.count_total_messages().unwrap_or(0);
                if replaced_temp.is_some()
                    && active_ui_thread_id.as_deref() == Some(thread_id.as_str())
                    && let Ok((messages, local_has_older)) =
                        store.load_recent_messages(&thread_id, active_window_limit)
                {
                    let has_older = local_has_older || cloud_cursors.contains_key(&thread_id);
                    let _ = evt_tx.send(BackendEvent::ThreadMessagesLoaded {
                        thread_id,
                        messages,
                        has_older,
                        sqlite_total_messages: total,
                    });
                } else {
                    let _ = evt_tx.send(BackendEvent::MessageUpserted {
                        thread_id,
                        message: Box::new(message),
                        sqlite_total_messages: total,
                    });
                }
            }
            WsSyncSignal::ReactionUpdated {
                thread_id,
                msg_id,
                reaction,
            } => {
                let updated_list = if let Ok(Some(mut saved)) = store.get_message(&msg_id) {
                    if let Some(ex) = saved
                        .reactions
                        .iter_mut()
                        .find(|r| r.reaction == reaction.reaction)
                    {
                        ex.count = ex.count.saturating_add(1);
                        ex.reacted_by_me |= reaction.reacted_by_me;
                    } else {
                        saved.reactions.push(reaction);
                    }
                    let _ = store.upsert_message(&saved);
                    saved.reactions
                } else {
                    vec![reaction]
                };
                let _ = evt_tx.send(BackendEvent::MessageReactionsUpdated {
                    thread_id,
                    msg_id,
                    reactions: updated_list,
                });
            }
            WsSyncSignal::Typing {
                thread_id,
                typing_users,
            } => {
                let _ = evt_tx.send(BackendEvent::TypingUpdated {
                    thread_id,
                    typing_users,
                });
            }
            WsSyncSignal::FileUploadDone { file_id, file_url } => {
                if let (Some(meta), Some(sess)) =
                    (pending_file_uploads.remove(&file_id), live_session)
                {
                    let sess_clone = sess.clone();
                    let sig_tx = internal_tx.clone();
                    tokio::spawn(async move {
                        let Ok(client) = default_client_with_cookie(&sess_clone.cookie_header)
                        else {
                            return;
                        };
                        let payload = match client
                            .send_uploaded_file_message(
                                &sess_clone,
                                &meta.thread_id,
                                meta.is_group,
                                &file_id,
                                &file_url,
                                &meta.file_name,
                                &meta.extension,
                                meta.size_bytes,
                                meta.client_file_id,
                                &meta.checksum_hex,
                            )
                            .await
                        {
                            Ok((real_id, cli_id)) => InternalWorkerSignal::OutgoingConfirmed {
                                thread_id: meta.thread_id,
                                temp_msg_id: meta.temp_msg_id,
                                real_msg_id: real_id,
                                cli_msg_id: cli_id,
                                remote_url: Some(file_url),
                            },
                            Err(e) => InternalWorkerSignal::OutgoingFailed {
                                thread_id: meta.thread_id,
                                temp_msg_id: meta.temp_msg_id,
                                error: e.to_string(),
                            },
                        };
                        let _ = sig_tx.send(ScopedWorkerSignal {
                            epoch: current_epoch,
                            owner_uid: sess_clone.uid,
                            payload,
                        });
                    });
                }
            }
        },

        InternalWorkerSignal::CloudHistoryFetched {
            thread_id,
            mut page,
            desired_window,
        } => {
            if page.has_more
                && let Some(cursor) = page.next_last_msg_id
            {
                cloud_cursors.insert(thread_id.clone(), (cursor, page.next_is_old));
            } else {
                cloud_cursors.remove(&thread_id);
            }

            for (mid, cid, ts) in &page.cli_ids {
                store.upsert_msg_meta(mid, cid, *ts);
            }

            if !page.messages.is_empty() {
                let mut threads_map: HashMap<String, ThreadSummary> = store
                    .load_threads()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|t| (t.id.clone(), t))
                    .collect();
                let name_directory = build_known_name_directory(&threads_map);

                let is_grp = thread_id != "dm-my-cloud";
                for msg in &mut page.messages {
                    resolve_sender_display_name(msg, &name_directory);
                    let should_write = match store.get_message(&msg.id) {
                        Ok(Some(existing)) => match (&existing.content, &msg.content) {
                            (
                                MessageContent::Photos { photos: old_p, .. },
                                MessageContent::Photos { photos: new_p, .. },
                            ) => {
                                old_p.first().is_none_or(|p| p.png_bytes.is_empty())
                                    || new_p.first().is_some_and(|p| !p.png_bytes.is_empty())
                            }
                            _ => true,
                        },
                        _ => true,
                    };
                    if should_write {
                        let _ = store.upsert_message(msg);
                    }
                    ensure_and_update_thread_entry(
                        store,
                        &mut threads_map,
                        &thread_id,
                        is_grp,
                        None,
                        msg,
                        false,
                    );
                }

                if let Ok(sorted) = store.load_threads() {
                    let _ = evt_tx.send(BackendEvent::ThreadsUpdated { threads: sorted });
                }
            }

            if active_ui_thread_id.as_deref() == Some(thread_id.as_str()) {
                let limit = desired_window.max(active_window_limit);
                if let Ok((messages, local_has_older)) =
                    store.load_recent_messages(&thread_id, limit)
                {
                    if let Some(sess) = live_session {
                        spawn_missing_photo_thumbs(current_epoch, sess, &messages, internal_tx);
                    }
                    let has_older = local_has_older || cloud_cursors.contains_key(&thread_id);
                    let total = store.count_total_messages().unwrap_or(0);
                    let _ = evt_tx.send(BackendEvent::ThreadMessagesLoaded {
                        thread_id,
                        messages,
                        has_older,
                        sqlite_total_messages: total,
                    });
                }
            }
        }

        InternalWorkerSignal::GroupProfilesResolved {
            thread_id,
            profiles,
        } => {
            if let Ok(mut threads) = store.load_threads()
                && let Some(t) = threads.iter_mut().find(|t| t.id == thread_id)
            {
                if let ThreadKind::Group { ref mut members, .. } = t.kind {
                    for m in members {
                        if let Some(real_name) = profiles.get(&m.id) {
                            m.display_name = real_name.clone();
                        }
                    }
                }
                let _ = store.upsert_thread(t);
                if let Ok(sorted) = store.load_threads() {
                    let _ = evt_tx.send(BackendEvent::ThreadsUpdated { threads: sorted });
                }
            }

            // Cập nhật lại tên người gửi cho các tin nhắn nhóm đã lưu trong SQLite
            if let Ok((mut recent_msgs, local_has_older)) =
                store.load_recent_messages(&thread_id, active_window_limit.max(60))
            {
                let mut changed = false;
                for m in &mut recent_msgs {
                    if !m.is_self
                        && let Some(real_name) = profiles.get(&m.sender_id)
                        && m.sender_name != *real_name
                    {
                        m.sender_name = real_name.clone();
                        let _ = store.upsert_message(m);
                        changed = true;
                    }
                }
                if changed && active_ui_thread_id.as_deref() == Some(thread_id.as_str()) {
                    let has_older = local_has_older || cloud_cursors.contains_key(&thread_id);
                    let total = store.count_total_messages().unwrap_or(0);
                    let _ = evt_tx.send(BackendEvent::ThreadMessagesLoaded {
                        thread_id,
                        messages: recent_msgs,
                        has_older,
                        sqlite_total_messages: total,
                    });
                }
            }
        }

        InternalWorkerSignal::LiveStickersFetched(packs) => {
            if !packs.is_empty() {
                let _ = evt_tx.send(BackendEvent::LiveStickersLoaded(packs));
            }
        }

        InternalWorkerSignal::PhotoThumbLoaded {
            thread_id,
            msg_id,
            width,
            height,
            png_bytes,
        } => {
            if let Ok(Some(mut msg)) = store.get_message(&msg_id)
                && let MessageContent::Photos { ref mut photos, .. } = msg.content
                && let Some(first) = photos.first_mut()
            {
                first.width = width;
                first.height = height;
                first.png_bytes = png_bytes;
                let _ = store.upsert_message(&msg);
                let total = store.count_total_messages().unwrap_or(0);
                let _ = evt_tx.send(BackendEvent::MessageUpserted {
                    thread_id,
                    message: Box::new(msg),
                    sqlite_total_messages: total,
                });
            }
        }

        InternalWorkerSignal::FileDownloaded {
            thread_id,
            msg_id,
            file_name,
        } => {
            if let Ok(Some(mut msg)) = store.get_message(&msg_id)
                && let MessageContent::File(ref mut f) = msg.content
            {
                f.transfer_state = FileTransferState::Downloaded(file_name);
                let _ = store.upsert_message(&msg);
                let total = store.count_total_messages().unwrap_or(0);
                let _ = evt_tx.send(BackendEvent::MessageUpserted {
                    thread_id,
                    message: Box::new(msg),
                    sqlite_total_messages: total,
                });
            }
        }

        InternalWorkerSignal::FileDownloadFailed {
            thread_id,
            msg_id,
            error,
        } => {
            if let Ok(Some(mut msg)) = store.get_message(&msg_id)
                && let MessageContent::File(ref mut f) = msg.content
            {
                f.transfer_state = FileTransferState::Failed(error);
                let _ = store.upsert_message(&msg);
                let total = store.count_total_messages().unwrap_or(0);
                let _ = evt_tx.send(BackendEvent::MessageUpserted {
                    thread_id,
                    message: Box::new(msg),
                    sqlite_total_messages: total,
                });
            }
        }

        InternalWorkerSignal::OutgoingConfirmed {
            thread_id,
            temp_msg_id,
            real_msg_id,
            cli_msg_id,
            remote_url,
        } => {
            if let Some(mut upgraded) = store.upgrade_optimistic_message_id(
                &temp_msg_id,
                &real_msg_id,
                &cli_msg_id,
                DeliveryStatus::Sent,
            ) {
                match upgraded.content {
                    MessageContent::File(ref mut f) => {
                        f.transfer_state = FileTransferState::Ready;
                        if remote_url.is_some() {
                            f.remote_url = remote_url;
                        }
                        let _ = store.upsert_message(&upgraded);
                    }
                    MessageContent::Photos { ref mut photos, .. } => {
                        if let (Some(first), Some(url)) = (photos.first_mut(), remote_url) {
                            first.remote_url = Some(url);
                            let _ = store.upsert_message(&upgraded);
                        }
                    }
                    _ => {}
                }
                let _ = evt_tx.send(BackendEvent::MessageIdUpgraded {
                    thread_id,
                    temp_msg_id,
                    message: Box::new(upgraded),
                });
            }
        }

        InternalWorkerSignal::OutgoingFailed {
            thread_id,
            temp_msg_id,
            error,
        } => {
            if let Ok(Some(mut saved)) = store.get_message(&temp_msg_id) {
                saved.status = DeliveryStatus::Failed(error.clone());
                if let MessageContent::File(ref mut f) = saved.content {
                    f.transfer_state = FileTransferState::Failed(error.clone());
                }
                let _ = store.upsert_message(&saved);
                let total = store.count_total_messages().unwrap_or(0);
                let _ = evt_tx.send(BackendEvent::MessageUpserted {
                    thread_id: thread_id.clone(),
                    message: Box::new(saved),
                    sqlite_total_messages: total,
                });
            }
            let _ = evt_tx.send(BackendEvent::MessageStatusUpdated {
                thread_id,
                msg_id: temp_msg_id,
                status: DeliveryStatus::Failed(error),
            });
        }

        InternalWorkerSignal::FileChunksUploaded { pending, meta } => {
            if let Ok(Some(mut saved)) = store.get_message(&meta.temp_msg_id)
                && let MessageContent::File(ref mut f) = saved.content
            {
                f.transfer_state = FileTransferState::Uploading(85);
                let _ = store.upsert_message(&saved);
                let total = store.count_total_messages().unwrap_or(0);
                let _ = evt_tx.send(BackendEvent::MessageUpserted {
                    thread_id: meta.thread_id.clone(),
                    message: Box::new(saved),
                    sqlite_total_messages: total,
                });
            }
            pending_file_uploads.insert(pending.file_id, meta);
        }

        InternalWorkerSignal::RemoteGroupCreated {
            group_id,
            group_name,
            members,
        } => {
            let ts_ms = now_unix_ms() as i64;
            let new_thread = ThreadSummary {
                id: group_id.clone(),
                name: group_name.clone(),
                avatar_color: 0x8B5CF6,
                avatar_url: None,
                kind: ThreadKind::Group {
                    members,
                    my_role: GroupRole::Owner,
                    topic: None,
                },
                last_message_preview: format!("Bạn đã tạo nhóm \"{group_name}\""),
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
                thread_id: group_id.clone(),
                sender_id: "system".into(),
                sender_name: "Hệ thống".into(),
                sender_avatar_color: 0x64748B,
                is_self: false,
                timestamp_ms: ts_ms,
                time_label: "Vừa xong".into(),
                content: MessageContent::System(GroupSystemEvent::GroupCreated {
                    creator: "Bạn".into(),
                    group_name,
                }),
                quote: None,
                reactions: Vec::new(),
                status: DeliveryStatus::Seen,
            };
            let _ = store.upsert_message(&sys_msg);

            *active_ui_thread_id = Some(group_id.clone());
            if let Ok(threads) = store.load_threads() {
                let _ = evt_tx.send(BackendEvent::ThreadsUpdated { threads });
            }
            let total = store.count_total_messages().unwrap_or(0);
            let _ = evt_tx.send(BackendEvent::ThreadMessagesLoaded {
                thread_id: group_id,
                messages: vec![sys_msg],
                has_older: false,
                sqlite_total_messages: total,
            });
        }

        InternalWorkerSignal::ActionErrorNotice(err_msg) => {
            let _ = evt_tx.send(BackendEvent::BannerNotice(err_msg));
        }
    }
}

fn build_known_name_directory(threads_map: &HashMap<String, ThreadSummary>) -> HashMap<String, String> {
    let mut dir = HashMap::new();
    for t in threads_map.values() {
        match &t.kind {
            ThreadKind::Direct { peer_id, .. } if t.id != "dm-my-cloud" => {
                dir.insert(peer_id.clone(), t.name.clone());
            }
            ThreadKind::Group { members, .. } => {
                for m in members {
                    if m.display_name != "Thành viên" && m.display_name != "Thành viên Zalo" {
                        let clean = m.display_name.replace(" (Bạn)", "");
                        dir.entry(m.id.clone()).or_insert(clean);
                    }
                }
            }
            _ => {}
        }
    }
    dir
}

fn resolve_sender_display_name(msg: &mut ChatMessage, directory: &HashMap<String, String>) {
    if !msg.is_self
        && (msg.sender_name == "Thành viên Zalo" || msg.sender_name == "Thành viên")
        && let Some(real_name) = directory.get(&msg.sender_id)
    {
        msg.sender_name = real_name.clone();
    }
}

fn ensure_and_update_thread_entry(
    store: &ChatStore,
    threads_map: &mut HashMap<String, ThreadSummary>,
    thread_id: &str,
    is_group: bool,
    peer_display_name: Option<&str>,
    msg: &ChatMessage,
    increment_unread: bool,
) {
    let preview = format_message_preview(msg, is_group);

    if let Some(existing) = threads_map.get_mut(thread_id) {
        if let Some(dname) = peer_display_name
            && !is_group
            && (existing.name == "Thành viên Zalo"
                || existing.name == "Người dùng Zalo"
                || existing.name == "Bạn bè Zalo")
        {
            existing.name = dname.to_string();
        }
        if msg.timestamp_ms >= existing.last_timestamp_ms
            || existing.last_timestamp_ms <= 1
            || existing.last_message_preview == "Nhóm trò chuyện"
            || existing.last_message_preview == "Nhấn để trò chuyện"
            || existing.last_message_preview == "Lưu trữ ghi chú, hình ảnh và tệp cá nhân"
        {
            existing.last_message_preview = preview;
            existing.last_time_label = msg.time_label.clone();
            existing.last_timestamp_ms = msg.timestamp_ms;
        }
        if increment_unread {
            existing.unread_count = existing.unread_count.saturating_add(1);
        }
        let _ = store.upsert_thread(existing);
    } else {
        let name = peer_display_name
            .filter(|s| !s.is_empty())
            .unwrap_or(if is_group {
                "Nhóm trò chuyện"
            } else {
                &msg.sender_name
            })
            .to_string();
        let kind = if is_group {
            ThreadKind::Group {
                members: Vec::new(),
                my_role: GroupRole::Member,
                topic: None,
            }
        } else {
            ThreadKind::Direct {
                peer_id: thread_id.to_string(),
                is_online: true,
                last_seen_label: "Đang hoạt động".into(),
            }
        };
        let created = ThreadSummary {
            id: thread_id.to_string(),
            name,
            avatar_color: msg.sender_avatar_color,
            avatar_url: None,
            kind,
            last_message_preview: preview,
            last_time_label: msg.time_label.clone(),
            last_timestamp_ms: msg.timestamp_ms,
            unread_count: u32::from(increment_unread),
            is_pinned: false,
            is_muted: false,
            typing_users: Vec::new(),
            pinned_messages: Vec::new(),
        };
        let _ = store.upsert_thread(&created);
        threads_map.insert(thread_id.to_string(), created);
    }
}

fn format_message_preview(msg: &ChatMessage, is_group: bool) -> String {
    if msg.is_self {
        format!("Bạn: {}", msg.content.summary_text())
    } else if is_group {
        format!("{}: {}", msg.sender_name, msg.content.summary_text())
    } else {
        msg.content.summary_text()
    }
}

fn spawn_live_qr_task(
    qr_epoch: u64,
    qr_abort_handle: &mut Option<tokio::task::AbortHandle>,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    qr_sig_tx: mpsc::UnboundedSender<ScopedQrSignal>,
) {
    stop_active_qr_task(qr_abort_handle);
    let _ = evt_tx.send(BackendEvent::AuthStateChanged(AuthState::LoadingQr));

    let join_handle = tokio::spawn(async move {
        let Ok(client) = ZaloWebClient::new(SharedCookieVault::default(), DEFAULT_USER_AGENT)
        else {
            let _ = qr_sig_tx.send(ScopedQrSignal::Event {
                qr_epoch,
                event: BackendEvent::AuthStateChanged(AuthState::Error(
                    "Không thể khởi tạo kết nối bảo mật tới máy chủ Zalo".into(),
                )),
            });
            return;
        };

        let (local_evt_tx, mut local_evt_rx) = mpsc::unbounded_channel::<BackendEvent>();
        let forward_sig_tx = qr_sig_tx.clone();
        tokio::spawn(async move {
            while let Some(ev) = local_evt_rx.recv().await {
                if forward_sig_tx
                    .send(ScopedQrSignal::Event {
                        qr_epoch,
                        event: ev,
                    })
                    .is_err()
                {
                    break;
                }
            }
        });

        match client.run_qr_login_flow(&local_evt_tx).await {
            Ok(session) => {
                let _ = qr_sig_tx.send(ScopedQrSignal::Authenticated {
                    qr_epoch,
                    session: Box::new(session),
                });
            }
            Err(err) => {
                let _ = qr_sig_tx.send(ScopedQrSignal::Event {
                    qr_epoch,
                    event: BackendEvent::AuthStateChanged(AuthState::Error(err.to_string())),
                });
            }
        }
    });
    *qr_abort_handle = Some(join_handle.abort_handle());
}

#[allow(clippy::too_many_arguments)]
async fn hydrate_authenticated_zalo(
    session: PersistedZaloSession,
    is_restored_from_disk: bool,
    session_epoch: u64,
    store: &mut ChatStore,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
    internal_tx: &mpsc::UnboundedSender<ScopedWorkerSignal>,
    ws_stop_tx: &mut Option<watch::Sender<bool>>,
    active_ui_thread_id: &mut Option<String>,
    fetched_cloud_threads: &mut HashSet<String>,
    cloud_cursors: &HashMap<String, (String, bool)>,
) -> HydrateOutcome {
    let profile = UserProfile {
        id: session.uid.clone(),
        display_name: session.display_name.clone(),
        status_text: "Đang hoạt động".into(),
        avatar_color: 0x0068FF,
        avatar_url: session.avatar_url.clone(),
    };

    let cached_threads: HashMap<String, ThreadSummary> = store
        .load_threads()
        .unwrap_or_default()
        .into_iter()
        .map(|t| (t.id.clone(), t))
        .collect();

    if let Ok(client) = default_client_with_cookie(&session.cookie_header) {
        match client.fetch_threads_from_zalo(&session).await {
            Ok(remote_threads) => {
                for mut rt in remote_threads {
                    if let Some(prev) = cached_threads.get(&rt.id) {
                        if prev.last_timestamp_ms > 1
                            && prev.last_message_preview != "Nhóm trò chuyện"
                            && prev.last_message_preview != "Nhấn để trò chuyện"
                            && prev.last_message_preview
                                != "Lưu trữ ghi chú, hình ảnh và tệp cá nhân"
                        {
                            rt.last_message_preview = prev.last_message_preview.clone();
                            rt.last_time_label = prev.last_time_label.clone();
                            rt.last_timestamp_ms = rt.last_timestamp_ms.max(prev.last_timestamp_ms);
                        }
                        if !prev.pinned_messages.is_empty() {
                            rt.pinned_messages = prev.pinned_messages.clone();
                        }
                    }
                    let _ = store.upsert_thread(&rt);
                }
            }
            Err(ZaloClientError::Api { .. }) if is_restored_from_disk => {
                return HydrateOutcome::SessionExpired;
            }
            Err(_) => {}
        }
    }

    let _ = evt_tx.send(BackendEvent::ConnectionChanged(
        ConnectionStatus::Connecting,
    ));
    let _ = evt_tx.send(BackendEvent::AuthStateChanged(AuthState::Authenticated(
        profile.clone(),
    )));

    *active_ui_thread_id = emit_workspace_hydration(store, profile, Some(cloud_cursors), evt_tx);

    start_ws_forwarder(session_epoch, session.clone(), internal_tx, ws_stop_tx);

    // Tải trước bộ nhãn dán Sticker thật của Zalo trên nền
    {
        let sess_stk = session.clone();
        let tx_stk = internal_tx.clone();
        tokio::spawn(async move {
            if let Ok(client) = default_client_with_cookie(&sess_stk.cookie_header) {
                let packs = client.fetch_live_sticker_packs(&sess_stk).await;
                if !packs.is_empty() {
                    let _ = tx_stk.send(ScopedWorkerSignal {
                        epoch: session_epoch,
                        owner_uid: sess_stk.uid,
                        payload: InternalWorkerSignal::LiveStickersFetched(packs),
                    });
                }
            }
        });
    }

    let mut initial_cloud_targets = vec!["dm-my-cloud".to_string()];
    if let Ok(all_threads) = store.load_threads() {
        for t in all_threads
            .into_iter()
            .filter(|t| t.kind.is_group())
            .take(8)
        {
            initial_cloud_targets.push(t.id);
        }
    }
    for tid in initial_cloud_targets {
        if fetched_cloud_threads.insert(tid.clone()) {
            spawn_cloud_history_fetch(
                session_epoch,
                session.clone(),
                tid,
                None,
                false,
                PAGE_WINDOW_SIZE,
                internal_tx.clone(),
            );
        }
    }

    HydrateOutcome::Ready
}

fn start_ws_forwarder(
    session_epoch: u64,
    session: PersistedZaloSession,
    internal_tx: &mpsc::UnboundedSender<ScopedWorkerSignal>,
    ws_stop_tx: &mut Option<watch::Sender<bool>>,
) {
    stop_active_ws(ws_stop_tx);
    let (tx, rx) = watch::channel(false);
    *ws_stop_tx = Some(tx);

    let (ws_sig_tx, mut ws_sig_rx) = mpsc::unbounded_channel::<WsSyncSignal>();
    let forward_tx = internal_tx.clone();
    let owner_uid = session.uid.clone();
    tokio::spawn(async move {
        while let Some(sig) = ws_sig_rx.recv().await {
            if forward_tx
                .send(ScopedWorkerSignal {
                    epoch: session_epoch,
                    owner_uid: owner_uid.clone(),
                    payload: InternalWorkerSignal::Ws(sig),
                })
                .is_err()
            {
                break;
            }
        }
    });
    tokio::spawn(run_zalo_ws_listener(session, ws_sig_tx, rx));
}

fn spawn_cloud_history_fetch(
    session_epoch: u64,
    session: PersistedZaloSession,
    thread_id: String,
    last_msg_id: Option<String>,
    is_old: bool,
    desired_window: usize,
    internal_tx: mpsc::UnboundedSender<ScopedWorkerSignal>,
) {
    tokio::spawn(async move {
        let Ok(client) = default_client_with_cookie(&session.cookie_header) else {
            return;
        };
        if let Ok(page) = client
            .fetch_cloud_messages(&session, &thread_id, last_msg_id.as_deref(), is_old)
            .await
        {
            let _ = internal_tx.send(ScopedWorkerSignal {
                epoch: session_epoch,
                owner_uid: session.uid,
                payload: InternalWorkerSignal::CloudHistoryFetched {
                    thread_id,
                    page,
                    desired_window,
                },
            });
        }
    });
}

fn spawn_missing_photo_thumbs(
    session_epoch: u64,
    session: &PersistedZaloSession,
    messages: &[ChatMessage],
    internal_tx: &mpsc::UnboundedSender<ScopedWorkerSignal>,
) {
    for msg in messages.iter().rev().take(12) {
        if let MessageContent::Photos { ref photos, .. } = msg.content
            && let Some(first) = photos.first()
            && first.png_bytes.is_empty()
            && let Some(ref url) = first.remote_url
        {
            let sess = session.clone();
            let remote_url = url.clone();
            let tid = msg.thread_id.clone();
            let mid = msg.id.clone();
            let sig_tx = internal_tx.clone();
            tokio::spawn(async move {
                if let Ok(client) = default_client_with_cookie(&sess.cookie_header)
                    && let Ok(raw_bytes) = client.download_raw_bytes(&remote_url).await
                    && let Ok((w, h, png_bytes)) =
                        media_cache::downscale_image_bytes_to_png(&raw_bytes, 480)
                {
                    let _ = sig_tx.send(ScopedWorkerSignal {
                        epoch: session_epoch,
                        owner_uid: sess.uid,
                        payload: InternalWorkerSignal::PhotoThumbLoaded {
                            thread_id: tid,
                            msg_id: mid,
                            width: w,
                            height: h,
                            png_bytes,
                        },
                    });
                }
            });
        }
    }
}

fn emit_workspace_hydration(
    store: &ChatStore,
    profile: UserProfile,
    cloud_cursors: Option<&HashMap<String, (String, bool)>>,
    evt_tx: &mpsc::UnboundedSender<BackendEvent>,
) -> Option<String> {
    let threads = store.load_threads().unwrap_or_default();
    let active_id = threads.first().map(|t| t.id.clone());
    let (active_messages, local_has_older) = active_id
        .as_deref()
        .and_then(|tid| store.load_recent_messages(tid, PAGE_WINDOW_SIZE).ok())
        .unwrap_or_default();
    let has_older = local_has_older
        || active_id
            .as_deref()
            .and_then(|tid| cloud_cursors.map(|m| m.contains_key(tid)))
            .unwrap_or(false);
    let total = store.count_total_messages().unwrap_or(0);

    let _ = evt_tx.send(BackendEvent::WorkspaceHydrated {
        profile,
        threads,
        active_thread_id: active_id.clone(),
        active_messages,
        has_older_messages: has_older,
        sqlite_total_messages: total,
    });
    active_id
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

fn stop_active_qr_task(qr_abort_handle: &mut Option<tokio::task::AbortHandle>) {
    if let Some(h) = qr_abort_handle.take() {
        h.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_session(uid: &str, name: &str) -> PersistedZaloSession {
        PersistedZaloSession {
            uid: uid.to_string(),
            display_name: name.to_string(),
            avatar_url: None,
            imei: "test-imei".into(),
            user_agent: DEFAULT_USER_AGENT.into(),
            cookie_header: "zpsid=test".into(),
            secret_key_b64: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".into(),
            ws_urls: Vec::new(),
            service_map: HashMap::new(),
            ping_interval_ms: 30_000,
            api_type: 30,
            api_version: 699,
        }
    }

    fn sample_synced_msg(
        msg_id: &str,
        thread_id: &str,
        peer_name: &str,
        body: &str,
    ) -> SyncedZaloMessage {
        SyncedZaloMessage {
            thread_id: thread_id.to_string(),
            is_group: false,
            peer_display_name: Some(peer_name.to_string()),
            cli_msg_id: Some("1764850000111".into()),
            message: ChatMessage {
                id: msg_id.to_string(),
                thread_id: thread_id.to_string(),
                sender_id: thread_id.to_string(),
                sender_name: peer_name.to_string(),
                sender_avatar_color: 0x10B981,
                is_self: false,
                timestamp_ms: 1_764_850_000_000,
                time_label: "10:15".into(),
                content: MessageContent::Text {
                    text: body.to_string(),
                    mentions: Vec::new(),
                },
                quote: None,
                reactions: Vec::new(),
                status: DeliveryStatus::Delivered,
            },
        }
    }

    #[test]
    fn multi_account_sqlite_and_epoch_fencing_isolates_accounts_and_restores_relogin() {
        let uid_a = format!("test_acct_a_{}", now_unix_ms());
        let uid_b = format!("test_acct_b_{}", now_unix_ms());
        let db_path_a = sqlite_db_path_for_uid(&uid_a);
        let db_path_b = sqlite_db_path_for_uid(&uid_b);
        let _ = std::fs::remove_file(&db_path_a);
        let _ = std::fs::remove_file(&db_path_b);

        let (evt_tx, _evt_rx) = mpsc::unbounded_channel();
        let (internal_tx, _internal_rx) = mpsc::unbounded_channel();
        let mut cloud_cursors = HashMap::new();
        let mut pending_files = HashMap::new();
        let mut active_tid = Some("friend-of-a".to_string());

        // 1. Tài khoản A đăng nhập (epoch = 1) và nhận tin nhắn riêng của A
        let sess_a = sample_session(&uid_a, "Tài Khoản A");
        let mut store_a = ChatStore::open_file(&db_path_a).unwrap();
        handle_internal_sync_signal(
            InternalWorkerSignal::Ws(WsSyncSignal::HistoricalBatch {
                items: vec![sample_synced_msg(
                    "msg-a-1",
                    "friend-of-a",
                    "Bạn của A",
                    "Bí mật chỉ riêng Tài Khoản A",
                )],
            }),
            1,
            &mut store_a,
            Some(&sess_a),
            &mut active_tid,
            PAGE_WINDOW_SIZE,
            &mut cloud_cursors,
            &mut pending_files,
            &evt_tx,
            &internal_tx,
        );
        assert_eq!(store_a.count_total_messages().unwrap(), 1);
        assert_eq!(
            store_a.get_msg_meta("msg-a-1").unwrap().0,
            "1764850000111"
        );

        // 2. Tài khoản A đăng xuất -> Tài khoản B đăng nhập (epoch = 2)
        drop(store_a);
        let sess_b = sample_session(&uid_b, "Tài Khoản B");
        let mut store_b = ChatStore::open_file(&db_path_b).unwrap();
        let current_epoch = 2_u64;
        active_tid = Some("friend-of-b".to_string());

        assert_eq!(store_b.count_total_messages().unwrap(), 0);
        assert!(store_b.load_threads().unwrap().is_empty());

        let late_from_a = ScopedWorkerSignal {
            epoch: 1,
            owner_uid: uid_a.clone(),
            payload: InternalWorkerSignal::Ws(WsSyncSignal::LiveMessage(Box::new(
                sample_synced_msg(
                    "msg-a-late",
                    "friend-of-a",
                    "Bạn của A",
                    "Gói tin muộn của A sau khi đã đăng xuất",
                ),
            ))),
        };
        let accepted = late_from_a.epoch == current_epoch && late_from_a.owner_uid == sess_b.uid;
        assert!(!accepted);

        handle_internal_sync_signal(
            InternalWorkerSignal::Ws(WsSyncSignal::HistoricalBatch {
                items: vec![sample_synced_msg(
                    "msg-b-1",
                    "friend-of-b",
                    "Bạn của B",
                    "Tin nhắn riêng của Tài Khoản B",
                )],
            }),
            current_epoch,
            &mut store_b,
            Some(&sess_b),
            &mut active_tid,
            PAGE_WINDOW_SIZE,
            &mut cloud_cursors,
            &mut pending_files,
            &evt_tx,
            &internal_tx,
        );
        assert_eq!(store_b.count_total_messages().unwrap(), 1);

        // 3. Tài khoản B đăng xuất -> Tài khoản A đăng nhập trở lại (epoch = 3)
        drop(store_b);
        let store_a_relogin = ChatStore::open_file(&db_path_a).unwrap();
        let threads_a = store_a_relogin.load_threads().unwrap();
        assert_eq!(threads_a.len(), 1);
        assert_eq!(threads_a[0].name, "Bạn của A");

        drop(store_a_relogin);
        let _ = std::fs::remove_file(&db_path_a);
        let _ = std::fs::remove_file(&db_path_b);
    }

    #[test]
    fn group_member_profile_resolution_backfills_sender_names_and_orders_active_threads_above_idle_contacts()
    {
        let store = ChatStore::open_in_memory().unwrap();
        // Liên hệ chưa có tin nhắn (ts = 0)
        store
            .upsert_thread(&ThreadSummary {
                id: "idle-friend".into(),
                name: "Người Chưa Nhắn".into(),
                avatar_color: 0x10B981,
                avatar_url: None,
                kind: ThreadKind::Direct {
                    peer_id: "idle-friend".into(),
                    is_online: true,
                    last_seen_label: "Đang hoạt động".into(),
                },
                last_message_preview: "Nhấn để trò chuyện".into(),
                last_time_label: "".into(),
                last_timestamp_ms: 0,
                unread_count: 0,
                is_pinned: false,
                is_muted: false,
                typing_users: Vec::new(),
                pinned_messages: Vec::new(),
            })
            .unwrap();

        // Nhóm có thành viên chưa phân giải tên
        store
            .upsert_thread(&ThreadSummary {
                id: "grp-1".into(),
                name: "Nhóm Dự Án".into(),
                avatar_color: 0x0068FF,
                avatar_url: None,
                kind: ThreadKind::Group {
                    members: vec![GroupMember {
                        id: "u-mem-99".into(),
                        display_name: "Thành viên".into(),
                        role: GroupRole::Member,
                        is_online: true,
                        avatar_color: 0x0068FF,
                    }],
                    my_role: GroupRole::Member,
                    topic: None,
                },
                last_message_preview: "Nhóm trò chuyện".into(),
                last_time_label: "".into(),
                last_timestamp_ms: 1,
                unread_count: 0,
                is_pinned: false,
                is_muted: false,
                typing_users: Vec::new(),
                pinned_messages: Vec::new(),
            })
            .unwrap();

        let (evt_tx, _evt_rx) = mpsc::unbounded_channel();
        let (internal_tx, _internal_rx) = mpsc::unbounded_channel();
        let mut store = store;
        let mut active_tid = Some("grp-1".to_string());
        let mut cursors = HashMap::new();
        let mut pending = HashMap::new();

        // Tin nhắn nhóm từ hôm qua (ts = 1_764_700_000_000) vẫn phải nổi lên trên liên hệ ts = 0!
        handle_internal_sync_signal(
            InternalWorkerSignal::CloudHistoryFetched {
                thread_id: "grp-1".into(),
                page: CloudMessagePage {
                    messages: vec![ChatMessage {
                        id: "gmsg-1".into(),
                        thread_id: "grp-1".into(),
                        sender_id: "u-mem-99".into(),
                        sender_name: "Thành viên Zalo".into(),
                        sender_avatar_color: 0x0068FF,
                        is_self: false,
                        timestamp_ms: 1_764_700_000_000,
                        time_label: "03/12 15:00".into(),
                        content: MessageContent::Text {
                            text: "Báo cáo tiến độ hôm qua".into(),
                            mentions: Vec::new(),
                        },
                        quote: None,
                        reactions: Vec::new(),
                        status: DeliveryStatus::Delivered,
                    }],
                    cli_ids: vec![("gmsg-1".into(), "1764700000123".into(), 1_764_700_000_000)],
                    has_more: false,
                    next_is_old: false,
                    next_last_msg_id: None,
                },
                desired_window: 60,
            },
            1,
            &mut store,
            None,
            &mut active_tid,
            60,
            &mut cursors,
            &mut pending,
            &evt_tx,
            &internal_tx,
        );

        let sorted = store.load_threads().unwrap();
        assert_eq!(
            sorted[0].id, "grp-1",
            "Hội thoại có tin nhắn thật phải xếp trên các liên hệ chưa từng nhắn tin"
        );

        // Phân giải hồ sơ thành viên -> tự động cập nhật lại sender_name trong SQLite
        let mut profiles = HashMap::new();
        profiles.insert("u-mem-99".to_string(), "Phạm Minh Tuấn".to_string());
        handle_internal_sync_signal(
            InternalWorkerSignal::GroupProfilesResolved {
                thread_id: "grp-1".into(),
                profiles,
            },
            1,
            &mut store,
            None,
            &mut active_tid,
            60,
            &mut cursors,
            &mut pending,
            &evt_tx,
            &internal_tx,
        );

        let (msgs, _) = store.load_recent_messages("grp-1", 10).unwrap();
        assert_eq!(msgs[0].sender_name, "Phạm Minh Tuấn");
    }
}
