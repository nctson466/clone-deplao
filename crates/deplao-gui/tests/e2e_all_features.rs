use std::fs::File;
use std::path::Path;

use deplao_backend::WorkerOutput;
use deplao_core::{AuthState, BackendEvent, GroupRole, ZaloReaction, builtin_sticker_packs};
use deplao_gui::{
    COMPOSER_ID, DepLaoApp, DrawerTab, Message, PrimaryNav, SEARCH_INPUT_ID, SidebarFilter,
};
use iced::keyboard::{self, Modifiers, key};
use iced::widget::Id;
use iced::{Event, Font, Settings, Size};
use iced_test::Simulator;
use image::codecs::gif::{GifEncoder, Repeat};
use image::{Delay, Frame, RgbaImage};

fn build_simulator(app: &DepLaoApp) -> Simulator<'_, Message> {
    let settings = Settings {
        default_font: Font::with_name("DejaVu Sans"),
        ..Settings::default()
    };
    Simulator::with_size(settings, Size::new(1240.0, 760.0), app.view())
}

#[test]
fn qr_login_three_step_flow_transitions_into_authenticated_chat() {
    let mut app = DepLaoApp::new();
    assert!(matches!(app.auth_state, AuthState::QrReady { .. }));

    // Bước 1: Màn hình QR sẵn sàng -> Bấm Quét mã QR (Trải nghiệm)
    {
        let mut ui = build_simulator(&app);
        assert!(ui.find("Zalo").is_ok());
        ui.click("Quét mã QR (Trải nghiệm)")
            .expect("Nút quét mã QR trải nghiệm phải hiển thị");
        for msg in ui.into_messages() {
            let _ = app.update(msg);
        }
    }
    assert!(matches!(app.auth_state, AuthState::QrScanned { .. }));

    // Bước 2: Đã quét trên điện thoại -> Bấm Xác nhận đăng nhập
    {
        let mut ui = build_simulator(&app);
        assert!(ui.find("Nguyễn Công Sơn").is_ok());
        assert!(ui.find("Đã quét mã QR thành công").is_ok());
        ui.click("Xác nhận đăng nhập")
            .expect("Nút xác nhận đăng nhập phải hiển thị");
        for msg in ui.into_messages() {
            let _ = app.update(msg);
        }
    }

    assert!(matches!(app.auth_state, AuthState::Authenticated(_)));
    let mut main_ui = build_simulator(&app);
    assert!(main_ui.find("Team Thiết Kế Sản Phẩm Q4").is_ok());
    assert!(main_ui.find("Cloud của tôi").is_ok());
}

