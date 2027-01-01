# Host chạy trong trình duyệt: thiết kế và kết quả thử

**31/12/2026, Đội B. Đề xuất, chưa phải sản phẩm.** Phần thử nằm ở `trials/web-host`, trên main `820d156`.

## Đề xuất
Dùng lại chính `tk-host`, không viết Host thứ hai. Biên dịch nó sang WASM, chạy trong một Web Worker riêng, và giữ SQLite làm nơi lưu ván. File SQLite nằm trong OPFS, vùng file riêng mà trình duyệt cấp cho từng trang web.

```
trang (MatchClient, Cino UI)
  │ exchange(request)            một tab giữ quyền ghi (Web Locks)
  ▼
Worker Host: tk-host.wasm ── SQLite ── OPFS
  │ thế cờ, mức, giờ còn lại      ▲ nước đi đề nghị
  ▼                               │
Worker engine: tk-engine.wasm ────┘
```

Lý do chính: OPFS cho Worker đọc ghi đồng bộ, nên lời hứa "ghi xong mới trả lời" giữ nguyên từng dòng code đã được review. IndexedDB chỉ có đường bất đồng bộ, dùng nó thì phải viết lại phần lưu và thứ tự xử lý của Host, rồi nuôi hai bản.

## Dùng chung được gì

| Phần của `tk-host` | Trong trình duyệt |
|---|---|
| `wire`, `game`, toàn bộ luật xét lệnh, câu SQL, schema | Giữ nguyên |
| Vòng lặp của Host | Tách thành `pump()`: làm hết việc rồi trả về số ms được nghỉ. Bản native gọi nó trong luồng cũ, trình duyệt gọi sau mỗi message và bằng `setTimeout` |
| Giờ | Đã có trait `Time`; trình duyệt đưa vào `performance.now()` |
| Mở luồng cho search | Cần một chỗ cắm mới, xem phần engine |
| `set_seats`, `delete_match`, `delete_study` | Đang chặn để chờ kết quả, trong trình duyệt sẽ tự chờ mình mãi. Cần bản trả lời bằng callback |
| Nâng cấp DB (chép, đổi tên file) | `std::fs` không có trong trình duyệt. Phải xong trước khi có schema v2; schema v1 chưa cần |
| Báo lỗi ra stderr | Mất hút trong trình duyệt. Cần cho Host nhận một hàm ghi lỗi |
| `catch_unwind` | WASM không bắt được panic. Worker chết thì mở Worker mới từ DB |

Lớp file cho SQLite cần `unsafe`, mà workspace đang cấm. Vì vậy nó ở crate riêng, `crates/host` vẫn không có `unsafe`. Bản thử viết lớp này khoảng 200 dòng Rust và 30 dòng JS trên `rsqlite-vfs`, không cần `wasm-bindgen`. Gói có sẵn `sqlite-wasm-vfs` cũng dùng OPFS nhưng kéo theo `wasm-bindgen` và công cụ sinh JS.

## Đã thử
Chromium chạy trên máy thử Linux với Rust 1.97. Chrome, Firefox (Linux) và Safari (macOS) chạy trên máy của GitHub với Rust 1.101.0. Ô trống là chưa thử.

Host thật, `MatchClient` của PR 15 (`3db75ae`) không sửa một dòng nào. Không có engine trong Host, chưa có Cino UI.

| Kiểm | Chromium 158 | Chrome 159 | Firefox 162 | Safari 27.2 |
|---|---|---|---|---|
| Cả ván: tạo, mất receipt rồi gửi lại, Worker chết, pause, undo, mở lại, PGN | Đạt | Đạt | Đạt | Đạt |
| Hết giờ tự kết thúc, không cần ai gửi gì | Đạt | Đạt | Đạt | Đạt |
| Tab thứ hai bị từ chối, rồi giành quyền và nhận đúng receipt cũ | Đạt | Đạt | Đạt | Đạt |
| Tắt ngang trình duyệt, mở lại gửi lại lệnh | Đạt 25 lần | Đạt 1 lần | Đạt 1 lần | Đạt 1 lần |
| Hết chỗ lưu | Đạt | | | |
| Tải lại trang không được trả thêm giờ | Đạt | | | |
| Engine thật nghĩ ở Worker khác, Host vẫn trả lời | Đạt | Đạt | Đạt | Đạt |
| Một nước đi, gồm ghi đĩa (p50 / p95) | 0,7 / 1,5 ms | 1,0 / 1,5 ms | 3 / 4 ms | 1 / 2 ms |

- Chromium gọi `fdatasync` đúng một lần cho mỗi nước đi (xem bằng `strace`).
- Trong 25 lần tắt ngang, receipt cuối cùng đã tới trang luôn còn nguyên. Lệnh chưa có trả lời thì gửi lại đúng ID là có receipt, không đi hai lần.
- File WASM 1,6 MB, nén gzip còn 0,6 MB. Mở Host mất 20 đến 185 ms.
- Phần sửa `crates/host` chỉ là tách vòng lặp. 101 test native vẫn đạt.
- WebKitGTK 2.52 tắt OPFS sẵn, bật lên cũng không có file đồng bộ. Host báo `storage_blocked` đúng như thiết kế.

