# Thiên Kỳ · Giao ước cờ thế puzzle-v1 (đề xuất Đội A)
**02/01/2027 – chờ Đội B review exact head, Cino quyết định merge.** Giao
ước riêng, không thay schema/fixture/ý nghĩa lệnh của [wire v1 chơi
ván](../v1/README.md). Không có implementation, kho production, migration
hoặc game runtime trong PR này. Cino chốt mate 2–5 **nước của bên giải**,
sai báo ngay và giải lại; kho tự tìm + Lichess ngay đợt đầu, ưu tiên
Khó/mate 4–5, mọi thế qua solver và kiểm độc lập của Thiên Kỳ. Catalogue
có thể vượt 300, không giới hạn cứng 300.

## 1. Catalogue, nguồn và proof (B)
- Cờ vua thường, vị trí hợp lệ theo tk-rules, FEN đủ 6 trường ở **lúc
  người giải đi trước**; không mặc định Trắng. FEN gốc là điểm bắt đầu bài
  thế độc lập, không giả lịch sử ván nguồn. Castling, en passant thực sự
  hợp lệ, phong cấp, halfmove, lặp trong nhánh của bài đều tính theo luật;
  mọi hòa tự động, stalemate/dead position hay quyền hòa mà phòng thủ dùng
  để tránh mate khiến proof thất bại. Không đủ dữ liệu hoặc không kiểm được thì bỏ ứng viên. Loại từ
  đầu mọi ứng viên có halfmove gốc đủ cao để có thể chạm mốc 50 nước
  trong ngân sách 2N−1 ply (halfmove + 2N−1 >= 100); không reset counter
  để hợp thức hóa ứng viên.
- N là khoảng mate ép buộc **ngắn nhất** theo phòng thủ tối ưu tại gốc
  (2≤N≤5, tức 3/5/7/9 ply dài nhất). Không dùng điểm MateIn/PV làm proof.
  Node bên giải tồn tại ≥1 nước hợp lệ dẫn đến mate trong ngân sách;
  node phòng thủ **mọi** cách đỡ hợp lệ phải còn mate trong ngân sách,
  kể cả quyền hòa nếu có. Nước dẫn tới mate sớm hơn trong nhánh cũng đúng.
  B chạy phép kiểm độc lập từ dữ liệu đã chuẩn hóa, không chỉ replay PV
  engine. Hết tài nguyên/unknown thì không nhận bài.
