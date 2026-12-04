use std::sync::LazyLock;

use iced::theme::Palette;
use iced::widget::{button, container, text_editor, text_input};
use iced::{Background, Border, Color, Theme, color};

/// Bảng màu Dark Mode đặc trưng cho `clone-deplao`:
/// Độ tương phản dịu mắt khi đọc chữ tiếng Việt có dấu lâu trên Windows 10/11.
pub mod colors {
    use iced::{Color, color};

    pub const BG_CHAT: Color = color!(0x0E1015);
    pub const BG_SIDEBAR: Color = color!(0x151820);
    pub const BG_DRAWER: Color = color!(0x14171F);
    pub const BG_SURFACE: Color = color!(0x1B1F29);
    pub const BG_ELEVATED: Color = color!(0x222735);
    pub const BG_SELECTED: Color = color!(0x242C3D);
    pub const BG_HOVER: Color = color!(0x1D222E);
    pub const BG_INPUT: Color = color!(0x11141B);
    pub const BG_BACKDROP: Color = Color::from_rgba(0.03, 0.04, 0.07, 0.88);

    pub const BUBBLE_SELF: Color = color!(0x1B4FD8);
    pub const BUBBLE_PEER: Color = color!(0x1E232E);
    pub const QUOTE_BG_SELF: Color = color!(0x153EAD);
    pub const QUOTE_BG_PEER: Color = color!(0x161A23);

    pub const BORDER_SUBTLE: Color = color!(0x262C3A);
    pub const ACCENT_ZALO: Color = color!(0x2563EB);
    pub const ACCENT_HOVER: Color = color!(0x3B82F6);
    pub const ACCENT_SOFT: Color = color!(0x1E3A8A);

    pub const TEXT_PRIMARY: Color = color!(0xE6EAF2);
    pub const TEXT_SECONDARY: Color = color!(0x94A0B8);
    pub const TEXT_MUTED: Color = color!(0x647087);

    pub const SUCCESS: Color = color!(0x22C55E);
    pub const WARNING: Color = color!(0xF59E0B);
    pub const WARNING_BG: Color = color!(0x3B2A10);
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

pub fn deplao_dark_theme() -> Theme {
    DEPLAO_DARK_THEME.clone()
}

pub fn color_from_u24(rgb: u32) -> Color {
    let r = ((rgb >> 16) & 0xFF) as u8;
    let g = ((rgb >> 8) & 0xFF) as u8;
    let b = (rgb & 0xFF) as u8;
    Color::from_rgb8(r, g, b)
}

pub fn avatar_circle(rgb: u32, radius: f32) -> impl Fn(&Theme) -> container::Style {
    let bg = color_from_u24(rgb);
    move |_theme| container::Style {
        background: Some(Background::Color(bg)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: radius.into(),
        },
        text_color: Some(color!(0xFFFFFF)),
        ..container::Style::default()
    }
}

pub fn qr_white_frame(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(color!(0xFFFFFF))),
        border: Border {
            color: colors::BORDER_SUBTLE,
            width: 1.0,
            radius: 12.0.into(),
        },
        text_color: Some(color!(0x111827)),
        ..container::Style::default()
    }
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

pub fn drawer_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::BG_DRAWER)),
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

pub fn pinned_banner_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::BG_ELEVATED)),
        border: Border {
            color: colors::BORDER_SUBTLE,
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(colors::TEXT_PRIMARY),
        ..container::Style::default()
    }
}

pub fn warning_banner_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::WARNING_BG)),
        border: Border {
            color: colors::WARNING,
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(color!(0xFEF3C7)),
        ..container::Style::default()
    }
}

pub fn card_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::BG_SURFACE)),
        border: Border {
            color: colors::BORDER_SUBTLE,
            width: 1.0,
            radius: 10.0.into(),
        },
        text_color: Some(colors::TEXT_PRIMARY),
        ..container::Style::default()
    }
}

pub fn elevated_card_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::BG_ELEVATED)),
        border: Border {
            color: colors::BORDER_SUBTLE,
            width: 1.0,
            radius: 12.0.into(),
        },
        text_color: Some(colors::TEXT_PRIMARY),
        ..container::Style::default()
    }
}

pub fn backdrop_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::BG_BACKDROP)),
        text_color: Some(colors::TEXT_PRIMARY),
        ..container::Style::default()
    }
}

pub fn system_pill_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::BG_SURFACE)),
        border: Border {
            color: colors::BORDER_SUBTLE,
            width: 1.0,
            radius: 14.0.into(),
        },
        text_color: Some(colors::TEXT_SECONDARY),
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

pub fn quote_container(is_self: bool) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(if is_self {
            colors::QUOTE_BG_SELF
        } else {
            colors::QUOTE_BG_PEER
        })),
        border: Border {
            color: colors::ACCENT_HOVER,
            width: 1.0,
            radius: 8.0.into(),
        },
        text_color: Some(colors::TEXT_PRIMARY),
        ..container::Style::default()
    }
}

pub fn sticker_card_container(accent_u24: u32) -> impl Fn(&Theme) -> container::Style {
    let border_col = color_from_u24(accent_u24);
    move |_theme| container::Style {
        background: Some(Background::Color(colors::BG_SURFACE)),
        border: Border {
            color: border_col,
            width: 1.5,
            radius: 14.0.into(),
        },
        text_color: Some(colors::TEXT_PRIMARY),
        ..container::Style::default()
    }
}

pub fn reaction_pill_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = if active {
            colors::ACCENT_SOFT
        } else {
            match status {
                button::Status::Hovered | button::Status::Pressed => colors::BG_SELECTED,
                _ => colors::BG_INPUT,
            }
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: colors::TEXT_PRIMARY,
            border: Border {
                color: if active {
                    colors::ACCENT_HOVER
                } else {
                    colors::BORDER_SUBTLE
                },
                width: 1.0,
                radius: 12.0.into(),
            },
            ..button::Style::default()
        }
    }
}

pub fn tab_pill_button(is_active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = if is_active {
            colors::ACCENT_ZALO
        } else {
            match status {
                button::Status::Hovered | button::Status::Pressed => colors::BG_HOVER,
                _ => colors::BG_INPUT,
            }
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if is_active {
                color!(0xFFFFFF)
            } else {
                colors::TEXT_SECONDARY
            },
            border: Border {
                color: if is_active {
                    colors::ACCENT_HOVER
                } else {
                    colors::BORDER_SUBTLE
                },
                width: 1.0,
                radius: 8.0.into(),
            },
            ..button::Style::default()
        }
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

pub fn danger_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => color!(0xDC2626),
        _ => color!(0x7F1D1D),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: color!(0xFEE2E2),
        border: Border {
            color: colors::DANGER,
            width: 1.0,
            radius: 6.0.into(),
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

pub fn ghost_action_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => colors::BG_HOVER,
        _ => Color::TRANSPARENT,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: colors::TEXT_MUTED,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 5.0.into(),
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
