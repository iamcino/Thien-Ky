# Nghiên cứu thầy và đối chứng (chốt 30/12/2026)

## Bộ chuẩn
| Vai trò | Bản pin khởi đầu | Cách dùng |
|---|---|---|
| Thầy tham chiếu | Stockfish 19 | CPU UCI, kiểm nhãn, PV; không nhập net/code; provenance gate cho nhãn mới |
| Đối chứng chính | Triumviratus 9.0 | CPU, độc lập về kiểm định; đối thủ mạnh gần SF19 |
| Đối chứng phụ | Reckless 0.9.0 | Rust CPU, UCI, AGPLv3, riêng lab |
| Khác trường phái | Lc0 0.32.1 + BT4-it332 | GPU MCTS, transformer; pin binary/network/backend; AMD đo backend phù hợp, không giả định CUDA |
| Phá cục/chiếu hết | Triumviratus 9.0 Position Solver | chiến thuật offline, không dùng thay đối thủ match dài |

Nguồn: [CCRL](https://computerchess.org.uk/404/), [CCRL 40/15](https://computerchess.org.uk/4040/rating_list_all.html), [SF19](https://stockfishchess.org/blog/2026/stockfish-19/), [SPCC](https://www.sp-cc.de/), [Triumviratus 9.0](https://github.com/Tors3/Triumviratus/releases/tag/v9.0), [solver](https://github.com/Tors3/Triumviratus/releases/tag/v9.0-possolver), [Reckless](https://github.com/codedeliveryservice/Reckless), [Lc0 competition nets](https://lczero.org/play/networks/bestnets/).
CCRL Blitz 25/12 ghi SF19 8CPU 3805±21 (pool riêng). SPCC 26/12 ghi Triumviratus 9.0 49,3% điểm qua 3.000 ván đối SF19, 1 thread 30+5, Ryzen 7945HX, khai cuộc UHO; không khẳng định tuyệt đối là #1. Rankings thay đổi theo cấu hình. Không tải hoặc phân phối binary/model trong gói này.
## Cờ vua và cờ tướng
[Stockfish](https://stockfishchess.org/), [Pikafish](https://www.pikafish.com/en/) dẫn đầu tham chiếu mỗi môn; [Pikafish releases](https://github.com/official-pikafish/Pikafish/releases) pin tag thực tế. Elo không quy đổi giữa pool. Cờ vua 64 ô, 20 nước gốc; cờ tướng 90 điểm, 44 nước gốc, luật trường chiếu/trường tróc. Ước lượng cây ván khác nhiều, không phải thước đo thực tế (nghiên cứu [JiangJun](https://openreview.net/forum?id=MMsyqXIJuk)). Stockfish/Pikafish đều CPU NNUE + alpha-beta; Pikafish phát triển dựa trên Stockfish, chứng minh chuyển giao phương pháp khả thi. Cờ vua boot nhanh hơn nhờ bitboard và Lichess, vượt đỉnh khó hơn vì cạnh tranh và hạ tầng test trưởng thành. Pikafish báo tự đấu tỷ lệ hòa rất cao, không nghĩa là giải xong [FAQ](https://www.pikafish.com/wiki/en/faq/draw-rate.html).
## Chạy nghiên cứu
1. Legal perft/fixture trước sức mạnh. Baseline material/position heuristic do B viết; search alpha-beta, quiescence, TT, move ordering, iterative deepening, fail-closed cancel. UCI stdout sạch; giao thức tham chiếu https://backscattering.de/chess/uci/ (spec 2006), không copy implementation.
2. CC0 bootstrap theo provenance, staged sample nhỏ, đo label depth/knodes/PV. Train baseline NNUE riêng, selfplay từ chính mới nhất. Đóng băng benchmark và model rollback. Tách train/validation/test theo game/root position, near duplicates, đối thủ ngoài không dùng làm holdout training.
3. So equal-node chỉ cùng search family; vs MCTS equal wall-clock, báo CPU/GPU, threads, RAM, hash, backend, time control, ponder off, book/opening seeds, phiên bản và số trận. Cặp đảo màu, bộ khai cuộc cân bằng và lệch thế, kết quả W/D/L + 95% CI, win rate và loss rate riêng, not just Elo. Nêu rõ proxy người chơi không phải người thật. Mốc 100ms/500ms/2s/5s với core budget cố định; không so Elo cờ vua-cờ tướng.
4. Win-first: tính tỷ lệ thắng từ thế hòa, thắng khi kém quân, conversion, bẫy/tỷ lệ phản đòn, sai lầm khi ép lựa chọn khó, thời gian tới thắng, không biến hỗn loạn vô cớ. Lưu thế giải mới và thế mất; regression luật/tactic bất biến. Đừng bỏ hướng mới sau một đợt test nhỏ; train bản mới trên checkpoint, chỉ promotion sản phẩm sau gate và khả năng rollback. Dễ, Vừa, Khó và Auto nhường người chơi theo tỉ lệ đã chốt trong gói Đội B, Thiên Vương không nhường; Auto điều độ thử thách giữa ván theo hồ sơ thật.
