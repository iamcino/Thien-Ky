# Thiên Kỳ · Đề xuất wire v1 của đội A

**Trạng thái:** đề xuất A1, chưa khóa. B review giao ước này trước khi nối
Host; Cino quyết định merge. Không thay hoặc gọi giả Rust seam v0, không tạo
engine/Host thứ hai. `wire.schema.json` (JSON Schema 2020-12) là định dạng
truyền đề xuất duy nhất. Không dùng JSON Schema để chứng minh nước hợp lệ.

## 1. Phiên bản, thông điệp và danh tính

- Mỗi request/response có `version: 1`, `type`, `request_id` (1–128
  ký tự ASCII). Reject version lạ, thuộc tính lạ, JSON key trùng, số không
  hữu hạn; revision/số đếm không vượt 2^53−1 để Rust và JS không làm tròn.
  Host trả lỗi transport cho payload không giải mã được/không có request_id
  hợp lệ; chỉ trả `type: error` khi có ID hợp lệ.
- Match ID do Host cấp. Identity do transport bind và không có trường
  actor_id trong payload. `as_side` là **ghế được chọn**, không phải quyền.
  Với local hai người cùng máy, một phiên được cấp hai ghế; với machine,
  người chỉ điều khiển màu mình chọn, engine seat là nội bộ Host. Host kiểm
  lại quyền mỗi request (kể cả replay) và không tiết lộ revision ván khác.
- `create_match` nhận mode local hoặc machine (màu người + Easy/Medium/
  Hard/Auto), policy casual_v1 hoặc fide_2023, đồng hồ có hoặc không.
  White đi trước; khi người chọn Black, Host lên lịch nước White của máy.
  Không có mode online giả. Auto có thể vượt Hard; điểm thực hành/rank
  thuộc hồ sơ B, không nhét Elo giả vào schema.
- Tất cả thời gian quy đổi mili giây nguyên. Đề xuất giới hạn initial 1 ms
  đến 24 h, increment 0 đến 60 phút (B/Cino review). Không có đồng hồ thì
  snapshot.clock = null. Bảo vệ giới hạn kích thước request ở transport
  trước parse; tối đa PGN 262144 ký tự, history giới hạn bằng chính sách
  Host (không cắt history làm sai claim). Tách pagination khi cần theo
  phiên bản mới, không âm thầm bỏ trường.

## 2. Mutation, revision và đọc

| Request | Response | Trách nhiệm |
|---|---|---|
| create_match | receipt | Tạo đúng một ván; scope idempotency theo phiên actor + request_id |
| command | receipt | OK trả snapshot mới, reject không đổi ván |
| get_snapshot | snapshot | Đọc/resume UI sau mở lại, không unpause hoặc thay rev |
| review | review | Đọc FEN theo ply ở rev hiện tại; ply 0 là gốc |
| hint | hint | Kết quả ở đúng match/rev; không tự đi, không sửa trận |
| export_pgn | pgn | Xuất từ đúng rev, không thay ván |
| import_pgn | imported_study | Study riêng, read-only; không tạo live clock hay hồ sơ rank |
| request hợp lệ nhưng thất bại | error | code + current_rev khi được phép đọc; rev null nếu không có/không được xem |

- `command`: play (UCI, bốn chọn promotion), resign, offer_draw,
  answer_draw, claim_draw (intended null hoặc UCI), undo, pause, resume.
  Mọi mutation có expected_rev, request_id, as_side. Host atomically
  commit event/state/clock/receipt; chốt thời điểm nhận lệnh theo monotonic
  clock của Host trước đánh giá flag và move; UI không tự xác định hết giờ.
- Scope idempotency command = match + actor + request_id; payload so
  theo typed fields (gồm as_side + expected_rev). Sau xác thực, lookup
  replay trước stale: cùng payload trả đúng receipt đã commit (kể cả
  snapshot cũ), khác payload -> request_conflict, không commit thêm.
  Khi mất kết nối, retry đúng payload/ID; UI không bao giờ thay ID để
  tự động retry lệnh chưa rõ kết quả. Sau replay, nếu rev thấp hơn cache
  thì không lùi UI; hỏi get_snapshot. Cùng ID tạo ván không tạo ván thứ hai.
  Các lỗi không commit không ghi event hay tăng rev; B chốt retention
  receipt và semantics retry lỗi tạm thời, không hết hạn khi vẫn có khả năng
  lặp mutation.
