use std::collections::VecDeque;
use std::time::Duration;

use deplao_backend::{BackendHandle, WorkerOutput};
use deplao_core::text::matches_vietnamese_query;
use deplao_core::{BackendCommand, BackendEvent, ConnectionStatus, ZaloReaction};
use iced::keyboard::key;
use iced::widget::text::LineHeight;
use iced::widget::{
    Space, button, column, container, row, rule, scrollable, text, text_editor, text_input,
};
use iced::{Alignment, Element, Fill, Subscription, Task, Theme};

use crate::theme::{self, colors};

/// Giới hạn số tin nhắn giữ trực tiếp trên RAM của khung chat đang mở.
pub const MAX_IN_MEMORY_MESSAGES: usize = 60;
pub const SEARCH_INPUT_ID: &str = "sidebar-search";
pub const COMPOSER_ID: &str = "chat-composer";

#[derive(Debug, Clone)]
pub struct SampleThread {
    pub id: usize,
    pub name: &'static str,
    pub is_group: bool,
    pub preview: &'static str,
    pub unread: u16,
}

#[derive(Debug, Clone)]
pub struct PreviewMessage {
    pub id: u64,
    pub sender: String,
    pub body: String,
    pub time_label: String,
    pub is_self: bool,
    pub reactions: [(ZaloReaction, u32); 6],
}

impl PreviewMessage {
    fn new(
        id: u64,
        sender: impl Into<String>,
        body: impl Into<String>,
        time_label: impl Into<String>,
        is_self: bool,
    ) -> Self {
        Self {
            id,
            sender: sender.into(),
            body: body.into(),
            time_label: time_label.into(),
            is_self,
            reactions: ZaloReaction::ALL.map(|r| (r, 0)),
        }
    }

    fn add_reaction(&mut self, reaction: ZaloReaction) {
        for (kind, count) in &mut self.reactions {
            if *kind == reaction {
                *count = count.saturating_add(1);
                break;
            }
        }
    }
}

pub struct DepLaoApp {
    /// Tay cầm gửi lệnh sang luồng `tokio` không khóa.
    backend_handle: Option<BackendHandle>,
    connection_status: ConnectionStatus,
    pong_count: u64,

    /// Dung lượng RAM vật lý (Working Set / RSS) tính bằng byte.
    physical_ram_bytes: Option<usize>,

    /// Ô tìm kiếm hội thoại 1 dòng (`text_input`) - kiểm thử UniKey/EVKey & lọc không dấu.
    search_query: String,
    threads: Vec<SampleThread>,
    selected_thread_id: usize,

    /// Bật/tắt bảng kiểm chứng hiển thị dấu chồng tiếng Việt & Emoji.
    show_vietnamese_bench: bool,

    /// Bộ đệm tin nhắn giới hạn kích thước trên RAM (`VecDeque`).
    messages: VecDeque<PreviewMessage>,
    next_msg_id: u64,

    /// Ô soạn thảo nhiều dòng (`text_editor`) - kiểm thử `Enter` gửi / `Shift+Enter` xuống dòng.
    composer: text_editor::Content,
}

#[derive(Debug, Clone)]
pub enum Message {
    Backend(WorkerOutput),
    RefreshRamStats,
    PingBackend,
    SearchChanged(String),
    ClearSearch,
    SelectThread(usize),
    ToggleVietnameseBench,
    ReactLatest(ZaloReaction),
    ComposerAction(text_editor::Action),
    SendComposerMessage,
}

impl Default for DepLaoApp {
    fn default() -> Self {
        Self::new()
    }
}