#[test]
fn zalo_pc_navigation_search_reply_reaction_sticker_and_group_management() {
    let mut app = DepLaoApp::new_authenticated_demo();

    // 1. Kiểm tra lọc tiếng Việt không dấu trên cột Danh sách hội thoại
    {
        let mut ui = build_simulator(&app);
        ui.click(Id::new(SEARCH_INPUT_ID))
            .expect("Focus ô tìm kiếm");
        let _ = ui.typewrite("dak lak");
        for msg in ui.into_messages() {
            let _ = app.update(msg);
        }
    }
    {
        let mut ui = build_simulator(&app);
        assert!(ui.find("Đắk Lắk Coffee & Roastery").is_ok());
        assert!(ui.find("Cloud của tôi").is_err());
        assert!(ui.find("Gia Đình Yêu Thương").is_err());
    }
    let _ = app.update(Message::ClearSearch);

    // 2. Chuyển qua tab Danh bạ & lối tắt Cloud của tôi trên thanh Nav Rail
    let _ = app.update(Message::SetPrimaryNav(PrimaryNav::Contacts));
    {
        let mut ui = build_simulator(&app);
        assert!(ui.find("Danh sách bạn bè (2)").is_ok());
    }
    let _ = app.update(Message::OpenMyCloud);
    assert_eq!(app.active_thread_id.as_deref(), Some("dm-my-cloud"));
    let _ = app.update(Message::SelectThread("grp-k68".into()));

    // 3. Bật trả lời trích dẫn (Reply), gõ tiếng Việt (Backspace + NFC + NFD + Shift+Enter) và gửi bằng Enter
    let first_quote = deplao_core::QuotedMessage {
        msg_id: "k68-msg-102".into(),
        sender_id: "u-quan".into(),
        sender_name: "Đỗ Minh Quân".into(),
        snippet: "[Tệp] Ke_Hoach_Ra_Mat_San_Pham_Q4.pdf".into(),
    };
    let _ = app.update(Message::StartReply(first_quote));

    {
        let mut ui = build_simulator(&app);
        ui.click(Id::new(COMPOSER_ID))
            .expect("Focus ô nhập tin nhắn");
        let _ = ui.typewrite("Da duyet ban thiet ke tie");
        let _ = ui.tap_key(key::Named::Backspace);
        let _ = ui.simulate([
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Character("ế".into()),
                modified_key: keyboard::Key::Character("ế".into()),
                physical_key: key::Physical::Code(key::Code::KeyE),
                location: keyboard::Location::Standard,
                modifiers: Modifiers::empty(),
                text: Some("ế".into()),
                repeat: false,
            }),
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Character("p".into()),
                modified_key: keyboard::Key::Character("p".into()),
                physical_key: key::Physical::Code(key::Code::KeyP),
                location: keyboard::Location::Standard,
                modifiers: Modifiers::empty(),
                text: Some("p".into()),
                repeat: false,
            }),
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(key::Named::Enter),
                modified_key: keyboard::Key::Named(key::Named::Enter),
                physical_key: key::Physical::Code(key::Code::Enter),
                location: keyboard::Location::Standard,
                modifiers: Modifiers::SHIFT,
                text: None,
                repeat: false,
            }),
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Character("t".into()),
                modified_key: keyboard::Key::Character("t".into()),
                physical_key: key::Physical::Code(key::Code::KeyT),
                location: keyboard::Location::Standard,
                modifiers: Modifiers::empty(),
                text: Some("tô\u{0301}t lă\u{0301}m!".into()),
                repeat: false,
            }),
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(key::Named::Enter),
                modified_key: keyboard::Key::Named(key::Named::Enter),
                physical_key: key::Physical::Code(key::Code::Enter),
                location: keyboard::Location::Standard,
                modifiers: Modifiers::empty(),
                text: None,
                repeat: false,
            }),
        ]);
        for msg in ui.into_messages() {
            let _ = app.update(msg);
        }
    }

    assert!(
        app.active_reply_quote.is_none(),
        "Thanh Reply phải tự đóng sau khi gửi"
    );
    {
        let mut ui = build_simulator(&app);
        assert!(
            ui.find("Da duyet ban thiet ke tiếp\ntô\u{0301}t lă\u{0301}m!")
                .is_ok()
        );
    }

    // 4. Mở bảng chọn 6 cảm xúc nổi trên tin nhắn, thả Reaction & gửi Sticker
    let last_id = app.messages.back().unwrap().id.clone();
    let _ = app.update(Message::ToggleReactionPicker(last_id.clone()));
    assert_eq!(
        app.active_reaction_picker_msg_id.as_deref(),
        Some(last_id.as_str())
    );
    let _ = app.update(Message::ReactToMessage {
        thread_id: "grp-k68".into(),
        msg_id: last_id,
        reaction: ZaloReaction::Heart,
    });
    assert!(app.active_reaction_picker_msg_id.is_none());

    let sticker = builtin_sticker_packs()[0].stickers[0].clone();
    let _ = app.update(Message::SendStickerNow(sticker));
    assert!(
        app.messages
            .back()
            .is_some_and(|m| matches!(m.content, deplao_core::MessageContent::Sticker(_)))
    );

    // 5. Mở cột Thông tin hội thoại, bổ nhiệm Phó nhóm & tạo Nhóm mới
    let _ = app.update(Message::ToggleGroupDrawer);
    assert!(app.show_group_drawer);
    let _ = app.update(Message::SetGroupRole {
        thread_id: "grp-k68".into(),
        member_id: "u-anh".into(),
        role: GroupRole::Deputy,
    });

    let _ = app.update(Message::OpenCreateGroupModal);
    let _ = app.update(Message::CreateGroupNameChanged(
        "Ban Tổ Chức Sự Kiện Mùa Thu".into(),
    ));
    let _ = app.update(Message::ConfirmCreateGroup);
    assert_eq!(app.threads[0].name, "Ban Tổ Chức Sự Kiện Mùa Thu");
}

