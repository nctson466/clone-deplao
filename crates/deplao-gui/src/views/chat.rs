use deplao_core::text::matches_vietnamese_query;
use deplao_core::{
    BackendMode, ChatMessage, ConnectionStatus, DeliveryStatus, FileTransferState, GroupRole,
    MessageContent, PhotoAttachment, QuotedMessage, StickerItem, ThreadKind, ThreadSummary,
    ZaloReaction, builtin_sticker_packs,
};
use iced::widget::text::LineHeight;
use iced::widget::{
    Space, button, column, container, image, row, rule, scrollable, text, text_editor, text_input,
};
use iced::{Alignment, Color, ContentFit, Element, Fill};

use crate::app::{COMPOSER_ID, DepLaoApp, Message, composer_key_binding};
use crate::icons::{UiIcon, icon};
use crate::theme::{self, colors};
use crate::views::sidebar::{truncate_chars, view_thread_avatar};

pub fn view_chat_pane(app: &DepLaoApp) -> Element<'_, Message> {
    let active_thread = app.active_thread();

    let mut main_col = column![].width(Fill).height(Fill);

    // 1. Thanh cảnh báo khi tài khoản đăng nhập trên trình duyệt/thiết bị khác
    if app.connection_status == ConnectionStatus::SessionConflict {
        main_col = main_col.push(
            container(
                row![
                    icon(UiIcon::AlertTriangle, 18.0, colors::WARNING),
                    text("Tài khoản Zalo của bạn vừa đăng nhập trên một trình duyệt khác. Đã tạm dừng đồng bộ để bảo vệ phiên làm việc.")
                        .size(12.5)
                        .width(Fill),
                    button(text("Kết nối lại").size(12))
                        .padding([6, 14])
                        .style(theme::primary_button)
                        .on_press(Message::ReconnectAfterConflict),
                ]
                .spacing(10)
                .align_y(Alignment::Center)
                .padding([8, 16]),
            )
            .width(Fill)
            .style(theme::warning_banner_container),
        );
    }

    // 2. Thanh thông báo trạng thái nhanh (nếu có)
    if let Some(ref banner) = app.banner_notice {
        main_col = main_col.push(
            container(
                row![
                    text(banner).size(12.5).color(colors::TEXT_PRIMARY),
                    Space::new().width(Fill),
                    button(icon(UiIcon::Close, 14.0, colors::TEXT_SECONDARY))
                        .padding(4)
                        .style(theme::ghost_action_button)
                        .on_press(Message::DismissBanner),
                ]
                .align_y(Alignment::Center)
                .padding([6, 16]),
            )
            .width(Fill)
            .style(theme::pinned_banner_container),
        );
    }

    let Some(thread) = active_thread else {
        return container(
            main_col.push(
                container(
                    column![
                        Space::new().height(Fill),
                        text("Chào mừng đến với Zalo PC")
                            .size(20)
                            .color(colors::TEXT_PRIMARY),
                        text("Chọn một cuộc trò chuyện ở danh sách bên trái để bắt đầu nhắn tin")
                            .size(13.5)
                            .color(colors::TEXT_SECONDARY),
                        Space::new().height(Fill),
                    ]
                    .spacing(8)
                    .align_x(Alignment::Center)
                    .width(Fill)
                    .height(Fill),
                )
                .padding(32)
                .width(Fill)
                .height(Fill),
            ),
        )
        .width(Fill)
        .height(Fill)
        .style(theme::chat_area_container)
        .into();
    };

    // 3. Header Hội thoại (`60px` đồng bộ chiều cao với cột Danh sách bên trái)
    main_col = main_col.push(view_chat_header(app, thread));

    // 4. Thanh tìm kiếm tin nhắn trong hội thoại (nếu bật)
    if app.show_in_chat_search {
        main_col = main_col.push(
            container(
                row![
                    icon(UiIcon::Search, 15.0, colors::TEXT_MUTED),
                    text_input(
                        "Tìm tin nhắn trong cuộc trò chuyện...",
                        &app.in_chat_search_query
                    )
                    .on_input(Message::InChatSearchChanged)
                    .padding([6, 10])
                    .size(13)
                    .style(theme::search_input_style)
                    .width(Fill),
                    button(icon(UiIcon::Close, 16.0, colors::TEXT_SECONDARY))
                        .width(30)
                        .height(30)
                        .padding(6)
                        .style(theme::ghost_action_button)
                        .on_press(Message::ToggleInChatSearch),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .padding([7, 16]),
            )
            .width(Fill)
            .style(theme::pinned_banner_container),
        );
    }

    // 5. Thanh Tin nhắn đã ghim chuẩn Zalo
    if let Some(pinned) = thread.pinned_messages.first() {
        let tid = thread.id.clone();
        let p_mid = pinned.msg_id.clone();
        let pin_count = thread.pinned_messages.len();
        main_col = main_col.push(
            container(
                row![
                    icon(UiIcon::Pin, 16.0, colors::ACCENT_LIGHT),
                    column![
                        text("Tin nhắn đã ghim")
                            .size(11)
                            .color(colors::ACCENT_LIGHT),
                        text(format!(
                            "{}: {}",
                            pinned.sender_name,
                            truncate_chars(&pinned.preview, 68)
                        ))
                        .size(12.5)
                        .color(colors::TEXT_PRIMARY),
                    ]
                    .spacing(1)
                    .width(Fill),
                    if pin_count > 1 {
                        Element::from(
                            button(text(format!("+{pin_count} ghim")).size(11.5))
                                .padding([4, 9])
                                .style(theme::subtle_button)
                                .on_press(Message::OpenDrawerPins),
                        )
                    } else {
                        Element::from(Space::new().width(0))
                    },
                    button(text("Bỏ ghim").size(11.5))
                        .padding([4, 9])
                        .style(theme::ghost_action_button)
                        .on_press(Message::UnpinMessage {
                            thread_id: tid,
                            msg_id: p_mid,
                        }),
                ]
                .spacing(10)
                .align_y(Alignment::Center)
                .padding([7, 16]),
            )
            .width(Fill)
            .style(theme::pinned_banner_container),
        );
    }

    // 6. Vùng hiển thị tin nhắn (nhóm theo người gửi liên tiếp giống Zalo PC)
    let mut msg_list_col = column![].spacing(6).padding([14, 18]).width(Fill);

    let can_request_older = app.has_older_messages
        || (app.backend_mode == BackendMode::ZaloWebLive
            && app.messages.is_empty()
            && (thread.id == "dm-my-cloud" || thread.kind.is_group()));

    if can_request_older && app.in_chat_search_query.trim().is_empty() {
        msg_list_col = msg_list_col.push(
            row![
                Space::new().width(Fill),
                button(text("Xem thêm tin nhắn cũ hơn").size(12))
                    .padding([5, 14])
                    .style(theme::subtle_button)
                    .on_press(Message::LoadOlderHistory),
                Space::new().width(Fill),
            ]
            .padding(iced::Padding {
                top: 0.0,
                right: 0.0,
                bottom: 6.0,
                left: 0.0,
            })
            .width(Fill),
        );
    }

    let visible_messages: Vec<&ChatMessage> = app
        .messages
        .iter()
        .filter(|msg| {
            if app.in_chat_search_query.trim().is_empty() {
                return true;
            }
            let summary = msg.content.summary_text();
            matches_vietnamese_query(&summary, &app.in_chat_search_query)
                || matches_vietnamese_query(&msg.sender_name, &app.in_chat_search_query)
        })
        .collect();

    for (idx, msg) in visible_messages.iter().enumerate() {
        let prev_msg = idx.checked_sub(1).and_then(|p| visible_messages.get(p).copied());
        let is_grouped_with_prev = prev_msg.is_some_and(|prev| {
            prev.sender_id == msg.sender_id
                && !matches!(prev.content, MessageContent::System(_))
                && !matches!(msg.content, MessageContent::System(_))
        });

        if !is_grouped_with_prev && idx > 0 {
            msg_list_col = msg_list_col.push(Space::new().height(4));
        }

        msg_list_col = msg_list_col.push(view_message_item(
            app,
            thread,
            msg,
            !is_grouped_with_prev,
        ));
    }

    let scroll_messages = scrollable(msg_list_col)
        .anchor_bottom()
        .width(Fill)
        .height(Fill);

    main_col = main_col.push(scroll_messages);

    // 7. Chỉ báo người bên kia đang soạn tin nhắn
    if !thread.typing_users.is_empty() {
        main_col = main_col.push(
            container(
                text(format!(
                    "{} đang soạn tin nhắn...",
                    thread.typing_users.join(", ")
                ))
                .size(12)
                .color(colors::TEXT_SECONDARY),
            )
            .padding([4, 20]),
        );
    }

    // 8. Khung chọn Nhãn dán Sticker (Lazy Popover)
    if app.show_sticker_picker {
        main_col = main_col.push(view_sticker_picker_panel(app));
    }

    // 9. Khung Soạn thảo 2 tầng chuẩn Zalo PC
    main_col = main_col.push(view_composer_area(app, thread));

    container(main_col)
        .width(Fill)
        .height(Fill)
        .style(theme::chat_area_container)
        .into()
}

