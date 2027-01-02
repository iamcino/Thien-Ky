# tk-host: Host của Thiên Kỳ

Nơi duy nhất được thay đổi ván đấu. Host nói [wire v1](../../contracts/v1/README.md) và [cờ thế puzzle-v1](../../contracts/puzzle-v1/README.md), hỏi `tk-rules` mọi câu về luật và ghi từng revision vào SQLite trước khi trả lời. Chơi với máy ở cả năm mức và xin hint chạy bằng [`tk-engine`](../engine/README.md).

| Phần | Việc |
|---|---|
| `wire` | Đọc request nghiêm ngặt (key trùng, `1.0`, `-0`, thuộc tính lạ đều bị từ chối), ghi response |
| `game` | Một ván trong bộ nhớ: luật, đồng hồ, pause, undo; dựng lại ván và receipt từ event |
| `store` | SQLite: event, trạng thái, đồng hồ và receipt trong một transaction; migration |
| `saved` | Mọi ván và thế đã mở của một người thành một file văn bản, và nạp file đó lại |
| `puzzle` | Cờ thế: kho và danh sách, luật của một lượt giải, điểm, bảng trong DB |
| `service` | Một vòng lặp giữ mọi ván, chạy trong luồng riêng hoặc do người dùng gọi (`Pump`); quyền theo ghế, idempotency, hint, lượt máy |
| `search` | Chỗ chạy search (`Searches`) và chỗ cắm engine (`Engines`) |
| `engine` | `TkEngines`: cắm `tk-engine` vào chỗ đó, không tự mở luồng, không tự đọc đồng hồ |

## Dùng
Trong cùng tiến trình: `Host::open(path, Some(Arc::new(TkEngines::new())))`, rồi `handle` (kiểu Rust) hoặc `submit_wire` (JSON). Đưa `None` thay cho engine thì ván với máy và hint trả `unavailable`. `actor` do transport xác định, không bao giờ lấy từ message.

Muốn tự đưa đồng hồ, chỗ chạy search hay hàm ghi lỗi thì dùng `Host::with(path, Setup { time, searches, log })`. `Setup::new(engines)` là bộ mặc định: đồng hồ hệ thống, mỗi search một luồng, lỗi ra stderr.

