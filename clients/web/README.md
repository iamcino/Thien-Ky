# A3 · Web client seam / Lớp kết nối Web

**31/12/2026 — Đội A, Web trước; chưa phải trò chơi Web hoàn chỉnh.**
Cino chốt tích hợp song song với việc hoàn thiện hình ảnh. Giữ nguyên prototype
V16 đã duyệt trong `prototype/a2`; không đổi wire v1, engine, Host, assets, renderer
hay Cino UI trong PR này. Thiết kế sau này có thể thay presenter mà không sửa
quyền, trạng thái, đồng hồ, retry hay search.

## Đường dữ liệu

```
V16 / renderer sau này
  ↕ input + immutable presentation snapshot
MatchClient (match-client.mjs)
  ↕ exchange(request) → Promise<validated response>
 local browser Host adapter của B / native test via tk-host stdio
  ↕ wire v1
 Host → rules, engine, persistence, clock, seats (authoritative)
```

- Không có engine/luật cờ hay Host thứ hai. Không fake match: `position(fen)`
  chỉ đọc vị trí để vẽ, `targets(from)` chỉ dùng UCI hợp lệ của Host và quyền
  ghế hiện tại. Promotion từ danh sách Host, không tự đi. `clock()` nội suy
  đơn điệu, dừng hiển thị khi kết nối không rõ; về 0 không tự kết thúc ván.
  Lịch sử/đánh giá read-only, không sửa match. Outcome chỉ từ Host.
- `exchange` nhận object v1 bất biến; adapter thật chịu parse/validate theo
  **contracts/v1/wire.schema.json** và quy tắc token/duplicate key, bind actor
  và giới hạn request, correlate theo request_id, trả lỗi khi timeout/disconnect.
  Kiểm tra biên trong client là phòng lỗi hiển thị, không phải validator thứ hai.
  Với local Host, giữ thứ tự gửi vào cùng luồng/port; nếu transport online
  sau này có thể đảo thứ tự xử lý, untimed cùng rev cần cơ chế đồng bộ quyền
  phù hợp contract (v1 không có sample_seq cho untimed).
- `open(match_id)`, `poll()`, `create(settings)`, `command(as_side, command)`,
  `readPly(ply)`, `live()`, `requestHint()`, `cancelHint()`. Presenter chỉ
  cập nhật từ `snapshot` mới được nhận; không optimistic commit. Mỗi match
  có rev monotonic, clock sample_seq; bỏ receipt/poll cũ, cả response của
  route cũ và trước lỗi quyền. Untimed cùng rev thì chỉ poll mới thay quyền;
  không để replay receipt cùng rev khôi phục ghế cũ. Chuyển ván khi còn
  mutation chưa xác định bị chặn. Lỗi stale/forbidden/not_found/request_conflict
  buộc đọc mới. Input bị chặn trong review, pause, terminal và khi còn mutation.
- Timeout/mất receipt giữ đúng ID **và toàn bộ payload**, `retry()` không tạo
  ID mới, bao gồm busy/unavailable. Receipt phát lại sau mất phản hồi/khôi phục journal chỉ xác nhận ID và
  rev, không cấp clock sample mới. Giữ clock đóng băng và khóa input cho
  đến poll đủ mới; nếu đã có poll đủ mới thì giữ nguyên nó.
  Chỉ được bỏ retry khi chưa gọi exchange, hoặc đã nhận busy/unavailable
  và chưa hề mất receipt; không bỏ request mơ hồ.
  Không tự retry vô hạn. Adapter phải có
  timeout hữu hạn. Đọc snapshot vẫn được trong lúc chờ để thấy Host mới nhất.
- Journal tùy chọn `{load, save, clear}`: **adapter** sở hữu journal cho duy
  nhất một writer và cùng local actor. `save(request)` phải atomic/durable,
  idempotent cho đúng payload, từ chối nếu có payload khác; `clear(id)` chỉ
  xóa đúng record. Nếu browser lưu trữ lỗi thì không gửi request trước khi
  save xong. Save bị từ chối phải không tạo record mới (giao dịch atomic);
  trước lần exchange đầu tiên có thể bỏ lệnh không cần clear.
  Sau exchange, lỗi clear giữ lại ID để replay an toàn. Lúc khởi động gọi
  `restorePending()` trước mở/tạo ván, nếu có command khôi phục thì có thể
  poll rồi retry; create chưa có match_id thì retry trực tiếp. Test journal dùng RAM/file tạm và browser adapter mới (xem mục dưới). Không cất credential/identity trong payload.
- `LatestWorker` là primitive internal (không thêm wire field): Stop hủy
  instance ngay bằng terminate, không đợi search đồng bộ trả lời/cancel
  message. Stop/Retry cùng rev vẫn có search_id khác nhau. Bỏ event từ
  instance/match/rev/search_id cũ, kể cả khi callback đã xếp hàng. Khi đổi
  match/rev, adapter cũng phải gọi stop để giải phóng tài nguyên ngay.
  Chỉ chuyển candidate về **Host adapter**, không tự commit nước máy từ UI.
  Host vẫn cần kiểm legal/rev/actor, persistence; B chưa chốt WASM Host.
