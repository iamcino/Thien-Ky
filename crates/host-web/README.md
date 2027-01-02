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
| `web/memory-file.mjs` | File trong bộ nhớ, cho lúc chơi không lưu |
| `web/kept.mjs` | Xin trình duyệt giữ dữ liệu |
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
- **`onupgrade()`** được gọi khi ván do bản web cũ ghi và Host bắt đầu nâng version DB, xem [Nâng version DB](#nâng-version-db). UI nên báo "đang nâng cấp dữ liệu"; xong thì session mở ra như thường.

- **Mở Host luôn kết thúc.** Tải file `.wasm` không giới hạn tổng thời gian, để mạng chậm vẫn vào được; chỉ dừng khi 15 giây liền không nhận thêm byte nào. Sau đó Worker có 10 giây để sẵn sàng, hoặc 5 phút nếu phải nâng version DB. Rời trang lúc đang mở thì dừng ngay, không đợi các giới hạn này. Dừng vì lý do nào thì khóa tab cũng được session nhả.

Host không mở được thì session ném nguyên lỗi `HostRefused`, `why` là một trong:

| `why` | Nghĩa | UI nên |
|---|---|---|
| `download_failed` | File của Host không tải được, tải dở rồi đứng, hoặc nhận về thứ khác (404, trang HTML) | Mời kiểm tra mạng và thử lại |
| `not_started` | Worker đã chạy nhưng Host không sẵn sàng trong 10 giây, hoặc bị sập lúc mở | Mời tải lại trang |
| `left` | Trang bị rời đi lúc đang mở. Safari ngắt mạng trước đó một chút, nên có thể là `download_failed` | Không cần báo; trang được dựng lại thì mở session mới |
| `storage_blocked` | Trình duyệt không cho trang lưu file, hoặc quá cũ | Nói rõ là không lưu được ván |
| `storage_full` | Không còn chỗ cho file đầu tiên, hoặc để nâng version DB. Ván cũ còn nguyên | Nhờ người chơi giải phóng dung lượng thiết bị rồi mở lại; không xóa dữ liệu trang |
| `too_new` | Ván do bản web mới hơn ghi | Tải lại trang |
| `database` | File ván không đọc được | Báo lỗi, không tự xóa |
| `lost` | Chỉ khi chơi không lưu: Host bị sập và ván mất theo | Nói rõ, mời mở lại từ đầu |
| `in_use` | File đang bị nơi khác giữ. Khóa tab của session đã chặn trước, nên hiếm gặp | Như khi tab khác đang chơi |

Đây là lý do lúc mở, không phải mã lỗi của wire. Hết chỗ giữa chừng thì wire trả `unavailable`, rev không tăng và gửi lại y nguyên được.

## Giữ ván cho người chơi
Ba việc này là hàm của trang, không phải lệnh wire. `openLocalBrowserSession` không đưa Host ra ngoài, nên trang giữ lại Host lúc mở:
```js
let host;
const session = await openLocalBrowserSession('player-1', async (actor) => host = await openHost(actor));
```

**Xin trình duyệt đừng tự xóa.** `askToKeep()` trong `kept.mjs` trả `true` nếu trình duyệt đã hứa, `areKept()` chỉ hỏi xem đã hứa chưa. Gọi khi người chơi bấm một nút nói rõ việc này: Firefox hỏi họ, và chưa trả lời thì hàm còn chờ. Chrome và Safari tự quyết, nên lần này `false` thì hôm khác có thể `true`. Không được hứa thì trình duyệt có thể xóa khi máy thiếu chỗ, Safari còn xóa sau bảy ngày dùng trình duyệt mà không ghé trang. Lời hứa không ngăn được người dùng tự xóa dữ liệu, nên vẫn nên tải ván về.

**Tải về và nạp lại.** `host.saveMatches()` trả `{file, matches, studies, puzzles, leftOut}`, `file` là một `File` có sẵn tên. `host.loadMatches(file)` nhận file người chơi chọn:
```js
const {file} = await host.saveMatches();
const link = Object.assign(document.createElement('a'), {href: URL.createObjectURL(file), download: file.name});
link.click();

const {matches, studies, puzzles, unreadable} = await host.loadMatches(input.files[0]);
// matches, studies, puzzles: {added, continued, known, different}, mỗi loại là danh sách ID.
// puzzles theo ID puz-, không phải ID của thế trong kho
```
- **Nạp lại chỉ thêm, không đè và không xóa ván đang có.** Ván đi hai hướng khác nhau ở hai nơi thì giữ bản ở đây và báo trong `different`. Ý nghĩa từng loại ở [README của `tk-host`](../host/README.md#tải-ván-ra-file-và-nạp-lại).
- Ván trong `continued` mà đang mở trên màn hình thì phải đọc lại snapshot.
- Wire v1 không có lệnh liệt kê ván, nên danh sách ID ở đây là cách duy nhất để trang biết file có những ván nào. Trang cần tự nhớ chúng.
- Không làm được thì ném `MatchesRefused` và không có gì thay đổi. `why` là `not_saved` (không phải file của Thiên Kỳ), `too_new` (bản web mới hơn tải ra), `too_large` (quá 256 MB, chưa đọc), `storage_full`, `busy` hoặc `database`.
- Lúc đang nạp, Host không trả lời request nào. 1.000 ván 80 ply mất chừng hai giây trên máy tính. Lâu hơn mười giây thì request đang chờ bị reject, và gửi lại y nguyên như mọi khi.

**Chơi không lưu.** `browserHost(wasm, {stored: false})` là cùng một Host, nhưng file chỉ nằm trong bộ nhớ: không đụng tới OPFS, rời trang hay tải lại là mất hết. Host không bao giờ tự chuyển sang kiểu này. UI chỉ mở khi người chơi chọn, và phải ghi rõ "không lưu" suốt lúc chơi; `host.stored` cho biết đang ở kiểu nào. `saveMatches()` vẫn chạy, nên họ còn tải được ván về. Host bị sập thì không mở lại ngầm, vì Host mới sẽ nói là chưa từng có ván đó: mọi lời gọi sau ném `lost`.

`openLocalBrowserSession` cần IndexedDB và Web Locks. Trình duyệt chặn lưu file thường chặn luôn hai thứ đó, nên chơi không lưu qua session còn cần journal trong bộ nhớ ở `clients/web`.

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
- Trình duyệt vẫn có thể tự xóa dữ liệu của trang, xem [Giữ ván cho người chơi](#giữ-ván-cho-người-chơi).

## Cờ thế
Gửi lệnh [`puzzle-v1`](../../contracts/puzzle-v1/README.md) qua cùng `exchange(request)`. Kho và lời giải nằm trong file WASM và Worker của Host tự trả lời, không cần Worker engine. Cách Host làm ở [README của `tk-host`](../host/README.md#cờ-thế).

## Nâng version DB
Bản web mới gặp DB của bản cũ thì nâng ngay lúc mở, trước khi nhận request nào:
1. Báo `onupgrade` trước lần ghi đầu tiên, và từ đó trang chờ tối đa 5 phút thay vì 10 giây. Lúc này Worker không trả lời gì khác.
2. Dồn hết WAL vào file chính, chép nguyên DB sang `thien-ky.sqlite.bak` trong OPFS rồi `flush`. Bản sao của lần nâng trước bị ghi đè.
3. Nâng trong một transaction và replay lại mọi ván, như [bản native](../host/README.md#lưu-trữ-và-rollback), nhưng không chạy thử trên bản sao.

- Mất điện, rời trang hay hết chỗ ở bất kỳ bước nào thì DB hoặc còn nguyên bản cũ, hoặc đã là bản mới trọn vẹn. Mở lại là làm tiếp.
- Cần thêm chỗ trống bằng cỡ DB. Không đủ thì `storage_full`, không có gì thay đổi, và Host không tự bỏ qua bản sao hay tự chuyển sang chơi không lưu.
- Trang của bản web cũ gặp DB đã nâng thì nhận `too_new` và không sửa gì.
- Bản sao là SQLite nguyên vẹn mà bản cũ mở được. Chưa có nút để người chơi lấy lại nó.
- 1.000 ván 46 ply mất 0,6 giây dưới Node.

## Build
```sh
rustup target add wasm32-unknown-unknown
cargo build --locked --profile web -p tk-host-web --target wasm32-unknown-unknown
# target/wasm32-unknown-unknown/web/tk_host_web.wasm, 2,2 MB, nén gzip còn 0,8 MB
```
SQLite là code C nên cần `clang` biên dịch được cho `wasm32`. Runner `ubuntu-latest` của GitHub có sẵn. Ngoài target này crate rỗng, nên build và test native không cần gì thêm.

## Kiểm
```sh
node --test --test-force-exit crates/host-web/tests/*.test.mjs
node crates/host-web/tests/chrome.mjs google-chrome
node crates/host-web/tests/visits.mjs 'LỆNH TẮT TRÌNH DUYỆT' LỆNH-MỞ ...   # Firefox, Safari
```
- `host-worker.test.mjs` chạy dưới Node, **không** phải trình duyệt: WASM và SQLite thật, ổ đĩa giả có thể hết chỗ và mất điện ở bất kỳ bước ghi nào. Phần chưa `flush` lúc đó có thể còn, mất hoặc còn một nửa. Sau 400 lần mất điện, mọi receipt đã trả vẫn còn nguyên và không lệnh nào được làm hai lần.
- `matches.test.mjs` cũng vậy: chuyển ván sang trình duyệt khác, ván đi hai hướng, file hỏng, chơi không lưu. Mất điện ở 120 chỗ khi đang nạp: lần nào cũng vào đủ cả file hoặc không vào gì, ván có sẵn còn nguyên.
- `puzzles.test.mjs` giải cờ thế, mang sang trình duyệt khác, mất điện và hết chỗ giữa chừng.
- `upgrade.test.mjs` nâng DB của bản cũ: báo trước khi ghi gì, mất điện và hết chỗ ở từng bước ghi của ổ đĩa, DB đóng tử tế hay còn dở trong WAL. Lần nào mọi receipt, ván và study cũng còn nguyên. DB cũ do `older.mjs` dựng từ DB mới, cần `node:sqlite` của Node 22.13 trở lên.
- `engines.test.mjs` cũng chạy dưới Node, mỗi Worker là một luồng: máy chơi tới hết ván ở 2 màu × 5 mức, hint, hủy hint, undo và sập giữa lúc máy đang nghĩ, Worker engine hỏng theo sáu kiểu.
- `silent.test.mjs` cho engine im lặng sau khi đã lên, với Host thật: hint được trả lời trước 10 giây, ba máy im lặng không chiếm hết chỗ.
- `browser-host.test.mjs` cũng chạy dưới Node, với trình duyệt giả và đồng hồ giả: tải treo trước hay giữa chừng, tải chậm, sai file, Worker không lên, rời trang ở từng bước, kể cả lúc đang nâng version DB.
- `chrome.mjs` cần Node 22.13 trở lên và Chrome hoặc Chromium: cả ván qua session của `clients/web`, ván với máy tới hết ở 2 màu × 5 mức, file engine thiếu, hỏng hoặc im lặng, tải file bị treo, đứt hay sai, tải lại trang giữa lúc gửi lệnh, hai tab, hết chỗ lưu, ổ đĩa đứng 12 giây lúc đang nâng version DB (chờ tới khi xong, rời trang, quá hạn thì nhả khóa), tắt ngang cả trình duyệt.
- `visits.mjs` mở trang trong trình duyệt bất kỳ rồi để trang tự chạy và báo về.

## Chưa có
- Nút bấm cho ba việc ở [Giữ ván cho người chơi](#giữ-ván-cho-người-chơi), và chơi không lưu qua session: phần của `clients/web`.
- Nút lấy lại bản sao trước khi nâng version DB.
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