impl DepLaoApp {
    pub fn new() -> Self {
        let threads = vec![
            SampleThread {
                id: 1,
                name: "Nhóm Đồ Án Tốt Nghiệp K68",
                is_group: true,
                preview: "Đỗ Minh Quân: Đã đẩy bản kiến trúc Rust lên nhánh main",
                unread: 3,
            },
            SampleThread {
                id: 2,
                name: "Nguyễn Thị Minh Ánh",
                is_group: false,
                preview: "Tối nay nhớ kiểm tra bộ gõ tiếng Việt trên Win 11 nhé!",
                unread: 1,
            },
            SampleThread {
                id: 3,
                name: "Đặng Quốc Bảo (Tech Lead)",
                is_group: false,
                preview: "RAM dưới 25MB với tiny-skia là quá mượt rồi 👍",
                unread: 0,
            },
            SampleThread {
                id: 4,
                name: "Gia Đình Nội Ngoại ❤️",
                is_group: true,
                preview: "Mẹ: Cuối tuần về ăn phở bò Ước Lễ nha con",
                unread: 0,
            },
            SampleThread {
                id: 5,
                name: "Đắk Lắk Coffee & Roastery",
                is_group: true,
                preview: "Lô hạt Arabica Cầu Đất vừa cập bến kho Sài Gòn",
                unread: 0,
            },
            SampleThread {
                id: 6,
                name: "Lê Thuỳ Dương",
                is_group: false,
                preview: "Đã gửi file Báo_cáo_tài_chính_Q4.xlsx",
                unread: 0,
            },
            SampleThread {
                id: 7,
                name: "Cloud của tôi",
                is_group: false,
                preview: "Lưu nhanh ghi chú, ảnh chụp màn hình & tài liệu cá nhân",
                unread: 0,
            },
        ];

        let mut messages = VecDeque::with_capacity(MAX_IN_MEMORY_MESSAGES);
        let mut msg1 = PreviewMessage::new(
            1,
            "Đỗ Minh Quân",
            "Chào mừng đến với clone-deplao (Giai đoạn 1)!\n\
             Giao diện đang dùng trực tiếp font mặc định của hệ điều hành (Segoe UI trên Windows 10/11) \
             với chế độ Dark Mode dịu mắt.",
            "08:15",
            false,
        );
        msg1.add_reaction(ZaloReaction::Heart);
        msg1.add_reaction(ZaloReaction::Like);

        let msg2 = PreviewMessage::new(
            2,
            "Nguyễn Thị Minh Ánh",
            "Bạn hãy thử bật UniKey hoặc EVKey (Telex / VNI) rồi gõ vào cả ô Tìm kiếm bên trái \
             lẫn khung nhập tin nhắn nhiều dòng bên dưới nhé:\n\
             • Nhấn Enter để gửi tin nhắn ngay.\n\
             • Nhấn Shift + Enter để xuống dòng mới.",
            "08:16",
            false,
        );

        let mut msg3 = PreviewMessage::new(
            3,
            "Bạn",
            "Đã sẵn sàng! Chữ tiếng Việt dấu chồng (ệ, ử, ẫ, ằ, ợ) hiển thị rất rõ nét, không bị cắt dấu.",
            "08:17",
            true,
        );
        msg3.add_reaction(ZaloReaction::Haha);

        messages.push_back(msg1);
        messages.push_back(msg2);
        messages.push_back(msg3);

        Self {
            backend_handle: None,
            connection_status: ConnectionStatus::Connecting,
            pong_count: 0,
            physical_ram_bytes: sample_physical_ram(),
            search_query: String::new(),
            threads,
            selected_thread_id: 1,
            show_vietnamese_bench: true,
            messages,
            next_msg_id: 4,
            composer: text_editor::Content::new(),
        }
    }

    pub fn boot() -> (Self, Task<Message>) {
        (Self::new(), Task::none())
    }

    pub fn title(&self) -> String {
        let active_name = self
            .threads
            .iter()
            .find(|t| t.id == self.selected_thread_id)
            .map(|t| t.name)
            .unwrap_or("Dép Lào");
        format!("Dép Lào — {active_name}")
    }

    pub fn theme(&self) -> Theme {
        theme::deplao_dark_theme()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let backend_sub = Subscription::run(deplao_backend::start_worker_stream).map(Message::Backend);
        let ram_timer =
            iced::time::every(Duration::from_secs(2)).map(|_| Message::RefreshRamStats);

        Subscription::batch([backend_sub, ram_timer])
    }