- Bước A3 sau: adapter browser thực, polling/subscription lifecycle, journal
  transaction & multi-tab lock, presenter V16 theo snapshot, motion từ
  chuyển đổi đã xác nhận (không giả lập fixture), tích hợp toàn bộ command
  UI, 2 màu × 5 mức, reload/crash, promotion/castle/EP, clock/undo/claims,
  stale/permission, live Worker WASM. Web thực trước Windows native.
  PGN import/study/export riêng, chưa có presenter/API tiện ích trong slice này.
  Không đổi artwork theo thiết kế Dịch Trận trước khi Cino duyệt.

## Tests (không thêm dependency runtime)

```sh
node --test clients/web/match-client.test.mjs
cargo build --locked -p tk-host
node clients/web/host-smoke.mjs target/debug/tk-host # Windows: tk-host.exe
python -m http.server 8769 --bind 127.0.0.1
# Mở http://127.0.0.1:8769/clients/web/browser-smoke.html trong browser thật.
```

- 21 test độc lập: ordering/cancel/permission/retry/reload journal, clock,
  lịch sử, promotion; fixtures chỉ kiểm state machine, không nghiệm thu luật.
- Real `tk-host --db FILE` test (SQLite native, file tạm): create, e2e4;
  bỏ receipt sau khi commit, lưu journal, tắt Host/presenter, mở lại, poll
  và replay cùng ID (history không nhân đôi); thêm ván 60 giây mất receipt,
  chờ 3 giây rồi retry trước poll, không cấp lại clock cũ; e7e5, review, pause/resume,
  reopen clock sample, undo, resign. Từ PR #17, native Host CLI đã nối engine; machine/hint phải trả receipt/hint khi có engine (test cũng chấp nhận unavailable cho checkout cũ không nối engine). Không phải Web Host thật hay luật thay thế.
- Chromium 158.0.8127.0 thật trên localhost: Worker bận đồng bộ, Stop/Retry
  trả kết quả của lần mới; UI event loop vẫn tick, clock browser monotonic.
  Không dùng search engine giả làm bằng chứng engine. Browser page là smoke
  test only, không demo/game/deploy.
- Linux/Windows Foundation CI thêm client tests và chạy chính native Host.
  Chưa nghiệm thu Web WASM Host/engine thật, UI V16 kết nối,
  mobile/native GPU hoặc FPS; chưa đóng A1-17/A3.


## A3 browser outbox / Nhật ký lệnh Web (01/01/2027)

`openBrowserJournal(actorKey)` acquires the origin-wide exclusive Web Lock
`thien-ky-local-host-writer-v1` with ifAvailable; a second tab gets an explicit
busy error (`code: local_host_busy`, local only, not wire). The actor key is a stable, non-secret identifier supplied by the
local Host adapter, not a user credential or authority. A foreign actor cannot
open/read/clear a pending record. The adapter must acquire **before** opening
local Host, pass `lease.journal` to MatchClient, call `restorePending()` before
open/create and keep the same actor across reload. On unresolved replay, retain
the exact ID/payload; after a successful receipt, fresh poll enables input.
Do not allow a new match or background Host worker to bypass the lease.
`openLocalBrowserSession(actorKey, openHost)` wraps this lifecycle: acquire before
Host factory, restore pending before returning the client, reject new exchanges
on shutdown, close adapter before releasing lease. A failed adapter shutdown
retains the lock if the browser still owns it; retry close or shut down the tab.
The injected B adapter must validate wire v1, bind actor, guarantee finite
timeouts and terminate/settle pending exchanges on close. Concurrent calls to
adapter `close()` must join the same completed shutdown, not return early.
No browser Host implementation is implied.

**Lifecycle / BFCache:** the lease and session expose an `AbortSignal` as
`signal`. `pagehide` (including `persisted: true`) or unexpected Web Lock
completion/rejection permanently invalidates that instance, aborts outstanding
IDB transactions where still possible, immediately rejects their outstanding
promises even if the browser never dispatches `onabort`/`oncomplete`, closes
the database and signals `local_session_lost`. A loss rejection is not proof
of rollback: an already-committed mutation may be recoverable from the new
lease. The retired session cannot exchange; only a new session may restore
and retry the exact stored request. The wrapper stops new exchanges, freezes the MatchClient,
discards late replies and closes the Host (including during factory startup).
Normal shutdown drains transactions; abnormal shutdown never clears a durable
unresolved request just because the page was hidden. `close()` is idempotent
after lock revocation; an adapter close failure is still reported. In the
standalone journal, pagehide releases the lease automatically; the session
wrapper voluntarily releases only after Host shutdown. The browser may itself
revoke a lock, so the Host must also enforce its own storage safety.

