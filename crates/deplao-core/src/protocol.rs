use crate::models::{
    AuthState, BackendMode, ChatMessage, ConnectionStatus, DeliveryStatus, GroupRole, MentionSpan,
    QuotedMessage, ReactionSummary, StickerItem, StickerPack, ThreadSummary, UserProfile,
    ZaloReaction,
};

/// Mọi thao tác từ tầng Giao diện (`deplao-gui`) gửi bất đồng bộ xuống `deplao-backend`.
#[derive(Debug, Clone)]
pub enum BackendCommand {
    /// Đổi chế độ giữa `ZaloWebLive` và `MockDemo`.
    SwitchMode(BackendMode),
    /// Khởi tạo hoặc làm mới phiên mã QR đăng nhập.
    StartQrLogin,
    /// Trong chế độ Mock (hoặc demo), mô phỏng người dùng cầm điện thoại quét QR & bấm Xác nhận.
    SimulateQrScanStep,
    /// Cho phép nhập nhanh Cookie + IMEI dự phòng (dành cho người dùng nâng cao).
    LoginWithCredentials {
        cookie_header: String,
        imei: String,
        secret_key_b64: Option<String>,
    },
    /// Đăng xuất và xóa phiên hiện tại.
    Logout,
    /// Kết nối lại WebSocket sau khi xử lý xong xung đột mở trùng phiên Zalo Web.
    ReconnectSession,
    /// Mô phỏng sự kiện mở Zalo Web trên trình duyệt khác (để kiểm chứng cơ chế an toàn tài khoản).
    SimulateSessionConflict,

    /// Mở hội thoại và nạp danh sách tin nhắn gần nhất (tối đa 60 tin trên RAM).
    SelectThread {
        thread_id: String,
    },
    /// Tải thêm trang tin nhắn cũ hơn từ SQLite / lịch sử Zalo khi bấm xem thêm.
    LoadOlderMessages {
        thread_id: String,
        before_timestamp_ms: i64,
        current_loaded_count: usize,
    },
    /// Ghim hoặc bỏ ghim cuộc trò chuyện trên danh sách.
    TogglePinThread {
        thread_id: String,
    },
    /// Tắt hoặc bật thông báo cuộc trò chuyện.
    ToggleMuteThread {
        thread_id: String,
    },

    /// Gửi tin nhắn văn bản (kèm `@mention` và trích dẫn `Reply` nếu có).
    SendTextMessage {
        thread_id: String,
        text: String,
        mentions: Vec<MentionSpan>,
        quote: Option<QuotedMessage>,
    },
    /// Gửi nhãn dán Sticker.
    SendSticker {
        thread_id: String,
        sticker: StickerItem,
        quote: Option<QuotedMessage>,
    },
    /// Gửi ảnh (từ hộp thoại chọn ảnh hoặc dán ảnh chụp màn hình từ Clipboard `Ctrl+V`).
    SendPhoto {
        thread_id: String,
        title: String,
        width: u32,
        height: u32,
        png_bytes: Vec<u8>,
        caption: Option<String>,
        quote: Option<QuotedMessage>,
    },
    /// Gửi tệp đính kèm từ máy tính.
    SendFile {
        thread_id: String,
        file_name: String,
        size_bytes: u64,
        extension: String,
        local_path: Option<String>,
        quote: Option<QuotedMessage>,
    },
    /// Tải tệp đính kèm trong tin nhắn về thư mục máy.
    DownloadFile {
        thread_id: String,
        msg_id: String,
    },

    /// Thả biểu tượng cảm xúc (1 trong 6 Reaction chuẩn Zalo).
    AddReaction {
        thread_id: String,
        msg_id: String,
        reaction: ZaloReaction,
    },
    /// Ghim tin nhắn quan trọng lên đầu cuộc trò chuyện / nhóm.
    PinMessage {
        thread_id: String,
        msg_id: String,
    },
    /// Bỏ ghim tin nhắn.
    UnpinMessage {
        thread_id: String,
        msg_id: String,
    },

    /// Tạo nhóm chat mới.
    CreateGroup {
        name: String,
        member_names: Vec<String>,
    },
    /// Bổ nhiệm / gỡ quyền Phó nhóm (`Deputy` / `Member`).
    SetGroupMemberRole {
        thread_id: String,
        member_id: String,
        role: GroupRole,
    },
    /// Thêm thành viên mới vào nhóm.
    AddGroupMember {
        thread_id: String,
        member_name: String,
    },
    /// Xóa thành viên khỏi nhóm.
    RemoveGroupMember {
        thread_id: String,
        member_id: String,
    },
}

/// Sự kiện bất đồng bộ từ tầng Backend đẩy lên UI thông qua `iced::Subscription`.
#[derive(Debug, Clone)]
pub enum BackendEvent {
    ModeChanged(BackendMode),
    ConnectionChanged(ConnectionStatus),
    AuthStateChanged(AuthState),
    WorkspaceHydrated {
        profile: UserProfile,
        threads: Vec<ThreadSummary>,
        active_thread_id: Option<String>,
        active_messages: Vec<ChatMessage>,
        has_older_messages: bool,
        sqlite_total_messages: usize,
    },
    ThreadMessagesLoaded {
        thread_id: String,
        messages: Vec<ChatMessage>,
        has_older: bool,
        sqlite_total_messages: usize,
    },
    ThreadsUpdated {
        threads: Vec<ThreadSummary>,
    },
    MessageUpserted {
        thread_id: String,
        message: Box<ChatMessage>,
        sqlite_total_messages: usize,
    },
    /// Nâng cấp định danh tạm (`local-msg-*`) sang `msgId` thật của máy chủ Zalo ngay sau khi gửi thành công.
    MessageIdUpgraded {
        thread_id: String,
        temp_msg_id: String,
        message: Box<ChatMessage>,
    },
    MessageStatusUpdated {
        thread_id: String,
        msg_id: String,
        status: DeliveryStatus,
    },
    MessageReactionsUpdated {
        thread_id: String,
        msg_id: String,
        reactions: Vec<ReactionSummary>,
    },
    TypingUpdated {
        thread_id: String,
        typing_users: Vec<String>,
    },
    LiveStickersLoaded(Vec<StickerPack>),
    DesktopNotification {
        title: String,
        body: String,
        thread_id: String,
    },
    BannerNotice(String),
}
