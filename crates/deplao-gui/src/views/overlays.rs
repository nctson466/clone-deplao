use deplao_core::{BackendMode, GroupRole, MessageContent, PhotoAttachment, ThreadKind, ThreadSummary};
use iced::widget::text::LineHeight;
use iced::widget::{
    Space, button, checkbox, column, container, image, row, rule, scrollable, stack, text,
    text_input,
};
use iced::{Alignment, Color, ContentFit, Element, Fill};

use crate::app::{DepLaoApp, DrawerTab, Message};
use crate::icons::{UiIcon, icon};
use crate::theme::{self, colors};
use crate::views::sidebar::{truncate_chars, view_thread_avatar};

/// Cột Thông tin hội thoại bên phải (`320px`) chuẩn Zalo PC.
pub fn view_group_drawer(app: &DepLaoApp) -> Element<'_, Message> {
    let Some(thread) = app.active_thread() else {
        return Space::new().into();
    };

    let header = container(
        row![
            Space::new().width(28),
            container(text("Thông tin hội thoại").size(15))
                .width(Fill)
                .align_x(Alignment::Center),
            button(
                container(icon(UiIcon::Close, 16.0, colors::TEXT_SECONDARY))
                    .width(Fill)
                    .height(Fill)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center),
            )
            .width(28)
            .height(28)
            .padding(0)
            .style(theme::ghost_action_button)
            .on_press(Message::ToggleGroupDrawer),
        ]
        .padding([0, 12])
        .height(Fill)
        .align_y(Alignment::Center),
    )
    .width(Fill)
    .height(60);

    // 4 nút thao tác nhanh hình tròn chuẩn Zalo PC
    let quick_actions = row![
        quick_circle_item(
            UiIcon::Bell,
            if thread.is_muted {
                "Bật thông báo"
            } else {
                "Tắt thông báo"
            },
            thread.is_muted,
            Message::ToggleMuteActiveThread,
        ),
        quick_circle_item(
            UiIcon::Pin,
            if thread.is_pinned {
                "Bỏ ghim"
            } else {
                "Ghim hội thoại"
            },
            thread.is_pinned,
            Message::TogglePinActiveThread,
        ),
        quick_circle_item(
            UiIcon::UsersPlus,
            if thread.kind.is_group() {
                "Thêm bạn"
            } else {
                "Tạo nhóm"
            },
            false,
            if thread.kind.is_group() {
                Message::SetDrawerTab(DrawerTab::Members)
            } else {
                Message::OpenCreateGroupModal
            },
        ),
        quick_circle_item(
            if thread.kind.is_group() {
                UiIcon::Shield
            } else {
                UiIcon::BookmarkCheck
            },
            if thread.kind.is_group() {
                "Quản lý nhóm"
            } else {
                "Bảng ghim"
            },
            false,
            Message::SetDrawerTab(if thread.kind.is_group() {
                DrawerTab::Members
            } else {
                DrawerTab::Pins
            }),
        ),
    ]
    .spacing(6)
    .width(Fill);

    let subtitle_str = match &thread.kind {
        ThreadKind::Group {
            topic: Some(topic_str),
            ..
        } => topic_str.as_str(),
        ThreadKind::Group { topic: None, .. } => "Nhóm trò chuyện",
        ThreadKind::Direct {
            last_seen_label, ..
        } => last_seen_label.as_str(),
    };

    let profile_block = container(
        column![
            view_thread_avatar(thread, 64.0, colors::BG_DRAWER),
            text(&thread.name).size(15.5).color(colors::TEXT_PRIMARY),
            text(truncate_chars(subtitle_str, 42))
                .size(12)
                .color(colors::TEXT_SECONDARY),
            Space::new().height(4),
            quick_actions,
        ]
        .spacing(6)
        .align_x(Alignment::Center)
        .width(Fill),
    )
    .padding([16, 12]);

    let tabs_bar = row![
        drawer_underline_tab(
            "Thành viên",
            app.drawer_tab == DrawerTab::Members,
            Message::SetDrawerTab(DrawerTab::Members),
        ),
        drawer_underline_tab(
            "Ảnh / File",
            app.drawer_tab == DrawerTab::Media,
            Message::SetDrawerTab(DrawerTab::Media),
        ),
        drawer_underline_tab(
            "Bảng ghim",
            app.drawer_tab == DrawerTab::Pins,
            Message::SetDrawerTab(DrawerTab::Pins),
        ),
    ]
    .width(Fill);

    let tab_body: Element<'_, Message> = match app.drawer_tab {
        DrawerTab::Members => view_members_tab(app, thread),
        DrawerTab::Media => view_shared_media_tab(app),
        DrawerTab::Pins => view_pins_tab(thread),
    };

    container(
        column![
            header,
            rule::horizontal(1),
            profile_block,
            rule::horizontal(1),
            tabs_bar,
            rule::horizontal(1),
            container(tab_body).padding(12).width(Fill).height(Fill),
        ]
        .width(Fill)
        .height(Fill),
    )
    .width(320)
    .height(Fill)
    .style(theme::drawer_container)
    .into()
}

