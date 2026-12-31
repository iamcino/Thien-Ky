# tk-host: Host của Thiên Kỳ

Nơi duy nhất được thay đổi ván đấu. Host nói [wire v1](../../contracts/v1/README.md), hỏi `tk-rules` mọi câu về luật và ghi từng revision vào SQLite trước khi trả lời. Chưa nối với `tk-engine`: ván với máy ở mọi mức, kể cả `sovereign`, và hint trả `unavailable`.

| Phần | Việc |
|---|---|
| `wire` | Đọc request nghiêm ngặt (key trùng, `1.0`, `-0`, thuộc tính lạ đều bị từ chối), ghi response |
| `game` | Một ván trong bộ nhớ: luật, đồng hồ, pause, undo; dựng lại ván và receipt từ event |
| `store` | SQLite: event, trạng thái, đồng hồ và receipt trong một transaction; migration |
| `service` | Một luồng giữ mọi ván; quyền theo ghế, idempotency, hint, lượt máy |
| `search` | Chỗ cắm engine (`Engines`); nối `tk-engine` ở PR sau |

## Dùng
Trong cùng tiến trình: `Host::open(path, None)`, rồi `handle` (kiểu Rust) hoặc `submit_wire` (JSON). `actor` do transport xác định, không bao giờ lấy từ message.

Ngoài tiến trình: `tk-host --db FILE`, mỗi dòng một message JSON qua stdin/stdout. Ai mở tiến trình là chủ duy nhất. Dòng không trả lời được trên wire thì báo ở stderr. Client không đọc stdout thì Host vẫn chạy đồng hồ, chỉ thôi nhận thêm request khi có 256 câu trả lời chưa được đọc; vì thế ở đây không ai nhận `busy` do hàng đợi đầy. Request kiểu Rust chịu đúng các giới hạn của wire, sai thì trả `invalid_request`. Mỗi file DB chỉ một Host mở được; đường dẫn rỗng hoặc `:memory:` bị từ chối vì không giữ được gì.

Wire v1 không có lệnh xóa ván hay chia quyền xem, nên hai việc đó là hàm Rust: `set_seats`, `delete_match`, `delete_study`. Ghế của máy thuộc Host: `set_seats` từ chối cấp, và quyền ghi nhầm trong DB cũng không có tác dụng.

## Quy ước
- **Thời điểm nhận lệnh:** request được đóng dấu giờ và xếp hàng dưới cùng một khóa. Lệnh đến trước lúc hết giờ luôn được xét trước cờ rơi, dù Host xử lý muộn hơn. Nếu kết quả hết giờ chưa ghi được xuống đĩa, ván đứng yên: mọi lệnh, hint và lần đọc trạng thái trả `unavailable`, máy cũng không đi, cho tới khi ghi xong.
- **Hai cách đọc đồng hồ:** receipt và snapshot đọc theo lúc request đến, và phát lại y nguyên. Giờ còn lại lưu xuống đĩa thì theo giờ thật lúc ghi, vì đó là chỗ ván chạy tiếp sau khi Host bị tắt đột ngột.
- **Lệnh đang chờ xử lý:** nếu một lệnh làm dừng đồng hồ đang chạy (hoặc nước của máy) đã đến và Host sẽ nhận, giờ lưu xuống đĩa chỉ trừ tới lúc lệnh đến. Người đã đi kịp giờ không bị mất giờ vì Host chậm. Để biết điều đó, Host xét trước các lệnh đang chờ của ván theo đúng thứ tự và đúng luật sẽ dùng thật. Lệnh sẽ bị từ chối (sai revision, trùng `request_id`, sai hoặc mất ghế, hoặc vì một lệnh đứng trước) không giữ giờ lại được. Chỉ lỗi đọc ghi đĩa là không đoán trước được. Vì vậy sau mỗi việc trong ván (lệnh, nước máy, đổi ghế, xóa ván), Host so lại giờ đã lưu với hàng đợi còn lại và ghi lại ngay nếu lệch; ghi lại cũng lỗi thì một giây sau thử tiếp.
- **Hàng đợi có giới hạn:** tối đa 256 request chờ cùng lúc cho cả Host, dù vào bằng `submit`, `handle` hay `submit_wire`. Quá số đó thì trả `busy` ngay, chưa có gì xảy ra và client gửi lại y nguyên được. Đổi ghế và xóa có 64 chỗ riêng (quá thì `StoreError::Busy`), nên dồn request không chặn được việc thu hồi quyền. Nhờ có giới hạn, Host luôn xét được hết hàng đợi.
- **Chơi online sau này** phải chống dồn lệnh ngay từ đầu vào: giới hạn theo từng người và từng kết nối trước khi request tới Host. Giới hạn 256 ở đây là chung, nên một người dồn lệnh có thể làm người khác nhận `busy`. Với ván local và ván với máy thì chấp nhận được.
- **Đồng hồ khi Host tắt:** dừng. Đội A đã đồng ý cho ván local và ván với máy ở v1; chơi online sau này cần quy ước riêng. Tắt bình thường giữ đúng giờ đã dùng tới lúc bắt đầu tắt; thời gian Host xử lý nốt hàng đợi không tính cho ai. Tắt đột ngột thì chạy tiếp từ lần ghi cuối, trả lại tối đa khoảng 5 giây kể cả khi Host bận, cộng thời gian một lệnh sẽ được nhận của ván đó đã nằm chờ. Ván chỉ chạy đồng hồ khi đã được mở lại sau restart.
- **Undo** đưa đồng hồ về lúc lượt đó bắt đầu. Undo và pause ván local cần giữ cả hai ghế.
- **Receipt** không lưu nguyên văn mà dựng lại từ event, gồm cả clock sample cũ và ghế lúc đó. Receipt không bao giờ bị sửa lại. Người đã mất một ghế có trong receipt thì nhận `forbidden` khi phát lại; UI bỏ receipt cũ và gọi `get_snapshot` theo quyền hiện tại (Đội A đã chốt).
- **`sample_seq`** cấp theo khối 1024 đã ghi trước xuống đĩa, nên vẫn tăng sau khi bị tắt đột ngột.
- **Máy:** kết quả search chỉ được dùng khi đúng lượt đã hỏi còn trên bàn, và được kiểm luật lại. Đề nghị hòa không làm máy nghĩ lại từ đầu. Máy từ chối mọi đề nghị hòa bằng một event riêng. Search hỏng ba lần trong một lượt thì Host thôi thử tới lượt khác hoặc khi mở lại ván. Không ghi được nước máy, hoặc chưa mở được search, thì mỗi giây thử lại và không tính là hỏng. Tối đa 64 ván cùng nghĩ, ván khác chờ tới lượt.
- **Hint:** mỗi người một hint mỗi ván, tối đa 4 search cùng lúc, quá thì `busy`.

