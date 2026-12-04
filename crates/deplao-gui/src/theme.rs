use std::sync::LazyLock;

use iced::theme::Palette;
use iced::widget::{button, container, text_editor, text_input};
use iced::{Background, Border, Color, Theme, color};

/// Hệ màu ngữ nghĩa Dark Mode chuẩn Zalo PC (kiểm chứng độ tương phản WCAG AA >= 4.5:1).
pub mod colors {
    use iced::{Color, color};

    pub const NAV_RAIL_BG: Color = color!(0x111622);
    pub const BG_SIDEBAR: Color = color!(0x171C26);
    pub const BG_DRAWER: Color = color!(0x171C26);
    pub const BG_CHAT: Color = color!(0x0E1218);
    pub const BG_HEADER: Color = color!(0x171C26);
    pub const BG_PINNED_STRIP: Color = color!(0x141923);

    pub const BG_SURFACE: Color = color!(0x1E2533);
    pub const BG_ELEVATED: Color = color!(0x232B3B);
    pub const BG_SELECTED: Color = color!(0x1C3257);
    pub const BG_HOVER: Color = color!(0x1F2737);
    pub const BG_INPUT: Color = color!(0x10141D);
    pub const BG_QUICK_CIRCLE: Color = color!(0x222938);
    pub const BG_BACKDROP: Color = Color::from_rgba(0.03, 0.04, 0.07, 0.90);

    pub const ACCENT_ZALO: Color = color!(0x0068FF);
    pub const ACCENT_HOVER: Color = color!(0x1A78FF);
    pub const ACCENT_LIGHT: Color = color!(0x60A5FA);
    pub const ACCENT_SOFT: Color = color!(0x162E58);

    pub const BUBBLE_SELF: Color = color!(0x163668);
    pub const BUBBLE_PEER: Color = color!(0x1E2533);
    pub const QUOTE_BG_SELF: Color = color!(0x10284E);
    pub const QUOTE_BG_PEER: Color = color!(0x151B26);
    pub const FILE_BG_SELF: Color = color!(0x122B54);
    pub const FILE_BG_PEER: Color = color!(0x171D29);

    pub const BORDER_SUBTLE: Color = color!(0x242C3D);
    pub const BORDER_DIVIDER: Color = color!(0x1E2534);
    pub const BORDER_PICKER: Color = color!(0x334155);

    pub const TEXT_PRIMARY: Color = color!(0xF1F5F9);
    pub const TEXT_SECONDARY: Color = color!(0x94A3B8);
    pub const TEXT_MUTED: Color = color!(0x6E7B91);
    pub const TEXT_SELF_META: Color = color!(0x93AFD6);

    pub const SUCCESS: Color = color!(0x22C55E);
    pub const WARNING: Color = color!(0xF59E0B);
    pub const WARNING_BG: Color = color!(0x362610);
    pub const DANGER: Color = color!(0xEF4444);
}

static ZALO_DARK_THEME: LazyLock<Theme> = LazyLock::new(|| {
    Theme::custom(
        "Zalo PC Dark",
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
    ZALO_DARK_THEME.clone()
}

pub fn emoji_font() -> iced::Font {
    #[cfg(target_os = "linux")]
    {
        iced::Font::with_name("Noto Color Emoji")
    }
    #[cfg(not(target_os = "linux"))]
    {
        iced::Font::DEFAULT
    }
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

pub fn online_dot_container(ring_color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(colors::SUCCESS)),
        border: Border {
            color: ring_color,
            width: 2.0,
            radius: 6.0.into(),
        },
        ..container::Style::default()
    }
}

pub fn unread_badge_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::DANGER)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 9.0.into(),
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
        text_color: Some(color!(0x0F172A)),
        ..container::Style::default()
    }
}

pub fn nav_rail_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::NAV_RAIL_BG)),
        border: Border {
            color: colors::BORDER_DIVIDER,
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(colors::TEXT_PRIMARY),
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
        background: Some(Background::Color(colors::BG_HEADER)),
        border: Border {
            color: colors::BORDER_SUBTLE,
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(colors::TEXT_PRIMARY),
        ..container::Style::default()
    }
}