fn quick_circle_item<'a>(
    kind: UiIcon,
    caption: &'a str,
    is_active: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let fg = if is_active {
        colors::ACCENT_LIGHT
    } else {
        colors::TEXT_PRIMARY
    };
    column![
        button(
            container(icon(kind, 17.5, fg))
                .width(Fill)
                .height(Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center),
        )
        .width(38)
        .height(38)
        .padding(0)
        .style(theme::circle_quick_action_button(is_active))
        .on_press(on_press),
        text(caption)
            .size(11)
            .color(colors::TEXT_SECONDARY)
            .align_x(Alignment::Center)
            .line_height(LineHeight::Relative(1.25)),
    ]
    .spacing(5)
    .width(Fill)
    .align_x(Alignment::Center)
    .into()
}

fn drawer_underline_tab(
    label: &str,
    is_active: bool,
    on_press: Message,
) -> Element<'_, Message> {
    column![
        button(
            container(text(label).size(12.5))
                .width(Fill)
                .align_x(Alignment::Center),
        )
        .width(Fill)
        .padding([8, 0])
        .style(theme::underline_tab_button(is_active))
        .on_press(on_press),
        container(Space::new().height(2))
            .width(Fill)
            .style(theme::underline_indicator(is_active)),
    ]
    .width(Fill)
    .into()
}

