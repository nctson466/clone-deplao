use deplao_core::{AuthState, BackendMode};
use iced::widget::text::LineHeight;
use iced::widget::{Space, button, column, container, image, qr_code, row, text, text_input};
use iced::{Alignment, Color, ContentFit, Element, Fill};

use crate::app::{AuthTab, DepLaoApp, Message};
use crate::icons::{UiIcon, icon};
use crate::theme::{self, colors};

pub fn view_auth_screen(app: &DepLaoApp) -> Element<'_, Message> {
    let brand_header = column![
        text("Zalo").size(36).color(colors::ACCENT_ZALO),
        text("Đăng nhập tài khoản Zalo để kết nối với ứng dụng Zalo PC")
            .size(13.5)
            .color(colors::TEXT_SECONDARY)
            .line_height(LineHeight::Relative(1.4)),
    ]
    .spacing(6)
    .align_x(Alignment::Center);

    let login_tabs = row![
        column![
            button(
                container(text("VỚI MÃ QR").size(12.5))
                    .width(Fill)
                    .align_x(Alignment::Center),
            )
            .width(Fill)
            .padding([10, 0])
            .style(theme::underline_tab_button(app.auth_tab == AuthTab::QrCode))
            .on_press(Message::SetAuthTab(AuthTab::QrCode)),
            container(Space::new().height(2))
                .width(Fill)
                .style(theme::underline_indicator(app.auth_tab == AuthTab::QrCode)),
        ]
        .width(Fill),
        column![
            button(
                container(text("PHIÊN ĐĂNG NHẬP").size(12.5))
                    .width(Fill)
                    .align_x(Alignment::Center),
            )
            .width(Fill)
            .padding([10, 0])
            .style(theme::underline_tab_button(
                app.auth_tab == AuthTab::SessionToken
            ))
            .on_press(Message::SetAuthTab(AuthTab::SessionToken)),
            container(Space::new().height(2))
                .width(Fill)
                .style(theme::underline_indicator(
                    app.auth_tab == AuthTab::SessionToken
                )),
        ]
        .width(Fill),
    ]
    .width(Fill);

    let tab_content: Element<'_, Message> = match app.auth_tab {
        AuthTab::QrCode => view_qr_tab_body(app),
        AuthTab::SessionToken => view_session_token_body(app),
    };

    let mode_switch_bar = if app.backend_mode == BackendMode::MockDemo {
        row![
            text("Đang ở chế độ trải nghiệm dữ liệu mẫu •")
                .size(12)
                .color(colors::TEXT_MUTED),
            button(
                text("Kết nối tài khoản Zalo thật")
                    .size(12)
                    .color(colors::ACCENT_LIGHT),
            )
            .padding([2, 6])
            .style(theme::ghost_action_button)
            .on_press(Message::SwitchBackendMode(BackendMode::ZaloWebLive)),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
    } else {
        row![
            text("Đang kết nối máy chủ Zalo •")
                .size(12)
                .color(colors::TEXT_MUTED),
            button(
                text("Dùng thử với dữ liệu mẫu")
                    .size(12)
                    .color(colors::ACCENT_LIGHT),
            )
            .padding([2, 6])
            .style(theme::ghost_action_button)
            .on_press(Message::SwitchBackendMode(BackendMode::MockDemo)),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
    };

    let login_card = container(
        column![login_tabs, tab_content]
            .spacing(20)
            .padding([8, 28])
            .align_x(Alignment::Center),
    )
    .padding([8, 0])
    .width(420)
    .style(theme::elevated_card_container);

    container(
        column![
            Space::new().height(Fill),
            column![brand_header, login_card, mode_switch_bar]
                .spacing(18)
                .align_x(Alignment::Center),
            Space::new().height(Fill),
        ]
        .width(Fill)
        .height(Fill)
        .align_x(Alignment::Center),
    )
    .width(Fill)
    .height(Fill)
    .style(theme::chat_area_container)
    .into()
}

fn view_qr_tab_body(app: &DepLaoApp) -> Element<'_, Message> {
    match &app.auth_state {
        AuthState::Unauthenticated | AuthState::LoadingQr => container(
            column![
                icon(UiIcon::Refresh, 28.0, colors::ACCENT_LIGHT),
                text("Đang tải mã QR đăng nhập...")
                    .size(14)
                    .color(colors::TEXT_PRIMARY),
                text("Vui lòng đợi trong giây lát")
                    .size(12.5)
                    .color(colors::TEXT_SECONDARY),
            ]
            .spacing(10)
            .align_x(Alignment::Center),
        )
        .padding([64, 24])
        .width(248)
        .align_x(Alignment::Center)
        .style(theme::card_container)
        .into(),

        AuthState::QrReady {
            qr_image_png,
            remaining_secs,
            ..
        } => {
            let qr_visual: Element<'_, Message> =
                if let Some(ref handle) = app.cached_qr_image_handle {
                    container(
                        image(handle.clone())
                            .width(216)
                            .height(216)
                            .content_fit(ContentFit::Contain),
                    )
                    .padding(12)
                    .style(theme::qr_white_frame)
                    .into()
                } else if let Some(png_bytes) = qr_image_png {
                    let handle = image::Handle::from_bytes(png_bytes.clone());
                    container(
                        image(handle)
                            .width(216)
                            .height(216)
                            .content_fit(ContentFit::Contain),
                    )
                    .padding(12)
                    .style(theme::qr_white_frame)
                    .into()
                } else if let Some(qr_data) = &app.cached_qr_widget_data {
                    container(qr_code(qr_data).total_size(216))
                        .padding(12)
                        .style(theme::qr_white_frame)
                        .into()
                } else {
                    container(text("Mã QR sẵn sàng").size(14))
                        .padding(44)
                        .style(theme::qr_white_frame)
                        .into()
                };

            let mut actions = row![
                button(
                    row![
                        icon(UiIcon::Refresh, 15.0, colors::TEXT_PRIMARY),
                        text("Làm mới mã").size(12.5),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([8, 14])
                .style(theme::subtle_button)
                .on_press(Message::RefreshQrCode),
            ]
            .spacing(8)
            .align_y(Alignment::Center);

            if app.backend_mode == BackendMode::MockDemo {
                actions = actions.push(
                    button(text("Quét mã QR (Trải nghiệm)").size(12.5))
                        .padding([8, 16])
                        .style(theme::primary_button)
                        .on_press(Message::SimulateQrStep),
                );
            }

            column![
                qr_visual,
                text("Sử dụng ứng dụng Zalo để quét mã QR")
                    .size(14)
                    .color(colors::TEXT_PRIMARY),
                text(format!("Mã tự động làm mới sau {remaining_secs} giây"))
                    .size(12)
                    .color(colors::TEXT_MUTED),
                actions,
                Space::new().height(8),
            ]
            .spacing(10)
            .align_x(Alignment::Center)
            .into()
        }

        AuthState::QrScanned { scanner_name, .. } => {
            let initials = scanner_initials(scanner_name);
            let mut col = column![
                container(text(initials).size(20).color(Color::WHITE))
                    .width(64)
                    .height(64)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center)
                    .style(theme::avatar_circle(0x0068FF, 32.0)),
                text(scanner_name).size(17).color(colors::TEXT_PRIMARY),
                text("Đã quét mã QR thành công")
                    .size(13.5)
                    .color(colors::SUCCESS),
                text("Vui lòng bấm \"Đăng nhập\" trên điện thoại Zalo của bạn để tiếp tục")
                    .size(12.5)
                    .color(colors::TEXT_SECONDARY)
                    .line_height(LineHeight::Relative(1.45)),
            ]
            .spacing(10)
            .align_x(Alignment::Center);

            if app.backend_mode == BackendMode::MockDemo {
                col = col.push(
                    button(text("Xác nhận đăng nhập").size(13))
                        .padding([9, 22])
                        .style(theme::primary_button)
                        .on_press(Message::SimulateQrStep),
                );
            }

            col = col.push(
                button(
                    text("Quay lại mã QR")
                        .size(12)
                        .color(colors::TEXT_SECONDARY),
                )
                .padding([5, 12])
                .style(theme::ghost_action_button)
                .on_press(Message::RefreshQrCode),
            );

            container(col)
                .padding([20, 16])
                .width(Fill)
                .align_x(Alignment::Center)
                .into()
        }

        AuthState::Error(err_msg) => container(
            column![
                icon(UiIcon::AlertTriangle, 28.0, colors::DANGER),
                text("Không thể tải mã QR đăng nhập")
                    .size(14.5)
                    .color(colors::TEXT_PRIMARY),
                text(err_msg)
                    .size(12.5)
                    .color(colors::TEXT_SECONDARY)
                    .line_height(LineHeight::Relative(1.4)),
                row![
                    button(
                        row![
                            icon(UiIcon::Refresh, 15.0, Color::WHITE),
                            text("Thử lại").size(12.5),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .padding([8, 16])
                    .style(theme::primary_button)
                    .on_press(Message::RefreshQrCode),
                    button(text("Xem bản trải nghiệm").size(12.5))
                        .padding([8, 14])
                        .style(theme::subtle_button)
                        .on_press(Message::SwitchBackendMode(BackendMode::MockDemo)),
                ]
                .spacing(8),
                Space::new().height(8),
            ]
            .spacing(10)
            .align_x(Alignment::Center),
        )
        .padding([20, 12])
        .width(Fill)
        .into(),

        AuthState::Authenticated(_) => text("Đang mở cuộc trò chuyện...").size(14).into(),
    }
}

fn view_session_token_body(app: &DepLaoApp) -> Element<'_, Message> {
    column![
        column![
            text("Cookie phiên Zalo Web")
                .size(12.5)
                .color(colors::TEXT_SECONDARY),
            text_input("Nhập zpw_sek=...", &app.manual_cookie_input)
                .on_input(Message::ManualCookieChanged)
                .padding([9, 12])
                .size(13)
                .style(theme::search_input_style),
        ]
        .spacing(5)
        .width(Fill),
        column![
            text("Mã định danh thiết bị (IMEI)")
                .size(12.5)
                .color(colors::TEXT_SECONDARY),
            text_input("Nhập chuỗi IMEI trình duyệt...", &app.manual_imei_input)
                .on_input(Message::ManualImeiChanged)
                .padding([9, 12])
                .size(13)
                .style(theme::search_input_style),
        ]
        .spacing(5)
        .width(Fill),
        column![
            text("Khóa giải mã phiên (Tùy chọn)")
                .size(12.5)
                .color(colors::TEXT_SECONDARY),
            text_input(
                "Để trống để tự động đồng bộ sau khi đăng nhập",
                &app.manual_enk_input
            )
            .on_input(Message::ManualEnkChanged)
            .padding([9, 12])
            .size(13)
            .style(theme::search_input_style),
        ]
        .spacing(5)
        .width(Fill),
        button(
            container(text("Đăng nhập").size(13.5))
                .width(Fill)
                .align_x(Alignment::Center),
        )
        .width(Fill)
        .padding([10, 16])
        .style(theme::primary_button)
        .on_press(Message::SubmitManualCookieLogin),
        Space::new().height(8),
    ]
    .spacing(12)
    .width(Fill)
    .into()
}

fn scanner_initials(name: &str) -> String {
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