## Giữ ván an toàn
- **Đóng tab, reload:** trang báo Host ghi giờ và đóng file. Không kịp thì như tắt đột ngột: ván còn đủ, đồng hồ được trả lại tối đa khoảng 5 giây.
- **Receipt:** Host dựng lại từ DB như bản native. Journal của client là một dòng trong IndexedDB, ghi với `durability: 'strict'`.
- **Hai tab:** tab giữ Web Lock là tab duy nhất có Host. Tab sau nhận `in_use` và UI hỏi "Chơi ở đây?"; đồng ý thì tab cũ đóng Host rồi nhường. OPFS cũng chỉ cho một nơi mở file, nên quên khóa vẫn không ghi đè nhau được. Không dùng `SharedWorker` vì nó không mở được file đồng bộ.
- **Hết chỗ:** Host trả `unavailable`, không tăng rev; có chỗ lại thì gửi lại đúng lệnh cũ là đi tiếp. Journal nằm cùng hạn mức nên cũng có thể lỗi, vì vậy lỗi P2 của PR 15 (lưu journal lỗi thì client bị khóa) cần sửa trước.
- **Không có OPFS hoặc bị chặn:** Host từ chối mở và nói rõ lý do. Đề xuất cho người chơi bấm "Chơi không lưu", khi đó DB nằm trong RAM và UI luôn hiện chữ "không lưu". Không tự chuyển sang chế độ này.
- **Trình duyệt tự xóa:** Safari có thể xóa dữ liệu của trang sau bảy ngày dùng trình duyệt mà người chơi không chạm vào trang ([MDN](https://developer.mozilla.org/docs/Web/API/Storage_API/Storage_quotas_and_eviction_criteria)). Cần xin `navigator.storage.persist()` và có nút tải ván về máy. Không hứa giữ mãi.

## Đồng hồ
- Lệnh được đóng dấu lúc Worker nhận, muộn hơn lúc bấm tối đa bằng việc Host đang làm dở. Lâu nhất đo được là 27 ms.
- Trang bị đóng băng mà Worker còn sống thì giờ vẫn trôi: thử 2 giây, mất 2 giây. Quy ước "Host tắt thì đồng hồ dừng" chỉ áp dụng khi Worker đã đóng.

## Cắm engine sau này
Host không chạy search trong Worker của mình, vì như vậy mọi lệnh phải chờ. Thay chỗ `thread::spawn` trong `Worker::search` bằng một seam: `start(ticket, need, game, stop)`, xong thì trả `ticket` và `Report`.

- **Native:** mở luồng và dùng `Engines` như hiện nay.
- **Trình duyệt:** gửi thế cờ gốc, các nước đã đi, mức và giờ còn lại cho Worker engine. `Engines` cùng `tk-engine` chạy ở bên đó.
- **Hủy:** kết thúc Worker engine, không cần chờ. Đo được dưới 1 ms, mở Worker mới tối đa 26 ms. Cách này không cần `SharedArrayBuffer`, tức là không bắt trang phải có header COOP và COEP.
- **Kết quả cũ:** Host đã bỏ theo `ticket`, và luôn xét lại luật trước khi ghi.

Việc nối engine (luồng B3) và Web Host cùng sửa chỗ này trong `service.rs`. Cino đã chọn nối engine trước (31/12), nên PR 1 dưới đây làm sau khi PR đó lên main và chuyển chỗ mở luồng sang seam này.

## Chia PR
1. **B, `crates/host`:** `pump()`, seam cho search, xóa và đổi ghế bằng callback, hàm ghi lỗi. Bản native chạy y như cũ.
2. **B, `crates/host-web`:** crate WASM, lớp file, Worker, `exchange()`, khóa tab, journal, test trên trình duyệt. Đội A duyệt job CI và nối `MatchClient`.
3. **B, sau khi engine đã nối vào Host:** Worker engine, máy đi và gợi ý trên Web, 2 màu và 5 mức.
4. **B và A:** xin giữ dữ liệu lâu dài, tải ván về và nạp lại, nâng cấp DB trong trình duyệt, chế độ "không lưu".

`wire v1` không đổi. Các lý do `in_use`, `storage_blocked`, `storage_full` là của `exchange()` lúc mở, không phải mã lỗi trên wire.

## Chưa chứng minh
- Mất điện thật. Đã thử tắt ngang trình duyệt, chưa thử tắt máy. Mới xem được lệnh ghi đĩa của Chromium trên Linux.
- iPhone, iPad, Android, máy yếu, Windows.
- Tab nằm nền lâu, máy ngủ rồi thức, trình duyệt tự xóa dữ liệu.
- Chặn lưu trữ trong Chrome mới chỉ giả lập. Cửa sổ ẩn danh chưa thử.
- Máy đi thật qua Host trên Web: engine mới chạy cạnh Host, chưa nối.
