use std::sync::LazyLock;

use iced::widget::svg;
use iced::{Color, Element};

/// Bộ biểu tượng Vector SVG chuẩn đồng bộ (`viewBox="0 0 24 24"`, `stroke-width="1.8"`, bo tròn đầu nét)
/// tuân thủ nguyên tắc **No Emoji as Structural Icons** của `ui-ux-pro-max`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiIcon {
    MessageCircle,
    Contacts,
    Cloud,
    BookmarkCheck,
    Settings,
    Search,
    UserPlus,
    UsersPlus,
    Phone,
    Video,
    PanelRight,
    Pin,
    Bell,
    Smile,
    Image,
    Paperclip,
    CropCapture,
    AtSign,
    Send,
    ThumbsUp,
    Reply,
    Copy,
    Download,
    CheckCheck,
    Close,
    Refresh,
    Crown,
    Shield,
    LogOut,
    AlertTriangle,
    FileText,
}

macro_rules! define_svg {
    ($name:ident, $body:expr) => {
        static $name: LazyLock<svg::Handle> = LazyLock::new(|| {
            svg::Handle::from_memory(
                concat!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">"#,
                    $body,
                    r#"</svg>"#
                )
                .as_bytes(),
            )
        });
    };
}

define_svg!(
    SVG_MESSAGE_CIRCLE,
    r#"<path d="M7.9 20A9 9 0 1 0 4 16.1L2 22Z"/>"#
);
define_svg!(
    SVG_CONTACTS,
    r#"<path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M22 21v-2a4 4 0 0 0-3-3.87"/><path d="M16 3.13a4 4 0 0 1 0 7.75"/>"#
);
define_svg!(
    SVG_CLOUD,
    r#"<path d="M17.5 19H9a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9Z"/>"#
);
define_svg!(
    SVG_BOOKMARK_CHECK,
    r#"<path d="m19 21-7-4-7 4V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2Z"/><path d="m9 10 2 2 4-4"/>"#
);
define_svg!(
    SVG_SETTINGS,
    r#"<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.6.77 1.02 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1Z"/>"#
);
define_svg!(
    SVG_SEARCH,
    r#"<circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/>"#
);
define_svg!(
    SVG_USER_PLUS,
    r#"<path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><line x1="19" x2="19" y1="8" y2="14"/><line x1="22" x2="16" y1="11" y2="11"/>"#
);
define_svg!(
    SVG_USERS_PLUS,
    r#"<path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M19 8v6"/><path d="M22 11h-6"/>"#
);
define_svg!(
    SVG_PHONE,
    r#"<path d="M22 16.92v3a2 2 0 0 1-2.18 2 19.79 19.79 0 0 1-8.63-3.07 19.5 19.5 0 0 1-6-6 19.79 19.79 0 0 1-3.07-8.67A2 2 0 0 1 4.11 2h3a2 2 0 0 1 2 1.72c.12.96.36 1.9.7 2.81a2 2 0 0 1-.45 2.11L8.09 9.91a16 16 0 0 0 6 6l1.27-1.27a2 2 0 0 1 2.11-.45c.91.34 1.85.58 2.81.7A2 2 0 0 1 22 16.92Z"/>"#
);
define_svg!(
    SVG_VIDEO,
    r#"<path d="m16 13 5.223 3.482a.5.5 0 0 0 .777-.416V7.87a.5.5 0 0 0-.752-.432L16 10.5"/><rect x="2" y="6" width="14" height="12" rx="2"/>"#
);
define_svg!(
    SVG_PANEL_RIGHT,
    r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M15 3v18"/>"#
);
define_svg!(
    SVG_PIN,
    r#"<line x1="12" x2="12" y1="17" y2="22"/><path d="M5 17h14v-1.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V6h1a2 2 0 0 0 0-4H8a2 2 0 0 0 0 4h1v4.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24Z"/>"#
);
define_svg!(
    SVG_BELL,
    r#"<path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9"/><path d="M10.3 21a1.94 1.94 0 0 0 3.4 0"/>"#
);
define_svg!(
    SVG_SMILE,
    r#"<circle cx="12" cy="12" r="10"/><path d="M8 14s1.5 2 4 2 4-2 4-2"/><line x1="9" x2="9.01" y1="9" y2="9"/><line x1="15" x2="15.01" y1="9" y2="9"/>"#
);
define_svg!(
    SVG_IMAGE,
    r#"<rect width="18" height="18" x="3" y="3" rx="2" ry="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21"/>"#
);
define_svg!(
    SVG_PAPERCLIP,
    r#"<path d="m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48"/>"#
);
define_svg!(
    SVG_CROP_CAPTURE,
    r#"<path d="M6 2v14a2 2 0 0 0 2 2h14"/><path d="M18 22V8a2 2 0 0 0-2-2H2"/>"#
);
define_svg!(
    SVG_AT_SIGN,
    r#"<circle cx="12" cy="12" r="4"/><path d="M16 8v5a3 3 0 0 0 6 0v-1a10 10 0 1 0-4 8"/>"#
);
define_svg!(
    SVG_SEND,
    r#"<path d="m22 2-7 20-4-9-9-4Z"/><path d="M22 2 11 13"/>"#
);
define_svg!(
    SVG_THUMBS_UP,
    r#"<path d="M7 10v12"/><path d="M15 5.88 14 10h5.83a2 2 0 0 1 1.92 2.56l-2.33 8A2 2 0 0 1 17.5 22H4a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2h2.76a2 2 0 0 0 1.79-1.11L12 2a3.13 3.13 0 0 1 3 3.88Z"/>"#
);
define_svg!(
    SVG_REPLY,
    r#"<polyline points="9 17 4 12 9 7"/><path d="M20 18v-2a4 4 0 0 0-4-4H4"/>"#
);
define_svg!(
    SVG_COPY,
    r#"<rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>"#
);
define_svg!(
    SVG_DOWNLOAD,
    r#"<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" x2="12" y1="15" y2="3"/>"#
);
define_svg!(
    SVG_CHECK_CHECK,
    r#"<path d="M18 6 7 17l-5-5"/><path d="m22 10-7.5 7.5L13 16"/>"#
);
define_svg!(
    SVG_CLOSE,
    r#"<path d="M18 6 6 18"/><path d="m6 6 12 12"/>"#
);
define_svg!(
    SVG_REFRESH,
    r#"<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>"#
);
define_svg!(
    SVG_CROWN,
    r#"<path d="m2 4 3 12h14l3-12-6 7-4-7-4 7-6-7zm3 16h14"/>"#
);
define_svg!(
    SVG_SHIELD,
    r#"<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/>"#
);
define_svg!(
    SVG_LOG_OUT,
    r#"<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><polyline points="16 17 21 12 16 7"/><line x1="21" x2="9" y1="12" y2="12"/>"#
);
define_svg!(
    SVG_ALERT_TRIANGLE,
    r#"<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>"#
);
define_svg!(
    SVG_FILE_TEXT,
    r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M10 9H8"/><path d="M16 13H8"/><path d="M16 17H8"/>"#
);

