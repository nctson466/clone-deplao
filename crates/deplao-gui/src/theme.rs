use std::sync::LazyLock;

use iced::theme::Palette;
use iced::widget::{button, container, text_editor, text_input};
use iced::{Background, Border, Color, Theme, color};

/// Bảng màu Dark Mode đặc trưng cho `clone-deplao`:
/// Độ tương phản dịu mắt khi đọc chữ tiếng Việt có dấu lâu trên Windows 10/11.
pub mod colors {
    use iced::{Color, color};

    /// Nền chính khung hội thoại
    pub const BG_CHAT: Color = color!(0x0F1115);
    /// Nền cột danh sách hội thoại bên trái
    pub const BG_SIDEBAR: Color = color!(0x16191F);
    /// Nền thanh Header / Card nổi
    pub const BG_SURFACE: Color = color!(0x1C2028);
    /// Nền mục hội thoại đang chọn
    pub const BG_SELECTED: Color = color!(0x252B37);
    /// Nền mục hội thoại khi rê chuột
    pub const BG_HOVER: Color = color!(0x1F242E);
    /// Nền ô tìm kiếm và ô nhập tin nhắn
    pub const BG_INPUT: Color = color!(0x13161C);

    /// Bong bóng tin nhắn gửi đi (xanh Zalo trầm dịu mắt trên nền tối)
    pub const BUBBLE_SELF: Color = color!(0x1B4FD8);
    /// Bong bóng tin nhắn nhận được
    pub const BUBBLE_PEER: Color = color!(0x222731);

    /// Đường viền mảnh phân tách bố cục
    pub const BORDER_SUBTLE: Color = color!(0x282E3A);
    /// Đường viền khi focus ô nhập liệu
    pub const ACCENT_ZALO: Color = color!(0x2563EB);
    pub const ACCENT_HOVER: Color = color!(0x3B82F6);

    /// Màu chữ chính và phụ
    pub const TEXT_PRIMARY: Color = color!(0xE6EAF2);
    pub const TEXT_SECONDARY: Color = color!(0x94A0B8);
    pub const TEXT_MUTED: Color = color!(0x647087);

    /// Màu trạng thái
    pub const SUCCESS: Color = color!(0x22C55E);
    pub const WARNING: Color = color!(0xF59E0B);
    pub const DANGER: Color = color!(0xEF4444);
}

static DEPLAO_DARK_THEME: LazyLock<Theme> = LazyLock::new(|| {
    Theme::custom(
        "DepLao Dark",
        Palette {
            background: colors::BG_CHAT,
            text: colors::TEXT_PRIMARY,
            primary: colors::ACCENT_ZALO,
            success: colors::SUCCESS,
            warning: colors::WARNING,
            danger: colors::DANGER,
        },
    )
});

/// Lấy `Theme` Dark Mode dùng chung (chỉ nhân bản con trỏ `Arc` O(1), không cấp phát lại).
pub fn deplao_dark_theme() -> Theme {
    DEPLAO_DARK_THEME.clone()
}

pub fn sidebar_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::BG_SIDEBAR)),
        border: Border {
            color: colors::BORDER_SUBTLE,
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(colors::TEXT_PRIMARY),
        ..container::Style::default()
    }
}

pub fn chat_area_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::BG_CHAT)),
        text_color: Some(colors::TEXT_PRIMARY),
        ..container::Style::default()
    }
}

pub fn header_bar_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::BG_SURFACE)),
        border: Border {
            color: colors::BORDER_SUBTLE,
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(colors::TEXT_PRIMARY),
        ..container::Style::default()
    }
}

pub fn card_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::BG_SURFACE)),
        border: Border {
            color: colors::BORDER_SUBTLE,
            width: 1.0,
            radius: 8.0.into(),
        },
        text_color: Some(colors::TEXT_PRIMARY),
        ..container::Style::default()
    }
}

pub fn bubble_self_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::BUBBLE_SELF)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 12.0.into(),
        },
        text_color: Some(color!(0xFFFFFF)),
        ..container::Style::default()
    }
}

pub fn bubble_peer_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::BUBBLE_PEER)),
        border: Border {
            color: colors::BORDER_SUBTLE,
            width: 1.0,
            radius: 12.0.into(),
        },
        text_color: Some(colors::TEXT_PRIMARY),
        ..container::Style::default()
    }
}

pub fn reaction_pill_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => colors::BG_SELECTED,
        _ => colors::BG_INPUT,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: colors::TEXT_PRIMARY,
        border: Border {
            color: colors::BORDER_SUBTLE,
            width: 1.0,
            radius: 14.0.into(),
        },
        ..button::Style::default()
    }
}

pub fn thread_item_button(is_selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = if is_selected {
            colors::BG_SELECTED
        } else {
            match status {
                button::Status::Hovered | button::Status::Pressed => colors::BG_HOVER,
                _ => Color::TRANSPARENT,
            }
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: colors::TEXT_PRIMARY,
            border: Border {
                color: if is_selected {
                    colors::ACCENT_ZALO
                } else {
                    Color::TRANSPARENT
                },
                width: if is_selected { 1.0 } else { 0.0 },
                radius: 8.0.into(),
            },
            ..button::Style::default()
        }
    }
}

pub fn primary_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => colors::ACCENT_HOVER,
        button::Status::Disabled => colors::BG_SELECTED,
        _ => colors::ACCENT_ZALO,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: color!(0xFFFFFF),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 8.0.into(),
        },
        ..button::Style::default()
    }
}

pub fn subtle_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => colors::BG_SELECTED,
        _ => colors::BG_SURFACE,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: colors::TEXT_SECONDARY,
        border: Border {
            color: colors::BORDER_SUBTLE,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..button::Style::default()
    }
}

pub fn search_input_style(_theme: &Theme, status: text_input::Status) -> text_input::Style {
    let border_color = match status {
        text_input::Status::Focused { .. } => colors::ACCENT_ZALO,
        text_input::Status::Hovered => colors::TEXT_MUTED,
        _ => colors::BORDER_SUBTLE,
    };
    text_input::Style {
        background: Background::Color(colors::BG_INPUT),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 8.0.into(),
        },
        icon: colors::TEXT_MUTED,
        placeholder: colors::TEXT_MUTED,
        value: colors::TEXT_PRIMARY,
        selection: colors::ACCENT_ZALO,
    }
}

pub fn composer_editor_style(_theme: &Theme, status: text_editor::Status) -> text_editor::Style {
    let border_color = match status {
        text_editor::Status::Focused { .. } => colors::ACCENT_ZALO,
        text_editor::Status::Hovered => colors::TEXT_MUTED,
        _ => colors::BORDER_SUBTLE,
    };
    text_editor::Style {
        background: Background::Color(colors::BG_INPUT),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 10.0.into(),
        },
        placeholder: colors::TEXT_MUTED,
        value: colors::TEXT_PRIMARY,
        selection: colors::ACCENT_ZALO,
    }
}