pub fn composer_toolbar_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::BG_HEADER)),
        border: Border {
            color: colors::BORDER_DIVIDER,
            width: 1.0,
            radius: 0.0.into(),
        },
        text_color: Some(colors::TEXT_PRIMARY),
        ..container::Style::default()
    }
}

pub fn pinned_banner_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::BG_PINNED_STRIP)),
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

pub fn search_pill_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::BG_INPUT)),
        border: Border {
            color: colors::BORDER_SUBTLE,
            width: 1.0,
            radius: 6.0.into(),
        },
        text_color: Some(colors::TEXT_PRIMARY),
        ..container::Style::default()
    }
}

pub fn underline_indicator(is_active: bool) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(if is_active {
            colors::ACCENT_ZALO
        } else {
            Color::TRANSPARENT
        })),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 1.0.into(),
        },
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

pub fn floating_picker_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::BG_ELEVATED)),
        border: Border {
            color: colors::BORDER_PICKER,
            width: 1.0,
            radius: 18.0.into(),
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
        background: Some(Background::Color(Color::from_rgba(0.12, 0.15, 0.21, 0.85))),
        border: Border {
            color: colors::BORDER_DIVIDER,
            width: 1.0,
            radius: 12.0.into(),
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
            radius: 10.0.into(),
        },
        text_color: Some(colors::TEXT_PRIMARY),
        ..container::Style::default()
    }
}

pub fn bubble_peer_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::BUBBLE_PEER)),
        border: Border {
            color: colors::BORDER_DIVIDER,
            width: 1.0,
            radius: 10.0.into(),
        },
        text_color: Some(colors::TEXT_PRIMARY),
        ..container::Style::default()
    }
}

pub fn quote_accent_bar(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(colors::ACCENT_LIGHT)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 2.0.into(),
        },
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
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 6.0.into(),
        },
        text_color: Some(colors::TEXT_PRIMARY),
        ..container::Style::default()
    }
}

pub fn file_card_inner_container(is_self: bool) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(if is_self {
            colors::FILE_BG_SELF
        } else {
            colors::FILE_BG_PEER
        })),
        border: Border {
            color: colors::BORDER_SUBTLE,
            width: 1.0,
            radius: 8.0.into(),
        },
        text_color: Some(colors::TEXT_PRIMARY),
        ..container::Style::default()
    }
}

pub fn file_badge_container(ext: &str) -> impl Fn(&Theme) -> container::Style {
    let badge_rgb = match ext.to_ascii_uppercase().as_str() {
        "PDF" => 0xDC2626,
        "XLS" | "XLSX" | "CSV" => 0x16A34A,
        "DOC" | "DOCX" => 0x2563EB,
        "PPT" | "PPTX" => 0xEA580C,
        "ZIP" | "RAR" | "7Z" => 0xD97706,
        _ => 0x0068FF,
    };
    avatar_circle(badge_rgb, 8.0)
}

pub fn sticker_card_container(accent_u24: u32) -> impl Fn(&Theme) -> container::Style {
    let border_col = color_from_u24(accent_u24);
    move |_theme| container::Style {
        background: Some(Background::Color(Color::from_rgba(0.12, 0.15, 0.21, 0.65))),
        border: Border {
            color: Color {
                a: 0.35,
                ..border_col
            },
            width: 1.0,
            radius: 14.0.into(),
        },
        text_color: Some(colors::TEXT_PRIMARY),
        ..container::Style::default()
    }
}

pub fn nav_rail_button(is_active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = if is_active {
            colors::ACCENT_ZALO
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
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 10.0.into(),
            },
            ..button::Style::default()
        }
    }
}

pub fn icon_action_button(is_active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = if is_active {
            colors::ACCENT_SOFT
        } else {
            match status {
                button::Status::Hovered | button::Status::Pressed => colors::BG_HOVER,
                _ => Color::TRANSPARENT,
            }
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if is_active {
                colors::ACCENT_LIGHT
            } else {
                colors::TEXT_SECONDARY
            },
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 6.0.into(),
            },
            ..button::Style::default()
        }
    }
}

