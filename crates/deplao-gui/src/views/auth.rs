use deplao_core::{AuthState, BackendMode};
use iced::widget::text::LineHeight;
use iced::widget::{Space, button, column, container, image, qr_code, row, rule, text, text_input};
use iced::{Alignment, ContentFit, Element, Fill};

use crate::app::{DepLaoApp, Message};
use crate::theme::{self, colors};

pub fn view_auth_screen(app: &DepLaoApp) -> Element<'_, Message> {
    let mode_switcher = row![
        button(text("Zalo Thật (QR Live)").size(13))
            .padding([7, 14])
            .style(theme::tab_pill_button(
                app.backend_mode == BackendMode::ZaloWebLive
            ))
            .on_press(Message::SwitchBackendMode(BackendMode::ZaloWebLive)),
        button(text("Giả lập (Mock Demo)").size(13))
            .padding([7, 14])
            .style(theme::tab_pill_button(
                app.backend_mode == BackendMode::MockDemo
            ))
            .on_press(Message::SwitchBackendMode(BackendMode::MockDemo)),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let qr_body: Element<'_, Message> = match &app.auth_state {
        AuthState::Unauthenticated | AuthState::LoadingQr => container(
            column![
                text("⏳ Đang khởi tạo mã QR đăng nhập...")
                    .size(14)
                    .color(colors::TEXT_SECONDARY),
                text("Kết nối bảo mật TLS (rustls) • Tiêu thụ siêu ít RAM")
                    .size(12)
                    .color(colors::TEXT_MUTED),
            ]
            .spacing(8)
            .align_x(Alignment::Center),
        )
        .padding([72, 24])
        .width(240)
        .align_x(Alignment::Center)
        .style(theme::card_container)
        .into(),

        AuthState::QrReady {
            qr_image_png,
            remaining_secs,
            ..
        } => {
            let qr_visual: Element<'_, Message> = if let Some(png_bytes) = qr_image_png {
                let handle = image::Handle::from_bytes(png_bytes.clone());
                container(
                    image(handle)
                        .width(210)
                        .height(210)
                        .content_fit(ContentFit::Contain),
                )
                .padding(12)
                .style(theme::qr_white_frame)
                .into()
            } else if let Some(qr_data) = &app.cached_qr_widget_data {
                container(qr_code(qr_data).total_size(210))
                    .padding(12)
                    .style(theme::qr_white_frame)
                    .into()
            } else {
                container(text("Mã QR sẵn sàng").size(14))
                    .padding(40)
                    .style(theme::qr_white_frame)
                    .into()
            };

            let mut actions = row![
                button(text("🔄 Làm mới mã QR").size(12.5))
                    .padding([7, 14])
                    .style(theme::subtle_button)
                    .on_press(Message::RefreshQrCode),
            ]
            .spacing(8)
            .align_y(Alignment::Center);

            if app.backend_mode == BackendMode::MockDemo {
                actions = actions.push(
                    button(text("📱 Mô phỏng Quét QR").size(12.5))
                        .padding([7, 14])
                        .style(theme::primary_button)
                        .on_press(Message::SimulateQrStep),
                );
            }

            column![
                qr_visual,
                text(format!(
                    "Mở ứng dụng Zalo trên điện thoại và quét mã QR • Còn {}s",
                    remaining_secs
                ))
                .size(12.5)
                .color(colors::TEXT_SECONDARY)
                .line_height(LineHeight::Relative(1.4)),
                actions,
            ]
            .spacing(12)
            .align_x(Alignment::Center)
            .into()
        }

        AuthState::QrScanned { scanner_name, .. } => {
            let mut col = column![
                container(
                    text("📲")
                        .size(36),
                )
                .padding([16, 22])
                .style(theme::avatar_circle(0x16A34A, 40.0)),
                text(format!("Đã quét bởi {scanner_name}"))
                    .size(16)
                    .color(colors::SUCCESS),
                text("Vui lòng bấm nút \"Đăng nhập\" trên điện thoại để hoàn tất xác thực")
                    .size(13)
                    .color(colors::TEXT_SECONDARY)
                    .line_height(LineHeight::Relative(1.4)),
            ]
            .spacing(10)
            .align_x(Alignment::Center);

            if app.backend_mode == BackendMode::MockDemo {
                col = col.push(
                    button(text("✅ Xác nhận trên điện thoại (Demo)").size(13))
                        .padding([9, 18])
                        .style(theme::primary_button)
                        .on_press(Message::SimulateQrStep),
                );
            }

            container(col)
                .padding(24)
                .width(340)
                .align_x(Alignment::Center)
                .style(theme::card_container)
                .into()
        }

        AuthState::Error(err_msg) => container(
            column![
                text("⚠ Không thể khởi tạo đăng nhập QR")
                    .size(14.5)
                    .color(colors::DANGER),
                text(err_msg)
                    .size(12.5)
                    .color(colors::TEXT_SECONDARY)
                    .line_height(LineHeight::Relative(1.4)),
                row![
                    button(text("🔄 Thử lại QR").size(12.5))
                        .padding([7, 14])
                        .style(theme::primary_button)
                        .on_press(Message::RefreshQrCode),
                    button(text("Chuyển sang Mock Demo").size(12.5))
                        .padding([7, 14])
                        .style(theme::subtle_button)
                        .on_press(Message::SwitchBackendMode(BackendMode::MockDemo)),
                ]
                .spacing(8),
            ]
            .spacing(10)
            .align_x(Alignment::Center),
        )
        .padding(20)
        .width(360)
        .style(theme::card_container)
        .into(),

        AuthState::Authenticated(_) => text("Đang vào giao diện chính...").size(14).into(),
    };

    let manual_toggle_label = if app.show_manual_cookie_login {
        "▲ Ẩn đăng nhập nâng cao (Cookie + IMEI)"
    } else {
        "🔑 Đăng nhập nâng cao bằng Cookie + IMEI"
    };

    let mut card_col = column![
        text("Dép Lào Desktop").size(24),
        text("Zalo cá nhân siêu nhẹ viết thuần bằng Rust (iced + tokio)")
            .size(13)
            .color(colors::TEXT_SECONDARY),
        mode_switcher,
        rule::horizontal(1),
        qr_body,
        button(text(manual_toggle_label).size(12))
            .padding([5, 10])
            .style(theme::ghost_action_button)
            .on_press(Message::ToggleManualCookieForm),
    ]
    .spacing(12)
    .align_x(Alignment::Center);

    if app.show_manual_cookie_login {
        card_col = card_col.push(
            container(
                column![
                    text_input("Dán chuỗi Cookie (zpw_sek=...)", &app.manual_cookie_input)
                        .on_input(Message::ManualCookieChanged)
                        .padding([7, 10])
                        .size(12.5)
                        .style(theme::search_input_style),
                    text_input("IMEI thiết bị (ví dụ uuid_...)", &app.manual_imei_input)
                        .on_input(Message::ManualImeiChanged)
                        .padding([7, 10])
                        .size(12.5)
                        .style(theme::search_input_style),
                    text_input(
                        "Khóa zpw_enk Base64 (tùy chọn, tự lấy qua getLoginInfo nếu để trống)",
                        &app.manual_enk_input
                    )
                    .on_input(Message::ManualEnkChanged)
                    .padding([7, 10])
                    .size(12.5)
                    .style(theme::search_input_style),
                    button(text("Đăng nhập bằng Phiên có sẵn").size(12.5))
                        .padding([8, 16])
                        .style(theme::primary_button)
                        .on_press(Message::SubmitManualCookieLogin),
                ]
                .spacing(8),
            )
            .padding(12)
            .width(Fill)
            .style(theme::card_container),
        );
    }

    let ram_str = app.formatted_ram_label();
    let footer_stats = row![
        text(format!("RAM hiện tại: {ram_str}"))
            .size(11.5)
            .color(colors::SUCCESS),
        text("•").size(11).color(colors::TEXT_MUTED),
        text("Font hệ thống: Segoe UI • Tối ưu UniKey/EVKey")
            .size(11.5)
            .color(colors::TEXT_MUTED),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let login_card = container(card_col.push(footer_stats))
        .padding([24, 28])
        .max_width(460)
        .style(theme::elevated_card_container);

    container(
        column![
            Space::new().height(Fill),
            row![Space::new().width(Fill), login_card, Space::new().width(Fill)],
            Space::new().height(Fill),
        ]
        .width(Fill)
        .height(Fill),
    )
    .width(Fill)
    .height(Fill)
    .style(theme::chat_area_container)
    .into()
}
