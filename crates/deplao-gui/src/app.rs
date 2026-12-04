use std::cell::RefCell;
use std::collections::VecDeque;
use std::time::Duration;

use deplao_backend::media_cache::{
    BoundedLruCache, encode_rgba_to_thumbnail_png, generate_artwork_png,
};
use deplao_backend::{BackendHandle, WorkerOutput};
use deplao_core::{
    AuthState, BackendCommand, BackendEvent, BackendMode, ChatMessage, ConnectionStatus, GroupRole,
    MentionSpan, PhotoAttachment, QuotedMessage, StickerItem, StickerPack, ThreadSummary,
    UserProfile, ZaloReaction,
};
use iced::keyboard::{self, key};
use iced::widget::{image, operation, qr_code, row, stack, text_editor};
use iced::{Element, Fill, Subscription, Task, Theme};

use crate::theme;
use crate::views;

/// Trần tin nhắn hiển thị trên RAM cho cuộc trò chuyện đang mở (khi không cuộn tải lịch sử cũ).
pub const MAX_IN_MEMORY_MESSAGES: usize = 60;
/// Giới hạn LRU Cache tối đa 16 ảnh thumbnail giải mã trên RAM.
pub const MAX_IMAGE_HANDLE_CACHE: usize = 16;

pub const SEARCH_INPUT_ID: &str = "sidebar-search";
pub const COMPOSER_ID: &str = "chat-composer";

/// Tab điều hướng chính trên cột dọc `64px` bên trái cùng của Zalo PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrimaryNav {
    Messages,
    Contacts,
}

