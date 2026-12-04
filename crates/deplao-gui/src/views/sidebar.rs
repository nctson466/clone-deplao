use deplao_core::text::matches_vietnamese_query;
use deplao_core::{BackendMode, ConnectionStatus, ThreadSummary};
use iced::widget::text::LineHeight;
use iced::widget::{Space, button, column, container, row, rule, scrollable, text, text_input};
use iced::{Alignment, Element, Fill};

use crate::app::{DepLaoApp, Message, SEARCH_INPUT_ID, SidebarFilter};
use crate::theme::{self, colors};

pub fn view_sidebar(app: &DepLaoApp) -> Element<'_, Message> {
    let profile_name = app
        .current_user
        .as_ref()
        .map(|u| u.display_name.as_str())
        .unwrap_or("Tài khoản Cá nhân");
    let avatar_rgb = app
        .current_user
        .as_ref()
        .map(|u| u.avatar_color)
        .unwrap_or(0x2563EB);

    let status_dot_color = match app.connection_status {
        ConnectionStatus::ConnectedMock | ConnectionStatus::ConnectedZalo => colors::SUCCESS,
        ConnectionStatus::Connecting | ConnectionStatus::Reconnecting { .. } => colors::WARNING,
        ConnectionStatus::SessionConflict | ConnectionStatus::Disconnected => colors::DANGER,
    };

    let top_profile_bar = row![
        container(text("NS").size(12.5))
            .width(36)
            .height(36)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(theme::avatar_circle(avatar_rgb, 18.0)),
        column![
            text(profile_name).size(14),
            row![
                text("●").size(9).color(status_dot_color),
                text(app.connection_status.label())
                    .size(11)
                    .color(colors::TEXT_SECONDARY),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        ]
        .spacing(2)
        .width(Fill),
        button(text("+ Nhóm").size(11.5))
            .padding([5, 9])
            .style(theme::primary_button)
            .on_press(Message::OpenCreateGroupModal),
        button(text("Thoát").size(11.5))
            .padding([5, 8])
            .style(theme::subtle_button)
            .on_press(Message::LogoutRequested),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mut search_row = row![
        text_input("Tìm kiếm (Ctrl+K, không dấu/có dấu)...", &app.search_query)
            .id(SEARCH_INPUT_ID)
            .on_input(Message::SearchChanged)
            .padding([8, 10])
            .size(12.5)
            .style(theme::search_input_style)
            .width(Fill),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    if !app.search_query.is_empty() {
        search_row = search_row.push(
            button(text("✕").size(11.5))
                .padding([6, 9])
                .style(theme::subtle_button)
                .on_press(Message::ClearSearch),
        );
    }

    let filter_tabs = row![
        button(text("Tất cả").size(11.5))
            .padding([4, 10])
            .style(theme::tab_pill_button(
                app.sidebar_filter == SidebarFilter::All
            ))
            .on_press(Message::SetSidebarFilter(SidebarFilter::All)),
        button(text("Chưa đọc").size(11.5))
            .padding([4, 10])
            .style(theme::tab_pill_button(
                app.sidebar_filter == SidebarFilter::Unread
            ))
            .on_press(Message::SetSidebarFilter(SidebarFilter::Unread)),
        button(text("Nhóm").size(11.5))
            .padding([4, 10])
            .style(theme::tab_pill_button(
                app.sidebar_filter == SidebarFilter::Groups
            ))
            .on_press(Message::SetSidebarFilter(SidebarFilter::Groups)),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let filtered: Vec<&ThreadSummary> = app
        .threads
        .iter()
        .filter(|t| match app.sidebar_filter {
            SidebarFilter::All => true,
            SidebarFilter::Unread => t.unread_count > 0,
            SidebarFilter::Groups => t.kind.is_group(),
        })
        .filter(|t| {
            matches_vietnamese_query(&t.name, &app.search_query)
                || matches_vietnamese_query(&t.last_message_preview, &app.search_query)
        })
        .collect();

    let thread_list_el: Element<'_, Message> = if filtered.is_empty() {
        container(
            text("Không có hội thoại nào khớp bộ lọc")
                .size(12.5)
                .color(colors::TEXT_MUTED),
        )
        .padding(16)
        .width(Fill)
        .into()
    } else {
        let items = filtered.into_iter().map(|thread| {
            let is_selected = app.active_thread_id.as_deref() == Some(thread.id.as_str());
            let initials = thread.initials();
            let pin_prefix = if thread.is_pinned { "📌 " } else { "" };
            let grp_prefix = if thread.kind.is_group() {
                "👥 "
            } else {
                ""
            };

            let preview_line: Element<'_, Message> = if !thread.typing_users.is_empty() {
                text(format!("✍ {} đang soạn tin...", thread.typing_users.join(", ")))
                    .size(11.5)
                    .color(colors::SUCCESS)
                    .into()
            } else {
                text(&thread.last_message_preview)
                    .size(11.5)
                    .color(colors::TEXT_SECONDARY)
                    .line_height(LineHeight::Relative(1.3))
                    .into()
            };

            let mut top_line = row![
                text(format!("{pin_prefix}{grp_prefix}{}", thread.name))
                    .size(13)
                    .color(colors::TEXT_PRIMARY)
                    .width(Fill),
                text(&thread.last_time_label)
                    .size(10.5)
                    .color(colors::TEXT_MUTED),
            ]
            .spacing(4)
            .align_y(Alignment::Center);

            if thread.unread_count > 0 {
                top_line = top_line.push(
                    container(
                        text(thread.unread_count.to_string())
                            .size(10.5)
                            .color(colors::TEXT_PRIMARY),
                    )
                    .padding([1, 6])
                    .style(theme::bubble_self_container),
                );
            }

            button(
                row![
                    container(text(initials).size(12))
                        .width(38)
                        .height(38)
                        .align_x(Alignment::Center)
                        .align_y(Alignment::Center)
                        .style(theme::avatar_circle(thread.avatar_color, 19.0)),
                    column![top_line, preview_line].spacing(3).width(Fill),
                ]
                .spacing(9)
                .align_y(Alignment::Center),
            )
            .width(Fill)
            .padding([8, 9])
            .style(theme::thread_item_button(is_selected))
            .on_press(Message::SelectThread(thread.id.clone()))
            .into()
        });

        scrollable(column(items).spacing(4).padding([0, 2]))
            .height(Fill)
            .into()
    };

    let renderer_name = if cfg!(feature = "gpu") {
        "wgpu DX12"
    } else {
        "tiny-skia CPU"
    };

    let mut diag_col = column![
        row![
            text(format!("RAM: {}", app.formatted_ram_label()))
                .size(11)
                .color(colors::SUCCESS),
            Space::new().width(Fill),
            text(format!("SQLite: {} tin", app.sqlite_total_messages))
                .size(11)
                .color(colors::TEXT_SECONDARY),
        ]
        .align_y(Alignment::Center),
        row![
            text(format!("Renderer: {renderer_name}"))
                .size(10.5)
                .color(colors::TEXT_MUTED),
            Space::new().width(Fill),
            text(format!("Ảnh LRU: {}", app.image_handle_cache_len()))
                .size(10.5)
                .color(colors::TEXT_MUTED),
        ]
        .align_y(Alignment::Center),
    ]
    .spacing(4);

    if app.backend_mode == BackendMode::MockDemo {
        diag_col = diag_col.push(
            button(text("⚡ Mô phỏng Trùng Phiên Web").size(11))
                .width(Fill)
                .padding([4, 8])
                .style(theme::subtle_button)
                .on_press(Message::SimulateSessionConflict),
        );
    }

    let diag_card = container(diag_col)
        .padding(9)
        .width(Fill)
        .style(theme::card_container);

    container(
        column![
            top_profile_bar,
            search_row,
            filter_tabs,
            rule::horizontal(1),
            thread_list_el,
            diag_card,
        ]
        .spacing(9)
        .padding(10),
    )
    .width(305)
    .height(Fill)
    .style(theme::sidebar_container)
    .into()
}