Mã lỗi ở những chỗ giao ước để ngỏ:

| Tình huống | Mã |
|---|---|
| Không có quyền xem ván | `not_found`, `current_rev` null |
| Xem được nhưng không giữ ghế, hoặc đã mất ghế ghi trong receipt; policy tắt undo, pause, hint | `forbidden` |
| Đi khi chưa tới lượt | `illegal_move` |
| Claim hoặc hint sai lượt; đi, claim hoặc hint khi đang pause; ply ngoài range | `not_applicable` |
| Lệnh tới sau khi hết giờ | `stale_revision`, vì Host đã ghi kết quả hết giờ |
| Đã hết giờ nhưng chưa ghi được kết quả | `unavailable` |
| Hàng đợi của Host đầy, `current_rev` null; hoặc quá số hint cùng lúc | `busy` |

## Lưu trữ và rollback
`events` là lịch sử chỉ thêm; `matches` giữ trạng thái hiện tại. WAL, `synchronous = FULL`. Khi nâng version, Host chạy thử trên bản sao, replay lại mọi ván, giữ bản gốc ở `<file>.v<N>.bak`, rồi mới nâng file thật trong một transaction. Quay lại: đóng Host và đặt file `.bak` về tên cũ. Host cũ từ chối file của Host mới hơn.

## Nghiệm thu A1
Cột "Host thật" là `tests/acceptance.rs` và `tests/process.rs`. Cột "Luồng máy" là `tests/engine_seam.rs`: test tự tay trả nước thay engine, chỉ kiểm cách Host xử lý search, **không** tính là nghiệm thu.

| Mục | Host thật | Luồng máy | Còn thiếu |
|---|---|---|---|
| A1-01 | Local | Có | Máy thật (B3) |
| A1-02 | Đủ | | |
| A1-03 | Đủ | | |
| A1-04 | Lệnh và lần đọc cũ | Kết quả search cũ | Máy thật (B3) |
| A1-05 | Đủ cho local, gồm tắt đột ngột | Máy không đi hai lần | Máy thật (B3) |
| A1-06 | Đủ | | |
| A1-07 | Đủ | | |
| A1-08 | Hai người | Máy từ chối hòa | Máy thật (B3) |
| A1-09 | Đủ, trừ thế khóa | Máy hết giờ | Thế khóa còn quân mà `tk-rules` chưa chứng minh được: hết giờ vẫn tính thua |
| A1-10 | Local | Undo với máy | Máy thật (B3) |
| A1-11 | Đủ | | |
| A1-12 | Đủ | | |
| A1-13 | Chỉ các mã lỗi | Có | Engine thật (B3) |
| A1-14 | Đủ | | |
| A1-15 | Đủ | | |
| A1-16 | Phía Host | | UI không lùi rev (Đội A) |
| A1-17 | `tk-host` local trên Windows/Linux trong CI | | 2 màu × 5 mức (`easy`, `medium`, `hard`, `sovereign`, `auto`) cần B3; máy thật cần Đội A |

## Chưa có
- **Cờ thế:** contract riêng theo quyết định ngày 30/12/2026.
- **Engine:** `tk-engine` đã có trong repo nhưng chưa nối vào Host; "B3" trong bảng trên là chờ bước nối đó.
- **Thử thật:** ngủ/thức máy (đồng hồ hệ thống có thể tính hoặc không tính lúc ngủ tùy hệ điều hành), mất điện, đĩa đầy trên phần cứng thật.

## Thư viện ngoài
Chọn bản có giấy phép cho phép phân phối đóng, khóa trong `Cargo.lock`.

| Trong chương trình | Giấy phép |
|---|---|
| `rusqlite` 0.44.0, `libsqlite3-sys` 0.41.0 | MIT |
| SQLite 3.55.0 (kèm trong `libsqlite3-sys`) | Public domain |
| `serde_json` 1.0.157, `serde_core` 1.0.230, `itoa` 1.0.19, `bitflags` 2.13.3, `smallvec` 1.16.7, `fallible-iterator` 0.3.0, `fallible-streaming-iterator` 0.1.9 | MIT hoặc Apache-2.0 |
| `zmij` 1.0.23 | MIT |
| `memchr` 2.8.4 | MIT hoặc Unlicense |

Chỉ khi build: `cc`, `find-msvc-tools`, `shlex`, `pkg-config`, `vcpkg` (MIT hoặc Apache-2.0). `Cargo.lock` còn ghi `serde`, `serde_derive`, `syn`, `quote`, `proc-macro2`, `unicode-ident` nhưng không gói nào được build. Khi phát hành cần kèm các thông báo giấy phép MIT.

## Kiểm
```sh
cargo test --locked -p tk-host
```
