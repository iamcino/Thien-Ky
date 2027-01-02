# tk-engine: engine cờ vua của Thiên Kỳ

Rust thuần, chạy CPU, không mạng, không tệp trọng số. Luật lấy hoàn toàn từ `tk-rules`. Đánh giá viết tay, tìm kiếm alpha-beta, năm mức chơi và phong cách riêng khi đánh với người. Có kho khai cuộc tự dựng và kho cờ thế. Chưa có NNUE. [`tk-host`](../host/README.md) dùng engine này để chơi với người và cho hint.

| Phần | Việc |
|---|---|
| `Searcher` | Tìm nước từ một `Line` (thế gốc và các nước đã đi), trong một `Limits` |
| `Player` | Cùng việc đó qua `tk-search-api`, dành cho Host |
| `Machine` | Chơi với người qua `tk-search-api`: đúng mức, có phong cách, Auto chỉnh theo người chơi |
| `Level`, `Rating`, `Strength` | Năm mức, điểm luyện tập của người chơi, sức của máy |
| `Style` | Chọn nước khó đáp trong các nước gần ngang nhau |
| `Book` | Kho khai cuộc tự dựng, chỉ `Machine` dùng |
| `puzzle` | Cờ thế: kho thế chiếu hết, bộ giải, phép kiểm. Chưa có Host nào gọi |
| `Judge` | Đọc mỗi nước của người chơi mất bao nhiêu điểm |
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

## Phong cách
Theo tài liệu "Phong cách engine Dịch Trận, bản truyền cho Thiên Kỳ" của Cino. Bật bằng `Tune::cunning`, tắt bằng `style = 0`; tắt thì kết quả đúng bằng cách tìm chính. `Machine` luôn bật, trừ các sức dưới 16.000 nút mỗi nước: ở đó tìm quá nông nên để hết nút cho cách tìm chính. `Player` luôn tắt, và gợi ý, chấm điểm, phân tích, giải thế phải dùng `Player`.

1. Cách tìm chính dùng phần lớn thời gian. Thế đã chín thì dành thêm một phần để tìm chiếu hết theo lối dám thí.
2. Đọc nước đối thủ vừa đi: mất bao nhiêu điểm, có mắc bẫy không, giống người nhìn mấy lượt. Đầu ván coi ai cũng chắc tay.
3. Lập ngân sách: nước được chọn chỉ được kém nước tốt nhất chừng ấy. Gặp người chắc tay thì gần bằng 0. Chưa thua thì không nước nào được rơi xuống dưới −120.
4. Các kỹ năng chấm riêng từng nước: Gài, Nhịp độ, Điểm yếu, Người xem lại, Luật, Đòn kết liễu, Nhẫn. Đổi nước khi có ít nhất hai phiếu thuận, không ai phủ quyết, và lợi còn hơn 3 điểm sau khi trừ giá.
5. Nước được chọn phải qua một lần tìm sâu bằng cách tìm chính. Không đổi nước thì cách tìm chính dùng nốt phần còn lại.

Hai con số khác Dịch Trận theo số đo: đầu ván không coi đối thủ là hớ hênh, và không né hòa. Bật hai thứ đó thì thiệt khi gặp đối thủ ngang sức. Bộ số hiện tại chưa cho thấy phong cách giúp thắng nhiều hơn.

Khác Dịch Trận: ô yếu của cờ vua là tốt cô lập và tốt chậm, tiền đồn, quân bị ghim, lá chắn Vua, hàng ngang cuối; nước dồn dập có thêm phá tốt và đẩy tốt thông; kỹ năng Luật lo lặp thế và 50 nước; người xem lại nhìn sâu bằng cách tìm chính chứ không sâu hơn một lượt, vì trong cờ vua lần xem lại đó tốn quá phần thời gian dành cho kỹ năng.

## Kho khai cuộc
`book/book.txt` là cây các nước đầu ván, mỗi dòng một nước, đọc và so được bằng mắt. Tệp được biên dịch thẳng vào engine nên chạy như nhau trên mọi nền tảng, kể cả Web, và không phải tải gì thêm. Thiếu kho thì máy mở ván nào cũng gần như giống nhau, vì cùng thế thì tìm ra cùng nước.

