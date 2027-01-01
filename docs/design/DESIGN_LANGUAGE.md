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

## Chưa có
Dialog, Sheet, Tabs đáy, List item, trạng thái hover/nhấn cho component mới.
Các màn hình hiện tại chưa chuyển sang dùng component này.
