# A2 · Thiên Kỳ / Celestial Chess · Revision 3 · Staunton tinh xảo

Xem [REVISION-FINE.md](REVISION-FINE.md) cho mesh mịn mới. [REVISION-25D.md](REVISION-25D.md) là bối cảnh của bản trước; renderer hiện dùng render-fine.py.

**Mẫu duyệt hình, chưa phải app/renderer native.** Mở `index.html` tại máy, không cần server, mạng, build, npm hay game engine. Tất cả ô, gợi ý, trạng thái, thời gian và dấu kết quả chỉ là hai fixture A2. Không có Host, DB, tự đi máy, kiểm luật, điểm, nhạc, gửi lệnh hoặc phát hành. Logo mở menu; trạng thái mẫu vẫn giữ.

## Hướng visual đề xuất cho Cino

- Cờ vua phương Tây, bàn vật lý trung tâm, quân Staunton nguyên bản: vua thánh giá, hậu vương miện, xe tháp, tượng mũ khía, mã đầu ngựa, tốt đầu tròn. UI Cinder trung tính, màu nhấn cam có độ tương phản; tên tiếng Việt **Thiên Kỳ** / tiếng Anh **Celestial Chess**. Chữ serif chỉ cho thương hiệu/tiêu đề; phần đọc và số dùng Cino-UI token font (Inter, Segoe UI, fallback hệ thống, không kèm font bên ngoài).
- Bàn gỗ óc chó có vân cong thủ tục, viền vát dày và bóng tiếp xúc; cẩm thạch có vân khoáng; đá phiến có lớp và hạt. Mỗi bàn giữ cùng lưới, mặt nghiêng và cạnh nổi; góc sáng trên-trái. Quân hoàng dương có vân; sứ có điểm phản chiếu men; kim loại bạc/đồng có dải phản sáng mạnh; đá chạm có hạt nhám. 12 phối hợp độc lập. Khi chọn: nâng nhẹ, đổi bóng, không đổi hình/hitbox; giảm chuyển động thì giữ vị trí và chỉ highlight. Không chỉ đổi màu skin.
- Vùng giữa ưu tiên bàn. Hàng player/clock và thông tin quân ăn nằm ngoài bàn. Lưới hiển thị đảo 180° nhưng tọa độ/lệnh UCI giữ nguyên. Chọn bằng click/tap, drag hoặc phím mũi tên + Enter/Space; Escape hủy. Promotion cho hậu/xe/tượng/mã. Vòng focus hai tông rõ trên bàn, hiệu trạng thái không chỉ bằng màu. Mẫu highlight và danh sách nước có nguồn cố định ghi rõ fixture.
- Menu: Chơi nhanh, Đấu với máy (chọn màu/cấp/đồng hồ), Hai người cùng máy, Cờ thế, Hồ sơ, Cài đặt. Không Chơi nhanh trong ván. Chọn Đen khi đấu máy hiển thị Trắng/máy ở phía đối diện đi trước, chờ Host; Auto chưa có điểm hiển thị Đang làm quen. Hồ sơ/cờ thế chỉ thông báo chưa có dữ liệu/giao ước riêng; không giả gameplay. Dấu thắng/thua/hòa chỉ hình minh họa có lý do mẫu.
- Cờ ở 320 px: không thể dàn 8 ô rộng 44 px cùng lúc vì 8 × 44 = 352 px, chưa tính khung. Prototype giữ toàn bàn và cung cấp danh sách nước/chọn nút 44 px; cần Cino duyệt cách tiếp cận này thay vì tuyên bố mọi ô đạt 44 px. 390 px dự kiến ô ~44 px, 844 px hai cột, 1280 px ba cột. Kiểm trình duyệt thực/DPI còn phải làm.
- Cino-UI định hướng âm chạm riêng: gỗ gõ đục, sứ ngân ngắn, kim loại âm sáng, đá khô; rơi có đệm, không âm mỗi hover. Tách âm lượng giọng/nhạc/effects. Mẫu không có file âm thanh và không phát nhạc; âm thanh sản phẩm cần chọn và duyệt riêng.

## Pin/provenance

Cino-UI **v0.20.7**, commit `130460f7ca0b41e5c11546b966e7bc7967532a87`, Slint 1.19.1 theo docs. Đọc bản pin `docs/DESIGN.md`, `docs/materials.md`, `docs/web-materials.md`, `web/README.md`. `cino-tokens.css` sao nguyên văn từ `web/tokens.css`; Git blob `9ae1649747db1c3d360949c42bfdd193cef2db1c`; SHA-256 `204111af8eec39860becbf0bcb848e2e465bad5820620d9ea22c531fff5a81bd`.

