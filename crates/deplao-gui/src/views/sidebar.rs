use deplao_core::text::matches_vietnamese_query;
use deplao_core::{BackendMode, ThreadKind, ThreadSummary};
use iced::widget::{Space, button, column, container, row, rule, scrollable, stack, text, text_input};
use iced::{Alignment, Color, Element, Fill};

use crate::app::{DepLaoApp, Message, PrimaryNav, SEARCH_INPUT_ID, SidebarFilter};
use crate::icons::{UiIcon, icon};
use crate::theme::{self, colors};

/// Cột Danh sách Hội thoại & Danh bạ (`316px`) chuẩn Zalo PC.
pub fn view_sidebar(app: &DepLaoApp) -> Element<'_, Message> {
    let mut search_pill_row = row![
        icon(UiIcon::Search, 15.0, colors::TEXT_MUTED),
        text_input("Tìm kiếm", &app.search_query)
            .id(SEARCH_INPUT_ID)
            .on_input(Message::SearchChanged)
            .padding([6, 6])
            .size(13)
            .style(theme::borderless_search_input_style)
            .width(Fill),
    ]
    .spacing(4)
    .padding([0, 10])
    .align_y(Alignment::Center);

    if !app.search_query.is_empty() {
        search_pill_row = search_pill_row.push(
            button(icon(UiIcon::Close, 13.0, colors::TEXT_MUTED))
                .padding(4)
                .style(theme::ghost_action_button)
                .on_press(Message::ClearSearch),
        );
    }

    let search_pill = container(search_pill_row)
        .width(Fill)
        .height(34)
        .align_y(Alignment::Center)
        .style(theme::search_pill_container);

    let top_search_header = container(
        row![
            search_pill,
            button(
                container(icon(UiIcon::UserPlus, 18.0, colors::TEXT_PRIMARY))
                    .width(Fill)
                    .height(Fill)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center),
            )
            .width(34)
            .height(34)
            .padding(0)
            .style(theme::icon_action_button(
                app.primary_nav == PrimaryNav::Contacts
            ))
            .on_press(Message::SetPrimaryNav(PrimaryNav::Contacts)),
            button(
                container(icon(UiIcon::UsersPlus, 18.0, colors::TEXT_PRIMARY))
                    .width(Fill)
                    .height(Fill)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center),
            )
            .width(34)
            .height(34)
            .padding(0)
            .style(theme::icon_action_button(false))
            .on_press(Message::OpenCreateGroupModal),
        ]
        .spacing(6)
        .padding([0, 12])
        .height(Fill)
        .align_y(Alignment::Center),
    )
    .width(Fill)
    .height(60);

    let body: Element<'_, Message> = match app.primary_nav {
        PrimaryNav::Messages => view_messages_list_panel(app),
        PrimaryNav::Contacts => view_contacts_directory_panel(app),
    };

    container(column![top_search_header, body].width(Fill).height(Fill))
        .width(340)
        .height(Fill)
        .style(theme::sidebar_container)
        .into()
}

fn view_messages_list_panel(app: &DepLaoApp) -> Element<'_, Message> {
    let is_all = app.sidebar_filter == SidebarFilter::All;
    let is_unread = app.sidebar_filter == SidebarFilter::Unread;
    let is_groups = app.sidebar_filter == SidebarFilter::Groups;
    let is_pinned = app.sidebar_filter == SidebarFilter::Pinned;

    let mut filter_row = row![
        underline_filter_tab("Tất cả", is_all, Message::SetSidebarFilter(SidebarFilter::All)),
        underline_filter_tab(
            "Chưa đọc",
            is_unread,
            Message::SetSidebarFilter(SidebarFilter::Unread),
        ),
    ]
    .spacing(14)
    .align_y(Alignment::End);

    if is_pinned {
        filter_row = filter_row.push(underline_filter_tab(
            "Đã ghim",
            true,
            Message::SetSidebarFilter(SidebarFilter::All),
        ));
    }

    filter_row = filter_row
        .push(Space::new().width(Fill))
        .push(
            button(
                text(if is_groups {
                    "Phân loại: Nhóm ✕"
                } else {
                    "Phân loại: Nhóm"
                })
                .size(12),
            )
            .padding([4, 8])
            .style(theme::tab_pill_button(is_groups))
            .on_press(Message::SetSidebarFilter(if is_groups {
                SidebarFilter::All
            } else {
                SidebarFilter::Groups
            })),
        );

    let filter_bar = column![
        container(filter_row).padding([0, 14]).width(Fill),
        rule::horizontal(1),
    ];

    let hide_untouched_contacts = app.backend_mode == BackendMode::ZaloWebLive
        && app.sidebar_filter == SidebarFilter::All
        && app.search_query.trim().is_empty()
        && app
            .threads
            .iter()
            .any(|t| t.id != "dm-my-cloud" && (t.last_timestamp_ms > 0 || t.is_pinned));

    let filtered: Vec<&ThreadSummary> = app
        .threads
        .iter()
        .filter(|t| match app.sidebar_filter {
            SidebarFilter::All => !(hide_untouched_contacts
                && !t.kind.is_group()
                && t.id != "dm-my-cloud"
                && !t.is_pinned
                && t.unread_count == 0
                && t.last_timestamp_ms == 0
                && app.active_thread_id.as_deref() != Some(t.id.as_str())),
            SidebarFilter::Unread => t.unread_count > 0,
            SidebarFilter::Groups => t.kind.is_group(),
            SidebarFilter::Pinned => t.is_pinned,
        })
        .filter(|t| {
            matches_vietnamese_query(&t.name, &app.search_query)
                || matches_vietnamese_query(&t.last_message_preview, &app.search_query)
        })
        .collect();

    let list_el: Element<'_, Message> = if filtered.is_empty() {
        container(
            column![
                icon(UiIcon::Search, 26.0, colors::TEXT_MUTED),
                text("Không tìm thấy cuộc trò chuyện phù hợp")
                    .size(13)
                    .color(colors::TEXT_SECONDARY),
            ]
            .spacing(8)
            .align_x(Alignment::Center),
        )
        .padding([40, 20])
        .width(Fill)
        .align_x(Alignment::Center)
        .into()
    } else {
        let rows = filtered
            .into_iter()
            .map(|thread| view_conversation_row(app, thread));
        scrollable(column(rows).spacing(0).width(Fill))
            .height(Fill)
            .into()
    };

    column![filter_bar, list_el].width(Fill).height(Fill).into()
}

