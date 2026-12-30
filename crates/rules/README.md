# tk-rules: luật cờ vua của Thiên Kỳ

Crate thuần Rust, chỉ phụ thuộc `tk-protocol`. Không chứa UI, Host, engine hay nguồn thời gian. Luật theo [FIDE 2023](https://handbook.fide.com/chapter/e012023), chỉ cờ vua thường, không Chess960.

| Phần | Việc |
|---|---|
| `Position` | FEN sáu trường (parse strict), nước hợp lệ, `make`/`unmake`, khóa Zobrist |
| `Position::san`, `parse_san`, `parse_san_loose` | SAN chuẩn; bản loose dành cho file từ chương trình khác |
| `Game` | Lịch sử, lặp thế, claim, đề nghị hòa, đầu hàng, hết giờ, kết quả |
| `GameRecord` | Lưu và dựng lại ván kèm lịch sử; FEN một mình không đủ |
| `GameClock` | Chỉ tính giờ; Host đưa vào thời gian đã trôi qua |
| `pgn` | Một ván, nhánh chính |

## Quy ước
- **En passant trong FEN:** luôn ghi ô sau mỗi nước tốt đi hai ô, kể cả khi không quân nào bắt được. Lặp thế và Zobrist chỉ tính khi nước bắt đó thật sự hợp lệ (`legal_en_passant`). Vì vậy không so chuỗi FEN để suy ra lặp thế.
- **Lặp thế:** so chính xác toàn bộ trạng thái (`RepetitionKey`), không dựa vào khóa 64 bit.
- **Thứ tự kết quả sau một nước:** chiếu hết, stalemate, dead position, lặp 5 lần, 75 nước.
- **Claim:** không kèm nước dự định thì xét thế hiện tại; có kèm thì chỉ xét thế sau nước đó. `claim_holds` hỏi trước mà không đổi ván, `claimable_now` và `claimable_by_move` liệt kê từng loại.
- **Claim sai** là điểm khác duy nhất giữa hai bộ luật:
  - `CasualV1`: trả `InvalidClaim`, ván không đổi gì.
  - `Fide2023`: ván tiếp tục, nước đã báo trở thành bắt buộc (`must_play`), và claim thành một lời đề nghị hòa, thay cho lời đề nghị đang mở nếu có (điều 9.1.2.3, 9.5.3). Host đi nước đó và cộng giờ cho đối thủ. Nếu tính cả nước đã báo mà vẫn có bên chưa đi nước nào thì không tạo đề nghị hòa (điều 5.2.3).
- **Đầu hàng hoặc hết giờ** khi đối phương được chứng minh không thể chiếu hết: hòa (điều 5.1.2, 6.9).

## Dead position: phần đã phủ và chưa phủ
`proves_no_mate_by(side)` trả `true` khi đã chứng minh được; `false` chỉ có nghĩa là chưa chứng minh được, và ván chơi tiếp. Đã phủ:
1. Thiếu quân: chỉ còn vua; vua và một mã trước vua với không quân nào khác ngoài hậu; vua và các tượng cùng màu ô khi bàn không còn tốt, mã hay tượng khác màu ô.
2. Tốt khóa hoàn toàn: chỉ còn vua, tượng và các cặp tốt đối đầu, không quân nào mở được thế khóa, và không ô nào vua có thể bị chiếu hết.
3. Chuỗi nước bắt buộc: mọi biến trong tối đa 8 ply (2.000 node) đều dẫn về trường hợp 1, 2 hoặc hết ván mà không có chiếu hết.

Chưa phủ: các thế khóa còn xe, mã, hậu, hoặc còn tốt chưa bị chặn đối đầu. Khi đó ván chỉ kết thúc bằng luật khác, và hết giờ vẫn tính thua.

## Giới hạn khác
- FEN hợp lệ không có nghĩa là thế cờ chắc chắn đi tới được từ thế gốc.
- PGN import bỏ comment, NAG và variation, có đếm trong `Skipped`; mỗi lần đọc một ván.
- `GameClock` chưa có nhiều giai đoạn thời gian.
- `make` không kiểm luật, chỉ dùng cho nước vừa sinh từ đúng thế đó. Nước từ bên ngoài phải qua `play`.

## Kiểm
```sh
cargo test --locked -p tk-rules
cargo test --locked --release -p tk-rules -- --ignored
cargo run --locked --release -p tk-rules --example perft -- 6
```
Dòng thứ hai chạy các bài sâu (khoảng 1,5 tỷ node perft và 1,8 triệu thế đối chiếu), không nằm trong CI. Số perft và số sự kiện lấy từ [Perft Results](https://www.chessprogramming.org/Perft_Results), chỉ dùng như dữ kiện. Bộ sinh nước tham chiếu ở `tests/reference` viết riêng, không dùng chung mã với crate. Không có mã, trọng số hay dữ liệu ngoài.
