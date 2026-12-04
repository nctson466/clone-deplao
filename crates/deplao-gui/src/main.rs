// Ẩn cửa sổ console đen (cmd.exe) khi chạy bản Release trên Windows 10/11
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use deplao_gui::DepLaoApp;
use iced::{Font, Size, window};

pub fn main() -> iced::Result {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    iced::application(DepLaoApp::boot, DepLaoApp::update, DepLaoApp::view)
        .title(DepLaoApp::title)
        .theme(DepLaoApp::theme)
        .subscription(DepLaoApp::subscription)
        // Dùng trực tiếp font hệ thống (Segoe UI + Segoe UI Emoji trên Windows 10/11)
        .default_font(Font::DEFAULT)
        .window(window::Settings {
            size: Size::new(1080.0, 720.0),
            min_size: Some(Size::new(760.0, 500.0)),
            position: window::Position::Centered,
            ..window::Settings::default()
        })
        .run()
}
