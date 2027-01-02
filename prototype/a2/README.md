# A2 · Thiên Kỳ / Celestial Chess · V17 (Artisan / Bob)

Xem [REVISION-FINE.md](REVISION-FINE.md) cho mesh mịn mới. [REVISION-25D.md](REVISION-25D.md) là bối cảnh của bản trước; renderer hiện dùng render-fine.py.

**Mẫu duyệt hình, chưa phải app/renderer native.** Mở `index.html` tại máy, không cần server, mạng, build, npm hay game engine. Tất cả ô, gợi ý, trạng thái, thời gian và dấu kết quả chỉ là fixture A2 (5 cảnh). Xem HANDOFF-A2-A3.vi-en.md và CHECKS-v16.md cho tình trạng mới nhất. Không có Host, DB, tự đi máy, kiểm luật, điểm, nhạc, gửi lệnh hoặc phát hành. Logo mở menu; trạng thái mẫu vẫn giữ.

## V17 — Artisan / Bob (Cino duyệt ngày 02/01/2027)

- Cino chốt mẫu HD ngà–đen nhám, đế đồng, bàn da/walnut; sau đó duyệt Mã đã bỏ các mặt vát thừa. Bộ mới mặc định cho cài đặt mới/reset, giữ tất cả lựa chọn V16 và tùy chọn đã lưu trước đó. 4 vật liệu bàn × 5 vật liệu quân = 20 phối độc lập trong menu Giao diện riêng.
- Bob v2.0 (MIT) dựng model gốc, offline. 6 loại quân × 2 màu × 2 góc = 24 WebP lossless mới. Mã dùng loft đường cong, tiết diện bo tròn và mắt/mũi khía, không ghép miếng chêm. Bàn da ngà–than có viền walnut/đồng; 3 atlas gốc mới. Không dùng model, logo hoặc ảnh của Maztermind; chỉ tham khảo tinh thần vật liệu từ [Luxury và Tournament](https://www.maztermind.vn/collections/bo-co-nghe-thuat-artisan-chess-sets).
- Chữ a–h và số 1–8 nổi trên khung như kim loại chạm nổi (CSS relief), căn theo tâm hàng/cột đã chiếu; khoảng cách riêng cạnh ô và viền, giữ ký tự thường theo tiêu chuẩn.
- Gốc mesh (0,0,0) được đo bằng marker Bob trên mặt bàn, đưa vào điểm 140/280, 328/406 của mọi sprite. 30° giữ đường kính đế ≈ 0,679 ô; 40° desktop thu toàn bộ bộ quân đồng đều còn 73% để đầu Vua/Hậu không che tâm ô hàng kế. Cino góp ý mobile quá nhỏ và bản giảm chiều cao bị bẹt: ở viewport ≤640 px và góc 40°, dùng **chính sprite Bob gốc với tỷ lệ đồng nhất 100%**, đường kính đế ≈0,679 ô (+37% so với 40° desktop). Vùng chạm nhỏ ở tâm mỗi ô ưu tiên ô thật, phần còn lại của quân nhô ra vẫn chọn được theo silhouette. Không ép trục Z, không có bộ model bẹt riêng. 30° và desktop không đổi. Không đổi hình học từng quân, hitbox, projector hay wire. 24 silhouette masks mới; bóng và chuyển động tách rời như V16.
- `python artisan/generate.py --bob /path/to/bob` (Bob v2.0, verified Linux no-AVX SHA-256 `6e789c5bfa39ce35ead693ddeea95f5c0b38cc1b4e41e593732522cfd21db385`); `python generate-board-textures.py`; `python test-runtime-assets.py`. Bob executable không đóng gói, không thêm dependency runtime. Xem `artisan/models.pipe`, `artisan/manifest.json`, `artisan-assets.js` và `artisan/BOB-LICENSE.txt`.
- EN: V17 adds the approved Artisan look as the fresh/reset appearance, preserving all previous V16 palettes and valid saved selections. A rounded, recessed-detail knight replaces the rough beveled extrusion. Bob is a build-time tool only; the production Web path remains local sprites + projected cells. At the deeper 40° angle, narrow mobile screens use the same full-size, unflattened original sprites; precise cell-center hit priority handles overhang, while the rest of the silhouette still selects the sculpt. A3 can reuse these same assets; this branch is still the interaction fixture, not a connected playable match or release.

## V16 — giao diện riêng / separate Appearance menu

Theo góp ý của Cino sau khi duyệt V15: trong ván, nút **Giao diện** ở header mở hộp thoại riêng; trong menu chính, mục **Cài đặt** mở cùng hộp thoại, không chuyển sang ván. Chất liệu bàn/quân, độ nghiêng, tương phản, sáng/tối, ngôn ngữ và khôi phục đều ở đây. Cài đặt áp dụng ngay, không tạo ván, không thay đổi lịch sử/đồng hồ/luật hoặc lưu dữ liệu ván. Escape/Đóng trở lại đúng nút gọi; dialog tự cuộn độc lập với bàn, kể cả màn nhỏ. Cảnh kiểm tra và hướng dẫn phím nằm trong Thông tin ván, không lẫn với giao diện.

V16 preserves V15 artwork, renderer, motion, fixture rules and validated appearance schema. No Host or native renderer is included. The match header opens Appearance; the main menu Settings card opens the same modal without leaving the menu. Match clocks, flip, move list and game history remain; changing language restores focus to the newly translated menu card. Older revision notes below describe historical layouts and are superseded by this correction. Use `test-appearance-v16.mjs` for the new disclosure/control locations, not the older sidebar-specific browser scripts (preserved as historical evidence).

## Hướng visual đề xuất cho Cino

- Cờ vua phương Tây, bàn vật lý trung tâm, quân Staunton nguyên bản: vua thánh giá, hậu vương miện, xe tháp, tượng mũ khía, mã đầu ngựa, tốt đầu tròn. UI Cinder trung tính, màu nhấn cam có độ tương phản; tên tiếng Việt **Thiên Kỳ** / tiếng Anh **Celestial Chess**. Chữ serif chỉ cho thương hiệu/tiêu đề; phần đọc và số dùng Cino-UI token font (Inter, Segoe UI, fallback hệ thống, không kèm font bên ngoài).
- Bàn gỗ óc chó có vân cong thủ tục, viền vát dày và bóng tiếp xúc; cẩm thạch có vân khoáng; đá phiến có lớp và hạt. Mỗi bàn giữ cùng lưới nhìn chính diện nghiêng 30°/40°, phối cảnh nhẹ; góc sáng trên-trái. Quân hoàng dương có vân; sứ có điểm phản chiếu men; kim loại bạc/đồng có dải phản sáng mạnh; đá chạm có hạt nhám. 12 phối hợp độc lập. Khi chọn: nâng nhẹ, đổi bóng, không đổi hình/hitbox; giảm chuyển động thì giữ vị trí và chỉ highlight. Không chỉ đổi màu skin.
- Vùng giữa ưu tiên bàn. Hàng player/clock và thông tin quân ăn nằm ngoài bàn. Lưới hiển thị đảo 180° nhưng tọa độ/lệnh UCI giữ nguyên. Chọn bằng click/tap, drag hoặc phím mũi tên + Enter/Space; Escape hủy. Promotion cho hậu/xe/tượng/mã. Vòng focus hai tông rõ trên bàn, hiệu trạng thái không chỉ bằng màu. Mẫu highlight và danh sách nước có nguồn cố định ghi rõ fixture.
- Menu: Chơi nhanh, Đấu với máy (chọn màu/cấp/đồng hồ), Hai người cùng máy, Cờ thế, Hồ sơ, Cài đặt. Không Chơi nhanh trong ván. Chọn Đen khi đấu máy hiển thị Trắng/máy ở phía đối diện đi trước, chờ Host; Auto chưa có điểm hiển thị Đang làm quen. Hồ sơ/cờ thế chỉ thông báo chưa có dữ liệu/giao ước riêng; không giả gameplay. Dấu thắng/thua/hòa chỉ hình minh họa có lý do mẫu.
- Cờ ở 320 px: không thể dàn 8 ô rộng 44 px cùng lúc vì 8 × 44 = 352 px, chưa tính khung. Prototype giữ toàn bàn và cung cấp danh sách nước/chọn nút 44 px; cần Cino duyệt cách tiếp cận này thay vì tuyên bố mọi ô đạt 44 px. 390 px dự kiến ô ~44 px, 844 px và 1280 px hai cột (bàn + thông tin ván). Kiểm Chromium desktop/mobile CSS viewport đã có; thiết bị thật vẫn cần kiểm.
- Cino-UI định hướng âm chạm riêng: gỗ gõ đục, sứ ngân ngắn, kim loại âm sáng, đá khô; rơi có đệm, không âm mỗi hover. Tách âm lượng giọng/nhạc/effects. Mẫu không có file âm thanh và không phát nhạc; âm thanh sản phẩm cần chọn và duyệt riêng.

## Pin/provenance

Cino-UI **v0.20.7**, commit `130460f7ca0b41e5c11546b966e7bc7967532a87`, Slint 1.19.1 theo docs. Đọc bản pin `docs/DESIGN.md`, `docs/materials.md`, `docs/web-materials.md`, `web/README.md`. `cino-tokens.css` sao nguyên văn từ `web/tokens.css`; Git blob `9ae1649747db1c3d360949c42bfdd193cef2db1c`; SHA-256 `204111af8eec39860becbf0bcb848e2e465bad5820620d9ea22c531fff5a81bd`.

Required Notice: Copyright (c) 2026 Cino (https://github.com/iamcino/Cino-UI)

PolyForm Shield License 1.0.0: https://polyformproject.org/licenses/shield/1.0.0

Kit là shell nền, prototype dùng token Cinder, lưới 4 px, phím 44 px, font mặc định, màu tương phản, nhịp 90/160/200/260 ms và breakpoints 641/1008. Chess surface là thủ tục nguyên bản; quân mới là mesh 3D chiếu cố định thành sprite, xem REVISION-25D.md. Không vendoring toàn bộ kit, Slint renderer, icon/font hoặc các ảnh của kit; không tự nhận đây là việc tích hợp `cino_ui::bind_materials!` native. Những khác biệt prototype: màu board và phối quân tự lập theo domain, serif cho title, layout/menu chuyên chess, Tk material selectors; cửa sổ Windows, theme native, Mica, scene/SFX và cache GPU chưa thực hiện. Thiết kế này không thay thế pin Cino-UI thực tế khi tạo crate giao diện.

## Kiểm thử lịch sử (các bản trước V5; xem CHECKS-v15.md cho bản hiện tại)

- `node --check app.js`, `node --check materials.js`, `node test-model.cjs`: 9 kiểm tra logic fixture gồm đảo trục, highlight UCI, bốn hậu tố promotion, 12 phối hợp.
- Kiểm DOM mô phỏng bằng Linkedom từ chính `index.html` theo thứ tự script: 10 kiểm tra. Kiểm hành vi wiring, không phải trình duyệt thực/layout/paint/a11y.
- Evidence PNG tại `evidence/` của gói: bản vẽ vector 1280/844/390/320 px và ma trận 3×4, dựng bằng cùng hàm vật liệu và quân. **Không phải ảnh chụp runtime.** Đã nhìn ảnh để duyệt bố cục và silhouette. Không tuyên bố FPS/DPI, touch, accessibility hay kết quả Host.

## Cửa nghiệm thu sau khi Cino duyệt

Web trước, Windows native đối chiếu sau. Kiểm EVO-X1 ở DPI 100/150/175/200, 60/120Hz, sáng/tối/contrast, keyboard + screen reader, lấy vật liệu độc lập 12 phối, clip tại 320/390/844/1280, drag/tap và promotion bằng Host thật. Cache texture theo vật liệu/DPI; board không repaint theo poll đồng hồ; thời gian/frame p50/p95 phải đo thực. Tích hợp Host A3 đợi B1/B2, không tính kết quả từ fixture.

## Revision 4 — bàn ngang vuông
Bỏ hoàn toàn perspective/rotateX trên mặt bàn. Lưới 8×8 gồm ô vuông thật, tất cả quân là sprite Staunton chiếu sáng từ mesh gốc, không nghiêng bàn và không cần Bevy/PBR để hiển thị. Đây là nguyên mẫu được sửa từ A2, không phải bản Bevy đã biên dịch, không đổi mã nguồn repo.

## Revision 5 — căn tâm thân quân
Căn trục X theo tâm đế tại x=140/280, Y theo tâm của bounding box thân quân alpha>=245 (không lấy bóng). Cùng mesh gốc, camera sprite riêng cao hơn để đế nổi rộng hơn mà không làm thân quân chồng sang ô lân cận. Cỡ hiển thị từng quân được đo tự động trong align-sprites.py, chiều cao thân quân 84–98% ô; trục X là tâm đế, tâm Y nằm giữa ô. Giữ nguyên hitbox ô. Bàn vẫn 8×8 vuông 1:1.

## Revision 6 — neo chân thật
Tất cả sprite dùng cùng origin của mesh tại (0,0,0). Điểm chiếu của origin nằm ở x=50% và y=80.74648% của sprite. Gắn origin này vào tâm ô (50%,50%) cho mọi quân, không gắn theo trung điểm bounding box. Phần thân vươn lên phía trên, có thể qua mép trên ô do hiệu ứng 2.5D; hitbox vẫn là ô vuông.

## Revision 7 — coordinated 2.5D
- 30° or 40° off top-down; camera elevation for each sprite is respectively 60°/50°. The plane uses the same elevation, with a restrained perspective ratio 0.93 (far edge/near edge); no yaw/diagonal twist. The projective transform assigns all 64 polygonal hitboxes, ground-origin anchors and per-rank size. Pieces render separately rather than stretching with the panel.
- 96 original sprites generated from the same Staunton meshes, four materials × two sides × six kinds × two views. Each piece pivots around the physically projected mesh origin, and the board retains lowercase a–h (FIDE C.5).
- References (visual principles only, no external assets): [SparkChess fixed-view redesign](https://www.sparkchess.com/old-vs-new-the-sparkchess-board-redesign.html), [Lichess user feedback about the flat board mismatch](https://lichess.org/forum/lichess-feedback/skew-a-bit-the-3d-board), [FIDE algebraic notation](https://handbook.fide.com/chapter/E012023).
- Rebuild: `TK_TILT=30 python render-fine.py`, `TK_TILT=40 python render-fine.py`, `python generate-sprite-sizes.py`. `node test-projection.cjs`; `node test-model.cjs`; `node test-dom.cjs` with test-only Linkedom. `render-perspective-preview.py` outputs independent review renders, not browser screenshots.
- Current scope still A2, no authoritative gameplay, no Host connection, no production release. The 40° preset is intentionally optional because deeper angles make overlaps more likely.

## Revision 8 — independent light/shadow and fixture motion
- Body images have only mesh alpha now, no frozen shadow. Contact/cast shadow is a separate render layer pinned to the same board coordinate. Lifting the piece softens the ground shadow; preview flight follows projected start/destination, then settles and fades to the original immutable fixture. Each material has separate motion duration and easing/lift/damping. This is visual-only and cannot commit an actual move.
- Reduced motion skips flight; no fabricated engine/Host. The source test-browser-smoke.mjs can use installed Playwright Chromium or the test-only packaged runner. See CHECKS-v6.md for actual outcomes and limitations.

## Revision 9 — opaque silhouette UX
- Every model/angle/side has alpha-derived pointer mask. Pointer input goes to visible sculpted piece even when its head extends into a neighboring rank; touch and drag use the same target. Keyboard and accessibility remain on the 64 semantic squares. Shadows no longer have rectangular fade boundaries.
- Run test-browser-smoke.mjs, test-drag.mjs, test-accessibility.mjs using Playwright and optional local test-only runner (see CHECKS-v7.md). The included browser-1440.png and browser-390.png are actual Chromium captures.

- 31/12: menu đấu máy có 5 mức Easy/Medium/Hard/Auto/Sovereign; Thiên Vương (EN menu Sovereign; full Celestial Sovereign), wire sovereign. Chơi hết sức, không nhường, không điều chỉnh theo sức người chơi. Kỹ năng phong cách vẫn có thể đọc nước đối thủ trong ván. A2 vẫn chỉ fixture; native Host/engine đã vào main qua PR #17, chờ A3 browser Host.

## Revision 10–11 — mobile UX and material atlas
- Mobile layout prioritizes board and clocks, compact header. Separate settings/info disclosures, 44px controls, focus restore, and material previews drawn from the actual texture/model. Desktop panels stay visible.
- Board-wide procedural material atlases in assets/materials (nine JPEG, original source generate-board-textures.py); each square samples its own coordinate, instead of repeating a single rectangle. No external asset. See CHECKS-v9.md for actual browser validation and evidence.

## Revision 12 — material-specific linear lighting and optional contrast
- 96 original sprites re-rendered in linear RGB, material-dependent dielectric/metallic reflection, physically inspired studio key/fill and contact material details. Not a raytraced/PBR runtime.
- Enable enhanced piece edges optionally in view settings; respects system contrast preference. Same board and ground anchors. See CHECKS-v10.md and real-material-browser screenshots.
- This remains a static, file:// runnable design prototype; no dependencies or server needed to preview. Source/evidence require NumPy + Pillow or test-only browser tools to regenerate, not to open.

## Revision 13 — sculpted Staunton details and lossless web delivery
- Knight: curved cheek/neck cap, smoothly joined subdivisions, correctly attached recessed eye/nostril and authored mane. Bishop: physically recessed mitre slit with a denser cap mesh and displaced-surface normals. Queen: taller rounded coronet crests with integrated tips. All from original procedural geometry; 48 changed sprite PNG masters regenerated across two angles. All 96 silhouettes checked for detached opaque components.
- Runtime uses a single WebP asset per material/side/type/angle. Lossless encoder checks every visible RGBA pixel and alpha channel against the PNG masters. The complete source checkpoint retains PNGs, original mesh generator, encoder and manifest; the standalone Web ZIP includes only WebP runtime assets. No install, fetch, CDN or PBR engine. Use a current browser with WebP support.
- Rebuild master sprites with the documented 30° and 40° commands; run `python generate-sprite-sizes.py`, `python generate-hitmasks.py`, `python test-silhouette.py`, `python encode-sprites-webp.py`. See CHECKS-v11.md for actual browser checks and quantified package sizes.

## Revision 14 — compact desktop, menu and visual preferences
- Reposition the board at the top of the layout; 720p and tablet heights prioritise both clocks and action row. Tall settings use independent scrolling on short displays. Removed duplicate flip control in settings; use the board action row.
- Original SVG menu icon family with the existing 2.5D sprite art, keyboard-native five-level selection with clearly marked Sovereign, compact side/time choices and paired Cancel/Preview actions. Visible note always identifies this as a fixture, not a real match.
- Optional versioned local browser appearance only: language, theme, board, pieces, 30°/40° angle, piece-edge contrast. No position, move, receipt, timer, game, player data or remote access persisted. Invalid data and unavailable storage are safe; reset appearance leaves language and any current visual fixture intact. Local `file://` storage behaviour is browser-specific; Chromium tested.
- `node test-preferences.cjs` verifies whitelist and failure handling; `test-ux-preferences.mjs` tests native browser reload, reset, short viewports and setup interactions. See CHECKS-v12.md.

## Revision 15 — motion choreography on immutable fixtures
- In **Cảnh kiểm tra / Test scene**, choose opening, knight capture, castling (both sides), en passant, or promotion. Select the indicated source and target; each allowed command is explicitly authored, not calculated by a rules engine. All samples return to their starting fixture, and never update history, clocks, captures, position, request, receipt or Host.
- Material-dependent lift/trajectory, independently moving and softening ground shadows, controlled settle/bounce, staged king/rook movement, capture fade at contact (en passant removes the different square visually), four promotion model crossfades. The final pose holds briefly, then gently returns to the original. Drag-end no longer cancels its own accepted preview.
- Motion overlays are separate from semantic board squares/hit targets. Redraw/scene/material/angle/flip/theme/menu/Escape and enabling reduced motion cancel and restore immediately. Reduced motion shows the command only. No audio added.
- `node test-model.cjs`, `node test-dom.cjs`, `test-motion-fixtures.mjs` and `test-motion-frames.mjs` validate fixed plans, actual browser geometry and real captured phase evidence. See CHECKS-v13.md.

## Revision 16 — stable interaction nodes and forced-colors indicators
- Scene/material/orientation/projection/language changes rebuild geometry; normal selection, target highlighting, keyboard navigation, command preview and drag update the existing semantic cells and piece/shadow/hit nodes. This preserves roving focus and image continuity, reduces repeated DOM churn and keeps motion cancellation separate.
- Explicit outlines/target markers support forced-colors without removing material textures and original shapes. Promotion modal cancellation keeps focus and the selection intact; selecting contrast cancels ongoing sample motion.
- See CHECKS-v14.md for browser measurement and limits; the measurements are headless synchronous DOM interaction costs, not physical-device FPS or WCAG certification.

## Revision 17 — keyboard and compact landscape
- Home/End jump to displayed row edges; Ctrl+Home/End to displayed board corners, orientation aware. A bilingual key guide is linked from the grid to view settings.
- Short landscape (desktop CSS width ≥641 and height ≤600) groups both clocks and actions beside a larger board, with accessible settings/info disclosures. Standard desktop and mobile keep their existing layout.
- See HANDOFF-A2-A3.vi-en.md and CHECKS-v15.md for integration boundaries and exact measured evidence.
