# Dép Lào Desktop (`clone-deplao`) 🦀

Ứng dụng **Zalo Desktop cá nhân siêu nhẹ** viết thuần bằng **Rust** (`iced 0.14` + `tokio` + `rusqlite`), tối ưu đặc biệt cho **Windows 10 / 11** và bộ gõ tiếng Việt **UniKey / EVKey**.

## Điểm nổi bật
- **Siêu nhẹ RAM (~7 – 20 MB)**: Mặc định sử dụng software renderer `tiny-skia` kết hợp *Reactive Rendering* (0% CPU khi nghỉ), giới hạn tối đa 60 tin nhắn đang mở trên RAM và `BoundedLruCache` 16 ảnh thu nhỏ (lịch sử đầy đủ lưu trong SQLite cục bộ).
- **Hiển thị & Gõ Tiếng Việt mượt tuyệt đối**:
  - Sử dụng trực tiếp font mặc định của hệ điều hành (`Segoe UI` + `Segoe UI Emoji` trên Windows, tốn 0 KB nhúng font) kết hợp `advanced-shaping`.
  - Tương thích hoàn toàn cơ chế bắn phím `Backspace + Unicode` của **UniKey / EVKey** (cả *Unicode dựng sẵn NFC* lẫn *Unicode tổ hợp NFD*).
- **Đầy đủ tính năng dùng hàng ngày**:
  - **Đăng nhập QR Code trực tiếp trong cửa sổ** (hỗ trợ cả kết nối `Zalo Thật (QR Live)` lẫn `Giả lập (Mock Demo)` ngoại tuyến + nạp Cookie/IMEI nâng cao).
  - **Tìm kiếm tiếng Việt thông minh** không phân biệt dấu (`"dak lak"` khớp `"Đắk Lắk"`), lọc theo *Tất cả / Chưa đọc / Nhóm*.
  - **Đa phương tiện & Tương tác**: Văn bản nhiều dòng, Trả lời trích dẫn (*Reply Quote*), Thả 6 cảm xúc chuẩn Zalo (`❤️ 👍 😆 😮 😢 😡`), Sticker Popover tự giải phóng RAM, Gửi Tệp & Ảnh, Xem ảnh lớn *Lightbox*, Dán ảnh chụp màn hình từ Clipboard.
  - **Quản lý Nhóm**: Nhắc tên `@mention` / `@All`, Ghim tin nhắn, Bảng thông tin nhóm đóng/mở (*Group Info Drawer*), Tạo nhóm mới, Bổ nhiệm/Gỡ Phó nhóm, Thêm/Mời thành viên rời nhóm.
  - **Bảo vệ tài khoản Zalo**: Tích hợp giải thuật mật mã `ParamsEncryptor`, `AES-CBC`, `AES-GCM` (16-byte Nonce) trên WebSocket, và tự động ngắt an toàn khi phát hiện mở trùng phiên Zalo Web (`cmd = 3000`).

## Cấu trúc Cargo Workspace
- `crates/deplao-core`: Kiểu dữ liệu miền thuần Rust, giao thức Actor `BackendCommand` / `BackendEvent`, bộ chuẩn hóa tìm kiếm tiếng Việt.
- `crates/deplao-backend`: Tầng bất đồng bộ `tokio`, lưu trữ cục bộ SQLite (`rusqlite` bundled), `BoundedLruCache`, bộ giả lập `MockDemo`, và giao thức `ZaloWebClient` + `ws_listener`.
- `crates/deplao-gui`: Giao diện người dùng `iced 0.14` theo kiến trúc Elm + hệ thống giao diện Dark Mode.

## Cách chạy trên Windows 10 / 11

```powershell
# Chạy bản tối ưu siêu nhẹ (mặc định tiny-skia CPU ~10-18 MB RAM):
cargo run --release

# (Tùy chọn) Bật tăng tốc phần cứng GPU DirectX 12 / Vulkan:
cargo run --release --features gpu
```

## Phím tắt tiện dụng
| Phím tắt | Chức năng |
| :--- | :--- |
| `Enter` | Gửi tin nhắn ngay |
| `Shift + Enter` | Xuống dòng mới trong ô soạn thảo |
| `Ctrl + K` | Nhảy nhanh con trỏ vào ô Tìm kiếm hội thoại |
| `Ctrl + I` | Đóng / Mở cột Thông tin hội thoại & Quản lý nhóm |
| `Esc` | Đóng lần lượt Lightbox ảnh, Hộp thoại tạo nhóm, Khung Sticker, hoặc Hủy trả lời |
