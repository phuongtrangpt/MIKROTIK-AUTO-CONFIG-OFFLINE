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

  // Kiểu cổng theo default-name, dùng khi router không trả phần cứng chi tiết.
  const kindOf = name => /^qsfp/i.test(name) ? 'qsfp' : /^sfp28/i.test(name) ? 'sfp28'
    : /^sfp(-sfp)?plus/i.test(name) ? 'sfpPlus' : /^sfp/i.test(name) ? 'sfp' : /^combo/i.test(name) ? 'combo' : 'copper';
  const SFP_ORDER = ['sfpPlus', 'sfp', 'combo', 'sfp28', 'qsfp'];

  // Cổng SFP sắp vào bridge-LAN phải được nói rõ: nối nhà mạng vào đó là hở cả mạng LAN.
  function sfpWarning(ports, lan) {
    const list = ports.filter(port => port.kind !== 'copper' && lan.includes(port.name)).map(port => port.name);
    return list.length ? 'Cổng SFP sẽ vào LAN: ' + list.join(', ') +
      '. Không cắm cáp nhà mạng (Internet) vào các cổng này: router chưa có firewall.' : '';
  }

  // Chia WAN/LAN từ danh sách cổng thật. Chỉ là gợi ý: backend vẫn tự kiểm tra lại.
  // Mặc định giữ cổng WAN của dự án (ether1, ether2) và LAN từ ether3. Router có dưới 3 cổng
  // đồng (ví dụ CCR2004-1G-12S+2XS): cổng máy tính giữ LAN, WAN chuyển sang SFP+.
  function splitPorts(ports, {wanPorts = [], excluded = [], selected, connected} = {}) {
    const names = ports.map(port => port.name);
    const copper = ports.filter(port => port.kind === 'copper');
    const few = copper.length < 3;
    const keep = port => names.includes(port) && !(few && port === connected);
    const wan = wanPorts.map((port, i) => keep(port) && wanPorts.indexOf(port) === i ? port : '');
    const others = ports.filter(port => port.kind !== 'copper')
      .sort((a, b) => SFP_ORDER.indexOf(a.kind) - SFP_ORDER.indexOf(b.kind));
    const candidates = [...copper, ...others].map(port => port.name)
      .filter(port => port !== connected && !excluded.includes(port) && !wan.includes(port));
    wan.forEach((port, i) => { if (!port) wan[i] = candidates.shift() || ''; });
    // LAN tính theo WAN đề xuất; khi đề xuất khác dự án thì người dùng phải đồng ý trước khi cài.
    const allowed = names.filter(port => !wan.includes(port) && !excluded.includes(port));
    let lan;
    if (selected) lan = allowed.filter(port => selected.includes(port));
    else if (few) lan = allowed;
    else lan = allowed.filter(name => {
      const port = ports.find(item => item.name === name);
      return Number(/^ether(\d+)$/.exec(port.defaultName)?.[1]) >= 3;
    });
    // Cổng đang cắm máy tính luôn là LAN untagged.
    if (allowed.includes(connected) && !lan.includes(connected)) lan.push(connected);
    const notes = [];
    const changed = wan.some((port, i) => port !== wanPorts[i]);
    if (changed) {
      notes.push('Cổng WAN của dự án không hợp với router này. Đề xuất: ' +
        wan.map((port, i) => 'WAN ' + (i + 1) + ' = ' + (port || 'không còn cổng')).join(', ') + '.');
    }
    if (wan.includes(connected)) notes.push('Máy tính đang cắm vào cổng WAN ' + connected + ': chuyển dây sang một cổng LAN.');
    if (others.some(port => !wan.includes(port.name) && !lan.includes(port.name))) {
      notes.push('Cổng SFP chưa được gán. Chỉ đánh dấu vào LAN khi cổng đó không nối ra Internet.');
    }
    const inLan = sfpWarning(ports, lan);
    if (inLan) notes.push(inLan);
    if (!allowed.length) notes.push('Không còn cổng LAN: giảm số WAN hoặc đổi cổng WAN.');
    return {wan, lan, notes, changed, hasLan: allowed.length > 0};
  }

  // Cổng kèm kiểu; router không trả phần cứng chi tiết thì đoán theo tên.
  const detectedPorts = (names, hardware) => hardware?.ports?.length
    ? hardware.ports
    : names.map(name => ({name, defaultName: name, kind: kindOf(name)}));

  // Yêu cầu Bước 1 lấy từ trang LAN. Có lỗi thì chưa cho nạp; backend vẫn kiểm tra lại.
  function pagePlan({project, lanPorts, pool, errors = [], router, noPassword}) {
    const {lan} = project;
    const request = {
      gateway: lan.gateway.trim(), poolStart: lan.poolStart.trim() || pool.start, poolEnd: lan.poolEnd.trim() || pool.end,
      lease: lan.lease, wanPorts: project.wan.map(wan => wan.port), ports: lanPorts
    };
    const list = [...errors];
    const missing = [...new Set([...request.wanPorts, ...lanPorts])].filter(port => !router.ports.includes(port));
    if (missing.length) list.push('Router không có cổng ' + missing.map(port => port || '(trống)').join(', ') + '. Bấm "Dùng cổng thật của router", hoặc giảm số WAN.');
    // Hai WAN trùng cổng thì cổng còn lại lọt vào bridge-LAN, về sau phải reset mới lấy ra được.
    if (new Set(request.wanPorts).size !== request.wanPorts.length) list.push('Các WAN đang trùng cổng: chọn mỗi WAN một cổng riêng, hoặc giảm số WAN.');
    if (!lanPorts.length) list.push('Không còn cổng LAN: giảm số WAN hoặc đổi cổng WAN.');
    const inWan = request.wanPorts.includes(router.connected);
    if (inWan) list.push('Máy tính đang cắm vào ' + router.connected + ', cổng được chọn làm WAN. Chuyển dây sang một cổng LAN rồi kết nối lại.');
    else if (router.connected && lanPorts.length && !lanPorts.includes(router.connected)) {
      list.push('Cổng máy tính đang cắm (' + router.connected + ') phải nằm trong bridge-LAN.');
    }
    const notes = [
      sfpWarning(router.detected, lanPorts),
      lan.dhcp ? '' : 'Dự án đang tắt DHCP LAN nhưng Bước 1 vẫn cài DHCP Server để máy tính nhận IP. Tắt sau trong WinBox nếu cần.',
      noPassword ? 'Tài khoản router chưa có mật khẩu: nên đặt mật khẩu trong WinBox trước khi cài.' : '',
      'Chưa cắm dây WAN (Internet) sau Bước 1: router chưa có firewall.'
    ].filter(Boolean);
    return {request, errors: list, notes, moveCable: inWan, ports: missing.length > 0 || new Set(request.wanPorts).size !== request.wanPorts.length || !lanPorts.includes(router.connected)};
  }

  const size = bytes => Number.isFinite(bytes) ? Math.round(bytes / 1048576 * 10) / 10 + ' MB' : 'không rõ';
  const OFFLOAD = {supported: 'giữ được Hardware Offload khi lọc VLAN', unsupported: 'mất Hardware Offload khi lọc VLAN'};
  function describeHardware(hardware) {
    if (!hardware) return [];
    const sfp = hardware.ports.filter(port => port.kind !== 'copper').map(port => port.name);
    return [
      'Phần cứng: ' + (hardware.board || 'không rõ') + ' · CPU ' + (hardware.architecture || 'không rõ') +
        ' · RAM trống ' + size(hardware.freeMemory) + '/' + size(hardware.totalMemory) +
        ' · Flash trống ' + size(hardware.freeFlash) + '/' + size(hardware.totalFlash),
      'Cổng: ' + (hardware.ports.length - sfp.length) + ' cổng đồng' + (sfp.length ? ', SFP: ' + sfp.join(', ') : '') +
        ' · Wi-Fi: ' + (hardware.wifiDriver ? 'gói ' + hardware.wifiDriver + ', ' + hardware.wifiRadios + ' card' : 'không có'),
      'Chip switch: ' + (hardware.switchChips.join(', ') || 'không đọc được') +
        (OFFLOAD[hardware.vlanOffload] ? ' · ' + OFFLOAD[hardware.vlanOffload] : ''),
      ...hardware.warnings
    ];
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
        ? result('nothing', 'Router chưa thay đổi gì: script không chạy. Bấm "Nạp LAN vào router" để làm lại.')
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

  const api = {STUCK_MS, START_MS, ADDRESS_MS, NO_WAN, kindOf, sfpWarning, splitPorts, detectedPorts, pagePlan, describeHardware, defaultPorts, begin, watch, renewMessage, projectPatch, doneMessage};
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.MTLanSetup = api;
})(typeof window !== 'undefined' ? window : globalThis);