**Nguồn:** chỉ từ các lần tìm của chính engine này, bắt đầu từ thế đầu ván. Không có ván, sách, PGN hay engine ngoài. Dòng đầu của tệp ghi công thức và tên bản engine đã dựng.

**Cách dựng:** cây mở dần ở những lối hay gặp nhất. Tới lượt mình thì lấy nước có kỳ vọng cao nhất. Đối thủ thì có lúc đi một trong các nước tốt, có lúc đi như người nhìn một tới sáu ply; phần đi vội tăng dần tới một nửa từ ply thứ 8. Nên lối hơi thiệt khi gặp người đi đúng vẫn được chọn nếu nhiều người sẽ đi sai ở đó. Nước đầu tiên của mỗi bên được chia đều hơn để các ván mở khác nhau. Sau cùng mỗi nước được tìm lại sâu hơn, nước nào mất hơn 30 điểm thì bỏ, mất ít hơn thì được đi thưa hơn.

```sh
cargo run --locked --release -p tk-engine --example book -- build crates/engine/book/book.txt
cargo run --locked --release -p tk-engine --example book -- check crates/engine/book/book.txt nodes=3000000
```
Lệnh đầu dựng lại đúng tệp này, không tùy số nhân hay tốc độ máy: mọi giới hạn đều tính bằng nút, và không có gì ngẫu nhiên nên không cần seed. Mất chừng 45 phút trên bốn nhân. Đổi đánh giá hay cách tìm thì nên dựng lại; test báo khi tên bản engine (`MODEL`) không còn khớp.

**Khi chơi:** nước được bốc theo phần của nó, bằng `seed` của ván. Ván khác thì mở khác, còn undo hay mở lại Host thì vẫn ra nước cũ.

| Ai | Dùng kho thế nào |
|---|---|
| Thiên Vương | Luôn dùng khi thế còn trong kho. Đây là một kỹ năng trong tài liệu phong cách, sức máy không đổi |
| Dễ, Vừa, Khó, Auto | Chỉ ở những nước máy không nhìn vội. Máy càng yếu thì nhìn vội càng nhiều nên càng hay rời kho sớm |
| Auto đọc người chơi | Không đổi: `Judge` tự tìm, không hỏi kho. Người chơi không bị chấm theo kho |
| Hint (`Player`), chấm ván (`review`) | Không dùng, vì ở đó cần nước tìm được |
| Tìm không giới hạn nút hay giờ | Không dùng, vì người hỏi muốn xem thế cờ |

Nước trong kho vẫn được tìm nhiều nhất 100.000 nút để có điểm và để đọc nước đối thủ vừa đi. Vì vậy máy trả lời rất nhanh trong khai cuộc và tiết kiệm đồng hồ. Kho chỉ dùng cho ván từ thế đầu chuẩn, tối đa 24 ply, và chỉ khi thế đó xuất hiện ở đúng ply như lúc dựng, nên máy không đi vòng theo kho.

**Số đo** (`examples/openings.rs`: cùng đối thủ ngang sức, cùng seed, cả hai màu, một lần có kho và một lần không; sáu nước đầu đối thủ đi ngẫu nhiên trong các nước mất không quá 40 điểm):

| Sức hai bên | Nút mỗi nước | Cặp ván | Kho thêm được, điểm phần trăm |
|---|---|---|---|
| Hết sức | 10.000 | 600 | −0,9 ± 4,4 |
| 1.188 | tới 20.000 | 300 | −2,0 ± 6,1 |
| 819 | theo sức | 300 | +2,3 ± 6,0 |
| 300 | theo sức | 300 | +1,3 ± 5,3 |

Nghĩa là kho **không làm máy mạnh lên hay yếu đi rõ rệt**. Cái được là ván mở đa dạng và máy trả lời nhanh. Kho có 1.914 thế; cầm Trắng có bảy nước mở đầu, và đáp 1.e4 bằng sáu cách. Đa số lối chỉ dài ba tới bốn nước của máy, ít lối dài hơn sáu nước. Tìm lại 75 thế ở ba ply đầu bằng 3 triệu nút thì nước máy bốc ra mất trung bình 5,5 điểm so với nước tốt nhất, nước tệ nhất mất 47; hai lần tìm cùng một thế cũng lệch nhau cỡ 20 điểm. Chưa đo với người thật, và chưa đo ở 5 giây mỗi nước như Host đang dùng.