/// Bài test kiêm trình chụp ảnh màn hình toàn bộ Usecases chuẩn Zalo PC + xuất ảnh động GIF Demo
/// khi truyền biến môi trường `DEPLAO_SHOWCASE_DIR`.
#[test]
fn generate_full_usecase_screenshots_and_demo_recording_if_requested() {
    let Ok(out_dir_str) = std::env::var("DEPLAO_SHOWCASE_DIR") else {
        return;
    };
    let out_dir = Path::new(&out_dir_str);
    std::fs::create_dir_all(out_dir).expect("Tạo thư mục showcase thành công");

    let mut gif_frames: Vec<(String, Vec<u8>, u32, u32)> = Vec::new();

    let mut capture_step = |step_slug: &str, app: &DepLaoApp| {
        let mut sim = build_simulator(app);
        let theme = app.theme();
        let snap = sim.snapshot(&theme).expect("Render snapshot thành công");
        let target_base = out_dir.join(step_slug);
        let expected_png = out_dir.join(format!("{step_slug}-tiny-skia.png"));
        let _ = std::fs::remove_file(&expected_png);
        snap.matches_image(&target_base)
            .expect("Lưu ảnh chụp màn hình thành công");

        if let Ok(decoded) = image::open(&expected_png) {
            let downscaled = decoded.resize(960, 588, image::imageops::FilterType::Nearest);
            let rgba = downscaled.to_rgba8();
            let (w, h) = rgba.dimensions();
            gif_frames.push((step_slug.to_string(), rgba.into_raw(), w, h));
        }
    };

    // --- 01: Màn hình Đăng nhập QR Code chuẩn Zalo PC ---
    let mut app = DepLaoApp::new();
    capture_step("01_qr_login_ready", &app);

    // --- 02: Đã quét mã QR trên điện thoại - Chờ xác nhận ---
    let _ = app.update(Message::SimulateQrStep);
    capture_step("02_qr_scanned_confirm", &app);

    // --- 03: Giao diện Chat Chính 3 Cột chuẩn Zalo PC (Nav Rail + Danh sách + Khung Chat) ---
    let _ = app.update(Message::SimulateQrStep);
    capture_step("03_main_chat_overview", &app);

    // --- 04: Tìm kiếm Tiếng Việt không dấu ("dak lak") ---
    let _ = app.update(Message::SearchChanged("dak lak".into()));
    capture_step("04_vietnamese_search_filter", &app);
    let _ = app.update(Message::ClearSearch);

    // --- 05: Trả lời trích dẫn (Reply) thanh dọc xanh + Gợi ý @mention thành viên ---
    let _ = app.update(Message::StartReply(deplao_core::QuotedMessage {
        msg_id: "k68-msg-102".into(),
        sender_id: "u-quan".into(),
        sender_name: "Đỗ Minh Quân".into(),
        snippet: "[Tệp] Ke_Hoach_Ra_Mat_San_Pham_Q4.pdf".into(),
    }));
    app.composer = iced::widget::text_editor::Content::with_text(
        "Mình đã duyệt phương án truyền thông nhé @",
    );
    capture_step("05_reply_and_mention_autocomplete", &app);

    // --- 06: Đã gửi tin + Mở bảng chọn 6 Cảm xúc nổi trên bong bóng + Chỉ báo đang soạn tin ---
    let _ = app.update(Message::InsertMention {
        uid: "u-quan".into(),
        display_name: "Đỗ Minh Quân".into(),
    });
    let _ = app.update(Message::SendComposerMessage);
    if let Some(last_msg) = app.messages.back() {
        let mid = last_msg.id.clone();
        let _ = app.update(Message::ToggleReactionPicker(mid));
    }
    let _ = app.update(Message::Backend(WorkerOutput::Event(
        BackendEvent::TypingUpdated {
            thread_id: "grp-k68".into(),
            typing_users: vec!["Đỗ Minh Quân".into()],
        },
    )));
    capture_step("06_message_sent_and_typing_indicator", &app);
    app.active_reaction_picker_msg_id = None;
    let _ = app.update(Message::Backend(WorkerOutput::Event(
        BackendEvent::TypingUpdated {
            thread_id: "grp-k68".into(),
            typing_users: Vec::new(),
        },
    )));

    // --- 07: Khung chọn Nhãn dán Sticker ("Công Sở Vui Nhộn") ---
    let _ = app.update(Message::ToggleStickerPicker);
    let _ = app.update(Message::SelectStickerPack(1));
    capture_step("07_sticker_picker_popover", &app);
    let office_sticker = builtin_sticker_packs()[1].stickers[1].clone();
    let _ = app.update(Message::SendStickerNow(office_sticker));

    // --- 08: Bố cục đủ 4 Vùng Zalo PC: Mở cột Thông tin hội thoại (4 nút tròn nhanh + Thành viên) ---
    let _ = app.update(Message::ToggleGroupDrawer);
    let _ = app.update(Message::SetDrawerTab(DrawerTab::Members));
    capture_step("08_group_drawer_roles", &app);

    // --- 09: Trình xem ảnh lớn Lightbox ngay trong cửa sổ ---
    let sample_photo = app
        .messages
        .iter()
        .find_map(|m| match &m.content {
            deplao_core::MessageContent::Photos { photos, .. } => photos.first().cloned(),
            _ => None,
        })
        .expect("Có sẵn ảnh mẫu Đà Lạt trong cuộc trò chuyện");
    let _ = app.update(Message::OpenPhotoLightbox(sample_photo));
    capture_step("09_photo_lightbox_viewer", &app);
    let _ = app.update(Message::CloseModals);

    // --- 10: Hộp thoại Tạo Nhóm chuẩn Zalo PC ---
    let _ = app.update(Message::OpenCreateGroupModal);
    let _ = app.update(Message::CreateGroupNameChanged(
        "Ban Tổ Chức Sự Kiện Quý 4".into(),
    ));
    capture_step("10_create_group_modal", &app);
    let _ = app.update(Message::ConfirmCreateGroup);

    // --- 11: Danh bạ Zalo bên trái + Cảnh báo mở trùng phiên trên trình duyệt khác ---
    let _ = app.update(Message::SetSidebarFilter(SidebarFilter::All));
    let _ = app.update(Message::SetPrimaryNav(PrimaryNav::Contacts));
    let _ = app.update(Message::SimulateSessionConflict);
    capture_step("11_session_conflict_protection", &app);
    let _ = app.update(Message::ReconnectAfterConflict);
    let _ = app.update(Message::DismissBanner);

    // --- 12: Trò chuyện 1-1, Thẻ File XLSX đã tải, Dán Ảnh Chụp Màn Hình & Kho Ảnh/File bên phải ---
    let _ = app.update(Message::SelectThread("dm-quoc-bao".into()));
    let _ = app.update(Message::DownloadFileAttachment {
        thread_id: "dm-quoc-bao".into(),
        msg_id: "bao-1".into(),
    });
    let _ = app.update(Message::PasteClipboardAttachment);
    let _ = app.update(Message::SetDrawerTab(DrawerTab::Media));
    capture_step("12_file_and_clipboard_attachment", &app);

    // Xuất bản ghi hình động (Animated GIF Demo Recording)
    let gif_path = out_dir.join("demo_full_flow.gif");
    if let Ok(gif_file) = File::create(&gif_path) {
        let mut encoder = GifEncoder::new_with_speed(gif_file, 30);
        let _ = encoder.set_repeat(Repeat::Infinite);
        for (_slug, raw_rgba, w, h) in gif_frames {
            if let Some(buf) = RgbaImage::from_raw(w, h, raw_rgba) {
                let frame = Frame::from_parts(buf, 0, 0, Delay::from_numer_denom_ms(1400, 1));
                let _ = encoder.encode_frame(frame);
            }
        }
    }
}