pub fn circle_quick_action_button(
    is_active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = if is_active {
            colors::ACCENT_SOFT
        } else {
            match status {
                button::Status::Hovered | button::Status::Pressed => colors::BG_ELEVATED,
                _ => colors::BG_QUICK_CIRCLE,
            }
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if is_active {
                colors::ACCENT_LIGHT
            } else {
                colors::TEXT_PRIMARY
            },
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 19.0.into(),
            },
            ..button::Style::default()
        }
    }
}

pub fn underline_tab_button(is_active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let text_color = if is_active {
            colors::ACCENT_LIGHT
        } else {
            match status {
                button::Status::Hovered => colors::TEXT_PRIMARY,
                _ => colors::TEXT_SECONDARY,
            }
        };
        button::Style {
            background: Some(Background::Color(Color::TRANSPARENT)),
            text_color,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 0.0.into(),
            },
            ..button::Style::default()
        }
    }
}

pub fn reaction_pill_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = if active {
            colors::ACCENT_SOFT
        } else {
            match status {
                button::Status::Hovered | button::Status::Pressed => colors::BG_ELEVATED,
                _ => colors::BG_SURFACE,
            }
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: colors::TEXT_PRIMARY,
            border: Border {
                color: if active {
                    colors::ACCENT_ZALO
                } else {
                    colors::BORDER_SUBTLE
                },
                width: 1.0,
                radius: 11.0.into(),
            },
            ..button::Style::default()
        }
    }
}

pub fn tab_pill_button(is_active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = if is_active {
            colors::ACCENT_SOFT
        } else {
            match status {
                button::Status::Hovered | button::Status::Pressed => colors::BG_HOVER,
                _ => Color::TRANSPARENT,
            }
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if is_active {
                colors::ACCENT_LIGHT
            } else {
                colors::TEXT_SECONDARY
            },
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 6.0.into(),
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
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 0.0.into(),
            },
            ..button::Style::default()
        }
    }
}

pub fn primary_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => colors::ACCENT_HOVER,
        button::Status::Disabled => colors::BG_ELEVATED,
        _ => colors::ACCENT_ZALO,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: color!(0xFFFFFF),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 6.0.into(),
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
        button::Status::Hovered | button::Status::Pressed => colors::BG_ELEVATED,
        _ => colors::BG_SURFACE,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: colors::TEXT_PRIMARY,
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
        text_color: colors::TEXT_SECONDARY,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 6.0.into(),
        },
        ..button::Style::default()
    }
}

pub fn photo_card_button(_theme: &Theme, status: button::Status) -> button::Style {
    let border_col = match status {
        button::Status::Hovered | button::Status::Pressed => colors::ACCENT_LIGHT,
        _ => colors::BORDER_DIVIDER,
    };
    button::Style {
        background: Some(Background::Color(colors::BG_INPUT)),
        text_color: colors::TEXT_PRIMARY,
        border: Border {
            color: border_col,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..button::Style::default()
    }
}

pub fn borderless_search_input_style(
    _theme: &Theme,
    _status: text_input::Status,
) -> text_input::Style {
    text_input::Style {
        background: Background::Color(Color::TRANSPARENT),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        icon: colors::TEXT_MUTED,
        placeholder: colors::TEXT_MUTED,
        value: colors::TEXT_PRIMARY,
        selection: colors::ACCENT_ZALO,
    }
}

pub fn search_input_style(_theme: &Theme, status: text_input::Status) -> text_input::Style {
    let border_color = match status {
        text_input::Status::Focused { .. } => colors::ACCENT_ZALO,
        text_input::Status::Hovered => colors::BORDER_PICKER,
        _ => colors::BORDER_SUBTLE,
    };
    text_input::Style {
        background: Background::Color(colors::BG_INPUT),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 6.0.into(),
        },
        icon: colors::TEXT_MUTED,
        placeholder: colors::TEXT_MUTED,
        value: colors::TEXT_PRIMARY,
        selection: colors::ACCENT_ZALO,
    }
}

pub fn composer_editor_style(_theme: &Theme, _status: text_editor::Status) -> text_editor::Style {
    text_editor::Style {
        background: Background::Color(Color::TRANSPARENT),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        placeholder: colors::TEXT_MUTED,
        value: colors::TEXT_PRIMARY,
        selection: colors::ACCENT_ZALO,
    }
}
