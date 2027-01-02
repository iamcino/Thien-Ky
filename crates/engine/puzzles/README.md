# Kho cờ thế

`puzzles.txt` có 700 thế chiếu hết bắt buộc trong 2 tới 5 nước. Mỗi dòng một thế kèm trọn lời giải; dạng tệp ở đầu [`src/puzzle/pack.rs`](../src/puzzle/pack.rs). Cách dùng và cách chứng minh ở mục "Cờ thế" của [README engine](../README.md#cờ-thế).

| Nước | Dễ | Vừa | Khó | Tự tìm | Lichess | Tổng |
|---|---|---|---|---|---|---|
| 2 | 74 | 40 | 34 | 61 | 87 | 148 |
| 3 | 76 | 52 | 87 | 93 | 122 | 215 |
| 4 | | 54 | 112 | 81 | 85 | 166 |
| 5 | | 54 | 117 | 86 | 85 | 171 |
| Tổng | 150 | 200 | 350 | 321 | 379 | 700 |

Tệp 217 KB, nén gzip 72 KB. Khi Host gọi tới thì cộng thẳng vào bản WASM.

## Nguồn
**Tự tìm (`tk`, 321 thế).** Engine này tự đấu 6.000 ván, mỗi ván tám ply đầu đi ngẫu nhiên. Không có ván, sách hay engine ngoài.

**Lichess (`lichess:PuzzleId`, 379 thế).**

| | |
|---|---|
| Nguồn | Kho thế của [Lichess Open Database](https://database.lichess.org/#puzzles) |
| Giấy phép | CC0, ghi trên trang đó |
| Bản | `lichess_db_puzzle.csv.zst`, sửa lần cuối 01/12/2026, 311.006.374 byte, 6.217.718 thế |
| SHA-256 của bản gốc | `5ca83388981ff2f480ebc2e18f532bef820ec89312ec0583cd5c19a9d52ef12a` |
| Tải | 02/01/2027, lọc còn 75.637 thế chiếu hết (`lichess-mate.csv.gz`, SHA-256 `220459fd0b4037489bde8a06761c4ba575c55caf6ce3723242ad130e02b8421a`, không nằm trong repo) |
| Duyệt nguồn | Cino, 02/01/2027 |
| Lấy gì | Thế cờ sau nước đầu của `Moves`, và `PuzzleId`. `Popularity`, `NbPlays` và nhãn `mateIn` chỉ dùng để chọn thế đem thử. Không lấy lời giải, điểm, tên người chơi hay đường dẫn ván |

Các thế của Lichess do Stockfish chọn ra từ ván người chơi. Lời giải ở đây thì do bộ giải của dự án tự tìm và chứng minh lại từ đầu, không dựa vào lời giải hay nhãn của họ.

## Chọn thế nào
Một thế được nhận khi:
- chiếu hết bắt buộc, ngắn nhất là 2 tới 5 nước, và chỉ có **một** nước đầu đúng;
- bên giải không hơn quá 3 điểm quân (tốt 1, mã và tượng 3, xe 5, hậu 9), và bên đỡ còn quân ngoài vua và tốt;
- thế gốc không bắt en passant được, vì người giải không thể biết nước trước đó;
- `halfmove + 2N−1 < 100`, nên không chạm mốc 50 nước. Bộ đếm giữ như ở thế nguồn;
- cả dòng không quá 1.500 byte.

Mỗi ván tự đấu góp nhiều nhất một thế. Từ Lichess, mỗi độ dài thử 3.000 thế được thích nhất: 11.307 trên 12.000 thế qua được. Các thế cùng độ dài, cùng quân đi cùng nước đầu và cùng chỗ Vua bị chiếu thì chỉ giữ một, kể cả khi đổi màu hay soi gương. `pick` đo lại độ khó của từng thế, rồi lấy luân phiên giữa các độ dài và hai nguồn, thế tốn công hơn trước.

## Dựng lại
Mọi giới hạn tính bằng số nút, nên máy nào cũng ra như nhau.

```sh
cargo build --locked --release -p tk-engine --example puzzles
P=target/release/examples/puzzles
$P mine seed=1 games=6000 > own.txt                  # chừng 18 phút trên bốn nhân
zcat lichess-mate.csv.gz | $P lichess most=3000 > lichess.txt    # chừng 11 phút
$P pick 150,200,350 own.txt lichess.txt > puzzles.txt
$P check puzzles.txt                                 # giải lại và kiểm cả 700 thế
$P names puzzles.txt                                 # các dòng của released.txt
```

Thế đã phát hành thì không đổi vị trí, số nước hay độ khó, và không cấp lại ID kể cả khi đã rút, vì người chơi đã có điểm theo nó. `released.txt` ghi lại những điều đó cho từng thế, và test sẽ đỏ nếu kho lệch với nó. Muốn thêm thế thì nối thêm dòng vào cả hai tệp, đừng chạy lại `pick` rồi ghi đè. Muốn rút thế thì bỏ dòng trong `puzzles.txt` và thêm ` retired` vào cuối dòng trong `released.txt`.
