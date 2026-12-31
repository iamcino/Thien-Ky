# Kiến trúc và tiến hóa chéo

## Đường phụ thuộc
```
tk-protocol       tk-search-api
    ^                  ^
    |                  |
tk-rules <--------- tk-engine  ---> tk-uci (lab/benchmark)
    ^                  ^
    +--- tk-host ------+
           ^
           | versioned transport
tk-desktop / tk-render / web-full
```
Mũi tên hướng tới thành phần được sử dụng. Rules thuần, không phụ thuộc UI/Host/engine. Host duy nhất commit ván, không phụ thuộc render. Search chạy ngoài luồng UI. Hai lõi API nền hiện không có third-party dependency; Cargo.lock có kiểm soát. Chưa có lựa chọn game engine/renderer mới cho Thiên Kỳ; giữ Rust rules/Host và Cino-UI đã duyệt. Theo quyết định Cino 30/12/2026, Web QA trước, Windows thật sau; Android/iOS để mở rộng. Cino ưu tiên native từng nền tảng, đã yêu cầu pilot Bevy (WASM WebGL2 trước, Windows native sau) tách khỏi sản phẩm. Babylon.js/Tauri và Godot là phương án tham khảo; chưa thêm engine dependency hoặc đổi Rust toolchain lõi trước kết quả pilot.


### Local-first (Cino chốt 31/12/2026)
- Web: UI/ánh sáng/chuyển động dùng CPU/GPU thiết bị người chơi; engine Rust/WASM chạy ngoài luồng UI (Web Worker). Đồng hồ monotonic, ngân sách và hủy phải qua runtime smoke; không dùng server cho AI offline. Windows dùng Rust native, không bọc Web để thay native.
- Online: server thẩm quyền luật/đồng hồ/revision/receipt và đồng bộ ván; nếu triển khai tùy chọn Thiên Vương chạy server cho thiết bị yếu thì người chơi phải chủ động chọn. Chưa phải phạm vi Web M1 offline.
- B3 native baseline cần gate WASM riêng trước Web A3: browser search node/time/cancel, không chỉ cargo check. Stop không phụ thuộc việc Worker xử lý message khi đang tìm đồng bộ; giải pháp phải chứng minh được hủy/không commit reply cũ.

## Kế thừa và tách riêng
- Không fork toàn bộ Dịch Trận vào repo. Tận dụng triết lý, seam, benchmark, thuật toán đã tự phát triển và kinh nghiệm CI. Pin SHA Dịch Trận mỗi lần đánh giá tái sử dụng, review quyền từng tệp, ghi provenance. Không mang network/bin, teacher labels, assets nhạc hoặc dữ liệu người dùng tới Thiên Kỳ.
- Cờ vua riêng: bitboard u64, rule state nhập thành/bắt qua đường/phong cấp; NNUE features/accumulator riêng; dữ liệu, book, rating, self-play, UCI, model store riêng. Cờ tướng vẫn tiếp tục nâng cấp bản mới nhất, không sửa main chỉ để trừu tượng sớm.
- Cross-game exchange: đề xuất thay đổi TT, aspiration/search, qsearch, pruning/reductions có guard, cancellation, đo sức mạnh, win-first/traps; tái triển khai sạch ở bên kia. Chỉ tách crate lõi trung tính khi cả hai đã có 2 consumer thật, tests đặc tả chung; version API, pin commit, rollback riêng. Mỗi bên tự benchmark; cải tiến có thể tốt ở môn này nhưng xấu ở môn kia.
- Cùng phong cách: ưu tiên đường thắng thực tế, phá thế cân bằng, dắt đối phương, thí quân nếu xác suất thắng tăng; không bẻ luật. Dễ, Vừa, Khó và Auto nhường người chơi theo tỉ lệ đã chốt trong gói Đội B, Thiên Vương không nhường. Không train chỉ để tối ưu draw-rate hoặc Elo. Tập luyện mới tiếp tục từ checkpoint mới nhất, baseline đóng băng chỉ để đo/rollback, không dùng trận test nhỏ để loại quy trình học mới.
- Đội A giữ Cino UI 2.5D: vật liệu thực thay đổi phản xạ, bóng, âm chạm, lực nâng/rơi, không phải chỉ đổi màu; truyền thống bàn cờ vua phương Tây với bản sắc Hắc Bạch · Tranh Vương; bàn cờ trung tâm như Dịch Trận, accessibility cao.