    /// Vòng lặp cập nhật trạng thái O(1) — không bao giờ chặn luồng sự kiện bàn phím của UniKey/EVKey.
    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Backend(output) => match output {
                WorkerOutput::Connected(handle) => {
                    self.backend_handle = Some(handle);
                }
                WorkerOutput::Event(BackendEvent::StatusChanged(status)) => {
                    self.connection_status = status;
                }
                WorkerOutput::Event(BackendEvent::Pong { tick }) => {
                    self.pong_count = tick;
                }
            },
            Message::RefreshRamStats => {
                self.physical_ram_bytes = sample_physical_ram();
            }
            Message::PingBackend => {
                if let Some(handle) = &self.backend_handle {
                    handle.send(BackendCommand::Ping);
                }
            }
            Message::SearchChanged(query) => {
                self.search_query = query;
            }
            Message::ClearSearch => {
                self.search_query.clear();
            }
            Message::SelectThread(thread_id) => {
                self.selected_thread_id = thread_id;
                if let Some(thread) = self.threads.iter_mut().find(|t| t.id == thread_id) {
                    thread.unread = 0;
                }
            }
            Message::ToggleVietnameseBench => {
                self.show_vietnamese_bench = !self.show_vietnamese_bench;
            }
            Message::ReactLatest(reaction) => {
                if let Some(last_msg) = self.messages.back_mut() {
                    last_msg.add_reaction(reaction);
                }
            }
            Message::ComposerAction(action) => {
                self.composer.perform(action);
            }
            Message::SendComposerMessage => {
                let raw_text = self.composer.text();
                let trimmed = raw_text.trim();
                if !trimmed.is_empty() {
                    if self.messages.len() >= MAX_IN_MEMORY_MESSAGES {
                        self.messages.pop_front();
                    }
                    let id = self.next_msg_id;
                    self.next_msg_id += 1;

                    self.messages.push_back(PreviewMessage::new(
                        id,
                        "Bạn",
                        trimmed.to_owned(),
                        "Vừa xong",
                        true,
                    ));
                    self.composer = text_editor::Content::new();
                }
            }
        }

        Task::none()
    }

    pub fn view(&self) -> Element<'_, Message> {
        row![self.view_sidebar(), self.view_chat_area()]
            .width(Fill)
            .height(Fill)
            .into()
    }

    fn view_sidebar(&self) -> Element<'_, Message> {
        let status_dot_color = match self.connection_status {
            ConnectionStatus::ConnectedMock | ConnectionStatus::ConnectedZalo => colors::SUCCESS,
            ConnectionStatus::Connecting => colors::WARNING,
            ConnectionStatus::Disconnected => colors::DANGER,
        };

        let brand_header = row![
            column![
                text("Dép Lào").size(18),
                row![
                    text("●").size(10).color(status_dot_color),
                    text(self.connection_status.label())
                        .size(11)
                        .color(colors::TEXT_SECONDARY),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            ]
            .spacing(2),
            Space::new().width(Fill),
        ]
        .align_y(Alignment::Center);

        let mut search_row = row![
            text_input("Tìm hội thoại (có dấu / không dấu)...", &self.search_query)
                .id(SEARCH_INPUT_ID)
                .on_input(Message::SearchChanged)
                .padding([8, 10])
                .size(13)
                .style(theme::search_input_style)
                .width(Fill)
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        if !self.search_query.is_empty() {
            search_row = search_row.push(
                button(text("✕").size(12))
                    .on_press(Message::ClearSearch)
                    .padding([6, 9])
                    .style(theme::subtle_button),
            );
        }

        let filtered_threads: Vec<&SampleThread> = self
            .threads
            .iter()
            .filter(|t| {
                matches_vietnamese_query(t.name, &self.search_query)
                    || matches_vietnamese_query(t.preview, &self.search_query)
            })
            .collect();

        let thread_list_content: Element<'_, Message> = if filtered_threads.is_empty() {
            container(
                text("Không tìm thấy hội thoại phù hợp")
                    .size(13)
                    .color(colors::TEXT_MUTED),
            )
            .padding(16)
            .width(Fill)
            .into()
        } else {
            let items = filtered_threads.into_iter().map(|thread| {
                let is_selected = thread.id == self.selected_thread_id;
                let prefix = if thread.is_group { "[Nhóm] " } else { "" };

                let mut title_row = row![
                    text(format!("{prefix}{}", thread.name))
                        .size(13.5)
                        .color(colors::TEXT_PRIMARY)
                        .width(Fill),
                ]
                .align_y(Alignment::Center);

                if thread.unread > 0 {
                    title_row = title_row.push(
                        container(
                            text(thread.unread.to_string())
                                .size(11)
                                .color(colors::TEXT_PRIMARY),
                        )
                        .padding([2, 6])
                        .style(theme::bubble_self_container),
                    );
                }

                button(
                    column![
                        title_row,
                        text(thread.preview)
                            .size(12)
                            .color(colors::TEXT_SECONDARY)
                            .line_height(LineHeight::Relative(1.35)),
                    ]
                    .spacing(4),
                )
                .width(Fill)
                .padding([9, 10])
                .style(theme::thread_item_button(is_selected))
                .on_press(Message::SelectThread(thread.id))
                .into()
            });

            scrollable(column(items).spacing(4).padding([0, 4]))
                .height(Fill)
                .into()
        };

        let ram_label = match self.physical_ram_bytes {
            Some(bytes) => format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0)),
            None => "N/A".to_string(),
        };

        let renderer_label = if cfg!(feature = "gpu") {
            "wgpu (GPU)"
        } else {
            "tiny-skia (CPU)"
        };

        let diagnostics_card = container(
            column![
                row![
                    text(format!("RAM: {ram_label}"))
                        .size(11.5)
                        .color(colors::SUCCESS),
                    Space::new().width(Fill),
                    text(renderer_label).size(11).color(colors::TEXT_MUTED),
                ]
                .align_y(Alignment::Center),
                row![
                    text(format!("Tokio Actor Pong: #{}", self.pong_count))
                        .size(11)
                        .color(colors::TEXT_SECONDARY),
                    Space::new().width(Fill),
                    button(text("Ping Actor").size(11))
                        .padding([3, 8])
                        .style(theme::subtle_button)
                        .on_press(Message::PingBackend),
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(6),
        )
        .padding(10)
        .width(Fill)
        .style(theme::card_container);

        container(
            column![
                brand_header,
                search_row,
                rule::horizontal(1),
                thread_list_content,
                diagnostics_card,
            ]
            .spacing(10)
            .padding(12),
        )
        .width(295)
        .height(Fill)
        .style(theme::sidebar_container)
        .into()
    }

    fn view_chat_area(&self) -> Element<'_, Message> {
        let active_thread = self
            .threads
            .iter()
            .find(|t| t.id == self.selected_thread_id);

        let header_title = active_thread
            .map(|t| t.name)
            .unwrap_or("Chưa chọn hội thoại");
        let header_subtitle = if active_thread.is_some_and(|t| t.is_group) {
            "Nhóm chat • Font hệ thống (Segoe UI) • Tối ưu UniKey/EVKey"
        } else {
            "Trò chuyện cá nhân • Font hệ thống (Segoe UI) • Tối ưu UniKey/EVKey"
        };

        let bench_btn_label = if self.show_vietnamese_bench {
            "Ẩn bảng test Tiếng Việt"
        } else {
            "Hiện bảng test Tiếng Việt"
        };

        let header = container(
            row![
                column![
                    text(header_title).size(16),
                    text(header_subtitle).size(12).color(colors::TEXT_SECONDARY),
                ]
                .spacing(2),
                Space::new().width(Fill),
                button(text(bench_btn_label).size(12))
                    .padding([6, 10])
                    .style(theme::subtle_button)
                    .on_press(Message::ToggleVietnameseBench),
            ]
            .align_y(Alignment::Center)
            .padding([12, 16]),
        )
        .width(Fill)
        .style(theme::header_bar_container);

        let mut main_col = column![header].width(Fill).height(Fill);

        if self.show_vietnamese_bench {
            main_col = main_col.push(self.view_vietnamese_benchmark_banner());
        }

        let bubbles = self.messages.iter().map(|msg| self.view_message_bubble(msg));

        let message_scroll = scrollable(
            column(bubbles)
                .spacing(10)
                .padding([14, 18])
                .width(Fill),
        )
        .anchor_bottom()
        .height(Fill)
        .width(Fill);

        main_col = main_col
            .push(message_scroll)
            .push(self.view_composer_bar());

        container(main_col)
            .width(Fill)
            .height(Fill)
            .style(theme::chat_area_container)
            .into()
    }

    fn view_vietnamese_benchmark_banner(&self) -> Element<'_, Message> {
        let reaction_buttons = ZaloReaction::ALL.into_iter().map(|reaction| {
            button(
                text(format!("{} {}", reaction.emoji(), reaction.label_vi())).size(12),
            )
            .padding([4, 9])
            .style(theme::reaction_pill_button)
            .on_press(Message::ReactLatest(reaction))
            .into()
        });

        container(
            column![
                text("Bảng kiểm chứng Hiển thị Tiếng Việt & Cảm xúc Zalo (Bước 1.2)")
                    .size(12.5)
                    .color(colors::ACCENT_HOVER),
                text("• Dấu chồng & thanh điệu: ệ ử ẫ ằ ợ ị ỹ — Đắk Lắk, Ghềnh Ráng, Khuỷu tay, Ngoằn ngoèo, Ước Lễ")
                    .size(13.5)
                    .line_height(LineHeight::Relative(1.45)),
                text("• Câu văn dài: \"Hôm nay trời nhẹ lên cao, tôi buồn không hiểu vì sao tôi buồn\" — Thử thả cảm xúc vào tin cuối:")
                    .size(12.5)
                    .color(colors::TEXT_SECONDARY)
                    .line_height(LineHeight::Relative(1.4)),
                row(reaction_buttons).spacing(6).align_y(Alignment::Center),
            ]
            .spacing(6),
        )
        .padding([10, 16])
        .width(Fill)
        .style(theme::header_bar_container)
        .into()
    }

    fn view_message_bubble<'a>(&'a self, msg: &'a PreviewMessage) -> Element<'a, Message> {
        let active_reactions: Vec<Element<'a, Message>> = msg
            .reactions
            .iter()
            .filter(|(_, count)| *count > 0)
            .map(|(kind, count)| {
                container(text(format!("{} {}", kind.emoji(), count)).size(11.5))
                    .padding([2, 7])
                    .style(theme::card_container)
                    .into()
            })
            .collect();

        let mut bubble_inner = column![].spacing(4);
        if !msg.is_self {
            bubble_inner = bubble_inner.push(
                text(&msg.sender)
                    .size(12)
                    .color(colors::ACCENT_HOVER),
            );
        }

        bubble_inner = bubble_inner
            .push(
                text(&msg.body)
                    .size(14)
                    .line_height(LineHeight::Relative(1.45)),
            )
            .push(
                text(&msg.time_label)
                    .size(10.5)
                    .color(if msg.is_self {
                        colors::TEXT_PRIMARY
                    } else {
                        colors::TEXT_MUTED
                    }),
            );

        let bubble_box = container(bubble_inner)
            .padding([10, 14])
            .max_width(580)
            .style(if msg.is_self {
                theme::bubble_self_container
            } else {
                theme::bubble_peer_container
            });

        let mut stack_col = column![bubble_box].spacing(4);
        if !active_reactions.is_empty() {
            stack_col = stack_col.push(row(active_reactions).spacing(4));
        }

        if msg.is_self {
            row![Space::new().width(Fill), stack_col.align_x(Alignment::End)]
                .width(Fill)
                .into()
        } else {
            row![stack_col.align_x(Alignment::Start), Space::new().width(Fill)]
                .width(Fill)
                .into()
        }
    }

    fn view_composer_bar(&self) -> Element<'_, Message> {
        let current_text = self.composer.text();
        let char_count = current_text.chars().count();
        let line_count = self.composer.line_count();
        let can_send = !current_text.trim().is_empty();

        let editor = text_editor(&self.composer)
            .id(COMPOSER_ID)
            .placeholder("Nhập tin nhắn tiếng Việt... (Enter để gửi, Shift + Enter xuống dòng)")
            .on_action(Message::ComposerAction)
            .key_binding(composer_key_binding)
            .padding([10, 12])
            .size(14)
            .line_height(LineHeight::Relative(1.45))
            .min_height(44.0)
            .max_height(150.0)
            .style(theme::composer_editor_style);

        let send_button = if can_send {
            button(text("Gửi").size(13.5))
                .padding([10, 18])
                .style(theme::primary_button)
                .on_press(Message::SendComposerMessage)
        } else {
            button(text("Gửi").size(13.5))
                .padding([10, 18])
                .style(theme::primary_button)
        };

        container(
            column![
                row![editor, send_button]
                    .spacing(10)
                    .align_y(Alignment::End),
                row![
                    text("Mẹo: Thử gõ nhanh Telex/VNI (UniKey/EVKey) hoặc dán văn bản nhiều dòng (Ctrl+V)")
                        .size(11)
                        .color(colors::TEXT_MUTED),
                    Space::new().width(Fill),
                    text(format!("Dòng: {line_count} • Ký tự: {char_count}"))
                        .size(11)
                        .color(colors::TEXT_SECONDARY),
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(6)
            .padding([10, 16]),
        )
        .width(Fill)
        .style(theme::header_bar_container)
        .into()
    }
}

