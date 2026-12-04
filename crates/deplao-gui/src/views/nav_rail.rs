use deplao_core::ConnectionStatus;
use iced::widget::{Space, button, column, container, row, stack, text};
use iced::{Alignment, Color, Element, Fill};

use crate::app::{DepLaoApp, Message, PrimaryNav, SidebarFilter};
use crate::icons::{UiIcon, icon};
use crate::theme::{self, colors};

/// Cột Điều hướng Chính bên trái cùng (`64px`) đặc trưng của Zalo PC.
pub fn view_nav_rail(app: &DepLaoApp) -> Element<'_, Message> {
    let initials = app
        .current_user
        .as_ref()
        .map(|u| {
            let parts: Vec<char> = u
                .display_name
                .split_whitespace()
                .filter_map(|w| w.chars().next())
                .filter(|c| c.is_alphanumeric())
                .collect();
            if parts.len() >= 2 {
                format!(
                    "{}{}",
                    parts[0].to_uppercase(),
                    parts[parts.len() - 1].to_uppercase()
                )
            } else {
                let short: String = u
                    .display_name
                    .chars()
                    .filter(|c| c.is_alphanumeric())
                    .take(2)
                    .collect();
                if short.is_empty() {
                    "ZL".to_string()
                } else {
                    short.to_uppercase()
                }
            }
        })
        .unwrap_or_else(|| "ZL".to_string());

    let avatar_rgb = app
        .current_user
        .as_ref()
        .map(|u| u.avatar_color)
        .unwrap_or(0x0068FF);

    let is_online = matches!(
        app.connection_status,
        ConnectionStatus::ConnectedMock | ConnectionStatus::ConnectedZalo
    );

    let avatar_circle = container(text(initials).size(13.5).color(Color::WHITE))
        .width(42)
        .height(42)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(theme::avatar_circle(avatar_rgb, 21.0));

    let avatar_with_presence: Element<'_, Message> = if is_online {
        stack![
            avatar_circle,
            container(
                row![
                    Space::new().width(Fill),
                    container(Space::new().width(8).height(8))
                        .width(12)
                        .height(12)
                        .style(theme::online_dot_container(colors::NAV_RAIL_BG)),
                ]
                .width(42),
            )
            .width(42)
            .height(42)
            .align_y(Alignment::End),
        ]
        .width(42)
        .height(42)
        .into()
    } else {
        avatar_circle.into()
    };

    let profile_btn = button(avatar_with_presence)
        .padding(0)
        .style(theme::ghost_action_button)
        .on_press(Message::OpenSettingsModal);

    let total_unread: u32 = app.threads.iter().map(|t| t.unread_count).sum();
    let is_cloud_open = app.active_thread_id.as_deref() == Some("dm-my-cloud")
        && app.primary_nav == PrimaryNav::Messages;
    let is_pinned_shortcut = app.primary_nav == PrimaryNav::Messages
        && app.sidebar_filter == SidebarFilter::Pinned;
    let is_messages_active =
        app.primary_nav == PrimaryNav::Messages && !is_cloud_open && !is_pinned_shortcut;

    let msg_icon_color = if is_messages_active {
        Color::WHITE
    } else {
        colors::TEXT_SECONDARY
    };

    let msg_btn_base = button(
        container(icon(UiIcon::MessageCircle, 22.0, msg_icon_color))
            .width(Fill)
            .height(Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .width(44)
    .height(44)
    .padding(0)
    .style(theme::nav_rail_button(is_messages_active))
    .on_press(Message::SetPrimaryNav(PrimaryNav::Messages));

    let msg_nav_item: Element<'_, Message> = if total_unread > 0 {
        let badge_label = if total_unread > 99 {
            "99+".to_string()
        } else {
            total_unread.to_string()
        };
        stack![
            msg_btn_base,
            container(
                row![
                    Space::new().width(Fill),
                    container(text(badge_label).size(10).color(Color::WHITE))
                        .padding([1, 5])
                        .style(theme::unread_badge_container),
                ]
                .width(46),
            )
            .width(46)
            .height(46)
            .align_y(Alignment::Start),
        ]
        .width(46)
        .height(46)
        .into()
    } else {
        msg_btn_base.into()
    };

    let is_contacts_active = app.primary_nav == PrimaryNav::Contacts;
    let contacts_btn = nav_icon_btn(
        UiIcon::Contacts,
        is_contacts_active,
        Message::SetPrimaryNav(PrimaryNav::Contacts),
    );

    let cloud_btn = nav_icon_btn(UiIcon::Cloud, is_cloud_open, Message::OpenMyCloud);

    let bookmark_btn = nav_icon_btn(
        UiIcon::BookmarkCheck,
        is_pinned_shortcut,
        Message::TogglePinnedFilterShortcut,
    );

    let settings_btn = nav_icon_btn(
        UiIcon::Settings,
        app.show_settings_modal,
        Message::OpenSettingsModal,
    );

    container(
        column![
            profile_btn,
            Space::new().height(12),
            msg_nav_item,
            contacts_btn,
            cloud_btn,
            bookmark_btn,
            Space::new().height(Fill),
            settings_btn,
        ]
        .spacing(8)
        .padding([14, 0])
        .width(Fill)
        .height(Fill)
        .align_x(Alignment::Center),
    )
    .width(64)
    .height(Fill)
    .style(theme::nav_rail_container)
    .into()
}

fn nav_icon_btn<'a>(
    kind: UiIcon,
    is_active: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let fg = if is_active {
        Color::WHITE
    } else {
        colors::TEXT_SECONDARY
    };
    button(
        container(icon(kind, 22.0, fg))
            .width(Fill)
            .height(Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .width(44)
    .height(44)
    .padding(0)
    .style(theme::nav_rail_button(is_active))
    .on_press(on_press)
    .into()
}
