'use strict';

// Logic thuần cho màn hình Bước 1 (LAN, DHCP, API-SSL). Không đụng DOM, không gọi Rust.
// Kiểm tra đầu vào và sinh lệnh nằm ở backend (studio_routeros::lan_setup).
(function (root) {
  // Phần đang làm không đổi quá lâu thì coi như kẹt.
  const STUCK_MS = 150000;
  // Script đợi 3 giây rồi mới chạy; quá mốc này mà router chưa có gì thì script không chạy.
  const START_MS = 45000;
  // Tổng thời gian chờ máy tính nhận IP trước khi mời người dùng bấm "Thử lại".
  const ADDRESS_MS = 300000;

  // Mặc định: ether3 trở đi, không lấy cổng WAN hay cổng PPPoE riêng của dự án.
  // Dự án đã tự chọn cổng LAN thì dùng lựa chọn đó.
  function defaultPorts(routerPorts, {wanPorts = [], excluded = [], selected} = {}) {
    const allowed = routerPorts.filter(port => !wanPorts.includes(port) && !excluded.includes(port));
    if (selected) return allowed.filter(port => selected.includes(port));
    return allowed.filter(port => Number(/^ether(\d+)$/.exec(port)?.[1]) >= 3);
  }

  const begin = now => ({started: now, changed: now, part: undefined});

  // `status` là kết quả lan_status, hoặc null khi chưa vào lại được router.
  function watch(memory, status, now) {
    const result = (view, text, next = memory) => ({view, text, memory: next});
    if (!status) {
      return now - memory.changed > STUCK_MS
        ? result('lost', 'Không kết nối lại được router qua MAC-Telnet.')
        : result('wait', 'Đang kết nối lại router (phiên có thể đứt khi cổng vào bridge)…');
    }
    if (status.phase === 'done') return result('done', 'Router đã cấu hình xong LAN, DHCP và api-ssl.');
    if (status.phase === 'failed') return result('failed', 'Cấu hình bị lỗi ở phần: ' + status.part + '.');
    if (status.phase === 'foreign') return result('foreign', 'Router có bridge-LAN hoặc chứng chỉ không do ứng dụng tạo.');
    if (status.phase === 'notStarted') {
      return now - memory.started > START_MS
        ? result('nothing', 'Router chưa thay đổi gì: script không chạy. Bấm "Kiểm tra router" để làm lại.')
        : result('wait', 'Đang chờ router bắt đầu chạy script…');
    }
    const next = status.part === memory.part ? memory : {...memory, part: status.part, changed: now};
    return now - next.changed > STUCK_MS
      ? result('stuck', 'Cấu hình đang dở ở phần: ' + status.part + '.', next)
      : result('wait', 'Đang thực hiện: ' + status.part + '…', next);
  }

  // Sau Bước 1 router chưa có firewall.
  const NO_WAN = 'Chưa cắm dây WAN (Internet): router chưa có firewall.';

  // Giá trị đưa về dự án. `sent` là yêu cầu do chính lần lan_apply này gửi; khi tiếp tục
  // trên router đã cài từ trước thì không có, chỉ cập nhật gateway.
  function projectPatch(gateway, sent) {
    if (!sent) return {gateway};
    return {gateway, poolStart: sent.poolStart, poolEnd: sent.poolEnd, lease: sent.lease};
  }

  function doneMessage(verified) {
    return ['Hoàn tất Bước 1: máy tính có IP ' + verified.address + ', đăng nhập api-ssl tới ' +
      verified.gateway.split('/')[0] + ' thành công (' + verified.router.identity + ').',
      verified.dhcp === false ? 'DHCP CHƯA được kiểm vì card mạng đang đặt IP tĩnh: chuyển card sang tự động (DHCP) để thử.' : '',
      NO_WAN].filter(Boolean).join(' ');
  }

  const RENEW = {
    static: 'Card mạng đang đặt IP tĩnh nên không tự nhận IP mới. Vào Cài đặt Windows, chuyển card này sang tự động (DHCP).',
    failed: 'Không chạy được ipconfig /renew (có thể do thiếu quyền). Rút dây mạng rồi cắm lại.',
    renewed: 'Đã xin lại địa chỉ IP. Nếu chưa được, rút dây mạng rồi cắm lại.',
    ready: 'Máy tính đã nhận IP mới. Đang đăng nhập api-ssl…',
    staticReady: 'Card mạng đặt IP tĩnh trong dải mới nên DHCP chưa được kiểm. Đang đăng nhập api-ssl…'
  };
  const renewMessage = outcome => RENEW[outcome] || '';

  const api = {STUCK_MS, START_MS, ADDRESS_MS, NO_WAN, defaultPorts, begin, watch, renewMessage, projectPatch, doneMessage};
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.MTLanSetup = api;
})(typeof window !== 'undefined' ? window : globalThis);
