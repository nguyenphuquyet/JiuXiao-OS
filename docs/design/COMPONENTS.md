# Ngôn ngữ thiết kế: thành phần nội dung

Mỗi loại dữ liệu có hình dạng riêng; không dồn mọi thứ thành hàng "nhãn – giá trị".
Mã nguồn: `framework/jiuxiao-ui/src/components/settings.rs` (`enum Row`).

## Nền chung

- Nội dung nằm trong thẻ bo góc 18 px, lề trong 18 px, cách nhau 12 px, không đổ bóng.
- Vùng bấm có nền hover bo 12 px. Hàng mở trang con có mũi tên `›`.
- Màu nhấn theo cài đặt của người dùng; chữ phụ dùng màu `muted`.

## Thành phần

| Thành phần | Dùng khi | Cao | Quy tắc |
|---|---|---|---|
| `Legend` | chú giải biểu đồ | 40 | chấm tròn 12 px + tên |
| `Disk` | dung lượng ổ đĩa | 112 | tên máy, còn trống bên trái, đã dùng/tổng bên phải, thanh phân đoạn 12 px |
| `Amount` | một hạng mục của biểu đồ | 48 | chấm màu, tên, dung lượng |
| `App` | ứng dụng | 46 | icon 28 px, tên, phiên bản, `›` |
| `Device` | Wi-Fi, Bluetooth | 56 | huy hiệu tròn 32 px; Wi-Fi có 4 vạch sóng |
| `Slider` | giá trị liên tục (âm lượng) | 80 | rãnh 6 px, núm 18 px, bấm theo bước 5% |
| `Screen` | màn hình | 180 | hình thu nhỏ đúng tỉ lệ, ghi độ phân giải |
| `Check` | chọn một trong nhiều | 48 | dấu ✓ màu nhấn bên phải |

## Màu phân loại dung lượng

Ứng dụng `#E52D25`, Tài liệu `#E8C646`, Hình ảnh `#2C5AE0`,
Nhạc và video `#60C874`, Tệp khác `#565658`. Luôn đi kèm tên, không chỉ dựa vào màu.
