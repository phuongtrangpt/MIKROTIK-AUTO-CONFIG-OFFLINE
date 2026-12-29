'use strict';

window.MTDesktop = {
  start({projectSnapshot, loadProject, toast, download, copyScript, state, setWireGuard, setLan, setBypass, setPorts, setRouter, redact, currentPage, leavePage, openPage}) {
    const byId = id => document.getElementById(id);
    const button = (id, label) => {
      const item = document.createElement('button');
      item.type = 'button';
      item.className = 'btn btn-outline btn-small';
      item.id = id;
      item.textContent = label;
      byId('updateCheckButton').before(item);
      return item;
    };
    const invoke = (command, args) => window.__TAURI__.core.invoke(command, args);
    const theme = button('desktopTheme', 'Nền tối');
    function setTheme(dark) {
      document.documentElement.dataset.theme = dark ? 'dark' : 'light';
      theme.textContent = dark ? 'Nền sáng' : 'Nền tối';
    }
    setTheme((localStorage.getItem('studio-theme') || (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light')) === 'dark');
    theme.addEventListener('click', () => {
      const dark = document.documentElement.dataset.theme !== 'dark';
      setTheme(dark);
      localStorage.setItem('studio-theme', dark ? 'dark' : 'light');
    });
    document.querySelector('.offline-box').textContent = 'Nạp qua dây mạng khi anh xác nhận · Xuất tệp offline';

    const dialog = document.createElement('dialog');
    dialog.className = 'studio-dialog';
    dialog.innerHTML = `
      <form method="dialog" class="studio-close"><button class="btn btn-outline btn-small">Đóng</button></form>
      <section id="studioProjects" hidden>
        <h2>Dự án khách hàng</h2>
        <div class="field"><label for="studioProjectName">Tên dự án</label><input id="studioProjectName" maxlength="80"></div>
        <div class="btn-row"><button class="btn btn-primary" id="studioProjectSave">Lưu cấu hình hiện tại</button></div>
        <ul id="studioProjectList"></ul>
      </section>
      <section id="studioDiscovery" hidden>
        <h2>Kết nối router</h2>
        <ol class="phase-bar" aria-label="Các chặng kết nối"><li id="studioPhaseTab1">1 Chuẩn bị</li><li id="studioPhaseTab2">2 Dò router</li><li id="studioPhaseTab3">3 Đăng nhập</li></ol>
        <div id="studioPhase1">
          <ol class="phase-steps">
            <li><b>Reset router về trạng thái trống.</b> Mở WinBox → System → Reset Configuration, đánh dấu <b>No Default Configuration</b> rồi bấm Reset; hoặc dán lệnh vào Terminal:
              <button class="btn btn-outline btn-small" id="studioPrepareCopy" type="button">Sao chép lệnh reset No Default Configuration</button>
              <p class="callout warn">Lệnh này xóa toàn bộ cấu hình: sao lưu trước nếu cần giữ. Giữ nút reset cứng chỉ đưa router về cấu hình mặc định của hãng, KHÔNG phải trạng thái trống, nên vẫn phải làm bước này.</p></li>
            <li><b>Đặt mật khẩu cho admin.</b> Đợi router khởi động lại, mở WinBox → Neighbors, bấm vào <b>địa chỉ MAC</b> để đăng nhập, rồi vào System → Password. Một số máy có sẵn mật khẩu in trên tem.</li>
            <li><b>Cắm dây mạng từ máy tính vào cổng LAN của router.</b> Nên dùng ether5 hoặc cổng cuối. Không cắm vào cổng sẽ làm WAN (thường là ether1, ether2) và <b>chưa cắm dây Internet</b>. Không cần đóng WinBox.</li>
          </ol>
          <p id="studioPrepareStatus" class="hint" role="status"></p>
          <div class="phase-actions"><button class="btn btn-primary" id="studioPrepared" type="button">Đã reset và đặt mật khẩu, dò router</button></div>
        </div>
        <div id="studioPhase2" hidden>
          <h3 id="studioScanTitle" tabindex="-1">Đang dò router qua dây mạng</h3>
          <p id="studioScanStatus" class="callout" role="status"></p>
          <p id="studioScanAdapters" class="hint"></p>
          <ul id="studioFoundList"></ul>
          <p class="hint">Ứng dụng tự dò lại mỗi 3 giây; router chưa có IP vẫn được tìm thấy. Nếu Windows Tường lửa hỏi, cho phép cả mạng Công cộng vì cáp cắm thẳng thường bị xếp vào loại này.</p>
          <button class="btn btn-outline" id="studioScanBack" type="button">← Xem lại phần chuẩn bị</button>
        </div>
        <div id="studioFound" hidden>
          <h3 id="studioFoundTitle"></h3>
          <p id="studioFoundInfo" class="hint"></p>
          <ul id="studioFoundWarnings"></ul>
          <p id="studioLostStatus" class="stage-note" role="status"></p>
          <form id="studioFoundForm">
            <div class="studio-grid">
              <div class="field"><label for="studioFoundUser">Tài khoản RouterOS</label><input id="studioFoundUser" required maxlength="64" value="admin" autocomplete="off"></div>
              <div class="field"><label for="studioFoundPassword">Mật khẩu RouterOS</label><input id="studioFoundPassword" type="password" maxlength="128" autocomplete="off"></div>
            </div>
            <p class="hint">Để trống nếu router chưa có mật khẩu, nhưng nên đặt mật khẩu trước khi cài. Đăng nhập chỉ đọc, chưa đổi gì trên router. Phiên MAC-Telnet không được mã hóa: chỉ dùng khi máy tính cắm thẳng vào router.</p>
            <div class="btn-row">
              <button class="btn btn-primary" type="submit" id="studioPrecheck">Đăng nhập</button>
              <button class="btn btn-outline" id="studioFoundBack" type="button">← Dò router khác</button>
            </div>
          </form>
          <p id="studioProbeStatus" class="hint" role="status"></p>
          <p id="studioPrecheckStatus" class="stage-note" role="status"></p>
          <ul id="studioPrecheckResult"></ul>
          <div id="studioReset" hidden>
            <p class="hint">Sao lưu nếu cần giữ cấu hình cũ, rồi chạy lệnh sau trong Terminal của WinBox. Lệnh xóa toàn bộ cấu hình và khởi động lại router.</p>
            <div class="btn-row">
              <button class="btn btn-outline" id="studioResetCopy" type="button">Sao chép lệnh reset No Default Configuration</button>
              <button class="btn btn-primary" id="studioResetBack" type="button">Về bước chuẩn bị</button>
            </div>
          </div>
        </div>
        <details id="studioResumeBox" hidden><summary>Router đã cài LAN trước đó</summary>
        <form id="studioResume">
          <p class="hint">Đăng nhập thẳng API-SSL bằng chứng chỉ CA đã lưu trên máy này. Mở đúng dự án của router trước. Mật khẩu không được lưu.</p>
          <div class="studio-grid">
            <div class="field"><label for="studioResumeRouter">Router đã lưu</label><select id="studioResumeRouter"></select></div>
            <div class="field"><label for="studioResumeUser">Tài khoản</label><input id="studioResumeUser" required maxlength="64" autocomplete="off"></div>
            <div class="field"><label for="studioResumePassword">Mật khẩu</label><input id="studioResumePassword" type="password" maxlength="128" autocomplete="off"></div>
          </div>
          <button class="btn btn-primary" id="studioResumeSubmit" type="submit">Đăng nhập và làm tiếp</button>
          <p id="studioResumeStatus" class="stage-note" role="status"></p>
        </form>
        </details>
      </section>
      <section id="studioMode" hidden>
        <h2>Bước 2: Bật device-mode</h2>
        <ol class="phase-bar" aria-label="Các chặng bật device-mode"><li id="studioModeTab1">1 Chuẩn bị</li><li id="studioModeTab2">2 Bấm nút trên router</li><li id="studioModeTab3">3 Đăng nhập lại</li></ol>
        <p id="studioModeStatus" class="callout" role="status"></p>
        <div id="studioModePhase1">
          <p>RouterOS chỉ cho bật fetch và scheduler khi có người bấm nút ngay trên router. Hãy đến cạnh router trước khi gửi lệnh.</p>
          <ol class="phase-steps">
            <li>Tìm nút <b>RESET</b> hoặc <b>MODE</b> trên thân router. Nút RESET thường lõm vào, cần que nhỏ để bấm.</li>
            <li>Giữ nguyên dây mạng và dây nguồn, để router khởi động lại một lần (khoảng 1–2 phút).</li>
          </ol>
          <div class="phase-actions"><button class="btn btn-primary" id="studioModeStart" type="button">Tôi đang ở cạnh router, gửi lệnh</button></div>
        </div>
        <div id="studioModePhase2" hidden>
          <div class="mode-press"><span class="mode-button" aria-hidden="true"></span><div>
            <h3 id="studioModeTitle" tabindex="-1">Bấm rồi thả nhanh nút RESET hoặc MODE trên router</h3>
            <p>Bấm một lần, <b>không giữ nút</b>. Router sẽ tự khởi động lại.</p>
            <p id="studioModeLeft" class="mode-left"></p>
          </div></div>
          <p class="hint">Không bấm được nút: rút dây nguồn rồi cắm lại, không giữ nút RESET khi cắm nguồn. Đừng khởi động lại bằng lệnh hay WinBox vì yêu cầu sẽ bị hủy.</p>
        </div>
        <form id="studioModeForm" hidden>
          <p>Nhập lại tài khoản và mật khẩu router để tiếp tục cấu hình.</p>
          <div class="studio-grid">
            <div class="field"><label for="studioModeUser">Tài khoản RouterOS</label><input id="studioModeUser" required maxlength="64" autocomplete="off"></div>
            <div class="field"><label for="studioModePassword">Mật khẩu RouterOS</label><input id="studioModePassword" type="password" maxlength="128" autocomplete="off"></div>
          </div>
          <div class="btn-row"><button class="btn btn-primary" id="studioModeLogin" type="submit">Đăng nhập và tiếp tục</button></div>
        </form>
      </section>
      <section id="studioSetup" hidden>
        <h2>Nạp cấu hình lên router</h2>
        <p id="studioSetupStatus" role="status"></p>
        <p class="callout" id="studioSetupNext" hidden></p>
        <ul id="studioSetupState"></ul>
        <details id="studioSetupDetails" hidden><summary>Phần cứng và lưu ý</summary><ul id="studioSetupHardware"></ul></details>
        <div class="btn-row">
          <button class="btn btn-primary btn-small" id="studioSetupWizard" type="button">Về trình hướng dẫn</button>
          <button class="btn btn-outline btn-small" id="studioSetupRefresh" type="button">Đọc lại trạng thái</button>
          <button class="btn btn-outline btn-small" id="studioSetupCleanup" type="button">Xóa tệp tạm trên router</button>
          <button class="btn btn-outline btn-small" id="studioLanOpen" type="button">Mở quản trị qua API-SSL</button>
        </div>
        <h3>Bước 2: device-mode</h3>
        <p class="hint">Bật fetch và scheduler. RouterOS bắt buộc bấm nút trên router để xác nhận, rồi khởi động lại.</p>
        <button class="btn btn-primary" id="studioDeviceMode" type="button" disabled>Bật device-mode</button>
        <details id="studioSetupBulk"><summary>Nạp gộp một lượt (Bước 3 và 4)</summary>
        <p class="hint">Cách thay thế cho việc nạp từng trang. Một router chỉ dùng một trong hai cách.</p>
        <h3>Bước 3: Hệ thống, WAN, NAT và Firewall</h3>
        <p class="hint">Dùng cấu hình WAN, DNS, NTP của dự án đang mở. Vẫn mở WinBox TCP 8291 từ mọi nguồn, kể cả WAN. Sau khi cài mới cắm dây Internet nếu chưa cắm.</p>
        <div class="field"><label for="studioBypass">PCC Bypass (tùy chọn): mỗi dòng gồm IP hoặc CIDR, khoảng trắng, số WAN ưu tiên</label><textarea id="studioBypass" rows="3" maxlength="8000" spellcheck="false" placeholder="192.168.10.50 2"></textarea></div>
        <button class="btn btn-primary" id="studioStep3" type="button" disabled>Cài WAN và Firewall</button>
        <h3>Bước 4: VLAN, PPPoE Server, QoS</h3>
        <p class="hint">Theo cấu hình của dự án đang mở. vlan-filtering bật sau cùng; cổng đang cắm máy tính phải giữ LAN untagged.</p>
        <button class="btn btn-primary" id="studioStep4" type="button" disabled>Cài VLAN, PPPoE, QoS</button>
        <p class="callout" id="studioStep4Empty" hidden>Không cần làm bước này: dự án chưa bật VLAN, PPPoE Server hay QoS. Muốn dùng thì đóng hộp thoại, bật ở mục 04, 05 hoặc 06 bên trái rồi mở lại.</p>
        </details>
        <h3>Kiểm tra Internet</h3>
        <button class="btn btn-outline" id="studioVerifyWan" type="button" disabled>Kiểm tra Internet từng WAN</button>
        <h3>Bước 5a: WireGuard quản trị từ xa (tùy chọn)</h3>
        <p class="hint">Khóa được tạo trên máy này và mã hóa bằng Windows. API-SSL vẫn vào được từ LAN, chỉ thêm IP của máy này trong VPN. Để trống endpoint thì dùng tên DNS MikroTik Cloud. Thử kết nối từ một mạng khác.</p>
        <div class="studio-grid">
          <div class="field"><label for="studioVpnEndpoint">IP công cộng hoặc tên DNS (tùy chọn)</label><input id="studioVpnEndpoint" maxlength="253" spellcheck="false" autocomplete="off"></div>
          <div class="field"><label for="studioVpnListen">Cổng UDP</label><input id="studioVpnListen" type="number" min="1" max="65535" value="51820"></div>
          <div class="field"><label for="studioVpnRouterIp">IP router trong đường hầm (/30)</label><input id="studioVpnRouterIp" maxlength="15" spellcheck="false"></div>
        </div>
        <div class="btn-row">
          <button class="btn btn-primary" id="studioSetupVpn" type="button" disabled>Bật WireGuard</button>
          <button class="btn btn-outline" id="studioSetupVpnOpen" type="button" hidden>Kiểm tra kết nối qua VPN</button>
        </div>
        <h3>Bước 5b: NetWatch (tùy chọn)</h3>
        <p class="hint">Máy chủ mang.vietphuong.io.vn. Mật khẩu NetWatch và khóa cài đặt không được lưu. Bộ cài là script do máy chủ gửi về: ứng dụng chỉ nhận đúng khuôn đã biết và script chạy với quyền chỉ đọc, nhưng nó gửi thông tin cấu hình mạng của router lên máy chủ.</p>
        <div class="studio-grid">
          <div class="field"><label for="studioNwUser">Tài khoản NetWatch</label><input id="studioNwUser" maxlength="32" autocomplete="off"></div>
          <div class="field"><label for="studioNwPassword">Mật khẩu NetWatch</label><input id="studioNwPassword" type="password" maxlength="256" autocomplete="off"></div>
          <div class="field"><label for="studioNwProject">Dự án NetWatch</label><select id="studioNwProject"></select></div>
          <div class="field"><label for="studioNwName">Tên dự án mới</label><input id="studioNwName" maxlength="70"></div>
          <div class="field"><label for="studioNwModel">Dòng thiết bị</label><select id="studioNwModel"></select></div>
          <div class="field"><label for="studioNwMode">Loại dự án</label><select id="studioNwMode"><option value="infrastructure">Hạ tầng</option><option value="pppoe">PPPoE</option></select></div>
        </div>
        <div class="field" id="studioNwCaField" hidden><label for="studioNwCa">CA của máy chủ NetWatch (PEM), tùy chọn cho RouterOS dưới 7.19. Để trống thì ứng dụng tự dùng CA gốc Let\'s Encrypt (ISRG)</label><textarea id="studioNwCa" rows="3" maxlength="32768" spellcheck="false"></textarea></div>
        <div class="btn-row">
          <button class="btn btn-outline" id="studioNwList" type="button" disabled>Tải danh sách dự án</button>
          <button class="btn btn-primary" id="studioNwInstall" type="button" disabled>Cài NetWatch</button>
        </div>
      </section>
      <section id="studioRemote" hidden>
        <h2 id="studioRemoteTitle">Quản trị dự án</h2>
        <p id="studioRemoteStatus" role="status"></p>
        <div id="studioRemoteFinish" hidden>
          <div class="field"><label for="studioRemoteName">Tên dự án</label><input id="studioRemoteName" maxlength="80" required></div>
          <label class="checkrow"><input id="studioRemoteFetch" type="checkbox"> Chuẩn bị Fetch và Scheduler cho NetWatch</label>
          <div id="studioRemoteFetchHelp" hidden>
            <p class="hint">Dùng <code>/system/device-mode/print</code> để kiểm tra. Nếu Fetch hoặc Scheduler đang tắt, chạy lệnh khi ở cạnh router. Sau bước xác nhận vật lý, RouterOS sẽ khởi động lại. Sau đó nhập script NetWatch riêng.</p>
            <button class="btn btn-outline btn-small" id="studioRemoteFetchCopy" type="button">Sao chép lệnh cho NetWatch</button>
          </div>
          <label class="checkrow"><input id="studioRemoteEnable" type="checkbox"> Thiết lập WireGuard để quản trị từ xa</label>
        </div>
        <form id="studioRemoteSetup" hidden>
          <div class="studio-grid">
            <div class="field"><label for="studioRemoteEndpoint">DNS MikroTik Cloud hoặc IP WAN</label><input id="studioRemoteEndpoint" required maxlength="254" placeholder="router.sn.mynetname.net"><button class="btn btn-outline btn-small" id="studioRemoteCloudCopy" type="button">Sao chép lệnh xem DNS Cloud</button></div>
            <div class="field"><label for="studioRemotePort">Cổng UDP WireGuard</label><input id="studioRemotePort" type="number" required value="51820" min="1" max="65535"></div>
            <div class="field"><label for="studioRemoteWan">Interface WAN (tùy chọn)</label><input id="studioRemoteWan" maxlength="60" placeholder="Để trống nếu router có danh sách WAN"></div>
            <div class="field"><label for="studioRemoteAddress">IP router trong đường hầm /30</label><input id="studioRemoteAddress" required></div>
          </div>
          <label class="checkrow"><input id="studioRemoteReuse" type="checkbox"> Giữ API-SSL đã cài trên router</label>
          <div id="studioRemoteReuseOptions" class="studio-grid" hidden>
            <div class="field"><label for="studioRemoteApiPort">Cổng API-SSL hiện tại</label><input id="studioRemoteApiPort" type="number" value="8729" min="1" max="65535"></div>
            <div class="field"><label for="studioRemoteTlsName">Tên trên chứng chỉ hiện tại</label><input id="studioRemoteTlsName" maxlength="254"></div>
            <div class="field"><label for="studioRemoteCa">CA PEM hiện tại (nếu dùng CA nội bộ)</label><textarea id="studioRemoteCa" maxlength="32768" rows="2"></textarea></div>
          </div>
          <p class="hint">Với router mới, áp dụng cấu hình Internet và firewall trước. Với router đang chạy, dùng WinBox để áp dụng phần bổ sung VPN một lần.</p>
          <button class="btn btn-primary" type="submit">Tạo VPN và lưu dự án</button>
        </form>
        <button class="btn btn-primary" id="studioRemoteSaveOnly" type="button" hidden>Lưu dự án</button>
        <div id="studioRemoteConnectPanel" hidden>
          <p id="studioRemoteEndpointView"></p>
          <details>
            <summary>Cài VPN trên router lần đầu</summary>
            <p id="studioRemoteApplyHint" class="hint"></p>
            <button class="btn btn-outline" id="studioRemoteCopy" type="button">Sao chép lệnh cài VPN</button>
            <p class="hint">Đoạn lệnh chứa khóa của router. Dán trực tiếp vào Terminal WinBox, giữ riêng cho dự án. Đợi dòng <code>Studio VPN ready</code>.</p>
          </details>
          <form id="studioRemoteConnect">
            <div class="studio-grid">
              <div class="field"><label for="studioRemoteUser">Tài khoản RouterOS</label><input id="studioRemoteUser" required maxlength="128" autocomplete="off"></div>
              <div class="field"><label for="studioRemotePassword">Mật khẩu RouterOS</label><input id="studioRemotePassword" required type="password" maxlength="256" autocomplete="off"></div>
            </div>
            <div class="btn-row">
              <button class="btn btn-primary" type="submit">Kết nối VPN</button>
              <button class="btn btn-outline" id="studioRemoteDisconnect" type="button">Ngắt VPN</button>
            </div>
          </form>
          <p class="hint">Dùng WireGuard for Windows. Windows có thể yêu cầu quyền quản trị để bật đường hầm.</p>
        </div>
      </section>
      <section id="studioWireGuard" hidden>
        <h2>Tạo cấu hình WireGuard</h2>
        <p class="hint">Chạy script sau cấu hình cơ sở. Với Remote Access và Hub, thiết bị ngoài kết nối vào WAN 1. Cấu hình chỉ cấp quyền đến các mạng nội bộ được chọn.</p>
        <div class="studio-grid">
          <div class="field"><label for="studioVpnRole">Mô hình</label><select id="studioVpnRole"><option value="remote">Remote Access</option><option value="hub">Hub tập trung</option><option value="site">Site-to-Site / chi nhánh</option></select></div>
          <div class="field"><label for="studioVpnName">Interface</label><input id="studioVpnName" value="wg-studio"></div>
          <div class="field"><label for="studioVpnIp">IP router trong VPN</label><input id="studioVpnIp" placeholder="10.80.0.1/24"></div>
          <div class="field"><label for="studioVpnPort">Cổng UDP</label><input id="studioVpnPort" type="number" min="1" max="65535" value="51820"></div>
        </div>
        <div class="field"><label for="studioVpnNetworks">LAN/VLAN được truy cập (phân cách bằng dấu phẩy)</label><input id="studioVpnNetworks" placeholder="192.168.1.0/24"></div>
        <div id="studioVpnPeers"></div>
        <label class="checkrow"><input id="studioVpnWinbox" type="checkbox"> Cho phép WinBox từ IP đường hầm của các peer</label>
        <div class="btn-row">
          <button id="studioVpnAdd" class="btn btn-outline">Thêm peer</button>
          <button id="studioVpnRender" class="btn btn-primary">Sinh script .RSC</button>
        </div>
        <p id="studioVpnStatus" role="status"></p>
        <div class="field" id="studioVpnOutput" hidden><label for="studioVpnScript">Script RouterOS 7</label><textarea id="studioVpnScript" readonly rows="8"></textarea><button class="btn btn-outline" id="studioVpnDownload">Xuất .RSC</button></div>
      </section>
      <section id="studioRouter" hidden>
        <h2 id="studioRouterTitle">Kết nối RouterOS</h2>
        <p id="studioManagedSummary" class="hint" hidden></p>
        <button class="btn btn-outline btn-small" id="studioManagedBack" type="button" hidden>Quay lại kết nối VPN</button>
        <form id="studioRouterForm">
          <div class="studio-grid">
            <div class="field"><label for="studioHost">IP hoặc DNS MikroTik Cloud</label><input id="studioHost" required maxlength="254" placeholder="192.168.88.1 hoặc router.sn.mynetname.net" autocapitalize="none" spellcheck="false"></div>
            <div class="field"><label for="studioPort">Cổng API</label><input id="studioPort" type="number" value="8729" min="1" max="65535" required></div>
            <div class="field"><label for="studioUser">Tài khoản</label><input id="studioUser" required maxlength="128" autocomplete="off"></div>
            <div class="field"><label for="studioPassword">Mật khẩu router</label><input id="studioPassword" type="password" maxlength="256" autocomplete="off"></div>
          </div>
          <label class="checkrow"><input id="studioTls" type="checkbox" checked> Dùng API-SSL</label>
          <p id="studioPlainHint" class="hint" hidden>API thường chỉ xem được danh sách. Bật API-SSL để thêm, sửa hoặc khóa thuê bao PPPoE.</p>
          <div id="studioTlsOptions" class="studio-grid">
            <div class="field"><label for="studioTlsName">Tên trên chứng chỉ</label><input id="studioTlsName" maxlength="254" placeholder="Mặc định dùng IP hoặc DNS đã nhập"></div>
            <div class="field"><label for="studioCa">CA nội bộ dạng PEM (tùy chọn)</label><textarea id="studioCa" rows="2" maxlength="32768" spellcheck="false"></textarea><label for="studioCaFile">Hoặc chọn tệp CA công khai</label><input id="studioCaFile" type="file" accept=".crt,.cer,.pem,text/plain"></div>
          </div>
          <div class="btn-row">
            <button class="btn btn-primary" type="submit" value="info">Kiểm tra kết nối</button>
            <button class="btn btn-outline" type="submit" value="ppp">Xem thuê bao PPPoE</button>
          </div>
          <fieldset id="studioPppEditor" hidden>
            <legend>Thông tin thuê bao PPPoE</legend>
            <div class="studio-grid">
              <div class="field"><label for="studioPppName">Tên thuê bao</label><input id="studioPppName" maxlength="63"></div>
              <div class="field"><label for="studioPppProfile">Gói cước</label><select id="studioPppProfile"></select></div>
              <div class="field"><label for="studioPppPassword">Mật khẩu PPPoE</label><input id="studioPppPassword" type="password" maxlength="128" autocomplete="off"></div>
              <div class="field"><label for="studioPppComment">Ghi chú</label><input id="studioPppComment" maxlength="128"></div>
            </div>
            <label class="checkrow"><input id="studioPppDisabled" type="checkbox"> Tạm khóa thuê bao</label>
            <p class="hint">Khi chỉnh sửa, để trống mật khẩu để giữ mật khẩu cũ. Việc khóa tài khoản áp dụng cho lần quay số tiếp theo.</p>
            <button class="btn btn-primary" type="submit" value="ppp-save">Lưu thuê bao</button>
          </fieldset>
          <details id="studioBackupOptions">
            <summary>Sao lưu cấu hình vào router</summary>
            <div class="studio-grid">
              <div class="field"><label for="studioBackupName">Tên bản sao lưu</label><input id="studioBackupName" maxlength="48" placeholder="truoc-cap-nhat"></div>
              <div class="field"><label for="studioBackupPassword">Mật khẩu mã hóa bản sao lưu</label><input id="studioBackupPassword" type="password" maxlength="128" autocomplete="off" placeholder="Ít nhất 12 ký tự"></div>
            </div>
            <button class="btn btn-outline" type="submit" value="backup">Tạo bản sao lưu mã hóa</button>
          </details>
        </form>
        <details>
          <summary>Hẹn tự khôi phục trên RouterOS</summary>
          <p class="hint">Router tự khôi phục bản sao lưu mã hóa và khởi động lại khi hết thời gian. Dán lệnh chuẩn bị trong Terminal trước khi đổi cấu hình. Đợi dòng <code>Studio rollback armed</code> rồi mới thay đổi.</p>
          <div class="field"><label for="studioRollbackTime">Thời gian chờ xác nhận</label><select id="studioRollbackTime"><option value="120">2 phút</option><option value="300" selected>5 phút</option><option value="600">10 phút</option></select></div>
          <div class="btn-row">
            <button class="btn btn-outline" id="studioRollbackArm">Sao chép lệnh chuẩn bị</button>
            <button class="btn btn-outline" id="studioRollbackConfirm">Sao chép lệnh giữ cấu hình mới</button>
          </div>
          <p class="hint">Sau khi kiểm tra đường quản trị qua một phiên mới, dán lệnh giữ cấu hình mới bằng cùng tài khoản RouterOS. Dùng cơ chế này khi chỉnh cấu hình đang chạy. Các thao tác reset, khởi động lại và nâng firmware cần đường quản trị dự phòng.</p>
        </details>
        <details>
          <summary>Khôi phục từ bản sao lưu</summary>
          <ol>
            <li>Tạo bản sao lưu mã hóa trong mục trên và tải tệp từ Files trong WinBox.</li>
            <li>Kết nối từ cổng LAN quản trị. Bật Safe Mode trong WinBox hoặc nhấn Ctrl+X trong Terminal.</li>
            <li>Áp dụng từng nhóm lệnh nhỏ. Mở một phiên WinBox mới để kiểm tra đường quản trị, rồi tắt Safe Mode để giữ thay đổi.</li>
            <li>Nếu phiên Safe Mode bị rớt, RouterOS tự hoàn tác. Khi cần phục hồi toàn bộ, mở Files trên router gốc, chọn bản sao lưu và Restore. Router sẽ khởi động lại.</li>
          </ol>
        </details>
        <p id="studioRouterStatus" role="status"></p>
        <div id="studioRouterResult"></div>
      </section>`;
    document.body.append(dialog);
    const storageKey = 'studio-projects-v1';
    const projects = () => {
      try {
        const records = JSON.parse(localStorage.getItem(storageKey) || '[]');
        return Array.isArray(records) ? records.filter(item => item?.id && item.data?.meta?.project) : [];
      } catch {
        return [];
      }
    };
    const saveProjects = records => localStorage.setItem(storageKey, JSON.stringify(records));
    function show(section) {
      byId('studioProjects').hidden = section !== 'projects';
      byId('studioRouter').hidden = section !== 'router';
      byId('studioRemote').hidden = section !== 'remote';
      byId('studioWireGuard').hidden = section !== 'wireguard';
      byId('studioDiscovery').hidden = section !== 'discovery';
      byId('studioSetup').hidden = section !== 'setup';
      byId('studioMode').hidden = section !== 'mode';
      if (section !== 'discovery') {
        stopScan();
        loginRun++;
      }
      if (!dialog.open) dialog.showModal();
    }
    function projectList() {
      const list = byId('studioProjectList');
      list.replaceChildren();
      for (const record of projects()) {
        const item = document.createElement('li');
        const name = document.createElement('span');
        name.textContent = record.data.meta.project;
        const open = document.createElement('button');
        open.className = 'btn btn-outline btn-small';
        open.textContent = 'Mở';
        open.onclick = () => openRemote(record);
        const edit = document.createElement('button');
        edit.className = 'btn btn-outline btn-small';
        edit.textContent = 'Sửa cấu hình';
        edit.onclick = () => {
          if (!confirm('Mở dự án này sẽ thay nội dung đang chỉnh sửa. Tiếp tục?')) return;
          // app.js mở ngay màn kết nối router trong chính hộp thoại này.
          loadProject(record.data);
          toast('Đã mở dự án ' + record.data.meta.project);
        };
        const remove = document.createElement('button');
        remove.className = 'btn btn-outline btn-small';
        remove.textContent = 'Xóa';
        remove.onclick = async () => {
          if (!confirm('Xóa dự án ' + record.data.meta.project + '?')) return;
          try {
            if (record.remote) await invoke('vpn_disconnect', {id:record.remote.id,remove:true});
            saveProjects(projects().filter(project => project.id !== record.id));
            projectList();
          } catch (error) { toast(String(error)); }
        };
        item.append(name, open, edit, remove);
        list.append(item);
      }
    }
    button('desktopProjects', 'Dự án').onclick = () => {
      byId('studioProjectName').value = projectSnapshot().data.meta.project;
      projectList();
      show('projects');
    };
    byId('studioProjectSave').onclick = () => {
      const name = byId('studioProjectName').value.trim();
      if (!name) { toast('Nhập tên dự án.'); return; }
      const records = projects();
      const sameName = records.find(record => record.data.meta.project.toLowerCase() === name.toLowerCase());
      if (sameName && !confirm('Ghi đè cấu hình đã lưu của ' + sameName.data.meta.project + '?')) return;
      const id = sameName?.id || crypto.randomUUID();
      const snapshot = projectSnapshot();
      snapshot.data.meta.project = name;
      try {
        saveProjects([{...sameName, id, ...snapshot}, ...records.filter(record => record.id !== id)]);
        projectList();
        toast('Đã lưu dự án ' + name);
      } catch { toast('Không thể lưu dự án trên máy.'); }
    };

    let remoteRecord;
    let remoteWizard = false;
    let remoteBusy = false;
    let managed;
    let managedRecord;
    const remoteStatus = byId('studioRemoteStatus');
    const remoteForm = byId('studioRemoteConnect');
    const setupForm = byId('studioRemoteSetup');

    function saveRemoteRecord(record) {
      const existing = projects();
      saveProjects([record, ...existing.filter(item => item.id !== record.id)]);
    }

    function nextTunnelAddress() {
      const used = new Set(projects().map(record => record.remote?.routerIp));
      const [b,c] = crypto.getRandomValues(new Uint8Array(2));
      for (let i = 0; i < 16384; i++) {
        const n = ((b * 64 + (c % 64)) + i) % 16384;
        const ip = '10.241.' + Math.floor(n / 64) + '.' + (4*(n % 64)+1);
        if (!used.has(ip)) return ip;
      }
      return '';
    }

    function openRemote(record, wizard = false) {
      remoteRecord = record;
      remoteWizard = wizard;
      const remote = record.remote;
      byId('studioRemoteTitle').textContent = wizard ? 'Hoàn tất dự án' : record.data.meta.project;
      byId('studioRemoteFinish').hidden = !wizard;
      byId('studioRemoteName').value = record.data.meta.project;
      byId('studioRemoteFetch').checked = Boolean(record.netwatchFetch);
      byId('studioRemoteFetchHelp').hidden = !record.netwatchFetch;
      byId('studioRemoteEnable').checked = false;
      byId('studioRemoteSaveOnly').hidden = !wizard;
      setupForm.hidden = Boolean(remote) || wizard;
      byId('studioRemoteConnectPanel').hidden = !remote || wizard;
      remoteForm.reset();
      byId('studioRemoteUser').value = record.routerUser || '';
      setupForm.reset();
      byId('studioRemoteReuseOptions').hidden = true;
      byId('studioRemoteAddress').value = nextTunnelAddress();
      remoteStatus.textContent = !remote && !wizard
        ? 'Dự án cũ có thể thêm VPN một lần trên router đang chạy.'
        : '';
      if (remote) {
        byId('studioRemoteEndpointView').textContent = remote.endpoint + ' · VPN ' + remote.routerIp;
        byId('studioRemoteCopy').hidden = Boolean(remote.managed);
        byId('studioRemoteApplyHint').textContent = remote.managed
          ? 'WireGuard đã được cấu hình trên router qua API-SSL. Kết nối từ một mạng khác để kiểm tra.'
          : remote.tlsName
          ? 'Trong IP → Services → api-ssl, nếu đã giới hạn nguồn, hãy thêm ' + remote.clientIp + '/32 vào danh sách hiện có. Giữ chứng chỉ và cổng đang dùng.'
          : 'Đoạn lệnh tạo đường hầm và chứng chỉ quản trị riêng. API-SSL chỉ nhận IP của máy này trong VPN.';
      }
      show('remote');
    }

    const finish = () => {
      const snapshot = projectSnapshot();
      const name = snapshot.data.meta.project.trim();
      const previous = projects().find(record => record.data.meta.project.toLowerCase() === name.toLowerCase());
      openRemote({...previous, ...snapshot, id:previous?.id || crypto.randomUUID()}, true);
    };
    function snapshotOfRemote(record) {
      if (!remoteWizard) return record;
      const name = byId('studioRemoteName').value.trim();
      if (!name) throw new Error('Nhập tên dự án.');
      const other = projects().find(item => item.id !== record.id && item.data.meta.project.toLowerCase() === name.toLowerCase());
      if (other) throw new Error('Tên dự án này đã tồn tại.');
      return {...record, data:{...record.data,meta:{...record.data.meta,project:name}}, netwatchFetch:byId('studioRemoteFetch').checked};
    }
    byId('studioRemoteFetch').onchange = event => { byId('studioRemoteFetchHelp').hidden = !event.target.checked; };
    byId('studioRemoteFetchCopy').onclick = () => copyScript('/system/device-mode/update fetch=yes scheduler=yes\n');
    byId('studioRemoteCloudCopy').onclick = () => copyScript('/ip/cloud/set ddns-enabled=yes\n/ip/cloud/print\n');
    byId('studioRemoteEnable').onchange = event => {
      const selected = event.target.checked;
      setupForm.hidden = Boolean(remoteRecord.remote) || !selected;
      byId('studioRemoteConnectPanel').hidden = !remoteRecord.remote || !selected;
      byId('studioRemoteSaveOnly').hidden = selected && !remoteRecord.remote;
    };
    byId('studioRemoteSaveOnly').onclick = () => {
      try {
        saveRemoteRecord(snapshotOfRemote(remoteRecord));
        projectList();
        show('projects');
        toast('Đã lưu dự án.');
      } catch (error) { remoteStatus.textContent = String(error.message || error); }
    };
    byId('studioRemoteReuse').onchange = event => { byId('studioRemoteReuseOptions').hidden = !event.target.checked; };
    setupForm.onsubmit = async event => {
      event.preventDefault();
      if (remoteBusy) return;
      remoteBusy = true;
      const submit = event.submitter;
      submit.disabled = true;
      let newTunnel;
      try {
        const record = snapshotOfRemote(remoteRecord);
        const input = id => byId('studioRemote'+id).value.trim();
        const routerIp = input('Address');
        if (projects().some(item => item.remote?.routerIp === routerIp)) throw new Error('Dải VPN đã được dùng trong dự án khác.');
        const ip = window.MTCore.ipToInt(routerIp);
        const sameNetwork = cidr => {
          const network = window.MTCore.parseCIDR(cidr);
          return network && ip >= network.net && ip <= network.broadcast;
        };
        if ([record.data.lan.gateway, ...record.data.vlans.map(vlan => vlan.gateway)].some(sameNetwork)) {
          throw new Error('IP đường hầm trùng dải LAN hoặc VLAN trong dự án.');
        }
        remoteStatus.textContent = 'Đang tạo và mã hóa khóa WireGuard…';
        newTunnel = await invoke('vpn_prepare', {options:{
          endpoint:input('Endpoint'), port:Number(input('Port')), wan:input('Wan'), routerIp,
          reuseSsl:byId('studioRemoteReuse').checked, apiPort:Number(input('ApiPort')),
          tlsName:input('TlsName'),caPem:input('Ca')
        }});
        const updated = {...record, remote:newTunnel};
        saveRemoteRecord(updated);
        newTunnel = null;
        openRemote(updated);
        remoteStatus.textContent = 'Đã lưu dự án và khóa VPN trên máy này. Cài VPN trên router một lần để kết nối.';
      } catch (error) {
        if (newTunnel) await invoke('vpn_disconnect', {id:newTunnel.id,remove:true}).catch(() => {});
        remoteStatus.textContent = String(error.message || error);
      } finally {
        remoteBusy = false;
        submit.disabled = false;
      }
    };
    byId('studioRemoteCopy').onclick = async () => {
      if (!confirm('Đoạn lệnh có khóa riêng của router. Chỉ dán vào Terminal WinBox của dự án này.')) return;
      try { copyScript(await invoke('vpn_script', {id:remoteRecord.remote.id})); }
      catch (error) { remoteStatus.textContent = String(error); }
    };
    byId('studioRemoteDisconnect').onclick = async event => {
      if (remoteBusy) return;
      remoteBusy = true;
      const button = event.currentTarget;
      button.disabled = true;
      try {
        await invoke('vpn_disconnect', {id:remoteRecord.remote.id,remove:false});
        remoteStatus.textContent = 'Đã ngắt VPN.';
      } catch (error) { remoteStatus.textContent = String(error); }
      finally { remoteBusy = false; button.disabled = false; }
    };
    remoteForm.onsubmit = async event => {
      event.preventDefault();
      if (remoteBusy) return;
      remoteBusy = true;
      const submit = event.submitter;
      const record = remoteRecord;
      const remote = record.remote;
      const connection = {
        host:remote.routerIp,port:remote.apiPort,tls:true,tlsName:remote.tlsName,caPem:remote.caPem,
        username:byId('studioRemoteUser').value.trim(),password:byId('studioRemotePassword').value
      };
      submit.disabled = true;
      try {
        remoteStatus.textContent = 'Đang khởi động WireGuard…';
        await invoke('vpn_connect', {id:remote.id});
        remoteStatus.textContent = 'Đang xác minh router qua API-SSL trong VPN…';
        const router = await invoke('router_info', {connection});
        const updated = {...record,routerUser:connection.username};
        saveRemoteRecord(updated);
        if (dialog.open && !byId('studioRemote').hidden && remoteRecord.id === record.id) openManaged(updated, connection, router);
      } catch (error) { remoteStatus.textContent = String(error); }
      finally {
        remoteBusy = false;
        submit.disabled = false;
        byId('studioRemotePassword').value = '';
      }
    };

    const vpnPeers = byId('studioVpnPeers');
    const vpnOutput = byId('studioVpnOutput');
    const vpnFields = {role:'Role',name:'Name',address:'Ip',listenPort:'Port',networks:'Networks'};
    function readWireGuard() {
      const config = Object.fromEntries(Object.entries(vpnFields).map(([key,id]) => [key,byId('studioVpn'+id).value.trim()]));
      config.winbox = byId('studioVpnWinbox').checked;
      config.peers = Array.from(vpnPeers.children, row => Object.fromEntries(
        Array.from(row.querySelectorAll('[data-peer]'), input => [input.dataset.peer,input.value.trim()])));
      return config;
    }
    const updateWireGuard = () => {
      vpnOutput.hidden = true;
      setWireGuard(readWireGuard());
    };
    const addPeer = (peer = {}) => {
      const row = document.createElement('fieldset');
      row.innerHTML = `
        <legend>Peer</legend>
        <div class="studio-grid">
          <label class="field">Public key<input data-peer="key" maxlength="44"></label>
          <label class="field">IP trong VPN<input data-peer="ip" placeholder="10.80.0.2"></label>
          <label class="field">LAN chi nhánh (CIDR)<input data-peer="networks" placeholder="192.168.2.0/24"></label>
          <label class="field">Endpoint (Site-to-Site)<input data-peer="endpoint" placeholder="vpn.example.com"></label>
          <label class="field">Cổng endpoint<input data-peer="port" type="number" min="1" max="65535" value="51820"></label>
          <div><button class="btn btn-outline btn-small" type="button">Bỏ peer</button></div>
        </div>`;
      for (const input of row.querySelectorAll('[data-peer]')) {
        if (Object.hasOwn(peer,input.dataset.peer)) input.value = peer[input.dataset.peer];
      }
      row.querySelector('button').onclick = () => { row.remove(); updateWireGuard(); };
      vpnPeers.append(row);
      vpnOutput.hidden = true;
    };
    button('desktopVpn', 'WireGuard').onclick = () => {
      const config = state().wireguard;
      for (const [key,id] of Object.entries(vpnFields)) byId('studioVpn'+id).value = config[key];
      byId('studioVpnWinbox').checked = config.winbox;
      vpnPeers.replaceChildren();
      for (const peer of config.peers.length ? config.peers : [{}]) addPeer(peer);
      vpnOutput.hidden = true;
      byId('studioVpnStatus').textContent = '';
      show('wireguard');
    };
    byId('studioWireGuard').oninput = updateWireGuard;
    byId('studioVpnAdd').onclick = () => {
      if (vpnPeers.children.length < 32) {
        addPeer();
        updateWireGuard();
      }
    };
    byId('studioVpnRender').onclick = () => {
      const config = readWireGuard();
      setWireGuard(config);
      const result = window.MTWireGuard.render(config,state());
      byId('studioVpnStatus').textContent = result.errors.join(' ');
      byId('studioVpnScript').value = result.script;
      vpnOutput.hidden = !result.script;
    };
    byId('studioVpnDownload').onclick = () => download(byId('studioVpnScript').value,'WireGuard_RouterOS7.rsc','text/plain;charset=utf-8');

    const discovery = window.MTDiscovery;
    let found = new Map();
    let selected;
    let listSignature;
    let scanTimer;
    let scanSession = 0;
    let scanning = false;
    let telnetBusy = false;
    // Chặng của màn kết nối: 1 chuẩn bị, 2 dò, 3 đăng nhập.
    let phase = 1;
    let loginRun = 0;
    // Router vừa bị bỏ qua bằng "Dò router khác": không tự chọn lại chừng nào dây chưa đổi.
    let skipped;
    // Lần thử MAC-Telnet đang chạy; đăng nhập đợi nó xong để không mở hai phiên cùng lúc.
    let probing = Promise.resolve();

    const line = (text, className) => {
      const item = document.createElement('li');
      item.textContent = text;
      if (className) item.className = className;
      return item;
    };
    function stopScan() {
      scanSession++;
      clearTimeout(scanTimer);
    }
    const discoveryOpen = () => dialog.open && !byId('studioDiscovery').hidden;
    function scheduleScan() {
      clearTimeout(scanTimer);
      if (discoveryOpen()) scanTimer = setTimeout(scan, 3000);
    }
    async function scan() {
      clearTimeout(scanTimer);
      if (scanning) return;
      scanning = true;
      const session = scanSession;
      try {
        const result = await invoke('discover_routers');
        if (session !== scanSession) return;
        found = discovery.merge(found, result.routers, Date.now());
        const cards = result.adapters.map(card => card.name + (card.wired ? '' : ' (Wi-Fi)') + ': ' + (card.ip || 'đang chờ Windows cấp địa chỉ'));
        byId('studioScanAdapters').textContent = cards.length ? 'Card đang kết nối · ' + cards.join(' · ') : '';
        showScan(result);
      } catch (error) {
        if (session === scanSession) setText('studioScanStatus', 'Lần dò vừa rồi bị lỗi, đang dò lại. ' + String(error?.message || error));
      } finally {
        scanning = false;
        // Màn hình vừa được mở lại trong lúc lượt cũ còn chạy thì quét ngay.
        if (session !== scanSession && discoveryOpen()) scan();
        else scheduleScan();
      }
    }
    // Chỉ ghi khi chữ đổi để trình đọc màn hình không đọc lại mỗi 3 giây.
    function setText(id, text) {
      if (byId(id).textContent !== text) byId(id).textContent = text;
    }
    const sighting = router => discovery.key(router) + '|' + router.port;
    function showScan(result) {
      const routers = discovery.sorted(found);
      const names = routers.map(router => router.identity || router.mac).join(', ');
      setText('studioPrepareStatus', routers.length
        ? 'Đang thấy ' + names + ' trên dây mạng. Làm xong các bước trên rồi bấm nút bên dưới.'
        : 'Đang dò nền: chưa thấy router nào trên dây mạng.');
      setText('studioScanStatus', [!result.adapters.length && !routers.length
        ? 'Đang chờ cắm dây: chưa có card mạng nào được kết nối.'
        : !routers.length ? 'Đang chờ router: chưa thấy trên dây mạng. Kiểm tra dây, nguồn router và Windows Tường lửa.'
          : routers.length === 1 ? 'Tìm thấy ' + names + '. Bấm "Chọn" để đăng nhập.' : 'Tìm thấy ' + routers.length + ' router. Chọn đúng router cần cài.',
      ...result.warnings].join(' '));
      renderFound();
      if (phase === 2) autoPick(routers);
      if (phase === 3) followSelected(result);
    }
    // Đúng một router kết nối được thì sang đăng nhập luôn, trừ khi người dùng đang ở mục khác.
    function autoPick(routers) {
      const usable = routers.filter(discovery.canConnect);
      if (skipped && !routers.some(router => sighting(router) === skipped)) skipped = undefined;
      if (usable.length === 1 && sighting(usable[0]) !== skipped && !byId('studioResumeBox').open) selectRouter(usable[0]);
    }
    // Đang ở màn đăng nhập: báo khi mất router, cập nhật khi đổi cổng, không đụng tới ô nhập.
    function followSelected(result) {
      const entry = found.get(discovery.key(selected));
      if (!entry || (!result.adapters.length && !result.routers.length)) {
        setText('studioLostStatus', 'Mất tín hiệu router: kiểm tra dây mạng và nguồn. Ứng dụng vẫn đang dò.');
        setText('studioProbeStatus', '');
        return;
      }
      const moved = sighting(entry.router) !== sighting(selected);
      const back = Boolean(byId('studioLostStatus').textContent);
      selected = entry.router;
      setText('studioLostStatus', '');
      if (moved || back) {
        renderSelected();
        probe();
      }
    }
    function markPhase(prefix, next) {
      for (const number of [1, 2, 3]) {
        const tab = byId(prefix + number);
        tab.className = number === next ? 'active' : number < next ? 'done' : '';
        if (number === next) tab.setAttribute('aria-current', 'step');
        else tab.removeAttribute('aria-current');
      }
    }
    function setPhase(next) {
      phase = next;
      markPhase('studioPhaseTab', next);
      byId('studioPhase1').hidden = next !== 1;
      byId('studioPhase2').hidden = next !== 2;
      byId('studioFound').hidden = next !== 3;
      byId('studioResumeBox').hidden = next === 3 || !resumeList.length;
      if (next !== 3) {
        // Rời màn đăng nhập: bỏ kết quả đang chờ và mật khẩu đang gõ.
        loginRun++;
        selected = undefined;
        listSignature = undefined;
        byId('studioFoundPassword').value = '';
      }
    }
    // Bắt đầu dò lại từ đầu: chỉ tin router thấy được từ lúc này, không dùng kết quả trước khi reset.
    function startScan(next) {
      stopScan();
      found = new Map();
      setPhase(next);
      byId('studioFoundList').replaceChildren();
      setText('studioScanStatus', 'Đang dò…');
      scan();
    }
    // Chỉ vẽ lại khi dữ liệu đổi để không mất vị trí bàn phím giữa các lượt quét.
    function renderFound() {
      const routers = discovery.sorted(found);
      const signature = JSON.stringify([routers.map(router => ({...router, uptime: 0}))]);
      if (signature === listSignature) return;
      listSignature = signature;
      byId('studioFoundList').replaceChildren(...routers.map(router => {
        const item = document.createElement('li');
        const info = document.createElement('span');
        const title = document.createElement('strong');
        title.textContent = [router.identity || 'Chưa đặt tên', router.board, 'RouterOS ' + router.version].filter(Boolean).join(' · ');
        const detail = document.createElement('small');
        detail.textContent = ['MAC ' + router.mac, router.ip ? 'IP ' + router.ip : 'Chưa có IP',
          router.port ? 'Cổng router ' + router.port : '', 'Card ' + router.adapter].filter(Boolean).join(' · ');
        info.append(title, detail);
        if (!discovery.canConnect(router)) {
          const reason = document.createElement('small');
          reason.textContent = router.wired ? 'Cần RouterOS từ 7.17: nâng cấp router trước.' : 'Chỉ thấy qua Wi-Fi: cần cắm dây mạng.';
          info.append(reason);
        }
        const choose = document.createElement('button');
        choose.type = 'button';
        choose.className = 'btn btn-outline btn-small';
        choose.textContent = 'Chọn';
        choose.onclick = () => selectRouter(router);
        item.append(info, choose);
        return item;
      }));
    }
    const selectionOf = router => ({mac: router.mac, adapterMac: router.adapterMac});
    const lanSetup = window.MTLanSetup;
    const pause = ms => new Promise(resolve => setTimeout(resolve, ms));
    // Phiên MAC-Telnet sau khi đăng nhập, chỉ trong bộ nhớ: {router, auth, ports, hardware, sent}.
    // Hết tác dụng khi ngắt kết nối, đổi dự án hoặc đã có phiên API-SSL.
    let mac;
    // Lượt cài LAN hiện trên trang: mode là sending, waiting, stopped (cho thử lại) hoặc idle.
    let lanJob;
    let lanRun = 0;
    const lanBusy = () => ['sending', 'waiting'].includes(lanJob?.mode);
    function lanSay(text, mode) {
      lanJob = {text, mode};
      drawStage();
    }
    const macPorts = () => ({
      ports: mac.ports, detected: lanSetup.detectedPorts(mac.ports, mac.hardware), connected: discovery.portName(mac.router.port)
    });
    // Dự án chưa ai sửa gì ngoài tên thì được đổi cổng mà không cần hỏi.
    function pristine(project) {
      const plain = ({meta, ...rest}) => JSON.stringify({...rest, model: meta.model, customPorts: meta.customPorts});
      return plain(project) === plain(window.MTCore.defaultState());
    }
    // Đưa danh sách cổng thật và WAN, LAN đề xuất vào dự án.
    function adoptPorts(always) {
      const project = state();
      const {ports, detected, connected} = macPorts();
      const alloc = window.MTCore.getAlloc(project);
      const split = lanSetup.splitPorts(detected, {
        wanPorts: alloc.wanPorts, excluded: alloc.dedicated, connected,
        selected: project.lan.portMode === 'custom' ? project.lan.selectedPorts : undefined
      });
      const same = [...alloc.all].sort().join() === ports.filter(setup.validPort).sort().join();
      if (same && !split.changed && !always) return;
      const sfp = lanSetup.sfpWarning(detected, split.lan);
      if (!pristine(project) && !confirm('Đổi dự án "' + project.meta.project + '" sang danh sách cổng của router?\nCổng: ' + ports.join(', ') +
        '\nWAN: ' + split.wan.map(port => port || 'thiếu cổng').join(', ') + '\nLAN: ' + split.lan.join(', ') + (sfp ? '\n\n' + sfp : ''))) return;
      setPorts?.(ports, split.wan);
      // Cổng SFP không tự vào LAN: chuyển sang tự chọn khi đề xuất khác "tất cả cổng còn lại".
      setLan({portMode: 'custom', selectedPorts: split.lan});
    }
    function lanPlan() {
      const project = state();
      const pool = window.MTCore.autoPool(window.MTCore.parseCIDR(project.lan.gateway));
      return lanSetup.pagePlan({
        project, pool, lanPorts: window.MTCore.getAlloc(project).lanPorts, router: macPorts(), noPassword: !mac.auth.password,
        errors: window.MTCore.validate(project).errors.filter(error => /^(IP LAN|LAN:)/.test(error))
      });
    }
    async function applyLan() {
      if (!mac || lanBusy()) return;
      const {request, errors, notes} = lanPlan();
      if (errors.length) return;
      if (!confirm('Thay đổi cấu hình router ' + mac.router.mac + '?\n\nIP gateway ' + request.gateway +
        '\nDHCP ' + request.poolStart + ' – ' + request.poolEnd + '\nCổng LAN: ' + request.ports.join(', ') +
        (notes.length ? '\n\n' + notes.join('\n') : '') +
        '\n\nKết nối có thể gián đoạn trong lúc cài.')) return;
      const run = ++lanRun;
      const mine = mac;
      lanSay('Đang kiểm tra lại router và máy tính, rồi gửi script…', 'sending');
      try {
        await invoke('lan_apply', {selection: selectionOf(mine.router), ...mine.auth, request, confirmed: true});
      } catch (error) {
        if (run === lanRun) lanSay(String(error?.message || error), 'idle');
        return;
      }
      if (run !== lanRun) return;
      mine.sent = request;
      return watchLan();
    }
    // Theo dõi script trên router, xin IP mới rồi xác minh API-SSL. Đổi `lanRun` là bỏ lượt này.
    async function watchLan() {
      const mine = mac;
      if (!mine) return;
      const run = ++lanRun;
      const {auth} = mine;
      const selection = selectionOf(mine.router);
      let memory = lanSetup.begin(Date.now());
      let gateway;
      lanSay('Đang đọc trạng thái router…', 'waiting');
      while (run === lanRun) {
        let status = null;
        try { status = await invoke('lan_status', {selection, ...auth}); }
        catch { /* Router đang đổi cổng: thử lại, `watch` sẽ tính thời hạn. */ }
        if (run !== lanRun) return;
        const step = lanSetup.watch(memory, status, Date.now());
        memory = step.memory;
        if (step.view === 'done') { gateway = status.gateway; break; }
        if (step.view !== 'wait') {
          // Router chưa đổi gì thì nạp lại được ngay; còn lại cho thử đọc lại hoặc reset.
          lanSay(step.text, step.view === 'nothing' ? 'idle' : 'stopped');
          return;
        }
        lanSay(step.text, 'waiting');
        await pause(3000);
      }
      if (run !== lanRun) return;
      const deadline = Date.now() + lanSetup.ADDRESS_MS;
      let note = '';
      for (let attempt = 0; run === lanRun; attempt++) {
        try {
          if (attempt % 4 === 0) {
            lanSay('Đang xin địa chỉ IP mới cho card mạng…', 'waiting');
            const renew = await invoke('lan_renew', {selection, gateway});
            if (run !== lanRun) return;
            note = lanSetup.renewMessage(renew.outcome);
            lanSay(note, 'waiting');
          }
          const verified = await invoke('lan_verify', {selection, ...auth});
          if (run !== lanRun) return;
          rememberRouter({...verified, username: auth.username});
          return finishLan(verified, mine);
        } catch (error) {
          if (run !== lanRun) return;
          lanSay([note, String(error?.message || error)].filter(Boolean).join(' '), 'waiting');
        }
        if (Date.now() > deadline) {
          lanSay(lanJob.text, 'stopped');
          return;
        }
        await pause(4000);
      }
    }
    // LAN xong: đổi sang phiên API-SSL, đọc router rồi sang trang cần làm tiếp.
    async function finishLan(verified, {router, auth, sent}) {
      const next = {gateway: verified.gateway, username: auth.username, password: auth.password, caPem: verified.caPem};
      mac = undefined;
      lanJob = undefined;
      const reading = connectSession(next, router.mac);
      setLan(lanSetup.projectPatch(verified.gateway, sent));
      await reading;
      if (session?.auth !== next) return;
      if (currentPage?.() === 2) openWizard();
      sayStage(currentPage?.(), lanSetup.doneMessage(verified));
      promptMode();
    }
    // Tới trang kế tiếp theo trạng thái router. Chưa đọc được thì sang trang ngay sau LAN.
    function openWizard() {
      const router = session?.router;
      const project = state();
      if (router?.step1Done && pristine({...project, lan: window.MTCore.defaultState().lan})) {
        const ports = setup.wanPorts(project, router);
        if (ports.every(Boolean)) setPorts?.(router.ports, ports);
      }
      openPage?.(setup.nextPage(router || {step1Done: true}, state()));
    }
    // Để mở lại ứng dụng vẫn vào được: chỉ lưu IP gateway, tài khoản và CA công khai.
    const routerKey = 'studio-setup-v1';
    const savedRouters = () => {
      try {
        const list = JSON.parse(localStorage.getItem(routerKey) || '[]');
        return Array.isArray(list)
          ? list.filter(item => typeof item?.gateway === 'string' && typeof item.caPem === 'string').slice(0, 20)
          : [];
      } catch {
        return [];
      }
    };
    function rememberRouter(result) {
      const entry = {project: state().meta.project, gateway: result.gateway, username: result.username, caPem: result.caPem};
      const others = savedRouters().filter(item => item.project !== entry.project || item.gateway !== entry.gateway);
      try { localStorage.setItem(routerKey, JSON.stringify([entry, ...others].slice(0, 20))); }
      catch { toast('Không lưu được thông tin router để tiếp tục sau.'); }
    }
    let resumeList = [];
    const pickedRouter = () => resumeList[Number(byId('studioResumeRouter').value) || 0];
    function renderResume() {
      resumeList = savedRouters();
      byId('studioResumeRouter').replaceChildren(...resumeList.map((item, index) => {
        const option = document.createElement('option');
        option.value = String(index);
        option.textContent = item.project + ' · ' + item.gateway;
        return option;
      }));
      byId('studioResumeRouter').value = '0';
      byId('studioResumeUser').value = resumeList[0]?.username || '';
      byId('studioResumePassword').value = '';
    }
    byId('studioResumeRouter').onchange = () => { byId('studioResumeUser').value = pickedRouter()?.username || ''; };
    byId('studioResume').onsubmit = async event => {
      event.preventDefault();
      const saved = pickedRouter();
      if (!saved || telnetBusy) return;
      const auth = {gateway: saved.gateway, username: byId('studioResumeUser').value.trim(), password: byId('studioResumePassword').value, caPem: saved.caPem};
      byId('studioResumePassword').value = '';
      const run = ++loginRun;
      setTelnetBusy(true);
      setText('studioResumeStatus', 'Đang đăng nhập API-SSL…');
      try {
        const router = await invoke('setup_state', {auth});
        if (run !== loginRun) return;
        if (!router.step1Done) {
          setText('studioResumeStatus', 'Router này chưa cài LAN bằng ứng dụng. Làm từ phần chuẩn bị ở trên.');
          return;
        }
        forget();
        session = {auth, router};
        dialog.close();
        openWizard();
        promptMode();
      } catch (error) {
        if (run === loginRun) setText('studioResumeStatus', String(error?.message || error));
      } finally {
        setTelnetBusy(false);
      }
    };
    byId('studioLanOpen').onclick = () => {
      if (!setupAuth) return;
      const result = setupAuth;
      setManaged(undefined);
      byId('studioRouterForm').reset();
      byId('studioTls').onchange();
      byId('studioHost').value = result.gateway.split('/')[0];
      byId('studioUser').value = result.username;
      byId('studioCa').value = result.caPem.trim();
      byId('studioRouterTitle').textContent = 'Kết nối RouterOS';
      show('router');
    };
    // Bước 2–5 qua API-SSL trong hộp thoại. Phiên của hộp thoại xóa khi đóng; phiên nạp theo
    // trang (`session`) giữ trong bộ nhớ tới khi ngắt kết nối hoặc đổi dự án.
    const setup = window.MTSetup;
    let setupAuth;
    let setupRouter;
    let setupRun = 0;
    let setupBusy = false;
    // Dòng trạng thái nằm đầu hộp thoại: cuộn tới để người bấm nút ở dưới vẫn thấy.
    const setupStatus = text => {
      const status = byId('studioSetupStatus');
      status.textContent = text;
      if (text) status.scrollIntoView?.({block: 'nearest'});
    };
    const SETUP_BUTTONS = {studioDeviceMode: 'deviceMode', studioStep3: 'step3', studioVerifyWan: 'verify', studioStep4: 'step4', studioSetupVpn: 'wireguard', studioNwList: 'netwatch', studioNwInstall: 'netwatch'};
    let nwProjects = [];
    let vpnRecordId;
    function renderSetup() {
      const allowed = setupRouter ? setup.actions(setupRouter) : {};
      for (const [id, name] of Object.entries(SETUP_BUTTONS)) byId(id).disabled = setupBusy || !setupAuth || !allowed[name];
      const project = state();
      const nothing = !project.vlans?.length && !project.ppp?.enabled && !project.qos?.enabled;
      byId('studioStep4Empty').hidden = !(setupRouter && nothing);
      if (nothing) byId('studioStep4').disabled = true;
      for (const id of ['studioSetupRefresh', 'studioSetupCleanup']) byId(id).disabled = setupBusy || !setupAuth;
      byId('studioSetupState').replaceChildren(...(setupRouter ? setup.describe(setupRouter).map(text => line(text)) : []));
      const hardware = setupRouter ? lanSetup.describeHardware(setupRouter.hardware) : [];
      byId('studioSetupHardware').replaceChildren(...hardware.map(text => line(text)));
      byId('studioSetupDetails').hidden = !hardware.length;
      byId('studioSetupNext').textContent = setupRouter ? '👉 Việc tiếp theo: ' + setup.nextAction(setupRouter) : '';
      byId('studioSetupNext').hidden = !setupRouter;
      byId('studioNwCaField').hidden = !(setupRouter && setup.needsCa(setupRouter.version));
    }
    const option = (value, text) => {
      const item = document.createElement('option');
      item.value = value;
      item.textContent = text;
      return item;
    };
    function renderNetwatchProjects(selected = '') {
      byId('studioNwProject').replaceChildren(option('', 'Tạo dự án mới'),
        ...nwProjects.map(item => option(item.id, item.name + (item.lastSeen ? ' · đã có dữ liệu' : ''))));
      byId('studioNwProject').value = selected;
    }
    function resetSetup() {
      setupRun++;
      setupAuth = undefined;
      setupRouter = undefined;
      setupBusy = false;
      nwProjects = [];
      vpnRecordId = undefined;
      byId('studioSetupVpnOpen').hidden = true;
      byId('studioNwPassword').value = '';
      setupStatus('');
    }
    // Chạy một thao tác: khóa nút, bỏ kết quả đến muộn, luôn đọc lại trạng thái thật.
    async function setupTask(text, task) {
      if (setupBusy || !setupAuth) return;
      const run = ++setupRun;
      const current = () => run === setupRun;
      const auth = setupAuth;
      setupBusy = true;
      renderSetup();
      setupStatus(text);
      let message;
      try {
        message = await task(auth, current);
      } catch (error) {
        message = String(error.message || error);
      }
      if (!current()) return;
      try {
        const router = await invoke('setup_state', {auth});
        if (!current()) return;
        setupRouter = router;
        if (session?.auth === auth && !stageBusy) {
          session.router = router;
          drawStage();
        }
      } catch (error) {
        if (!current()) return;
        message = [message, String(error)].filter(Boolean).join(' ');
      }
      setupBusy = false;
      setupStatus(message || '');
      renderSetup();
    }
    const refreshSetup = () => setupTask('Đang đọc trạng thái router…', async () => '');
    function openSetup(auth) {
      resetSetup();
      setupAuth = auth;
      byId('studioBypass').value = state().bypass || '';
      byId('studioVpnEndpoint').value = '';
      byId('studioVpnRouterIp').value = nextTunnelAddress();
      byId('studioNwName').value = state().meta.project;
      byId('studioNwModel').replaceChildren(...setup.NETWATCH_MODELS.map(model => option(model, model)));
      byId('studioNwModel').value = setup.netwatchModel(state().meta.model);
      byId('studioNwMode').value = state().ppp?.enabled ? 'pppoe' : 'infrastructure';
      renderNetwatchProjects();
      show('setup');
      renderSetup();
      refreshSetup();
    }
    byId('studioBypass').onchange = () => setBypass?.(byId('studioBypass').value);
    byId('studioSetupRefresh').onclick = refreshSetup;
    byId('studioSetupCleanup').onclick = () => {
      // Backend từ chối xóa khi có bước đang chạy, trừ khi người dùng xác nhận dấu đó bị kẹt.
      const running = setupRouter ? setup.runningModule(setupRouter) : '';
      if (!confirm(running
        ? 'Router vẫn báo đang chạy ' + running + '. Xóa tệp lúc này sẽ làm hỏng lượt cài nếu nó còn chạy thật.\n\nChỉ tiếp tục khi đã đợi vài phút và trạng thái không đổi. Vẫn xóa?'
        : 'Xóa tệp tạm của ứng dụng trên router?')) return;
      return setupTask('Đang xóa tệp tạm…', async auth => 'Đã xóa ' + await invoke('setup_cleanup', {auth, force: Boolean(running)}) + ' tệp tạm.');
    };
    // Bước 2: gửi lệnh device-mode, chờ KTV bấm nút, thấy router khởi động lại thì xin đăng nhập lại.
    // `mode`: {auth, mac, sentAt, outcome, failure}; ở chặng 3 `auth` không còn mật khẩu.
    const MODE_LOGIN_TRIES = 10;
    let mode;
    let modeRun = 0;
    const sayMode = text => setText('studioModeStatus', text);
    function setModePhase(next, text) {
      markPhase('studioModeTab', next);
      byId('studioModePhase1').hidden = next !== 1;
      byId('studioModePhase2').hidden = next !== 2;
      byId('studioModeForm').hidden = next !== 3;
      sayMode(text);
    }
    function openMode(auth, routerMac) {
      resetSetup();
      const waiting = mode?.auth === auth && mode.sentAt;
      if (!waiting) mode = {auth, mac: routerMac};
      show('mode');
      if (waiting) return watchMode();
      setModePhase(1, 'Router chưa bật fetch và scheduler, cần bật trước khi nạp các trang sau.');
    }
    // Tự mở sau khi nạp LAN hoặc đăng nhập lại; không chen vào hộp thoại đang mở.
    function promptMode() {
      const router = session?.router;
      if (router?.step1Done && router.deviceMode && !setup.deviceReady(router) && !dialog.open) openMode(session.auth, session.mac);
    }
    byId('studioDeviceMode').onclick = () => {
      if (!setupAuth || setupBusy) return;
      return openMode(setupAuth, session?.mac);
    };
    byId('studioModeStart').onclick = () => {
      if (!mode?.auth || mode.sentAt) return;
      const job = mode;
      job.sentAt = Date.now();
      // Lệnh chỉ trả về khi router được xác nhận, ngắt nguồn hoặc hết hạn: theo dõi song song.
      invoke('setup_device_mode', {auth: job.auth, confirmed: true})
        .then(value => { job.outcome = value; }, error => { job.failure = String(error?.message || error); });
      const done = watchMode();
      byId('studioModeTitle').focus();
      return done;
    };
    async function watchMode() {
      const run = ++modeRun;
      const job = mode;
      const {auth, sentAt} = job;
      const again = text => {
        mode = {auth, mac: job.mac};
        setModePhase(1, text);
      };
      setModePhase(2, 'Đã gửi lệnh. Đang chờ bạn bấm nút trên router…');
      while (run === modeRun) {
        setText('studioModeLeft', setup.pressLeft(sentAt, Date.now()));
        const [seen, router] = await Promise.all([
          invoke('discover_routers').catch(() => null), invoke('setup_state', {auth}).catch(() => null)
        ]);
        if (run !== modeRun) return;
        if (job.failure) return again(job.failure);
        const ready = Boolean(router) && setup.deviceReady(router);
        if (ready && job.outcome === 'ready') {
          mode = undefined;
          return resumeSetup({auth, router, mac: job.mac}, 'Device-mode đã bật sẵn.');
        }
        if (ready || seen?.routers.some(item => setup.rebooted(item, {gateway: auth.gateway, mac: job.mac, sentAt}, Date.now()))) return askLogin(job);
        // Còn đọc được router mà lệnh đã hết hạn thì chắc chắn chưa ai bấm nút.
        if ((router && job.outcome === 'expired') || Date.now() - sentAt > setup.DEVICE_MODE_MS) {
          return again(router ? 'Đã hết 5 phút mà chưa có ai bấm nút. Gửi lại lệnh khi sẵn sàng (tối đa 3 lần).'
            : 'Chưa thấy router trở lại. Kiểm tra dây nguồn, dây mạng và cổng đang cắm rồi thử lại.');
        }
        sayMode(router ? 'Đã gửi lệnh. Đang chờ bạn bấm nút trên router…'
          : 'Router đang khởi động lại, không rút dây. Ứng dụng đang tự dò, thường mất 1–2 phút.');
        await pause(3000);
      }
    }
    // Phiên cũ đã đứt theo router: bỏ mật khẩu trong bộ nhớ và yêu cầu nhập lại.
    function askLogin({auth: {password, ...login}, mac: routerMac}) {
      modeRun++;
      forget(true);
      mode = {auth: login, mac: routerMac};
      setModePhase(3, 'Đã dò thấy router sau khi khởi động lại.');
      byId('studioModeUser').value = login.username;
      byId('studioModePassword').value = '';
      byId('studioModeLogin').disabled = false;
      byId('studioModePassword').focus();
    }
    function resumeSetup(next, text) {
      session = next;
      dialog.close();
      openWizard();
      sayStage(currentPage?.(), text);
    }
    byId('studioModeForm').onsubmit = async event => {
      event.preventDefault();
      if (!mode || byId('studioModeLogin').disabled) return;
      const job = mode;
      const auth = {...job.auth, username: byId('studioModeUser').value.trim(), password: byId('studioModePassword').value};
      byId('studioModePassword').value = '';
      byId('studioModeLogin').disabled = true;
      const run = ++modeRun;
      const fail = text => {
        sayMode(text);
        byId('studioModeLogin').disabled = false;
        byId('studioModePassword').focus();
      };
      sayMode('Đang đăng nhập…');
      // Router vừa bật có thể chưa mở API-SSL, máy tính có thể chưa có IP. Sai mật khẩu thì không thử lại.
      for (let attempt = 1; ; attempt++) {
        let router;
        let failure;
        try { router = await invoke('setup_state', {auth}); }
        catch (error) { failure = String(error?.message || error); }
        if (run !== modeRun) return;
        if (router) {
          if (!setup.deviceReady(router)) {
            session = {auth, router, mac: job.mac};
            mode = {auth, mac: job.mac};
            drawStage();
            setModePhase(1, 'Router đã khởi động lại nhưng fetch và scheduler vẫn tắt. Gửi lại lệnh rồi bấm nút trên router (tối đa 3 lần).');
            return;
          }
          mode = undefined;
          return resumeSetup({auth, router, mac: job.mac}, 'Bước 2 hoàn tất: device-mode đã bật. Tiếp tục cấu hình.');
        }
        if (/Đăng nhập RouterOS thất bại/.test(failure) || attempt === MODE_LOGIN_TRIES) return fail(failure);
        sayMode('Router đang mở lại dịch vụ, thử lại lần ' + (attempt + 1) + '/' + MODE_LOGIN_TRIES + '…');
        await pause(3000);
        if (run !== modeRun) return;
      }
    };
    // Gửi các phần và báo tiến trình đọc được từ router trong lúc chờ.
    async function sendParts(auth, step, parts, name, read, report, current) {
      let done = false;
      const progress = (async () => {
        while (!done && current()) {
          await pause(3000);
          if (done || !current()) return;
          try {
            const router = await invoke('setup_state', {auth});
            if (!done && current()) report(name + ': ' + setup.progressText(read(router)));
          } catch { /* Đường quản trị có thể gián đoạn trong lúc cài. */ }
        }
      })();
      progress.catch(() => {});
      try {
        await invoke('setup_apply', {auth, step, parts, confirmed: true});
      } finally {
        done = true;
      }
    }
    const wanSummary = project => project.wan.map((item, i) => 'WAN ' + (i + 1) + ' ' + item.port + ' (' + item.type + ')').join(', ');
    function confirmApply(where, project, router, step, result) {
      const warnings = [...result.warnings, ...setup.portWarnings(router), ...setup.loadWarnings(router.hardware, project, step)];
      return confirm('Thay đổi cấu hình router ở ' + where + '?\n\n' +
        ([3, 32].includes(step) ? wanSummary(project) + '\n' : '') + 'Các phần: ' + result.parts.map(part => part.title).join(', ') +
        (warnings.length ? '\n\n' + warnings.join('\n') : '') +
        '\n\nLỗi giữa chừng thì các phần trước vẫn được áp dụng.');
    }
    function runStep(step) {
      if (!setupRouter || setupBusy) return;
      const project = setup.projectFor({...state(), bypass: byId('studioBypass').value}, setupRouter);
      const result = window.MTCore.setupScripts(project, step);
      if (result.errors.length) {
        setupStatus(result.errors.join(' '));
        return;
      }
      if (!confirmApply('Bước ' + step, project, setupRouter, step, result)) return;
      setBypass?.(byId('studioBypass').value);
      return setupTask('Đang kiểm tra điều kiện và gửi Bước ' + step + '…', async (auth, current) => {
        await sendParts(auth, step, result.parts, 'Bước ' + step, router => router['step' + step], setupStatus, current);
        return step === 3
          ? 'Đã nạp Bước 3. Cắm dây Internet rồi bấm "Kiểm tra Internet từng WAN".'
          : 'Đã nạp Bước 4.';
      });
    }

    // Nạp theo từng trang của trình hướng dẫn. Mật khẩu router chỉ nằm trong `session`.
    const VERIFY_TRIES = 6;
    const VERIFY_MS = 5000;
    let session;
    let stageRun = 0;
    let stageBusy = false;
    // Thông báo của lần thao tác gần nhất, chỉ hiện ở trang đã bấm.
    let stageNote;
    let stageDom;
    const stageProject = router => setup.projectFor(state(), router);
    // `keepRouter`: vẫn là router đó, chỉ đăng nhập lại sau khi khởi động lại.
    function forget(keepRouter) {
      if (keepRouter !== true) setRouter?.();
      session = undefined;
      mac = undefined;
      lanJob = undefined;
      lanRun++;
      stageRun++;
      mode = undefined;
      stageBusy = false;
      stageNote = undefined;
      drawStage();
    }
    // Dựng khung một lần cho mỗi lần app.js vẽ lại trang; sau đó chỉ đổi chữ và trạng thái nút.
    function buildStage(host) {
      const make = (tag, className, text) => {
        const item = document.createElement(tag);
        item.className = className;
        if (text) item.textContent = text;
        return item;
      };
      const action = (text, className, run) => {
        const item = make('button', 'btn ' + className, text);
        item.type = 'button';
        item.onclick = run;
        return item;
      };
      const title = make('h2', 'section-title', 'Nạp vào router');
      title.id = 'stageTitle';
      const dom = {host, title, link: make('p', 'hint'), text: make('p', 'callout'), note: make('p', 'stage-note'),
        notes: make('ul', 'stage-list'), recover: make('p', 'hint', 'Để làm lại từ đầu, chạy lệnh reset trong Terminal của WinBox (kết nối theo địa chỉ MAC). Lệnh xóa toàn bộ cấu hình và khởi động lại router.'),
        main: action('', 'btn-primary', runStage), row: make('div', 'btn-row'), code: make('pre', 'codeblock')};
      dom.main.id = 'stageMain';
      dom.note.id = 'stageNote';
      dom.note.setAttribute('role', 'status');
      dom.cancel = action('Hủy chờ', 'btn-outline', cancelLan);
      dom.reset = action('Sao chép lệnh reset No Default Configuration', 'btn-outline', copyReset);
      dom.dialog = action('Device-mode, VPN, NetWatch…', 'btn-outline', () => openSetup(session.auth));
      dom.dialog.id = 'stageDialog';
      dom.ports = action('Dùng cổng thật của router', 'btn-outline', usePorts);
      dom.preview = action('Xem lệnh sẽ nạp', 'btn-outline', previewStage);
      dom.refresh = action('Đọc lại trạng thái', 'btn-outline', readStage);
      dom.disconnect = action('Ngắt kết nối', 'btn-outline', () => {
        const running = Boolean(mac) && lanBusy();
        forget();
        if (running) toast('Đã ngắt. Router vẫn chạy tiếp phần LAN đã gửi; kết nối lại để đọc trạng thái.');
      });
      dom.disconnect.id = 'stageDisconnect';
      dom.code.hidden = true;
      dom.row.append(dom.main, dom.cancel, dom.reset, dom.ports, dom.preview, dom.refresh, dom.dialog, dom.disconnect);
      host.replaceChildren(dom.title, dom.link, dom.text, dom.notes, dom.note, dom.recover, dom.row, dom.code);
      return dom;
    }
    function stageNow() {
      const page = currentPage?.();
      if (page === undefined || page === null) return undefined;
      const project = state();
      if (mac) return {page, project, ...setup.macView({page, job: lanJob, plan: page === 2 ? lanPlan() : undefined})};
      return {page, project, ...setup.stageView({page, project, router: session?.router, connected: Boolean(session),
        ports: window.MTCore.ports(project)})};
    }
    function drawStage() {
      const view = stageNow();
      const host = view && byId('stagePanel');
      if (!host) return;
      if (stageDom?.host !== host) stageDom = buildStage(host);
      const dom = stageDom;
      const router = session?.router;
      dom.link.textContent = session
        ? 'Đang kết nối ' + [router?.identity, session.auth.gateway, router && 'RouterOS ' + router.version].filter(Boolean).join(' · ')
        : mac ? 'Đã đăng nhập ' + [mac.router.identity, mac.router.mac, 'cổng ' + discovery.portName(mac.router.port), 'RouterOS ' + mac.router.version].filter(Boolean).join(' · ')
          : 'Chưa kết nối router';
      dom.text.textContent = stageBusy && stageNote && stageNote.page !== view.page
        ? 'Đang làm việc với router ở trang ' + setup.pageName(stageNote.page) + '…' : view.text;
      dom.text.className = 'callout' + (['error', 'unverified', 'deviceMode', 'conflict', 'stopped'].includes(view.state) || view.ports ? ' warn' : '');
      // Kết quả ping gần nhất của từng WAN còn hiện khi rời trang rồi quay lại.
      dom.note.textContent = (stageNote?.page === view.page && stageNote.text) || (view.state === 'unverified' && session.checks) || '';
      dom.notes.replaceChildren(...(view.notes || []).map(text => line(text)));
      dom.notes.hidden = !view.notes?.length;
      dom.cancel.hidden = !view.cancel;
      dom.recover.hidden = !view.recover;
      dom.reset.hidden = !view.recover;
      dom.dialog.hidden = !session?.router?.step1Done || view.main?.action === 'dialog';
      dom.main.hidden = !view.main;
      dom.main.textContent = view.main?.label || '';
      dom.ports.hidden = !view.ports;
      dom.preview.hidden = !view.preview;
      dom.refresh.hidden = !session || view.main?.action === 'refresh';
      dom.disconnect.hidden = !session && !mac;
      for (const item of [dom.main, dom.ports, dom.refresh, dom.dialog, dom.disconnect]) item.disabled = stageBusy;
    }
    // app.js vẽ lại trang: thông báo cũ không còn đúng với thông số mới.
    function renderStage() {
      if (!stageBusy) stageNote = undefined;
      drawStage();
    }
    function sayStage(page, text) {
      stageNote = {page, text};
      drawStage();
    }
    // Khóa nút, bỏ kết quả đến muộn (đã ngắt hoặc đổi dự án), luôn đọc lại trạng thái thật.
    // Trả về true khi thao tác và lần đọc lại đều thành công.
    async function stageTask(page, text, task) {
      const mine = session;
      if (!mine || stageBusy) return false;
      const run = ++stageRun;
      const current = () => run === stageRun && session === mine;
      const report = message => { if (current()) sayStage(page, message); };
      stageBusy = true;
      report(text);
      let message = '';
      let ok = true;
      try {
        message = await task(mine.auth, current, report);
      } catch (error) {
        ok = false;
        message = String(error?.message || error);
      }
      if (!current()) return false;
      try {
        const router = await invoke('setup_state', {auth: mine.auth});
        if (!current()) return false;
        mine.router = router;
      } catch (error) {
        if (!current()) return false;
        ok = false;
        mine.router = undefined;
        message = [message, String(error?.message || error)].filter(Boolean).join(' ');
      }
      stageBusy = false;
      sayStage(page, message || '');
      return ok;
    }
    const readStage = () => stageTask(currentPage?.(), 'Đang đọc trạng thái router…', async () => '');
    function connectSession(auth, routerMac) {
      stageRun++;
      stageBusy = false;
      session = {auth, router: undefined, mac: routerMac};
      return readStage();
    }
    // PPPoE quay số và DHCP mất vài giây: thử lại trước khi kết luận.
    async function verifyWans(auth, current, report) {
      let text = '';
      for (let attempt = 1; attempt <= VERIFY_TRIES && current(); attempt++) {
        report('Đang ping 8.8.8.8 qua từng WAN (lần ' + attempt + '/' + VERIFY_TRIES + ')… ' + text);
        try {
          const checks = await invoke('setup_verify', {auth});
          text = setup.checkText(checks);
          if (current()) session.checks = text;
          if (checks.length && checks.every(check => check.ok)) return text;
        } catch (error) {
          text = String(error?.message || error);
        }
        if (attempt < VERIFY_TRIES && current()) await pause(VERIFY_MS);
      }
      return 'Đã nạp WAN nhưng chưa phải mọi đường đều có Internet. ' + text;
    }
    async function finishStage(page, ok) {
      if (ok && setup.pageDone(session?.router, page)) leavePage?.(page);
    }
    async function applyStage(page) {
      const router = session?.router;
      if (!router || stageBusy) return;
      const {step} = setup.STAGES[page];
      const name = 'trang ' + setup.pageName(page);
      const project = stageProject(router);
      const result = window.MTCore.stageScripts(project, step);
      if (result.errors.length) {
        sayStage(page, 'Chưa nạp được: ' + result.errors.join(' '));
        return;
      }
      if (!confirmApply(name, project, router, step, result)) return;
      const ok = await stageTask(page, 'Đang kiểm tra điều kiện và gửi cấu hình…', async (auth, current, report) => {
        await sendParts(auth, step, result.parts, 'Đang nạp', seen => seen.stages?.[setup.STAGES[page].key] || {state: 'none'}, report, current);
        if (page !== 1) return 'Đã nạp ' + name + '.';
        return verifyWans(auth, current, report);
      });
      return finishStage(page, ok);
    }
    async function verifyStage(page) {
      return finishStage(page, await stageTask(page, 'Đang kiểm tra Internet…', verifyWans));
    }
    function cancelLan() {
      lanRun++;
      lanSay('Đã hủy chờ. Router vẫn tiếp tục chạy phần đã gửi; bấm "Thử lại" để đọc trạng thái.', 'stopped');
    }
    function usePorts() {
      if (mac) {
        if (!lanBusy()) adoptPorts(true);
        return;
      }
      const router = session?.router;
      if (!router || stageBusy) return;
      const ports = setup.wanPorts(state(), router);
      if (ports.some(port => !port)) {
        sayStage(currentPage(), 'Router không còn đủ cổng ngoài bridge-LAN cho ' + ports.length + ' WAN. Giảm số WAN, hoặc reset rồi cài lại LAN với ít cổng hơn.');
        return;
      }
      if (!confirm('Đổi dự án sang danh sách cổng của router?\nCổng: ' + router.ports.join(', ') + '\nWAN: ' + ports.join(', '))) return;
      setPorts?.(router.ports, ports);
    }
    function previewStage() {
      const {code, preview} = stageDom;
      if (!code.hidden) return hidePreview();
      const router = session?.router;
      const result = window.MTCore.stageScripts(router ? stageProject(router) : state(), setup.STAGES[currentPage()].step);
      code.textContent = result.errors.length ? 'Chưa sinh được lệnh:\n' + result.errors.join('\n')
        : redact(result.parts.map(part => '# ' + part.title + '\n' + part.script.replaceAll('\r\n', '\n')).join('\n'));
      code.hidden = false;
      preview.textContent = 'Ẩn lệnh';
    }
    function hidePreview() {
      if (!stageDom) return;
      stageDom.code.hidden = true;
      stageDom.code.textContent = '';
      stageDom.preview.textContent = 'Xem lệnh sẽ nạp';
    }
    function openSetupFromStage() {
      openSetup(session.auth);
    }
    function runStage() {
      const view = stageNow();
      if (stageBusy || !view?.main) return;
      return {
        connect: () => openConnect(true),
        lanApply: applyLan,
        lanRetry: watchLan,
        refresh: readStage,
        deviceMode: () => openMode(session.auth, session.mac),
        dialog: openSetupFromStage,
        apply: () => applyStage(view.page),
        verify: () => verifyStage(view.page),
        page: () => openPage?.(view.main.page),
        next: () => leavePage?.(view.page)
      }[view.main.action]();
    }
    // Đóng hộp thoại nạp rồi tới trang cần làm tiếp.
    byId('studioSetupWizard').onclick = () => {
      dialog.close();
      openWizard();
      if (session && !session.router) return readStage();
    };

    byId('studioStep3').onclick = () => runStep(3);
    byId('studioStep4').onclick = () => runStep(4);
    byId('studioVerifyWan').onclick = () => setupTask('Đang ping 8.8.8.8 qua từng WAN…',
      async auth => {
        const text = setup.checkText(await invoke('setup_verify', {auth}));
        if (session?.auth === auth) session.checks = text;
        return text;
      });
    byId('studioSetupVpn').onclick = () => {
      if (setupBusy) return;
      const snapshot = projectSnapshot();
      const name = snapshot.data.meta.project.trim();
      const previous = projects().find(record => record.data.meta.project.toLowerCase() === name.toLowerCase());
      if (previous?.remote) {
        setupStatus('Dự án này đã có VPN. Mở "Dự án" rồi chọn "Quản trị" để kết nối.');
        return;
      }
      const options = {
        endpoint: byId('studioVpnEndpoint').value.trim(),
        port: Number(byId('studioVpnListen').value),
        routerIp: byId('studioVpnRouterIp').value.trim()
      };
      if (projects().some(record => record.remote?.routerIp === options.routerIp)) {
        setupStatus('Dải đường hầm đã được dùng trong dự án khác.');
        return;
      }
      if (!confirm('Thêm WireGuard vào router: interface, peer, rule cho cổng UDP ' + options.port + ' và IP VPN trong api-ssl?')) return;
      return setupTask('Đang cấu hình WireGuard…', async (auth, current) => {
        const result = await invoke('setup_wireguard', {auth, options, confirmed: true});
        // Router và khóa đã đổi: lưu dự án ngay cả khi người dùng đã đóng hộp thoại.
        const record = {...previous, ...snapshot, id: previous?.id || crypto.randomUUID(), routerUser: auth.username, remote: {...result.profile, managed: true}};
        try {
          saveRemoteRecord(record);
        } catch {
          // Không lưu được hồ sơ thì khóa trên máy không còn lối dùng: bỏ, và chỉ cách gỡ trên router.
          await invoke('vpn_disconnect', {id: result.profile.id, remove: true}).catch(() => {});
          return 'Router đã cấu hình WireGuard nhưng không lưu được dự án trên máy, nên khóa đã bị bỏ. Trong WinBox, xóa các mục có comment studio-' + result.profile.id + ' rồi làm lại.';
        }
        if (!current()) return;
        vpnRecordId = record.id;
        byId('studioSetupVpnOpen').hidden = false;
        return ['Đã bật WireGuard và lưu dự án ' + name + '.', ...result.warnings].join(' ');
      });
    };
    byId('studioSetupVpnOpen').onclick = () => {
      const record = projects().find(item => item.id === vpnRecordId);
      if (record) openRemote(record);
    };
    const netwatchAccount = () => ({username: byId('studioNwUser').value.trim(), password: byId('studioNwPassword').value});
    byId('studioNwList').onclick = () => {
      if (setupBusy) return;
      const account = netwatchAccount();
      return setupTask('Đang đăng nhập NetWatch…', async (auth, current) => {
        const list = await invoke('netwatch_projects', {account});
        if (!current()) return;
        nwProjects = list;
        const name = byId('studioNwName').value.trim().toLowerCase();
        renderNetwatchProjects(list.find(item => item.name.toLowerCase() === name)?.id || '');
        return 'NetWatch có ' + list.length + ' dự án.';
      });
    };
    byId('studioNwInstall').onclick = () => {
      if (setupBusy) return;
      const account = netwatchAccount();
      if (!account.username || !account.password) {
        setupStatus('Nhập tài khoản và mật khẩu NetWatch.');
        return;
      }
      const request = {
        projectId: byId('studioNwProject').value, name: byId('studioNwName').value.trim(),
        model: byId('studioNwModel').value, mode: byId('studioNwMode').value,
        replace: false, caPem: byId('studioNwCa').value
      };
      if (!confirm('Cài NetWatch? Danh sách WAN của dự án NetWatch sẽ được thay bằng WAN của router, và router sẽ gửi thông tin mạng lên máy chủ mỗi 30–60 giây.')) return;
      return setupTask('Đang tạo bộ cài và đưa lên router…', async (auth, current) => {
        let outcome = await invoke('setup_netwatch', {auth, account, request, confirmed: true});
        if (current() && outcome.status === 'needsReplace') {
          if (!confirm('Dự án đã có khóa kết nối. Tạo khóa mới? Router đang dùng khóa cũ sẽ ngừng gửi dữ liệu.')) {
            return setup.netwatchMessage(outcome.status);
          }
          outcome = await invoke('setup_netwatch', {auth, account, request: {...request, projectId: outcome.projectId, replace: true}, confirmed: true});
        }
        return setup.netwatchMessage(outcome.status);
      });
    };
    function setTelnetBusy(busy) {
      telnetBusy = busy;
      byId('studioPrecheck').disabled = busy || !selected || !discovery.canConnect(selected);
      byId('studioResumeSubmit').disabled = busy;
    }
    function renderSelected() {
      const router = selected;
      byId('studioFoundTitle').textContent = router.identity || 'Router chưa đặt tên';
      byId('studioFoundInfo').textContent = [router.board, 'RouterOS ' + router.version, 'MAC ' + router.mac,
        router.port ? 'máy tính đang cắm vào cổng ' + discovery.portName(router.port) : ''].filter(Boolean).join(' · ');
      const wanPorts = state().wan.map(wan => wan.port);
      byId('studioFoundWarnings').replaceChildren(...discovery.warnings(router, wanPorts)
        .map(warning => line(warning.text, 'callout ' + (warning.level === 'danger' ? 'danger' : 'warn'))));
      setTelnetBusy(telnetBusy);
    }
    // Thử mở cổng MAC-Telnet, không khóa ô nhập. Các lần thử nối đuôi nhau, chỉ hiện lần cuối.
    function probe() {
      const router = selected;
      const run = loginRun;
      if (!discovery.canConnect(router)) { setText('studioProbeStatus', ''); return; }
      const show = text => { if (run === loginRun && selected && sighting(selected) === sighting(router)) setText('studioProbeStatus', text); };
      show('Đang thử mở MAC-Telnet qua cổng này…');
      probing = probing.then(async () => {
        if (run !== loginRun) return;
        try {
          await invoke('router_probe', {selection: selectionOf(router)});
          show('Cổng này cho phép quản trị qua MAC-Telnet.');
        } catch (error) {
          show('Không mở được MAC-Telnet. Có thể đang cắm vào cổng WAN bị chặn: hãy chuyển sang cổng LAN. ' + String(error?.message || error));
        }
      });
    }
    function selectRouter(router) {
      if (phase === 3) return;
      setPhase(3);
      selected = router;
      byId('studioFoundForm').reset();
      for (const id of ['studioLostStatus', 'studioPrecheckStatus']) setText(id, '');
      byId('studioPrecheckResult').replaceChildren();
      byId('studioReset').hidden = true;
      renderSelected();
      byId('studioFoundPassword').focus();
      probe();
    }
    // Đăng nhập xong: giữ phiên MAC, đóng hộp thoại và mở trang LAN.
    function enterWizard(router, auth, report, installed) {
      forget();
      mac = {router, auth, ports: report.ports, hardware: report.hardware};
      setRouter?.({board: report.board || router.board, version: report.version, ports: report.ports.filter(setup.validPort)});
      dialog.close();
      if (!installed) adoptPorts();
      openPage?.(2);
      if (installed) watchLan();
    }
    byId('studioFoundForm').onsubmit = async event => {
      event.preventDefault();
      if (telnetBusy || !selected || !discovery.canConnect(selected)) return;
      // Đóng hộp thoại, quay lại hay đổi dự án sẽ đổi thế hệ: kết quả đến muộn bị bỏ.
      const run = loginRun;
      const router = selected;
      const auth = {username: byId('studioFoundUser').value.trim(), password: byId('studioFoundPassword').value};
      const login = {selection: selectionOf(router), ...auth};
      const say = text => setText('studioPrecheckStatus', text);
      const result = byId('studioPrecheckResult');
      result.replaceChildren();
      byId('studioReset').hidden = true;
      setTelnetBusy(true);
      say('Đang đăng nhập và đọc cấu hình router…');
      try {
        await probing;
        if (run !== loginRun) return;
        const report = await invoke('router_precheck', login);
        if (run !== loginRun) return;
        if (!report.versionOk) {
          say('Cần RouterOS từ 7.17. Hãy nâng cấp router trước.');
          return;
        }
        if (!report.leftovers.length) return enterWizard(router, auth, report);
        // Router đã làm Bước 1 cũng có "cấu hình cũ": đọc dấu để tiếp tục đúng chỗ.
        const lan = await invoke('lan_status', login).catch(() => null);
        if (run !== loginRun) return;
        if (!lan) {
          // Lỗi tạm thời thì chưa biết router ở trạng thái nào: không được gợi ý reset.
          say('Đã đăng nhập nhưng chưa đọc được trạng thái Bước 1. Nhập lại mật khẩu rồi bấm "Đăng nhập" để kiểm tra lại.');
        } else if (['done', 'running', 'failed'].includes(lan.phase)) {
          return enterWizard(router, auth, report, true);
        } else {
          say('Router còn cấu hình cũ, cần reset No Default Configuration trước khi nạp mới.');
          result.append(...report.leftovers.map(item => line(item.label + ': ' + item.count)));
          byId('studioReset').hidden = false;
        }
      } catch (error) {
        if (run === loginRun) say(String(error?.message || error));
      } finally {
        // Đang gõ lại cho router khác thì không xóa.
        if (run === loginRun) byId('studioFoundPassword').value = '';
        setTelnetBusy(false);
        if (run === loginRun && dialog.open) byId('studioFoundPassword').focus();
      }
    };
    const copyReset = () => copyScript('/system reset-configuration no-defaults=yes\n');
    for (const id of ['studioResetCopy', 'studioPrepareCopy']) byId(id).onclick = copyReset;
    byId('studioPrepared').onclick = () => {
      skipped = undefined;
      startScan(2);
      byId('studioScanTitle').focus();
    };
    byId('studioScanBack').onclick = () => startScan(1);
    byId('studioResetBack').onclick = () => startScan(1);
    byId('studioFoundBack').onclick = () => {
      skipped = selected && sighting(selected);
      startScan(2);
      byId('studioScanTitle').focus();
    };
    dialog.addEventListener('close', () => {
      stopScan();
      loginRun++;
      modeRun++;
      // Đang chờ bấm nút thì giữ lại để mở ra xem tiếp; đang chờ đăng nhập thì bỏ.
      if (!mode?.sentAt) mode = undefined;
      byId('studioModePassword').value = '';
      resetSetup();
    });
    dialog.querySelector('.studio-close').addEventListener('submit', stopScan);
    // `again`: đang làm dở mà mất phiên; router của dự án đã cài LAN thì mở sẵn mục đăng nhập lại.
    function openConnect(again = false) {
      if (stageBusy || lanBusy()) {
        toast('Đang làm việc với router. Đợi xong hoặc bấm "Hủy chờ" trước.');
        return;
      }
      renderResume();
      byId('studioResumeBox').open = again && resumeList.some(item => item.project === state().meta.project);
      setText('studioResumeStatus', '');
      setText('studioPrepareStatus', '');
      byId('studioScanAdapters').textContent = '';
      show('discovery');
      startScan(1);
    }
    button('desktopDiscover', 'Tìm router').onclick = () => openConnect();

    function setManaged(connection) {
      managed = connection;
      const isManaged = Boolean(connection);
      const fields = ['studioHost','studioPort','studioUser','studioPassword','studioTlsName','studioCa'];
      for (const id of fields) byId(id).readOnly = isManaged;
      byId('studioTls').disabled = isManaged;
      byId('studioTlsOptions').hidden = isManaged || !byId('studioTls').checked;
      byId('studioCaFile').disabled = isManaged;
      byId('studioManagedSummary').hidden = !isManaged;
      byId('studioManagedBack').hidden = !isManaged;
      byId('studioRouterStatus').textContent = '';
      byId('studioRouterResult').replaceChildren();
      byId('studioPppEditor').hidden = true;
      byId('studioPassword').value = '';
      loadedRouter = undefined;
    }
    function openManaged(record, connection, router) {
      managedRecord = record;
      setManaged(connection);
      byId('studioRouterTitle').textContent = 'Quản trị · ' + record.data.meta.project;
      byId('studioManagedSummary').textContent = 'VPN đã kết nối · ' + router.identity + ' · RouterOS ' + router.version;
      byId('studioHost').value = connection.host;
      byId('studioPort').value = connection.port;
      byId('studioUser').value = connection.username;
      byId('studioTls').checked = true;
      byId('studioPlainHint').hidden = true;
      byId('studioBackupOptions').hidden = false;
      show('router');
    }
    byId('studioManagedBack').onclick = () => {
      setManaged(undefined);
      if (managedRecord) openRemote(managedRecord);
    };
    button('desktopRouter', 'RouterOS').onclick = () => {
      const wasManaged = byId('studioHost').readOnly;
      setManaged(undefined);
      if (wasManaged) {
        byId('studioRouterForm').reset();
        byId('studioTls').onchange();
      }
      byId('studioRouterTitle').textContent = 'Kết nối RouterOS';
      show('router');
    };
    byId('studioRollbackArm').onclick = () => {
      const random = crypto.getRandomValues(new Uint8Array(8));
      const token = Array.from(random, byte => byte.toString(16).padStart(2,'0')).join('');
      copyScript(window.MTRollback.arm(Number(byId('studioRollbackTime').value),token));
    };
    byId('studioRollbackConfirm').onclick = () => copyScript(window.MTRollback.confirm());
    const tls = byId('studioTls');
    const editor = byId('studioPppEditor');
    let loadedRouter;
    let pppProfiles = [];
    let subscriberId = null;
    function openSubscriber(row) {
      subscriberId = row?.['.id'] || null;
      byId('studioPppName').value = row?.name || '';
      byId('studioPppComment').value = row?.comment || '';
      byId('studioPppPassword').value = '';
      byId('studioPppDisabled').checked = ['true','yes'].includes(row?.disabled);
      const profile = byId('studioPppProfile');
      profile.replaceChildren(...pppProfiles.map(name => new Option(name,name)));
      if (row) profile.value = row.profile;
      editor.hidden = false;
      byId('studioPppName').focus();
    }
    byId('studioCaFile').onchange = async event => {
      const file = event.target.files[0];
      event.target.value = '';
      if (!file) return;
      try {
        if (file.size > 32768) throw new Error('Tệp CA vượt 32 KB.');
        const pem = (await file.text()).trim();
        if (!/^-----BEGIN CERTIFICATE-----\s+[A-Za-z0-9+/=\s]+-----END CERTIFICATE-----$/.test(pem)) {
          throw new Error('Chọn một chứng chỉ CA công khai dạng PEM (.crt hoặc .pem).');
        }
        byId('studioCa').value = pem;
        byId('studioRouterStatus').textContent = 'Đã nạp chứng chỉ CA.';
      } catch (error) {
        byId('studioRouterStatus').textContent = String(error.message || error);
      }
    };
    tls.onchange = () => {
      byId('studioPort').value = tls.checked ? '8729' : '8728';
      byId('studioTlsOptions').hidden = !tls.checked;
      byId('studioPlainHint').hidden = tls.checked;
      byId('studioBackupOptions').hidden = !tls.checked;
      editor.hidden = true;
      loadedRouter = undefined;
      byId('studioRouterResult').replaceChildren();
    };
    byId('studioRouterForm').onsubmit = async event => {
      event.preventDefault();
      const action = event.submitter?.value || 'info';
      const form = event.currentTarget;
      const controls = Array.from(form.querySelectorAll('button'));
      if (controls.some(control => control.disabled)) return;
      if (!tls.checked && !confirm('API thường truyền mật khẩu dạng rõ. Chỉ tiếp tục trên mạng quản trị tin cậy.')) return;
      const val = id => byId(id).value;
      const connection = managed || {
        host: val('studioHost').trim(), port: Number(val('studioPort')), username: val('studioUser'),
        password: val('studioPassword'), tls: tls.checked, tlsName: val('studioTlsName'), caPem: val('studioCa')
      };
      const routerId = JSON.stringify([connection.host, connection.port, connection.username, connection.tls, connection.tlsName, connection.caPem]);
      if (action === 'ppp-save' && (!connection.tls || loadedRouter !== routerId)) {
        byId('studioRouterStatus').textContent = 'Hãy tải lại danh sách thuê bao từ router này trước khi sửa.';
        return;
      }
      const backup = {name: val('studioBackupName').trim(), password: val('studioBackupPassword')};
      const status = byId('studioRouterStatus');
      const result = byId('studioRouterResult');
      if (action !== 'ppp-save') editor.hidden = true;
      if (action !== 'ppp-save') result.replaceChildren();
      controls.forEach(control => control.disabled = true);
      status.textContent = 'Đang chờ RouterOS phản hồi…';
      try {
        if (action === 'backup') {
          const file = await invoke('router_backup', {connection, backup});
          status.textContent = 'Đã tạo ' + file + ' trong mục Files của router.';
          byId('studioBackupPassword').value = '';
        } else if (action === 'ppp' || action === 'ppp-save') {
          if (action === 'ppp-save') {
            const subscriber = {
              id:subscriberId, name:val('studioPppName').trim(), password:val('studioPppPassword'),
              profile:val('studioPppProfile'), comment:val('studioPppComment'), disabled:byId('studioPppDisabled').checked
            };
            await invoke('ppp_save', {connection, subscriber});
            byId('studioPppPassword').value = '';
            editor.hidden = true;
            status.textContent = 'Đã lưu thuê bao. Đang tải lại danh sách…';
          }
          result.replaceChildren();
          const records = await invoke('ppp_subscribers', {connection});
          status.textContent = (action === 'ppp-save' ? 'Đã lưu. ' : '') + 'Thuê bao PPPoE: ' + records.length;
          if (connection.tls) {
            pppProfiles = await invoke('ppp_profiles', {connection});
            loadedRouter = routerId;
            const add = document.createElement('button');
            add.className = 'btn btn-outline btn-small';
            add.textContent = 'Thêm thuê bao';
            add.onclick = () => openSubscriber();
            result.append(add);
          }
          const list = document.createElement('ul');
          for (const row of records) {
            const item = document.createElement('li');
            item.textContent = [row.name, row.profile, ['true','yes'].includes(row.disabled) ? 'Tạm khóa' : 'Bật', row.comment].filter(Boolean).join(' · ');
            if (connection.tls && row['.id']) {
              const edit = document.createElement('button');
              edit.className = 'btn btn-outline btn-small';
              edit.textContent = 'Sửa';
              edit.onclick = () => openSubscriber(row);
              item.append(' ',edit);
            }
            list.append(item);
          }
          result.append(list);
        } else {
          const router = await invoke('router_info', {connection});
          status.textContent = [router.identity, 'RouterOS ' + router.version, router.board, 'Uptime ' + router.uptime].join(' · ');
        }
      } catch (error) {
        status.textContent = String(error);
      } finally {
        controls.forEach(control => control.disabled = false);
      }
    };
    function clearCredentials() {
      managed = undefined;
      for (const id of ['studioRemotePassword','studioPassword','studioBackupPassword','studioPppPassword','studioFoundPassword','studioResumePassword','studioNwPassword']) byId(id).value = '';
    }
    dialog.querySelector('.studio-close').addEventListener('submit', clearCredentials);
    dialog.addEventListener('close', clearCredentials);
    const update = byId('updateCheckButton');
    update.hidden = true;
    const panel = byId('updatePanel');
    panel.innerHTML = '<div class="update-title">Cập nhật ứng dụng<button id="studioUpdateClose" type="button" aria-label="Đóng">×</button></div><p id="studioUpdateStatus"></p><progress id="studioUpdateProgress" hidden></progress><button class="btn btn-primary btn-small" id="studioUpdateInstall" hidden>Tải và cài đặt</button>';
    byId('studioUpdateClose').onclick = () => { panel.hidden = true; };
    const updateStatus = byId('studioUpdateStatus');
    const install = byId('studioUpdateInstall');
    const progressBar = byId('studioUpdateProgress');
    let busy = false;
    async function checkUpdate(quiet) {
      if (busy) return;
      busy = true;
      install.hidden = true;
      progressBar.hidden = true;
      if (!quiet) {
        panel.hidden = false;
        updateStatus.textContent = 'Đang kiểm tra phiên bản…';
      }
      try {
        const version = await invoke('update_check');
        if (version) {
          panel.hidden = false;
          updateStatus.textContent = 'Đã có phiên bản ' + version + '. Lưu dự án trước khi cài đặt.';
          install.dataset.version = version;
          install.hidden = false;
        } else if (!quiet) updateStatus.textContent = 'Đang dùng phiên bản mới nhất của kênh thử nghiệm.';
      } catch (error) {
        if (!quiet) updateStatus.textContent = String(error);
      } finally { busy = false; }
    }
    install.onclick = async () => {
      if (busy) return;
      busy = true;
      install.disabled = true;
      progressBar.hidden = false;
      progressBar.removeAttribute('value');
      updateStatus.textContent = 'Đang tải bản cập nhật…';
      const progress = new window.__TAURI__.core.Channel();
      progress.onmessage = data => {
        if (data.total) {
          progressBar.max = data.total;
          progressBar.value = data.downloaded;
          updateStatus.textContent = 'Đang tải ' + Math.min(100, Math.round(data.downloaded / data.total * 100)) + '%';
        }
      };
      try {
        await invoke('update_install', {version:install.dataset.version, progress});
        updateStatus.textContent = 'Đã chuyển bản cập nhật cho bộ cài.';
        install.hidden = true;
      } catch (error) {
        updateStatus.textContent = String(error);
      } finally {
        busy = false;
        install.disabled = false;
        progressBar.hidden = true;
      }
    };
    invoke('update_available').then(available => {
      update.hidden = !available;
      if (!available) return;
      update.onclick = () => checkUpdate(false);
      checkUpdate(true);
    }).catch(() => {});
    this.finish = finish;
    this.renderStage = renderStage;
    this.stageEdited = () => { hidePreview(); drawStage(); };
    this.stageDone = page => setup.pageDone(session?.router, page);
    this.forget = forget;
    // Trình hướng dẫn chỉ mở khi đã có phiên với router.
    this.begin = () => (mac || session ? openPage?.(2) : openConnect());
  }
};