fn view_members_tab<'a>(app: &'a DepLaoApp, thread: &'a ThreadSummary) -> Element<'a, Message> {
    match &thread.kind {
        ThreadKind::Direct { .. } => container(
            column![
                text("Trò chuyện cá nhân")
                    .size(13.5)
                    .color(colors::TEXT_PRIMARY),
                text("Bạn có thể tạo nhóm trò chuyện chung với người này bất cứ lúc nào.")
                    .size(12)
                    .color(colors::TEXT_SECONDARY)
                    .line_height(LineHeight::Relative(1.4)),
                button(
                    row![
                        icon(UiIcon::UsersPlus, 15.0, Color::WHITE),
                        text("Tạo nhóm trò chuyện").size(12.5),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([7, 14])
                .style(theme::primary_button)
                .on_press(Message::OpenCreateGroupModal),
            ]
            .spacing(10),
        )
        .padding(12)
        .width(Fill)
        .style(theme::card_container)
        .into(),

        ThreadKind::Group {
            members, my_role, ..
        } => {
            let can_manage = my_role.can_manage_members();
            let mut col = column![
                text(format!("Danh sách thành viên ({})", members.len()))
                    .size(12.5)
                    .color(colors::TEXT_SECONDARY),
            ]
            .spacing(8);

            if can_manage {
                col = col.push(
                    row![
                        text_input("Thêm thành viên vào nhóm...", &app.new_member_input)
                            .on_input(Message::NewMemberInputChanged)
                            .padding([7, 10])
                            .size(12.5)
                            .style(theme::search_input_style)
                            .width(Fill),
                        button(text("Thêm").size(12))
                            .padding([7, 12])
                            .style(theme::primary_button)
                            .on_press(Message::AddMemberToActiveGroup),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                );
            }

            let member_cards = members.iter().map(|m| {
                let is_me = m.id == "u-self"
                    || app
                        .current_user
                        .as_ref()
                        .is_some_and(|me| me.id == m.id);

                let initials = member_initials(&m.display_name);
                let base_av = container(text(initials).size(11).color(Color::WHITE))
                    .width(36)
                    .height(36)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center)
                    .style(theme::avatar_circle(m.avatar_color, 18.0));

                let avatar_el: Element<'a, Message> = if m.is_online {
                    stack![
                        base_av,
                        container(
                            row![
                                Space::new().width(Fill),
                                container(Space::new().width(7).height(7))
                                    .width(10)
                                    .height(10)
                                    .style(theme::online_dot_container(colors::BG_SURFACE)),
                            ]
                            .width(36),
                        )
                        .width(36)
                        .height(36)
                        .align_y(Alignment::End),
                    ]
                    .width(36)
                    .height(36)
                    .into()
                } else {
                    base_av.into()
                };

                let mut role_row = row![].spacing(4).align_y(Alignment::Center);
                match m.role {
                    GroupRole::Owner => {
                        role_row = role_row.push(icon(UiIcon::Crown, 12.0, colors::WARNING));
                    }
                    GroupRole::Deputy => {
                        role_row = role_row.push(icon(UiIcon::Shield, 12.0, colors::ACCENT_LIGHT));
                    }
                    GroupRole::Member => {}
                }
                role_row = role_row.push(
                    text(m.role.badge_vi())
                        .size(11.5)
                        .color(colors::TEXT_SECONDARY),
                );

                let mut item_col = column![
                    row![
                        avatar_el,
                        column![
                            text(&m.display_name).size(13).color(colors::TEXT_PRIMARY),
                            role_row,
                        ]
                        .spacing(2)
                        .width(Fill),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                ]
                .spacing(6);

                if can_manage && !is_me && m.role != GroupRole::Owner {
                    let toggle_role = if m.role == GroupRole::Deputy {
                        (GroupRole::Member, "Gỡ Phó nhóm")
                    } else {
                        (GroupRole::Deputy, "Phó nhóm")
                    };

                    let mut mgr_row = row![Space::new().width(46)].spacing(6);
                    if *my_role == GroupRole::Owner {
                        mgr_row = mgr_row.push(
                            button(text(toggle_role.1).size(11))
                                .padding([3, 8])
                                .style(theme::subtle_button)
                                .on_press(Message::SetGroupRole {
                                    thread_id: thread.id.clone(),
                                    member_id: m.id.clone(),
                                    role: toggle_role.0,
                                }),
                        );
                    }
                    mgr_row = mgr_row.push(
                        button(text("Mời ra").size(11))
                            .padding([3, 8])
                            .style(theme::danger_button)
                            .on_press(Message::RemoveGroupMember {
                                thread_id: thread.id.clone(),
                                member_id: m.id.clone(),
                            }),
                    );
                    item_col = item_col.push(mgr_row);
                }

                container(item_col)
                    .padding([8, 10])
                    .width(Fill)
                    .style(theme::card_container)
                    .into()
            });

            col = col.push(scrollable(column(member_cards).spacing(6)).height(Fill));
            col.height(Fill).into()
        }
    }
}

fn view_shared_media_tab(app: &DepLaoApp) -> Element<'_, Message> {
    let mut photos_vec: Vec<PhotoAttachment> = Vec::new();
    let mut file_items: Vec<Element<'_, Message>> = Vec::new();

    for msg in app.messages.iter().rev() {
        match &msg.content {
            MessageContent::Photos { photos, .. } => {
                for p in photos {
                    if !p.png_bytes.is_empty() {
                        photos_vec.push(p.clone());
                    }
                }
            }
            MessageContent::File(f) => {
                file_items.push(
                    container(
                        row![
                            container(
                                text(f.extension.to_ascii_uppercase())
                                    .size(10)
                                    .color(Color::WHITE),
                            )
                            .width(34)
                            .height(34)
                            .align_x(Alignment::Center)
                            .align_y(Alignment::Center)
                            .style(theme::file_badge_container(&f.extension)),
                            column![
                                text(truncate_chars(&f.file_name, 26)).size(12.5),
                                text(format!("{} • {}", f.formatted_size(), msg.time_label))
                                    .size(11)
                                    .color(colors::TEXT_MUTED),
                            ]
                            .spacing(2)
                            .width(Fill),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    )
                    .padding(8)
                    .width(Fill)
                    .style(theme::card_container)
                    .into(),
                );
            }
            _ => {}
        }
    }

    if photos_vec.is_empty() && file_items.is_empty() {
        return container(
            text("Chưa có ảnh hoặc tệp được chia sẻ gần đây")
                .size(12.5)
                .color(colors::TEXT_MUTED),
        )
        .padding(12)
        .into();
    }

    let mut content = column![].spacing(10);

    if !photos_vec.is_empty() {
        content = content.push(
            text(format!("Ảnh / Video ({})", photos_vec.len()))
                .size(12.5)
                .color(colors::TEXT_SECONDARY),
        );

        let mut grid_col = column![].spacing(6);
        for pair in photos_vec.chunks(2) {
            let mut r = row![].spacing(6);
            for p in pair {
                let handle = app.resolve_photo_handle(p);
                let p_clone = p.clone();
                r = r.push(
                    button(
                        image(handle)
                            .width(136)
                            .height(88)
                            .content_fit(ContentFit::Cover),
                    )
                    .padding(2)
                    .style(theme::photo_card_button)
                    .on_press(Message::OpenPhotoLightbox(p_clone)),
                );
            }
            grid_col = grid_col.push(r);
        }
        content = content.push(grid_col);
    }

    if !file_items.is_empty() {
        content = content.push(
            text(format!("File ({})", file_items.len()))
                .size(12.5)
                .color(colors::TEXT_SECONDARY),
        );
        content = content.push(column(file_items).spacing(6));
    }

    scrollable(content).height(Fill).into()
}

fn view_pins_tab(thread: &ThreadSummary) -> Element<'_, Message> {
    if thread.pinned_messages.is_empty() {
        return container(
            text("Chưa có tin nhắn ghim nào trong cuộc trò chuyện")
                .size(12.5)
                .color(colors::TEXT_MUTED),
        )
        .padding(12)
        .into();
    }

    let cards = thread.pinned_messages.iter().map(|pin| {
        container(
            column![
                row![
                    icon(UiIcon::Pin, 13.0, colors::ACCENT_LIGHT),
                    text(&pin.sender_name).size(12.5).color(colors::ACCENT_LIGHT),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
                text(&pin.preview)
                    .size(12.5)
                    .line_height(LineHeight::Relative(1.35)),
                row![
                    text(format!("Ghim bởi {}", pin.pinned_by))
                        .size(11)
                        .color(colors::TEXT_MUTED)
                        .width(Fill),
                    button(text("Bỏ ghim").size(11))
                        .padding([3, 8])
                        .style(theme::subtle_button)
                        .on_press(Message::UnpinMessage {
                            thread_id: thread.id.clone(),
                            msg_id: pin.msg_id.clone(),
                        }),
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(5),
        )
        .padding(10)
        .width(Fill)
        .style(theme::card_container)
        .into()
    });

    scrollable(column(cards).spacing(8)).height(Fill).into()
}

/// Hộp thoại Tạo Nhóm chuẩn Zalo PC (ưu tiên danh bạ thật của tài khoản đang đăng nhập).
pub fn view_create_group_modal(app: &DepLaoApp) -> Element<'_, Message> {
    let mut dynamic_candidates: Vec<(String, u32)> = app
        .threads
        .iter()
        .filter(|t| !t.kind.is_group() && t.id != "dm-my-cloud")
        .take(40)
        .map(|t| (t.name.clone(), t.avatar_color))
        .collect();

    if dynamic_candidates.is_empty() && app.backend_mode == BackendMode::MockDemo {
        dynamic_candidates = vec![
            ("Đỗ Minh Quân".into(), 0x10B981),
            ("Nguyễn Thị Minh Ánh".into(), 0xEC4899),
            ("Đặng Quốc Bảo".into(), 0xF59E0B),
            ("Lê Thuỳ Dương".into(), 0x8B5CF6),
            ("Phạm Hoàng Khôi".into(), 0x14B8A6),
        ];
    }

    let member_rows = dynamic_candidates.into_iter().map(|(person, rgb)| {
        let checked = app
            .create_group_selected_members
            .iter()
            .any(|s| s == &person);
        let initials = member_initials(&person);
        let toggle_name = person.clone();
        container(
            row![
                checkbox(checked)
                    .size(16)
                    .on_toggle(move |_| Message::ToggleCreateGroupCandidate(toggle_name.clone())),
                container(text(initials).size(11).color(Color::WHITE))
                    .width(32)
                    .height(32)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center)
                    .style(theme::avatar_circle(rgb, 16.0)),
                text(person).size(13.5).color(colors::TEXT_PRIMARY),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .padding([6, 8])
        .width(Fill)
        .style(theme::card_container)
        .into()
    });

    let modal_card = container(
        column![
            row![
                text("Tạo nhóm").size(17).width(Fill),
                button(icon(UiIcon::Close, 18.0, colors::TEXT_SECONDARY))
                    .width(30)
                    .height(30)
                    .padding(6)
                    .style(theme::ghost_action_button)
                    .on_press(Message::CloseModals),
            ]
            .align_y(Alignment::Center),
            rule::horizontal(1),
            column![
                text("Tên nhóm").size(12.5).color(colors::TEXT_SECONDARY),
                text_input("Nhập tên nhóm...", &app.create_group_name_input)
                    .on_input(Message::CreateGroupNameChanged)
                    .padding([9, 12])
                    .size(13.5)
                    .style(theme::search_input_style),
            ]
            .spacing(5),
            text(format!(
                "Chọn bạn bè vào nhóm ({} đã chọn)",
                app.create_group_selected_members.len()
            ))
            .size(12.5)
            .color(colors::TEXT_SECONDARY),
            scrollable(column(member_rows).spacing(6)).height(220),
            rule::horizontal(1),
            row![
                Space::new().width(Fill),
                button(text("Hủy").size(13))
                    .padding([8, 16])
                    .style(theme::subtle_button)
                    .on_press(Message::CloseModals),
                button(text("Tạo nhóm").size(13))
                    .padding([8, 18])
                    .style(theme::primary_button)
                    .on_press(Message::ConfirmCreateGroup),
            ]
            .spacing(8),
        ]
        .spacing(12)
        .padding(20),
    )
    .width(440)
    .style(theme::elevated_card_container);

    centered_backdrop(modal_card.into())
}

/// Hộp thoại Cài đặt & Tài khoản Zalo PC (mở từ thanh điều hướng bên trái).
pub fn view_settings_modal(app: &DepLaoApp) -> Element<'_, Message> {
    let user_name = app
        .current_user
        .as_ref()
        .map(|u| u.display_name.as_str())
        .unwrap_or("Người dùng Zalo");
    let user_status = app
        .current_user
        .as_ref()
        .map(|u| u.status_text.as_str())
        .unwrap_or("Đang hoạt động");

    let profile_row = container(
        row![
            container(
                text(member_initials(user_name))
                    .size(16)
                    .color(Color::WHITE),
            )
            .width(48)
            .height(48)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(theme::avatar_circle(0x0068FF, 24.0)),
            column![
                text(user_name).size(15).color(colors::TEXT_PRIMARY),
                text(user_status).size(12).color(colors::TEXT_SECONDARY),
            ]
            .spacing(2)
            .width(Fill),
            container(
                text(app.connection_status.label())
                    .size(11.5)
                    .color(colors::SUCCESS),
            )
            .padding([4, 10])
            .style(theme::system_pill_container),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding(12)
    .width(Fill)
    .style(theme::card_container);

    let mode_row = container(
        column![
            text("Chế độ tài khoản")
                .size(12.5)
                .color(colors::TEXT_SECONDARY),
            row![
                button(text("Tài khoản Zalo (QR)").size(12.5))
                    .padding([7, 14])
                    .style(if app.backend_mode == BackendMode::ZaloWebLive {
                        theme::primary_button
                    } else {
                        theme::subtle_button
                    })
                    .on_press(Message::SwitchBackendMode(BackendMode::ZaloWebLive)),
                button(text("Dữ liệu trải nghiệm mẫu").size(12.5))
                    .padding([7, 14])
                    .style(if app.backend_mode == BackendMode::MockDemo {
                        theme::primary_button
                    } else {
                        theme::subtle_button
                    })
                    .on_press(Message::SwitchBackendMode(BackendMode::MockDemo)),
            ]
            .spacing(8),
        ]
        .spacing(8),
    )
    .padding(12)
    .width(Fill)
    .style(theme::card_container);

    let security_row = container(
        row![
            column![
                text("Bảo vệ phiên đăng nhập")
                    .size(13)
                    .color(colors::TEXT_PRIMARY),
                text("Tự động tạm ngắt khi phát hiện mở trùng phiên trên trình duyệt khác")
                    .size(11.5)
                    .color(colors::TEXT_SECONDARY),
            ]
            .spacing(2)
            .width(Fill),
            button(text("Kiểm tra").size(12))
                .padding([6, 12])
                .style(theme::subtle_button)
                .on_press(Message::SimulateSessionConflict),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding(12)
    .width(Fill)
    .style(theme::card_container);

    let shortcuts_row = container(
        column![
            text("Phím tắt nhanh")
                .size(12.5)
                .color(colors::TEXT_SECONDARY),
            text("• Ctrl + K : Tìm nhanh bạn bè và nhóm")
                .size(12)
                .color(colors::TEXT_PRIMARY),
            text("• Ctrl + I : Mở / Đóng bảng Thông tin hội thoại")
                .size(12)
                .color(colors::TEXT_PRIMARY),
            text("• Enter : Gửi tin nhắn  •  Shift + Enter : Xuống dòng")
                .size(12)
                .color(colors::TEXT_PRIMARY),
        ]
        .spacing(4),
    )
    .padding(12)
    .width(Fill)
    .style(theme::card_container);

    let modal_card = container(
        column![
            row![
                icon(UiIcon::Settings, 18.0, colors::ACCENT_LIGHT),
                text("Cài đặt").size(17).width(Fill),
                button(icon(UiIcon::Close, 18.0, colors::TEXT_SECONDARY))
                    .width(30)
                    .height(30)
                    .padding(6)
                    .style(theme::ghost_action_button)
                    .on_press(Message::CloseModals),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            rule::horizontal(1),
            profile_row,
            mode_row,
            security_row,
            shortcuts_row,
            rule::horizontal(1),
            row![
                button(
                    row![
                        icon(UiIcon::LogOut, 15.0, color_fee2e2()),
                        text("Đăng xuất").size(12.5),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([8, 14])
                .style(theme::danger_button)
                .on_press(Message::LogoutRequested),
                Space::new().width(Fill),
                button(text("Đóng").size(13))
                    .padding([8, 18])
                    .style(theme::primary_button)
                    .on_press(Message::CloseModals),
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(12)
        .padding(20),
    )
    .width(460)
    .style(theme::elevated_card_container);

    centered_backdrop(modal_card.into())
}

/// Trình xem ảnh phóng to ngay trong cửa sổ Zalo PC (`Esc` hoặc bấm nút Đóng).
pub fn view_photo_lightbox<'a>(
    app: &'a DepLaoApp,
    photo: &'a PhotoAttachment,
) -> Element<'a, Message> {
    let handle = app.resolve_photo_handle(photo);
    let viewer_card = container(
        column![
            row![
                column![
                    text(&photo.title).size(15).color(colors::TEXT_PRIMARY),
                    text(format!("{} × {} px", photo.width, photo.height))
                        .size(11.5)
                        .color(colors::TEXT_SECONDARY),
                ]
                .spacing(2)
                .width(Fill),
                button(
                    row![
                        icon(UiIcon::Close, 16.0, Color::WHITE),
                        text("Đóng (Esc)").size(12.5),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([7, 14])
                .style(theme::subtle_button)
                .on_press(Message::CloseModals),
            ]
            .align_y(Alignment::Center),
            rule::horizontal(1),
            image(handle)
                .width(700)
                .height(440)
                .content_fit(ContentFit::Contain),
        ]
        .spacing(12)
        .padding(18),
    )
    .max_width(760)
    .style(theme::elevated_card_container);

    centered_backdrop(viewer_card.into())
}

fn centered_backdrop(card: Element<'_, Message>) -> Element<'_, Message> {
    container(
        column![
            Space::new().height(Fill),
            row![Space::new().width(Fill), card, Space::new().width(Fill)],
            Space::new().height(Fill),
        ]
        .width(Fill)
        .height(Fill),
    )
    .width(Fill)
    .height(Fill)
    .style(theme::backdrop_container)
    .into()
}

fn member_initials(name: &str) -> String {
    let clean = name.replace(" (Bạn)", "");
    let parts: Vec<char> = clean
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
        clean
            .chars()
            .filter(|c| c.is_alphanumeric())
            .take(2)
            .collect::<String>()
            .to_uppercase()
    }
}

fn color_fee2e2() -> Color {
    Color::from_rgb8(0xFE, 0xE2, 0xE2)
}