**Kích thước:** tệp 76 KB, nén gzip còn 19 KB, cộng thẳng vào bản WASM. Đọc kho một lần khi dùng lần đầu, chừng 3 ms trên máy thử.

## Mức chơi
Máy giữ cho người chơi một phần điểm, thắng tính 100%, hòa 50%.

| Mức | Người chơi được chừng | Sức máy |
|---|---|---|
| `Easy` | 72% | Chốt lúc tạo ván |
| `Medium` | 60% | Chốt lúc tạo ván |
| `Hard` | 48% | Chốt lúc tạo ván |
| `Auto` | 68% khi mới chơi, xuống 54% khi đã giỏi | Đổi từng nước theo ván đang đánh |
| `Sovereign` (Thiên Vương) | Không giữ tỉ lệ | Hết sức (`Strength::FULL`) với mọi người, không nhìn điểm của ai |

**Thiên Vương bật đủ kỹ năng phong cách.** Sức máy cố định ở mức cao nhất, không nhường và không đổi theo điểm người chơi: cùng ván, cùng `seed`, cùng hạn nút thì ai chơi máy cũng đi như nhau. Các kỹ năng vẫn đọc những nước đối thủ đã đi trong ván để biết nên liều bao nhiêu. Đó là cách chơi, không phải sức máy.

Các mức khác nhường bằng cách nghĩ ít hơn và thỉnh thoảng nhìn vội. Nước nhìn vội được kiểm lại tới cùng độ sâu với nước tốt nhất, không tới được thì không đi nước đó. Nó không được mất quá 220 điểm theo cách kiểm đó (chưa tới một quân nhẹ), và đang thắng rõ thì sau nước đó phải còn hơn. Giới hạn tính cho từng nước: nhiều nước vội liền nhau vẫn có thể làm mất dần một ván thắng. Tỉ lệ trên là đích tính từ thang sức đo bằng máy tự đấu, **chưa đo với người thật**. Sức yếu nhất vẫn không cho không quân nào, nên người mới học có thể được ít hơn 72% ở mức Dễ.

Thang sức: 400 điểm là chừng mười ván thắng một ván thua khi máy tự đấu, không phải Elo. Đo bằng 200 đến 400 ván giữa mỗi hai nấc kề nhau cho tới 1.565 điểm, 120 ván cho nấc 1.972; hai nấc trên cùng chỉ kéo dài theo đà, chưa đo.

**Auto trong ván:** `Judge` tìm hai lần cho mỗi nước của người chơi, bằng số nút cố định, để biết nước đó mất bao nhiêu điểm. Mất ít hơn thường lệ thì máy lên dần, nhiều hơn thì xuống dần, mỗi nước nhiều nhất 30 điểm sức. Cả ván không lên quá 600 so với lúc đầu, nên Auto có thể mạnh hơn Khó với người chơi giỏi. Máy chỉ xuống dưới sức ban đầu khi người chơi đang kém, và không quá 200, nên cố tình đi dở lúc chưa thua thì không lợi gì. `Judge` không phân biệt được những người mạnh hơn chính nó, nên với người rất mạnh Auto gần như giữ nguyên sức ban đầu.

### Host cần gì
`tk-host` đã làm các điểm dưới đây trong `engine.rs`, trừ việc chờ cho máy trông như đang nghĩ. Host khác cũng cần như vậy.

