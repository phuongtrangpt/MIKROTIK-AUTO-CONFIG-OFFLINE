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
4. Tự dò router (MNDP: đúng MAC hoặc IP gateway và thời gian hoạt động ngắn hơn quãng đã chờ; hoặc đọc được device-mode đã bật qua API-SSL). Thấy lại thì bỏ mật khẩu trong bộ nhớ, yêu cầu KTV nhập lại tài khoản và mật khẩu, rồi kiểm tra lần hai. Màn này tự mở sau khi nạp LAN. Chưa thử trên router thật.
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
| 12 | Nạp theo từng bước của trình hướng dẫn, kịch bản WAN | Mỗi bước nạp xong mới sang bước sau; CHR đạt |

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

- Cổng mặc định: `ether1`, `ether2` là WAN, từ `ether3` trở đi là LAN (chi tiết ở "Nhận diện phần cứng"). Cổng WAN gửi lên phải có thật trên router.

**Không cắm dây WAN sau Bước 1:** router chưa có firewall; chỉ nối Internet sau khi đã cấu hình WAN, NAT và Firewall.

Chưa kiểm chứng trên CHR/router thật: cách xử lý mục `api-ssl` dynamic trùng tên trong `/ip service` (thử `set` từng mục và đọc lại từng mục, không dùng thuộc tính `dynamic`).

Script tổng của `core.js` tạo `bridge-LAN`, DHCP và dịch vụ từ đầu nên không chạy được trên router đã qua Bước 1; phần nạp tiếp nằm ở `setupScripts` (xem "Đợt 1" bên dưới).

### Đợt 1: Bước 2, 3, 4 qua API-SSL và PCC Bypass (GĐ 4, 5, 6 và một phần GĐ 10)

Trạng thái: test mock/unit đạt trên máy phát triển. **Chưa chạy trên CHR (kịch bản `setup` mới chờ CI) và chưa chạy trên router thật.** Chưa chạy `tests/desktop_ui.py` trên máy phát triển.

**Nơi sinh script:** `core.js` (`setupScripts`) lấy lại đúng các khối của script tổng rồi chia phần, nên WAN, PCC, NAT, Firewall, VLAN, PPPoE, QoS chỉ có một bản logic. Script tổng của bản web không đổi. Backend (`routeros/src/setup.rs`) không tin script nhận từ giao diện: chỉ cho qua lệnh trong danh sách, kiểm thứ tự accept/drop/WAN, tự đọc ra cổng bị đụng tới rồi đối chiếu với router.

- Chỉ dùng API-SSL với đúng CA đọc ở Bước 1. Qua Bước 1, ứng dụng lưu trên máy (theo dự án) IP gateway, tài khoản và CA công khai, không lưu mật khẩu. Mở lại ứng dụng: "Tìm router" → "Tiếp tục router đã qua Bước 1", đăng nhập thẳng API-SSL. Không dựa vào MAC-Telnet vì Bước 3 tắt MAC server. Máy khác hoặc mất dữ liệu ứng dụng thì chưa có đường đọc lại CA sau Bước 3.
- Điều kiện backend tự kiểm: Bước 1 xong, device-mode đủ, IP `bridge-LAN` đúng phiên, cổng có thật, cổng máy tính (ARP và bảng host của bridge) không bị đổi, cổng WAN ngoài bridge, router chưa có cấu hình của bước đó.
- Kiểm script: mỗi lệnh đúng tên, đúng tên tham số, đúng kiểu giá trị; rule filter, NAT, lệnh dịch vụ khớp nguyên dòng; không có `$` chưa escape; phải có rule chặn WAN trước lệnh bật WAN.
- Router mất điện giữa lúc import: scheduler khởi động `studio-setup-boot` xóa tệp tạm, và ghi dấu lỗi nếu dấu còn `running` (kịch bản CHR chưa thử khởi động lại).
- Nạp: mỗi phần chia tệp dưới 60 000 byte, `/file/add`, rồi `/execute` script chạy nền (dry-run mọi tệp, import, ghi dấu, xóa tệp). Xong từng phần thì mở phiên API-SSL mới. Lỗi thì xóa tệp; nút "Xóa tệp tạm" cho trường hợp đóng ứng dụng giữa chừng.
- Dấu tiến trình: `comment` của `/system script` tên `studio-step3`, `studio-step4`. Dừng giữa chừng thì chỉ làm tiếp được với đúng cấu hình cũ (so mã băm).
- Qua Bước 3 khi mỗi WAN có route chính đang hoạt động và ping được `8.8.8.8`. `/ping` của RouterOS 7.21.5 không nhận `routing-table` (CHR đã từ chối), nên với nhiều WAN ứng dụng lấy giao diện ra từ `immediate-gw`, IP của giao diện đó, thêm tạm rule `/routing rule` (`src-address` IP đó, `dst-address=8.8.8.8/32`, `lookup-only-in-table`, comment `studio-wan-check`), chờ 2 giây, ping 4 gói với `src-address` và chỉ đạt khi nhận ít nhất 2 (CHR cho thấy gói đầu vẫn đi đường cũ), rồi luôn gỡ rule. Một WAN ping thường.
- PCC Bypass: nhập ở màn hình Bước 3 (lưu trong dự án), áp dụng cùng Bước 3. Rule theo nguồn đứng trước rule theo đích. **Chưa** thêm, sửa, xóa bypass sau khi đã cài (thuộc trung tâm quản trị). Script tổng không sinh bypass.
- WinBox TCP 8291 vẫn mở từ mọi nguồn, kể cả WAN.

