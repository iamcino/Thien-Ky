# tk-host-web: Host trong trình duyệt

Chính [`tk-host`](../host/README.md) biên dịch sang WebAssembly, không phải Host thứ hai. Nó chạy trong một Web Worker riêng và lưu ván bằng SQLite vào OPFS, vùng file riêng mà trình duyệt cấp cho từng trang web. Máy đi và hint chạy bằng chính [`tk-engine`](../engine/README.md), trong các Worker riêng.

```
trang: openLocalBrowserSession, MatchClient, journal, khóa tab (clients/web)
  │ exchange(request), close()      một trang giữ quyền
  ▼
Worker: host-worker.mjs ─ tk_host_web.wasm ─ SQLite ─ OPFS
  │ thế cờ, mức, giờ còn lại      ▲ nước tìm được
  ▼                               │
Worker: engine-worker.mjs ─ tk_host_web.wasm, chỉ dùng phần engine
```

| File | Việc |
|---|---|
| `web/browser-host.mjs` | Phần trang dùng: adapter cho `openLocalBrowserSession` |
| `web/host-worker.mjs` | Worker: mở file, gọi `pump` và hẹn giờ |
| `web/engines.mjs` | Ván nào dùng Worker engine nào |
| `web/engine-worker.mjs` | Một Worker engine |
| `src/host.rs` | Nhận message, trả câu trả lời |
| `src/searches.rs` | Chỗ cắm `Searches` của Host, và phần nghĩ trong Worker engine |
| `src/ask.rs` | Gói một lần tìm để gửi giữa hai Worker; có test native |
| `src/files.rs` | File của SQLite trên OPFS |
| `src/js.rs` | Mọi lời gọi qua lại với JavaScript. `unsafe` chỉ ở đây; `tk-host` vẫn không có |

## Dùng
```js
import {openLocalBrowserSession} from '/web/browser-session.mjs';
import {browserHost} from '/host/browser-host.mjs';
const openHost = browserHost('/host/tk_host_web.wasm');
const session = await openLocalBrowserSession('player-1', openHost);
```
Các file trong `web/` phải nằm cùng thư mục. Trang cần HTTPS hoặc localhost, không cần header COOP hay COEP. Server gửi file `.wasm` với kiểu nào cũng được.

- **Actor key** của session là actor mà Host gắn cho mọi request. Ván tạo bằng key này thì key khác nhận `not_found`, nên trang phải dùng mãi một key.
- **`exchange(request)`** nhận một request wire v1 và trả đúng câu trả lời của nó. Reject nghĩa là không ai biết request đã được làm hay chưa: gửi lại y nguyên. Host bị sập thì lần gọi sau tự mở lại từ DB. Quá 10 giây không có câu trả lời thì reject.
- **`close()`** làm nốt việc đang chờ, ghi đồng hồ rồi tắt Worker. Mất tối đa 1 giây, không bao giờ lỗi, và sau đó không còn lời gọi nào treo.
- Rời trang hay tải lại thì đồng hồ được ghi ngay ở `beforeunload`, rồi session gọi `close()`. Safari tắt Worker trước khi `close()` kịp chạy, nên cần cả hai; thiếu thì đồng hồ trả lại tối đa khoảng 5 giây. Trang được dựng lại bằng nút Back phải mở session mới, xem `session.signal`.
- **`onnote(text)`** nhận lỗi của Host cho người phát triển, mặc định ra console.

- **Mở Host luôn kết thúc.** Tải file `.wasm` không giới hạn tổng thời gian, để mạng chậm vẫn vào được; chỉ dừng khi 15 giây liền không nhận thêm byte nào. Sau đó Worker có 10 giây để sẵn sàng. Rời trang lúc đang mở thì dừng ngay, không đợi các giới hạn này. Dừng vì lý do nào thì khóa tab cũng được session nhả.

Host không mở được thì session ném nguyên lỗi `HostRefused`, `why` là một trong:

