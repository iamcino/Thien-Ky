# Acceptance A1 → B2 (đề xuất, chưa thực thi)

Các bước dưới đây phải chạy qua Host thật (không fake engine).
Dataset fixture chỉ phục vụ test; dấu ✓ chỉ sau evidence exact head.

| ID | Chuẩn bị/lệnh | Kết quả bắt buộc |
|---|---|---|
| A1-01 | create machine, human Black, gửi lại cùng ID/payload | Một match ID, máy White đi đúng một nước, đúng lượt Black; payload khác bị conflict |
| A1-02 | Local chọn Black trong lượt White / observer cố play / actor giả | Forbidden/illegal theo policy, không state/event đổi, không lộ game khác |
| A1-03 | play hợp lệ rev n; network mất receipt; gửi đúng ID | Rev n+1 chỉ một event; receipt cũ byte-equivalent theo JSON canonical; retry payload khác = conflict |
| A1-04 | Hai command cạnh tranh rev n; read/engine result cũ | Một commit; stale không sửa DB; không áp kết quả search cũ |
| A1-05 | Restart sau commit ngay trước response, replay | State/history/clock/receipt sau reopen không đổi; không tự đi máy hai lần |
| A1-06 | Promotion bốn loại riêng; castling / en passant theo rules B | Chỉ legal move từ snapshot; SAN/PGN và FEN replay đúng; illegal không commit |
| A1-07 | Claim ba lần/50 hiện tại và intended, claim sai, auto 5/75, mate ở cuối 75 | Đúng rules B và policy FIDE đã chốt; không biến claim sai thành play ngoài luật |
| A1-08 | Resign, draw offer/decline/accept, terminal check | Finish reason đúng; terminal ngừng clock/legal/offer; request tiếp = finished |
| A1-09 | Flag with/without possible mate; deadline cạnh tranh move | Outcome theo Host clock, không theo UI; không nhầm timeout_no_possible_mate với dead_position |
| A1-10 | Casual opt-in undo sau người+máy, Black giữ mở màn máy; pause/resume | Rev tăng, history nhánh đúng, clock theo policy B đã chốt; không sửa lịch sử bằng review |
| A1-11 | FIDE undo/pause/hint, hoặc Casual chưa opt-in | Forbidden/not_applicable, không sửa ván hay cung cấp gợi ý |
| A1-12 | Review ply 0/current/ngoài range, đóng/mở UI | Read-only, đúng FEN theo rev, không pause hay replay sự kiện khi mở lại |
| A1-13 | Hint đang chạy, đổi rev/match hoặc cancel | Stale result bị bỏ, không mutation; mới chỉ hợp lệ cho đúng vị trí |
| A1-14 | Import PGN hợp lệ và malformed/illegal; export game exact rev | Imported study riêng không ảnh hưởng trận/rank; invalid không import; round-trip legal history |
| A1-15 | Viewer bị thu hồi quyền trước replay; expired/duplicate ID | Không để receipt cũ vượt quyền; retention/idempotency được test qua restart |
| A1-16 | Clock poll, nhiều view; UI giữ snapshot n+2 nhận receipt n+1 | Không rollback UI; thời gian/zero chỉ authoritative server |
| A1-17 | Windows/Linux real entry point, 2 màu × 3 cấp, save/reopen | Bằng chứng exact head, run thực; native GPU/touch/render chưa dựa vào Headless |

Chốt contract A/B và Cino trước khi biến tiêu chí chưa quyết thành code.
Không mở Web Full, public intake hoặc kho training bởi test này.
