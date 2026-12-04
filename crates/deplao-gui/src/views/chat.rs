use deplao_core::text::matches_vietnamese_query;
use deplao_core::{
    ChatMessage, ConnectionStatus, FileTransferState, MessageContent, PhotoAttachment,
    QuotedMessage, StickerItem, ThreadKind, ThreadSummary, ZaloReaction, builtin_sticker_packs,
};
use iced::widget::text::LineHeight;
use iced::widget::{
    Space, button, column, container, image, row, scrollable, text, text_editor, text_input,
};
use iced::{Alignment, ContentFit, Element, Fill};

use crate::app::{COMPOSER_ID, DepLaoApp, Message, composer_key_binding};
use crate::theme::{self, colors};

pub fn view_chat_pane(app: &DepLaoApp) -> Element<'_, Message> {
    let active_thread = app.active_thread();

    let mut main_col = column![].width(Fill).height(Fill);

    // 1. Cảnh báo Trùng phiên Zalo Web (An toàn tài khoản: không tự reconnect lặp vô hạn)
    if app.connection_status == ConnectionStatus::SessionConflict {
        main_col = main_col.push(
            container(
                row![
                    text("⚠ Phiên Zalo Web đang được mở trên trình duyệt hoặc thiết bị khác. Đã tạm ngắt tự động kết nối để bảo vệ tài khoản.")
                        .size(12.5)
                        .width(Fill),
                    button(text("🔌 Kết nối lại").size(12))
                        .padding([6, 12])
                        .style(theme::primary_button)
                        .on_press(Message::ReconnectAfterConflict),
                ]
                .spacing(12)
                .align_y(Alignment::Center)
                .padding([8, 16]),
            )
            .width(Fill)
            .style(theme::warning_banner_container),
        );
    }

    // 2. Thanh thông báo ngắn (Toast Banner nội bộ nếu có)
    if let Some(ref banner) = app.banner_notice {
        main_col = main_col.push(
            container(
                row![
                    text(format!("ℹ {banner}"))
                        .size(12)
                        .color(colors::TEXT_PRIMARY),
                    Space::new().width(Fill),
                    button(text("✕").size(11))
                        .padding([2, 7])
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
                    text("Chọn một cuộc trò chuyện bên trái để bắt đầu nhắn tin")
                        .size(14)
                        .color(colors::TEXT_MUTED),
                )
                .padding(32),
            ),
        )
        .width(Fill)
        .height(Fill)
        .style(theme::chat_area_container)
        .into();
    };

    // 3. Header Hội thoại
    main_col = main_col.push(view_chat_header(app, thread));

    // 4. Thanh tìm kiếm trong hội thoại (nếu bật)
    if app.show_in_chat_search {
        main_col = main_col.push(
            container(
                row![
                    text("🔍 Lọc tin nhắn trong cuộc trò chuyện:")
                        .size(12)
                        .color(colors::TEXT_SECONDARY),
                    text_input(
                        "Nhập nội dung cần tìm (hỗ trợ không dấu)...",
                        &app.in_chat_search_query
                    )
                    .on_input(Message::InChatSearchChanged)
                    .padding([6, 10])
                    .size(12.5)
                    .style(theme::search_input_style)
                    .width(Fill),
                    button(text("Đóng").size(11.5))
                        .padding([5, 10])
                        .style(theme::subtle_button)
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

    // 5. Thanh Tin nhắn Ghim (Pinned Messages Bar)
    if let Some(pinned) = thread.pinned_messages.first() {
        let tid = thread.id.clone();
        let p_mid = pinned.msg_id.clone();
        main_col = main_col.push(
            container(
                row![
                    text(format!(
                        "📌 Tin ghim ({}): {} — {}",
                        thread.pinned_messages.len(),
                        pinned.sender_name,
                        pinned.preview
                    ))
                    .size(12)
                    .color(colors::TEXT_PRIMARY)
                    .width(Fill),
                    button(text("Bỏ ghim").size(11))
                        .padding([3, 8])
                        .style(theme::subtle_button)
                        .on_press(Message::UnpinMessage {
                            thread_id: tid,
                            msg_id: p_mid,
                        }),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .padding([7, 16]),
            )
            .width(Fill)
            .style(theme::pinned_banner_container),
        );
    }

    // 6. Danh sách Tin nhắn (kèm nút phân trang SQLite ở đỉnh)
    let mut msg_list_col = column![].spacing(10).padding([12, 18]).width(Fill);

    if app.has_older_messages && app.in_chat_search_query.trim().is_empty() {
        msg_list_col = msg_list_col.push(
            row![
                Space::new().width(Fill),
                button(
                    text(format!(
                        "⬆ Tải thêm tin nhắn cũ từ SQLite (Đang giữ {} tin trên RAM)",
                        app.messages.len()
                    ))
                    .size(11.5)
                )
                .padding([6, 14])
                .style(theme::subtle_button)
                .on_press(Message::LoadOlderHistory),
                Space::new().width(Fill),
            ]
            .width(Fill),
        );
    }

    for msg in &app.messages {
        if !app.in_chat_search_query.trim().is_empty() {
            let summary = msg.content.summary_text();
            if !matches_vietnamese_query(&summary, &app.in_chat_search_query)
                && !matches_vietnamese_query(&msg.sender_name, &app.in_chat_search_query)
            {
                continue;
            }
        }
        msg_list_col = msg_list_col.push(view_message_item(app, thread, msg));
    }

    let scroll_messages = scrollable(msg_list_col)
        .anchor_bottom()
        .width(Fill)
        .height(Fill);

    main_col = main_col.push(scroll_messages);

    // 7. Chỉ báo người bên kia đang soạn tin
    if !thread.typing_users.is_empty() {
        main_col = main_col.push(
            container(
                text(format!(
                    "💬 {} đang soạn tin nhắn...",
                    thread.typing_users.join(", ")
                ))
                .size(11.5)
                .color(colors::SUCCESS),
            )
            .padding([4, 18]),
        );
    }

    // 8. Khung chọn Sticker (Lazy Popover: chỉ dựng khi người dùng bấm mở!)
    if app.show_sticker_picker {
        main_col = main_col.push(view_sticker_picker_panel(app));
    }

    // 9. Khung Soạn thảo Đa năng (Reply bar + @mention autocomplete + Toolbar + Multi-line Editor)
    main_col = main_col.push(view_composer_area(app, thread));

    container(main_col)
        .width(Fill)
        .height(Fill)
        .style(theme::chat_area_container)
        .into()
}

fn view_chat_header<'a>(app: &'a DepLaoApp, thread: &'a ThreadSummary) -> Element<'a, Message> {
    let subtitle = match &thread.kind {
        ThreadKind::Direct {
            is_online,
            last_seen_label,
            ..
        } => {
            if *is_online {
                format!("🟢 Đang hoạt động • {last_seen_label}")
            } else {
                last_seen_label.clone()
            }
        }
        ThreadKind::Group {
            members, my_role, ..
        } => format!(
            "👥 {} thành viên • Vai trò của bạn: {}",
            members.len(),
            my_role.badge_vi()
        ),
    };

    let pin_thread_label = if thread.is_pinned {
        "📌 Đã ghim"
    } else {
        "📌 Ghim chat"
    };

    let drawer_btn_label = if app.show_group_drawer {
        "Ẩn thông tin ⓘ"
    } else {
        "Thông tin ⓘ"
    };

    container(
        row![
            container(text(thread.initials()).size(13))
                .width(40)
                .height(40)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(theme::avatar_circle(thread.avatar_color, 20.0)),
            column![
                text(&thread.name).size(15.5),
                text(subtitle).size(11.5).color(colors::TEXT_SECONDARY),
            ]
            .spacing(2)
            .width(Fill),
            button(text("🔍 Tìm tin").size(12))
                .padding([6, 10])
                .style(theme::tab_pill_button(app.show_in_chat_search))
                .on_press(Message::ToggleInChatSearch),
            button(text(pin_thread_label).size(12))
                .padding([6, 10])
                .style(theme::subtle_button)
                .on_press(Message::TogglePinActiveThread),
            button(text(drawer_btn_label).size(12))
                .padding([6, 11])
                .style(theme::tab_pill_button(app.show_group_drawer))
                .on_press(Message::ToggleGroupDrawer),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .padding([10, 16]),
    )
    .width(Fill)
    .style(theme::header_bar_container)
    .into()
}

fn view_message_item<'a>(
    app: &'a DepLaoApp,
    thread: &'a ThreadSummary,
    msg: &'a ChatMessage,
) -> Element<'a, Message> {
    if let MessageContent::System(ref sys_evt) = msg.content {
        return row![
            Space::new().width(Fill),
            container(text(sys_evt.describe_vi()).size(11.5))
                .padding([4, 12])
                .style(theme::system_pill_container),
            Space::new().width(Fill),
        ]
        .width(Fill)
        .into();
    }

    let mut inner_col = column![].spacing(6);

    // Tên người gửi (với tin đến) kèm huy hiệu Trưởng/Phó nhóm nếu ở trong Group
    if !msg.is_self {
        let role_suffix = match &thread.kind {
            ThreadKind::Group { members, .. } => members
                .iter()
                .find(|m| m.id == msg.sender_id)
                .and_then(|m| match m.role {
                    deplao_core::GroupRole::Owner => Some(" • 🔑 Trưởng nhóm"),
                    deplao_core::GroupRole::Deputy => Some(" • 🛡️ Phó nhóm"),
                    deplao_core::GroupRole::Member => None,
                })
                .unwrap_or(""),
            ThreadKind::Direct { .. } => "",
        };

        inner_col = inner_col.push(
            text(format!("{}{role_suffix}", msg.sender_name))
                .size(12)
                .color(colors::ACCENT_HOVER),
        );
    }

    // Trích dẫn Reply (Quote card)
    if let Some(ref quoted) = msg.quote {
        inner_col = inner_col.push(
            container(
                column![
                    text(format!("↩ Trả lời {}", quoted.sender_name))
                        .size(11)
                        .color(colors::ACCENT_HOVER),
                    text(&quoted.snippet)
                        .size(12)
                        .color(colors::TEXT_SECONDARY)
                        .line_height(LineHeight::Relative(1.3)),
                ]
                .spacing(2),
            )
            .padding([6, 10])
            .width(Fill)
            .style(theme::quote_container(msg.is_self)),
        );
    }

    // Nội dung chính theo từng loại tin nhắn
    let body_el: Element<'a, Message> = match &msg.content {
        MessageContent::Text { text: content, .. } => text(content)
            .size(13.8)
            .line_height(LineHeight::Relative(1.45))
            .into(),

        MessageContent::Photos { photos, caption } => {
            let mut p_col = column![].spacing(6);
            let photo_cards = photos.iter().map(|photo| view_photo_thumbnail(app, photo));
            p_col = p_col.push(row(photo_cards).spacing(8));
            if let Some(cap) = caption
                && !cap.is_empty()
            {
                p_col = p_col.push(
                    text(cap)
                        .size(13.5)
                        .line_height(LineHeight::Relative(1.4)),
                );
            }
            p_col.into()
        }

        MessageContent::File(file) => {
            let transfer_badge: Element<'a, Message> = match &file.transfer_state {
                FileTransferState::Ready => button(text("⬇ Lưu tệp").size(11.5))
                    .padding([5, 10])
                    .style(theme::primary_button)
                    .on_press(Message::DownloadFileAttachment {
                        thread_id: msg.thread_id.clone(),
                        msg_id: msg.id.clone(),
                    })
                    .into(),
                FileTransferState::Uploading(pct) => {
                    text(format!("Đang tải lên {pct}%")).size(11).into()
                }
                FileTransferState::Downloading(pct) => {
                    text(format!("Đang tải {pct}%")).size(11).into()
                }
                FileTransferState::Downloaded(_) => container(
                    text("✓ Đã lưu về máy")
                        .size(11.5)
                        .color(colors::SUCCESS),
                )
                .padding([4, 9])
                .style(theme::system_pill_container)
                .into(),
                FileTransferState::Failed(err) => {
                    text(format!("⚠ {err}")).size(11).color(colors::DANGER).into()
                }
            };

            container(
                row![
                    container(text(&file.extension).size(11))
                        .padding([8, 10])
                        .style(theme::avatar_circle(0x1D4ED8, 8.0)),
                    column![
                        text(&file.file_name).size(13),
                        text(format!("Dung lượng: {}", file.formatted_size()))
                            .size(11)
                            .color(colors::TEXT_SECONDARY),
                    ]
                    .spacing(2)
                    .width(Fill),
                    transfer_badge,
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .padding(10)
            .width(450)
            .style(theme::card_container)
            .into()
        }

        MessageContent::Sticker(sticker) => container(
            column![
                text(&sticker.emoji_art).size(34),
                text(&sticker.label).size(12.5),
                text(&sticker.pack_name)
                    .size(10.5)
                    .color(colors::TEXT_MUTED),
            ]
            .spacing(3)
            .align_x(Alignment::Center),
        )
        .padding([12, 20])
        .style(theme::sticker_card_container(sticker.accent_color))
        .into(),

        MessageContent::System(_) => Space::new().into(),
    };

    inner_col = inner_col.push(body_el);

    // Dòng chân bong bóng: Giờ + Trạng thái gửi
    let meta_text = if msg.is_self {
        format!("{} • {}", msg.time_label, msg.status.label_vi())
    } else {
        msg.time_label.clone()
    };
    inner_col = inner_col.push(
        text(meta_text).size(10.5).color(if msg.is_self {
            colors::TEXT_PRIMARY
        } else {
            colors::TEXT_MUTED
        }),
    );

    let is_sticker_only = matches!(msg.content, MessageContent::Sticker(_));
    let bubble_container = if is_sticker_only {
        container(inner_col).max_width(320)
    } else {
        container(inner_col)
            .padding([9, 13])
            .max_width(580)
            .style(if msg.is_self {
                theme::bubble_self_container
            } else {
                theme::bubble_peer_container
            })
    };

    // Hàng đếm các Reaction đã thả
    let mut stack = column![bubble_container].spacing(4);

    let non_zero_reactions: Vec<Element<'a, Message>> = msg
        .reactions
        .iter()
        .filter(|r| r.count > 0)
        .map(|r| {
            button(text(format!("{} {}", r.reaction.emoji(), r.count)).size(11))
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
        stack = stack.push(row(non_zero_reactions).spacing(4));
    }

    // Thanh thao tác nhanh gọn cho mỗi tin nhắn (Reply, Ghim, Copy, 6 cảm xúc Zalo)
    let quick_reacts = ZaloReaction::ALL.into_iter().map(|rx| {
        button(text(rx.emoji()).size(11))
            .padding([1, 4])
            .style(theme::ghost_action_button)
            .on_press(Message::ReactToMessage {
                thread_id: msg.thread_id.clone(),
                msg_id: msg.id.clone(),
                reaction: rx,
            })
            .into()
    });

    let action_bar = row![
        button(text("↩ Trả lời").size(10.5))
            .padding([1, 6])
            .style(theme::ghost_action_button)
            .on_press(Message::StartReply(QuotedMessage {
                msg_id: msg.id.clone(),
                sender_id: msg.sender_id.clone(),
                sender_name: msg.sender_name.clone(),
                snippet: msg.content.summary_text(),
            })),
        button(text("📌 Ghim").size(10.5))
            .padding([1, 6])
            .style(theme::ghost_action_button)
            .on_press(Message::PinMessage {
                thread_id: msg.thread_id.clone(),
                msg_id: msg.id.clone(),
            }),
        button(text("📋 Sao chép").size(10.5))
            .padding([1, 6])
            .style(theme::ghost_action_button)
            .on_press(Message::CopyMessageText(msg.content.summary_text())),
        row(quick_reacts).spacing(1),
    ]
    .spacing(3)
    .align_y(Alignment::Center);

    stack = stack.push(action_bar);

    if msg.is_self {
        row![Space::new().width(Fill), stack.align_x(Alignment::End)]
            .width(Fill)
            .into()
    } else {
        row![stack.align_x(Alignment::Start), Space::new().width(Fill)]
            .width(Fill)
            .into()
    }
}

fn view_photo_thumbnail<'a>(
    app: &'a DepLaoApp,
    photo: &'a PhotoAttachment,
) -> Element<'a, Message> {
    let handle = app.resolve_photo_handle(photo);
    button(
        column![
            image(handle)
                .width(210)
                .height(130)
                .content_fit(ContentFit::Cover),
            text(format!("🔍 {} ({}×{})", photo.title, photo.width, photo.height))
                .size(11)
                .color(colors::TEXT_SECONDARY),
        ]
        .spacing(4),
    )
    .padding(6)
    .style(theme::subtle_button)
    .on_press(Message::OpenPhotoLightbox(photo.clone()))
    .into()
}

fn view_sticker_picker_panel(app: &DepLaoApp) -> Element<'_, Message> {
    let packs = builtin_sticker_packs();
    let selected_idx = app.selected_sticker_pack_idx.min(packs.len().saturating_sub(1));

    let pack_tabs = packs.iter().enumerate().map(|(idx, pack)| {
        button(text(format!("{} {}", pack.icon_emoji, pack.name)).size(12))
            .padding([5, 10])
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
                            text(st.emoji_art.clone()).size(24),
                            text(st.label.clone()).size(11),
                        ]
                        .spacing(3)
                        .align_x(Alignment::Center),
                    )
                    .width(135)
                    .padding([8, 8])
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
                row(pack_tabs).spacing(6),
                Space::new().width(Fill),
                button(text("Đóng Sticker ✕").size(11.5))
                    .padding([4, 9])
                    .style(theme::ghost_action_button)
                    .on_press(Message::ToggleStickerPicker),
            ]
            .align_y(Alignment::Center),
            scrollable(row(sticker_cells).spacing(8)).width(Fill),
        ]
        .spacing(8)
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
    let mut outer = column![].spacing(6).padding([8, 16]);

    // 1. Thanh hiển thị tin nhắn đang được Trả lời (Reply Quote)
    if let Some(ref reply_quote) = app.active_reply_quote {
        outer = outer.push(
            container(
                row![
                    column![
                        text(format!("↩ Đang trả lời {}", reply_quote.sender_name))
                            .size(11.5)
                            .color(colors::ACCENT_HOVER),
                        text(&reply_quote.snippet)
                            .size(12)
                            .color(colors::TEXT_SECONDARY),
                    ]
                    .spacing(2)
                    .width(Fill),
                    button(text("✕ Hủy").size(11))
                        .padding([4, 8])
                        .style(theme::subtle_button)
                        .on_press(Message::CancelReply),
                ]
                .align_y(Alignment::Center),
            )
            .padding([6, 10])
            .width(Fill)
            .style(theme::card_container),
        );
    }

    // 2. Thanh gợi ý @mention khi đang gõ '@' trong Nhóm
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

        let pills = suggestions.into_iter().take(6).map(|(uid, name)| {
            button(text(format!("@{name}")).size(11.5))
                .padding([3, 9])
                .style(theme::reaction_pill_button(true))
                .on_press(Message::InsertMention {
                    uid,
                    display_name: name,
                })
                .into()
        });

        outer = outer.push(
            row![
                text("Nhắc tên:").size(11.5).color(colors::TEXT_SECONDARY),
                row(pills).spacing(6),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }

    // 3. Thanh công cụ Đính kèm (Sticker, Ảnh, File, Dán Clipboard)
    let toolbar = row![
        button(text("😊 Sticker").size(12))
            .padding([4, 10])
            .style(theme::tab_pill_button(app.show_sticker_picker))
            .on_press(Message::ToggleStickerPicker),
        button(text("🖼 Gửi Ảnh").size(12))
            .padding([4, 10])
            .style(theme::subtle_button)
            .on_press(Message::PickAndSendImage),
        button(text("📎 Đính kèm Tệp").size(12))
            .padding([4, 10])
            .style(theme::subtle_button)
            .on_press(Message::PickAndSendFile),
        button(text("📋 Dán Ảnh Clipboard").size(12))
            .padding([4, 10])
            .style(theme::subtle_button)
            .on_press(Message::PasteClipboardAttachment),
        Space::new().width(Fill),
        text(format!(
            "Dòng: {} • Ký tự: {}",
            app.composer.line_count(),
            app.composer.text().chars().count()
        ))
        .size(11)
        .color(colors::TEXT_MUTED),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let can_send = !app.composer.text().trim().is_empty();
    let editor = text_editor(&app.composer)
        .id(COMPOSER_ID)
        .placeholder(
            "Nhập tin nhắn tiếng Việt... (Gõ @ để nhắc tên trong nhóm • Enter gửi • Shift+Enter xuống dòng)",
        )
        .on_action(Message::ComposerAction)
        .key_binding(composer_key_binding)
        .padding([9, 12])
        .size(13.8)
        .line_height(LineHeight::Relative(1.45))
        .min_height(42.0)
        .max_height(145.0)
        .style(theme::composer_editor_style);

    let send_btn = if can_send {
        button(text("Gửi ➤").size(13))
            .padding([10, 16])
            .style(theme::primary_button)
            .on_press(Message::SendComposerMessage)
    } else {
        button(text("Gửi ➤").size(13))
            .padding([10, 16])
            .style(theme::primary_button)
    };

    outer = outer
        .push(toolbar)
        .push(row![editor, send_btn].spacing(8).align_y(Alignment::End));

    container(outer)
        .width(Fill)
        .style(theme::header_bar_container)
        .into()
}
