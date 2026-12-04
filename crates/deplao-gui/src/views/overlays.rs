use deplao_core::{GroupRole, MessageContent, PhotoAttachment, ThreadKind, ThreadSummary};
use iced::widget::{Space, button, checkbox, column, container, image, row, rule, scrollable, text, text_input};
use iced::{Alignment, ContentFit, Element, Fill};

use crate::app::{DepLaoApp, DrawerTab, Message};
use crate::theme::{self, colors};

/// Cột thứ 3 bên phải (Lazy Drawer): Thông tin cuộc trò chuyện, Quản lý thành viên Nhóm, Phân quyền & Kho Ảnh/File.
pub fn view_group_drawer(app: &DepLaoApp) -> Element<'_, Message> {
    let Some(thread) = app.active_thread() else {
        return Space::new().into();
    };

    let header = row![
        text("Thông tin hội thoại").size(14.5).width(Fill),
        button(text("✕").size(12))
            .padding([3, 8])
            .style(theme::ghost_action_button)
            .on_press(Message::ToggleGroupDrawer),
    ]
    .align_y(Alignment::Center);

    let summary_card = container(
        column![
            container(text(thread.initials()).size(16))
                .width(52)
                .height(52)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(theme::avatar_circle(thread.avatar_color, 26.0)),
            text(&thread.name).size(14.5),
            match &thread.kind {
                ThreadKind::Group {
                    topic: Some(topic_str),
                    ..
                } => text(topic_str).size(11.5).color(colors::TEXT_SECONDARY),
                ThreadKind::Group { topic: None, .. } => {
                    text("Nhóm trò chuyện").size(11.5).color(colors::TEXT_MUTED)
                }
                ThreadKind::Direct {
                    last_seen_label, ..
                } => text(last_seen_label).size(11.5).color(colors::TEXT_SECONDARY),
            },
        ]
        .spacing(6)
        .align_x(Alignment::Center)
        .width(Fill),
    )
    .padding(12)
    .width(Fill)
    .style(theme::card_container);

    let tab_bar = row![
        button(text("Thành viên").size(11.5))
            .padding([5, 9])
            .style(theme::tab_pill_button(
                app.drawer_tab == DrawerTab::Members
            ))
            .on_press(Message::SetDrawerTab(DrawerTab::Members)),
        button(text("Ảnh & Tệp").size(11.5))
            .padding([5, 9])
            .style(theme::tab_pill_button(app.drawer_tab == DrawerTab::Media))
            .on_press(Message::SetDrawerTab(DrawerTab::Media)),
        button(text("Tin ghim").size(11.5))
            .padding([5, 9])
            .style(theme::tab_pill_button(app.drawer_tab == DrawerTab::Pins))
            .on_press(Message::SetDrawerTab(DrawerTab::Pins)),
    ]
    .spacing(5);

    let tab_body: Element<'_, Message> = match app.drawer_tab {
        DrawerTab::Members => view_members_tab(app, thread),
        DrawerTab::Media => view_shared_media_tab(app),
        DrawerTab::Pins => view_pins_tab(thread),
    };

    container(
        column![header, summary_card, tab_bar, rule::horizontal(1), tab_body]
            .spacing(10)
            .padding(12),
    )
    .width(305)
    .height(Fill)
    .style(theme::drawer_container)
    .into()
}