- rev của một ván tăng đơn điệu qua thay đổi authoritative; không dùng
  ply làm rev; undo không quay lại rev, sau undo move list là lịch sử
  nhánh hiện tại. Khi review chỉ đọc, UI không gửi play từ lịch sử.
  Hints có giới hạn ngân sách/hủy riêng, stale rev hủy, Host kiểm lại UCI
  trên snapshot trước trả, UI bỏ response khác match/rev. Không dùng
  search score cho outcome.
- `controlled_sides` Host tính theo session viewer; không tin dữ liệu
  client. Actor bị thu hồi quyền không được replay receipt. Receipt
  phải không chứa bí mật/metadata cá nhân. Đọc chỉ observer được cấp
  quyền; public Web auth/request limits và input schema cùng nguyên tắc.

## 3. Rules và trạng thái

- Bàn 8×8, a1 gốc. UCI lowercase, SAN/PGN chỉ hiển thị/trao đổi
  (không nhận SAN như command). FEN sáu trường; regex chỉ kiểm cấu trúc,
  không xác nhận số ô, vua, en passant, castling hoặc nước hợp pháp.
  `initial_fen` và history UCI + SAN + fen_after liên tục do Host sinh,
  B kiểm replay đầy đủ; không đoán repetition từ FEN đơn. Import PGN
  kiểm replay mainline hợp lệ; kết quả ghi trong PGN là metadata,
  không phải adjudication cho ván đang chơi. Biến thể/ghi chú/định dạng
  PGN đầy đủ sẽ do B xác nhận, không dùng thông tin không kiểm làm rank.
- Casual cho phép undo/pause/hint **chỉ nếu opt-in lúc tạo**; v1 fide_2023
  bắt buộc tắt cả ba (không giả luật thi đấu). B/Cino chốt hành vi undo
  machine theo lượt cặp và đồng hồ phục hồi; đề xuất undo về lượt người
  trước nước vừa chơi (không xóa nước mở màn White của máy khi người
  Black). Undo không sửa terminal; review study riêng. Pause/resume do
  Host và clock authoritative, không tự pause bằng đóng cửa sổ. Cần
  Cino/B chốt local hai ghế khi từ chối pause/undo; mặc định quyền local
  cùng owner, không áp cho remote.
- Claim ba lần/50 nước riêng từ auto năm lần/75 nước. Claim có
  intended UCI (chưa commit) hoặc null hiện tại, không biến thành play
  khi claim sai; reject invalid_claim. Cần B review quy trình claim sai
  theo FIDE (bao gồm phạt thời gian và nước bắt buộc nếu áp dụng)
  trước khi đóng dấu Tournament: không giả đủ FIDE từ schema.
- Finish reason tách win (checkmate, resignation, timeout) và draw
  (stalemate, dead_position, timeout_no_possible_mate, agreement,
  threefold_claim, fifty_move_claim, fivefold_repetition,
  seventy_five_move_rule). Host xét khả năng mate và ưu tiên mate ở
  nước thứ 75. Không dùng timeout đồng nghĩa auto win. Terminal snapshot
  không legal_moves/claim/offer, clock dừng. Pause giữ legal list để UI
  xem, Host từ chối play khi paused. B kiểm history/rev, side, clock,
  draw window/hợp lệ claim, outcome; JSON Schema không thay logic.

## 4. Kiểm nhận A1

```sh
python -m pip install -r contracts/v1/requirements.txt
python tools/test_wire_v1.py -v
cargo test --locked --workspace
```

- Fixtures `positive.json` và `negative.json` là ví dụ wire tổng hợp
  (một số snapshot cố ý rút gọn danh sách nước, **không phải** output
  Host hoặc bài kiểm luật). Không bỏ fixture cũ khi thay schema; thay phi
 ên bản nếu làm mất tương thích sau chốt. `test_fixture_directions`
  kiểm request/response không nhập nhằng. CI Linux chạy schema trước
  build matrix Linux/Windows; chưa tuyên bố CI đã chạy trên remote.
- `host-acceptance.md` là cửa nghiệm thu semantic cùng đội B. Chưa có
  Host chạy được nên không chuyển checklist thành các test giả.
- Câu hỏi sign-off: giới hạn thời gian/size; scope + retention receipts;
  thao tác claim sai FIDE; quy tắc undo/đồng hồ trong Casual; PGN import
  read-only + policy variations; hint/review authorization và clock.
  A/B chốt bằng review trước implementation/seal. Rust v0 giữ nguyên
  tới lúc thống nhất; v1 adapters triển khai trên seam đã duyệt.