impl UiIcon {
    pub fn handle(self) -> svg::Handle {
        match self {
            Self::MessageCircle => SVG_MESSAGE_CIRCLE.clone(),
            Self::Contacts => SVG_CONTACTS.clone(),
            Self::Cloud => SVG_CLOUD.clone(),
            Self::BookmarkCheck => SVG_BOOKMARK_CHECK.clone(),
            Self::Settings => SVG_SETTINGS.clone(),
            Self::Search => SVG_SEARCH.clone(),
            Self::UserPlus => SVG_USER_PLUS.clone(),
            Self::UsersPlus => SVG_USERS_PLUS.clone(),
            Self::Phone => SVG_PHONE.clone(),
            Self::Video => SVG_VIDEO.clone(),
            Self::PanelRight => SVG_PANEL_RIGHT.clone(),
            Self::Pin => SVG_PIN.clone(),
            Self::Bell => SVG_BELL.clone(),
            Self::Smile => SVG_SMILE.clone(),
            Self::Image => SVG_IMAGE.clone(),
            Self::Paperclip => SVG_PAPERCLIP.clone(),
            Self::CropCapture => SVG_CROP_CAPTURE.clone(),
            Self::AtSign => SVG_AT_SIGN.clone(),
            Self::Send => SVG_SEND.clone(),
            Self::ThumbsUp => SVG_THUMBS_UP.clone(),
            Self::Reply => SVG_REPLY.clone(),
            Self::Copy => SVG_COPY.clone(),
            Self::Download => SVG_DOWNLOAD.clone(),
            Self::CheckCheck => SVG_CHECK_CHECK.clone(),
            Self::Close => SVG_CLOSE.clone(),
            Self::Refresh => SVG_REFRESH.clone(),
            Self::Crown => SVG_CROWN.clone(),
            Self::Shield => SVG_SHIELD.clone(),
            Self::LogOut => SVG_LOG_OUT.clone(),
            Self::AlertTriangle => SVG_ALERT_TRIANGLE.clone(),
            Self::FileText => SVG_FILE_TEXT.clone(),
        }
    }
}

/// Vẽ biểu tượng Vector SVG ở kích thước token chuẩn (ví dụ `16.0`, `18.0`, `20.0`, `22.0`) và màu ngữ nghĩa.
pub fn icon<'a, Message: 'a>(kind: UiIcon, size_px: f32, color: Color) -> Element<'a, Message> {
    svg(kind.handle())
        .width(size_px)
        .height(size_px)
        .style(move |_theme, _status| svg::Style { color: Some(color) })
        .into()
}
