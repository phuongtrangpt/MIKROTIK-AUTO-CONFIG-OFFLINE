'use strict';

// Logic thuần cho màn hình Bước 2–4 qua API-SSL. Không đụng DOM, không gọi Rust.
// Sinh lệnh: core.js (setupScripts). Kiểm tra điều kiện an toàn: studio_routeros::setup.
(function (root) {
  const DEVICE_MODE_MS = 420000;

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

  // Bước sau chỉ mở khi bước trước đã được xác nhận trên router.
  function actions(router) {
    const ready = Boolean(router.step1Done) && deviceReady(router);
    return {
      deviceMode: Boolean(router.step1Done) && !deviceReady(router),
      step3: ready && resumable(router.step3),
      verify: ready && complete(router.step3),
      step4: ready && router.step3.state === 'verified' && resumable(router.step4),
      // Hai mục của Bước 5 tùy chọn và độc lập với nhau, cũng không phụ thuộc Bước 4.
      wireguard: Boolean(router.step1Done) && router.step3.state === 'verified',
      netwatch: ready && router.step3.state === 'verified'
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
    if (can.deviceMode) return 'Bấm "Bật fetch và scheduler" (Bước 2).';
    if (can.step3) return 'Bấm "Cài WAN và Firewall" (Bước 3).';
    if (can.verify && router.step3.state !== 'verified') return 'Bấm "Kiểm tra Internet từng WAN".';
    if (router.step3.state !== 'verified') return 'Chờ router chạy xong rồi bấm "Đọc lại trạng thái".';
    return 'Phần chính đã xong. Bước 4, WireGuard và NetWatch là tùy chọn.';
  }

  // Dấu nhìn nhanh đứng đầu dòng trạng thái.
  const mark = (done, progress) => done ? '✅ ' : progress?.state === 'error' ? '❌ ' : progress?.state === 'running' ? '⏳ ' : '⬜ ';

  function describe(router) {
    const mode = router.deviceMode;
    return [
      router.identity + ' · RouterOS ' + router.version + ' · LAN ' + (router.gateway || 'chưa rõ'),
      mark(router.step1Done) + 'Bước 1: ' + (router.step1Done ? 'đã xong' : 'chưa xong'),
      mark(deviceReady(router)) + 'Bước 2: ' + (mode ? 'device-mode ' + mode.mode + ', fetch ' + (mode.fetch ? 'bật' : 'tắt') + ', scheduler ' + (mode.scheduler ? 'bật' : 'tắt') : 'không đọc được device-mode'),
      mark(router.step3.state === 'verified', router.step3) + 'Bước 3: ' + progressText(router.step3),
      mark(complete(router.step4), router.step4) + 'Bước 4: ' + progressText(router.step4),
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
    if (step === 3 && project.wan.length > 2) warnings.push('Máy cấu hình thấp: PCC/Failover từ 3 WAN có thể làm CPU quá tải.');
    if (step === 4 && project.ppp.enabled) {
      const users = String(project.ppp.usersText || '').split('\n').filter(line => line.trim()).length;
      if (users > HEAVY_USERS) warnings.push('Máy cấu hình thấp: ' + users + ' tài khoản PPPoE có thể quá sức và chiếm nhiều flash.');
    }
    if (step === 4 && project.qos.enabled) warnings.push('Máy cấu hình thấp: Queue/PCQ sẽ làm giảm tốc độ tối đa.');
    return warnings;
  }

  const checkText = checks => checks.map(check => 'WAN ' + check.wan + ': ' + check.message).join(' ');

  const api = {validPort, portWarnings, loadWarnings, NETWATCH_MODELS, netwatchModel, needsCa, netwatchMessage, DEVICE_MODE_MS, projectFor, deviceReady, complete, actions, progressText, describe, nextAction, checkText};
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.MTSetup = api;
})(typeof window !== 'undefined' ? window : globalThis);
