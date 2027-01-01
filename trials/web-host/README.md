# Bản thử: tk-host trong trình duyệt

Chỉ để thử, không merge vào sản phẩm. Kết quả và thiết kế ở [docs/web-host.md](../../docs/web-host.md).

| File | Việc |
|---|---|
| `src/lib.rs`, `src/files.rs` | `tk-host` thành WASM; file SQLite trên OPFS |
| `web/host-worker.mjs` | Worker giữ Host |
| `web/browser-host.mjs` | `exchange()`, khóa tab, journal |
| `web/trial.mjs` | Các bài thử chạy trong trang |
| `run-chromium.mjs` | Tắt ngang 25 lần, hết chỗ lưu, reload, hai tab |
| `src/searches.rs`, `web/engine-worker.mjs` | Máy đi và hint: engine thật nghĩ ở Worker riêng, qua `Searches` của PR 18 |
| `run-node.mjs`, `node-shim.mjs` | Cùng các Worker đó dưới Node, file tạm thay cho OPFS |
| `run-visits.mjs` | Bài thử cho Chrome, Firefox, Safari thật |

Lệnh build và chạy: `.github/workflows/web-host-trial.yml`. `run-chromium.mjs` cần thêm Playwright và một bản Chromium:

```sh
node trials/web-host/run-chromium.mjs CHROMIUM built/host.wasm built/engine.wasm built PLAYWRIGHT
```

Workflow này chỉ chạy trên nhánh thử và sẽ bỏ cùng bản thử.
