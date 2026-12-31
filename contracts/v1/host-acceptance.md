# Acceptance A1 → B2 (đề xuất, chưa thực thi)

Các bước dưới đây phải chạy qua Host thật (không fake engine).
Dataset fixture chỉ phục vụ test; dấu ✓ chỉ sau evidence exact head.

| ID | Chuẩn bị/lệnh | Kết quả bắt buộc |
|---|---|---|
| A1-01 | create machine, human Black, gửi lại cùng ID/payload | Một match ID, máy White đi đúng một nước, đúng lượt Black; payload khác bị conflict; create từ bàn chuẩn, không nhận FEN/puzzle |
| A1-02 | Local chọn Black trong lượt White / observer cố play / actor giả | Forbidden/illegal theo policy, không state/event đổi, không lộ game khác |
| A1-03 | play hợp lệ rev n; network mất receipt; gửi đúng ID | Rev n+1 chỉ một event; receipt replay cùng nội dung snapshot và clock sample, khác payload = conflict |
| A1-04 | Hai command cạnh tranh rev n; read/engine result cũ | Một commit; stale không sửa DB; không áp kết quả search cũ |
| A1-05 | Restart sau commit ngay trước response, replay | State/history/clock/receipt sau reopen tái dựng cùng nội dung; không tự đi máy hai lần; giữ receipt tới khi xóa |
| A1-06 | Promotion bốn loại; castling / en passant | Chỉ legal move từ snapshot; FEN wire e3/e6 kể cả không bắt được; repetition key chỉ effective EP; SAN/PGN/replay đúng |
| A1-07 | Claim đúng/sai hiện tại và intended, cả Casual/FIDE, timed/untimed; intended illegal | Đúng -> receipt accepted, draw, không đi intended. Casual sai -> invalid_claim, không commit. FIDE sai -> receipt rejected, rev+1, +120000 ms đối thủ nếu timed, đi intended nếu có; offer từ claimant thay offer cũ nếu sau intended (nếu có) đã đủ hai bên đi; nếu chưa thì không offer, vẫn một commit. Intended illegal -> illegal_move. Retry không phạt thêm; auto 5/75, mate ở cuối 75 ưu tiên; nước forced terminal dừng clock và xóa offer |
| A1-08 | Resign, offer trước/sau hai bên đi, decline/accept, đối thủ commit move, chính người offer đi, machine trả lời | Resign là win, hoặc draw reason resignation nếu đối phương không thể mate (FIDE §5.1.2); offer_draw khi chưa đủ hai bên đi -> not_applicable không commit; không agreement sớm; offer tồn tại đến đối thủ trả lời/đi hoặc terminal; không tự accept bởi UI/score; machine Host event, agreement chỉ khi chấp nhận; terminal không legal/claim/offer |
| A1-09 | Flag with/without possible mate; deadline cạnh tranh move; untimed | Outcome theo Host clock, không theo UI; không nhầm timeout_no_possible_mate với dead_position; untimed không timeout; kiểm khả năng mate kể cả thế khóa chưa phủ B1 trước nghiệm thu người thật |
| A1-10 | Casual opt-in undo sau người+máy, Black giữ mở màn máy; pause/resume | Rev tăng, clock khôi phục trước nước bị undo, history đúng; không sửa lịch sử bằng review; undo xóa offer đang mở; pause cả hai đồng hồ, resume từ phần còn lại, local mỗi ghế opt-in được pause; paused không claim/play; không pause nếu chưa opt-in |
| A1-11 | FIDE undo/pause/hint, hoặc Casual chưa opt-in | Forbidden/not_applicable, không sửa ván hay cung cấp gợi ý |
| A1-12 | Review ply 0/current/ngoài range, đóng/mở UI | Read-only, đúng FEN theo rev, không pause hay replay sự kiện khi mở lại |
| A1-13 | Hint ghế sai lượt, đang chạy đổi rev/match, cancel_hint và race result | Chỉ ghế có lượt, clock tiếp tục; cancel ACK cancelled/already_finished, original cancelled khi hủy chủ động, stale_revision khi auto-hủy vì đổi rev/match; unknown/khác actor không hủy; stale result bỏ, không mutation |
| A1-14 | Import PGN hợp lệ/malformed/illegal, biến RAV, retry ID, reopen study, export exact rev | Một study riêng immutable, cùng ID/payload replay, khác payload conflict; warning variations_ignored, get_study đúng quyền; UTF-8 byte limit; round-trip mainline; invalid không import/rank |
| A1-15 | Viewer bị thu hồi quyền trước replay; duplicate ID, xóa ván/study | Không để receipt cũ vượt quyền; retention tới xóa, test qua restart |
| A1-16 | Clock poll song song cùng rev; restart; UI giữ n+2 nhận receipt n+1 hoặc sample cũ cùng rev | sample_seq tăng qua restart, replay giữ sample cũ; UI không rollback rev/clock; thời gian/zero chỉ authoritative server |
| A1-17 | Windows/Linux real entry point, 2 màu × 5 mức, save/reopen | Bằng chứng exact head, run thực; Sovereign chơi hết sức, không điều chỉnh theo sức người chơi; Auto vẫn adaptive. Native GPU/touch/render chưa dựa vào Headless |

Đội B review exact head và Cino quyết định, chưa có Host để xác nhận.
Không mở Web Full, public intake hoặc kho training bởi test này.