Nơi không có luồng, như trình duyệt: `Host::without_thread(path, setup)` trả về `Host` và `Pump`.
- Gọi `pump.run()` sau mỗi request, mỗi search xong, và khi hết số thời gian mà lần gọi trước trả về. Mọi câu trả lời chạy bên trong `run()`. Không gọi thì Host đứng yên, kể cả đồng hồ; lệnh vẫn được xét theo lúc nó đến.
- Chỉ dùng các hàm trả lời bằng callback: `submit`, `submit_wire`, `submit_seats`, `submit_match_deletion`, `submit_study_deletion`, `submit_save`, `submit_load`. `handle`, `set_seats`, hai hàm xóa, `save` và `load` đứng chờ kết quả, nên gọi ở đây sẽ chờ mãi.
- `Searches::start` giao thế cờ cho nơi khác nghĩ và trả về cách hủy. Kết quả đưa lại qua `Done::found`; `Done` bị bỏ thì tính là search hỏng, nên một search bị mất không làm ván đứng.
- Đóng: bỏ `Host` rồi gọi `run()` thêm một lần, nó trả `None` khi đã ghi xong và nhả file. Sắp bị tắt mà không kịp đóng thì gọi `pump.save_clocks()` để ghi đồng hồ ngay, rồi vẫn gọi `run()` như thường.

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
- **Hint:** mỗi người một hint mỗi ván, tối đa 4 search cùng lúc, quá thì `busy`. Hint luôn là nước tốt nhất engine tìm được, không theo mức của ván.
- **Thời gian nghĩ:** máy nghĩ tối đa 5 giây một nước, hint tối đa 1 giây. Ván có đồng hồ thì ít hơn, theo giờ còn lại của bên đến lượt. Các mức dưới Thiên Vương dừng theo số nút nên thường trả lời trong vài chục mili giây; muốn máy trông như đang nghĩ thì UI tự chờ thêm.
- **Sức máy:** event tạo ván giữ điểm luyện tập của người chơi lúc đó, mỗi event nước máy giữ sức đã dùng (`strength`). `seed` của ván tính từ ID ván. Mở lại Host thì máy đi tiếp từ sức của nước máy mới nhất, **kể cả khi nước đó đã bị undo**: đó là điều Auto đã biết về người chơi, và chỉ dùng cho tới khi máy đọc lại xong ván. Không tắt mở thì máy cũng giữ đúng số đó. Wire v1 không có trường cho các số này.
- **Điểm luyện tập** của người tạo ván tính lại từ mọi ván đã xong với máy của họ mỗi khi tạo ván với máy, theo thứ tự tạo, như Dịch Trận. Mỗi ván lấy sức trung bình của các nước máy còn trên bàn lúc hết ván; nước đã undo không tính. Xóa ván nào thì ván đó thôi tính; ván có dữ liệu hỏng cũng không tính và không cản việc tạo ván mới. Ván dưới 10 ply không tính. Ván có dùng undo hay hint **vẫn tính**, nên ai thắng nhờ hint sẽ gặp máy mạnh hơn ở ván sau. Mất chừng 45 ms cho 1.000 ván đã xong, mỗi ván 80 ply; Host chung cho nhiều người thì cần cách nhanh hơn.
- **Bộ nhớ:** mỗi ván đang chơi với máy giữ một engine chừng 35 MB, nhiều nhất 8 ván gần nhất; ván xong hay bị xóa thì bỏ ngay. Quá 8 ván cùng lúc thì engine của ván cũ được dựng lại từ sức đã lưu; khi đó, nếu đồng hồ còn ít giờ, Auto có thể không kịp đọc lại ván và giữ nguyên sức. 64 ván cùng nghĩ một lúc cần chừng 2,3 GB.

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
`events` là lịch sử chỉ thêm; `matches` giữ trạng thái hiện tại. WAL, `synchronous = FULL`. Version hiện tại là 2; bản 2 chỉ thêm ba bảng cho cờ thế, bốn bảng cũ không đổi. `puzzle_events` là lịch sử chỉ thêm của mỗi thế; `puzzles` tóm tắt nó cho danh sách.

**Nâng version** chạy khi mở file của Host cũ:
1. Chạy thử trên bản sao, rồi giữ bản gốc ở `<file>.v<N>.bak`.
2. Nâng file thật trong một transaction: mọi bước, rồi replay lại mọi ván, hỏng chỗ nào thì file trở về như cũ.

Ván đã hỏng từ trước thì để nguyên và không cản việc nâng; ván nào trước đó còn đọc được mà sau khi nâng lại không thì dừng. Nơi không có hệ thống file, như trình duyệt, thì đưa `Setup::backup`: Host gọi `begins` trước lần ghi đầu tiên, dồn hết WAL vào file chính, rồi gọi `copy` để nơi kia tự giữ bản sao, lỗi thì chưa có gì thay đổi. Quay lại: đóng Host và đặt file `.bak` về tên cũ. Host cũ từ chối file của Host mới hơn.

### Tải ván ra file và nạp lại
`save(actor)` trả về mọi ván và study mà người đó tạo, và mọi thế đã mở, thành một file văn bản: dòng đầu ghi loại file, version và số lượng, rồi mỗi ván một dòng JSON với đủ lịch sử, kể cả ván chưa xong, đồng hồ và sức máy. Nạp vào Host khác thì ván đi tiếp như ở chỗ cũ, điểm luyện tập cũng vậy. `load(actor, text)` ghi các ván đó cho người đang nạp, dù file do ai tải ra.

- **Chỉ thêm, không bao giờ đè hay xóa.** Mỗi ván trong file rơi vào đúng một loại:

| Loại | Ở đây đang có | Việc làm |
|---|---|---|
| `added` | Chưa có ván này | Thêm |
| `continued` | Có, và file đi tiếp từ đúng chỗ đó | Nối phần còn thiếu |
| `known` | Có, bằng hoặc nhiều hơn file | Không làm gì |
| `different` | Có, nhưng đã đi hướng khác, hoặc thuộc người khác | Giữ ván đang có, không lấy của file |