- Giữ một `Machine` cho mỗi ván, tạo với mức, điểm người chơi lúc tạo ván và một `seed` cố định của ván. Ba thứ này cần lưu cùng ván.
- Sau mỗi nước máy, lưu `used()` cùng nước đó. Khởi động lại thì dựng `Machine` mới rồi gọi `resume` với số đã lưu. Sức của Auto tính lại được từ các nước trong ván, nhưng đọc lại một ván dài mất vài trăm mili giây; trong lúc chưa đọc xong máy giữ số đã lưu. Undo không cần làm gì thêm: sức máy tính lại được, còn phong cách nhớ được khi lùi một nước của người chơi, lùi xa hơn thì làm quen lại từ đầu.
- Đọc nước của người chơi không tính vào hạn nút, chỉ tính vào hạn giờ và dùng nhiều nhất một phần ba. Phần còn lại luôn dành cho nước của máy. Đọc chưa xong thì máy giữ sức đang dùng và đọc tiếp ở nước sau; lần đọc bị hết giờ cắt ngang thì bỏ, không lưu. Còn quá ít giờ thì máy có thể chơi kém hơn sức ghi trong `used()`.
- Mỗi lần đọc cần tìm trọn 6.000 nút trong một phần ba hạn giờ đó. Máy chậm đến mức không kịp, như dưới chừng 18.000 nút mỗi giây với hạn 1 giây, thì Auto không đọc thêm được và giữ nguyên sức.
- Hết ván với máy, gọi `Rating::after` với sức trung bình đã dùng. Ván của Thiên Vương cũng tính. Lưu đủ ba số của điểm người chơi, `exact`, `games` và `streak`, rồi dựng lại bằng `Rating::restore`; thiếu một số là ván sau tính sai.
- Ở mức yếu, cho mỗi nước ít nhất chừng 10.000 nút hoặc 10 ms (đo trên Xeon 2,1 GHz). Ít hơn thì không đủ để kiểm nước nhìn vội, nên máy đi chắc tay hơn mức đã chọn.
- `search` có thể trả lời sớm hơn hạn, nhất là ở mức yếu. Muốn máy trông như đang nghĩ thì Host tự chờ thêm.
- Hint dùng `Player`, không dùng `Machine`.

## Chấm ván
`review` tìm hai lần cho mỗi nước, một lần cho mọi nước và một lần chỉ cho nước đã đi, rồi so ở cùng độ sâu. Chiếu hết không trừ với điểm thường.

- **Giới hạn** tính cho từng lần tìm. `aim` được coi như `time`, lấy hạn nào tới trước. `mate` không dùng.
- **Lặp lại được** chỉ khi một luồng và giới hạn bằng số nút hay độ sâu. Có hạn theo giờ hay nhiều luồng thì hai lần chấm có thể khác nhau.
- **Chất lượng (`scoring-1`) chỉ tính các nước ở thế còn tranh chấp.** Nước không tính: nước duy nhất, thế mà nước tốt nhất đã hơn hay kém từ 500 điểm, nước dính tới chiếu hết, và nước tìm chưa đủ sâu (`Unclear`). Vì vậy bỏ lỡ một thế đang thắng rõ vẫn bị ghi `Blunder`, nhưng không làm giảm chất lượng. UI nên ghi rõ điều này, hiện số nước được tính (`total().moves`) cạnh tổng số nước, và hiện hạng nước với bước ngoặt riêng.
- **Hủy** thì trả `Cancelled`, không trả nửa bản chấm. Hạn theo giờ mà không có đồng hồ thì trả `Unavailable`.
- Ván đưa vào phải là ván đã được Host xác nhận là xong. Điểm ở đây không phải kết quả ván.

## Cờ thế
Bên đến lượt chiếu hết trong N nước của mình, N từ 2 tới 5, và không nhanh hơn được. Theo giao ước [`puzzle-v1`](../../contracts/puzzle-v1/README.md). Nguồn, cách chọn và số thế ở [`puzzles/README.md`](puzzles/README.md).

Mỗi thế mang sẵn cả lời giải: mọi cách đỡ, và ở mọi chỗ máy có thể đưa người giải tới thì có **mọi** nước còn kịp chiếu hết. Vì vậy biết ngay nước vừa đi đúng hay sai, máy đỡ nước nào và gợi ý nước nào, không phải tìm.

```rust
let puzzle = &Puzzle::bundled()[0];              // fen, moves, difficulty, source, id()
let solution = puzzle.solution().unwrap();       // đọc khi cần
solution.stand(&played);                         // Some(Solve { moves }, Reply, Solved, Missed) hay None
solution.reply(&played);                         // nước máy đỡ
solution.answers(&played);                       // mọi nước đúng, để gợi ý
solution.line();                                 // một lời giải mẫu, đủ 2N−1 ply
```