Chưa kiểm chứng (cần CHR hoặc router thật):

- Qua API: `/system/device-mode/update` (phản hồi khi chờ xác nhận, khi hết lượt; chưa làm đường dự phòng MAC-Telnet), `/execute`, `/file/add` với `contents` gần 60 KB, thuộc tính `size` của `/file`.
- Tên thuộc tính `on-interface` của `/interface/bridge/host`; `/routing/rule/add` và `/ping` với `src-address` qua API (CHR `setup` kiểm qua console, đích là gateway của WAN thay cho `8.8.8.8`); `active`, `routing-table`, `immediate-gw` của `/ip/route`, nhất là dạng `immediate-gw` của PPPoE.
- `/import ... dry-run` và lỗi import có kích hoạt `on-error` hay không (kịch bản CHR `setup` kiểm).

### Đã làm cho Bước 5 (WireGuard, NetWatch)

Hai mục tùy chọn, độc lập, chỉ mở sau khi Bước 3 đã ping được Internet. Chưa thử trên CHR. NetWatch đã chạy thật trên router và máy chủ (22/12/2026); WireGuard mới cấu hình trên router, chưa bắt tay từ máy khách.

WireGuard (`routeros/src/setup_vpn.rs`):

- Cấu hình thẳng qua API-SSL, không sinh script. Khóa máy tính lưu DPAPI trước khi đổi router; lỗi giữa chừng thì gỡ các mục vừa thêm bằng phiên mới, đọc lại để xác nhận đã gỡ, trả `address=` của api-ssl và `ddns-enabled`.
- Hai rule `accept` (UDP WireGuard; API-SSL từ IP client) đặt trước rule `drop` đầu tiên của `input`.
- api-ssl **thêm** IP client vào `address=`, không thay, nên LAN vẫn vào được. Luồng VPN cũ (`project_vpn.rs`, sao chép script) cũng đã sửa như vậy; nếu trước đó api-ssl mở cho mọi nguồn thì thu về ba dải riêng.
- Endpoint: ô nhập tay, hoặc tên DNS MikroTik Cloud. Cảnh báo NAT/CGNAT theo `warning`, `public-address` và địa chỉ 100.64.0.0/10 trên WAN.
- Chưa có nút gỡ WireGuard khỏi router.

NetWatch (`netwatch.rs`, `setup_netwatch.rs`):