/// Xử lý tổ hợp phím chuyên biệt cho khung nhập chat trên Windows 10/11 (UniKey / EVKey):
/// 1. `Enter` (không kèm `Shift`) -> gửi tin nhắn sạch, không chèn ký tự xuống dòng thừa.
/// 2. `Shift + Enter` -> xuống dòng mới.
/// 3. Nếu bộ gõ ở chế độ *Unicode tổ hợp* (NFD) hoặc bơm nhiều ký tự Unicode trong cùng 1 sự kiện phím,
///    bảo toàn toàn bộ chuỗi ký tự qua `Binding::Sequence` thay vì chỉ lấy ký tự đầu tiên.
fn composer_key_binding(
    key_press: text_editor::KeyPress,
) -> Option<text_editor::Binding<Message>> {
    if !matches!(key_press.status, text_editor::Status::Focused { .. }) {
        return None;
    }

    if matches!(
        key_press.modified_key.as_ref(),
         iced::keyboard::Key::Named(key::Named::Enter)
    ) && !key_press.modifiers.command()
        && !key_press.modifiers.alt()
    {
        return if key_press.modifiers.shift() {
            Some(text_editor::Binding::Enter)
        } else {
            Some(text_editor::Binding::Custom(Message::SendComposerMessage))
        };
    }

    // Hỗ trợ đầy đủ cả Unicode dựng sẵn (NFC) lẫn Unicode tổ hợp (NFD) khi text chứa > 1 char
    if !key_press.modifiers.command()
        && !key_press.modifiers.alt()
        && let Some(ref text_str) = key_press.text
    {
        let printable: Vec<char> = text_str.chars().filter(|c| !c.is_control()).collect();
        if printable.len() > 1 {
            return Some(text_editor::Binding::Sequence(
                printable
                    .into_iter()
                    .map(text_editor::Binding::Insert)
                    .collect(),
            ));
        }
    }

    text_editor::Binding::from_key_press(key_press)
}

fn sample_physical_ram() -> Option<usize> {
    memory_stats::memory_stats().map(|stats| stats.physical_mem)
}
