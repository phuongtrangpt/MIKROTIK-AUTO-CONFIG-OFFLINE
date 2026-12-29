'use strict';

// Logic thuần cho việc nạp cấu hình qua API-SSL (từng trang hoặc nạp gộp). Không đụng DOM, không gọi Rust.
// Sinh lệnh: core.js (stageScripts, setupScripts). Kiểm tra điều kiện an toàn: studio_routeros::setup.
(function (root) {
  // Tổng thời gian chờ (gồm lúc khởi động lại) và hạn bấm nút của RouterOS.
  const DEVICE_MODE_MS = 420000;
  const PRESS_MS = 300000;

  // Router vừa khởi động lại sau khi gửi lệnh: thời gian hoạt động ngắn hơn quãng đã chờ.
  // Bridge có thể đổi MAC sau khi khởi động lại nên nhận theo MAC hoặc IP gateway; chứng chỉ mới là bằng chứng khi đăng nhập.
  function rebooted(router, {gateway, mac, sentAt}, now) {
    const same = (mac && router.mac === mac) || (router.ip && router.ip === String(gateway).split('/')[0]);
    return Boolean(same) && router.uptime + 5 < (now - sentAt) / 1000;
  }
  function pressLeft(sentAt, now) {
    const seconds = Math.ceil((sentAt + PRESS_MS - now) / 1000);
    return seconds > 0 ? 'Còn ' + Math.floor(seconds / 60) + ':' + String(seconds % 60).padStart(2, '0') + ' để bấm nút' : 'Đã hết 5 phút bấm nút';
  }

  // Cùng quy tắc tên cổng với core.js. Tên có khoảng trắng hay ký tự lạ sẽ bị tách sai nên bỏ qua.
  const validPort = name => /^[A-Za-z][A-Za-z0-9_.-]{0,30}$/.test(name);
  function portWarnings(router) {
    const skipped = (router.ports || []).filter(name => !validPort(name));
    return skipped.length ? ['Bỏ qua cổng có tên không dùng được (khoảng trắng hoặc ký tự lạ): ' +
      skipped.map(name => '"' + name + '"').join(', ') + '. Đổi tên cổng trên router nếu cần dùng.'] : [];
  }

  // Cấu hình dự án ghép với cổng thật đọc từ router đã qua Bước 1.
  function projectFor(project, router) {
    const s = JSON.parse(JSON.stringify(project));
    s.meta.model = 'Tùy chỉnh';
    s.meta.customPorts = router.ports.filter(validPort).join(' ');
    const ppp = s.ppp.enabled
      ? (s.ppp.mode === 'ports' ? s.ppp.ports : s.ppp.mode === 'port' ? [s.ppp.port] : [])
      : [];
    s.lan.portMode = 'custom';
    s.lan.selectedPorts = router.bridgePorts.filter(port => validPort(port) && !ppp.includes(port));
    s.lan.gateway = router.gateway || s.lan.gateway;
    // DHCP LAN đã cài ở Bước 1.
    s.lan.poolStart = '';
    s.lan.poolEnd = '';
    return s;
  }

  const deviceReady = router => Boolean(router.deviceMode?.fetch && router.deviceMode?.scheduler);
  const complete = progress => progress.state === 'verified' || (progress.state === 'ok' && progress.part === progress.total);
  const resumable = progress => progress.state === 'none' || progress.state === 'sending' || (progress.state === 'ok' && progress.part < progress.total);

  // Mô-đun của từng trang; `old` là dấu của cách nạp gộp, `prior` là trang phải nạp trước.
  const STAGES = {
    0: {key: 'system', step: 31, old: 'step3'},
    1: {key: 'wan', step: 32, old: 'step3', prior: 0},
    3: {key: 'vlan', step: 41, old: 'step4', prior: 1, enabled: project => project.vlans.length > 0},
    4: {key: 'ppp', step: 42, old: 'step4', prior: 1, enabled: project => project.ppp.enabled},
    6: {key: 'qos', step: 43, old: 'step4', prior: 1, enabled: project => project.qos.enabled}
  };
  // Thứ tự trang của bản desktop (app.js): LAN trước vì API-SSL cần LAN, không có trang 5.
  const PAGES = [2, 0, 1, 3, 4, 6, 7];
  const PAGE_NAMES = {2: 'Mạng LAN & DHCP', 0: 'Thiết bị & bảo mật', 1: 'Đường Internet (WAN)', 3: 'VLAN & phân cổng',
    4: 'PPPoE Server', 6: 'Chia băng thông PCQ', 7: 'Kiểm tra & hoàn tất'};
  const pageName = page => String(PAGES.indexOf(page) + 1).padStart(2, '0') + ' ' + PAGE_NAMES[page];
  const NONE = {state: 'none', part: 0, total: 0};
  const started = progress => Boolean(progress) && progress.state !== 'none';
  const stageOf = (router, key) => router.stages?.[key] || NONE;
  const pagesUsed = (router, keys) => keys.some(key => started(stageOf(router, key)));
  const online = router => router.step3?.state === 'verified' || stageOf(router, 'wan').state === 'verified';
  // Tên mô-đun đang chạy trên router (trừ `own`): các bước dùng chung tệp tạm nên phải chờ nhau.
  function runningModule(router, own) {
    const all = [['Bước 3 (nạp gộp)', router.step3], ['Bước 4 (nạp gộp)', router.step4], ['bộ cài NetWatch', router.step5],
      ...Object.keys(STAGES).map(page => [PAGE_NAMES[page], stageOf(router, STAGES[page].key)])];
    return all.find(([, progress]) => progress?.state === 'running' && progress !== own)?.[0] || '';
  }
  // Trang đã nạp xong chưa; riêng WAN phải ping được Internet. Router nạp gộp cũng được tính.
  function pageDone(router, page) {
    if (!router) return false;
    if (page === 2) return Boolean(router.step1Done);
    if (page === 1) return online(router);
    const item = STAGES[page];
    return Boolean(item) && [stageOf(router, item.key), router[item.old] || NONE].some(complete);
  }
  // Trang cần làm tiếp sau khi đóng hộp thoại nạp.
  function nextPage(router, project) {
    if (!router?.step1Done) return 2;
    return PAGES.find(page => STAGES[page] && !pageDone(router, page) && (STAGES[page].enabled?.(project) ?? true)) ?? 7;
  }
  // Cổng cho từng WAN trên router thật: giữ cổng đang chọn nếu dùng được, không lấy cổng của bridge-LAN.
  function wanPorts(project, router) {
    const free = router.ports.filter(port => validPort(port) && !router.bridgePorts.includes(port));
    const kept = project.wan.map((wan, i, all) => free.includes(wan.port) && all.findIndex(w => w.port === wan.port) === i ? wan.port : '');
    const left = free.filter(port => !kept.includes(port));
    return kept.map(port => port || left.shift());
  }

  // Khung cuối trang khi mới có phiên MAC-Telnet: chỉ cài được LAN. `plan` do lan-setup.js tính.
  function macView({page, job, plan}) {
    const view = (state, text, main = null, extra) => ({state, text, main, ports: false, preview: false, ...extra});
    if (page !== 2) {
      return view('blocked', 'Cần nạp trang ' + pageName(2) + ' trước.', {action: 'page', label: 'Mở trang ' + pageName(2), page: 2}, {preview: Boolean(STAGES[page])});
    }
    if (job?.mode === 'sending') return view('running', '⏳ ' + job.text);
    if (job?.mode === 'waiting') return view('running', '⏳ ' + job.text, null, {cancel: true});
    if (job?.mode === 'stopped') return view('stopped', job.text, {action: 'lanRetry', label: 'Thử lại'}, {recover: true});
    const {request, errors, notes} = plan;
    const failed = job?.text ? job.text + ' ' : '';
    if (errors.length) {
      return view('conflict', failed + 'Chưa nạp được. ' + errors.join(' '), plan.moveCable ? {action: 'connect', label: 'Kết nối lại router'} : null, {ports: plan.ports});
    }
    return view(failed ? 'error' : 'ready', failed + 'Sẽ cài: gateway ' + request.gateway + ', DHCP ' + request.poolStart + ' – ' + request.poolEnd +
      ', cổng LAN ' + request.ports.join(', ') + '. Cổng để dành cho WAN: ' + request.wanPorts.join(', ') + '.',
    {action: 'lanApply', label: 'Nạp LAN vào router'}, {notes});
  }

  // Khung nạp cuối mỗi trang: một câu trạng thái và một nút chính. `main.action` do desktop.js thực hiện.
  function stageView({page, router, connected, project, ports = []}) {
    const item = STAGES[page];
    const view = (state, text, action, label, extra, page) => ({state, text, main: action ? {action, label, page} : null, ports: false, preview: Boolean(item), ...extra});
    const go = to => ['page', 'Mở trang ' + pageName(to), {}, to];
    const next = ['next', 'Sang bước sau →'];
    if (!connected) {
      return view('offline', 'Chưa kết nối router. Thông số đã nhập vẫn được giữ; kết nối lại để nạp tiếp.', 'connect', 'Kết nối lại router');
    }
    if (!router) return view('reading', 'Chưa đọc được trạng thái router.', 'refresh', 'Đọc trạng thái router');
    if (!router.step1Done) return view('blocked', 'Router chưa cài LAN và API-SSL (Bước 1).', 'connect', 'Kết nối router và cài LAN');
    const differs = [...ports].sort().join() !== router.ports.filter(validPort).sort().join();
    const text = (done, more) => (done.state === 'error' ? 'Lỗi: ' : '') + progressText(done) + (more ? '. ' + more : '');
    if (item) {
      const own = stageOf(router, item.key);
      const old = router[item.old] || NONE;
      const progress = started(own) ? own : old;
      if (pageDone(router, page)) {
        return view('done', '✅ Trang này ' + progressText(progress) + '. Muốn đổi thì sửa trong WinBox, hoặc reset router rồi làm lại.', ...next);
      }
      const other = runningModule(router, progress);
      if (other) return view('running', '⏳ Router đang chạy ' + other + '. Đợi xong rồi đọc lại; nếu kẹt quá vài phút thì khởi động lại router.', 'refresh', 'Đọc lại trạng thái');
      if (page === 1 && complete(progress)) {
        return view('unverified', 'WAN đã nạp nhưng chưa ping được Internet trên mọi đường. Kiểm tra dây và modem. Sửa thông số ở trang này không còn tác động tới router: ' +
          'nếu sai tài khoản hoặc mật khẩu PPPoE thì mở WinBox → PPP → Interface, sửa PPPoE Client pppoe-WAN tương ứng, rồi bấm "Kiểm tra lại Internet".', 'verify', 'Kiểm tra lại Internet');
      }
      if (progress.state === 'error' || progress.state === 'unknown') return view('error', '❌ ' + text(progress), 'refresh', 'Đọc lại trạng thái');
      if (progress.state === 'running') return view('running', '⏳ ' + text(progress), 'refresh', 'Đọc lại trạng thái');
      if (!started(own) && started(old)) return view('mixed', 'Router đang nạp dở theo cách gộp. Làm tiếp trong hộp thoại nạp.', 'dialog', 'Mở hộp thoại nạp');
    }
    if (!deviceReady(router)) return view('deviceMode', 'Router chưa bật fetch và scheduler (device-mode). Cần bật một lần: đứng cạnh router để bấm nút xác nhận.', 'deviceMode', 'Bật device-mode');
    if (page === 2) return view('done', '✅ LAN và API-SSL đã cài, gateway ' + (router.gateway || 'chưa rõ') + '.', ...next);
    if (page === 7) {
      return online(router)
        ? view('extras', 'Router đã có Internet. WireGuard và NetWatch là tùy chọn.', 'dialog', 'Mở WireGuard và NetWatch')
        : view('blocked', 'WireGuard và NetWatch cần Internet: nạp trang ' + pageName(pageDone(router, 0) ? 1 : 0) + ' trước.', ...go(pageDone(router, 0) ? 1 : 0));
    }
    if (item.enabled && !item.enabled(project)) return view('off', 'Trang này đang tắt nên không có gì để nạp. Cấu hình ở trên rồi nạp, hoặc bấm "Bỏ qua".', '', '', {preview: false});
    const inBridge = page === 1 && !started(stageOf(router, item.key))
      ? [...new Set(project.wan.map(wan => wan.port))].filter(port => router.bridgePorts.includes(port)) : [];
    if (inBridge.length) {
      return view('conflict', 'Cổng ' + inBridge.join(', ') + ' đang nằm trong bridge-LAN của router nên không làm WAN được. Chọn cổng WAN khác, giảm số WAN, ' +
        'hoặc reset router rồi cài lại LAN không có cổng này.', '', '', {ports: wanPorts(project, router).every(Boolean)});
    }
    if (item.prior !== undefined && !pageDone(router, item.prior)) {
      const to = pageDone(router, 0) ? item.prior : 0;
      return view('blocked', 'Cần nạp trang ' + pageName(to) + (to === 1 ? ' và ping được Internet' : '') + ' trước.', ...go(to));
    }
    const half = started(stageOf(router, item.key));
    return view('ready', differs
      ? 'Danh sách cổng của dự án khác router đang kết nối. Nên dùng cổng thật của router trước khi nạp.'
      : half ? 'Lần trước nạp chưa hết (' + progressText(stageOf(router, item.key)) + ').' : 'Sẵn sàng nạp.',
    'apply', half ? 'Nạp tiếp bước này vào router' : 'Nạp bước này vào router', {ports: differs});
  }

  // Bước sau chỉ mở khi bước trước đã được xác nhận trên router.
  function actions(router) {
    const ready = Boolean(router.step1Done) && deviceReady(router);
    const internet = online(router);
    const idle = !runningModule(router);
    return {
      deviceMode: Boolean(router.step1Done) && !deviceReady(router),
      // Nạp gộp và nạp từng trang không trộn trên cùng một router.
      step3: ready && idle && resumable(router.step3) && !pagesUsed(router, ['system', 'wan']),
      verify: ready && idle && (complete(router.step3) || complete(stageOf(router, 'wan'))),
      step4: ready && idle && internet && resumable(router.step4) && !pagesUsed(router, ['vlan', 'ppp', 'qos']),
      // Hai mục của Bước 5 tùy chọn và độc lập với nhau, cũng không phụ thuộc Bước 4.
      wireguard: Boolean(router.step1Done) && idle && internet,
      netwatch: ready && idle && internet
    };
  }

  function progressText(progress) {
    const at = progress.part + '/' + progress.total;
    if (progress.state === 'none') return 'chưa cài';
    if (progress.state === 'verified') return 'đã cài và ping được Internet trên mọi WAN';
    if (progress.state === 'sending') return 'phần ' + at + ' đã gửi nhưng chưa chạy; bấm cài lại với đúng cấu hình';
    if (progress.state === 'running') return 'đang chạy phần ' + at + ' (router khởi động lại giữa chừng sẽ tự xóa tệp tạm và báo lỗi)';
    if (progress.state === 'error') return 'lỗi ở phần ' + at + '; reset No Default Configuration rồi làm lại từ Bước 1';
    if (progress.state === 'ok') return progress.part < progress.total ? 'mới xong ' + at + ' phần' : 'đã cài xong';
    return 'không đọc được dấu trạng thái';
  }

  // Một câu duy nhất nói người dùng cần bấm gì tiếp.
  function nextAction(router) {
    if (!router.step1Done) return 'Làm Bước 1 (LAN, DHCP, API-SSL) ở màn "Tìm router".';
    const can = actions(router);
    if (can.deviceMode) return 'Bấm "Bật device-mode" (Bước 2), cần đứng cạnh router.';
    const running = runningModule(router);
    if (running) return 'Router đang chạy ' + running + '. Chờ router chạy xong rồi bấm "Đọc lại trạng thái".';
    const wizard = page => 'Bấm "Về trình hướng dẫn" để nạp trang ' + pageName(page) + '.';
    if (online(router)) return 'Phần chính đã xong. VLAN, PPPoE Server, PCQ, WireGuard và NetWatch là tùy chọn.';
    if (can.verify) return 'Bấm "Kiểm tra Internet từng WAN".';
    if (started(router.step3)) return can.step3 ? 'Router đang nạp gộp dở: mở "Nạp gộp một lượt" và bấm "Cài WAN và Firewall".' : 'Chờ router chạy xong rồi bấm "Đọc lại trạng thái".';
    const system = stageOf(router, 'system');
    return wizard(complete(system) ? 1 : 0);
  }

  // Dấu nhìn nhanh đứng đầu dòng trạng thái.
  const mark = (done, progress) => done ? '✅ ' : progress?.state === 'error' ? '❌ ' : progress?.state === 'running' ? '⏳ ' : '⬜ ';

  function describe(router) {
    const mode = router.deviceMode;
    const row = (name, progress, done = complete(progress)) => mark(done, progress) + name + ': ' + progressText(progress);
    const pages = list => list.map(page => row(PAGE_NAMES[page], stageOf(router, STAGES[page].key), pageDone(router, page)));
    return [
      router.identity + ' · RouterOS ' + router.version + ' · LAN ' + (router.gateway || 'chưa rõ'),
      mark(router.step1Done) + 'Bước 1: ' + (router.step1Done ? 'đã xong' : 'chưa xong'),
      mark(deviceReady(router)) + 'Bước 2: ' + (mode ? 'device-mode ' + mode.mode + ', fetch ' + (mode.fetch ? 'bật' : 'tắt') + ', scheduler ' + (mode.scheduler ? 'bật' : 'tắt') : 'không đọc được device-mode'),
      ...(started(router.step3) ? [row('Bước 3 (nạp gộp)', router.step3, online(router))] : pages([0, 1])),
      ...(started(router.step4) ? [row('Bước 4 (nạp gộp)', router.step4)] : pages([3, 4, 6])),
      ...portWarnings(router)
    ];
  }

  // Khớp ROUTER_MODELS của máy chủ NetWatch.
  const NETWATCH_MODELS = ['MikroTik', 'E50UG', 'RB5009', 'RB3011', 'RB4011', 'hEX', 'hAP', 'CCR', 'CRS', 'CHR', 'Khác'];
  function netwatchModel(model) {
    const name = String(model || '');
    return NETWATCH_MODELS.slice(1, -1).find(item => name.toUpperCase().startsWith(item.toUpperCase())) || 'MikroTik';
  }
  // RouterOS dưới 7.19 không có sẵn CA công cộng: hiện ô CA riêng (tùy chọn, trống thì backend dùng CA gốc nhúng sẵn).
  function needsCa(version) {
    const match = /^7\.(\d+)/.exec(String(version || ''));
    return Boolean(match) && Number(match[1]) < 19;
  }
  function netwatchMessage(status) {
    if (status === 'receiving') return 'NetWatch đã nhận dữ liệu từ router.';
    if (status === 'waiting') return 'Đã cài NetWatch nhưng máy chủ chưa ghi nhận dữ liệu. Xem lại trang NetWatch sau vài phút.';
    return 'Dự án NetWatch đã có khóa kết nối. Chưa cài bộ thu thập lên router.';
  }

  // Ngưỡng cảnh báo do ứng dụng chọn cho máy cấu hình thấp, không phải giới hạn của RouterOS.
  const HEAVY_USERS = 50;
  function loadWarnings(hardware, project, step) {
    if (!hardware?.constrained) return [];
    const warnings = [];
    if ([3, 32].includes(step) && project.wan.length > 2) warnings.push('Máy cấu hình thấp: PCC/Failover từ 3 WAN có thể làm CPU quá tải.');
    if ([4, 42].includes(step) && project.ppp.enabled) {
      const users = String(project.ppp.usersText || '').split('\n').filter(line => line.trim()).length;
      if (users > HEAVY_USERS) warnings.push('Máy cấu hình thấp: ' + users + ' tài khoản PPPoE có thể quá sức và chiếm nhiều flash.');
    }
    if ([4, 43].includes(step) && project.qos.enabled) warnings.push('Máy cấu hình thấp: Queue/PCQ sẽ làm giảm tốc độ tối đa.');
    return warnings;
  }

  const checkText = checks => checks.map(check => 'WAN ' + check.wan + ': ' + check.message).join(' ');

  const api = {STAGES, PAGES, pageName, pageDone, nextPage, wanPorts, runningModule, stageView, macView, validPort, portWarnings, loadWarnings, NETWATCH_MODELS, netwatchModel, needsCa, netwatchMessage, DEVICE_MODE_MS, rebooted, pressLeft, projectFor, deviceReady, complete, actions, progressText, describe, nextAction, checkText};
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.MTSetup = api;
})(typeof window !== 'undefined' ? window : globalThis);
