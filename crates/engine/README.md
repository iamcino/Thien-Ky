# tk-engine: engine cờ vua của Thiên Kỳ

Rust thuần, chạy CPU, không mạng, không tệp trọng số. Luật lấy hoàn toàn từ `tk-rules`. Đây là bản nền: đánh giá viết tay và tìm kiếm alpha-beta. Chưa có NNUE, chưa có kho khai cuộc, chưa nối vào Host.

| Phần | Việc |
|---|---|
| `Searcher` | Tìm nước từ một `Line` (thế gốc và các nước đã đi), trong một `Limits` |
| `Player` | Cùng việc đó qua `tk-search-api`, dành cho Host |
| `review` | Chấm từng nước của một ván đã xong: mất bao nhiêu, xếp loại, chỗ lỡ chiếu hết, bước ngoặt, chất lượng theo giai đoạn |
| `Clock::share` | Chia đồng hồ cho một nước |
| `evaluate_position` | Điểm tĩnh, nhìn từ bên đến lượt |
| `Options`, `Tune` | Bật tắt từng phần và các con số, để đo |

## Quy ước
- **Điểm** nhìn từ bên đến lượt. `MATE - n` là chiếu hết sau `n` ply. `n` luôn vừa trước mốc hòa 50 nước, nhưng có thể dài hơn đường ngắn nhất.
- **`MateIn`** qua `tk-search-api` đếm số nước của bên chiếu: 1 là chiếu hết ngay nước này, số âm là mình bị chiếu hết, 0 là đã bị chiếu hết.
- **Ván đã xong** trả `best: None`. Nước bắt buộc sau claim sai (`must_play`) là nước duy nhất được xét.
- **Hủy:** token đã hủy trước khi tìm thì trả `Cancelled`. Hủy giữa chừng thì trả nước tốt nhất đang có, kèm `stopped: true`. Hết ngân sách không tính là `stopped`.
- **Cùng đầu vào, cùng kết quả** khi một luồng và giới hạn bằng số nút hay độ sâu. Trong một ván, kết quả còn tùy các lần tìm trước của chính `Searcher` đó; `new_game` xóa hết.
- **Hòa:** thế lặp lần đầu trong nhánh đang tìm đã tính là hòa; thế đã có trước gốc thì đợi đủ ba lần. Đếm 50 nước nhường chiếu hết. Nếu thế gốc đã quá 100 ply mà không ai claim thì tính tới mốc tự động 150.
- **Điểm chiếu hết không phải chứng minh.** Tìm kiếm có cắt nhánh, nên có thể thấy chiếu hết muộn. Host và luật vẫn quyết định kết quả ván.

## Cách tìm
Negamax tìm sâu dần, cửa sổ rỗng cho các nước sau, cửa sổ hẹp ở gốc. Bảng chuyển vị dùng chung giữa các luồng. Giảm độ sâu nước xếp cuối, bỏ nhánh quá xa cửa sổ, nhường thử một lượt (không dùng khi bị chiếu hay chỉ còn Vua và tốt), kéo dài khi bị chiếu. Hết độ sâu thì đi tiếp các nước bắt quân, thêm nước chiếu không mất quân ở ply đầu, còn khi bị chiếu thì thử mọi nước đỡ. Điểm tĩnh được bù theo phần thường sai ở thế có cùng tốt, cùng quân, cùng nước vừa đi.

Đánh giá: quân và chỗ đứng, tốt (thông, cô lập, chồng, chậm, liên kết), độ thoáng, tiền đồn, cột mở, quân bị dọa, an toàn Vua, tàn cuộc không thắng nổi thì hạ điểm. Mọi con số do dự án tự đặt.

## Chấm ván
`review` tìm hai lần cho mỗi nước, một lần cho mọi nước và một lần chỉ cho nước đã đi, rồi so ở cùng độ sâu. Chiếu hết không trừ với điểm thường.

- **Giới hạn** tính cho từng lần tìm. `aim` được coi như `time`, lấy hạn nào tới trước. `mate` không dùng.
- **Lặp lại được** chỉ khi một luồng và giới hạn bằng số nút hay độ sâu. Có hạn theo giờ hay nhiều luồng thì hai lần chấm có thể khác nhau.
- **Chất lượng (`scoring-1`) chỉ tính các nước ở thế còn tranh chấp.** Nước không tính: nước duy nhất, thế mà nước tốt nhất đã hơn hay kém từ 500 điểm, nước dính tới chiếu hết, và nước tìm chưa đủ sâu (`Unclear`). Vì vậy bỏ lỡ một thế đang thắng rõ vẫn bị ghi `Blunder`, nhưng không làm giảm chất lượng. UI nên ghi rõ điều này, hiện số nước được tính (`total().moves`) cạnh tổng số nước, và hiện hạng nước với bước ngoặt riêng.
- **Hủy** thì trả `Cancelled`, không trả nửa bản chấm. Hạn theo giờ mà không có đồng hồ thì trả `Unavailable`.
- Ván đưa vào phải là ván đã được Host xác nhận là xong. Điểm ở đây không phải kết quả ván.

## Chạy trên Web
Cho `wasm32-unknown-unknown` trong trình duyệt, nơi không có đồng hồ hệ thống và không có luồng. Cách tìm không đổi: cùng số nút thì phải ra cùng nước và cùng điểm như bản native, và bài kiểm ở dưới so đúng điều đó.