fn view_chat_header<'a>(app: &'a DepLaoApp, thread: &'a ThreadSummary) -> Element<'a, Message> {
    let subtitle_row: Element<'a, Message> = if thread.id == "dm-my-cloud" {
        text("Lưu trữ và đồng bộ dữ liệu giữa các thiết bị")
            .size(12)
            .color(colors::TEXT_SECONDARY)
            .into()
    } else {
        match &thread.kind {
            ThreadKind::Direct {
                is_online,
                last_seen_label,
                ..
            } => {
                if *is_online {
                    text("Vừa mới truy cập")
                        .size(12)
                        .color(colors::TEXT_SECONDARY)
                        .into()
                } else {
                    text(last_seen_label)
                        .size(12)
                        .color(colors::TEXT_SECONDARY)
                        .into()
                }
            }
            ThreadKind::Group { members, .. } => button(
                row![
                    icon(UiIcon::Contacts, 13.5, colors::TEXT_SECONDARY),
                    text(format!("{} thành viên", members.len()))
                        .size(12)
                        .color(colors::TEXT_SECONDARY),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding(0)
            .style(theme::ghost_action_button)
            .on_press(Message::OpenDrawerMembers)
            .into(),
        }
    };

    container(
        row![
            view_thread_avatar(thread, 42.0, colors::BG_HEADER),
            column![text(&thread.name).size(15.5), subtitle_row]
                .spacing(2)
                .width(Fill),
            header_icon_btn(
                UiIcon::UsersPlus,
                false,
                Message::OpenCreateGroupModal,
            ),
            header_icon_btn(
                UiIcon::Search,
                app.show_in_chat_search,
                Message::ToggleInChatSearch,
            ),
            header_icon_btn(
                UiIcon::Phone,
                false,
                Message::TriggerCallNotice(
                    "Tính năng gọi thoại đang sẵn sàng kết nối thiết bị âm thanh"
                ),
            ),
            header_icon_btn(
                UiIcon::Video,
                false,
                Message::TriggerCallNotice(
                    "Tính năng gọi video đang sẵn sàng kết nối camera và micro"
                ),
            ),
            header_icon_btn(
                UiIcon::PanelRight,
                app.show_group_drawer,
                Message::ToggleGroupDrawer,
            ),
        ]
        .spacing(6)
        .padding([0, 16])
        .height(Fill)
        .align_y(Alignment::Center),
    )
    .width(Fill)
    .height(60)
    .style(theme::header_bar_container)
    .into()
}

fn header_icon_btn<'a>(
    kind: UiIcon,
    is_active: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let fg = if is_active {
        colors::ACCENT_LIGHT
    } else {
        colors::TEXT_PRIMARY
    };
    button(
        container(icon(kind, 18.5, fg))
            .width(Fill)
            .height(Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .width(36)
    .height(36)
    .padding(0)
    .style(theme::icon_action_button(is_active))
    .on_press(on_press)
    .into()
}

fn view_message_item<'a>(
    app: &'a DepLaoApp,
    thread: &'a ThreadSummary,
    msg: &'a ChatMessage,
    show_sender_header: bool,
) -> Element<'a, Message> {
    if let MessageContent::System(ref sys_evt) = msg.content {
        return row![
            Space::new().width(Fill),
            container(
                text(sys_evt.describe_vi())
                    .size(11.5)
                    .color(colors::TEXT_SECONDARY),
            )
            .padding([4, 14])
            .style(theme::system_pill_container),
            Space::new().width(Fill),
        ]
        .padding([4, 0])
        .width(Fill)
        .into();
    }

    let mut inner_col = column![].spacing(6);

    // Hiển thị tên người gửi ở tin đầu tiên của cụm tin đến (khi ở trong Nhóm)
    if !msg.is_self && show_sender_header && thread.kind.is_group() {
        let sender_role = match &thread.kind {
            ThreadKind::Group { members, .. } => members
                .iter()
                .find(|m| m.id == msg.sender_id)
                .map(|m| m.role),
            ThreadKind::Direct { .. } => None,
        };

        let mut name_row = row![
            text(&msg.sender_name)
                .size(12)
                .color(colors::TEXT_SECONDARY),
        ]
        .spacing(5)
        .align_y(Alignment::Center);

        match sender_role {
            Some(GroupRole::Owner) => {
                name_row = name_row.push(icon(UiIcon::Crown, 12.0, colors::WARNING));
            }
            Some(GroupRole::Deputy) => {
                name_row = name_row.push(icon(UiIcon::Shield, 12.0, colors::ACCENT_LIGHT));
            }
            _ => {}
        }

        inner_col = inner_col.push(name_row);
    }

    // Khối Trích dẫn Reply với thanh dọc xanh đặc trưng của Zalo
    let quote_limit = if app.show_group_drawer { 34 } else { 58 };
    if let Some(ref quoted) = msg.quote {
        inner_col = inner_col.push(
            container(
                row![
                    container(Space::new().width(3).height(34)).style(theme::quote_accent_bar),
                    column![
                        text(&quoted.sender_name)
                            .size(11.5)
                            .wrapping(text::Wrapping::None)
                            .color(colors::ACCENT_LIGHT),
                        text(truncate_chars(&quoted.snippet, quote_limit))
                            .size(12)
                            .wrapping(text::Wrapping::None)
                            .color(colors::TEXT_SECONDARY)
                            .line_height(LineHeight::Relative(1.3)),
                    ]
                    .spacing(2),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([6, 10])
            .style(theme::quote_container(msg.is_self)),
        );
    }

    // Nội dung tin nhắn
    let body_el: Element<'a, Message> = match &msg.content {
        MessageContent::Text { text: content, .. } => text(content)
            .size(14)
            .wrapping(text::Wrapping::WordOrGlyph)
            .line_height(LineHeight::Relative(1.45))
            .into(),

        MessageContent::Photos { photos, caption } => {
            let mut p_col = column![].spacing(6);
            let photo_cards = photos.iter().map(|photo| view_photo_thumbnail(app, photo));
            p_col = p_col.push(row(photo_cards).spacing(6));
            if let Some(cap) = caption
                && !cap.is_empty()
            {
                p_col = p_col.push(
                    text(cap)
                        .size(13.8)
                        .wrapping(text::Wrapping::WordOrGlyph)
                        .line_height(LineHeight::Relative(1.42)),
                );
            }
            p_col.into()
        }

        MessageContent::File(file) => {
            let status_sub = match &file.transfer_state {
                FileTransferState::Ready => {
                    format!("{} • Đã có trên đám mây", file.formatted_size())
                }
                FileTransferState::Uploading(pct) => format!("Đang tải lên {pct}%"),
                FileTransferState::Downloading(pct) => format!("Đang tải về {pct}%"),
                FileTransferState::Downloaded(_) => {
                    format!("{} • Đã lưu trên máy", file.formatted_size())
                }
                FileTransferState::Failed(err) => format!("Lỗi: {err}"),
            };

            let right_action: Element<'a, Message> = match &file.transfer_state {
                FileTransferState::Downloaded(_) => container(icon(
                    UiIcon::CheckCheck,
                    18.0,
                    colors::SUCCESS,
                ))
                .width(32)
                .height(32)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .into(),
                _ => button(
                    container(icon(UiIcon::Download, 17.0, colors::TEXT_PRIMARY))
                        .width(Fill)
                        .height(Fill)
                        .align_x(Alignment::Center)
                        .align_y(Alignment::Center),
                )
                .width(32)
                .height(32)
                .padding(0)
                .style(theme::subtle_button)
                .on_press(Message::DownloadFileAttachment {
                    thread_id: msg.thread_id.clone(),
                    msg_id: msg.id.clone(),
                })
                .into(),
            };

            let fname_limit = if app.show_group_drawer { 24 } else { 32 };
            let card_w = if app.show_group_drawer { 300 } else { 360 };

            container(
                row![
                    container(
                        text(file.extension.to_ascii_uppercase())
                            .size(11)
                            .color(Color::WHITE),
                    )
                    .width(40)
                    .height(40)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center)
                    .style(theme::file_badge_container(&file.extension)),
                    column![
                        text(truncate_chars(&file.file_name, fname_limit))
                            .size(13)
                            .wrapping(text::Wrapping::None)
                            .color(colors::TEXT_PRIMARY),
                        text(status_sub)
                            .size(11.5)
                            .wrapping(text::Wrapping::None)
                            .color(colors::TEXT_SECONDARY),
                    ]
                    .spacing(3)
                    .width(Fill),
                    right_action,
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .padding([9, 11])
            .width(card_w)
            .style(theme::file_card_inner_container(msg.is_self))
            .into()
        }

        MessageContent::Sticker(sticker) => container(
            column![
                text(&sticker.emoji_art)
                    .size(36)
                    .font(theme::emoji_font()),
                text(&sticker.label)
                    .size(12)
                    .color(colors::TEXT_SECONDARY),
            ]
            .spacing(4)
            .align_x(Alignment::Center),
        )
        .padding([10, 18])
        .style(theme::sticker_card_container(sticker.accent_color))
        .into(),

        MessageContent::System(_) => Space::new().into(),
    };

    inner_col = inner_col.push(body_el);

    // Chân bong bóng: Thời gian + trạng thái gửi tinh gọn
    let mut meta_row = row![
        text(&msg.time_label).size(10.5).color(if msg.is_self {
            colors::TEXT_SELF_META
        } else {
            colors::TEXT_MUTED
        }),
    ]
    .spacing(4)
    .align_y(Alignment::Center);

    if msg.is_self {
        if matches!(msg.status, DeliveryStatus::Seen) {
            meta_row = meta_row.push(icon(UiIcon::CheckCheck, 12.0, colors::TEXT_SELF_META));
        } else {
            meta_row = meta_row.push(
                text(format!("• {}", msg.status.label_vi()))
                    .size(10.5)
                    .color(colors::TEXT_SELF_META),
            );
        }
    }

    inner_col = inner_col.push(meta_row);

    let is_sticker_only = matches!(msg.content, MessageContent::Sticker(_));
    let bubble_max_w = if app.show_group_drawer { 365.0 } else { 540.0 };
    let bubble_container = if is_sticker_only {
        container(inner_col).max_width(260)
    } else {
        container(inner_col)
            .padding([9, 13])
            .max_width(bubble_max_w)
            .style(if msg.is_self {
                theme::bubble_self_container
            } else {
                theme::bubble_peer_container
            })
    };

    let mut bubble_stack = column![bubble_container].spacing(4);

    // Các Reaction đã được thả hiển thị dạng viên thuốc gọn dưới bong bóng
    let non_zero_reactions: Vec<Element<'a, Message>> = msg
        .reactions
        .iter()
        .filter(|r| r.count > 0)
        .map(|r| {
            button(
                row![
                    text(r.reaction.emoji())
                        .size(11.5)
                        .font(theme::emoji_font()),
                    text(r.count.to_string()).size(11),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .padding([2, 7])
            .style(theme::reaction_pill_button(r.reacted_by_me))
            .on_press(Message::ReactToMessage {
                thread_id: msg.thread_id.clone(),
                msg_id: msg.id.clone(),
                reaction: r.reaction,
            })
            .into()
        })
        .collect();

    if !non_zero_reactions.is_empty() {
        bubble_stack = bubble_stack.push(row(non_zero_reactions).spacing(4));
    }

    // Bảng chọn 6 biểu tượng cảm xúc nổi (chỉ mở khi người dùng bấm nút Thả cảm xúc trên tin nhắn này!)
    let is_picker_open = app.active_reaction_picker_msg_id.as_deref() == Some(msg.id.as_str());
    if is_picker_open {
        let picker_items = ZaloReaction::ALL.into_iter().map(|rx| {
            button(text(rx.emoji()).size(16).font(theme::emoji_font()))
                .padding([4, 7])
                .style(theme::ghost_action_button)
                .on_press(Message::ReactToMessage {
                    thread_id: msg.thread_id.clone(),
                    msg_id: msg.id.clone(),
                    reaction: rx,
                })
                .into()
        });
        bubble_stack = bubble_stack.push(
            container(row(picker_items).spacing(2).align_y(Alignment::Center))
                .padding([3, 8])
                .style(theme::floating_picker_container),
        );
    }

    // Cụm nút ngữ cảnh gọn nhẹ đặt cạnh bong bóng giống Zalo PC (Trả lời, Cảm xúc, Ghim, Sao chép)
    let context_actions = row![
        msg_quick_icon_btn(
            UiIcon::Smile,
            is_picker_open,
            Message::ToggleReactionPicker(msg.id.clone()),
        ),
        msg_quick_icon_btn(
            UiIcon::Reply,
            false,
            Message::StartReply(QuotedMessage {
                msg_id: msg.id.clone(),
                sender_id: msg.sender_id.clone(),
                sender_name: msg.sender_name.clone(),
                snippet: msg.content.summary_text(),
            }),
        ),
        msg_quick_icon_btn(
            UiIcon::Pin,
            false,
            Message::PinMessage {
                thread_id: msg.thread_id.clone(),
                msg_id: msg.id.clone(),
            },
        ),
        msg_quick_icon_btn(
            UiIcon::Copy,
            false,
            Message::CopyMessageText(msg.content.summary_text()),
        ),
    ]
    .spacing(2)
    .align_y(Alignment::Center);

    if msg.is_self {
        row![
            Space::new().width(Fill),
            context_actions,
            bubble_stack.align_x(Alignment::End),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .width(Fill)
        .into()
    } else {
        let sender_avatar_slot: Element<'a, Message> = if show_sender_header {
            let initials = sender_initials(&msg.sender_name);
            container(text(initials).size(11).color(Color::WHITE))
                .width(34)
                .height(34)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(theme::avatar_circle(msg.sender_avatar_color, 17.0))
                .into()
        } else {
            Space::new().width(34).into()
        };

        row![
            sender_avatar_slot,
            bubble_stack.align_x(Alignment::Start),
            context_actions,
            Space::new().width(Fill),
        ]
        .spacing(8)
        .align_y(Alignment::Start)
        .width(Fill)
        .into()
    }
}

fn msg_quick_icon_btn<'a>(
    kind: UiIcon,
    is_active: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let fg = if is_active {
        colors::ACCENT_LIGHT
    } else {
        colors::TEXT_MUTED
    };
    button(
        container(icon(kind, 14.5, fg))
            .width(Fill)
            .height(Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .width(28)
    .height(28)
    .padding(0)
    .style(theme::icon_action_button(is_active))
    .on_press(on_press)
    .into()
}

fn sender_initials(name: &str) -> String {
    let parts: Vec<char> = name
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
        name.chars()
            .filter(|c| c.is_alphanumeric())
            .take(2)
            .collect::<String>()
            .to_uppercase()
    }
}

fn view_photo_thumbnail<'a>(
    app: &'a DepLaoApp,
    photo: &'a PhotoAttachment,
) -> Element<'a, Message> {
    if photo.png_bytes.is_empty() {
        return container(
            column![
                icon(UiIcon::Image, 22.0, colors::TEXT_SECONDARY),
                text(truncate_chars(&photo.title, 26))
                    .size(11.5)
                    .color(colors::TEXT_SECONDARY),
            ]
            .spacing(6)
            .align_x(Alignment::Center),
        )
        .width(216)
        .height(136)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(theme::file_card_inner_container(false))
        .into();
    }

    let handle = app.resolve_photo_handle(photo);
    button(
        image(handle)
            .width(216)
            .height(136)
            .content_fit(ContentFit::Cover),
    )
    .padding(3)
    .style(theme::photo_card_button)
    .on_press(Message::OpenPhotoLightbox(photo.clone()))
    .into()
}

fn view_sticker_picker_panel(app: &DepLaoApp) -> Element<'_, Message> {
    let packs = if app.live_sticker_packs.is_empty() {
        builtin_sticker_packs()
    } else {
        app.live_sticker_packs.clone()
    };
    let selected_idx = app.selected_sticker_pack_idx.min(packs.len().saturating_sub(1));

    let pack_tabs = packs.iter().enumerate().map(|(idx, pack)| {
        button(
            row![
                text(pack.icon_emoji.clone())
                    .size(13)
                    .font(theme::emoji_font()),
                text(pack.name.clone()).size(12.5),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        )
        .padding([5, 11])
        .style(theme::tab_pill_button(idx == selected_idx))
        .on_press(Message::SelectStickerPack(idx))
        .into()
    });

    let sticker_cells: Vec<Element<'_, Message>> = packs
        .get(selected_idx)
        .map(|pack| {
            pack.stickers
                .iter()
                .cloned()
                .map(|st: StickerItem| {
                    button(
                        column![
                            text(st.emoji_art.clone())
                                .size(26)
                                .font(theme::emoji_font()),
                            text(st.label.clone())
                                .size(11.5)
                                .wrapping(text::Wrapping::None)
                                .color(colors::TEXT_SECONDARY),
                        ]
                        .spacing(4)
                        .align_x(Alignment::Center),
                    )
                    .width(138)
                    .padding([9, 8])
                    .style(theme::subtle_button)
                    .on_press(Message::SendStickerNow(st))
                    .into()
                })
                .collect()
        })
        .unwrap_or_default();

    container(
        column![
            row![
                text("Nhãn dán").size(13).color(colors::TEXT_PRIMARY),
                Space::new().width(10),
                row(pack_tabs).spacing(6),
                Space::new().width(Fill),
                button(icon(UiIcon::Close, 16.0, colors::TEXT_SECONDARY))
                    .width(30)
                    .height(30)
                    .padding(6)
                    .style(theme::ghost_action_button)
                    .on_press(Message::ToggleStickerPicker),
            ]
            .align_y(Alignment::Center),
            scrollable(row(sticker_cells).spacing(8)).width(Fill),
        ]
        .spacing(10)
        .padding([10, 16]),
    )
    .width(Fill)
    .style(theme::pinned_banner_container)
    .into()
}

fn view_composer_area<'a>(
    app: &'a DepLaoApp,
    thread: &'a ThreadSummary,
) -> Element<'a, Message> {
    // Tầng 1: Thanh công cụ đính kèm bằng biểu tượng Vector SVG chuẩn Zalo PC
    let mut tool_strip = row![
        composer_tool_btn(
            UiIcon::Smile,
            app.show_sticker_picker,
            Message::ToggleStickerPicker,
        ),
        composer_tool_btn(UiIcon::Image, false, Message::PickAndSendImage),
        composer_tool_btn(UiIcon::Paperclip, false, Message::PickAndSendFile),
        composer_tool_btn(
            UiIcon::CropCapture,
            false,
            Message::PasteClipboardAttachment,
        ),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    if thread.kind.is_group() {
        tool_strip = tool_strip.push(composer_tool_btn(
            UiIcon::AtSign,
            app.current_mention_prefix().is_some(),
            Message::PromptAtMention,
        ));
    }

    let mut composer_stack = column![
        container(tool_strip).padding([4, 12]).width(Fill),
        rule::horizontal(1),
    ]
    .spacing(0)
    .width(Fill);

    // Thanh hiển thị tin nhắn đang được Trả lời (Reply)
    if let Some(ref reply_quote) = app.active_reply_quote {
        composer_stack = composer_stack.push(
            container(
                row![
                    container(Space::new().width(3).height(34)).style(theme::quote_accent_bar),
                    icon(UiIcon::Reply, 15.0, colors::ACCENT_LIGHT),
                    column![
                        text(format!("Trả lời {}", reply_quote.sender_name))
                            .size(12)
                            .wrapping(text::Wrapping::None)
                            .color(colors::ACCENT_LIGHT),
                        text(truncate_chars(&reply_quote.snippet, 64))
                            .size(12)
                            .wrapping(text::Wrapping::None)
                            .color(colors::TEXT_SECONDARY),
                    ]
                    .spacing(2)
                    .width(Fill),
                    button(icon(UiIcon::Close, 15.0, colors::TEXT_SECONDARY))
                        .width(28)
                        .height(28)
                        .padding(6)
                        .style(theme::ghost_action_button)
                        .on_press(Message::CancelReply),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([6, 14])
            .width(Fill)
            .style(theme::pinned_banner_container),
        );
    }

    // Thanh gợi ý nhắc tên @mention khi gõ '@' trong Nhóm
    if let Some(mention_query) = app.current_mention_prefix()
        && let ThreadKind::Group { ref members, .. } = thread.kind
    {
        let mut suggestions: Vec<(String, String)> = vec![("all".into(), "All".into())];
        for m in members {
            let clean_name = m.display_name.replace(" (Bạn)", "");
            if matches_vietnamese_query(&clean_name, &mention_query) {
                suggestions.push((m.id.clone(), clean_name));
            }
        }

        let pills = suggestions.into_iter().take(4).map(|(uid, name)| {
            button(
                text(format!("@{name}"))
                    .size(12)
                    .wrapping(text::Wrapping::None),
            )
            .padding([4, 10])
            .style(theme::reaction_pill_button(true))
            .on_press(Message::InsertMention {
                uid,
                display_name: name,
            })
            .into()
        });

        composer_stack = composer_stack.push(
            container(
                row![
                    icon(UiIcon::AtSign, 14.0, colors::ACCENT_LIGHT),
                    text("Nhắc tên:")
                        .size(12)
                        .wrapping(text::Wrapping::None)
                        .color(colors::TEXT_SECONDARY),
                    row(pills).spacing(6),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([6, 14])
            .width(Fill)
            .style(theme::pinned_banner_container),
        );
    }

    // Tầng 2: Khung nhập văn bản không viền + Nút GỬI / Thích nhanh chuẩn Zalo PC
    let placeholder_text = format!("Nhập @, tin nhắn tới {}", thread.name);
    let can_send = !app.composer.text().trim().is_empty();

    let editor = text_editor(&app.composer)
        .id(COMPOSER_ID)
        .placeholder(placeholder_text)
        .on_action(Message::ComposerAction)
        .key_binding(composer_key_binding)
        .padding([10, 14])
        .size(14)
        .line_height(LineHeight::Relative(1.45))
        .min_height(48.0)
        .max_height(150.0)
        .style(theme::composer_editor_style);

    let right_cta: Element<'a, Message> = if can_send {
        button(text("GỬI").size(13.5).color(colors::ACCENT_LIGHT))
            .padding([8, 14])
            .style(theme::tab_pill_button(true))
            .on_press(Message::SendComposerMessage)
            .into()
    } else {
        button(
            container(icon(UiIcon::ThumbsUp, 20.0, colors::ACCENT_LIGHT))
                .width(Fill)
                .height(Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center),
        )
        .width(38)
        .height(38)
        .padding(0)
        .style(theme::icon_action_button(false))
        .on_press(Message::SendQuickLike)
        .into()
    };

    composer_stack = composer_stack.push(
        row![
            editor,
            container(right_cta).padding(iced::Padding {
                top: 0.0,
                right: 12.0,
                bottom: 8.0,
                left: 0.0,
            }),
        ]
        .spacing(6)
        .align_y(Alignment::End),
    );

    container(composer_stack)
        .width(Fill)
        .style(theme::composer_toolbar_container)
        .into()
}

fn composer_tool_btn<'a>(
    kind: UiIcon,
    is_active: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let fg = if is_active {
        colors::ACCENT_LIGHT
    } else {
        colors::TEXT_SECONDARY
    };
    button(
        container(icon(kind, 19.0, fg))
            .width(Fill)
            .height(Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .width(36)
    .height(36)
    .padding(0)
    .style(theme::icon_action_button(is_active))
    .on_press(on_press)
    .into()
}
