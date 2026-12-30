# Thiên Kỳ · Đề xuất wire v1 của đội A

**Trạng thái:** đề xuất A1, đã sửa theo review đội B ngày 30/12/2026,
chưa khóa. B review lại exact head trước khi nối Host; Cino quyết định
merge. Không thay Rust seam v0, không dựng engine/Host thứ hai.
`wire.schema.json` (JSON Schema 2020-12) là định dạng truyền đề xuất
duy nhất. JSON Schema kiểm cấu trúc, không chứng minh nước hợp lệ.

## 1. Phiên bản, thông điệp và danh tính

- Mỗi request/response có `version: 1`, `type`, `request_id` (1–128
  ký tự ASCII). Reject version lạ, thuộc tính lạ, JSON key trùng, số không
  hữu hạn. Mọi số trên wire là **token số nguyên không âm**, không nhận
  biểu diễn phân số/số mũ như `1.0` hay `1e0`, kể cả `version`;
  không nhận `-0`. Revision/số đếm không vượt 2^53−1 để Rust và JS
  không làm tròn. JSON Schema không phân biệt token 1/1.0, parser kiểm
  trước khi chuyển đổi giá trị (fixture parser minh họa). Host trả lỗi
  transport nếu không giải mã được/không có request_id hợp lệ; chỉ trả
  `type: error` khi có ID hợp lệ.
- Match ID do Host cấp. Identity do transport bind; không có actor_id
  trong payload. `as_side` là **ghế được chọn**, không phải quyền.
  Local hai người cùng máy: một phiên được cấp hai ghế. Machine: người
  chỉ điều khiển màu mình chọn; engine seat nội bộ Host. Kiểm lại quyền
  mỗi request (kể cả replay), không tiết lộ revision ván khác.
- `create_match` bắt đầu từ bàn cờ vua chuẩn, nhận mode local hoặc
  machine (màu người + Easy/Medium/Hard/Auto/Sovereign), policy casual_v1 hoặc
  fide_2023, đồng hồ có hoặc không. White đi trước; người chọn Black,
  Host lên lịch nước White của máy. Không có mode online giả. Auto có
  thể vượt Hard; profile/rank thuộc B, không nhét Elo giả vào schema.
  Cino chốt 31/12/2026 thêm mức cao nhất **Thiên Vương / Celestial Sovereign**
  (menu EN: Sovereign), wire **`sovereign`**: máy chơi hết sức, không
  nhường và không điều chỉnh theo sức người chơi. B quyết định engine/budget
  trong phạm vi tài nguyên ván; không đổi luật hay các giá trị wire cũ
  `easy`, `medium`, `hard`, `auto`. Không coi fixture là bằng chứng
  đã có engine Sovereign. B review và cập nhật Host/engine trước khi bật
  mức này trên giao diện kết nối thật.
- **Cờ thế không thuộc wire v1 chơi ván này.** Cino đã chốt ngày
  30/12/2026 làm contract riêng cho puzzle (FEN + history + mục tiêu).
  Không thêm FEN vào create_match; Study PGN chỉ đọc không thay puzzle.
  Hai đội không chờ puzzle để triển khai Host v1.
- Thời gian quy đổi mili giây nguyên. Initial 1 ms đến 24 h, increment
  0 đến 60 phút (đã thống nhất A/B). Không đồng hồ thì snapshot.clock =
  null. Giới hạn kích thước request ở transport trước parse. PGN tối đa
  **262144 byte UTF-8 sau decode JSON**, không theo số ký tự; maxLength
  chỉ lọc cấu trúc, parser kiểm byte. Không cắt history làm sai claim.
  Tách pagination khi cần theo phiên bản mới.

## 2. Mutation, revision và đọc