- **Đồng hồ:** hạn theo nút không cần đồng hồ. Muốn dùng hạn theo giờ thì gọi `use_clock` một lần trước lần tìm đầu, đưa vào hàm đọc giờ của trình duyệt như `performance.now()`. Chưa đưa đồng hồ thì `Player` và `review` trả `Unavailable` cho hạn theo giờ, không treo và không crash.
- **Luồng:** luôn tìm trên một luồng, dù xin nhiều hơn.
- **Hủy:** khi tìm, engine chiếm luồng đang chạy, nên hãy chạy nó trong Web Worker. `StopToken` chỉ có tác dụng nếu có ai bật được nó trong lúc đó. Worker một luồng không nhận được tin nhắn khi đang tìm, nên muốn hủy thì dừng cả Worker, hoặc chia thành nhiều lần tìm ngắn.
- **Bộ nhớ:** cỡ bảng chuyển vị do bên gọi chọn, `Searcher` cần thêm khoảng 3 MB.

Kiểm bằng `examples/web.rs` và `examples/web.mjs`, cần Node và target `wasm32-unknown-unknown`; lệnh ghi ở đầu `web.mjs`.

## Điểm yếu đã biết
- Tàn cuộc Vua, Tượng và Mã đấu Vua: thường không kịp chiếu hết trong 50 nước (thắng 3 trong 8 thế thử, 40.000 nút mỗi nước).
- Bàn quá nhiều Hậu: tìm rất nông vì chuỗi bắt quân dài. Nước đi vẫn hợp lệ và đúng giờ.
- Đồng hồ chết ngắn, không cộng giờ: mỗi nước tốn ít nhất chừng 1 ms nên ván 0,1 giây vẫn thua giờ khi kéo dài.
- Mỗi luồng tìm thêm cần khoảng 3 MB ngoài bảng chuyển vị, và nhiều luồng thì kết quả không lặp lại được.
- Khi còn một quân nhẹ, nhường thử một lượt có thể đoán sai những thế ai phải đi thì thua.

## Nguồn
Theo ý Cino, cách tìm mang từ engine Dịch Trận (cùng chủ) ở commit `d11c2b2aa79c67a926a836e5b34fc5430f3283d9` và sửa cho cờ vua. Không mang mạng, kho khai cuộc, nhãn của thầy hay dữ liệu luyện. Không có mã, trọng số hay dữ liệu từ engine khác. Lịch sử và ghi chú của các tệp được mang sang không nhắc nguồn mã ngoài, và README ở đó ghi không chép mã GPL.

| Tệp Dịch Trận | Ở đây | Trạng thái |
|---|---|---|
| `search.rs` | `search.rs` | Mang sang, sửa cho phong cấp, nhập thành, en passant, stalemate, lặp thế và 50 nước. Bỏ phần đuổi dai và chín hiệp tấn công vì cờ vua không có |
| `table.rs` | `table.rs` | Mang sang, thêm phong cấp. Bỏ lệnh nạp trước vì repo cấm `unsafe` |
| `tune.rs` | `tune.rs` | Mang cách làm; con số của cờ vua đặt và đo lại |
| `bin/uci.rs` | `crates/uci` | Viết lại cho đủ giao thức: `stop`, `ponder`, `searchmoves`, thế hỏng |
| `bin/bench.rs` | `examples/bench.rs`, `crates/uci/examples/arena.rs` | Viết lại; đấu qua UCI để so hai bản dựng |
| `eval.rs` | `eval.rs` | Viết mới cho cờ vua |
| `attack.rs` | `exchange.rs` | Viết mới cho cờ vua |
| `trap.rs`, `weave.rs`, `path.rs` | chưa có | Phong cách chơi ở PR riêng |
| `gentle.rs`, `level.rs` | chưa có | Mức chơi ở PR riêng |
| `review.rs`, `scoring.rs` | `review.rs`, `scoring.rs` | Mang cách chấm; mốc điểm đặt lại cho cờ vua. Chưa có giao ước để UI gọi, và phần điểm Giải thế chờ cờ thế |
| `puzzle/`, `known.rs`, `tactics.rs`, `bin/puzzle.rs` | chưa có | Sau; cờ thế chờ giao ước riêng. Kho thế cờ tướng không dùng được |
| `plan.rs` | chưa có | Sau, kho khai cuộc tự dựng |
| `shapes.rs` | chưa có | Sau, cần ván tự đấu để học |
| `net.rs`, `learn/`, `bin/trainer.rs` | chưa có | Sau, cần dữ liệu cờ vua có quyền dùng |
| `service.rs` | `player.rs` và Host | Thiên Kỳ có `tk-search-api`; luồng riêng và sự kiện là việc của Host |
| `co_up/` | không có | Cờ úp là môn riêng của cờ tướng, không có bản tương ứng |

## Kiểm
```sh
cargo test --locked -p tk-engine -p tk-uci
cargo test --locked --release -p tk-engine -- --ignored
cargo run --locked --release -p tk-engine --example bench
cargo run --locked --release -p tk-uci --example arena -- BẢN_A BẢN_B pairs=200 nodes=20000
```
Tìm kiếm tắt hết cắt tỉa được so với minimax viết riêng trong test. Chiếu hết ngắn được so với bộ giải thử mọi nước.
