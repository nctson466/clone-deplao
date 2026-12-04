use serde::{Deserialize, Serialize};

/// Chế độ vận hành của Backend:
/// - `ZaloWebLive`: Kết nối thật tới máy chủ Zalo Web (quét QR, mã hóa AES, WebSocket real-time).
/// - `MockDemo`: Chế độ giả lập đầy đủ dữ liệu tiếng Việt ngoại tuyến để trải nghiệm & kiểm thử UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackendMode {
    ZaloWebLive,
    MockDemo,
}

impl BackendMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::ZaloWebLive => "Tài khoản Zalo",
            Self::MockDemo => "Trải nghiệm mẫu",
        }
    }
}

/// Trạng thái kết nối mạng hiện tại.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionStatus {
    Disconnected,
    Connecting,
    ConnectedMock,
    ConnectedZalo,
    Reconnecting { attempt: u32 },
    SessionConflict,
}

impl ConnectionStatus {
    pub fn label(&self) -> String {
        match self {
            Self::Disconnected => "Ngoại tuyến".to_string(),
            Self::Connecting => "Đang đồng bộ...".to_string(),
            Self::ConnectedMock | Self::ConnectedZalo => "Đang hoạt động".to_string(),
            Self::Reconnecting { attempt } => format!("Đang kết nối lại ({attempt})..."),
            Self::SessionConflict => "Đăng nhập nơi khác".to_string(),
        }
    }
}

/// Thông tin tài khoản người dùng đang đăng nhập.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserProfile {
    pub id: String,
    pub display_name: String,
    pub status_text: String,
    pub avatar_color: u32,
    pub avatar_url: Option<String>,
}

/// Máy trạng thái của luồng Đăng nhập QR Code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthState {
    Unauthenticated,
    LoadingQr,
    QrReady {
        /// Chuỗi dữ liệu để vẽ vector QR hoặc URL xác thực.
        qr_payload: String,
        /// Ảnh PNG mã QR (nếu máy chủ Zalo trả trực tiếp ảnh base64 PNG).
        qr_image_png: Option<Vec<u8>>,
        remaining_secs: u16,
    },
    QrScanned {
        scanner_name: String,
        avatar_url: Option<String>,
    },
    Authenticated(UserProfile),
    Error(String),
}

/// Phân quyền thành viên trong Nhóm Zalo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GroupRole {
    Owner,
    Deputy,
    Member,
}

