# A2 revision 2.5D · Thiên Kỳ / Celestial Chess

Cino nhận xét mẫu trước còn 2D, muốn "quân cờ nổi hẳn lên". Bản này thay toàn bộ hình quân dùng khi chạy preview bằng **mesh 3D tự dựng** và dựng bàn nổi cạnh dày, không đơn thuần nâng icon phẳng hoặc đổi gradient.

## Mesh và camera

- `mesh25d.js`: biên dạng bán kính/chiều cao quay quanh trục đứng; 40 đoạn góc tạo mặt đế, trụ, cổ, đầu. Mã dùng đường bao ngựa đùn khối có cạnh vát, vua có thập tự đùn khối, xe có 6 gờ thành trì dựng theo sector, hậu có 8 răng/finial, tượng đầu có vết khía, tốt dạng tròn. Mỗi loại có thể tích thật XYZ trước khi chiếu.
- Camera trực giao cố định, nhìn chéo từ trước và hơi cao; chiếu tọa độ đỉnh theo hai trục camera, loại mặt khuất theo pháp tuyến, vẽ back-to-front. Ánh sáng trên trái, khuếch tán Lambert và phản sáng Blinn–Phong, rim/ambient đi theo chất liệu, bóng đổ xuống phải và bóng tiếp xúc có suy giảm. Hình gỗ có vân theo chiều trụ; sứ bóng, bạc/đồng dải sáng mạnh, đá hạt thô. Bốn vật liệu × 2 màu × 6 loại, tổng 48 sprite PNG dựng từ nguồn này ở 280×406 bằng Inkscape; không lấy hình, texture hay mã mô hình từ bên ngoài. `render-sprites.cjs` tái dựng các sprite.
- Bàn giữ tọa độ rule-space. Mặt bàn foreshortened 8×8, phối cảnh nhẹ CSS chỉ trên mặt và các hitboxes đồng thời; mặt khung vát và cạnh trước dày đổ bóng. Ảnh dựng review chiếu tứ giác hơi hội tụ về xa. Quân dựng theo hàng từ xa tới gần, đế nằm trên ô của mình; hàng tốt hơi lùi để nhìn rõ đế và vương miện hàng gần máy. Giữ màu sáng/tối và tọa độ; click/tap/drag/phím vẫn theo `data-square`, không dùng vị trí đầu quân để suy tọa độ. Vật liệu bàn và quân độc lập. Không có camera tự xoay, nên không gây mất phương hướng.
- Mẫu 320 và 390 vẫn có lưới đầy đủ; vì chiếu nghiêng làm chiều cao ô giảm, không tuyên bố ô đạt 44 px. Nút/danh sách nước thay thế 44 px, thao tác bàn phím, focus, và ý nghĩa highlight được giữ. Cần test trình duyệt/hit test thật, touch, tỉ lệ Windows và góc máy trên máy thật; nếu cần tách bóng khỏi chuyển động nâng quân, renderer native sẽ vẽ bóng và mesh riêng (sprite mẫu chứa hai lớp trong cùng ảnh).

## Tham khảo hình ảnh, không lấy tài sản

Cino yêu cầu tham khảo cách quân cờ nổi lên. Chỉ tham khảo bố cục camera, chiều cao thân và bóng của Chess.com's Real 3D (https://www.chess.com/blog/webmaster/new-3d-boards--so-much-more), Whittington Chess (https://whittingtonchess.com/) và Chessground 3D screenshot (https://www.npmjs.com/package/chessground/v/3.1.0). Không import bất kỳ code, hình, font hay tài sản bên thứ ba. Cino-UI v0.20.7 vẫn pin đúng commit và token như README; shell không đổi. Game chưa có Host, không tự chơi và không kiểm luật.

## Kiểm thử và bằng chứng

- `node test-model.cjs` 9/9; `node test-mesh25d.cjs` 5/5; `test-dom.cjs` 10/10 bằng DOM emulation Linkedom 0.18.12 (test-only, không ship). Kiểm mesh thực có thể tích, chiều cao/kiểu chi tiết, camera, 48 biến thể và PNG. DOM check kiểm selector độc lập, orientation, UCI/promotion, ngôn ngữ và menu. `index.html` chạy ứng dụng mẫu offline, đọc sprite tương đối.
- PNG evidence là hình vector/mesh dựng để duyệt art, không phải screenshot runtime. 1280, 844, 390, 320 và ma trận vật liệu được dựng từ cùng mesh sprites; ảnh so sánh dùng bản 2D trước đó và bản 2.5D này. Không có runtime browser hoặc native Windows vì môi trường hiện không có Chromium thực thi và download browser bị chặn; chưa đo accessibility, frame rate, DPI, touch.
