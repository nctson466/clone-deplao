use deplao_core::{
    ChatMessage, DeliveryStatus, FileAttachment, FileTransferState, GroupMember, GroupRole,
    GroupSystemEvent, MentionSpan, MessageContent, PhotoAttachment, PinnedMessage, QuotedMessage,
    ReactionSummary, StickerItem, ThreadKind, ThreadSummary, UserProfile, ZaloReaction,
    builtin_sticker_packs,
};

use crate::media_cache::generate_artwork_png;
use crate::store::ChatStore;

pub const SELF_USER_ID: &str = "u-self";
pub const PAGE_WINDOW_SIZE: usize = 60;

pub fn mock_self_profile() -> UserProfile {
    UserProfile {
        id: SELF_USER_ID.to_string(),
        display_name: "Nguyễn Công Sơn".to_string(),
        status_text: "Sẵn sàng trao đổi công việc".to_string(),
        avatar_color: 0x0068FF,
        avatar_url: None,
    }
}

/// Khởi tạo bộ dữ liệu hội thoại Zalo đời thường tự nhiên vào SQLite (nếu kho đang trống).
pub fn seed_mock_store_if_empty(store: &ChatStore) {
    if store
        .load_threads()
        .map(|list| !list.is_empty())
        .unwrap_or(false)
    {
        return;
    }

    let base_ts: i64 = 1_764_830_000_000;

    // 1. Nhóm công việc chính: Team Thiết Kế Sản Phẩm Q4 ("grp-k68")
    let grp_k68_id = "grp-k68";
    let k68_members = vec![
        GroupMember {
            id: SELF_USER_ID.into(),
            display_name: "Nguyễn Công Sơn (Bạn)".into(),
            role: GroupRole::Owner,
            is_online: true,
            avatar_color: 0x0068FF,
        },
        GroupMember {
            id: "u-quan".into(),
            display_name: "Đỗ Minh Quân".into(),
            role: GroupRole::Deputy,
            is_online: true,
            avatar_color: 0x10B981,
        },
        GroupMember {
            id: "u-anh".into(),
            display_name: "Nguyễn Thị Minh Ánh".into(),
            role: GroupRole::Member,
            is_online: true,
            avatar_color: 0xEC4899,
        },
        GroupMember {
            id: "u-bao".into(),
            display_name: "Đặng Quốc Bảo".into(),
            role: GroupRole::Member,
            is_online: false,
            avatar_color: 0xF59E0B,
        },
        GroupMember {
            id: "u-duong".into(),
            display_name: "Lê Thuỳ Dương".into(),
            role: GroupRole::Member,
            is_online: true,
            avatar_color: 0x8B5CF6,
        },
    ];

    // Tạo sẵn 62 tin nhắn trao đổi trước đó để hỗ trợ xem lịch sử tin nhắn cũ hơn
    for idx in 1..=62 {
        let sender_pair = match idx % 3 {
            0 => ("u-quan", "Đỗ Minh Quân", 0x10B981, false),
            1 => ("u-anh", "Nguyễn Thị Minh Ánh", 0xEC4899, false),
            _ => (SELF_USER_ID, "Bạn", 0x0068FF, true),
        };
        let hist_msg = ChatMessage {
            id: format!("k68-hist-{idx:03}"),
            thread_id: grp_k68_id.into(),
            sender_id: sender_pair.0.into(),
            sender_name: sender_pair.1.into(),
            sender_avatar_color: sender_pair.2,
            is_self: sender_pair.3,
            timestamp_ms: base_ts + (idx as i64) * 60_000,
            time_label: format!("Hôm qua {:02}:{:02}", 8 + (idx / 10), idx % 60),
            content: MessageContent::Text {
                text: format!(
                    "Đã cập nhật bản phác thảo hạng mục #{idx} cho chiến dịch ra mắt quý 4, mọi người xem góp ý nhé."
                ),
                mentions: Vec::new(),
            },
            quote: None,
            reactions: Vec::new(),
            status: DeliveryStatus::Seen,
        };
        let _ = store.upsert_message(&hist_msg);
    }

    let rich_ts = base_ts + 10_000_000;

    // Tin hệ thống ghim lịch họp
    let sys_msg = ChatMessage {
        id: "k68-msg-101".into(),
        thread_id: grp_k68_id.into(),
        sender_id: "system".into(),
        sender_name: "Hệ thống".into(),
        sender_avatar_color: 0x64748B,
        is_self: false,
        timestamp_ms: rich_ts + 1_000,
        time_label: "08:30".into(),
        content: MessageContent::System(GroupSystemEvent::MessagePinned {
            actor: "Nguyễn Công Sơn".into(),
            preview: "Lịch họp duyệt thiết kế sản phẩm lúc 14:00 thứ Sáu tại phòng họp tầng 5".into(),
        }),
        quote: None,
        reactions: Vec::new(),
        status: DeliveryStatus::Seen,
    };
    let _ = store.upsert_message(&sys_msg);

    // Tin nhắn File đính kèm
    let file_msg = ChatMessage {
        id: "k68-msg-102".into(),
        thread_id: grp_k68_id.into(),
        sender_id: "u-quan".into(),
        sender_name: "Đỗ Minh Quân".into(),
        sender_avatar_color: 0x10B981,
        is_self: false,
        timestamp_ms: rich_ts + 2_000,
        time_label: "08:35".into(),
        content: MessageContent::File(FileAttachment {
            id: "file-plan-pdf".into(),
            file_name: "Ke_Hoach_Ra_Mat_San_Pham_Q4.pdf".into(),
            size_bytes: 2_485_760,
            extension: "PDF".into(),
            local_path: None,
            remote_url: Some("https://files.example.local/plan-q4.pdf".into()),
            transfer_state: FileTransferState::Ready,
        }),
        quote: None,
        reactions: vec![
            ReactionSummary {
                reaction: ZaloReaction::Heart,
                count: 3,
                reacted_by_me: true,
            },
            ReactionSummary {
                reaction: ZaloReaction::Like,
                count: 2,
                reacted_by_me: false,
            },
        ],
        status: DeliveryStatus::Seen,
    };
    let _ = store.upsert_message(&file_msg);

    // Tin nhắn Hình ảnh (click mở trình xem ảnh lớn)
    let photo_png_1 = generate_artwork_png(480, 280, 0);
    let photo_png_2 = generate_artwork_png(480, 280, 1);
    let photo_msg = ChatMessage {
        id: "k68-msg-103".into(),
        thread_id: grp_k68_id.into(),
        sender_id: "u-anh".into(),
        sender_name: "Nguyễn Thị Minh Ánh".into(),
        sender_avatar_color: 0xEC4899,
        is_self: false,
        timestamp_ms: rich_ts + 3_000,
        time_label: "08:40".into(),
        content: MessageContent::Photos {
            photos: vec![
                PhotoAttachment {
                    id: "photo-dalat-1".into(),
                    title: "Bình minh đồi chè Cầu Đất".into(),
                    width: 480,
                    height: 280,
                    png_bytes: photo_png_1,
                    remote_url: None,
                },
                PhotoAttachment {
                    id: "photo-dalat-2".into(),
                    title: "Hoàng hôn cao nguyên Lâm Viên".into(),
                    width: 480,
                    height: 280,
                    png_bytes: photo_png_2,
                    remote_url: None,
                },
            ],
            caption: Some(
                "Gửi cả nhóm bộ ảnh khảo sát không gian sự kiện ở Đà Lạt cuối tuần vừa rồi nhé!"
                    .into(),
            ),
        },
        quote: None,
        reactions: vec![ReactionSummary {
            reaction: ZaloReaction::Wow,
            count: 4,
            reacted_by_me: true,
        }],
        status: DeliveryStatus::Seen,
    };
    let _ = store.upsert_message(&photo_msg);

    // Tin nhắn Sticker
    let sample_sticker: StickerItem = builtin_sticker_packs()[1].stickers[0].clone();
    let sticker_msg = ChatMessage {
        id: "k68-msg-104".into(),
        thread_id: grp_k68_id.into(),
        sender_id: "u-duong".into(),
        sender_name: "Lê Thuỳ Dương".into(),
        sender_avatar_color: 0x8B5CF6,
        is_self: false,
        timestamp_ms: rich_ts + 4_000,
        time_label: "08:42".into(),
        content: MessageContent::Sticker(sample_sticker),
        quote: None,
        reactions: Vec::new(),
        status: DeliveryStatus::Seen,
    };
    let _ = store.upsert_message(&sticker_msg);

    // Tin nhắn Reply trích dẫn + @mention
    let reply_msg = ChatMessage {
        id: "k68-msg-105".into(),
        thread_id: grp_k68_id.into(),
        sender_id: SELF_USER_ID.into(),
        sender_name: "Bạn".into(),
        sender_avatar_color: 0x0068FF,
        is_self: true,
        timestamp_ms: rich_ts + 5_000,
        time_label: "08:45".into(),
        content: MessageContent::Text {
            text: "@All @Đỗ Minh Quân Mình đã xem xong tài liệu kế hoạch Q4 rồi nhé, bố cục rất rõ ràng. Chiều nay 14:00 cả nhóm họp chốt tiến độ nha!".into(),
            mentions: vec![
                MentionSpan {
                    uid: "all".into(),
                    display_name: "@All".into(),
                    offset: 0,
                    len: 4,
                },
                MentionSpan {
                    uid: "u-quan".into(),
                    display_name: "@Đỗ Minh Quân".into(),
                    offset: 5,
                    len: 13,
                },
            ],
        },
        quote: Some(QuotedMessage {
            msg_id: "k68-msg-102".into(),
            sender_id: "u-quan".into(),
            sender_name: "Đỗ Minh Quân".into(),
            snippet: "[Tệp] Ke_Hoach_Ra_Mat_San_Pham_Q4.pdf".into(),
        }),
        reactions: vec![
            ReactionSummary {
                reaction: ZaloReaction::Heart,
                count: 5,
                reacted_by_me: false,
            },
            ReactionSummary {
                reaction: ZaloReaction::Haha,
                count: 2,
                reacted_by_me: true,
            },
        ],
        status: DeliveryStatus::Seen,
    };
    let _ = store.upsert_message(&reply_msg);

    let grp_k68_summary = ThreadSummary {
        id: grp_k68_id.into(),
        name: "Team Thiết Kế Sản Phẩm Q4".into(),
        avatar_color: 0x0068FF,
        avatar_url: None,
        kind: ThreadKind::Group {
            members: k68_members,
            my_role: GroupRole::Owner,
            topic: Some("Phối hợp thiết kế và ra mắt sản phẩm quý 4".into()),
        },
        last_message_preview:
            "Bạn: @All @Đỗ Minh Quân Mình đã xem xong tài liệu kế hoạch Q4 rồi nhé…".into(),
        last_time_label: "08:45".into(),
        last_timestamp_ms: rich_ts + 5_000,
        unread_count: 0,
        is_pinned: true,
        is_muted: false,
        typing_users: Vec::new(),
        pinned_messages: vec![PinnedMessage {
            msg_id: "k68-msg-102".into(),
            sender_name: "Đỗ Minh Quân".into(),
            preview: "Lịch họp duyệt thiết kế sản phẩm lúc 14:00 thứ Sáu tại phòng họp tầng 5"
                .into(),
            pinned_by: "Nguyễn Công Sơn".into(),
        }],
    };
    let _ = store.upsert_thread(&grp_k68_summary);

    // 2. Cloud của tôi ("dm-my-cloud") - Ghim cố định giống Zalo PC
    let cloud_id = "dm-my-cloud";
    let cloud_msg = ChatMessage {
        id: "cloud-1".into(),
        thread_id: cloud_id.into(),
        sender_id: SELF_USER_ID.into(),
        sender_name: "Bạn".into(),
        sender_avatar_color: 0x0EA5E9,
        is_self: true,
        timestamp_ms: rich_ts + 4_800,
        time_label: "08:42".into(),
        content: MessageContent::Text {
            text: "Ghi chú cuộc họp thứ Sáu: Chuẩn bị slide ra mắt sản phẩm quý 4 và danh sách khách mời sự kiện."
                .into(),
            mentions: Vec::new(),
        },
        quote: None,
        reactions: Vec::new(),
        status: DeliveryStatus::Seen,
    };
    let _ = store.upsert_message(&cloud_msg);
    let _ = store.upsert_thread(&ThreadSummary {
        id: cloud_id.into(),
        name: "Cloud của tôi".into(),
        avatar_color: 0x0EA5E9,
        avatar_url: None,
        kind: ThreadKind::Direct {
            peer_id: SELF_USER_ID.into(),
            is_online: true,
            last_seen_label: "Lưu trữ và đồng bộ dữ liệu giữa các thiết bị".into(),
        },
        last_message_preview: format!("Bạn: {}", cloud_msg.content.summary_text()),
        last_time_label: "08:42".into(),
        last_timestamp_ms: rich_ts + 4_800,
        unread_count: 0,
        is_pinned: true,
        is_muted: false,
        typing_users: Vec::new(),
        pinned_messages: Vec::new(),
    });

    // 3. Hội thoại 1-1: Nguyễn Thị Minh Ánh
    let dm_anh_id = "dm-minh-anh";
    let dm_msg_1 = ChatMessage {
        id: "anh-1".into(),
        thread_id: dm_anh_id.into(),
        sender_id: "u-anh".into(),
        sender_name: "Nguyễn Thị Minh Ánh".into(),
        sender_avatar_color: 0xEC4899,
        is_self: false,
        timestamp_ms: rich_ts + 4_200,
        time_label: "08:41".into(),
        content: MessageContent::Text {
            text: "Tối nay 7h hẹn cả nhóm đi ăn lẩu nấm ở Nguyễn Chí Thanh nhé cậu!".into(),
            mentions: Vec::new(),
        },
        quote: None,
        reactions: Vec::new(),
        status: DeliveryStatus::Delivered,
    };
    let _ = store.upsert_message(&dm_msg_1);
    let _ = store.upsert_thread(&ThreadSummary {
        id: dm_anh_id.into(),
        name: "Nguyễn Thị Minh Ánh".into(),
        avatar_color: 0xEC4899,
        avatar_url: None,
        kind: ThreadKind::Direct {
            peer_id: "u-anh".into(),
            is_online: true,
            last_seen_label: "Vừa mới truy cập".into(),
        },
        last_message_preview: dm_msg_1.content.summary_text(),
        last_time_label: "08:41".into(),
        last_timestamp_ms: rich_ts + 4_200,
        unread_count: 2,
        is_pinned: true,
        is_muted: false,
        typing_users: Vec::new(),
        pinned_messages: Vec::new(),
    });

    // 4. Hội thoại 1-1: Đặng Quốc Bảo
    let dm_bao_id = "dm-quoc-bao";
    let bao_msg = ChatMessage {
        id: "bao-1".into(),
        thread_id: dm_bao_id.into(),
        sender_id: "u-bao".into(),
        sender_name: "Đặng Quốc Bảo".into(),
        sender_avatar_color: 0xF59E0B,
        is_self: false,
        timestamp_ms: rich_ts + 3_100,
        time_label: "08:20".into(),
        content: MessageContent::File(FileAttachment {
            id: "file-budget-xlsx".into(),
            file_name: "Bang_Du_Toan_Ngan_Sach_Truyen_Thong_Q4.xlsx".into(),
            size_bytes: 542_120,
            extension: "XLSX".into(),
            local_path: None,
            remote_url: None,
            transfer_state: FileTransferState::Ready,
        }),
        quote: None,
        reactions: Vec::new(),
        status: DeliveryStatus::Seen,
    };
    let _ = store.upsert_message(&bao_msg);
    let _ = store.upsert_thread(&ThreadSummary {
        id: dm_bao_id.into(),
        name: "Đặng Quốc Bảo".into(),
        avatar_color: 0xF59E0B,
        avatar_url: None,
        kind: ThreadKind::Direct {
            peer_id: "u-bao".into(),
            is_online: false,
            last_seen_label: "Truy cập 15 phút trước".into(),
        },
        last_message_preview: bao_msg.content.summary_text(),
        last_time_label: "08:20".into(),
        last_timestamp_ms: rich_ts + 3_100,
        unread_count: 1,
        is_pinned: false,
        is_muted: false,
        typing_users: Vec::new(),
        pinned_messages: Vec::new(),
    });

    // 5. Nhóm Gia đình Yêu Thương
    let grp_family_id = "grp-family";
    let fam_msg = ChatMessage {
        id: "fam-1".into(),
        thread_id: grp_family_id.into(),
        sender_id: "u-mom".into(),
        sender_name: "Mẹ".into(),
        sender_avatar_color: 0xEF4444,
        is_self: false,
        timestamp_ms: rich_ts + 2_100,
        time_label: "07:50".into(),
        content: MessageContent::Text {
            text: "Cuối tuần về nhà ăn cơm tối với bố mẹ nha các con ❤️".into(),
            mentions: Vec::new(),
        },
        quote: None,
        reactions: vec![ReactionSummary {
            reaction: ZaloReaction::Heart,
            count: 4,
            reacted_by_me: true,
        }],
        status: DeliveryStatus::Seen,
    };
    let _ = store.upsert_message(&fam_msg);
    let _ = store.upsert_thread(&ThreadSummary {
        id: grp_family_id.into(),
        name: "Gia Đình Yêu Thương".into(),
        avatar_color: 0xEF4444,
        avatar_url: None,
        kind: ThreadKind::Group {
            members: vec![
                GroupMember {
                    id: "u-mom".into(),
                    display_name: "Mẹ".into(),
                    role: GroupRole::Owner,
                    is_online: true,
                    avatar_color: 0xEF4444,
                },
                GroupMember {
                    id: SELF_USER_ID.into(),
                    display_name: "Nguyễn Công Sơn (Bạn)".into(),
                    role: GroupRole::Deputy,
                    is_online: true,
                    avatar_color: 0x0068FF,
                },
            ],
            my_role: GroupRole::Deputy,
            topic: Some("Góc sum họp gia đình".into()),
        },
        last_message_preview: format!("Mẹ: {}", fam_msg.content.summary_text()),
        last_time_label: "07:50".into(),
        last_timestamp_ms: rich_ts + 2_100,
        unread_count: 0,
        is_pinned: false,
        is_muted: false,
        typing_users: Vec::new(),
        pinned_messages: Vec::new(),
    });

    // 6. Nhóm Đắk Lắk Coffee & Roastery
    let grp_coffee_id = "grp-daklak";
    let coffee_photo = generate_artwork_png(440, 260, 2);
    let coffee_msg = ChatMessage {
        id: "dlk-1".into(),
        thread_id: grp_coffee_id.into(),
        sender_id: "u-khoi".into(),
        sender_name: "Phạm Hoàng Khôi".into(),
        sender_avatar_color: 0x14B8A6,
        is_self: false,
        timestamp_ms: rich_ts + 1_500,
        time_label: "Hôm qua".into(),
        content: MessageContent::Photos {
            photos: vec![PhotoAttachment {
                id: "photo-daklak".into(),
                title: "Nông trại cà phê Buôn Ma Thuột".into(),
                width: 440,
                height: 260,
                png_bytes: coffee_photo,
                remote_url: None,
            }],
            caption: Some("Mẻ rang Fine Robusta Đắk Lắk sáng nay vừa ra lò thơm phức!".into()),
        },
        quote: None,
        reactions: Vec::new(),
        status: DeliveryStatus::Seen,
    };
    let _ = store.upsert_message(&coffee_msg);
    let _ = store.upsert_thread(&ThreadSummary {
        id: grp_coffee_id.into(),
        name: "Đắk Lắk Coffee & Roastery".into(),
        avatar_color: 0x14B8A6,
        avatar_url: None,
        kind: ThreadKind::Group {
            members: vec![
                GroupMember {
                    id: "u-khoi".into(),
                    display_name: "Phạm Hoàng Khôi".into(),
                    role: GroupRole::Owner,
                    is_online: true,
                    avatar_color: 0x14B8A6,
                },
                GroupMember {
                    id: SELF_USER_ID.into(),
                    display_name: "Nguyễn Công Sơn (Bạn)".into(),
                    role: GroupRole::Member,
                    is_online: true,
                    avatar_color: 0x0068FF,
                },
            ],
            my_role: GroupRole::Member,
            topic: Some("Cộng đồng cà phê đặc sản Tây Nguyên".into()),
        },
        last_message_preview: coffee_msg.content.summary_text(),
        last_time_label: "Hôm qua".into(),
        last_timestamp_ms: rich_ts + 1_500,
        unread_count: 0,
        is_pinned: false,
        is_muted: false,
        typing_users: Vec::new(),
        pinned_messages: Vec::new(),
    });
}
