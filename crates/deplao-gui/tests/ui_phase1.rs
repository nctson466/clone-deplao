use deplao_gui::{COMPOSER_ID, DepLaoApp, Message, SEARCH_INPUT_ID};
use iced::keyboard::{self, Modifiers, key};
use iced::widget::Id;
use iced::{Event, Font, Settings, Size};
use iced_test::Simulator;

fn build_simulator(app: &DepLaoApp) -> Simulator<'_, Message> {
    let settings = Settings {
        default_font: Font::with_name("DejaVu Sans"),
        ..Settings::default()
    };
    Simulator::with_size(settings, Size::new(1080.0, 720.0), app.view())
}

#[test]
fn vietnamese_unaccented_search_filters_sidebar_threads() {
    let mut app = DepLaoApp::new();

    // Trước khi lọc: cả hai mục trong Sidebar đều hiển thị
    {
        let mut ui = build_simulator(&app);
        assert!(ui.find("[Nhóm] Đắk Lắk Coffee & Roastery").is_ok());
        assert!(ui.find("Lê Thuỳ Dương").is_ok());
    }

    // Lọc không dấu bằng cách click vào ô tìm kiếm và gõ "dak lak"
    {
        let mut ui = build_simulator(&app);
        ui.click(Id::new(SEARCH_INPUT_ID))
            .expect("Phải click focus được vào ô tìm kiếm Sidebar");
        let _ = ui.typewrite("dak lak");
        for msg in ui.into_messages() {
            let _ = app.update(msg);
        }
    }

    let mut ui = build_simulator(&app);
    assert!(
        ui.find("[Nhóm] Đắk Lắk Coffee & Roastery").is_ok(),
        "Phải tìm thấy hội thoại Đắk Lắk khi gõ không dấu"
    );
    assert!(
        ui.find("Lê Thuỳ Dương").is_err(),
        "Hội thoại không khớp trong Sidebar phải được ẩn đi"
    );
}

#[test]
fn clicking_zalo_reaction_increments_bubble_counter() {
    let mut app = DepLaoApp::new();

    {
        let mut ui = build_simulator(&app);
        ui.click("❤️ Yêu thích")
            .expect("Nút thả tim trong bảng test phải bấm được");
        for msg in ui.into_messages() {
            let _ = app.update(msg);
        }
    }

    let mut ui = build_simulator(&app);
    assert!(
        ui.find("❤️ 1").is_ok(),
        "Bong bóng tin nhắn cuối phải hiển thị bộ đếm ❤️ 1 sau khi bấm"
    );
}

#[test]
fn unikey_backspace_burst_nfd_multiline_and_enter_to_send_work_cleanly() {
    let mut app = DepLaoApp::new();

    // Mô phỏng đúng cơ chế UniKey/EVKey trên Windows:
    // 1. Click vào ô soạn thảo (theo widget::Id) để lấy focus
    // 2. Gõ "Chao buoi sang tie", UniKey bắn Backspace xóa 'e' rồi bơm 'ế' + 'n' -> "tiến"
    // 3. Nhấn Shift+Enter để xuống dòng 2 (không gửi sớm)
    // 4. Bơm chuỗi nhiều ký tự Unicode tổ hợp NFD ("mơ\u{0301}i") trong 1 lần KeyPressed
    // 5. Nhấn Enter (không giữ Shift) để gửi tin nhắn sạch sẽ!
    let mut ui = build_simulator(&app);
    ui.click(Id::new(COMPOSER_ID))
        .expect("Phải click focus được vào khung soạn thảo");

    let _ = ui.typewrite("Chao buoi sang tie");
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
            key: keyboard::Key::Character("n".into()),
            modified_key: keyboard::Key::Character("n".into()),
            physical_key: key::Physical::Code(key::Code::KeyN),
            location: keyboard::Location::Standard,
            modifiers: Modifiers::empty(),
            text: Some("n".into()),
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
            key: keyboard::Key::Character("m".into()),
            modified_key: keyboard::Key::Character("m".into()),
            physical_key: key::Physical::Code(key::Code::KeyM),
            location: keyboard::Location::Standard,
            modifiers: Modifiers::empty(),
            text: Some("mơ\u{0301}i".into()),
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

    let mut verify_ui = build_simulator(&app);
    assert!(
        verify_ui.find("Chao buoi sang tiến\nmơ\u{0301}i").is_ok(),
        "Tin nhắn nhiều dòng tiếng Việt (cả NFC lẫn NFD) phải xuất hiện nguyên vẹn trên khung chat"
    );
    assert!(
        verify_ui.find("Dòng: 1 • Ký tự: 0").is_ok(),
        "Sau khi nhấn Enter gửi tin, ô nhập phải trở về rỗng"
    );

    if let Ok(preview_path) = std::env::var("DEPLAO_SAVE_PREVIEW") {
        let theme = app.theme();
        let snapshot = verify_ui
            .snapshot(&theme)
            .expect("Chụp snapshot giao diện thành công");
        snapshot
            .matches_image(preview_path)
            .expect("Ghi file PNG preview thành công");
    }
}
