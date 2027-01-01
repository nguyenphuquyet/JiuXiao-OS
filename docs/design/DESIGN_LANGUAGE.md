# Design language (lấy cảm hứng từ HarmonyOS NEXT)

## Nguyên tắc
- Nội dung là chính: nền xám nhạt, thẻ không viền, không đổ bóng.
- Bo tròn mềm: nút và thanh trượt dạng viên nhộng, thẻ 20 px.
- Một màu nhấn; phân cấp chữ bằng độ trong suốt 90 / 60 / 40%.
- Chuyển động ngắn, không nảy (theo `jiuxiao_core::motion`).

## Token
| Nhóm | Giá trị |
|---|---|
| Brand / Success / Warning / Danger | `#0A59F7` / `#64BB5C` / `#ED6F21` / `#E84026` |
| Nền sáng / tối (panel) | `#F1F3F5` / `#202224` |
| Chữ | 12, 14, 16, 20, 30 |
| Khoảng cách | 4, 8, 12, 16, 24, 32 |
| Bo góc | check 6, field 16, card 20 |
| Chiều cao control | 28, 40 |

Mã nguồn: `tokens::harmony`, `themes::palette`.

## Component (`controls::harmony`)
Button (Emphasized, Normal, Text, Danger, disabled), Switch, Checkbox, Radio,
Slider, Progress, Segmented, Text field, Card, Toast và toàn bộ nhóm cơ bản.
Xem `COMPONENT_STATUS.md`.

## Tương tác, chuyển động, material, trợ năng
| Phần | Mã nguồn | Ghi chú |
|---|---|---|
| Widget có hover/nhấn/focus/bàn phím | `controls::widgets` | Button, glyph button, switch, checkbox, radio, slider, text field, segmented, tab bar, list item, playback, hộp thoại xác nhận |
| Animation | `controls::anim` | Tween theo `MotionTokens`, tôn trọng giảm chuyển động |
| Material (CPU) | `controls::material` | Đổ bóng, blur nền, saturation, tint, noise |
| AT-SPI | `framework/jiuxiao-a11y` | AccessKit |
| Dữ liệu hệ thống | `framework/jiuxiao-system` | Notifications, MPRIS, file gần đây, thùng rác, dung lượng đĩa |
| QML | `framework/jiuxiao-ui/qml` | `JxButton`, `JxSwitch`, `JxCheckBox`, `JxSlider`, `JxTextField`, `JxCard` |

App dùng các phần trên: `applications/center` (`jiuxiao-center`).

## Chưa có
- Phần lớn hàm vẽ trong `controls` chưa có bản widget và chưa được app nào dùng.
- Shell, Settings, File Manager, Viewer, Terminal chưa chuyển sang widget mới và chưa có AT-SPI.
- Server thông báo chỉ chạy khi cửa sổ Center đang mở: đóng cửa sổ là mất lịch sử,
  và không có popup ngoài cửa sổ.
- Material chỉ làm mờ nội dung của chính cửa sổ, không mờ được cửa sổ phía sau.
- Screen reader chưa đặt được giá trị slider hay gõ vào ô nhập; toạ độ node là toạ độ trong cửa sổ.
- `jiuxiao-center` chưa nhập chữ, chưa dùng GPU.