/// Tab trên màn hình Đăng nhập Zalo PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthTab {
    QrCode,
    SessionToken,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarFilter {
    All,
    Unread,
    Groups,
    Pinned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawerTab {
    Members,
    Media,
    Pins,
}

pub struct DepLaoApp {
    pub backend_handle: Option<BackendHandle>,
    pub backend_mode: BackendMode,
    pub connection_status: ConnectionStatus,
    pub auth_state: AuthState,
    pub auth_tab: AuthTab,
    pub cached_qr_widget_data: Option<qr_code::Data>,
    pub cached_qr_image_handle: Option<image::Handle>,
    pub current_user: Option<UserProfile>,

    // Form đăng nhập bằng Phiên / Cookie
    pub manual_cookie_input: String,
    pub manual_imei_input: String,
    pub manual_enk_input: String,

    // Điều hướng chính & Danh sách hội thoại
    pub primary_nav: PrimaryNav,
    pub search_query: String,
    pub sidebar_filter: SidebarFilter,
    pub threads: Vec<ThreadSummary>,
    pub active_thread_id: Option<String>,

    // Cửa sổ tin nhắn hiện tại + cờ phân trang lịch sử
    pub messages: VecDeque<ChatMessage>,
    pub has_older_messages: bool,

    // Tìm kiếm nội bộ trong hội thoại
    pub show_in_chat_search: bool,
    pub in_chat_search_query: String,

    // Khung soạn thảo, Trả lời trích dẫn, @mention, Bảng chọn cảm xúc & Sticker Popover
    pub composer: text_editor::Content,
    pub pending_mentions: Vec<MentionSpan>,
    pub active_reply_quote: Option<QuotedMessage>,
    pub active_reaction_picker_msg_id: Option<String>,
    pub show_sticker_picker: bool,
    pub selected_sticker_pack_idx: usize,
    pub live_sticker_packs: Vec<StickerPack>,

    // Cột Thông tin hội thoại bên phải & Các hộp thoại (Tạo nhóm, Cài đặt, Xem ảnh Lightbox)
    pub show_group_drawer: bool,
    pub drawer_tab: DrawerTab,
    pub new_member_input: String,
    pub show_create_group_modal: bool,
    pub create_group_name_input: String,
    pub create_group_selected_members: Vec<String>,
    pub show_settings_modal: bool,
    pub lightbox_photo: Option<PhotoAttachment>,

    // Thông báo trạng thái ngắn
    pub banner_notice: Option<String>,
    photo_handle_cache: RefCell<BoundedLruCache<String, image::Handle>>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Backend(WorkerOutput),
    TickSecond,
    KeyboardEvent(keyboard::Event),

    // Luồng Đăng nhập QR & Phiên
    SetAuthTab(AuthTab),
    SwitchBackendMode(BackendMode),
    RefreshQrCode,
    SimulateQrStep,
    ManualCookieChanged(String),
    ManualImeiChanged(String),
    ManualEnkChanged(String),
    SubmitManualCookieLogin,
    LogoutRequested,
    SimulateSessionConflict,
    ReconnectAfterConflict,
    DismissBanner,

    // Điều hướng chính & Danh sách hội thoại
    SetPrimaryNav(PrimaryNav),
    OpenMyCloud,
    TogglePinnedFilterShortcut,
    SearchChanged(String),
    ClearSearch,
    SetSidebarFilter(SidebarFilter),
    SelectThread(String),
    TogglePinActiveThread,
    ToggleMuteActiveThread,
    LoadOlderHistory,

    // Tìm kiếm trong khung chat, Ghim tin, Gọi & Reaction
    ToggleInChatSearch,
    InChatSearchChanged(String),
    TriggerCallNotice(&'static str),
    PinMessage {
        thread_id: String,
        msg_id: String,
    },
    UnpinMessage {
        thread_id: String,
        msg_id: String,
    },
    ToggleReactionPicker(String),
    ReactToMessage {
        thread_id: String,
        msg_id: String,
        reaction: ZaloReaction,
    },
    CopyMessageText(String),

    // Composer, Reply, @mention, Sticker, Ảnh & Tệp
    ComposerAction(text_editor::Action),
    SendComposerMessage,
    SendQuickLike,
    PromptAtMention,
    StartReply(QuotedMessage),
    CancelReply,
    InsertMention {
        uid: String,
        display_name: String,
    },
    ToggleStickerPicker,
    SelectStickerPack(usize),
    SendStickerNow(StickerItem),
    PickAndSendImage,
    ImagePicked(Option<(String, Vec<u8>)>),
    PickAndSendFile,
    FilePicked(Option<(String, u64, String, String)>),
    PasteClipboardAttachment,
    DownloadFileAttachment {
        thread_id: String,
        msg_id: String,
    },
    OpenPhotoLightbox(PhotoAttachment),

    // Cột Thông tin hội thoại, Quản lý Nhóm & Modals
    ToggleGroupDrawer,
    OpenDrawerMembers,
    OpenDrawerPins,
    SetDrawerTab(DrawerTab),
    NewMemberInputChanged(String),
    AddMemberToActiveGroup,
    SetGroupRole {
        thread_id: String,
        member_id: String,
        role: GroupRole,
    },
    RemoveGroupMember {
        thread_id: String,
        member_id: String,
    },
    OpenCreateGroupModal,
    CreateGroupNameChanged(String),
    ToggleCreateGroupCandidate(String),
    ConfirmCreateGroup,
    OpenSettingsModal,
    CloseModals,
}

impl Default for DepLaoApp {
    fn default() -> Self {
        Self::new()
    }
}

impl DepLaoApp {
    pub fn new() -> Self {
        let initial_qr = "https://zalo.me/qr/zalo-pc-login";
        Self {
            backend_handle: None,
            backend_mode: BackendMode::MockDemo,
            connection_status: ConnectionStatus::Disconnected,
            auth_state: AuthState::QrReady {
                qr_payload: initial_qr.to_string(),
                qr_image_png: None,
                remaining_secs: 100,
            },
            auth_tab: AuthTab::QrCode,
            cached_qr_widget_data: qr_code::Data::new(initial_qr).ok(),
            cached_qr_image_handle: None,
            current_user: None,

            manual_cookie_input: String::new(),
            manual_imei_input: String::new(),
            manual_enk_input: String::new(),

            primary_nav: PrimaryNav::Messages,
            search_query: String::new(),
            sidebar_filter: SidebarFilter::All,
            threads: Vec::new(),
            active_thread_id: None,

            messages: VecDeque::with_capacity(MAX_IN_MEMORY_MESSAGES),
            has_older_messages: false,

            show_in_chat_search: false,
            in_chat_search_query: String::new(),

            composer: text_editor::Content::new(),
            pending_mentions: Vec::new(),
            active_reply_quote: None,
            active_reaction_picker_msg_id: None,
            show_sticker_picker: false,
            selected_sticker_pack_idx: 0,
            live_sticker_packs: Vec::new(),

            show_group_drawer: false,
            drawer_tab: DrawerTab::Members,
            new_member_input: String::new(),
            show_create_group_modal: false,
            create_group_name_input: String::new(),
            create_group_selected_members: vec![
                "Đỗ Minh Quân".to_string(),
                "Nguyễn Thị Minh Ánh".to_string(),
            ],
            show_settings_modal: false,
            lightbox_photo: None,

            banner_notice: None,
            photo_handle_cache: RefCell::new(BoundedLruCache::new(MAX_IMAGE_HANDLE_CACHE)),
        }
    }

    /// Khởi tạo sẵn trạng thái đã đăng nhập trên dữ liệu mẫu (phục vụ trải nghiệm nhanh & kiểm thử).
    pub fn new_authenticated_demo() -> Self {
        let store =
            deplao_backend::store::ChatStore::open_in_memory().expect("SQLite in-memory sẵn sàng");
        deplao_backend::mock::seed_mock_store_if_empty(&store);
        let profile = deplao_backend::mock::mock_self_profile();
        let threads = store.load_threads().unwrap_or_default();
        let active_id = threads.first().map(|t| t.id.clone());
        let (recent, has_older) = active_id
            .as_deref()
            .and_then(|tid| store.load_recent_messages(tid, MAX_IN_MEMORY_MESSAGES).ok())
            .unwrap_or_default();

        let mut app = Self::new();
        app.connection_status = ConnectionStatus::ConnectedMock;
        app.auth_state = AuthState::Authenticated(profile.clone());
        app.current_user = Some(profile);
        app.threads = threads;
        app.active_thread_id = active_id;
        app.messages = recent.into_iter().collect();
        app.has_older_messages = has_older;
        app
    }

    /// Khởi động ứng dụng thực tế: mặc định kết nối thẳng tới máy chủ Zalo (`ZaloWebLive`) để sinh mã QR thật!
    pub fn boot() -> (Self, Task<Message>) {
        let mut app = Self::new();
        app.backend_mode = BackendMode::ZaloWebLive;
        app.auth_state = AuthState::LoadingQr;
        app.cached_qr_widget_data = None;
        app.cached_qr_image_handle = None;
        (app, Task::none())
    }

    pub fn title(&self) -> String {
        match &self.auth_state {
            AuthState::Authenticated(_) => match self.active_thread() {
                Some(t) => format!("Zalo — {}", t.name),
                None => "Zalo".to_string(),
            },
            _ => "Zalo — Đăng nhập".to_string(),
        }
    }

    pub fn theme(&self) -> Theme {
        theme::deplao_dark_theme()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let worker_sub =
            Subscription::run(deplao_backend::start_worker_stream).map(Message::Backend);
        let key_sub = keyboard::listen().map(Message::KeyboardEvent);

        if matches!(self.auth_state, AuthState::QrReady { .. }) {
            let tick_sub = iced::time::every(Duration::from_secs(1)).map(|_| Message::TickSecond);
            Subscription::batch([worker_sub, tick_sub, key_sub])
        } else {
            Subscription::batch([worker_sub, key_sub])
        }
    }

    pub fn active_thread(&self) -> Option<&ThreadSummary> {
        let active_id = self.active_thread_id.as_deref()?;
        self.threads.iter().find(|t| t.id == active_id)
    }

    pub fn resolve_photo_handle(&self, photo: &PhotoAttachment) -> image::Handle {
        let mut cache = self.photo_handle_cache.borrow_mut();
        if let Some(existing) = cache.get(&photo.id) {
            return existing;
        }
        let handle = image::Handle::from_bytes(photo.png_bytes.clone());
        cache.insert(photo.id.clone(), handle.clone());
        handle
    }

    /// Trả về chuỗi từ khóa sau ký tự `@` cuối cùng trong ô nhập nếu đang gõ nhắc tên thành viên.
    pub fn current_mention_prefix(&self) -> Option<String> {
        let content = self.composer.text();
        let trimmed_end = content.trim_end_matches('\n');
        let last_word = trimmed_end.split_whitespace().last()?;
        last_word.strip_prefix('@').map(str::to_owned)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Backend(output) => match output {
                WorkerOutput::Connected(handle) => {
                    self.backend_handle = Some(handle);
                }
                WorkerOutput::Event(ev) => self.apply_backend_event(ev),
            },

            Message::TickSecond => {
                if let AuthState::QrReady {
                    ref mut remaining_secs,
                    ..
                } = self.auth_state
                {
                    if *remaining_secs > 1 {
                        *remaining_secs -= 1;
                    } else {
                        self.send_cmd(BackendCommand::StartQrLogin);
                    }
                }
            }

            Message::KeyboardEvent(keyboard::Event::KeyPressed {
                key,
                physical_key,
                modifiers,
                ..
            }) => {
                if matches!(key.as_ref(), keyboard::Key::Named(key::Named::Escape)) {
                    return self.dismiss_top_layer();
                }
                if modifiers.command() {
                    match key.to_latin(physical_key) {
                        Some('k') => {
                            return operation::focus(SEARCH_INPUT_ID);
                        }
                        Some('i') => {
                            self.show_group_drawer = !self.show_group_drawer;
                        }
                        _ => {}
                    }
                }
            }
            Message::KeyboardEvent(_) => {}

            Message::SetAuthTab(tab) => {
                self.auth_tab = tab;
            }

            Message::SwitchBackendMode(mode) => {
                self.reset_workspace_for_account_transition();
                self.backend_mode = mode;
                if self.backend_handle.is_none() && mode == BackendMode::MockDemo {
                    *self = Self::new_authenticated_demo();
                } else {
                    if mode == BackendMode::ZaloWebLive {
                        self.auth_state = AuthState::LoadingQr;
                    }
                    self.send_cmd(BackendCommand::SwitchMode(mode));
                }
            }

            Message::RefreshQrCode => {
                self.cached_qr_image_handle = None;
                self.cached_qr_widget_data = None;
                if self.backend_handle.is_some() {
                    self.auth_state = AuthState::LoadingQr;
                }
                self.send_cmd(BackendCommand::StartQrLogin);
            }

            Message::SimulateQrStep => {
                if self.backend_handle.is_some() {
                    self.send_cmd(BackendCommand::SimulateQrScanStep);
                } else if matches!(self.auth_state, AuthState::QrReady { .. }) {
                    self.auth_state = AuthState::QrScanned {
                        scanner_name: "Nguyễn Công Sơn".into(),
                        avatar_url: None,
                    };
                } else {
                    *self = Self::new_authenticated_demo();
                }
            }

            Message::ManualCookieChanged(v) => self.manual_cookie_input = v,
            Message::ManualImeiChanged(v) => self.manual_imei_input = v,
            Message::ManualEnkChanged(v) => self.manual_enk_input = v,
            Message::SubmitManualCookieLogin => {
                if !self.manual_cookie_input.trim().is_empty()
                    && !self.manual_imei_input.trim().is_empty()
                {
                    let cookie_header = self.manual_cookie_input.trim().to_string();
                    let imei = self.manual_imei_input.trim().to_string();
                    let secret_key_b64 = if self.manual_enk_input.trim().is_empty() {
                        None
                    } else {
                        Some(self.manual_enk_input.trim().to_string())
                    };
                    self.reset_workspace_for_account_transition();
                    self.backend_mode = BackendMode::ZaloWebLive;
                    self.auth_state = AuthState::LoadingQr;
                    self.send_cmd(BackendCommand::LoginWithCredentials {
                        cookie_header,
                        imei,
                        secret_key_b64,
                    });
                }
            }

            Message::LogoutRequested => {
                self.reset_workspace_for_account_transition();
                self.auth_tab = AuthTab::QrCode;
                if self.backend_handle.is_some() {
                    self.backend_mode = BackendMode::ZaloWebLive;
                    self.auth_state = AuthState::LoadingQr;
                } else {
                    let initial_qr = "https://zalo.me/qr/zalo-pc-login";
                    self.cached_qr_widget_data = qr_code::Data::new(initial_qr).ok();
                    self.auth_state = AuthState::QrReady {
                        qr_payload: initial_qr.into(),
                        qr_image_png: None,
                        remaining_secs: 100,
                    };
                }
                self.send_cmd(BackendCommand::Logout);
            }

            Message::SimulateSessionConflict => {
                self.show_settings_modal = false;
                self.connection_status = ConnectionStatus::SessionConflict;
                self.send_cmd(BackendCommand::SimulateSessionConflict);
            }

            Message::ReconnectAfterConflict => {
                if self.backend_handle.is_some() {
                    self.send_cmd(BackendCommand::ReconnectSession);
                } else {
                    self.connection_status = ConnectionStatus::ConnectedMock;
                    self.banner_notice =
                        Some("Đã khôi phục kết nối phiên làm việc thành công".to_string());
                }
            }

            Message::DismissBanner => {
                self.banner_notice = None;
            }

            Message::SetPrimaryNav(nav) => {
                self.primary_nav = nav;
                if nav == PrimaryNav::Messages && self.sidebar_filter == SidebarFilter::Pinned {
                    self.sidebar_filter = SidebarFilter::All;
                }
            }

            Message::OpenMyCloud => {
                self.primary_nav = PrimaryNav::Messages;
                self.sidebar_filter = SidebarFilter::All;
                return self.select_thread_internal("dm-my-cloud".to_string());
            }

            Message::TogglePinnedFilterShortcut => {
                self.primary_nav = PrimaryNav::Messages;
                self.sidebar_filter = if self.sidebar_filter == SidebarFilter::Pinned {
                    SidebarFilter::All
                } else {
                    SidebarFilter::Pinned
                };
            }

            Message::SearchChanged(q) => self.search_query = q,
            Message::ClearSearch => self.search_query.clear(),
            Message::SetSidebarFilter(f) => self.sidebar_filter = f,

            Message::SelectThread(tid) => {
                self.primary_nav = PrimaryNav::Messages;
                return self.select_thread_internal(tid);
            }

            Message::TogglePinActiveThread => {
                if let Some(ref tid) = self.active_thread_id {
                    let tid_clone = tid.clone();
                    if self.backend_handle.is_none()
                        && let Some(t) = self.threads.iter_mut().find(|t| t.id == tid_clone)
                    {
                        t.is_pinned = !t.is_pinned;
                    }
                    self.send_cmd(BackendCommand::TogglePinThread {
                        thread_id: tid_clone,
                    });
                }
            }

            Message::ToggleMuteActiveThread => {
                if let Some(ref tid) = self.active_thread_id {
                    let tid_clone = tid.clone();
                    if self.backend_handle.is_none()
                        && let Some(t) = self.threads.iter_mut().find(|t| t.id == tid_clone)
                    {
                        t.is_muted = !t.is_muted;
                    }
                    self.send_cmd(BackendCommand::ToggleMuteThread {
                        thread_id: tid_clone,
                    });
                }
            }

            Message::LoadOlderHistory => {
                if let Some(tid) = self.active_thread_id.clone() {
                    let before_ts = self
                        .messages
                        .front()
                        .map(|m| m.timestamp_ms)
                        .unwrap_or(i64::MAX);
                    let current_loaded_count = self.messages.len();
                    self.send_cmd(BackendCommand::LoadOlderMessages {
                        thread_id: tid,
                        before_timestamp_ms: before_ts,
                        current_loaded_count,
                    });
                }
            }

            Message::ToggleInChatSearch => {
                self.show_in_chat_search = !self.show_in_chat_search;
                if !self.show_in_chat_search {
                    self.in_chat_search_query.clear();
                }
            }
            Message::InChatSearchChanged(q) => self.in_chat_search_query = q,

            Message::TriggerCallNotice(notice) => {
                self.banner_notice = Some(notice.to_string());
            }

            Message::PinMessage { thread_id, msg_id } => {
                if self.backend_handle.is_none()
                    && let Some(msg) = self.messages.iter().find(|m| m.id == msg_id).cloned()
                    && let Some(t) = self.threads.iter_mut().find(|t| t.id == thread_id)
                {
                    t.pinned_messages.retain(|p| p.msg_id != msg_id);
                    t.pinned_messages.insert(
                        0,
                        deplao_core::PinnedMessage {
                            msg_id: msg_id.clone(),
                            sender_name: msg.sender_name.clone(),
                            preview: msg.content.summary_text(),
                            pinned_by: "Bạn".into(),
                        },
                    );
                }
                self.send_cmd(BackendCommand::PinMessage { thread_id, msg_id });
            }

            Message::UnpinMessage { thread_id, msg_id } => {
                if self.backend_handle.is_none()
                    && let Some(t) = self.threads.iter_mut().find(|t| t.id == thread_id)
                {
                    t.pinned_messages.retain(|p| p.msg_id != msg_id);
                }
                self.send_cmd(BackendCommand::UnpinMessage { thread_id, msg_id });
            }

            Message::ToggleReactionPicker(msg_id) => {
                if self.active_reaction_picker_msg_id.as_deref() == Some(msg_id.as_str()) {
                    self.active_reaction_picker_msg_id = None;
                } else {
                    self.active_reaction_picker_msg_id = Some(msg_id);
                }
            }

            Message::ReactToMessage {
                thread_id,
                msg_id,
                reaction,
            } => {
                self.active_reaction_picker_msg_id = None;
                if let Some(m) = self.messages.iter_mut().find(|m| m.id == msg_id) {
                    if let Some(existing) =
                        m.reactions.iter_mut().find(|r| r.reaction == reaction)
                    {
                        existing.count = existing.count.saturating_add(1);
                        existing.reacted_by_me = true;
                    } else {
                        m.reactions.push(deplao_core::ReactionSummary {
                            reaction,
                            count: 1,
                            reacted_by_me: true,
                        });
                    }
                }
                self.send_cmd(BackendCommand::AddReaction {
                    thread_id,
                    msg_id,
                    reaction,
                });
            }

            Message::CopyMessageText(text_to_copy) => {
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(text_to_copy);
                }
                self.banner_notice = Some("Đã sao chép tin nhắn".into());
            }

            Message::ComposerAction(action) => {
                self.composer.perform(action);
            }

            Message::SendComposerMessage => {
                let raw = self.composer.text();
                let trimmed = raw.trim();
                if !trimmed.is_empty()
                    && let Some(tid) = self.active_thread_id.clone()
                {
                    let clean_text = trimmed.to_string();
                    let quote = self.active_reply_quote.take();
                    let mentions = std::mem::take(&mut self.pending_mentions);
                    self.composer = text_editor::Content::new();
                    self.show_sticker_picker = false;
                    self.dispatch_outgoing_text(tid, clean_text, mentions, quote);
                }
            }

            Message::SendQuickLike => {
                if let Some(tid) = self.active_thread_id.clone() {
                    let quote = self.active_reply_quote.take();
                    self.dispatch_outgoing_text(tid, "👍".to_string(), Vec::new(), quote);
                }
            }

            Message::PromptAtMention => {
                let mut existing = self.composer.text();
                let trimmed_len = existing.trim_end_matches('\n').len();
                existing.truncate(trimmed_len);
                if !existing.is_empty() && !existing.ends_with(' ') {
                    existing.push(' ');
                }
                existing.push('@');
                self.composer = text_editor::Content::with_text(&existing);
                return operation::focus(COMPOSER_ID);
            }

            Message::StartReply(quoted) => {
                self.active_reply_quote = Some(quoted);
                return operation::focus(COMPOSER_ID);
            }

            Message::CancelReply => {
                self.active_reply_quote = None;
            }

            Message::InsertMention { uid, display_name } => {
                let current = self.composer.text();
                let base = match current.rfind('@') {
                    Some(idx) => &current[..idx],
                    None => current.as_str(),
                };
                let tag = format!("@{display_name} ");
                let offset = base.chars().count();
                let len = tag.trim_end().chars().count();
                let rebuilt = format!("{base}{tag}");
                self.composer = text_editor::Content::with_text(&rebuilt);
                self.pending_mentions.push(MentionSpan {
                    uid,
                    display_name: format!("@{display_name}"),
                    offset,
                    len,
                });
                return operation::focus(COMPOSER_ID);
            }

            Message::ToggleStickerPicker => {
                self.show_sticker_picker = !self.show_sticker_picker;
            }

            Message::SelectStickerPack(idx) => {
                self.selected_sticker_pack_idx = idx;
            }

            Message::SendStickerNow(sticker) => {
                self.show_sticker_picker = false;
                if let Some(tid) = self.active_thread_id.clone() {
                    let quote = self.active_reply_quote.take();
                    if self.backend_handle.is_none() {
                        self.push_local_optimistic_message(ChatMessage {
                            id: format!("offline-stk-{}", self.messages.len() + 1),
                            thread_id: tid.clone(),
                            sender_id: "u-self".into(),
                            sender_name: "Bạn".into(),
                            sender_avatar_color: 0x0068FF,
                            is_self: true,
                            timestamp_ms: 1_764_850_005_000,
                            time_label: "Vừa xong".into(),
                            content: deplao_core::MessageContent::Sticker(sticker.clone()),
                            quote: quote.clone(),
                            reactions: Vec::new(),
                            status: deplao_core::DeliveryStatus::Seen,
                        });
                    }
                    self.send_cmd(BackendCommand::SendSticker {
                        thread_id: tid,
                        sticker,
                        quote,
                    });
                }
            }

            Message::PickAndSendImage => {
                return Task::perform(
                    async {
                        let picked = rfd::AsyncFileDialog::new()
                            .add_filter("Hình ảnh", &["png", "jpg", "jpeg", "webp", "gif"])
                            .pick_file()
                            .await?;
                        let name = picked.file_name();
                        let bytes = picked.read().await;
                        Some((name, bytes))
                    },
                    Message::ImagePicked,
                );
            }

            Message::ImagePicked(Some((name, bytes))) => {
                if let Some(tid) = self.active_thread_id.clone() {
                    let (width, height) = ::image::load_from_memory(&bytes)
                        .map(|img| (img.width().max(1), img.height().max(1)))
                        .unwrap_or((480, 320));
                    let quote = self.active_reply_quote.take();
                    self.send_cmd(BackendCommand::SendPhoto {
                        thread_id: tid,
                        title: name,
                        width,
                        height,
                        png_bytes: bytes,
                        caption: None,
                        quote,
                    });
                }
            }
            Message::ImagePicked(None) => {}

            Message::PickAndSendFile => {
                return Task::perform(
                    async {
                        let picked = rfd::AsyncFileDialog::new().pick_file().await?;
                        let path = picked.path().to_path_buf();
                        let name = picked.file_name();
                        let size = tokio::fs::metadata(&path)
                            .await
                            .map(|m| m.len())
                            .unwrap_or(0);
                        let ext = path
                            .extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or("FILE")
                            .to_uppercase();
                        Some((name, size, ext, path.to_string_lossy().into_owned()))
                    },
                    Message::FilePicked,
                );
            }

            Message::FilePicked(Some((file_name, size_bytes, extension, local_path))) => {
                if let Some(tid) = self.active_thread_id.clone() {
                    let quote = self.active_reply_quote.take();
                    self.send_cmd(BackendCommand::SendFile {
                        thread_id: tid,
                        file_name,
                        size_bytes,
                        extension,
                        local_path: Some(local_path),
                        quote,
                    });
                }
            }
            Message::FilePicked(None) => {}

            Message::PasteClipboardAttachment => {
                if let Some(tid) = self.active_thread_id.clone() {
                    let max_side = if self.backend_mode == BackendMode::ZaloWebLive {
                        1280
                    } else {
                        560
                    };
                    let pasted_img = arboard::Clipboard::new().ok().and_then(|mut cb| {
                        let img = cb.get_image().ok()?;
                        encode_rgba_to_thumbnail_png(
                            img.width as u32,
                            img.height as u32,
                            img.bytes.into_owned(),
                            max_side,
                        )
                    });

                    let (w, h, png_bytes, title, caption) = match pasted_img {
                        Some((w, h, png)) => {
                            let cap = if self.backend_mode == BackendMode::ZaloWebLive {
                                None
                            } else {
                                Some("Ảnh chụp màn hình vừa gửi".to_string())
                            };
                            (w, h, png, "Ảnh_chụp_màn_hình.png".to_string(), cap)
                        }
                        None => {
                            if self.backend_mode == BackendMode::ZaloWebLive {
                                self.banner_notice = Some(
                                    "Clipboard hiện chưa có hình ảnh (bấm Win + Shift + S chụp màn hình trước khi dán)".to_string(),
                                );
                                return Task::none();
                            }
                            (
                                420,
                                240,
                                generate_artwork_png(420, 240, 1),
                                "Ảnh_chụp_nhanh.png".to_string(),
                                Some("Ảnh chụp màn hình vừa gửi".to_string()),
                            )
                        }
                    };

                    let quote = self.active_reply_quote.take();
                    if self.backend_handle.is_none() {
                        self.push_local_optimistic_message(ChatMessage {
                            id: format!("offline-clip-{}", self.messages.len() + 1),
                            thread_id: tid.clone(),
                            sender_id: "u-self".into(),
                            sender_name: "Bạn".into(),
                            sender_avatar_color: 0x0068FF,
                            is_self: true,
                            timestamp_ms: 1_764_850_010_000,
                            time_label: "Vừa xong".into(),
                            content: deplao_core::MessageContent::Photos {
                                photos: vec![PhotoAttachment {
                                    id: format!("clip-p-{}", self.messages.len() + 1),
                                    title: title.clone(),
                                    width: w,
                                    height: h,
                                    png_bytes: png_bytes.clone(),
                                    remote_url: None,
                                }],
                                caption: caption.clone(),
                            },
                            quote: quote.clone(),
                            reactions: Vec::new(),
                            status: deplao_core::DeliveryStatus::Seen,
                        });
                    }
                    self.send_cmd(BackendCommand::SendPhoto {
                        thread_id: tid,
                        title,
                        width: w,
                        height: h,
                        png_bytes,
                        caption,
                        quote,
                    });
                }
            }

            Message::DownloadFileAttachment { thread_id, msg_id } => {
                if self.backend_handle.is_none()
                    && let Some(m) = self.messages.iter_mut().find(|m| m.id == msg_id)
                    && let deplao_core::MessageContent::File(ref mut f) = m.content
                {
                    f.transfer_state =
                        deplao_core::FileTransferState::Downloaded(f.file_name.clone());
                }
                self.send_cmd(BackendCommand::DownloadFile { thread_id, msg_id });
            }

            Message::OpenPhotoLightbox(photo) => {
                self.lightbox_photo = Some(photo);
            }

            Message::ToggleGroupDrawer => {
                self.show_group_drawer = !self.show_group_drawer;
            }

            Message::OpenDrawerMembers => {
                self.show_group_drawer = true;
                self.drawer_tab = DrawerTab::Members;
            }

            Message::OpenDrawerPins => {
                self.show_group_drawer = true;
                self.drawer_tab = DrawerTab::Pins;
            }

            Message::SetDrawerTab(tab) => {
                self.drawer_tab = tab;
            }

            Message::NewMemberInputChanged(v) => {
                self.new_member_input = v;
            }

            Message::AddMemberToActiveGroup => {
                let name = self.new_member_input.trim().to_string();
                if !name.is_empty()
                    && let Some(tid) = self.active_thread_id.clone()
                {
                    self.new_member_input.clear();
                    if self.backend_handle.is_none()
                        && let Some(t) = self.threads.iter_mut().find(|t| t.id == tid)
                        && let deplao_core::ThreadKind::Group { ref mut members, .. } = t.kind
                    {
                        members.push(deplao_core::GroupMember {
                            id: format!("u-local-{}", members.len() + 1),
                            display_name: name.clone(),
                            role: GroupRole::Member,
                            is_online: true,
                            avatar_color: 0x06B6D4,
                        });
                    }
                    self.send_cmd(BackendCommand::AddGroupMember {
                        thread_id: tid,
                        member_name: name,
                    });
                }
            }

            Message::SetGroupRole {
                thread_id,
                member_id,
                role,
            } => {
                if self.backend_handle.is_none()
                    && let Some(t) = self.threads.iter_mut().find(|t| t.id == thread_id)
                    && let deplao_core::ThreadKind::Group { ref mut members, .. } = t.kind
                    && let Some(m) = members.iter_mut().find(|m| m.id == member_id)
                {
                    m.role = role;
                }
                self.send_cmd(BackendCommand::SetGroupMemberRole {
                    thread_id,
                    member_id,
                    role,
                });
            }

            Message::RemoveGroupMember {
                thread_id,
                member_id,
            } => {
                if self.backend_handle.is_none()
                    && let Some(t) = self.threads.iter_mut().find(|t| t.id == thread_id)
                    && let deplao_core::ThreadKind::Group { ref mut members, .. } = t.kind
                {
                    members.retain(|m| m.id != member_id);
                }
                self.send_cmd(BackendCommand::RemoveGroupMember {
                    thread_id,
                    member_id,
                });
            }

            Message::OpenCreateGroupModal => {
                self.show_create_group_modal = true;
            }

            Message::CreateGroupNameChanged(v) => {
                self.create_group_name_input = v;
            }

            Message::ToggleCreateGroupCandidate(person) => {
                if let Some(pos) = self
                    .create_group_selected_members
                    .iter()
                    .position(|x| x == &person)
                {
                    self.create_group_selected_members.remove(pos);
                } else {
                    self.create_group_selected_members.push(person);
                }
            }

            Message::ConfirmCreateGroup => {
                let gname = if self.create_group_name_input.trim().is_empty() {
                    "Nhóm trò chuyện mới".to_string()
                } else {
                    self.create_group_name_input.trim().to_string()
                };
                let chosen = self.create_group_selected_members.clone();
                self.show_create_group_modal = false;
                self.create_group_name_input.clear();

                if self.backend_handle.is_none() {
                    let new_id = format!("grp-local-{}", self.threads.len() + 1);
                    let mut members = vec![deplao_core::GroupMember {
                        id: "u-self".into(),
                        display_name: "Nguyễn Công Sơn (Bạn)".into(),
                        role: GroupRole::Owner,
                        is_online: true,
                        avatar_color: 0x0068FF,
                    }];
                    for (i, n) in chosen.iter().enumerate() {
                        members.push(deplao_core::GroupMember {
                            id: format!("u-cg-{i}"),
                            display_name: n.clone(),
                            role: GroupRole::Member,
                            is_online: true,
                            avatar_color: 0x10B981,
                        });
                    }
                    self.threads.insert(
                        0,
                        ThreadSummary {
                            id: new_id.clone(),
                            name: gname.clone(),
                            avatar_color: 0x8B5CF6,
                            avatar_url: None,
                            kind: deplao_core::ThreadKind::Group {
                                members,
                                my_role: GroupRole::Owner,
                                topic: Some("Nhóm trò chuyện".into()),
                            },
                            last_message_preview: format!("Bạn đã tạo nhóm \"{gname}\""),
                            last_time_label: "Vừa xong".into(),
                            last_timestamp_ms: 1_764_860_000_000,
                            unread_count: 0,
                            is_pinned: false,
                            is_muted: false,
                            typing_users: Vec::new(),
                            pinned_messages: Vec::new(),
                        },
                    );
                    self.active_thread_id = Some(new_id.clone());
                    self.messages.clear();
                    self.has_older_messages = false;
                    self.messages.push_back(ChatMessage {
                        id: "grp-created-sys".into(),
                        thread_id: new_id,
                        sender_id: "system".into(),
                        sender_name: "Hệ thống".into(),
                        sender_avatar_color: 0x64748B,
                        is_self: false,
                        timestamp_ms: 1_764_860_000_000,
                        time_label: "Vừa xong".into(),
                        content: deplao_core::MessageContent::System(
                            deplao_core::GroupSystemEvent::GroupCreated {
                                creator: "Bạn".into(),
                                group_name: gname.clone(),
                            },
                        ),
                        quote: None,
                        reactions: Vec::new(),
                        status: deplao_core::DeliveryStatus::Seen,
                    });
                }

                self.send_cmd(BackendCommand::CreateGroup {
                    name: gname,
                    member_names: chosen,
                });
            }

            Message::OpenSettingsModal => {
                self.show_settings_modal = true;
            }

            Message::CloseModals => {
                self.lightbox_photo = None;
                self.show_create_group_modal = false;
                self.show_settings_modal = false;
            }
        }

        Task::none()
    }

    /// Bố cục 4 vùng chuẩn Zalo PC (Nav Rail 64px + Danh sách 316px + Khung Chat Fill + Thông tin 320px).
    pub fn view(&self) -> Element<'_, Message> {
        if !matches!(self.auth_state, AuthState::Authenticated(_)) {
            return views::auth::view_auth_screen(self);
        }

        let mut base_row = row![
            views::nav_rail::view_nav_rail(self),
            views::sidebar::view_sidebar(self),
            views::chat::view_chat_pane(self),
        ]
        .width(Fill)
        .height(Fill);

        if self.show_group_drawer {
            base_row = base_row.push(views::overlays::view_group_drawer(self));
        }

        let base_el: Element<'_, Message> = base_row.into();

        if let Some(ref photo) = self.lightbox_photo {
            stack![base_el, views::overlays::view_photo_lightbox(self, photo)]
                .width(Fill)
                .height(Fill)
                .into()
        } else if self.show_create_group_modal {
            stack![base_el, views::overlays::view_create_group_modal(self)]
                .width(Fill)
                .height(Fill)
                .into()
        } else if self.show_settings_modal {
            stack![base_el, views::overlays::view_settings_modal(self)]
                .width(Fill)
                .height(Fill)
                .into()
        } else {
            base_el
        }
    }

    fn select_thread_internal(&mut self, tid: String) -> Task<Message> {
        if self.active_thread_id.as_deref() != Some(tid.as_str()) {
            self.active_thread_id = Some(tid.clone());
            self.active_reply_quote = None;
            self.active_reaction_picker_msg_id = None;
            self.show_sticker_picker = false;
            self.messages.clear();
            self.has_older_messages = false;
            if let Some(t) = self.threads.iter_mut().find(|t| t.id == tid) {
                t.unread_count = 0;
            }
            if self.backend_handle.is_none()
                && let Ok(store) = deplao_backend::store::ChatStore::open_in_memory()
            {
                deplao_backend::mock::seed_mock_store_if_empty(&store);
                if let Ok((recent, has_older)) =
                    store.load_recent_messages(&tid, MAX_IN_MEMORY_MESSAGES)
                {
                    self.messages = recent.into_iter().collect();
                    self.has_older_messages = has_older;
                }
            }
            self.send_cmd(BackendCommand::SelectThread { thread_id: tid });
            return operation::focus(COMPOSER_ID);
        }
        Task::none()
    }

    fn dispatch_outgoing_text(
        &mut self,
        tid: String,
        clean_text: String,
        mentions: Vec<MentionSpan>,
        quote: Option<QuotedMessage>,
    ) {
        if self.backend_handle.is_none() {
            let preview_text = format!("Bạn: {clean_text}");
            if let Some(t) = self.threads.iter_mut().find(|t| t.id == tid) {
                t.last_message_preview = preview_text;
                t.last_time_label = "Vừa xong".into();
            }
            self.push_local_optimistic_message(ChatMessage {
                id: format!("offline-msg-{}", self.messages.len() + 1),
                thread_id: tid.clone(),
                sender_id: "u-self".into(),
                sender_name: "Bạn".into(),
                sender_avatar_color: 0x0068FF,
                is_self: true,
                timestamp_ms: 1_764_850_000_000,
                time_label: "Vừa xong".into(),
                content: deplao_core::MessageContent::Text {
                    text: clean_text.clone(),
                    mentions: mentions.clone(),
                },
                quote: quote.clone(),
                reactions: Vec::new(),
                status: deplao_core::DeliveryStatus::Seen,
            });
        }

        self.send_cmd(BackendCommand::SendTextMessage {
            thread_id: tid,
            text: clean_text,
            mentions,
            quote,
        });
    }

    fn apply_backend_event(&mut self, ev: BackendEvent) {
        match ev {
            BackendEvent::ModeChanged(mode) => {
                self.backend_mode = mode;
            }
            BackendEvent::ConnectionChanged(status) => {
                self.connection_status = status;
            }
            BackendEvent::AuthStateChanged(state) => {
                if let AuthState::QrReady {
                    ref qr_payload,
                    ref qr_image_png,
                    ..
                } = state
                {
                    self.cached_qr_image_handle = qr_image_png
                        .as_ref()
                        .map(|bytes| image::Handle::from_bytes(bytes.clone()));
                    self.cached_qr_widget_data = if qr_payload.is_empty() {
                        None
                    } else {
                        qr_code::Data::new(qr_payload).ok()
                    };
                }
                if let AuthState::Authenticated(ref profile) = state {
                    self.current_user = Some(profile.clone());
                }
                self.auth_state = state;
            }
            BackendEvent::WorkspaceHydrated {
                profile,
                threads,
                active_thread_id,
                active_messages,
                has_older_messages,
                ..
            } => {
                let account_changed = self
                    .current_user
                    .as_ref()
                    .is_none_or(|prev| prev.id != profile.id);
                if account_changed {
                    let preserved_mode = self.backend_mode;
                    let preserved_conn = self.connection_status.clone();
                    self.reset_workspace_for_account_transition();
                    self.backend_mode = preserved_mode;
                    self.connection_status = preserved_conn;
                    if self.backend_mode == BackendMode::MockDemo {
                        self.create_group_selected_members = vec![
                            "Đỗ Minh Quân".to_string(),
                            "Nguyễn Thị Minh Ánh".to_string(),
                        ];
                    }
                }
                self.current_user = Some(profile.clone());
                self.auth_state = AuthState::Authenticated(profile);
                self.threads = threads;
                self.active_thread_id = active_thread_id;
                self.messages = active_messages.into_iter().collect();
                self.has_older_messages = has_older_messages;
            }
            BackendEvent::ThreadMessagesLoaded {
                thread_id,
                messages,
                has_older,
                ..
            } => {
                let is_newly_created_group = messages.len() == 1
                    && messages.first().is_some_and(|m| {
                        matches!(
                            m.content,
                            deplao_core::MessageContent::System(
                                deplao_core::GroupSystemEvent::GroupCreated { .. }
                            )
                        )
                    });
                if self.active_thread_id.is_none()
                    || self.active_thread_id.as_deref() == Some(thread_id.as_str())
                    || thread_id.starts_with("grp-custom-")
                    || is_newly_created_group
                {
                    self.active_thread_id = Some(thread_id);
                    self.messages = messages.into_iter().collect();
                    self.has_older_messages = has_older;
                }
            }
            BackendEvent::ThreadsUpdated { threads } => {
                self.threads = threads;
            }
            BackendEvent::MessageUpserted {
                thread_id,
                message,
                ..
            } => {
                let message = *message;
                if let deplao_core::MessageContent::Photos { ref photos, .. } = message.content {
                    let mut cache = self.photo_handle_cache.borrow_mut();
                    for p in photos {
                        if !p.png_bytes.is_empty() {
                            cache.insert(
                                p.id.clone(),
                                image::Handle::from_bytes(p.png_bytes.clone()),
                            );
                        }
                    }
                }
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    if let Some(existing) = self.messages.iter_mut().find(|m| m.id == message.id) {
                        *existing = message;
                    } else {
                        let cap = self.messages.len().clamp(MAX_IN_MEMORY_MESSAGES, 300);
                        if self.messages.len() >= cap {
                            self.messages.pop_front();
                            self.has_older_messages = true;
                        }
                        if let Some(pos) = self
                            .messages
                            .iter()
                            .position(|m| m.timestamp_ms > message.timestamp_ms)
                        {
                            self.messages.insert(pos, message);
                        } else {
                            self.messages.push_back(message);
                        }
                    }
                } else if !message.is_self
                    && let Some(t) = self.threads.iter_mut().find(|t| t.id == thread_id)
                {
                    t.unread_count = t.unread_count.saturating_add(1);
                }
            }
            BackendEvent::MessageIdUpgraded {
                thread_id,
                temp_msg_id,
                message,
            } => {
                let message = *message;
                if let deplao_core::MessageContent::Photos { ref photos, .. } = message.content {
                    let mut cache = self.photo_handle_cache.borrow_mut();
                    for p in photos {
                        if !p.png_bytes.is_empty() {
                            cache.insert(
                                p.id.clone(),
                                image::Handle::from_bytes(p.png_bytes.clone()),
                            );
                        }
                    }
                }
                if let Some(ref mut quote) = self.active_reply_quote
                    && quote.msg_id == temp_msg_id
                {
                    quote.msg_id = message.id.clone();
                }
                if self.active_reaction_picker_msg_id.as_deref() == Some(temp_msg_id.as_str()) {
                    self.active_reaction_picker_msg_id = Some(message.id.clone());
                }
                if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
                    if self.messages.iter().any(|m| m.id == message.id) {
                        self.messages.retain(|m| m.id != temp_msg_id);
                        if let Some(existing) =
                            self.messages.iter_mut().find(|m| m.id == message.id)
                        {
                            *existing = message;
                        }
                    } else if let Some(slot) =
                        self.messages.iter_mut().find(|m| m.id == temp_msg_id)
                    {
                        *slot = message;
                    } else {
                        self.messages.push_back(message);
                    }
                }
            }
            BackendEvent::MessageStatusUpdated {
                thread_id,
                msg_id,
                status,
            } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str())
                    && let Some(m) = self.messages.iter_mut().find(|m| m.id == msg_id)
                {
                    m.status = status;
                }
            }
            BackendEvent::MessageReactionsUpdated {
                thread_id,
                msg_id,
                reactions,
            } => {
                if self.active_thread_id.as_deref() == Some(thread_id.as_str())
                    && let Some(m) = self.messages.iter_mut().find(|m| m.id == msg_id)
                {
                    m.reactions = reactions;
                }
            }
            BackendEvent::TypingUpdated {
                thread_id,
                typing_users,
            } => {
                if let Some(t) = self.threads.iter_mut().find(|t| t.id == thread_id) {
                    t.typing_users = typing_users;
                }
            }
            BackendEvent::LiveStickersLoaded(packs) => {
                self.live_sticker_packs = packs;
                if !self.live_sticker_packs.is_empty()
                    && self.selected_sticker_pack_idx >= self.live_sticker_packs.len()
                {
                    self.selected_sticker_pack_idx = 0;
                }
            }
            BackendEvent::DesktopNotification { title, body, .. } => {
                self.banner_notice = Some(format!("{title}: {body}"));
            }
            BackendEvent::BannerNotice(msg) => {
                self.banner_notice = Some(msg);
            }
        }
    }

    fn push_local_optimistic_message(&mut self, msg: ChatMessage) {
        let cap = self.messages.len().clamp(MAX_IN_MEMORY_MESSAGES, 300);
        if self.messages.len() >= cap {
            self.messages.pop_front();
            self.has_older_messages = true;
        }
        self.messages.push_back(msg);
    }

    fn dismiss_top_layer(&mut self) -> Task<Message> {
        if self.lightbox_photo.is_some() {
            self.lightbox_photo = None;
        } else if self.show_create_group_modal {
            self.show_create_group_modal = false;
        } else if self.show_settings_modal {
            self.show_settings_modal = false;
        } else if self.active_reaction_picker_msg_id.is_some() {
            self.active_reaction_picker_msg_id = None;
        } else if self.show_sticker_picker {
            self.show_sticker_picker = false;
        } else if self.active_reply_quote.is_some() {
            self.active_reply_quote = None;
        } else if self.show_in_chat_search {
            self.show_in_chat_search = false;
            self.in_chat_search_query.clear();
        } else if self.show_group_drawer {
            self.show_group_drawer = false;
        }
        Task::none()
    }

    /// Dọn sạch tuyệt đối mọi dữ liệu phiên tạm thời (bản nháp, trích dẫn, tìm kiếm, hộp thoại, ảnh cache, thông báo)
    /// khi người dùng Đăng xuất hoặc chuyển đổi sang một tài khoản Zalo khác.
    pub fn reset_workspace_for_account_transition(&mut self) {
        self.connection_status = ConnectionStatus::Disconnected;
        self.current_user = None;
        self.cached_qr_widget_data = None;
        self.cached_qr_image_handle = None;

        self.manual_cookie_input.clear();
        self.manual_imei_input.clear();
        self.manual_enk_input.clear();

        self.primary_nav = PrimaryNav::Messages;
        self.search_query.clear();
        self.sidebar_filter = SidebarFilter::All;
        self.threads.clear();
        self.active_thread_id = None;

        self.messages.clear();
        self.has_older_messages = false;

        self.show_in_chat_search = false;
        self.in_chat_search_query.clear();

        self.composer = text_editor::Content::new();
        self.pending_mentions.clear();
        self.active_reply_quote = None;
        self.active_reaction_picker_msg_id = None;
        self.show_sticker_picker = false;
        self.selected_sticker_pack_idx = 0;
        self.live_sticker_packs.clear();

        self.show_group_drawer = false;
        self.drawer_tab = DrawerTab::Members;
        self.new_member_input.clear();
        self.show_create_group_modal = false;
        self.create_group_name_input.clear();
        self.create_group_selected_members.clear();
        self.show_settings_modal = false;
        self.lightbox_photo = None;

        self.banner_notice = None;
        self.photo_handle_cache.borrow_mut().clear();
    }

    fn send_cmd(&self, cmd: BackendCommand) {
        if let Some(ref h) = self.backend_handle {
            h.send(cmd);
        }
    }
}

