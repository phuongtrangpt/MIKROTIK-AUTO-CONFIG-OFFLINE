# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Quy tắc bắt buộc về ngôn ngữ

- Luôn trả lời người dùng, viết giải thích kỹ thuật, báo cáo lỗi và viết comment trong mã nguồn bằng **tiếng Việt** rõ ràng, tự nhiên.
- Giữ nguyên tiếng Anh cho tên biến, tên hàm, tên file, lệnh hệ thống và tên công nghệ (như RouterOS, Rust, Tauri, Git).

## Quy chuẩn giao diện Desktop (Tauri/Windows)

- **Ngôn ngữ và phông:** mọi nhãn, thông báo và lỗi hiển thị bằng tiếng Việt có dấu. Dùng ba biến phông trong `style.css`: `--display` (Chakra Petch, tiêu đề), `--body` (Be Vietnam Pro, nội dung), `--mono` (JetBrains Mono, IP/MAC/cổng/lệnh). Phông đóng gói sẵn trong `assets/fonts/`. Không tải phông, script hay ảnh từ Internet.
- **Màu và chủ đề:** dùng biến CSS trong `style.css` (`--panel`, `--ink`, `--line`, `--primary`…). Thành phần mới phải đọc được ở cả giao diện sáng và tối (`data-theme="dark"`).
- **Kích thước:** cửa sổ tối thiểu 900×600 (`tauri.conf.json`), nội dung không được tràn hay mất nút ở cỡ này.
- **Thành phần:** tái sử dụng các class `btn`, `field`, `checkrow`, `studio-dialog`. Mỗi ô nhập có `label` liên kết; dòng trạng thái động có `role="status"`.
- **Dữ liệu động:** đưa dữ liệu của người dùng hoặc router vào DOM bằng `textContent`, hoặc escape trước khi ghép vào `innerHTML`.
- **Thao tác bất đồng bộ:** hiện trạng thái đang xử lý, khóa nút để tránh bấm hai lần, mở lại nút cả khi lỗi.
- **Thao tác phá hủy:** hỏi xác nhận trước khi xóa, ghi đè hoặc thay cấu hình đang sửa.
- **Mật khẩu:** dùng `type="password"`, không lưu vào `localStorage`, dự án hay log.
- **Windows:** tính năng chỉ chạy trên Windows đặt sau `#[cfg(windows)]`, có nhánh báo lỗi rõ ràng cho nền tảng khác. Chỉ yêu cầu UAC khi thật cần.

## Quy tắc an toàn RouterOS 7

- **Phạm vi:** script cấu hình cơ sở chỉ dành cho router RouterOS 7 đã reset **No Default Configuration**. Không nới cảnh báo này.
- **Không tự áp dụng lên router:** không chạy lệnh làm thay đổi router thật khi người dùng chưa yêu cầu rõ. Kiểm thử bằng CHR (`tests/chr/smoke.py`) hoặc `/import file-name=<ten.rsc> verbose=yes dry-run`.
- **Đầu vào:** mọi giá trị người dùng nhập phải qua `validate()`, và được escape bằng `q()` khi đưa vào chuỗi RouterOS. Còn lỗi thì không sinh script.
- **Thứ tự lệnh:** rule `accept` cần thiết đứng trước rule `drop`; bảo vệ `input` trước khi WAN có kết nối; chỉ bật `vlan-filtering=yes` sau khi đã cấu hình xong bridge VLAN.
- **Đường quản trị:** luôn giữ ít nhất một cổng LAN untagged để vào lại bằng WinBox.
- **Router đang chạy:** nhắc dùng Safe Mode, sao lưu trước, và kiểm tra bằng phiên quản trị thứ hai. Cơ chế hẹn khôi phục (`rollback.js`) phải tạo xong bản sao lưu mã hóa rồi mới đặt scheduler.
- **API:** mọi thao tác thay đổi phải qua API-SSL có xác minh chứng chỉ. Không thêm tùy chọn bỏ qua xác minh.
  - **Ngoại lệ duy nhất, khởi tạo lần đầu qua cáp trực tiếp:** router mới reset chưa có IP và `api-ssl` được cấu hình bằng MAC-Telnet (`routeros/src/mactelnet.rs`). MAC-Telnet không mã hóa phiên nên chỉ dùng khi máy tính cắm thẳng vào router; khi `api-ssl` đã thông thì mọi bước sau quay về API-SSL.
