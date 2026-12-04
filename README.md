# Zalo PC Desktop Clone (`clone-deplao`)

Ứng dụng **Zalo Desktop cá nhân** viết thuần bằng **Rust** (`iced 0.14` + `tokio` + `rusqlite`), tập trung vào **trải nghiệm người dùng chuẩn Zalo PC (Dark Mode)** gọn gàng, trực quan và mượt mà trên **Windows 10 / 11**.

## Trải nghiệm Giao diện Chuẩn Zalo PC (4 Vùng)
- **Thanh điều hướng chính bên trái (`64px` Nav Rail)**: Ảnh đại diện kèm chấm trạng thái trực tuyến, chuyển đổi nhanh **Tin nhắn** (kèm huy hiệu số tin chưa đọc), **Danh bạ**, **Cloud của tôi**, **Đánh dấu ghim**, và hộp thoại **Cài đặt & Tài khoản**.
- **Danh sách Hội thoại & Danh bạ (`340px`)**: Ô tìm kiếm tức thì hỗ trợ tiếng Việt có dấu / không dấu (`"dak lak"` khớp `"Đắk Lắk"`), bộ lọc gạch chân chuẩn Zalo (*Tất cả* | *Chưa đọc* + *Phân loại: Nhóm*), chấm xanh trực tuyến và biểu tượng đám mây riêng cho **Cloud của tôi**.
- **Không gian Trò chuyện Chính**:
  - Gom nhóm bong bóng chat thông minh theo người gửi liên tiếp kèm ảnh đại diện `34px` và huy hiệu vai trò Vector SVG.
  - Khối trả lời trích dẫn (*Reply*) thanh dọc xanh, gợi ý nhắc tên `@mention` / `@All`, thanh tin nhắn đã ghim đầu nhóm.
  - Thả 6 biểu tượng cảm xúc chuẩn Zalo (`❤️ 👍 😆 😮 😢 😡`) qua bảng nổi theo ngữ cảnh từng tin nhắn (không lặp dải nút gây rối mắt).
  - **Khung soạn thảo 2 tầng chuẩn Zalo PC**: Dải biểu tượng Vector SVG đồng bộ (*Nhãn dán*, *Hình ảnh*, *Đính kèm tệp*, *Chụp/Dán màn hình*, *Nhắc tên `@`*) + ô nhập đa dòng không viền tự động chuyển đổi giữa nút **Thích nhanh (`👍`)** và nút **`GỬI`**.
- **Cột Thông tin Hội thoại (`320px`)**: Ảnh đại diện lớn `64px`, **4 nút tròn thao tác nhanh** (*Tắt thông báo*, *Ghim hội thoại*, *Thêm bạn / Tạo nhóm*, *Quản lý nhóm*), quản lý phân quyền *Trưởng nhóm / Phó nhóm*, lưới *Ảnh / Video* thu nhỏ, *File* và *Bảng ghim*.

## Nền tảng Kỹ thuật Phía Sau
- **Hệ thống biểu tượng Vector SVG thuần khiết (`icons.rs`)**: Toàn bộ biểu tượng điều hướng, thanh công cụ và hành động sử dụng Vector SVG nét mảnh đồng nhất (`1.85px`), độ tương phản màu Dark Mode đạt chuẩn **WCAG AA**.
- **Giao thức Zalo Web thực tế & Chế độ trải nghiệm mẫu**: Hỗ trợ đăng nhập **Mã QR** (`id.zalo.me`), mã hóa `ParamsEncryptor` / `AES-CBC`, lắng nghe nhị phân thời gian thực `WebSocket AES-GCM (16-byte Nonce)` + nén `Zlib`, và tự động bảo vệ tài khoản khi phát hiện mở trùng phiên trên trình duyệt khác (`cmd = 3000`).
- **Tối ưu âm thầm cho Windows 10/11**: Tương thích tự nhiên với font hệ thống `Segoe UI` và các bộ gõ tiếng Việt phổ biến (*UniKey*, *EVKey* cả bảng mã dựng sẵn NFC lẫn tổ hợp NFD), lưu trữ phân trang SQLite cục bộ và bộ đệm ảnh thu nhỏ `BoundedLruCache` giúp vận hành nhẹ nhàng, 0% CPU khi nghỉ.

## Cấu trúc Cargo Workspace
- `crates/deplao-core`: Mô hình dữ liệu miền, giao thức bất đồng bộ `BackendCommand` / `BackendEvent`, bộ chuẩn hóa tìm kiếm tiếng Việt.
- `crates/deplao-backend`: Tầng `tokio` nền, kho lưu trữ `rusqlite`, `BoundedLruCache`, dữ liệu mẫu `MockDemo`, và giao thức `ZaloWebClient` + `ws_listener`.
- `crates/deplao-gui`: Giao diện người dùng 4 vùng chuẩn Zalo PC trên `iced 0.14` (`icons.rs`, `theme.rs`, `views/{nav_rail, sidebar, chat, overlays, auth}`).
- `design-system/zalo-desktop/`: Hồ sơ Design System được thiết lập từ `ui-ux-pro-max`.

## Cách chạy trên Windows 10 / 11

```powershell
# Chạy bản chính thức:
cargo run --release

# (Tùy chọn) Bật tăng tốc phần cứng GPU DirectX 12 / Vulkan cho màn hình độ phân giải cao:
cargo run --release --features gpu
```

## Phím tắt nhanh
| Phím tắt | Chức năng |
| :--- | :--- |
| `Enter` | Gửi tin nhắn |
| `Shift + Enter` | Xuống dòng mới trong ô nhập tin nhắn |
| `Ctrl + K` | Tìm nhanh bạn bè và nhóm trò chuyện |
| `Ctrl + I` | Mở / Đóng cột Thông tin hội thoại bên phải |
| `Esc` | Đóng trình xem ảnh lớn, hộp thoại đang mở, bảng chọn nhãn dán hoặc hủy trả lời |