/// Xử lý phím tắt cho khung soạn thảo Zalo PC (tương thích hoàn toàn với UniKey / EVKey trên Windows 10/11):
/// - `Enter` (không kèm `Shift`) -> gửi tin nhắn ngay.
/// - `Shift + Enter` -> xuống dòng mới.
/// - `Ctrl + V` khi Clipboard đang chứa ảnh chụp màn hình -> dán và gửi ảnh ngay.
/// - Bảo toàn tổ hợp ký tự tiếng Việt đa mã (`Binding::Sequence`).
pub fn composer_key_binding(
    key_press: text_editor::KeyPress,
) -> Option<text_editor::Binding<Message>> {
    if !matches!(key_press.status, text_editor::Status::Focused { .. }) {
        return None;
    }

    if key_press.modifiers.command()
        && !key_press.modifiers.alt()
        && !key_press.modifiers.shift()
        && key_press.key.to_latin(key_press.physical_key) == Some('v')
        && let Ok(mut cb) = arboard::Clipboard::new()
        && cb.get_text().map(|s| s.is_empty()).unwrap_or(true)
        && cb.get_image().is_ok()
    {
        return Some(text_editor::Binding::Custom(
            Message::PasteClipboardAttachment,
        ));
    }

    if matches!(
        key_press.modified_key.as_ref(),
        keyboard::Key::Named(key::Named::Enter)
    ) && !key_press.modifiers.command()
        && !key_press.modifiers.alt()
    {
        return if key_press.modifiers.shift() {
            Some(text_editor::Binding::Enter)
        } else {
            Some(text_editor::Binding::Custom(Message::SendComposerMessage))
        };
    }

    if !key_press.modifiers.command()
        && !key_press.modifiers.alt()
        && let Some(ref text_str) = key_press.text
    {
        let printable: Vec<char> = text_str.chars().filter(|c| !c.is_control()).collect();
        if printable.len() > 1 {
            return Some(text_editor::Binding::Sequence(
                printable
                    .into_iter()
                    .map(text_editor::Binding::Insert)
                    .collect(),
            ));
        }
    }

    text_editor::Binding::from_key_press(key_press)
}
