pub mod text;

/// Trạng thái kết nối hiện tại của Backend (Mock hoặc Zalo Web).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionStatus {
    Disconnected,
    Connecting,
    ConnectedMock,
    ConnectedZalo,
}

impl ConnectionStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Disconnected => "Ngoại tuyến",
            Self::Connecting => "Đang kết nối...",
            Self::ConnectedMock => "Chế độ Giả lập (Mock)",
            Self::ConnectedZalo => "Trực tuyến (Zalo)",
        }
    }
}

/// 6 biểu tượng cảm xúc (Reaction) đặc trưng của Zalo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
}

/// Lệnh từ tầng GUI (`iced`) gửi xuống tầng Backend (`tokio`).
#[derive(Debug, Clone)]
pub enum BackendCommand {
    Ping,
}

/// Sự kiện từ tầng Backend (`tokio`) bắn ngược lên tầng GUI.
#[derive(Debug, Clone)]
pub enum BackendEvent {
    StatusChanged(ConnectionStatus),
    Pong { tick: u64 },
}