Required Notice: Copyright (c) 2026 Cino (https://github.com/iamcino/Cino-UI)

PolyForm Shield License 1.0.0: https://polyformproject.org/licenses/shield/1.0.0

Kit là shell nền, prototype dùng token Cinder, lưới 4 px, phím 44 px, font mặc định, màu tương phản, nhịp 90/160/200/260 ms và breakpoints 641/1008. Chess surface là thủ tục nguyên bản; quân mới là mesh 3D chiếu cố định thành sprite, xem REVISION-25D.md. Không vendoring toàn bộ kit, Slint renderer, icon/font hoặc các ảnh của kit; không tự nhận đây là việc tích hợp `cino_ui::bind_materials!` native. Những khác biệt prototype: màu board và phối quân tự lập theo domain, serif cho title, layout/menu chuyên chess, Tk material selectors; cửa sổ Windows, theme native, Mica, scene/SFX và cache GPU chưa thực hiện. Thiết kế này không thay thế pin Cino-UI thực tế khi tạo crate giao diện.

## Kiểm thử

- `node --check app.js`, `node --check materials.js`, `node test-model.cjs`: 9 kiểm tra logic fixture gồm đảo trục, highlight UCI, bốn hậu tố promotion, 12 phối hợp.
- Kiểm DOM mô phỏng bằng Linkedom từ chính `index.html` theo thứ tự script: 10 kiểm tra. Kiểm hành vi wiring, không phải trình duyệt thực/layout/paint/a11y.
- Evidence PNG tại `evidence/` của gói: bản vẽ vector 1280/844/390/320 px và ma trận 3×4, dựng bằng cùng hàm vật liệu và quân. **Không phải ảnh chụp runtime.** Đã nhìn ảnh để duyệt bố cục và silhouette. Không tuyên bố FPS/DPI, touch, accessibility hay kết quả Host.

## Cửa nghiệm thu sau khi Cino duyệt

Web QA trước, Windows native đối chiếu sau (Cino chốt 30/12/2026). Chưa làm mobile native Android/iOS. Kiểm EVO-X1 ở DPI 100/150/175/200, 60/120Hz, sáng/tối/contrast, keyboard + screen reader, lấy vật liệu độc lập 12 phối, clip tại 320/390/844/1280, drag/tap và promotion bằng Host thật. Cache texture theo vật liệu/DPI; board không repaint theo poll đồng hồ; thời gian/frame p50/p95 phải đo thực. Tích hợp Host A3 đợi B1/B2, không tính kết quả từ fixture.


## Gate của chủ sở hữu (30/12/2026)

Cino đã duyệt hình thiết kế Staunton 2.5D tinh xảo (revision 3), tên hiển thị
Thiên Kỳ / Celestial Chess theo ngôn ngữ. Bản này là **art/interaction fixture**
để làm chuẩn cho Web QA. Giữ lõi Rust B1/B2, giao ước v1 và Host duy nhất;
không suy ra engine đồ họa đã chốt. Web trước, Windows sau; Android/iOS là
hướng mở rộng, chưa có gate app native mobile. Không deploy/merge/release.

Kiểm tra lại gói từ repo:

```sh
cd prototype/a2
npm ci --ignore-scripts
npm test
python -m pip install -r requirements.txt
python test-fine.py
```

Linkedom chỉ dùng trong test; không phải runtime Web, không ship npm dependencies.
Sprite PNG là kết quả generate offline đã duyệt; `render-fine.py` có thể dựng
lại khi có NumPy/Pillow. Evidence chỉ là render thiết kế, không phải screenshot.
`CINO-UI-LICENSE.txt` lưu license đúng pin của CSS token.

Bước tiếp: Web QA thực trên desktop/browser và handset web (không phải app
native), sau đó nối Host B2 qua giao ước v1; renderer Windows đối chiếu sau.
Ngày 30/12 Cino đồng ý thử Bevy riêng vì ưu tiên native mỗi nền tảng.
Art và sprite này không phụ thuộc kết quả pilot. Không mở public intake
hoặc đưa agent API vào phạm vi A2.

- 31/12: menu đấu máy có 5 mức Easy/Medium/Hard/Auto/Sovereign; Thiên Vương (EN menu Sovereign; full Celestial Sovereign), wire sovereign. Chơi hết sức, không nhường/không adaptive. Chỉ fixture setup cho tới khi Đội B cập nhật Host/engine.