#[test]
fn multi_account_login_logout_switch_and_relogin_leaves_zero_residue() {
    let mut app = DepLaoApp::boot().0;
    assert!(matches!(app.auth_state, AuthState::LoadingQr));

    let profile_a = deplao_core::UserProfile {
        id: "uid-account-a".into(),
        display_name: "Nguyễn Tài Khoản A".into(),
        status_text: "Đang hoạt động".into(),
        avatar_color: 0x0068FF,
        avatar_url: None,
    };
    let thread_a = deplao_core::ThreadSummary {
        id: "grp-only-a".into(),
        name: "Nhóm Riêng Tài Khoản A".into(),
        avatar_color: 0x0068FF,
        avatar_url: None,
        kind: deplao_core::ThreadKind::Group {
            members: Vec::new(),
            my_role: GroupRole::Owner,
            topic: None,
        },
        last_message_preview: "Tài liệu nội bộ của A".into(),
        last_time_label: "09:30".into(),
        last_timestamp_ms: 1_764_850_000_000,
        unread_count: 0,
        is_pinned: true,
        is_muted: false,
        typing_users: Vec::new(),
        pinned_messages: Vec::new(),
    };
    let msg_a = deplao_core::ChatMessage {
        id: "msg-a-secret".into(),
        thread_id: "grp-only-a".into(),
        sender_id: "uid-account-a".into(),
        sender_name: "Bạn".into(),
        sender_avatar_color: 0x0068FF,
        is_self: true,
        timestamp_ms: 1_764_850_000_000,
        time_label: "09:30".into(),
        content: deplao_core::MessageContent::Text {
            text: "Nội dung tuyệt mật chỉ của A".into(),
            mentions: Vec::new(),
        },
        quote: None,
        reactions: Vec::new(),
        status: deplao_core::DeliveryStatus::Seen,
    };

    // 1. Tài khoản A đăng nhập
    let _ = app.update(Message::Backend(WorkerOutput::Event(
        BackendEvent::WorkspaceHydrated {
            profile: profile_a.clone(),
            threads: vec![thread_a.clone()],
            active_thread_id: Some("grp-only-a".into()),
            active_messages: vec![msg_a.clone()],
            has_older_messages: false,
            sqlite_total_messages: 1,
        },
    )));
    {
        let mut ui = build_simulator(&app);
        assert!(ui.find("Nhóm Riêng Tài Khoản A").is_ok());
        assert!(ui.find("Nội dung tuyệt mật chỉ của A").is_ok());
        ui.click(Id::new(COMPOSER_ID))
            .expect("Focus ô soạn thảo của A");
        let _ = ui.typewrite("Ban nhap dang go do cua A");
        for m in ui.into_messages() {
            let _ = app.update(m);
        }
    }
    let _ = app.update(Message::StartReply(deplao_core::QuotedMessage {
        msg_id: "msg-a-secret".into(),
        sender_id: "uid-account-a".into(),
        sender_name: "Nguyễn Tài Khoản A".into(),
        snippet: "Trích dẫn riêng của A".into(),
    }));
    let _ = app.update(Message::SearchChanged("tu khoa cua A".into()));
    let _ = app.update(Message::ToggleGroupDrawer);
    let _ = app.update(Message::Backend(WorkerOutput::Event(
        BackendEvent::DesktopNotification {
            title: "Mật báo A".into(),
            body: "OTP riêng tư của A".into(),
            thread_id: "grp-only-a".into(),
        },
    )));
    assert!(app.composer.text().contains("Ban nhap dang go do cua A"));
    assert!(app.active_reply_quote.is_some());
    assert!(app.banner_notice.is_some());

    // 2. Tài khoản A mở Cài đặt -> bấm "Đăng xuất"
    let _ = app.update(Message::OpenSettingsModal);
    {
        let mut ui = build_simulator(&app);
        ui.click("Đăng xuất").expect("Bấm nút Đăng xuất");
        for m in ui.into_messages() {
            let _ = app.update(m);
        }
    }
    assert!(app.current_user.is_none());
    assert!(app.threads.is_empty());
    assert!(app.messages.is_empty());
    assert!(app.active_thread_id.is_none());
    assert!(app.composer.text().trim().is_empty());
    assert!(app.active_reply_quote.is_none());
    assert!(app.search_query.is_empty());
    assert!(!app.show_group_drawer);
    assert!(app.banner_notice.is_none());

    // 3. Tài khoản B đăng nhập trên cùng phiên ứng dụng
    let profile_b = deplao_core::UserProfile {
        id: "uid-account-b".into(),
        display_name: "Trần Tài Khoản B".into(),
        status_text: "Đang hoạt động".into(),
        avatar_color: 0x10B981,
        avatar_url: None,
    };
    let thread_b = deplao_core::ThreadSummary {
        id: "grp-only-b".into(),
        name: "Nhóm Dự Án Tài Khoản B".into(),
        avatar_color: 0x10B981,
        avatar_url: None,
        kind: deplao_core::ThreadKind::Group {
            members: Vec::new(),
            my_role: GroupRole::Member,
            topic: None,
        },
        last_message_preview: "Kế hoạch riêng của B".into(),
        last_time_label: "10:45".into(),
        last_timestamp_ms: 1_764_860_000_000,
        unread_count: 0,
        is_pinned: false,
        is_muted: false,
        typing_users: Vec::new(),
        pinned_messages: Vec::new(),
    };
    let msg_b = deplao_core::ChatMessage {
        id: "msg-b-1".into(),
        thread_id: "grp-only-b".into(),
        sender_id: "uid-account-b".into(),
        sender_name: "Bạn".into(),
        sender_avatar_color: 0x10B981,
        is_self: true,
        timestamp_ms: 1_764_860_000_000,
        time_label: "10:45".into(),
        content: deplao_core::MessageContent::Text {
            text: "Xin chào, đây là phiên của B".into(),
            mentions: Vec::new(),
        },
        quote: None,
        reactions: Vec::new(),
        status: deplao_core::DeliveryStatus::Seen,
    };

    let _ = app.update(Message::Backend(WorkerOutput::Event(
        BackendEvent::WorkspaceHydrated {
            profile: profile_b,
            threads: vec![thread_b],
            active_thread_id: Some("grp-only-b".into()),
            active_messages: vec![msg_b],
            has_older_messages: false,
            sqlite_total_messages: 1,
        },
    )));
    {
        let mut ui = build_simulator(&app);
        assert!(ui.find("Nhóm Dự Án Tài Khoản B").is_ok());
        assert!(ui.find("Xin chào, đây là phiên của B").is_ok());
        assert!(ui.find("Nhóm Riêng Tài Khoản A").is_err());
        assert!(ui.find("Nội dung tuyệt mật chỉ của A").is_err());
        assert!(ui.find("Trích dẫn riêng của A").is_err());
    }

    // 4. Tài khoản B đăng xuất -> Tài khoản A đăng nhập trở lại!
    let _ = app.update(Message::LogoutRequested);
    assert!(app.threads.is_empty());

    let _ = app.update(Message::Backend(WorkerOutput::Event(
        BackendEvent::WorkspaceHydrated {
            profile: profile_a,
            threads: vec![thread_a],
            active_thread_id: Some("grp-only-a".into()),
            active_messages: vec![msg_a],
            has_older_messages: false,
            sqlite_total_messages: 1,
        },
    )));
    {
        let mut ui = build_simulator(&app);
        assert!(ui.find("Nhóm Riêng Tài Khoản A").is_ok());
        assert!(ui.find("Nội dung tuyệt mật chỉ của A").is_ok());
        assert!(ui.find("Nhóm Dự Án Tài Khoản B").is_err());
    }
}