- Nạp cả file trong một transaction: lỗi ghi đĩa thì không có gì thay đổi. Nạp lại cùng một file là vô hại.
- File đã ra ngoài tầm tay của Host, nên mỗi dòng được đọc nghiêm ngặt như wire, rồi **chơi lại từng sự kiện từ đầu** bằng đúng đoạn code mà Host dùng khi chơi thật, kể cả nước đã undo. Kết quả phải giống hệt file: nước đi, undo, claim, đề nghị hòa, pause, kết quả, đồng hồ, và nội dung từng request. Vì vậy ván đã nạp thì gửi lại request cũ nào cũng nhận đúng receipt cũ.
- Dòng hỏng hay thiếu chỉ mất đúng ván đó và được đếm trong `unreadable`.
- `save` tự đọc lại từng dòng trước khi trả. Ván không nạp lại được thì không đưa vào file mà đếm trong `left_out`: ván hỏng, hoặc ván có người khác cùng đi. Ván online sau này cần quy ước riêng.
- File không được ký. Ai sửa file thành một ván khác hợp lệ từ đầu tới cuối thì nạp được, kể cả sức máy. Với ván local và ván với máy thì chỉ người đó tự dối mình; không dùng file này để tính hạng online.
- Nạp 1.000 ván 80 ply mất chừng hai giây, lúc đó Host không làm việc khác. Mỗi ván như vậy chừng 14 KB.
- Wire v1 không có lệnh cho hai việc này, nên đây là hàm Rust.

**Cờ thế trong file.** Mỗi thế đã mở là một dòng: thế nào, mở lúc nào, và mọi lệnh đã được nhận kèm điều Host đã trả, kể cả của các lượt đã bỏ. File có cờ thế mang version 2 và ghi version của kho; không có thì vẫn là version 1 để Host cũ đọc được.
- Trong file không có điểm. Khi nạp, mỗi lệnh được xét lại từ đầu theo lời giải trong kho, rồi điểm mới tính ra từ đó. Nước, gợi ý hay lời giải không đúng thì cả dòng vào `unreadable`.
- Bốn loại `added`, `continued`, `known`, `different` như với ván, theo ID `puz-`. Cùng một thế mà mở riêng ở hai nơi là hai lịch sử khác nhau: giữ bản ở đây, không cộng điểm hai lần.
- Thế không còn trong kho thì không kiểm được, nên khi tải ra nó vào `left_out`, khi nạp thì vào `unreadable`.

