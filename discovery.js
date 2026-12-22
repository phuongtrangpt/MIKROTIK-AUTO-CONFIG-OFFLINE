'use strict';

// Logic thuần cho màn hình chọn router: gộp kết quả quét và đưa ra cảnh báo. Không đụng DOM.
(function (root) {
  const KEEP_MS = 15000;

  const key = router => router.adapterMac + '|' + router.mac;

  // Cổng nằm trong bridge được RouterOS báo dạng "bridge/ether2".
  const portName = port => String(port || '').split('/').pop();

  function versionSupported(version) {
    const match = /^(\d+)\.(\d+)/.exec(String(version || '').trim());
    if (!match) return false;
    const major = Number(match[1]);
    return major > 7 || (major === 7 && Number(match[2]) >= 17);
  }

  // Giữ router thêm một lúc để danh sách không nhấp nháy khi một gói trả lời bị rơi.
  function merge(known, routers, now) {
    const next = new Map(known);
    for (const router of routers) next.set(key(router), {router, seen: now});
    for (const [id, entry] of next) if (now - entry.seen > KEEP_MS) next.delete(id);
    return next;
  }

  function sorted(known) {
    return Array.from(known.values(), entry => entry.router)
      .sort((a, b) => key(a) < key(b) ? -1 : key(a) > key(b) ? 1 : 0);
  }

  // `wanPorts` là các cổng đang được chọn làm WAN trong dự án.
  function warnings(router, wanPorts = []) {
    const list = [];
    const port = portName(router.port);
    if (!router.wired) {
      list.push({level: 'danger', text: 'Router được thấy qua Wi-Fi. Cài đặt lần đầu chỉ làm khi cắm dây mạng thẳng vào router.'});
    }
    if (!versionSupported(router.version)) {
      list.push({level: 'danger', text: 'Cần RouterOS từ 7.17. Hãy nâng cấp router trước.'});
    }
    if (router.ip) {
      list.push({level: 'warn', text: 'Router đã có địa chỉ IP ' + router.ip + ', có thể còn cấu hình cũ. Hãy kiểm tra bên dưới.'});
    }
    if (port && wanPorts.includes(port)) {
      list.push({level: 'warn', text: 'Máy tính đang cắm vào ' + port + ', cổng được chọn làm WAN trong dự án. Hãy chuyển sang một cổng LAN.'});
    } else if (port === 'ether1') {
      list.push({level: 'warn', text: 'ether1 thường là cổng WAN và bị cấu hình mặc định chặn quản trị. Nên cắm vào cổng LAN, ví dụ ether2.'});
    }
    return list;
  }

  const canConnect = router => router.wired && versionSupported(router.version);

  const api = {KEEP_MS, key, portName, versionSupported, merge, sorted, warnings, canConnect};
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.MTDiscovery = api;
})(typeof window !== 'undefined' ? window : globalThis);