UI: on `signal.abort`, immediately disable game input/polling and retire that
client. On `pageshow`, or an explicit reopen action, await old session close and
open a **new** session with the same actor key; restore/retry the exact pending
request, then poll before playing. Never reuse a BFCache-restored session.
`local_host_busy` is distinct from Host storage errors; show the busy state,
not a generic storage failure. A future user-approved "Play here?" handover
belongs here at the session layer (ask the current owner to close, await normal
release, then reacquire), never steal a lock or bypass a live tab. No handover
is implemented in this slice.

- Single record, IndexedDB transaction `durability:'strict'`; successful
  save/clear resolves only after transaction completion, atomic failure aborts.
  Save same JSON payload is idempotent; a different payload (even same ID) is
  rejected. Clear requires matching ID, absent record is a no-op. No credentials.
- Multiple tabs: lock is origin-wide, not a time-based lease; browser releases
  it when the owning page dies. Reload recovers persisted outbox. Browser must
  support secure context, Web Locks, IndexedDB and strict durability;
  fail closed if unavailable, not localStorage or memory fallback.
- Shutdown: stop scheduling/polling, await all in-flight exchanges or terminate
  the Host worker and reject pending calls, **then** await `lease.close()`.
  Close drains ongoing IndexedDB transactions; it does not itself stop Host
  or ensure exchange lifecycle. A tab without the lease must not open a
  competing local Host. Host must still provide authoritative persistence and
  idempotent receipt replay; this module is not Host storage/auth.
- Quota/blocked storage, browser eviction/private-mode policy, physical power
  loss, non-Chromium devices and real browser Host integration remain separate
  gates. No cross-device or online coordination. Prefer same-origin HTTPS
  (localhost for development).

```sh
python -m http.server 8772 --bind 127.0.0.1
# isolated browser profile; http://127.0.0.1:8772/clients/web/journal-smoke.html
# Test-only Playwright (pinned lockfile, no runtime npm dependency):
npm ci --prefix clients/web --ignore-scripts
clients/web/node_modules/.bin/playwright install chromium webkit
node clients/web/journal-tab-probe.mjs http://127.0.0.1:8772
TK_BROWSER=webkit node clients/web/journal-tab-probe.mjs http://127.0.0.1:8772
# TK_PLAYWRIGHT / TK_CHROMIUM_PACKAGE can point to installed tooling.
```

Foundation CI exercises both Chromium and WebKit on Linux for this same entry point (WebKit is not native Safari).
Browser smoke uses a real IDB transaction and Web Lock, not an in-memory
mock. Two-page probe checks exclusion, abrupt tab close without explicit
release, and reload recovery of exact request. The browser smoke now also
forces actual Web Lock revocation (test-only `steal`), simulates a persisted
pagehide with a live IDB transaction, verifies stale replies/old sessions and
startup retirement, and checks the durable record still belongs to the new
lease. Tests suppress the native IDB abort callback (Safari regression) and
complete callback (a durable commit whose outcome is unknown to the page).
Both operations must settle, close/reopen must succeed, and the committed
request must be recovered and sent exactly once. Native Safari BFCache navigation and the real OPFS Host are a separate
integration gate. Test-only fixture; no gameplay.

## Chơi không lưu / Ephemeral local session
Sau khi Host hỗ trợ `stored: false`, trang phải để người chơi chọn rõ chế
độ không lưu (không tự đổi khi IndexedDB/OPFS lỗi), và hiện nhãn **Không lưu**
suốt ván. Cả factory và session phải dùng cùng mode:

```js
const session = await openLocalBrowserSession(
  actorKey, browserHost(wasm, {stored: false}), {stored: false}
);
```

Journal RAM riêng, không đọc IndexedDB, localStorage hay Web Locks; Host
RAM không dùng OPFS. Cùng Host đang sống thì exact retry vẫn phải dùng đúng
request ID và payload. Không có khôi phục sau reload/crash/đóng trang; session
cũ bị invalidated khi pagehide kể cả BFCache. Không pair journal RAM với
Host lưu đĩa, không gọi factory thật lưu đĩa khi chọn RAM. Có thể tải ván
ra file trước khi rời trang khi adapter có hỗ trợ. Trang thật phải giữ lựa
chọn mode, không tự mở lại Host RAM khi Host cũ đã mất ván (HostRefused lost).

After import, add the union of `added`, `continued`, and readable `known`
match IDs to the local game list, deduplicated; never overwrite a divergent
match. A committed import can lose its reply before the UI writes the list.
On retry the same IDs become `known`; if the currently open match is in
that union, re-read its authoritative snapshot before re-enabling input.
Do not assume the list is the database. Disable mutations during import and
reconcile/refresh after a lost reply, rather than fabricating a new state.

Node: `node --test clients/web/*.test.mjs`. Memory tests deny access to
browser storage, check exact retry, mode mismatch and pagehide; no claim of
actual browser acceptance until Host's nonpersistent adapter lands.