| `why` | Nghĩa | UI nên |
|---|---|---|
| `download_failed` | File của Host không tải được, tải dở rồi đứng, hoặc nhận về thứ khác (404, trang HTML) | Mời kiểm tra mạng và thử lại |
| `not_started` | Worker đã chạy nhưng Host không sẵn sàng trong 10 giây, hoặc bị sập lúc mở | Mời tải lại trang |
| `left` | Trang bị rời đi lúc đang mở. Safari ngắt mạng trước đó một chút, nên có thể là `download_failed` | Không cần báo; trang được dựng lại thì mở session mới |
| `storage_blocked` | Trình duyệt không cho trang lưu file, hoặc quá cũ | Nói rõ là không lưu được ván |
| `storage_full` | Không còn chỗ cho file đầu tiên | Nhờ người chơi dọn bớt |
| `too_new` | Ván do bản web mới hơn ghi | Tải lại trang |
| `database` | File ván không đọc được | Báo lỗi, không tự xóa |
| `in_use` | File đang bị nơi khác giữ. Khóa tab của session đã chặn trước, nên hiếm gặp | Như khi tab khác đang chơi |

Đây là lý do lúc mở, không phải mã lỗi của wire. Hết chỗ giữa chừng thì wire trả `unavailable`, rev không tăng và gửi lại y nguyên được.

## Engine
- **Mỗi ván với máy một Worker**, vì engine nhớ ván đang chơi; hint dùng chung một Worker. Nhiều nhất ba Worker, cái rảnh lâu nhất nhường chỗ. Cả ba đang bận thì máy thử lại sau một giây, hint trả `unavailable`. Mỗi Worker dùng chừng 35 MB khi đã nghĩ.
- **Hủy là tắt Worker**, không cần chờ và không cần `SharedArrayBuffer`. Undo lúc máy đang nghĩ thì máy bắt đầu lại từ sức đã lưu trong ván, và phải làm quen lại với lối chơi của đối thủ. Undo lúc tới lượt người thì không mất gì.
- **Worker engine hỏng kiểu gì cũng không làm dừng Host**: không tạo được, không tải được, 8 giây không lên, không gửi được thế cờ, lỗi lúc nghĩ, hay im lặng mãi. Lần tìm đó coi như thất bại: hint trả `unavailable`, máy thử lại, ba lần cho một lượt như bản native. Ván local đi tiếp. Lý do tới `onnote`, mở đầu bằng `tk-engine:`.
- **Lần tìm nào cũng có hạn:** hint 9 giây kể từ lúc được hỏi, tính cả lúc mở Worker, vì trang chỉ chờ 10 giây; máy 10 giây kể từ lúc bắt đầu nghĩ. Bình thường hint nghĩ 1 giây, máy nhiều nhất 5 giây. Hết hạn thì Worker đó bị tắt và nhường chỗ.
- Thời gian mở Worker được trừ vào giờ của bên đang đi trước khi engine chia giờ. Worker của Host đo khoảng đó bằng đồng hồ của chính nó, vì hai Worker có thể hiểu giờ khác nhau.

## Giữ ván an toàn
- Host chỉ trả receipt sau khi SQLite đã `flush` file (WAL, `synchronous = FULL`), như bản native.
- OPFS chỉ cho một nơi mở file, nên dù khóa tab có lỗi thì hai tab cũng không ghi đè nhau.
- Worker cũ vừa bị tắt có thể còn giữ file một lúc; Worker mới thử lại tối đa 2 giây rồi mới báo `in_use`.
- Đồng hồ chạy theo `performance.now()` của Worker. Bị tắt đột ngột thì trả lại tối đa khoảng 5 giây, như bản native.
- Trình duyệt vẫn có thể tự xóa dữ liệu của trang. Xin giữ lâu dài và tải ván về máy là phần sau.

