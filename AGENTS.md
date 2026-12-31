# Quy tắc Thiên Kỳ

- Cino quyết định merge và release. Mọi Agent dùng Git identity bình thường Cino <duongtheson@proton.me> cho cả author và committer, tất cả branch/máy. Đọc lại trước commit. Không ghi đè theo lệnh và không co-author Agent. Các cặp email được phép trong guard; GitHub web-flow chỉ đúng khi author hợp lệ. Không merge bằng App/bot.
- Nhánh `cino/<seat>-<package>`; mỗi PR một phần việc. Chỉ squash bởi Cino; ưu tiên squash local rồi `python tools/land.py`. Không tự force-push. Trước tác nghiệp mới cài hook: `python tools/install_hooks.py`.
- Guard kiểm toàn bộ range và ancestry merge; exit 0 sạch, 1 vi phạm, 2 lỗi. Bootstrap kiểm toàn bộ history. Không bỏ gate để làm xanh.
- Đội A quản lý giao ước, UI/UX, render, input, Windows/Web, packaging, CI và tích hợp. Đội B quản lý rules, Host, engine, dữ liệu, benchmark, train. Thay giao ước: A mở PR và B review, hai đội đồng thuận trước thay v0; không tự tạo giao ước thứ hai.
- Mọi PR có Before/After, diff counts, head SHA, lệnh test, kết quả thực tế và phần chưa kiểm. Chỉ nghiệm thu giao diện native khi đã chạy máy thật. Không gọi CLI nền là engine chơi được.
- Không import code, trọng số, PGN hay teacher dữ liệu ngoài khi chưa kiểm giấy phép. Public repo không mặc nhiên open source. Không gửi bí mật, khóa, cookie, DB, thông tin cá nhân lên repo.
- Dữ liệu người chơi: opt-in rõ ràng, withdrawal và retention kiểm thật trước khi dùng; intake OFF mặc định. Không cho Web cập nhật mạng đang chạy trực tiếp từ ván chưa kiểm.
- Giữ phong cách Dịch Trận: Cino UI vật liệu 2.5D, bàn cờ trung tâm, UX trẻ em/người cao tuổi dễ sử dụng. Engine ưu tiên xác suất thắng, tạo khó khăn có thực, thí có đích, tránh hòa không cần thiết; luật hợp lệ bất biến. Dễ, Vừa, Khó và Auto nhường người chơi bằng cách nghĩ ít hơn và thỉnh thoảng nhìn vội, không cho không quân, không bẻ luật. Thiên Vương chơi hết sức, không nhường.
- Làm trong worktree riêng, lưu checkpoint model cũ để rollback, không làm ảnh hưởng Dịch Trận. Sau bàn giao dọn đúng scratch/build do mình tạo, không xóa tài liệu chưa land.
