# Kế hoạch V2: Zero-Touch và Trung tâm quản trị

Nhánh `develop/v2-tauri`. Trạng thái: thứ tự cài đặt 5 bước đã chốt; Giai đoạn 0 xong (commit `9cb8720`, CI xanh ngày 22/12/2026). Giai đoạn 1: đạt trên CHR 7.21.5; router thật (RB951) chưa thử.

## Phân hệ A: Cài đặt lần đầu (thứ tự đã chốt)

Nguyên tắc: tạo mạng LAN thật trước, mọi bước sau chạy qua API-SSL tới IP LAN. **Không dùng IP tạm `169.254.99.x`.** Bước sau chỉ mở khi bước trước đã được xác nhận trên router.

### Bước 1: LAN và DHCP (qua MAC-Telnet)

1. Cắm dây, dò router bằng MNDP, đăng nhập MAC-Telnet bằng mật khẩu `admin` vừa đổi.
2. Kiểm tra trước: RouterOS từ 7.17, cấu hình trống (No Default Configuration), máy tính đang cắm vào cổng sẽ là LAN untagged.
3. Người dùng nhập IP gateway LAN và dải DHCP.
4. Đẩy `bridge-LAN`, IP gateway, DHCP Server, chứng chỉ và dịch vụ `api-ssl`.
5. App hiện popup chờ IP mới: tự thử `ipconfig /renew`; chưa được thì nhắc rút dây mạng cắm lại.
6. **Điều kiện qua bước:** máy tính có IP trong dải LAN mới và đăng nhập `api-ssl` tới IP gateway thành công.

Lưu ý kỹ thuật:
- Thêm cổng vào bridge có thể làm đứt phiên MAC-Telnet, nên lệnh phải chạy nền bằng `:execute`, không phụ thuộc phiên. **Không dùng Scheduler ở bước này** vì device-mode `home` đang tắt nó. Cần kiểm chứng `:execute` trên router chế độ `home` (Giai đoạn 1).
- Chứng chỉ do router tự tạo, khóa riêng không rời router. App đọc CA công khai qua MAC-Telnet và chỉ tin CA đó cho dự án này.
- Máy tính đặt IP tĩnh thì `ipconfig /renew` không đổi gì: app phải phát hiện và báo. `ipconfig /renew` có thể cần quyền quản trị.
- Cảnh báo nếu dải LAN mới trùng với mạng Wi-Fi hoặc card khác của máy tính; kết nối phải đi qua card có dây.

### Bước 2: device-mode (qua API-SSL trên IP LAN)

1. Đọc `/system/device-mode/print`. Đã có `fetch=yes` và `scheduler=yes` thì sang Bước 3.
2. Chưa đạt: gửi `update fetch=yes scheduler=yes` **một lần**, hiện popup yêu cầu xác nhận vật lý.
3. Xác nhận bằng cách **bấm nhanh rồi thả nút reset/mode**, hoặc **ngắt nguồn điện rồi cấp lại** (MikroTik không có nút nguồn). Khởi động lại bằng lệnh sẽ hủy yêu cầu.
4. Chờ router khởi động lại, đăng nhập lại qua IP LAN, kiểm tra lần hai.
5. **Điều kiện qua bước:** `fetch=yes` và `scheduler=yes`.

Thời hạn xác nhận mặc định 5 phút; tối đa 3 lần thử. Cần kiểm chứng lệnh `update` qua API; dự phòng là gửi qua MAC-Telnet.

### Bước 3: Hệ thống và WAN (qua API-SSL)

1. Identity, DNS, NTP; 1–3 WAN; PCC hoặc Failover; NAT; Firewall.
2. **Thứ tự bắt buộc:** rule `accept` cho API-SSL và WinBox, rồi rule `drop`, **sau đó mới bật WAN**.
3. Tải `.rsc` lên bằng `/file add` (mỗi tệp dưới 60 KB), `dry-run`, rồi import bằng tác vụ nền để không phụ thuộc phiên API.
4. **Điều kiện qua bước:** router ping `8.8.8.8` thành công (kiểm từng WAN).

### Bước 4: VLAN, PPPoE Server, QoS (nếu có)