- **Bí mật:** không đưa mật khẩu, khóa hay nội dung lỗi do router trả về vào log, giao diện hoặc repo.
- **WinBox 8291 (hành vi hiện tại):** `core.js` luôn mở TCP 8291 từ mọi nguồn, kể cả WAN, khi tùy chọn `remoteWinbox` đang tắt; test `tests/v2-routing.test.cjs` đang kiểm tra đúng hành vi này. Không mở thêm cổng quản trị nào ra WAN, và chỉ đổi hành vi 8291 khi người dùng yêu cầu.
- **Kiểm chứng:** thay đổi cú pháp hay thứ tự lệnh phải có test Node và chạy CHR; chưa chạy được thì nói rõ.

## Tổng quan dự án

A step-by-step wizard that generates MikroTik RouterOS 7 configuration scripts for a **reset router with no default configuration**. UI text, README and error messages are in Vietnamese; keep new user-facing strings Vietnamese.

One codebase ships two products:

- **Offline web app** (v1.x, released from `main` as a ZIP): `index.html` opened directly via `file://` or `CHAY_PHAN_MEM.bat`. No install, no Node, no build step, no network except the optional update check.
- **Windows desktop app** (v2.x alpha, branch `develop/v2-tauri`): the same frontend wrapped in Tauri 2 + Rust, adding local projects, RouterOS API access, WireGuard management and signed updates.

## Commands

There is no `package.json`, linter or npm install step.

```powershell
# All JS tests (PowerShell does not expand globs for node)
node --test (Get-ChildItem tests -File | Where-Object Extension -in '.js','.cjs' | ForEach-Object FullName)

# One suite
node tests/test_core.js
# One case: only the *.test.cjs files use node:test; test_*.js run every case and stop at the first failure
node --test --test-name-pattern "timed rollback" tests/v2-rollback.test.cjs

# Windows launcher path regression
./tests/test_windows_batch_path.ps1

# Rust: RouterOS client library
cargo test --manifest-path src-tauri/routeros/Cargo.toml
cargo test --manifest-path src-tauri/routeros/Cargo.toml <test_name>

# Desktop app: assemble desktop-dist first, then test / run / package
node scripts/prepare-desktop.cjs
cargo test --locked --manifest-path src-tauri/Cargo.toml
npx --yes --package @tauri-apps/cli@2 tauri dev
npx --yes --package @tauri-apps/cli@2 tauri build --bundles nsis
```

Linux-oriented tests (run by CI):

```sh
bash tests/api_tls.sh                                  # the #[ignore]d API-SSL test with a throwaway cert
python3 tests/desktop_ui.py                            # Playwright, needs desktop-dist; mocks window.__TAURI__
python3 tests/chr/smoke.py <chr-7.21.5.img> [--mode pcc|failover|recursive]   # imports generated scripts into RouterOS CHR under QEMU
python3 tests/chr/mactelnet.py <chr-7.21.5.img> <mactelnet_spike>   # MNDP, precheck, MAC-Telnet, :execute, device-mode; needs a TAP device (see CI job)
```

Node tests only check generated text. Changes to RouterOS syntax or rule ordering are verified by the CHR smoke test (`tests/chr/fixtures.cjs` builds its inputs).

## Architecture

### Frontend: plain scripts sharing globals

No modules or bundler. Each file attaches a global, and the logic files also set `module.exports` so Node tests can `require` them.

