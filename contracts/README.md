# Giao ước nền v0 (Rust, chưa khóa wire schema)

Nguồn thực thi hiện tại: `crates/protocol/src/lib.rs`, `crates/search-api/src/lib.rs`. Đây là giao ước kiểu dữ liệu và seam, chưa phải Host chạy được hoặc JSON API ổn định. A chủ trì khóa wire v1, B đồng kiểm; không nhúng fake Host vào sản phẩm.

## Tọa độ và trạng thái
- Bàn 8×8, tọa độ a1..h8; index = rank×8+file, gốc a1. Trắng đi trước. Đen chọn được, máy Trắng đi trước. Nước dùng toạ độ UCI như e2e4; hậu tố phong cấp q/r/b/n. `Move::from_str` chỉ kiểm cú pháp, không kiểm luật. Không lẫn SAN/PGN với UCI. FEN đầy đủ sáu trường và history cho phép xử luật lặp/50 nước, snapshot do Host quyết định.
- Ruleset `CasualV1`, `Fide2023`; chỉ cờ vua thường giai đoạn đầu, không Chess960. Đặc tả FIDE: https://handbook.fide.com/chapter/e012023 . Tách hòa do yêu cầu 3 lần/50 nước khỏi tự động 5 lần/75 nước; chiếu hết ở nước cuối ưu tiên theo luật. Dead position là không bên nào có chuỗi nước hợp pháp dẫn tới mate, không đánh đồng máy chấm 0. Timeout cần xét khả năng mate của bên đối phương. A/B thống nhất chính sách online và casual, test trước triển khai.
- Giao ước v0 cung cấp `Snapshot` với rev, side, FEN, legal moves, clock, result, draw offer, claims; Host là nguồn chân lý. Thành phần không biết luật không bao giờ gửi nước thay máy. Không dùng FEN làm nguồn duy nhất cho history, castling hoặc repetition.
- `Envelope`: match_id, request_id, expected_rev, command. Actor được bind tại transport, không do client khai. Một request_id với cùng actor/match/payload trả receipt cũ; thay payload báo RequestConflict. Stale rev không sửa DB. Commit atomically event, state, clock, receipt. Không retry mutation mơ hồ bằng request_id mới.
- `ClaimDraw` có intended move tùy chọn để xử lý claim trước nước đi; `OfferDraw`/answer/đầu hàng, outcome rõ reason. Chưa chốt định dạng wire. Hợp đồng v1 phải có schema + positive/negative fixtures trước tích hợp.

## Engine và điều phối
`tk-search-api` độc lập game: Budget Nodes hoặc Millis khác nhau, không có ngân sách 0; StopToken riêng mỗi job, hủy khi rev/match đổi. Search trả best/PV, score nhìn từ bên đang đi, nodes/depth/model_id, stopped. MateIn có đơn vị số nước của bên chiếu, dấu dương thắng, âm thua; B quy định 0/terminal và chuyển UCI. Không coi mate score là chứng minh. Host revalidate best trên snapshot đúng rev sau search; terminal result chỉ rules/Host quyết định. Search ngoài UI thread, deadline đồng hồ authoritative, không gửi nước cũ.
- B phát triển `tk-rules`, `tk-engine`, `tk-host`, `tk-uci` (chương trình riêng). A phát triển `tk-desktop`, `tk-render`, `web-full` sau seam; CLI nền hiện chỉ syntax/capabilities.
- Mỗi PR thêm fixture riêng, không sửa v0 âm thầm. V0 chưa khóa; khóa v1 khi Host replay/contract và UI tương tác real paths cùng pass.

## Cổng nghiệm thu
Cross-platform fmt/clippy/test/build, ngăn illegal/stale/duplicate, restart/migration, race giữa lệnh và poll/search, clocks, checkmate/stalemate/draw. Không quảng cáo native FPS hoặc mức chơi khi mới CI.

## Đề xuất wire v1 (chờ A/B review)

Đội A đề xuất schema duy nhất ở [v1](v1/README.md), kèm JSON fixtures và
tiêu chí Host. Rust seam v0 ở trên vẫn nguyên; không gọi v1/Host đã khóa
trước sign-off và nghiệm thu.

## Giao ước cờ thế puzzle-v1 (02/01/2027)

[Đề xuất riêng puzzle-v1](puzzle-v1/README.md), strict schema + fixtures
và gate thực tế. Cino chốt mate 2–5, kho tự tìm + Lichess CC0 qua proof
và checker Thiên Kỳ, ưu tiên khó/mate 4–5; phân trang, nguồn, báo sai
ngay và retry. Giữ nguyên wire v1 chơi ván (reuse command/play payload),
điểm practice riêng. Chờ B review, chưa có implementation.