## Build
```sh
rustup target add wasm32-unknown-unknown
cargo build --locked --profile web -p tk-host-web --target wasm32-unknown-unknown
# target/wasm32-unknown-unknown/web/tk_host_web.wasm, 1,8 MB, nén gzip còn 0,7 MB
```
SQLite là code C nên cần `clang` biên dịch được cho `wasm32`. Runner `ubuntu-latest` của GitHub có sẵn. Ngoài target này crate rỗng, nên build và test native không cần gì thêm.

## Kiểm
```sh
node --test --test-force-exit crates/host-web/tests/*.test.mjs
node crates/host-web/tests/chrome.mjs google-chrome
node crates/host-web/tests/visits.mjs 'LỆNH TẮT TRÌNH DUYỆT' LỆNH-MỞ ...   # Firefox, Safari
```
- `host-worker.test.mjs` chạy dưới Node, **không** phải trình duyệt: WASM và SQLite thật, ổ đĩa giả có thể hết chỗ và mất điện ở bất kỳ bước ghi nào. Phần chưa `flush` lúc đó có thể còn, mất hoặc còn một nửa. Sau 400 lần mất điện, mọi receipt đã trả vẫn còn nguyên và không lệnh nào được làm hai lần.
- `engines.test.mjs` cũng chạy dưới Node, mỗi Worker là một luồng: máy chơi tới hết ván ở 2 màu × 5 mức, hint, hủy hint, undo và sập giữa lúc máy đang nghĩ, Worker engine hỏng theo sáu kiểu.
- `silent.test.mjs` cho engine im lặng sau khi đã lên, với Host thật: hint được trả lời trước 10 giây, ba máy im lặng không chiếm hết chỗ.
- `browser-host.test.mjs` cũng chạy dưới Node, với trình duyệt giả và đồng hồ giả: tải treo trước hay giữa chừng, tải chậm, sai file, Worker không lên, rời trang ở từng bước.
- `chrome.mjs` cần Node 22 và Chrome hoặc Chromium: cả ván qua session của `clients/web`, ván với máy tới hết ở 2 màu × 5 mức, file engine thiếu, hỏng hoặc im lặng, tải file bị treo, đứt hay sai, tải lại trang giữa lúc gửi lệnh, hai tab, hết chỗ lưu, tắt ngang cả trình duyệt.
- `visits.mjs` mở trang trong trình duyệt bất kỳ rồi để trang tự chạy và báo về.

## Chưa có
- "Chơi không lưu", xin trình duyệt giữ dữ liệu, tải ván về máy và nạp lại.
- Nâng version DB trong trình duyệt. Phải xong trước schema v2.
- Hàm xóa ván và đổi ghế cho trang: `tk-host` đã có bản callback, ở đây chưa mở ra vì chưa có chỗ dùng.
- Thử trên điện thoại, Windows, cửa sổ ẩn danh, nút Back thật (mới giả lập sự kiện), tab nằm nền lâu, máy ngủ rồi thức, mất điện thật.

## Thư viện ngoài
Ngoài những gói của [`tk-host`](../host/README.md#thư-viện-ngoài), khóa trong `Cargo.lock`:

| Trong file WASM | Giấy phép |
|---|---|
| `sqlite-wasm-rs` 0.7.1, kèm SQLite 3.55.0 | MIT; SQLite là public domain |
| `rsqlite-vfs` 0.2.0 | MIT |
| `thiserror` 2.0.30 | MIT hoặc Apache-2.0 |

Chỉ khi build: `thiserror-impl` 2.0.30, `syn`, `quote`, `proc-macro2` (MIT hoặc Apache-2.0) và `unicode-ident` (thêm Unicode-3.0). Trong `sqlite-wasm-rs` còn có một phần thư viện C musl, gồm smoothsort của Valentin Ochs, và `printf` của Marco Paland, đều MIT; khi phát hành phải kèm thông báo của họ.