- `core.js` (`MTCore`): pure logic, no DOM. `defaultState()` defines the config shape, `validate()` returns errors, `createStageScripts()` / `render()` emit RouterOS commands. All user input placed into a script goes through the quoting and validation helpers (`q`, `validText`, `safeIdentifier`).
- `app.js`: the wizard UI over one state object; renders HTML strings and handles events by delegation.
- `update.js` (`MTUpdater`): GitHub Releases check for the web build only.
- `wireguard.js`, `rollback.js`, `discovery.js`, `desktop.js` (`MTWireGuard`, `MTRollback`, `MTDiscovery`, `MTDesktop`): desktop only.

`app.js` detects the desktop build by the presence of `window.MTDesktop` and hands it a small set of callbacks through `MTDesktop.start({...})`. `desktop.js` is the only file that calls Rust (`window.__TAURI__.core.invoke`).

`test_ui_smoke.js`, `test_update_ui.js` and `test_wizard_edit.js` run `app.js` in a `vm` context with a hand-written fake DOM, so new DOM APIs in `app.js` may need to be added to those mocks.

### Desktop assembly

`scripts/prepare-desktop.cjs` copies an explicit file list into `desktop-dist/` (generated, ignored by git) and injects the desktop scripts into `index.html` by replacing the exact `<script src="core.js">` and `<script src="update.js">` tags. `update.js` is dropped from the desktop build. The Tauri CSP is `script-src 'self'`, so no inline scripts.

### Rust

- `src-tauri/routeros/` (`studio-routeros`): UI-independent crate with the RouterOS binary API codec, TLS client, encrypted backup, PPPoE subscriber management and WireGuard project provisioning. It has bounded reply sizes and timeouts, refuses mutations over plaintext API, and deliberately does not pass router error text to the UI or logs because it can contain submitted credentials.
- `src-tauri/src/`: thin `#[tauri::command]` wrappers. `project_vpn/windows.rs` handles DPAPI key storage, the WireGuard Windows service and UAC elevation; commands have non-Windows stubs. `updates.rs` enables the updater only when a public key is injected at build time.

A new command must be added to `generate_handler!` in `main.rs` and to the `__TAURI__` mock in `tests/desktop_ui.py` if the UI test reaches it.

## Secrets in output

Saved projects and JSON templates strip WAN passwords and the PPPoE account list. Exported `.RSC` scripts contain PPPoE passwords because RouterOS needs them. RouterOS passwords are session-only.

## Releasing and file lists

Adding or renaming a frontend file means updating each list that applies:

- `index.html` script tags
- `scripts/prepare-desktop.cjs` (desktop)
- the `cp` line in `.github/workflows/publish-release.yml` (web ZIP)
- fonts live in `assets/fonts/`; the desktop script and web ZIP copy the whole `assets` folder, but `$Files` below lists each file
- `$Files` in `CAP_NHAT_TU_DONG.ps1` (in-place updater, which also covers the listed test files)

Web version: `VERSION` in `core.js` (the release workflow greps for that exact line) and `#sideVer` in `index.html`.

Desktop version: `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml` (refresh `Cargo.lock`; CI uses `--locked`). Pushing a tag `studio-v2-preview-v<version>` publishes a signed prerelease, only for a commit on `develop/v2-tauri` whose "V2 desktop CI" run passed.

## Điều phối multi-agent khi triển khai giai đoạn mới

Khi triển khai một giai đoạn mới trong `PLAN-V2.md`, agent chính (Sếp tổng) bắt buộc làm theo vòng khép kín:

1. Giao `mikrotik-coder` viết mã và test.
2. Giao `mikrotik-tester` chạy toàn bộ test Node và Rust, rồi review chéo.
3. Còn test đỏ hoặc lỗi nghiêm trọng thì trả lại `mikrotik-coder` sửa; tối đa 3 vòng tự sửa.
4. Chỉ báo cáo hoàn thành khi test xanh 100%. Sau 3 vòng vẫn chưa xanh thì dừng và báo rõ lỗi còn lại.

Định nghĩa agent nằm ở `.claude/agents/`. Vòng này không thay thế kiểm chứng CHR và không cho phép tự áp dụng lên router thật.