fn view_members_tab<'a>(app: &'a DepLaoApp, thread: &'a ThreadSummary) -> Element<'a, Message> {
    match &thread.kind {
        ThreadKind::Direct { peer_id, .. } => container(
            column![
                text("Trò chuyện cá nhân 1-1").size(13),
                text(format!("Mã định danh: {peer_id}"))
                    .size(11.5)
                    .color(colors::TEXT_MUTED),
                button(text("+ Tạo nhóm với người này").size(12))
                    .padding([6, 12])
                    .style(theme::primary_button)
                    .on_press(Message::OpenCreateGroupModal),
            ]
            .spacing(8),
        )
        .padding(10)
        .width(Fill)
        .style(theme::card_container)
        .into(),

        ThreadKind::Group {
            members, my_role, ..
        } => {
            let can_manage = my_role.can_manage_members();
            let mut col = column![].spacing(8);

            if can_manage {
                col = col.push(
                    row![
                        text_input("Tên hoặc UID thành viên mới...", &app.new_member_input)
                            .on_input(Message::NewMemberInputChanged)
                            .padding([6, 9])
                            .size(12)
                            .style(theme::search_input_style)
                            .width(Fill),
                        button(text("+ Thêm").size(11.5))
                            .padding([6, 10])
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

                let mut m_col = column![
                    row![
                        text(&m.display_name).size(12.5).width(Fill),
                        text(if m.is_online { "🟢" } else { "⚪" }).size(9),
                    ]
                    .align_y(Alignment::Center),
                    text(m.role.badge_vi())
                        .size(11)
                        .color(colors::TEXT_SECONDARY),
                ]
                .spacing(3);

                if can_manage && !is_me && m.role != GroupRole::Owner {
                    let toggle_role = if m.role == GroupRole::Deputy {
                        (GroupRole::Member, "⬇ Gỡ Phó nhóm")
                    } else {
                        (GroupRole::Deputy, "🛡 Bổ nhiệm Phó nhóm")
                    };

                    let mut mgr_row = row![].spacing(5);
                    if *my_role == GroupRole::Owner {
                        mgr_row = mgr_row.push(
                            button(text(toggle_role.1).size(10.5))
                                .padding([3, 7])
                                .style(theme::subtle_button)
                                .on_press(Message::SetGroupRole {
                                    thread_id: thread.id.clone(),
                                    member_id: m.id.clone(),
                                    role: toggle_role.0,
                                }),
                        );
                    }
                    mgr_row = mgr_row.push(
                        button(text("Mời ra").size(10.5))
                            .padding([3, 7])
                            .style(theme::danger_button)
                            .on_press(Message::RemoveGroupMember {
                                thread_id: thread.id.clone(),
                                member_id: m.id.clone(),
                            }),
                    );
                    m_col = m_col.push(mgr_row);
                }

                container(m_col)
                    .padding(8)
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
    let mut items: Vec<Element<'_, Message>> = Vec::new();

    for msg in app.messages.iter().rev() {
        match &msg.content {
            MessageContent::Photos { photos, .. } => {
                for p in photos {
                    items.push(
                        button(
                            row![
                                text("🖼").size(14),
                                column![
                                    text(&p.title).size(12),
                                    text(format!("{}×{} • {}", p.width, p.height, msg.time_label))
                                        .size(10.5)
                                        .color(colors::TEXT_MUTED),
                                ]
                                .width(Fill),
                            ]
                            .spacing(8)
                            .align_y(Alignment::Center),
                        )
                        .width(Fill)
                        .padding(8)
                        .style(theme::subtle_button)
                        .on_press(Message::OpenPhotoLightbox(p.clone()))
                        .into(),
                    );
                }
            }
            MessageContent::File(f) => {
                items.push(
                    container(
                        row![
                            text("📎").size(14),
                            column![
                                text(&f.file_name).size(12),
                                text(format!("{} • {}", f.formatted_size(), msg.sender_name))
                                    .size(10.5)
                                    .color(colors::TEXT_MUTED),
                            ]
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

    if items.is_empty() {
        container(
            text("Chưa có ảnh hoặc tệp chung trong cửa sổ tin nhắn hiện tại")
                .size(12)
                .color(colors::TEXT_MUTED),
        )
        .padding(12)
        .into()
    } else {
        scrollable(column(items).spacing(6)).height(Fill).into()
    }
}

fn view_pins_tab(thread: &ThreadSummary) -> Element<'_, Message> {
    if thread.pinned_messages.is_empty() {
        return container(
            text("Chưa có tin nhắn ghim nào")
                .size(12)
                .color(colors::TEXT_MUTED),
        )
        .padding(12)
        .into();
    }

    let cards = thread.pinned_messages.iter().map(|pin| {
        container(
            column![
                text(format!("📌 {}", pin.sender_name))
                    .size(12)
                    .color(colors::ACCENT_HOVER),
                text(&pin.preview).size(12.5),
                row![
                    text(format!("Ghim bởi {}", pin.pinned_by))
                        .size(10.5)
                        .color(colors::TEXT_MUTED)
                        .width(Fill),
                    button(text("Bỏ ghim").size(10.5))
                        .padding([2, 7])
                        .style(theme::subtle_button)
                        .on_press(Message::UnpinMessage {
                            thread_id: thread.id.clone(),
                            msg_id: pin.msg_id.clone(),
                        }),
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(4),
        )
        .padding(9)
        .width(Fill)
        .style(theme::card_container)
        .into()
    });

    scrollable(column(cards).spacing(6)).height(Fill).into()
}

/// Hộp thoại Tạo Nhóm Mới (Create Group Modal).
pub fn view_create_group_modal(app: &DepLaoApp) -> Element<'_, Message> {
    let candidates = [
        "Đỗ Minh Quân",
        "Nguyễn Thị Minh Ánh",
        "Đặng Quốc Bảo",
        "Lê Thuỳ Dương",
        "Phạm Hoàng Khôi",
    ];

    let member_checks = candidates.into_iter().map(|person| {
        let checked = app
            .create_group_selected_members
            .iter()
            .any(|s| s == person);
        checkbox(checked)
            .label(person)
            .size(15)
            .text_size(13)
            .on_toggle(move |_| Message::ToggleCreateGroupCandidate(person.to_string()))
            .into()
    });

    let modal_card = container(
        column![
            row![
                text("👥 Tạo Nhóm Trò Chuyện Mới").size(16).width(Fill),
                button(text("✕").size(12))
                    .padding([3, 8])
                    .style(theme::ghost_action_button)
                    .on_press(Message::CloseModals),
            ]
            .align_y(Alignment::Center),
            text_input(
                "Nhập tên nhóm (ví dụ: Team Rust Backend)...",
                &app.create_group_name_input
            )
            .on_input(Message::CreateGroupNameChanged)
            .padding([8, 11])
            .size(13.5)
            .style(theme::search_input_style),
            text("Chọn thành viên tham gia:")
                .size(12.5)
                .color(colors::TEXT_SECONDARY),
            column(member_checks).spacing(7),
            row![
                Space::new().width(Fill),
                button(text("Hủy").size(12.5))
                    .padding([7, 14])
                    .style(theme::subtle_button)
                    .on_press(Message::CloseModals),
                button(text("Tạo nhóm ngay").size(12.5))
                    .padding([7, 16])
                    .style(theme::primary_button)
                    .on_press(Message::ConfirmCreateGroup),
            ]
            .spacing(8),
        ]
        .spacing(12)
        .padding(22),
    )
    .width(420)
    .style(theme::elevated_card_container);

    container(
        column![
            Space::new().height(Fill),
            row![Space::new().width(Fill), modal_card, Space::new().width(Fill)],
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

/// Trình xem ảnh phóng to Lightbox ngay trong ứng dụng (`Esc` hoặc bấm nút để đóng).
pub fn view_photo_lightbox<'a>(
    app: &'a DepLaoApp,
    photo: &'a PhotoAttachment,
) -> Element<'a, Message> {
    let handle = app.resolve_photo_handle(photo);
    let viewer_card = container(
        column![
            row![
                column![
                    text(&photo.title).size(15),
                    text(format!("Kích thước gốc: {} × {} px", photo.width, photo.height))
                        .size(11.5)
                        .color(colors::TEXT_SECONDARY),
                ]
                .width(Fill),
                button(text("Đóng Lightbox (Esc) ✕").size(12.5))
                    .padding([6, 12])
                    .style(theme::primary_button)
                    .on_press(Message::CloseModals),
            ]
            .align_y(Alignment::Center),
            image(handle)
                .width(680)
                .height(430)
                .content_fit(ContentFit::Contain),
        ]
        .spacing(12)
        .padding(20),
    )
    .max_width(740)
    .style(theme::elevated_card_container);

    container(
        column![
            Space::new().height(Fill),
            row![Space::new().width(Fill), viewer_card, Space::new().width(Fill)],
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