- `played` là các nước của cả hai bên từ thế gốc. Nước đúng luật mà không kịp chiếu hết thì `stand` trả `Missed`. Nước trái luật cũng ra `Missed`, nên Host phải hỏi `tk-rules` trước.
- **`stand` trả `None`** khi `played` không khớp với lời giải: có nước sau khi bài đã xong, hay nước đỡ không phải nước của `reply`. Đó là lỗi dữ liệu, không phải người giải đi sai. Host trả `unavailable`, không ghi lượt sai và không trừ điểm. `puzzle.solution()` trả `None` thì cũng vậy.
- **Gợi ý chỉ đưa ra một thứ:** ô của một quân, hoặc một nước, lấy từ nước đầu trong `answers`. Không gửi cả danh sách `answers` ra ngoài Host.
- Máy luôn chọn cách đỡ kéo dài nhất; nhiều cách bằng nhau thì lấy nước đứng trước theo thứ tự chữ của UCI.
- `answers`, `line` và `source.lichess` là đáp án. Chỉ đưa ra khi người chơi xin.
- `id()` tính từ quân trên bàn, bên đi, quyền nhập thành và ô en passant bắt được thật. Không lộ nguồn, và không đổi khi kho thêm bớt thế.

**Chứng minh thế nào**
- `Forcer` thử mọi nước của bên giải và mọi cách đỡ, không dùng điểm, không cắt nhánh. Thế đã gặp được so trọn vẹn chứ không chỉ so mã băm, nên "không có đường nhanh hơn" là chắc chắn. Hết ngân sách thì nói là hết, và thế đó bị bỏ.
- `check` đi lại toàn bộ lời giải chỉ bằng `tk-rules`, không biết gì về bộ giải: nước nào cũng đúng luật, đủ mọi cách đỡ, không có chỗ nào hòa hay claim hòa được, và nhánh nào cũng kết thúc bằng chiếu hết trong N nước.
- `check` không thấy được đường nhanh hơn hay nước đúng bị sót. Cái đó do `examples/puzzles.rs check` giải lại từ đầu, và test so thế hai nước với một bộ giải viết riêng.

**Độ khó** là engine cần bao nhiêu nút để ra đúng đáp án. `rate` cho engine tìm riêng với 1.000 nút, rồi với 10.000 nút: ra trong 1.000 nút và thế không quá 3 nước là Dễ, ra trong 10.000 nút là Vừa, còn lại là Khó. Ra đúng đáp án nghĩa là nước đầu nằm trong lời giải **và** chiếu hết không dài hơn số nước của bài; thấy chiếu hết bằng nước khác hay dài hơn thì không tính. Vòng tìm còn dở khi hết nút được tính như nhau ở cả hai mốc. Chưa đo với người thật. Độ khó ghi trong tệp; thế đã phát hành thì không đo lại, vì người chơi đã có điểm theo nó. [`puzzles/released.txt`](puzzles/released.txt) giữ mã, số nước, độ khó và cả FEN gốc của từng thế đã phát hành, và có test so với kho.

## Chạy trên Web
Cho `wasm32-unknown-unknown` trong trình duyệt, nơi không có đồng hồ hệ thống và không có luồng. Cách tìm không đổi: cùng số nút thì phải ra cùng nước và cùng điểm như bản native, và bài kiểm ở dưới so đúng điều đó.

- **Đồng hồ:** hạn theo nút không cần đồng hồ. Muốn dùng hạn theo giờ thì gọi `use_clock` một lần trước lần tìm đầu, đưa vào hàm đọc giờ của trình duyệt như `performance.now()`. Chưa đưa đồng hồ thì `Player`, `Machine` và `review` trả `Unavailable` cho hạn theo giờ, không treo và không crash.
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
Theo ý Cino, cách tìm mang từ engine Dịch Trận (cùng chủ) ở commit `d11c2b2aa79c67a926a836e5b34fc5430f3283d9` và sửa cho cờ vua. Không mang mạng, kho khai cuộc cờ tướng, nhãn của thầy hay dữ liệu luyện. Không có mã, trọng số hay dữ liệu từ engine khác. Lịch sử và ghi chú của các tệp được mang sang không nhắc nguồn mã ngoài, và README ở đó ghi không chép mã GPL.

