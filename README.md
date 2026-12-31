# Thiên Kỳ
## Hắc Bạch · Tranh Vương

Dự án cờ vua của Cino. Rust, Windows trước, Web sau; lõi và dữ liệu huấn luyện riêng biệt với Dịch Trận. Mục tiêu: thắng ván thực tế, tạo lựa chọn khó, không đánh đổi tính đúng luật. Các mức Dễ, Vừa, Khó và Auto nhường người chơi một phần cơ hội; Thiên Vương chơi hết sức.

### Trạng thái nền 0.1.0
Có workspace, giao ước Rust v0, bộ phân tích nước tọa độ, [bộ luật cờ vua `tk-rules`](crates/rules/README.md) (chưa nối vào CLI hay Host), API ngân sách/hủy tìm kiếm, CLI kiểm tra giao ước, Author Guard, CI Linux/Windows và hai gói đội. **Chưa có Host, engine chơi được, GUI, mô hình huấn luyện hoặc bản phát hành.** Không dùng giá trị mẫu làm kết quả ván thật.

```sh
python tools/install_hooks.py
cargo test --locked --workspace
cargo run --locked -p tk-cli -- capabilities
cargo run --locked -p tk-cli -- parse-move e7e8q
```

- [Giao ước chung v0](contracts/README.md)
- [Kiến trúc và tiến hóa chéo](docs/architecture.md)
- [Quy tắc cộng tác](AGENTS.md)
- [Đội A](handoff/team-a.md) | [Đội B](handoff/team-b.md)
- [Nguồn và dữ liệu](docs/provenance.md)

Public để dùng CI/CD; quyền sở hữu không chuyển thành giấy phép mã nguồn mở. Không mang dữ liệu/mô hình ngoài vào khi chưa chốt quyền sử dụng.