fn underline_filter_tab(
    label: &str,
    is_active: bool,
    on_press: Message,
) -> Element<'_, Message> {
    column![
        button(text(label).size(12.5))
            .padding([5, 2])
            .style(theme::underline_tab_button(is_active))
            .on_press(on_press),
        container(Space::new().width(44).height(2)).style(theme::underline_indicator(is_active)),
    ]
    .align_x(Alignment::Center)
    .into()
}

fn view_conversation_row<'a>(
    app: &'a DepLaoApp,
    thread: &'a ThreadSummary,
) -> Element<'a, Message> {
    let is_selected = app.active_thread_id.as_deref() == Some(thread.id.as_str());
    let has_unread = thread.unread_count > 0;
    let avatar = view_thread_avatar(
        thread,
        46.0,
        if is_selected {
            colors::BG_SELECTED
        } else {
            colors::BG_SIDEBAR
        },
    );

    let title_str = truncate_chars(&thread.name, 26);
    let mut top_meta_row = row![].spacing(4).align_y(Alignment::Center);
    if thread.is_muted {
        top_meta_row = top_meta_row.push(icon(UiIcon::Bell, 11.5, colors::TEXT_MUTED));
    }
    if thread.is_pinned {
        top_meta_row = top_meta_row.push(icon(UiIcon::Pin, 11.5, colors::TEXT_MUTED));
    }
    top_meta_row = top_meta_row.push(
        text(&thread.last_time_label)
            .size(11)
            .wrapping(text::Wrapping::None)
            .color(if has_unread {
                colors::TEXT_SECONDARY
            } else {
                colors::TEXT_MUTED
            }),
    );

    let top_line = row![
        text(title_str)
            .size(13.2)
            .wrapping(text::Wrapping::None)
            .color(colors::TEXT_PRIMARY)
            .width(Fill),
        top_meta_row,
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let preview_el: Element<'a, Message> = if !thread.typing_users.is_empty() {
        text(format!(
            "{} đang soạn tin...",
            truncate_chars(&thread.typing_users.join(", "), 20)
        ))
        .size(12)
        .wrapping(text::Wrapping::None)
        .color(colors::ACCENT_LIGHT)
        .width(Fill)
        .into()
    } else {
        let snippet = truncate_chars(&thread.last_message_preview, 26);
        text(snippet)
            .size(12)
            .wrapping(text::Wrapping::None)
            .color(if has_unread {
                colors::TEXT_PRIMARY
            } else {
                colors::TEXT_SECONDARY
            })
            .width(Fill)
            .into()
    };

    let mut bottom_line = row![preview_el].spacing(6).align_y(Alignment::Center);
    if has_unread {
        let count_str = if thread.unread_count > 99 {
            "99+".to_string()
        } else {
            thread.unread_count.to_string()
        };
        bottom_line = bottom_line.push(
            container(text(count_str).size(11).color(Color::WHITE))
                .padding([1, 6])
                .style(theme::unread_badge_container),
        );
    }

    button(
        row![
            avatar,
            column![top_line, bottom_line].spacing(5).width(Fill),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .width(Fill)
    .padding([11, 14])
    .style(theme::thread_item_button(is_selected))
    .on_press(Message::SelectThread(thread.id.clone()))
    .into()
}

fn view_contacts_directory_panel(app: &DepLaoApp) -> Element<'_, Message> {
    let direct_threads: Vec<&ThreadSummary> = app
        .threads
        .iter()
        .filter(|t| !t.kind.is_group() && t.id != "dm-my-cloud")
        .filter(|t| matches_vietnamese_query(&t.name, &app.search_query))
        .collect();

    let group_threads: Vec<&ThreadSummary> = app
        .threads
        .iter()
        .filter(|t| t.kind.is_group())
        .filter(|t| matches_vietnamese_query(&t.name, &app.search_query))
        .collect();

    let mut content_col = column![
        rule::horizontal(1),
        container(
            column![
                row![
                    icon(UiIcon::Contacts, 18.0, colors::ACCENT_LIGHT),
                    text(format!("Danh sách bạn bè ({})", direct_threads.len()))
                        .size(13)
                        .color(colors::TEXT_PRIMARY),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            ]
        )
        .padding([12, 14]),
    ]
    .spacing(0)
    .width(Fill);

    for dm in direct_threads {
        let status_label = match &dm.kind {
            ThreadKind::Direct {
                is_online: true, ..
            } => "Đang hoạt động",
            ThreadKind::Direct {
                last_seen_label, ..
            } => last_seen_label.as_str(),
            _ => "",
        };

        content_col = content_col.push(
            button(
                row![
                    view_thread_avatar(dm, 40.0, colors::BG_SIDEBAR),
                    column![
                        text(&dm.name).size(13.5).color(colors::TEXT_PRIMARY),
                        text(status_label).size(11.5).color(colors::TEXT_SECONDARY),
                    ]
                    .spacing(2)
                    .width(Fill),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .width(Fill)
            .padding([9, 14])
            .style(theme::thread_item_button(
                app.active_thread_id.as_deref() == Some(dm.id.as_str()),
            ))
            .on_press(Message::SelectThread(dm.id.clone())),
        );
    }

    content_col = content_col.push(rule::horizontal(1)).push(
        container(
            row![
                icon(UiIcon::UsersPlus, 18.0, colors::ACCENT_LIGHT),
                text(format!(
                    "Nhóm và cộng đồng ({})",
                    group_threads.len()
                ))
                .size(13)
                .color(colors::TEXT_PRIMARY),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .padding([12, 14]),
    );

    for grp in group_threads {
        let member_count = match &grp.kind {
            ThreadKind::Group { members, .. } => members.len(),
            _ => 0,
        };
        content_col = content_col.push(
            button(
                row![
                    view_thread_avatar(grp, 40.0, colors::BG_SIDEBAR),
                    column![
                        text(truncate_chars(&grp.name, 26))
                            .size(13.5)
                            .color(colors::TEXT_PRIMARY),
                        text(format!("{member_count} thành viên"))
                            .size(11.5)
                            .color(colors::TEXT_SECONDARY),
                    ]
                    .spacing(2)
                    .width(Fill),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .width(Fill)
            .padding([9, 14])
            .style(theme::thread_item_button(
                app.active_thread_id.as_deref() == Some(grp.id.as_str()),
            ))
            .on_press(Message::SelectThread(grp.id.clone())),
        );
    }

    scrollable(content_col).height(Fill).into()
}

/// Vẽ Avatar chuẩn Zalo: Cloud SVG xanh cho `Cloud của tôi`, chấm xanh online cho hội thoại 1-1.
pub fn view_thread_avatar<'a>(
    thread: &'a ThreadSummary,
    size_px: f32,
    ring_bg: Color,
) -> Element<'a, Message> {
    let radius = size_px * 0.5;
    if thread.id == "dm-my-cloud" {
        return container(icon(UiIcon::Cloud, size_px * 0.5, Color::WHITE))
            .width(size_px)
            .height(size_px)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(theme::avatar_circle(0x0EA5E9, radius))
            .into();
    }

    let base_circle = container(
        text(thread.initials())
            .size((size_px * 0.31).max(11.0))
            .color(Color::WHITE),
    )
    .width(size_px)
    .height(size_px)
    .align_x(Alignment::Center)
    .align_y(Alignment::Center)
    .style(theme::avatar_circle(thread.avatar_color, radius));

    let is_direct_online = matches!(
        thread.kind,
        ThreadKind::Direct {
            is_online: true,
            ..
        }
    );

    if is_direct_online {
        stack![
            base_circle,
            container(
                row![
                    Space::new().width(Fill),
                    container(Space::new().width(8).height(8))
                        .width(12)
                        .height(12)
                        .style(theme::online_dot_container(ring_bg)),
                ]
                .width(size_px),
            )
            .width(size_px)
            .height(size_px)
            .align_y(Alignment::End),
        ]
        .width(size_px)
        .height(size_px)
        .into()
    } else {
        base_circle.into()
    }
}

pub fn truncate_chars(input: &str, max_chars: usize) -> String {
    let clean = input.replace('\n', " ");
    if clean.chars().count() > max_chars {
        let head: String = clean.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{head}…")
    } else {
        clean
    }
}