1. Đẩy lần lượt từng phần qua API-SSL; chia tệp dưới 60 KB khi danh sách người dùng dài ([giới hạn 61439 byte](https://manual.mikrotik.com/docs/cli-reference/file/)).
2. Bật `vlan-filtering=yes` sau cùng. Cổng máy tính giữ LAN untagged và không được chọn làm cổng PPPoE riêng.
3. Xác nhận từng phần, kết nối lại API-SSL trước khi làm phần tiếp.

### Bước 5: WireGuard và NetWatch (tùy chọn, bật tắt độc lập)

- **WireGuard:** sinh khóa, mã hóa bằng DPAPI, gắn với hồ sơ dự án. Router đã có Internet nên đọc được tên MikroTik Cloud làm endpoint. Cảnh báo nếu router sau CGNAT.
- **NetWatch:** tạo dự án, cấu hình WAN, lấy bộ cài và đẩy thành `netwatch.rsc` **riêng** (không nối vào tệp cấu hình).
  - Bật `builtin-trust-anchors` (từ RouterOS 7.19); bản 7.17–7.18 phải nạp CA.
  - Kiểm tra đồng hồ đã đồng bộ trước khi chạy.
- **Điều kiện hoàn tất:** kết nối được qua VPN (nếu bật) và dự án NetWatch có `lastSeen` (nếu bật).

### Xử lý lỗi chung

- `/import` không phải giao dịch: lỗi giữa chừng phải dừng, báo đang ở phần nào và cách khôi phục.
- Tệp `.rsc` chứa mật khẩu phải được xóa khỏi router kể cả khi import lỗi.
- Đóng app giữa chừng: mở lại phải đọc trạng thái thật trên router để tiếp tục đúng bước.
- Router còn cấu hình mặc định: đề nghị reset `no-defaults=yes`, có hỏi xác nhận.

## Phân hệ B: Trung tâm quản trị

- Danh sách dự án, kết nối VPN một chạm, xác minh `api-ssl`, đọc cấu hình thực tế.
- PPPoE: online/offline (`/ppp/active`), thêm, sửa, khóa, xóa, ngắt phiên.
- Mở port: tên, TCP/UDP, port ngoài, IP nội bộ, port trong; từ chối trùng 8291, 8729, cổng WireGuard.
- PCC Bypass (đã chốt cách nhập): người vận hành nhập IP hoặc CIDR và chọn WAN ưu tiên; app thêm vào address-list `BYPASS-WAN1`, `BYPASS-WAN2`…
  - Thiết kế đề xuất: mỗi danh sách có hai rule mangle (`src-address-list` và `dst-address-list`), đặt trước PCC. Nhờ vậy IP trong LAN và IP đích đều dùng được mà người dùng không phải chọn loại.
  - WAN ưu tiên mất kết nối thì đi theo route dự phòng của bảng `rt_WAN<n>`.
- Simple Queue theo IP/dải, đặt trước `Auto-FairShare`.
- Chỉ sửa, xóa mục do app tạo (đánh dấu bằng `comment`).

## Ràng buộc

- Giữ nguyên WinBox 8291 mở từ WAN.
- Tuân thủ `CLAUDE.md` (tiếng Việt, tiêu chuẩn giao diện, mật khẩu không lưu và không ghi log).
- `CLAUDE.md` yêu cầu mọi thay đổi qua API-SSL. Bước 1 dùng MAC-Telnet, nên cần ghi thêm ngoại lệ "khởi tạo lần đầu qua cáp trực tiếp" (làm ở Giai đoạn 1).
- MAC-Telnet không mã hóa nội dung phiên: chỉ dùng khi cắm cáp trực tiếp.
- Script WireGuard dự án (`project_vpn.rs`) đang giới hạn `api-ssl address=` chỉ còn IP máy khách VPN, sẽ chặn `api-ssl` từ LAN. Cần sửa ở Giai đoạn 7.

## API NetWatch (`https://mang.vietphuong.io.vn`, bản 1.0.33, kho `phuongtrangpt/netwatch`)

Không cần sửa máy chủ.

| Việc | API | Lưu ý |
|---|---|---|
| Đăng nhập | `POST /login`, form `username`, `password` | Cookie `netwatch` 24 giờ; gửi header `Origin`; sai 5 lần chờ 5 phút |
| Danh sách dự án | `GET /api/projects` | Máy chủ không chặn trùng tên, app tự kiểm tra |
| Tạo dự án | `POST /api/projects` `{name, model, mode}` | `mode`: `infrastructure` hoặc `pppoe`; `model` theo `ROUTER_MODELS` trong `lib/projects.ts`; giới hạn khoảng 20 |
| Cấu hình WAN | `POST /api/config?project=<id>` `{wans, aliases, manual}` | Ping Internet từng đường cần từ 2 WAN |
| Bộ cài | `POST /api/pair?project=<id>` `{version, replace}` | RouterOS từ 7.17; khóa trả một lần; 409 nếu đã có khóa |
| Kiểm tra | `lastSeen` trong danh sách dự án | |

Bộ cài hiện tại là v7 (không phải v5). Script chạy collector ngay khi import và báo lỗi nếu không gửi được.

## Lộ trình

Mỗi giai đoạn duyệt riêng, kèm test.

| GĐ | Nội dung | Nghiệm thu |
|---|---|---|
| **0** | Sửa nền (chi tiết bên dưới) | CI xanh |
| 1 | Thử nghiệm MAC-Telnet EC-SRP5, `:execute` và device-mode | Chạy được trên CHR và router thật |
| 2 | Dò MNDP, màn hình chọn router | Thấy router không có IP |
| 3 | Bước 1: LAN, DHCP, `api-ssl` (tách `core.js` thành phần độc lập theo thứ tự mới) | Máy tính nhận IP mới, API-SSL thông |
| 4 | Bước 2: device-mode | Router thật chế độ `home` qua được |
| 5 | Bước 3: WAN, NAT, Firewall | Router ping được Internet |
| 6 | Bước 4: VLAN, PPPoE, QoS | Danh sách người dùng lớn nạp đủ |
| 7 | Bước 5: kho dự án và WireGuard | Kết nối từ mạng ngoài |
| 8 | Bước 5: NetWatch | Dự án "Đang nhận dữ liệu" |
| 9 | Trung tâm quản trị và PPPoE | Test API giả lập và CHR |
| 10 | Mở port, PCC Bypass | Đúng đường đi ở cả 2 WAN |
| 11 | Giới hạn băng thông | Queue hoạt động cùng PCQ |

### Giai đoạn 0: việc cần làm

CI `chr` đang đỏ từ commit `6a559e8`.

1. `core.js`: thêm lại `accept` SSH (khi bật) và DNS TCP 53 từ LAN.
2. `core.js`: thêm `accept` `api-ssl` chỉ từ LAN; tắt `www`, `www-ssl`.
3. `core.js`: thêm `accept` forward cho `connection-nat-state=dstnat` từ WAN, đặt trước `Default deny forward`.
4. `core.js`: đánh dấu kết nối vào và định tuyến trả lời đúng WAN cho mọi cấu hình nhiều WAN (kể cả Failover).
5. `app.js`: sửa chữ sai "WebFig bị tắt", "WinBox mặc định chỉ cho phép LAN".
6. `tests/chr/smoke.py`: dòng 268 còn tìm rule `Explicit remote WinBox`; dòng 292 đòi `10.16.2.2` trong địa chỉ dịch vụ WinBox (nay là `0.0.0.0/0`).
7. Cập nhật test Node; chạy toàn bộ. Máy này không có `cargo`; CHR chạy trên CI.

Đang có sẵn: `README.md` sửa chưa commit; commit `296f289` (`CLAUDE.md`) chưa push.

### Giai đoạn 1: công cụ thử

- Module: `src-tauri/routeros/src/mactelnet.rs`, `ecsrp5.rs`; công cụ `examples/mactelnet_spike.rs`.
- CHR: `tests/chr/mactelnet.py` (job CI `mactelnet`).
- Router thật: `tests/router/spike.ps1` (`check`, `execute-test`, `bridge-test`, `device-mode`).
- Đã xác nhận trên CHR: đăng nhập EC-SRP5 và từ chối mật khẩu sai; `:execute` chạy tiếp sau khi đóng phiên, kể cả ở `mode=home`; đưa cổng đang kết nối vào bridge rồi vào lại được; `device-mode/update` gửi qua MAC-Telnet và xác nhận bằng ngắt điện.
- Chưa xác nhận: gửi/nhận broadcast trên card mạng Windows, và mọi thứ trên phần cứng thật.

### Giai đoạn 2: dò MNDP và chọn router

- `routeros/src/mndp.rs` (quét UDP 5678 trên mọi card vật lý), `routeros/src/precheck.rs` (kiểm tra chỉ đọc qua MAC-Telnet).
- `src-tauri/src/discovery.rs` (lệnh `discover_routers`, `router_probe`, `router_precheck`), giao diện "Tìm router" trong `desktop.js`, cảnh báo trong `discovery.js`.
- Chọn router: thử mở MAC-Telnet (chưa đăng nhập) để biết cổng có cho quản trị; đăng nhập rồi mới đọc được cấu hình cũ.
- Wi-Fi chỉ để xem; kết nối MAC-Telnet bắt buộc qua dây.
- Lệnh reset No Default Configuration chỉ cho sao chép, app không tự chạy.

Thử tại nhà với RB951: cắm `ether3` (dự án mặc định dùng `ether1`, `ether2` làm WAN), mở app, bấm **Tìm router**, đóng WinBox trước khi bấm **Kiểm tra router** (WinBox có thể giữ cổng 20561). Công cụ dòng lệnh `tests/router/spike.ps1` vẫn dùng được.

### Giai đoạn 3: Bước 1 (LAN, DHCP, api-ssl)

Trạng thái: test mock/unit đạt trên máy phát triển; **chưa chạy trên CHR và router thật**. Phiên bản desktop `2.0.0-alpha.5`.

- **Nguồn sự thật duy nhất:** `routeros/src/lan_setup.rs` (kiểm tra đầu vào, script, máy trạng thái). Không đặt trong `core.js` vì backend phải tự kiểm tra lại trước khi đổi router; giao diện chỉ gửi giá trị, không gửi script. `core.js` vẫn sinh script tổng cho bản web và không đổi phần LAN.
- `lan-setup.js` (chỉ logic màn hình), lệnh `lan_apply`, `lan_status`, `lan_renew`, `lan_verify` (`src/discovery.rs`, `src/discovery/windows/lan.rs`).
- Điều kiện đẩy lệnh (backend tự kiểm): đã xác nhận, card có dây, RouterOS từ 7.17, precheck sạch, cổng đang cắm (đọc từ MNDP) thuộc danh sách LAN, không cổng WAN nào vào bridge, dải LAN không trùng card khác.
- Script được nạp vào biến toàn cục bằng các dòng ngắn, đối chiếu độ dài và `:parse` trước khi `:execute`. Cổng vào bridge sau cùng, cổng đang cắm đi cuối; bridge lấy `admin-mac` bằng MAC cổng đang cắm để vào lại được.
- Đặt giờ router theo máy tính (đổi sang giờ Việt Nam) trước khi ký chứng chỉ ECDSA P-256. `api-ssl` chỉ nhận subnet LAN. Không thêm firewall, không đổi WinBox 8291.
- Tiến trình đánh dấu bằng `comment` của `bridge-LAN` (`studio-lan:running|done|error`); mở lại app thì đọc trạng thái này.
- Qua bước khi máy tính có IP trong subnet mới và đăng nhập `api-ssl` chỉ tin CA đọc từ router.

- Cổng mặc định: `ether1`, `ether2` là WAN, từ `ether3` trở đi là LAN. Cổng WAN gửi lên phải có thật trên router.

**Không cắm dây WAN sau Bước 1:** router chưa có firewall; chỉ nối Internet sau khi đã cấu hình WAN, NAT và Firewall.

Chưa kiểm chứng trên CHR/router thật: cách xử lý mục `api-ssl` dynamic trùng tên trong `/ip service` (thử `set` từng mục và đọc lại từng mục, không dùng thuộc tính `dynamic`).

Còn lại cho Giai đoạn 5: script tổng của `core.js` vẫn tạo `bridge-LAN`, DHCP và các dịch vụ từ đầu, nên **không chạy được trên router đã qua Bước 1**; cần tách phần WAN, NAT, Firewall để nạp tiếp.

## Thiết bị thử nghiệm

- Router chính: RB5009. Dòng phổ thông: hEX E50UG, RB951. Tất cả chạy RouterOS v7 (Bước 1 yêu cầu từ 7.17).
- RB951 (`RB951Ui-2HnD`, `RB951Ui-2nD`) đã có trong danh sách model của `core.js`.

## Còn chờ

- Phiên bản RouterOS cụ thể trên từng router thử (cần cho Giai đoạn 1).
- Thư viện tham khảo MAC-Telnet chưa kiểm tra chất lượng và giấy phép: [mitik](https://github.com/apatrushev/mitik), [kamilakis/mactelnet](https://github.com/kamilakis/mactelnet), [MAC-Telnet](https://github.com/haakonnessjoen/MAC-Telnet/).
