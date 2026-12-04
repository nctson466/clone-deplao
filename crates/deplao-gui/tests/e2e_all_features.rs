use std::fs::File;
use std::path::Path;

use deplao_backend::WorkerOutput;
use deplao_core::{
    AuthState, BackendEvent, GroupRole, ZaloReaction, builtin_sticker_packs,
};
use deplao_gui::{COMPOSER_ID, DepLaoApp, DrawerTab, Message, SEARCH_INPUT_ID, SidebarFilter};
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
    Simulator::with_size(settings, Size::new(1180.0, 760.0), app.view())
}

#[test]
fn qr_login_three_step_flow_transitions_into_authenticated_chat() {
    let mut app = DepLaoApp::new();
    assert!(matches!(app.auth_state, AuthState::QrReady { .. }));

    // Bước 1: Màn hình QR sẵn sàng -> Bấm Mô phỏng Quét QR
    {
        let mut ui = build_simulator(&app);
        assert!(ui.find("Dép Lào Desktop").is_ok());
        ui.click("📱 Mô phỏng Quét QR")
            .expect("Nút mô phỏng quét QR phải hiển thị");
        for msg in ui.into_messages() {
            let _ = app.update(msg);
        }
    }
    assert!(matches!(app.auth_state, AuthState::QrScanned { .. }));

    // Bước 2: Đã quét trên điện thoại -> Bấm Xác nhận
    {
        let mut ui = build_simulator(&app);
        assert!(ui.find("Đã quét bởi Nguyễn Công Sơn").is_ok());
        ui.click("✅ Xác nhận trên điện thoại (Demo)")
            .expect("Nút xác nhận đăng nhập trên điện thoại phải hiển thị");
        for msg in ui.into_messages() {
            let _ = app.update(msg);
        }
    }

    assert!(matches!(app.auth_state, AuthState::Authenticated(_)));
    let mut main_ui = build_simulator(&app);
    assert!(main_ui.find("Nhóm Đồ Án Tốt Nghiệp K68").is_ok());
}