- HTTPS tối thiểu trên `native-tls`, xác minh chứng chỉ bằng kho CA của Windows; thêm thư viện `serde_json`. Mật khẩu, cookie, khóa không lưu, không log.
- Kiểm router (RouterOS 7.17+, device-mode, NTP `synchronized`, script `netwatch-collect` không lạ, danh sách WAN) trước khi xin khóa. 409 thì hỏi rồi mới gọi lại với `replace=true`.
- RouterOS từ 7.19 bật `builtin-trust-anchors`. Với 7.17–7.18, ô CA để trống thì ứng dụng nạp gói nhúng `routeros/src/netwatch_roots.pem` (ISRG Root X1 và X2 của Let's Encrypt, xuất từ kho tin cậy Windows); người dùng nhập CA riêng thì dùng CA đó. Đã đạt trên hAP ac lite 7.17.2 (22/12/2026): nhập gói nhúng và router gửi dữ liệu qua `check-certificate=yes`. **Chưa kiểm chứng:** nhập lại khi CA đã có.
- Trước khi đổi router, tạo dự án hay xin khóa, ứng dụng đọc `vX.Y.Z` ở trang công khai `GET /login`; khác bản hỗ trợ (`SUPPORTED_VERSION`, 1.0.33) thì dừng. Không đọc được thì đi tiếp (kiểm khuôn bộ cài vẫn bảo vệ). Chưa chạy thử đoạn đọc này với máy chủ thật.
- Bộ cài được đẩy thành tệp riêng `studio-setup-netwatch.rsc` (tiền tố để được dọn cùng tệp tạm), dry-run, import nền, rồi xóa; chờ `lastSeen` mới hơn lần trước.
- **Mô hình tin cậy:** bộ cài phải trùng từng byte với khuôn bản 1.0.33 (`routeros/src/netwatch_installer_*.rsc`, sinh từ `lib/routeros.ts`); chỉ khóa 64 ký tự hex và mã dự án được khác. Ngày 22/12/2026: máy chủ đang chạy đúng 1.0.33 (theo trang `/login`) và hai khuôn trùng từng byte với bộ sinh ở nhánh chính của kho. Bộ cài thật máy chủ trả đã qua kiểm khuôn. Máy chủ chạy dạng add-on Home Assistant: tuỳ chọn `ingest_url` phải dùng đúng tên miền `mang.vietphuong.io.vn`, địa chỉ nội bộ thì ứng dụng từ chối. Giới hạn: máy chủ đổi bất kỳ ký tự nào thì phải cập nhật khuôn. Bộ thu thập vẫn đọc, gửi cấu hình mạng và ping địa chỉ máy chủ yêu cầu.
- Thứ tự: kiểm router, đăng nhập và đọc dự án, rồi mới đổi router; xin khóa trước khi ghi danh sách WAN.

Chưa kiểm chứng:

- Qua API: `place-before`, `/interface/wireguard` `private-key`, `/ip/service/set address` khi phiên API-SSL đang mở, thuộc tính `dns-name`, `public-address`, `warning` của `/ip/cloud`, `status` của NTP client, `/certificate/settings/set builtin-trust-anchors`, `/certificate/import` cho CA.
- Máy chủ thật: header `Origin` và `Sec-Fetch-Site` qua proxy, định dạng cookie, phản hồi chunked.
- Cú pháp mới của scheduler khởi động (chỉ ghi lỗi khi dấu còn `running`) và lệnh api-ssl trong script VPN cũ cần chạy CHR.

### Chạy thử trên router thật (22/12/2026)

Thiết bị: hAP ac lite (RB952Ui-5ac2nD), RouterOS 7.17.2, máy tính cắm `ether3`, WAN PPPoE trên `ether1` (PPPoE Server là một router MikroTik khác). Chạy bằng trình gọi thẳng thư viện `studio-routeros`, **không qua giao diện desktop**.

- Đạt: MNDP, đăng nhập MAC-Telnet, Bước 1 (LAN, DHCP, `api-ssl`), Bước 3 (firewall, NAT, PPPoE, ping qua WAN), WireGuard cấu hình trên router (flash trống khoảng 3,4 MB).
- Bước 2 không chạy: router đã có sẵn `fetch` và `scheduler` (mode `advanced`), nên `device-mode/update` và xác nhận vật lý vẫn chưa kiểm chứng.
- Chưa thử: Bước 4 (VLAN, PPPoE Server, QoS), bắt tay WireGuard từ máy khách. NetWatch chạy đạt ở lượt sau, sau khi router được reset và cài lại Bước 1, 3; máy chủ báo nhận dữ liệu và `lastSeen` tiếp tục tăng.
- Lỗi tìm thấy và đã sửa: lần đăng nhập terminal đầu sau reset, router hỏi xem giấy phép `[Y/n]` và ứng dụng nhầm thành yêu cầu đổi mật khẩu.

### Thử qua giao diện và phần còn tồn (22/12/2026)

- Đạt trên hAP ac lite qua giao diện: tìm router, tiếp tục router đã qua Bước 1, Bước 3 với hai WAN PPPoE (ứng dụng báo ping được Internet trên mọi WAN).
- Đã sửa: trạng thái từng bước dễ đọc hơn, có dòng "Việc tiếp theo", giải thích khi Bước 4 không có gì để cài, bỏ câu hỏi sao chép lệnh ở bản desktop.
- Đã sửa (29/12/2026): chọn model "Tùy chỉnh" trước khi nhập danh sách cổng thì cổng WAN bị bỏ trống dù ô chọn vẫn hiện `ether1`.
- Đã sửa (29/12/2026): đổi gateway LAN thì dòng gợi ý dải DHCP chưa cập nhật (chỉ sai phần hiển thị, dải nạp vào router vẫn tính theo gateway mới).
- Chưa kiểm chứng: Bước 4, bắt tay WireGuard từ máy khách, chuyển đường khi rút một WAN, cài NetWatch lại lên router đã có CA.

### Nhận diện phần cứng

Trạng thái: test mock/unit đạt với dữ liệu giả cho hAP lite, RB951, RB750Gr3, E50UG, L009, hAP ac2/ax2/ax3, RB4011, RB5009, CCR2004. **Chưa đọc trên router thật hay CHR.**

- `routeros/src/hardware.rs` là nơi duy nhất phân loại. Đọc qua MAC-Telnet (`precheck`) và API-SSL (`setup`): board, kiến trúc, RAM và flash (trống/tổng), cổng Ethernet (tên hiện tại và `default-name` để biết đồng/SFP/SFP+/SFP28/QSFP/combo), gói Wi-Fi (`wireless` hoặc `wifi`), chip switch. Không quyết định theo bảng model; danh sách model trong `core.js` chỉ để gợi ý cho bản web.
- Chia cổng (`lan-setup.js`, `splitPorts`): `ether1`, `ether2` là WAN, từ `ether3` là LAN, SFP chưa gán (người dùng tự đánh dấu). Router dưới 3 cổng đồng (CCR2004-1G-12S+2XS): cổng máy tính giữ LAN, WAN đề xuất sang SFP+ đầu tiên, phần còn lại vào LAN; người dùng phải xem lại cổng SFP nào đang nối Internet. Đổi dự án sang cổng đọc từ router chỉ khi người dùng bấm và xác nhận. Cổng đang cắm luôn là LAN; không còn cổng LAN thì không cài được.
- Hardware Offload: cổng bridge mặc định `hw=yes` nên không thêm lệnh nào; script không đặt `hw=no`, không tạo fasttrack (không xung đột PCC/Queue), không bật L3HW. Theo [Bridging and Switching](https://manual.mikrotik.com/docs/bridging-and-switching/), `vlan-filtering` chỉ giữ offload trên RTL8367, MT7621, MT7531, EN7523, 88E6393X, 88E6191X, 88E6190, QCA8386 và Marvell Prestera; chip khác thì app cảnh báo, chip không có trong danh sách thì báo chưa xác định.
- Flash/RAM: trước mỗi tệp tải lên phải còn flash trống từ kích thước tệp + 512 KB và RAM trống từ 2 lần kích thước + 4 MB (ngưỡng do app chọn), không đọc được thì không tải. Bước 1 từ chối nếu đã dưới ngưỡng. Máy RAM từ 64 MB hoặc CPU smips/mipsbe được cảnh báo về PCC nhiều WAN, PPPoE trên 50 tài khoản, Queue. Log giữ mặc định (bộ nhớ). App không xóa, cài hay gỡ gói và không cấu hình Wi-Fi.

Chưa kiểm chứng:

- Chuỗi `type` thật của `/interface/ethernet/switch` trên từng dòng (đặc biệt E50UG, L009, hAP ax2/ax3, hAP ac2); lệnh này trên CHR và CCR2004 không có chip switch.
- `type` `wlan`/`wifi` trong `/interface`; `free-memory`, `free-hdd-space` trả về theo byte qua API và console (tài liệu không ghi đơn vị).
- Tên cổng mặc định của L009 (`sfp1`) và CCR2004 trong dữ liệu test; với máy có thư mục `flash/`, tệp ở gốc nằm trong RAM nên ngưỡng flash có thể chặt hơn cần thiết.

### Giai đoạn 12: Nạp theo từng bước và kịch bản WAN

Yêu cầu của người dùng (29/12/2026): mỗi bước của trình hướng dẫn có nút nạp thẳng vào router, xong bước nào sang bước đó, không phải sao chép lệnh vào WinBox; phần WAN có sẵn nhiều kịch bản (2 PPPoE, PPPoE + DHCP, 2 DHCP, 3–4 đường).

**Thứ tự ở bản desktop** (bản web giữ nguyên 8 bước và cách sao chép lệnh):

| Trang | Nạp | Dấu trên router |
|---|---|---|
| 01 Mạng LAN & DHCP | Bước 1 qua MAC-Telnet, nút "Nạp LAN vào router" ngay trên trang, rồi device-mode nếu cần | `studio-lan:done` |
| 02 Thiết bị & bảo mật | hệ thống, firewall, NAT | `studio-step31` |
| 03 WAN | WAN, PCC/Failover, Bypass; sau đó tự ping từng WAN | `studio-step32` |
| 04 VLAN | VLAN, rồi `vlan-filtering=yes` | `studio-step41` |
| 05 PPPoE Server | PPPoE Server | `studio-step42` |
| 06 PCQ | Queue | `studio-step43` |
| 07 Hoàn tất | WireGuard, NetWatch, xuất tệp | `studio-step5` (NetWatch) |

LAN phải đứng trước vì API-SSL cần nó; firewall nằm ở trang 02 nên luôn có trước WAN. Trang "PCC, NAT & Firewall" không còn ở desktop: PCC đi cùng WAN, phần còn lại đi cùng trang 02.

**Kết nối trước, nhập sau** (yêu cầu bổ sung 29/12/2026, chỉ bản desktop): chưa có phiên với router thì không vào được trang nào.

- "Bắt đầu", mở dự án đã lưu và mở mẫu JSON đều mở màn "Kết nối router" ba chặng: **1 Chuẩn bị** (reset No Default Configuration, đặt mật khẩu, cắm dây vào cổng LAN) → **2 Dò router** → **3 Đăng nhập**.
- Dò ngay khi mở và lặp 3 giây sau mỗi lượt, không chồng lượt, dừng khi đóng. Chỉ chuyển chặng sau khi KTV bấm "Đã reset và đặt mật khẩu, dò router", vì router chưa reset cũng bị dò thấy. Đúng một router kết nối được thì tự sang đăng nhập; nhiều router thì chọn tay. Rút dây lúc đang đăng nhập thì báo và dò tiếp, không xóa chữ đang gõ.
- Đăng nhập router trống: giữ phiên MAC-Telnet trong bộ nhớ, đưa cổng thật vào dự án (dự án đã sửa thì hỏi trước), mở trang LAN. Phiên này hết khi ngắt kết nối, đổi dự án, hoặc đã có phiên API-SSL.
- Trang LAN là nơi duy nhất nhập thông số Bước 1. Tiến trình, Thử lại, Hủy chờ và lệnh reset hiện ở khung cuối trang.
- Router đã cài Bước 1: xác minh API-SSL rồi sang trang kế tiếp. "Router đã cài LAN trước đó" đăng nhập thẳng API-SSL bằng CA đã lưu.
- Mất phiên giữa chừng: ở lại trang, giữ dữ liệu, có nút "Kết nối lại router". Không có lối bỏ qua để nhập khi chưa có router.

**Sinh lệnh** (`core.js`, `stageScripts(s, stage)`): lấy lại các khối của `createStageScripts`, không viết lại lệnh nào.

- 31 không phụ thuộc WAN: người dùng chưa nhập WAN vẫn nạp được.
- 32 gồm cả `AUTO-LOCAL` của WAN IP tĩnh. 41, 42 chỉ gồm `address-list` của riêng mình. Lỗi ở mô-đun chưa tới lượt không được chặn mô-đun đang nạp.
- `setupScripts(s, 3|4)` và mẫu `tests/setup/step3.rsc`, `step4.rsc` không đổi.

**Backend** (`setup.rs`, `setup_guard.rs`): cùng máy trạng thái, mỗi mô-đun là một `step` riêng có dấu và mã băm riêng.

- Mỗi mô-đun chỉ nhận đúng nhóm lệnh của nó. 31 bắt buộc đủ API-SSL accept, drop input, drop forward và không có lệnh WAN.
- 32: dấu 31 đã xong **và** đọc lại firewall thật trên router: API-SSL accept đứng trước "Drop all other input", "Bootstrap block WAN management" và "Default deny forward" còn đủ, không bị tắt. Thiếu thì không bật WAN.
- Rule đang bật đứng trước rule chặn cuối của `input` và `forward` phải khớp đúng mọi điều kiện của rule ứng dụng sinh (không chỉ comment). Rule lạ hoặc bị sửa thì từ chối và báo số thứ tự rule.
- Mỗi WAN được cấu hình phải có dòng `list=WAN` tương ứng trong script.
- Có bước bất kỳ đang `running` (kể cả NetWatch) thì không nạp, không cài WireGuard/NetWatch và không dọn tệp tạm, vì các bước dùng chung tên tệp. Dấu bị kẹt: khởi động lại router (tự dọn tệp, ghi dấu lỗi), hoặc "Xóa tệp tạm" với xác nhận riêng; nút này chỉ xóa tệp, không sửa dấu.
- 41, 42 không được dùng cổng vật lý đang là WAN trên router. Dải VLAN chồng dải PPPoE Server của dự án thì chặn ở cả hai trang.
- 41, 42, 43: Internet đã được xác nhận (dấu 32 hoặc dấu 3 cũ là `verified`), độc lập với nhau. 42 dùng VLAN thì VLAN đó phải có thật trên router.
- Không trộn với cách cũ: đã có dấu 3 thì từ chối 31, 32; đã có dấu 31 hoặc 32 thì từ chối 3; tương tự với 4 và 41, 42, 43.
- `setup_verify`, WireGuard, NetWatch chấp nhận cả dấu 32 lẫn dấu 3.
- `RouterState` thêm `stages: {system, wan, vlan, ppp, qos}`.

**Giao diện:**

- Cuối mỗi trang có khung nạp: trạng thái kết nối, trạng thái mô-đun, một nút chính, "Xem lệnh sẽ nạp" (che mật khẩu). Nạp xong thì tự sang bước sau; WAN chỉ sang khi mọi đường ping được, có thử lại vì PPPoE quay số mất vài giây.
- Phiên API-SSL giữ trong bộ nhớ khi đóng hộp thoại để nạp tiếp ở các trang; có nút "Ngắt kết nối"; đổi dự án thì xóa phiên. Không lưu mật khẩu.
- Nạp gộp Bước 3, 4 cũ thu vào mục "Nạp gộp một lượt" trong hộp thoại.
- Kịch bản WAN: chọn một dòng thì đặt số đường và kiểu từng đường, giữ lại thông tin đã nhập; bớt đường đang có dữ liệu thì hỏi trước. Dùng cho cả bản web. Vẫn tối đa 4 WAN.
- Cảnh báo khi có WAN DHCP: dải mạng của modem phải khác LAN của router và khác WAN IP tĩnh. Các modem DHCP trùng gateway, trùng dải với nhau thì được hỗ trợ.

**Nhiều WAN DHCP trùng gateway** (ví dụ hai modem đều 192.168.1.1; cả bản web và desktop):

- Từ 2 WAN trở lên, WAN DHCP không có IP giám sát dùng `add-default-route=no`. Script của DHCP Client tạo route mặc định `gateway=<gateway>%<cổng>` cho `main` và mọi `rt_WAN<n>`, distance đường chính là 1, các đường dự phòng đánh số liền nhau từ 2, comment `AUTO dhcp WAN<n> <bảng>`. Mất lease thì chỉ gỡ route của WAN đó. Một WAN DHCP giữ route động; WAN có IP giám sát vốn đã gắn cổng.
- `setup_guard.rs` dựng lại nguyên văn script để so, không nhận biến thể nào khác.
- `setup_verify` kiểm lần lượt từng WAN nên hai WAN cùng IP vẫn đúng. IP của WAN nằm trong dải `bridge-LAN` thì báo đổi dải LAN hoặc dải modem.
- CHR `--mode samegw`: hai mạng ảo cùng gateway và cùng IP cấp; bắt buộc route `%cổng` ở từng bảng `active` (có báo cáo chưa xác nhận là bị inactive ở 7.23.2; CI đang dùng 7.21.5).

**Giới hạn:** mô-đun đã nạp thì không nạp đè; muốn đổi phải sửa trong WinBox hoặc reset và làm lại.

## Thiết bị thử nghiệm

- Router chính: RB5009. Dòng phổ thông: hEX E50UG, RB951. Tất cả chạy RouterOS v7 (Bước 1 yêu cầu từ 7.17).
- RB951 (`RB951Ui-2HnD`, `RB951Ui-2nD`) đã có trong danh sách model của `core.js`.

## Còn chờ

- Phiên bản RouterOS cụ thể trên từng router thử (cần cho Giai đoạn 1).
- Thư viện tham khảo MAC-Telnet chưa kiểm tra chất lượng và giấy phép: [mitik](https://github.com/apatrushev/mitik), [kamilakis/mactelnet](https://github.com/kamilakis/mactelnet), [MAC-Telnet](https://github.com/haakonnessjoen/MAC-Telnet/).