| Tệp Dịch Trận | Ở đây | Trạng thái |
|---|---|---|
| `search.rs` | `search.rs` | Mang sang, sửa cho phong cấp, nhập thành, en passant, stalemate, lặp thế và 50 nước. Bỏ phần đuổi dai và chín hiệp tấn công vì cờ vua không có |
| `table.rs` | `table.rs` | Mang sang, thêm phong cấp. Bỏ lệnh nạp trước vì repo cấm `unsafe` |
| `tune.rs` | `tune.rs` | Mang cách làm; con số của cờ vua đặt và đo lại |
| `bin/uci.rs` | `crates/uci` | Viết lại cho đủ giao thức: `stop`, `ponder`, `searchmoves`, thế hỏng |
| `bin/bench.rs` | `examples/bench.rs`, `crates/uci/examples/arena.rs` | Viết lại; đấu qua UCI để so hai bản dựng |
| `eval.rs` | `eval.rs` | Viết mới cho cờ vua |
| `attack.rs` | `exchange.rs` | Viết mới cho cờ vua |
| `trap.rs`, `weave.rs` | `style.rs`, `sight.rs` | Mang cách làm và các con số ban đầu; phần nhìn bàn cờ viết mới. Hai kỹ năng ngồi sang ghế đối phương bên đó đang tắt nên chưa mang |
| `path.rs` | chưa có | Bên đó đang tắt; để sau |
| `gentle.rs`, `level.rs` | `strength.rs`, `level.rs`, `judge.rs` | Mang cách làm; thang sức đo lại, nước nhìn vội bị giới hạn chặt hơn, Auto trong ván viết mới |
| `review.rs`, `scoring.rs` | `review.rs`, `scoring.rs` | Mang cách chấm; mốc điểm đặt lại cho cờ vua. Chưa có giao ước để UI gọi, và phần điểm Giải thế là việc của Host theo giao ước cờ thế |
| `puzzle/`, `bin/puzzle.rs` | `puzzle/`, `examples/puzzles.rs` | Mang cách dựng, cách chứng minh và dạng tệp gọn; bộ giải, phép kiểm viết lại cho cờ vua. Khác: mục tiêu có số nước, có mọi nước đúng chứ không chỉ một. Không mang thế nào của cờ tướng. Thế hòa để sau |
| `known.rs`, `tactics.rs` | chưa có | Sau |
| `plan.rs`, `tools/teach/src/plan.rs` | `book.rs`, `examples/book.rs` | Mang cách dựng và cách bốc nước. Kho dựng mới hoàn toàn cho cờ vua. Khác: giữ bằng nước đi chứ không bằng mã thế, dựng lại ra đúng từng byte, có lượt kiểm cuối, máy yếu chỉ nhớ một phần |
| `shapes.rs` | chưa có | Sau, cần ván tự đấu để học |
| `net.rs`, `learn/`, `bin/trainer.rs` | chưa có | Sau, cần dữ liệu cờ vua có quyền dùng |
| `service.rs` | `player.rs` và Host | Thiên Kỳ có `tk-search-api`; luồng riêng và sự kiện là việc của Host |
| `co_up/` | không có | Cờ úp là môn riêng của cờ tướng, không có bản tương ứng |

## Kiểm
```sh
cargo test --locked -p tk-engine -p tk-uci
cargo test --locked --release -p tk-engine -- --ignored
cargo run --locked --release -p tk-engine --example bench
cargo run --locked --release -p tk-engine --example puzzles -- check crates/engine/puzzles/puzzles.txt
cargo run --locked --release -p tk-uci --example arena -- BẢN_A BẢN_B pairs=200 nodes=20000
```
Tìm kiếm tắt hết cắt tỉa được so với minimax viết riêng trong test. Chiếu hết ngắn được so với bộ giải thử mọi nước.