## Cờ thế
Lệnh, điểm và bảng trạng thái theo [giao ước](../../contracts/puzzle-v1/README.md). Kho và lời giải nằm trong [`tk-engine`](../engine/README.md#cờ-thế), nên Host trả lời ngay, không mở search và không cần engine đang chạy. `Setup::puzzles` chọn kho, mặc định là kho kèm engine.

- **Đúng hay sai** là do lời giải trong kho quyết định, nhưng `tk-rules` phải đồng ý: nước phải đúng luật, nước máy đỡ phải đúng luật, và chỉ thế chiếu hết thật mới tính là giải xong. Hai bên không khớp, bản ghi không khớp lời giải, hay lời giải trong kho không đọc được thì trả `unavailable`: không báo sai, không mất lượt, không trừ điểm.
- **Ghi trước, trả lời sau.** Nước đi, gợi ý, lời giải và lượt mới đều ghi xuống đĩa cùng receipt trong một transaction. Không ghi được thì không đưa gợi ý.
- **Receipt** dựng lại từ lịch sử, nên phát lại đúng như cũ kể cả khi kho đã đổi. Mỗi lần mở một thế ghi thêm một dòng nhỏ để phát lại receipt `selected`.
- **Gợi ý** là nước mà lời giải mẫu đi từ thế đó, nên mức `piece` rồi `move` luôn chỉ cùng một quân.
- **Lời giải đã xem** được giữ nguyên: xin lại thì nhận đúng đường đó, kể cả ở lượt sau.
- **Danh sách** đọc kho trong bộ nhớ và tiến độ trong một lần đọc DB. Con trỏ trang mang version của kho, thế cuối cùng đã hiện và dấu của bộ lọc cùng người hỏi. `progress_rev` là tổng (`rev` + 1) của mọi thế đã mở, nên không bao giờ giảm.
- **Thế đã rút khỏi kho**, hoặc cùng ID mà khác thế cờ, số nước hay độ khó: vẫn đọc được, điểm vẫn tính, receipt vẫn phát lại; đi tiếp, gợi ý và lượt mới trả `unavailable`. Mở lại thế mình đã mở thì được, mở lần đầu thì `not_found`.
- Lệnh của ván thường với ID `puz-` trả `not_applicable`, sau khi đã xét người hỏi, `rev` và ghế. ID đó dành riêng cho cờ thế: file có ván thường mang ID như vậy không nạp được.
- Điểm cờ thế không dính tới điểm luyện tập, Auto hay hạng online.

| Mục nghiệm thu | Ở đâu | Còn thiếu |
|---|---|---|
| P02, P03, P04, P06, P08 | `tests/puzzle.rs`, cả 700 thế | |
| P05 | `tests/puzzle.rs`, và mọi câu trả lời trong test được so với schema | |
| P07 | `tests/puzzle.rs`, `puzzle/desk.rs`, `puzzles.test.mjs` | |
| P09 | `store.rs`, `upgrade.test.mjs`, `chrome.mjs` | Mất điện thật |
| P10 | `tests/puzzle.rs`, `tests/saved.rs` | |
| P12 | Toàn bộ test cũ | |
| P01 | `tk-engine` | |
| P11 | | UI của Đội A |

## Nghiệm thu A1
Cột "Host thật" là `tests/acceptance.rs` và `tests/process.rs`. Cột "Máy thật" là `tests/machine.rs` và `tests/process.rs`, chạy với `tk-engine`. Cột "Luồng máy" là `tests/engine_seam.rs`: test tự tay trả nước thay engine, chỉ kiểm cách Host xử lý search, **không** tính là nghiệm thu.

| Mục | Host thật | Máy thật | Luồng máy | Còn thiếu |
|---|---|---|---|---|
| A1-01 | Local | 2 màu × 5 mức | Có | |
| A1-02 | Đủ | | | |
| A1-03 | Đủ | | | |
| A1-04 | Lệnh và lần đọc cũ | Undo và pause lúc máy đang nghĩ | Kết quả search cũ | |
| A1-05 | Đủ cho local, gồm tắt đột ngột | Đóng, mở lại và tắt đột ngột khi máy đang nghĩ | Máy không đi hai lần | |
| A1-06 | Đủ | | | |
| A1-07 | Đủ | | | |
| A1-08 | Hai người | Từ chối hòa, chiếu hết | Máy từ chối hòa | |
| A1-09 | Đủ, trừ thế khóa | | Máy hết giờ | Thế khóa còn quân mà `tk-rules` chưa chứng minh được: hết giờ vẫn tính thua |
| A1-10 | Local | Undo, pause | Undo với máy | |
| A1-11 | Đủ | | | |
| A1-12 | Đủ | | | |
| A1-13 | Các mã lỗi | Hint và hủy hint | Có | |
| A1-14 | Đủ | | | |
| A1-15 | Đủ | | | |
| A1-16 | Phía Host | | | UI không lùi rev (Đội A) |
| A1-17 | `tk-host` local trên Windows/Linux trong CI | 2 màu × 5 mức qua `tk-host`, đồng hồ thật, trong CI | | Chạy qua UI trên thiết bị thật (Đội A) |

## Chưa có
- **Đo với người thật:** tỉ lệ người chơi được ở mỗi mức mới đo bằng máy giả lập người, xem README của engine.
- **Máy hỏng:** wire v1 chưa có trường báo máy không tìm được nước sau ba lần thử; ván khi đó đứng ở lượt máy. Nước máy đến không kèm báo hiệu, UI phải đọc lại trạng thái.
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
`tests/pump.rs` chạy Host không luồng, test tự đóng vai trình duyệt và engine; có một test so từng câu trả lời với Host có luồng. `tests/saved.rs` tải ván ra, nạp vào Host khác, rồi sửa hỏng từng giá trị trong file: hoặc bị từ chối, hoặc ván nạp vào phải dùng được trọn vẹn. `tests/puzzle.rs` chơi cờ thế qua Host thật với kho thật, và làm điều tương tự với dòng cờ thế trong file.

```sh
cargo test --locked -p tk-host
```