| Request | Response | Trách nhiệm |
|---|---|---|
| create_match | receipt | Tạo đúng một ván; scope idempotency actor + operation + request_id |
| command | receipt | Mutation hợp lệ trả snapshot + claim_result; reject không commit, trừ việc claim FIDE đã được xét và bị bác là receipt |
| get_snapshot | snapshot | Đọc sau mở lại, không unpause hoặc thay rev |
| review | review | Đọc FEN theo ply ở rev hiện tại; ply 0 là gốc |
| hint | hint | Chỉ ghế đang có lượt, đúng match/rev; đồng hồ vẫn chạy, không đi nước |
| cancel_hint | hint_cancelled | Hủy hint của chính actor/match theo target_request_id; không sửa ván |
| export_pgn | pgn | Xuất từ đúng rev, không thay ván |
| import_pgn | imported_study | Mainline read-only, idempotent, ghi variations_ignored |
| get_study | study | Đọc lại study đã lưu qua study_id, không tạo mới |
| request hợp lệ nhưng thất bại | error | code + current_rev khi được phép đọc; rev null nếu không có/không được xem |

- `command`: play (UCI, bốn chọn promotion), resign, offer_draw,
  answer_draw, claim_draw (intended null hoặc UCI), undo, pause, resume.
  Mọi mutation có expected_rev, request_id, as_side. Host atomically
  commit event/state/clock/receipt; chốt thời điểm nhận lệnh theo monotonic
  clock trước đánh giá flag và move. UI không tự xác định hết giờ.
- Scope idempotency command = match + actor + request_id; payload so
  theo typed fields (gồm as_side + expected_rev). Sau xác thực, lookup
  replay trước stale: cùng payload trả **cùng nội dung** receipt đã commit,
  kể cả snapshot và clock sample cũ; khác payload -> request_conflict,
  không commit thêm. B có thể lưu receipt compact và tái dựng từ event
  (cùng nội dung logic, không yêu cầu byte hoặc thứ tự JSON key giống).
  Event phải giữ cả clock sample cũ của receipt; không sinh sample mới
  cho replay. Giữ mapping/event tối thiểu
  đến khi ván bị xóa. Create và import idempotent theo actor + operation
  + request_id: tạo đúng một match/study, giữ mapping đến khi xóa.
  Lỗi trước commit không tạo event hay tăng rev; lỗi tạm thời không
  được tự sinh ID mới khi không biết kết quả. Khi mất kết nối retry đúng
  payload/ID; sau replay, nếu rev thấp hơn cache thì không lùi UI.
- rev tăng đơn điệu qua thay đổi authoritative; không dùng ply làm rev,
  undo không quay lại rev, move list theo nhánh hiện tại. Riêng
  `clock.sample_seq` là marker nguyên, tăng đơn điệu theo match qua
  mọi sample mới **kể cả restart** ở cùng rev. Host có thể cấp range bền
  trước crash thay vì ghi mỗi poll; không dùng wall clock hoặc raw
  monotonic ticks của process cũ. UI sắp thứ tự trước theo rev, rồi
  sample_seq cùng rev; bỏ clock cũ. Clock interpolation chỉ hiển thị,
  Host vẫn authoritative. Không clock thì marker không có (clock null).
- `receipt.claim_result`: null cho command khác/create; accepted hoặc
  rejected khi Host xét claim. Accepted phải là draw claim tương ứng;
  receipt có outcome threefold_claim/fifty_move_claim cũng phải có
  accepted (chiều ngược lại). Rejected chỉ với FIDE (xem §3). Invalid request/illegal intended không
  phải claim đã được xét, vẫn error không commit.
- Review chỉ đọc, UI không gửi play từ lịch sử. Hints chỉ cho ghế đang
  có lượt và policy cho phép; search giới hạn ngân sách/hủy riêng, clock
  **vẫn chạy**. Rev/match thay đổi thì tự hủy, original trả stale_revision
  (khác hủy chủ động: cancelled). Host kiểm lại UCI trên snapshot
  trước trả; UI bỏ response khác match/rev. Không dùng score cho outcome.
  `cancel_hint` có match_id và target_request_id của hint đang chạy,
  request_id riêng cho lệnh hủy. Scope cùng actor/match, không cho hủy
  hint ghế khác. ACK status cancelled (hint đang chạy bị hủy, original
  kết thúc error cancelled) hoặc already_finished (đã hoàn thành, không
  hồi lại); unknown/không có quyền -> not_found/forbidden không lộ
  nội dung. Hủy lặp không tái chạy, không mutate rev. Nếu result đến
  trước ACK nhưng UI đã hủy local thì bỏ result. Không cần giữ hint
  qua restart; không tự tạo mutation khi hủy.