impl GroupRole {
    pub fn badge_vi(self) -> &'static str {
        match self {
            Self::Owner => "Trưởng nhóm",
            Self::Deputy => "Phó nhóm",
            Self::Member => "Thành viên",
        }
    }

    pub fn can_manage_members(self) -> bool {
        matches!(self, Self::Owner | Self::Deputy)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupMember {
    pub id: String,
    pub display_name: String,
    pub role: GroupRole,
    pub is_online: bool,
    pub avatar_color: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedMessage {
    pub msg_id: String,
    pub sender_name: String,
    pub preview: String,
    pub pinned_by: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThreadKind {
    Direct {
        peer_id: String,
        is_online: bool,
        last_seen_label: String,
    },
    Group {
        members: Vec<GroupMember>,
        my_role: GroupRole,
        topic: Option<String>,
    },
}

impl ThreadKind {
    pub fn is_group(&self) -> bool {
        matches!(self, Self::Group { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadSummary {
    pub id: String,
    pub name: String,
    pub avatar_color: u32,
    pub avatar_url: Option<String>,
    pub kind: ThreadKind,
    pub last_message_preview: String,
    pub last_time_label: String,
    pub last_timestamp_ms: i64,
    pub unread_count: u32,
    pub is_pinned: bool,
    pub is_muted: bool,
    pub typing_users: Vec<String>,
    pub pinned_messages: Vec<PinnedMessage>,
}

impl ThreadSummary {
    pub fn initials(&self) -> String {
        let mut chars: Vec<char> = self
            .name
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .filter(|c| c.is_alphanumeric())
            .collect();
        if chars.len() >= 2 {
            let last = chars.pop().unwrap_or('Z');
            let first = chars[0];
            format!("{}{}", first.to_uppercase(), last.to_uppercase())
        } else {
            self.name
                .chars()
                .filter(|c| c.is_alphanumeric())
                .take(2)
                .collect::<String>()
                .to_uppercase()
        }
    }
}

/// 6 biểu tượng cảm xúc (Reaction) đặc trưng của Zalo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ZaloReaction {
    Heart,
    Like,
    Haha,
    Wow,
    Sad,
    Angry,
}

impl ZaloReaction {
    pub const ALL: [Self; 6] = [
        Self::Heart,
        Self::Like,
        Self::Haha,
        Self::Wow,
        Self::Sad,
        Self::Angry,
    ];

    pub fn emoji(self) -> &'static str {
        match self {
            Self::Heart => "❤️",
            Self::Like => "👍",
            Self::Haha => "😆",
            Self::Wow => "😮",
            Self::Sad => "😢",
            Self::Angry => "😡",
        }
    }

    pub fn label_vi(self) -> &'static str {
        match self {
            Self::Heart => "Yêu thích",
            Self::Like => "Thích",
            Self::Haha => "Haha",
            Self::Wow => "Kinh ngạc",
            Self::Sad => "Buồn",
            Self::Angry => "Phẫn nộ",
        }
    }

    /// Mã icon giao thức Zalo Web (`addReaction`).
    pub fn zalo_icon_code(self) -> &'static str {
        match self {
            Self::Heart => "/-heart",
            Self::Like => "/-strong",
            Self::Haha => ":>",
            Self::Wow => ":o",
            Self::Sad => ":-(",
            Self::Angry => ":h",
        }
    }

    pub fn from_zalo_icon(code: &str) -> Option<Self> {
        match code {
            "/-heart" | "<3" => Some(Self::Heart),
            "/-strong" | "/-li" => Some(Self::Like),
            ":>" | ":d" | ":D" => Some(Self::Haha),
            ":o" | ":O" => Some(Self::Wow),
            ":-(" | ":((" => Some(Self::Sad),
            ":h" | ":-h" | "x(" => Some(Self::Angry),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReactionSummary {
    pub reaction: ZaloReaction,
    pub count: u32,
    pub reacted_by_me: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MentionSpan {
    pub uid: String,
    pub display_name: String,
    pub offset: usize,
    pub len: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotedMessage {
    pub msg_id: String,
    pub sender_id: String,
    pub sender_name: String,
    pub snippet: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhotoAttachment {
    pub id: String,
    pub title: String,
    pub width: u32,
    pub height: u32,
    /// Dữ liệu ảnh PNG nén gọn nhẹ để hiển thị trực tiếp hoặc mở Lightbox.
    pub png_bytes: Vec<u8>,
    pub remote_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileTransferState {
    Ready,
    Uploading(u8),
    Downloading(u8),
    Downloaded(String),
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileAttachment {
    pub id: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub extension: String,
    pub local_path: Option<String>,
    pub remote_url: Option<String>,
    pub transfer_state: FileTransferState,
}

impl FileAttachment {
    pub fn formatted_size(&self) -> String {
        const KB: f64 = 1024.0;
        const MB: f64 = KB * 1024.0;
        let b = self.size_bytes as f64;
        if b >= MB {
            format!("{:.2} MB", b / MB)
        } else if b >= KB {
            format!("{:.1} KB", b / KB)
        } else {
            format!("{} B", self.size_bytes)
        }
    }
}

fn default_sticker_type() -> u32 {
    7
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerItem {
    pub sticker_id: u32,
    pub cate_id: u32,
    #[serde(default = "default_sticker_type")]
    pub sticker_type: u32,
    pub pack_name: String,
    pub label: String,
    pub emoji_art: String,
    pub accent_color: u32,
    pub sprite_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerPack {
    pub cate_id: u32,
    pub name: String,
    pub icon_emoji: String,
    pub stickers: Vec<StickerItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GroupSystemEvent {
    MessagePinned { actor: String, preview: String },
    MessageUnpinned { actor: String },
    MemberAdded { actor: String, target: String },
    MemberRemoved { actor: String, target: String },
    RoleChanged {
        actor: String,
        target: String,
        new_role: GroupRole,
    },
    GroupCreated { creator: String, group_name: String },
}

impl GroupSystemEvent {
    pub fn describe_vi(&self) -> String {
        match self {
            Self::MessagePinned { actor, preview } => {
                format!("{actor} đã ghim tin nhắn: \"{preview}\"")
            }
            Self::MessageUnpinned { actor } => format!("{actor} đã bỏ ghim một tin nhắn"),
            Self::MemberAdded { actor, target } => {
                format!("{actor} đã thêm {target} vào nhóm")
            }
            Self::MemberRemoved { actor, target } => {
                format!("{actor} đã mời {target} rời khỏi nhóm")
            }
            Self::RoleChanged {
                actor,
                target,
                new_role,
            } => format!(
                "{actor} đã cập nhật vai trò của {target} thành {}",
                new_role.badge_vi()
            ),
            Self::GroupCreated {
                creator,
                group_name,
            } => format!("{creator} đã tạo nhóm \"{group_name}\""),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MessageContent {
    Text {
        text: String,
        mentions: Vec<MentionSpan>,
    },
    Photos {
        photos: Vec<PhotoAttachment>,
        caption: Option<String>,
    },
    File(FileAttachment),
    Sticker(StickerItem),
    System(GroupSystemEvent),
}

impl MessageContent {
    pub fn summary_text(&self) -> String {
        match self {
            Self::Text { text, .. } => {
                let single_line = text.replace('\n', " ");
                if single_line.chars().count() > 56 {
                    let head: String = single_line.chars().take(54).collect();
                    format!("{head}…")
                } else {
                    single_line
                }
            }
            Self::Photos { photos, caption } => match caption {
                Some(cap) if !cap.is_empty() => format!("[Hình ảnh] {cap}"),
                _ => format!("[{} hình ảnh]", photos.len()),
            },
            Self::File(file) => format!("[Tệp] {}", file.file_name),
            Self::Sticker(sticker) => format!("[Sticker] {}", sticker.label),
            Self::System(evt) => evt.describe_vi(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeliveryStatus {
    Sending,
    Sent,
    Delivered,
    Seen,
    Failed(String),
}

impl DeliveryStatus {
    pub fn label_vi(&self) -> &'static str {
        match self {
            Self::Sending => "Đang gửi",
            Self::Sent => "Đã gửi",
            Self::Delivered => "Đã nhận",
            Self::Seen => "Đã xem",
            Self::Failed(_) => "Chưa gửi được",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: String,
    pub thread_id: String,
    pub sender_id: String,
    pub sender_name: String,
    pub sender_avatar_color: u32,
    pub is_self: bool,
    pub timestamp_ms: i64,
    pub time_label: String,
    pub content: MessageContent,
    pub quote: Option<QuotedMessage>,
    pub reactions: Vec<ReactionSummary>,
    pub status: DeliveryStatus,
}

/// Danh mục các bộ nhãn dán Sticker Zalo thân thuộc hàng ngày.
pub fn builtin_sticker_packs() -> Vec<StickerPack> {
    vec![
        StickerPack {
            cate_id: 101,
            name: "Mèo Ami Bụng Bự".into(),
            icon_emoji: "🐱".into(),
            stickers: vec![
                StickerItem {
                    sticker_id: 1001,
                    cate_id: 101,
                    pack_name: "Mèo Ami Bụng Bự".into(),
                    label: "Xin chào nha!".into(),
                    emoji_art: "🐱👋".into(),
                    accent_color: 0xF59E0B,
                    sprite_url: None,
                    sticker_type: 7,
                },
                StickerItem {
                    sticker_id: 1002,
                    cate_id: 101,
                    pack_name: "Mèo Ami Bụng Bự".into(),
                    label: "Chốt đơn liền!".into(),
                    emoji_art: "🐱🔥".into(),
                    accent_color: 0xEF4444,
                    sprite_url: None,
                    sticker_type: 7,
                },
                StickerItem {
                    sticker_id: 1003,
                    cate_id: 101,
                    pack_name: "Mèo Ami Bụng Bự".into(),
                    label: "Cảm ơn nhiều ạ".into(),
                    emoji_art: "🐱💖".into(),
                    accent_color: 0xEC4899,
                    sprite_url: None,
                    sticker_type: 7,
                },
                StickerItem {
                    sticker_id: 1004,
                    cate_id: 101,
                    pack_name: "Mèo Ami Bụng Bự".into(),
                    label: "Đang suy nghĩ...".into(),
                    emoji_art: "🐱🤔".into(),
                    accent_color: 0x3B82F6,
                    sprite_url: None,
                    sticker_type: 7,
                },
                StickerItem {
                    sticker_id: 1005,
                    cate_id: 101,
                    pack_name: "Mèo Ami Bụng Bự".into(),
                    label: "Buồn ngủ quá".into(),
                    emoji_art: "🐱💤".into(),
                    accent_color: 0x8B5CF6,
                    sprite_url: None,
                    sticker_type: 7,
                },
                StickerItem {
                    sticker_id: 1006,
                    cate_id: 101,
                    pack_name: "Mèo Ami Bụng Bự".into(),
                    label: "Tuyệt vời luôn".into(),
                    emoji_art: "🐱💯".into(),
                    accent_color: 0x10B981,
                    sprite_url: None,
                    sticker_type: 7,
                },
            ],
        },
        StickerPack {
            cate_id: 102,
            name: "Công Sở Vui Nhộn".into(),
            icon_emoji: "💼".into(),
            stickers: vec![
                StickerItem {
                    sticker_id: 2001,
                    cate_id: 102,
                    pack_name: "Công Sở Vui Nhộn".into(),
                    label: "Cà phê sáng nào!".into(),
                    emoji_art: "☕✨".into(),
                    accent_color: 0xF97316,
                    sprite_url: None,
                    sticker_type: 7,
                },
                StickerItem {
                    sticker_id: 2002,
                    cate_id: 102,
                    pack_name: "Công Sở Vui Nhộn".into(),
                    label: "Triển khai ngay!".into(),
                    emoji_art: "🚀✅".into(),
                    accent_color: 0x22C55E,
                    sprite_url: None,
                    sticker_type: 7,
                },
                StickerItem {
                    sticker_id: 2003,
                    cate_id: 102,
                    pack_name: "Công Sở Vui Nhộn".into(),
                    label: "Đợi mình xíu nha".into(),
                    emoji_art: "📝😅".into(),
                    accent_color: 0xEAB308,
                    sprite_url: None,
                    sticker_type: 7,
                },
                StickerItem {
                    sticker_id: 2004,
                    cate_id: 102,
                    pack_name: "Công Sở Vui Nhộn".into(),
                    label: "Đồng ý hai tay!".into(),
                    emoji_art: "🙌✨".into(),
                    accent_color: 0xA855F7,
                    sprite_url: None,
                    sticker_type: 7,
                },
                StickerItem {
                    sticker_id: 2005,
                    cate_id: 102,
                    pack_name: "Công Sở Vui Nhộn".into(),
                    label: "Hoàn thành xuất sắc".into(),
                    emoji_art: "👍🎉".into(),
                    accent_color: 0x06B6D4,
                    sprite_url: None,
                    sticker_type: 7,
                },
                StickerItem {
                    sticker_id: 2006,
                    cate_id: 102,
                    pack_name: "Công Sở Vui Nhộn".into(),
                    label: "Kịp tiến độ rồi!".into(),
                    emoji_art: "⏰🏃".into(),
                    accent_color: 0xEF4444,
                    sprite_url: None,
                    sticker_type: 7,
                },
            ],
        },
        StickerPack {
            cate_id: 103,
            name: "Vịt Vàng Đáng Yêu".into(),
            icon_emoji: "🐥".into(),
            stickers: vec![
                StickerItem {
                    sticker_id: 3001,
                    cate_id: 103,
                    pack_name: "Vịt Vàng Đáng Yêu".into(),
                    label: "Okela bạn ơi!".into(),
                    emoji_art: "🐥👌".into(),
                    accent_color: 0xFACC15,
                    sprite_url: None,
                    sticker_type: 7,
                },
                StickerItem {
                    sticker_id: 3002,
                    cate_id: 103,
                    pack_name: "Vịt Vàng Đáng Yêu".into(),
                    label: "Cười xỉu haha".into(),
                    emoji_art: "🐥🤣".into(),
                    accent_color: 0xFB923C,
                    sprite_url: None,
                    sticker_type: 7,
                },
                StickerItem {
                    sticker_id: 3003,
                    cate_id: 103,
                    pack_name: "Vịt Vàng Đáng Yêu".into(),
                    label: "Thả tim ngập tràn".into(),
                    emoji_art: "🐥❤️".into(),
                    accent_color: 0xF43F5E,
                    sprite_url: None,
                    sticker_type: 7,
                },
                StickerItem {
                    sticker_id: 3004,
                    cate_id: 103,
                    pack_name: "Vịt Vàng Đáng Yêu".into(),
                    label: "Đi ăn lẩu không?".into(),
                    emoji_art: "🐥🍲".into(),
                    accent_color: 0x14B8A6,
                    sprite_url: None,
                    sticker_type: 7,
                },
            ],
        },
    ]
}