- Tự tìm: giữ version/hash generator, engine/solver/checker, seed/input
  và digest proof nội bộ. Lichess: chỉ nguồn [database export puzzles
  CC0](https://database.lichess.org/#puzzles); giữ PuzzleId, bản dump/ngày
  và checksum, FEN nguồn, setup move, proof/checker version nội bộ.
  **FEN CSV là trước nước dẫn vào bài**: validate và áp dụng UCI đầu tiên
  trong Moves vào FEN, FEN sau đó mới là gốc công khai; UCI thứ hai bắt đầu
  lời giải nguồn, chỉ gợi ý ứng viên, không phải proof. Theme mateIn2–5,
  rating/popularity chỉ dùng lọc/ưu tiên; Khó do engine B đo, không dùng
  rating Lichess làm điểm Thiên Kỳ, chưa đo với người thật.
- Dedupe theo đúng bốn thành phần: quân trên bàn, bên đi, quyền nhập
  thành hợp lệ, ô en passant nếu có nước bắt en passant **hợp lệ** (nếu
  không thì "-"). Bỏ halfmove/fullmove khỏi khóa; vẫn giữ đủ FEN và
  kiểm proof trên FEN thực sự phát hành. Hai bản khác bộ đếm hoặc khác
  nguồn không được tạo hai ID/tính điểm hai lần. Trùng thì một ID bất
  biến và hợp nhất sources; chọn FEN đại diện trước phát hành, không
  đổi gốc/mate_in/difficulty của ID đã phát hành. Độ khó và điểm gốc
  cố định; không phát hành lại cùng khóa với ID khác. Thế rút khỏi
  catalogue không xuất hiện trong list/không chọn mới, nhưng lịch sử,
  solved_count và total_points (best_points) vẫn giữ; không cấp lại ID
  cho khóa đã rút. Record cũ và receipt vẫn đọc được; nếu proof không
  còn khả dụng thì không xét nước/retry mới (unavailable, không commit).
  ID opaque dạng pz-, không dùng trực tiếp ID/URL Lichess trước reveal.
  Match ID puz- phân biệt ván thường, Host cấp chứ không phải UI.
- Metadata công khai: puzzle_id, fen, solver_side, mate_in,
  difficulty easy/medium/hard, sources (tk_engine, lichess, hoặc cả hai).
  Không solution, answer list, best move/PV, proof tree, source row có
  Moves hoặc game URL. source_refs chứa upstream ID chỉ khi reveal đã
  được chủ động yêu cầu (Lichess: PuzzleId; tk_engine: upstream_id null,
  truy nguyên generator qua metadata nội bộ); Web offline engine/DB không phải ranh giới bảo
  mật chống người dùng tự đọc binary/bộ nhớ. Không dùng điểm luyện
  offline cho rank online.

## 2. Transport / pagination

Dùng envelope version:1, request_id/actor bind, ID ASCII và token nguyên
JS-safe của core wire v1. Schema extension tham chiếu kiểu chung từ core
theo URI local (không truy cập mạng); không thêm FEN vào create_match,
không thêm mode puzzle vào settings ván thường. Dispatcher xác thực actor
và nhận diện puz-; command/play và get_snapshot giữ **exact payload** core.
PuzzleClient riêng cùng exchange, không đưa puzzle ID vào MatchClient ván
thường, không bypass journal. Host cũ trả invalid_request/not_found theo
core; capability puzzle chưa có thì UI disable, không giả fixture thật.

| Request | Reply | Trách nhiệm |
|---|---|---|
| list_puzzles | puzzle_page | Read; difficulty null hoặc easy/medium/hard, solved all/solved/unsolved, page_size 1–50, cursor null đầu trang |
| select_puzzle | puzzle_receipt (selected) | mở attempt hiện có hoặc tạo đúng một lần |
| get_snapshot | puzzle_snapshot | Read theo match_id puz-, không tạo attempt |
| command (command.type=play) | puzzle_receipt (correct/wrong/solved) | **không đổi** payload core: match_id, expected_rev, as_side, command.uci |
| puzzle_hint | puzzle_hint | mutation level piece/move, snapshot + một gợi ý |
| puzzle_solution | puzzle_solution | mutation chỉ khi chủ động xem lời giải |
| puzzle_retry | puzzle_receipt (retried) | mutation bắt đầu từ gốc, tăng attempt |
| request thất bại trước commit | error | đúng code và shape core; current_rev null nếu không có/quyền đọc |

Cursor opaque ghi khóa của item cuối, gắn catalog_version + actor +
filter + page_size, **không gắn progress_rev**. Keyset pagination: thứ tự
(easy→medium→hard nếu không lọc, mate_in giảm dần, puzzle_id tăng dần);
trang tiếp chỉ lấy key lớn hơn key cuối theo thứ tự này, rồi áp dụng
filter hiện tại. Tiến độ đổi (kể cả mở lần đầu, hint, solve) không làm
cursor stale; không trùng/hụt các item có membership không đổi. Với lọc
solved/unsolved, item đổi membership trước cursor chỉ xuất hiện sau khi
tải lại từ đầu, item đổi phía sau cursor theo filter ở lúc đọc. UI có
thể refresh từ null khi cần danh sách mới, không bắt buộc vì progress.
Catalog đổi version làm cursor stale_revision/current_rev:null; UI tải
lại từ null. Cursor sai hoặc sai actor/filter/page_size invalid_request
không lộ data. Mỗi page đọc items, totals và progress_rev đồng nhất. Reply có
catalog_version, progress_rev monotonic per actor, metadata + progress,
next_cursor null trang cuối, total_matching, solved_count và total_points
toàn bộ tiến độ actor, gồm lịch sử thế đã rút (không phải tổng của trang/filter). Giới hạn trang
trước query, không trả proof. Dấu solved, best points, nguồn, mate-in và
độ khó. Lọc/trang không tính lần giải.

## 3. Authoritative attempt / move validation

- Mỗi actor+puzzle_id có một progress record và match_id ổn định.
  Select đầu attempt=1 rev=0; select ID mới mở đúng attempt gần nhất
  active/failed/solved/revealed, không tăng attempt/reset penalty. Retry
  rõ ràng tăng attempt và rev, reset về FEN gốc. Mất receipt select thì
  replay cùng ID/payload kể cả restart. Record, cấp ID, receipt atomic.
- Snapshot: metadata gốc, FEN hiện tại, history chỉ các nước **đã nhận**
  (UCI/SAN/fen_after/ply từ gốc), side_to_move, legal_moves **mọi** nước hợp
  lệ của người giải, không phải chỉ nước đúng, controlled_sides một ghế
  bên giải khi active, clock:null. Status active/failed/solved/revealed,
  remaining_mate số nước người còn được đi, giảm một khi nhận nước đúng,
  về 0 nếu solved. Terminal legal_moves/controlled_sides rỗng. Không
  đồng hồ, undo/resign/claim/offer/pause/engine hint thuộc ván thường,
  không Elo/Auto. UI dùng status puzzle thay outcome trận.
- Xác thực actor/match/rev/as_side/trạng thái trước xét. Nước **hợp lệ
  nhưng mất proof mate** trong remaining_mate: commit một wrong receipt,
  status failed, giữ FEN/history được nhận trước đó, rev+1, 0 điểm.
  Không đặt nước sai vào history, không lộ nước đúng; UI báo sai và nút
  giải lại. UCI trái luật -> illegal_move, không commit/phạt (khác nước
  hợp lệ nhưng sai mục tiêu). Mọi nước giữ proof trong ngân sách nhận.
- Correct nonterminal: chọn phòng thủ hợp lệ kéo dài mate tối đa
  (cùng độ dài chọn UCI lexical để tái lập), commit atomic cả nước người
  + phòng thủ trong một receipt, rev+1, history +2, về bên người. Nếu
  người mate ngay, một nước, solved/remaining=0, điểm và receipt atomic.
  Không public state đợi máy poll trong puzzle-v1. UI hoạt họa hai nước đã
  nhận, không giả nước phòng thủ. Lookup/search lỗi hoặc quá giới hạn:
  busy/unavailable, không commit, retry cùng ID. Worker ngoài UI thread,
  không chờ vô hạn hay xem hủy/timeout là sai. Offline proof preferred;
  B quyết định budget. Chuyển màn không hủy mutation đã gửi, journal
  giải quyết trước thao tác mới.
- Dùng code error cũ. Play terminal -> finished; thao tác core undo,
  hint, review, export_pgn... với puz- -> **not_applicable** (request core
  hợp lệ nhưng không áp dụng; malformed vẫn invalid_request), không
  lách penalty. Không đổi ghế/difficulty/gốc bằng v1 command.

Bảng trạng thái (sau auth, lookup receipt, kiểm rev/as_side và request
hợp lệ; lỗi không tăng rev, không đổi attempt/điểm):

| Lệnh | active | failed | solved | revealed |
|---|---|---|---|---|
| play | correct/wrong/solved, +1 rev; illegal_move +0 | finished +0 | finished +0 | finished +0 |
| puzzle_hint | hint +1 rev, cả khi mức trần không đổi | finished +0 | finished +0 | finished +0 |
| puzzle_solution | revealed +1 rev | revealed +1 rev | solved +1 rev nếu chưa revealed_ever, nếu đã true +0 | revealed +0 rev |
| puzzle_retry | active +1 rev, attempt+1 | active +1 rev, attempt+1 | active +1 rev, attempt+1 | active +1 rev, attempt+1 |
| lệnh ván thường khác | not_applicable +0 | not_applicable +0 | not_applicable +0 | not_applicable +0 |

Retry kể cả active là bỏ attempt hiện tại và bắt đầu lượt mới (UI xác
nhận nếu đang làm); reset assistance=none, FEN/history về gốc, giữ
solved_before/best_points/revealed_ever. Solution lần đầu của attempt
active/failed luôn kết thúc attempt, kể cả đã reveal ở lượt trước.
Solution khi đã revealed hoặc solved+revealed_ever trả cùng line với
snapshot hiện tại, request_id mới có receipt durable nhưng không tăng
rev/attempt/điểm; cùng request_id/payload replay exact receipt cũ trước
kiểm stale. Nếu request_id khác và expected_rev cũ thì stale_revision,
không tự lấy lời giải. Hint mọi request mới thành công tăng rev, mức
assistance không giảm. Tất cả rev tăng đúng một lần/commit, không tràn.

## 4. Hint, reveal, practice scoring (A đề xuất B chốt)

- Hint chỉ active, đúng rev/solver_side. Piece trả duy nhất from (ô quân),
  không đích/uci/PV. Move trả một UCI có proof trong remaining_mate. Piece
  rồi move cùng position chọn cùng quân để nhất quán nếu có thể, mọi
  nước đúng vẫn nhận. Penalty + rev commit trước trả hint; replay cùng
  actor/payload không phạt thêm hay sinh đáp án mới.
- Nút Xem lời giải / Show solution gửi puzzle_solution có expected_rev,
  request_id, as_side. Nếu active/failed thì revealed để kết thúc attempt,
  cap 0, rev+1, giữ history. Nếu solved giữ solved/điểm đã kiếm, đánh dấu
  revealed_ever, không thu hồi. Reply sau commit có **một lời giải minh
  họa đầy đủ từ FEN gốc**, đúng 2N−1 ply theo phòng thủ lâu nhất, line
  UCI/SAN/FEN từng ply và source_refs (upstream ID). Không phải đường đúng
  duy nhất, không xuất proof tree. Màn lời giải read-only, không gửi play
  từ review. Reload không tự bật lời giải; chủ động xin lại thì reply
  theo bảng trạng thái và rev ở mục 3, không thêm giảm điểm ngoài mức trần. Các snapshot/receipt
  bình thường khác không chứa đáp án kể cả đã reveal. Không log line.
- Điểm gốc Easy/Vừa/Khó 100/200/300. **Đội A/B thống nhất lấy min của mức trần
  (không nhân chồng, không cộng trừ lặp)**: ban đầu 100%; piece 85%;
  move hoặc attempt≥2 60%; reveal bất kỳ attempt nào của bài -> 0% cho
  attempt chưa thành công và mọi lần sau. Hard+piece=255, piece rồi
  move=180, retry+piece=180; Easy lần hai+move=60. Hint nhiều lần không
  phạt lũy kế. Điểm nguyên base*cap/100. Strongest assistance trong
  attempt, cap tính từ history+attempt+revealed_ever; solved rồi mới
  reveal giữ điểm/cap/assistance lịch sử, retry kế tiếp cap 0. Cap của
  attempt solved được đóng băng lúc solve: ở lượt >=2 với revealed_ever
  true có thể là 60 (reveal sau solve) hoặc 0 (reveal trước attempt).
  Host đối chiếu thứ tự event để phân biệt, schema không suy ra thời điểm
  reveal chỉ từ snapshot. assistance=solution chỉ ở status revealed;
  sau retry assistance=none dù revealed_ever vẫn true.
- Chỉ mate Host xác nhận mới ghi attempt_points. solved_before true khi
  từng giải thành công, kể cả điểm 0 (chỉ reveal không đánh dấu solved).
  best_points = max điểm các attempt solved đã commit của puzzle_id;
  total_points = tổng một best_points cho mỗi puzzle (kể cả đã rút), không farm retry/
  replay/page. State có attempt_points (0 nếu chưa solved), score_cap_percent,
  assistance none/piece/move/solution, revealed_ever, attempt, best_points,
  solved_before. UI hiển thị cap trước hint/retry, điểm chỉ từ Host,
  local practice tách Auto/Elo/rank online, kể cả import.
- Scope idempotency actor+match+request_id với play/hint/solution/retry;
  typed payload gồm operation/expected_rev/as_side, khác type cùng ID
  conflict. Auth trước lookup; revoked/wrong actor không replay/read.
  Lookup receipt trước stale, cùng ID/payload trả **nội dung cũ** kể cả
  hint/solution đã cấp, không tăng rev/attempt/điểm. Select scope actor+
  operation+request_id; list/get read-only. Mất reply giữ journal, chỉ
  một unresolved mutation, poll fresh, bỏ snapshot cũ theo match/rev/
  route generation. Không bypass journal khi import/reopen. PuzzleClient
  dùng chung adapter/journal, không dùng validator trận thường cho reply.

## 5. Host migration, backup, A UI

B sở hữu SQLite schema + migration trước puzzle, không đổi wire v1.
Native/WASM OPFS cùng schema version, exclusive lease trước migrate,
version monotonic, transaction, rollback lỗi ghi/full/quota/crash,
retry idempotent, DB ván/study/receipt cũ giữ nguyên; app cũ từ chối DB
version mới (too_new lúc open), không auto reset/fallback mất dữ liệu
sang RAM. Test native, OPFS, restart giữa migration, actor isolation,
backup trước nâng cấp. Explicit RAM khởi tạo schema mới in-memory và
luôn ghi Không lưu, không hứa reload/crash recovery. askToKeep chỉ do
user gesture; false không có nghĩa mất DB hoặc thay backup.

File saveMatches/loadMatches #26 phải mang progress/attempt/events/
receipts: B bump version file riêng (đề xuất v2 khi puzzle, bản mới đọc
v1, app cũ từ chối v2), không đổi match wire. Export puzzle ID/catalog
version/match ID/evidence, không private proof/unused answer/credentials;
hint/lời giải đã cấp thuộc transcript của người dùng. Import validate
header/size/field types/ranges, proof theo catalogue đã kiểm (unknown
hoặc retired không có proof -> unreadable), validate **mọi event kể cả
attempt đã bỏ, hint/reveal/retry, receipt**, replay proof để recompute
điểm; không tin điểm file. Record hỏng không làm hỏng DB lành; lỗi ghi
rollback transaction theo #26. Exact prefix added/continued/known,
divergent giữ local/báo different. Cùng actor+puzzle_id nhưng match_id
khác (lịch sử độc lập) giữ local/báo different, không cộng 2 bản hay
xóa reveal penalty âm thầm. B chốt version/merge details trước
implementation. File unsigned chỉ luyện local, không ảnh hưởng Auto/rank.
A báo leftOut/unreadable/different, index added + continued + readable
known dedup, poll active snapshot kể cả known khi reply import trước đã
mất; không suy đoán outcome mơ hồ.

A làm list phân trang lọc dễ/vừa/khó+solved, màn giải không đồng hồ với
mục tiêu Mate in N, số lượt còn lại và điểm trần, hint hai mức, báo sai
+ retry, solved điểm thực; nút xem lời giải có nhắc cap0 trước khi xem
attempt chưa hoàn tất. Màn solution read-only, VI/EN, bàn V17,
keyboard/touch/drag/promotion, không optimistic, profile practice riêng.
Không đổi ván thật khi đổi màn. Chỉ bật Cờ thế sau gate B/A.

EN summary: Additive puzzle-v1 service on unchanged wire-v1 play envelope,
dedicated puzzle ID namespace and reply types. Verified minimax mate
distance, no solution leak before explicit hint/reveal, actor-scoped
idempotent durable attempts and minimum scoring caps, local-only score,
paged catalogue of independently verified generated and CC0 Lichess
positions. B owns proof, solver, catalog, migration and backup; A owns
list/solve/solution screens and client gate. Examples are shape fixtures,
not shipped/verified production puzzles.