- `controlled_sides` do Host tính theo session viewer, không tin client.
  Actor bị thu hồi quyền không replay receipt. Receipt không chứa bí
  mật/metadata cá nhân. Đọc/review/get_study chỉ viewer được cấp quyền;
  public Web auth/request limits và schema cùng nguyên tắc.

## 3. Rules và trạng thái

- Bàn 8×8, a1 gốc. UCI lowercase, SAN/PGN chỉ hiển thị/trao đổi
  (không nhận SAN như command). FEN sáu trường; regex kiểm cấu trúc,
  không xác nhận số ô, vua, en passant, castling hoặc nước hợp pháp.
  **Quy ước FEN wire:** sau tốt đi hai ô, ghi ô bị vượt qua kể cả khi
  đối phương không bắt được (e2e4 -> e3; e7e5 -> e6); nước khác ghi "-".
  Repetition key của Host chỉ tính quyền en passant thực sự có thể
  bắt hợp lệ; UI không so FEN để suy ra repetition. `initial_fen` và
  history UCI + SAN + fen_after liên tục do Host sinh, B kiểm replay.
- PGN import chỉ mainline; replay hợp pháp, kết quả PGN metadata không
  phải adjudication ván live. Không dùng variant không kiểm cho rank.
  Nếu bỏ qua biến RAV, trả variations_ignored=true trong cả import và
  đọc lại study để UI báo người dùng. Study immutable, scope đọc
  actor, idempotency & retention như trên; không tạo live clock.
- Casual undo/pause/hint chỉ nếu opt-in lúc tạo; fide_2023 bắt buộc tắt
  cả ba. Undo machine về lượt người trước nước vừa chơi; người Black
  giữ nước mở màn máy White. Clock khôi phục giá trị trước nước bị undo
  (cặp nước nếu machine); xóa đề nghị hòa còn mở, không sửa terminal.
  Review study riêng.
  Pause/resume do Host và clock authoritative; khi pause dừng cả hai
  đồng hồ, khi resume tiếp tục từ giá trị còn lại. Không tự pause khi
  đóng cửa sổ. Local cùng owner: cả hai ghế được pause/resume khi đã
  opt-in; không áp cho remote.
  Paused giữ legal list để xem, nhưng Host từ chối play/claim, không
  cho claimable list hoặc intended claims. Không pause nếu policy tắt.
- Claim ba lần/50 nước riêng từ auto năm lần/75 nước. Host cung cấp
  `claimable_draws` hiện tại và `claimable_intended_draws` (mỗi phần tử
  {uci, reason}), tính cho side_to_move. UI chỉ dùng để gợi ý; Host
  luôn revalidate claim kể cả lúc danh sách đã thay đổi.