#[test]
fn unikey_vietnamese_search_reply_reaction_sticker_and_group_management() {
    let mut app = DepLaoApp::new_authenticated_demo();

    // 1. Kiểm tra lọc tiếng Việt không dấu trên Sidebar
    {
        let mut ui = build_simulator(&app);
        ui.click(Id::new(SEARCH_INPUT_ID))
            .expect("Focus ô tìm kiếm Sidebar");
        let _ = ui.typewrite("dak lak");
        for msg in ui.into_messages() {
            let _ = app.update(msg);
        }
    }
    {
        let mut ui = build_simulator(&app);
        assert!(ui.find("👥 Đắk Lắk Coffee & Roastery").is_ok());
        assert!(ui.find("📌 Nguyễn Thị Minh Ánh").is_err());
    }
    let _ = app.update(Message::ClearSearch);

    // 2. Bật trả lời trích dẫn (Reply), gõ tiếng Việt UniKey (Backspace + NFC + NFD + Shift+Enter) và gửi bằng Enter
    let first_quote = deplao_core::QuotedMessage {
        msg_id: "k68-msg-102".into(),
        sender_id: "u-quan".into(),
        sender_name: "Đỗ Minh Quân".into(),
        snippet: "[Tệp] Kien_Truc_Zalo_Rust_Iced_v2.pdf".into(),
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

    // 3. Thả Reaction & Gửi Sticker
    let last_id = app.messages.back().unwrap().id.clone();
    let _ = app.update(Message::ReactToMessage {
        thread_id: "grp-k68".into(),
        msg_id: last_id,
        reaction: ZaloReaction::Heart,
    });
    let sticker = builtin_sticker_packs()[0].stickers[0].clone();
    let _ = app.update(Message::SendStickerNow(sticker));
    assert!(
        app.messages
            .back()
            .is_some_and(|m| matches!(m.content, deplao_core::MessageContent::Sticker(_)))
    );

    // 4. Mở Drawer Quản lý Nhóm, bổ nhiệm Phó nhóm & tạo Nhóm mới
    let _ = app.update(Message::ToggleGroupDrawer);
    assert!(app.show_group_drawer);
    let _ = app.update(Message::SetGroupRole {
        thread_id: "grp-k68".into(),
        member_id: "u-anh".into(),
        role: GroupRole::Deputy,
    });

    let _ = app.update(Message::OpenCreateGroupModal);
    let _ = app.update(Message::CreateGroupNameChanged(
        "Team Rust Core Hà Nội".into(),
    ));
    let _ = app.update(Message::ConfirmCreateGroup);
    assert_eq!(app.threads[0].name, "Team Rust Core Hà Nội");
}

/// Bài test kiêm Trình xuất bộ ảnh chụp màn hình tất cả Usecases + Video GIF Demo luồng hoạt động
/// khi truyền biến môi trường `DEPLAO_SHOWCASE_DIR`.
#[test]
fn generate_full_usecase_screenshots_and_demo_recording_if_requested() {
    let Ok(out_dir_str) = std::env::var("DEPLAO_SHOWCASE_DIR") else {
        return;
    };
    let out_dir = Path::new(&out_dir_str);
    std::fs::create_dir_all(out_dir).expect("Tạo thư mục showcase thành công");

    let mut gif_frames: Vec<(String, Vec<u8>, u32, u32)> = Vec::new();

    // Helper chụp 1 màn hình ra PNG + đẩy vào danh sách frame quay demo GIF
    let mut capture_step = |step_slug: &str, app: &DepLaoApp| {
        let mut sim = build_simulator(app);
        let theme = app.theme();
        let snap = sim.snapshot(&theme).expect("Render snapshot thành công");
        let target_base = out_dir.join(step_slug);
        // Xóa file cũ nếu có để luôn ghi mới PNG
        let expected_png = out_dir.join(format!("{step_slug}-tiny-skia.png"));
        let _ = std::fs::remove_file(&expected_png);
        snap.matches_image(&target_base)
            .expect("Lưu ảnh chụp màn hình thành công");

        if let Ok(decoded) = image::open(&expected_png) {
            let downscaled = decoded.resize(960, 618, image::imageops::FilterType::Triangle);
            let rgba = downscaled.to_rgba8();
            let (w, h) = rgba.dimensions();
            gif_frames.push((step_slug.to_string(), rgba.into_raw(), w, h));
        }
    };

    // --- Khung hình 01: Màn hình Đăng nhập QR Code ---
    let mut app = DepLaoApp::new();
    capture_step("01_qr_login_ready", &app);

    // --- Khung hình 02: Đã quét mã QR trên điện thoại - Chờ bấm Xác nhận ---
    let _ = app.update(Message::SimulateQrStep);
    capture_step("02_qr_scanned_confirm", &app);

    // --- Khung hình 03: Giao diện Chat Chính (Bong bóng đa phương tiện, Tin ghim, Phân trang SQLite 60 tin) ---
    let _ = app.update(Message::SimulateQrStep);
    capture_step("03_main_chat_overview", &app);

    // --- Khung hình 04: Tìm kiếm Tiếng Việt không dấu ("dak lak") & Bộ lọc Sidebar ---
    let _ = app.update(Message::SearchChanged("dak lak".into()));
    capture_step("04_vietnamese_search_filter", &app);
    let _ = app.update(Message::ClearSearch);

    // --- Khung hình 05: Đang Trả lời trích dẫn (Reply) + Gợi ý nhắc tên @mention trong Nhóm ---
    let _ = app.update(Message::StartReply(deplao_core::QuotedMessage {
        msg_id: "k68-msg-102".into(),
        sender_id: "u-quan".into(),
        sender_name: "Đỗ Minh Quân".into(),
        snippet: "[Tệp] Kien_Truc_Zalo_Rust_Iced_v2.pdf".into(),
    }));
    app.composer = iced::widget::text_editor::Content::with_text(
        "Mình đã kiểm tra kiến trúc siêu nhẹ nhé @",
    );
    capture_step("05_reply_and_mention_autocomplete", &app);

    // Chọn @Đỗ Minh Quân và gửi tin nhắn + Hiệu ứng đối phương đang gõ phím
    let _ = app.update(Message::InsertMention {
        uid: "u-quan".into(),
        display_name: "Đỗ Minh Quân".into(),
    });
    let _ = app.update(Message::SendComposerMessage);
    let _ = app.update(Message::Backend(WorkerOutput::Event(
        BackendEvent::TypingUpdated {
            thread_id: "grp-k68".into(),
            typing_users: vec!["Đỗ Minh Quân".into()],
        },
    )));
    capture_step("06_message_sent_and_typing_indicator", &app);
    let _ = app.update(Message::Backend(WorkerOutput::Event(
        BackendEvent::TypingUpdated {
            thread_id: "grp-k68".into(),
            typing_users: Vec::new(),
        },
    )));

    // --- Khung hình 07: Khung chọn Sticker (Lazy Popover) ---
    let _ = app.update(Message::ToggleStickerPicker);
    let _ = app.update(Message::SelectStickerPack(1)); // Gói "Dân Code Dép Lào"
    capture_step("07_sticker_picker_popover", &app);
    let rust_sticker = builtin_sticker_packs()[1].stickers[1].clone();
    let _ = app.update(Message::SendStickerNow(rust_sticker));

    // --- Khung hình 08: Cột Thông tin Nhóm (Group Info Drawer: Phân quyền Trưởng/Phó nhóm) ---
    let _ = app.update(Message::ToggleGroupDrawer);
    let _ = app.update(Message::SetDrawerTab(DrawerTab::Members));
    capture_step("08_group_drawer_roles", &app);

    // --- Khung hình 09: Trình xem ảnh lớn Lightbox ngay trong cửa sổ ---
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

    // --- Khung hình 10: Hộp thoại Tạo Nhóm Mới ---
    let _ = app.update(Message::OpenCreateGroupModal);
    let _ = app.update(Message::CreateGroupNameChanged(
        "Nhóm Phát Triển Rust Hệ Thống".into(),
    ));
    capture_step("10_create_group_modal", &app);
    let _ = app.update(Message::ConfirmCreateGroup);

    // --- Khung hình 11: Cảnh báo Mở Trùng Phiên Zalo Web (Session Conflict Safety) ---
    let _ = app.update(Message::SetSidebarFilter(SidebarFilter::All));
    let _ = app.update(Message::SimulateSessionConflict);
    capture_step("11_session_conflict_protection", &app);
    let _ = app.update(Message::ReconnectAfterConflict);

    // --- Khung hình 12: Trò chuyện 1-1 & Tệp Đính Kèm (File Card + Lưu tệp + Dán Ảnh Clipboard) ---
    let _ = app.update(Message::ToggleGroupDrawer); // Đóng Drawer để xem khung 2 cột thoáng
    let _ = app.update(Message::SelectThread("dm-quoc-bao".into()));
    let _ = app.update(Message::DownloadFileAttachment {
        thread_id: "dm-quoc-bao".into(),
        msg_id: "bao-1".into(),
    });
    let _ = app.update(Message::PasteClipboardAttachment);
    capture_step("12_file_and_clipboard_attachment", &app);

    // Xuất bản ghi hình động (Animated GIF Demo Recording) trực tiếp bằng GifEncoder của Rust!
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