- **Claim theo FIDE 2023 §9.1.2.3, §9.5:** sau kiểm quyền/lượt/rev/flag,
  kiểm nước intended nếu có; intended không hợp lệ -> illegal_move,
  không commit. Correct claim -> receipt accepted, hòa ngay, không đi
  intended. Nếu sai: casual_v1 -> invalid_claim, không commit; fide_2023
  -> receipt rejected. FIDE claim cũng là đề nghị hòa khi đủ điều kiện
  §5.2.3 dưới đây. Sai thì cộng 120000 ms cho đối thủ nếu có đồng hồ,
  đồng thời bắt buộc đi intended hợp lệ nếu có, theo clock/move luật Host.
  Chỉ sau nước intended (nếu có), khi cả hai bên đã đi ≥1 nước thì đặt
  offer của bên claim, thay offer cũ nếu có; nếu chưa đủ hai bên đi thì
  không đặt offer. Không intended: cùng lượt tiếp tục; nếu untimed vẫn
  commit một event claim và tăng rev, kể cả không đặt offer. Host xử lý
  clock/claim atomically (tạm dừng nội bộ khi xét rồi tiếp tục, không
  public paused). Nếu nước bắt buộc
  kết thúc ván, outcome terminal ưu tiên, xóa offer, clock dừng.
  Không gửi lại claim với request_id mới để nhận phạt hai lần.
  Nguồn: [FIDE Laws of Chess 2023](https://handbook.fide.com/chapter/e012023).
- **Đề nghị/thỏa thuận hòa (§5.2.3):** ván chơi từ bàn chuẩn chỉ cho
  offer_draw hoặc outcome agreement khi cả Trắng và Đen đã đi ít nhất
  một nước (history nhánh hiện tại có ≥2 ply). Nếu chưa đủ, offer_draw
  trả not_applicable, không commit; answer_draw không có offer hợp lệ
  cũng not_applicable. Schema từ chối snapshot offer/agreement sớm.
  Draw offer không rút lại; hết hiệu lực khi đối thủ accept/reject
  hoặc commit nước hợp lệ tiếp theo của đối thủ, hoặc ván kết thúc.
  Không hết chỉ vì chính người đề nghị đi nước; claim sai có intended
  của claimant vẫn giữ offer đến khi đối thủ đáp. UI không giả việc
  chạm quân là commit. V1 không có điều lệ sự kiện cấm đề nghị hòa;
  đề nghị đối ứng phải chọn accept/reject, không tự suy ra hòa.
  Riêng claim sai FIDE hợp lệ thay offer cũ bằng offer mới của bên
  claim (nếu đủ điều kiện); không còn được accept offer cũ.
  Máy trả lời bằng event Host riêng, theo policy B đã kiểm:
  mặc định từ chối nếu chưa có policy được duyệt, không tự vẽ win/draw;
  acceptance rõ ràng mới thành agreement, không ép dàn xếp. B đã chốt
  quy tắc claim ngược chiều như trên trong re-review lần 2.
- Finish reason tách win (checkmate, resignation, timeout) và draw
  (stalemate, dead_position, timeout_no_possible_mate, agreement,
  threefold_claim, fifty_move_claim, fivefold_repetition,
  seventy_five_move_rule, resignation). Theo FIDE §5.1.2, resignation
  thường là win nhưng là draw nếu đối phương không thể chiếu hết qua
  bất kỳ chuỗi nước hợp lệ nào. Cùng reason, khác outcome.type, như
  `tk-rules` B1. Host xét khả năng mate và ưu tiên mate ở nước thứ 75.
  Không timeout khi không có clock, kể cả draw; terminal không
  legal_moves/claim/offer, clock dừng, paused=false.
  Schema chặn các trường hợp policy/terminal có thể kiểm cấu trúc; Host
  kiểm history/rev, side, clocks, offer window, claim và outcome.

## 4. Kiểm nhận A1

```sh
python -m pip install -r contracts/v1/requirements.txt
python tools/test_wire_v1.py -v
cargo test --locked --workspace
```

- Fixtures `positive.json` và `negative.json` là ví dụ wire tổng hợp:
  snapshot rút gọn danh sách nước, **không phải** output Host hoặc
  bài kiểm luật. Không bỏ fixture cũ khi thay schema; thay phiên bản
  nếu làm mất tương thích sau chốt. Test kiểm request/response không
  nhập nhằng, đủ mọi error_code và từng cặp outcome.type/finish reason,
  token số nguyên và byte UTF-8 của PGN. Wire CI workflow độc lập chỉ
  trigger khi contracts/v1/**, tools/test_wire_v1.py hoặc workflow đó đổi; có
  manual dispatch. Rust CI giữ gate riêng, không phụ thuộc wire job.
- `host-acceptance.md` là cửa nghiệm thu semantic cùng đội B. Chưa
  có Host chạy được, không chuyển checklist thành test giả.
- Review B vòng 2 xác nhận cả 14 điểm vòng 1, clock sample, replay,
  cancel race, undo và policy máy. A bổ sung §5.2.3 và các ghi chú B
  chốt; B cần re-review exact head mới, không seal trước sign-off.
  Rust v0 giữ nguyên; v1 adapters triển khai trên seam đã duyệt.
