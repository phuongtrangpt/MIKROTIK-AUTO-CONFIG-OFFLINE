// Luồng kết nối router trước khi nhập (chuẩn bị, dò, đăng nhập) và cài LAN từ trang, với DOM giả và Rust giả.
const test = require('node:test');
const assert = require('node:assert/strict');
const {launch, settle} = require('./support/desktop.cjs');
const C = require('../core.js');

const SECRET = 'test-only-mac-secret';
const PORTS = ['ether1', 'ether2', 'ether3', 'ether4', 'ether5'];
const GATEWAY = '192.168.1.1/24';
const LAN = 'Mạng LAN & DHCP';
const router = {mac: '48:A9:8A:00:00:01', identity: 'RB951', board: 'RB951Ui-2HnD', version: '7.21.5', platform: 'MikroTik',
  port: 'bridge/ether3', ip: null, uptime: 5, adapter: 'Ethernet', adapterMac: '02:00:00:00:00:01', wired: true};
const second = {...router, mac: '48:A9:8A:00:00:02', identity: 'hEX'};
const selection = {mac: router.mac, adapterMac: router.adapterMac};
const LEFTOVER = [{label: 'Bridge', count: 1}];
const none = {state: 'none', part: 0, total: 0};
const plain = value => JSON.parse(JSON.stringify(value));

/** Router giả: `routers` là những gì đang thấy trên dây, sửa được giữa bài thử. */
function lab(changes = {}) {
  const seen = {routers: [router], leftovers: [], ports: PORTS, phase: 'notStarted', scanning: 0, most: 0, ...changes};
  seen.handlers = {
    discover_routers: async () => {
      seen.most = Math.max(seen.most, ++seen.scanning);
      await new Promise(resolve => setImmediate(resolve));
      seen.scanning--;
      return {warnings: [], adapters: seen.routers.length ? [{name: 'Ethernet', wired: true, ip: null}] : [], routers: seen.routers};
    },
    router_probe: () => {},
    router_precheck: () => ({identity: 'MikroTik', version: '7.21.5', board: 'RB951Ui-2HnD', versionOk: true, leftovers: seen.leftovers, deviceMode: null, ports: seen.ports}),
    lan_status: () => ({phase: seen.phase, part: null, gateway: seen.phase === 'done' ? GATEWAY : null}),
    lan_apply: () => { seen.phase = 'done'; },
    lan_renew: () => ({outcome: 'ready', address: '192.168.1.100'}),
    lan_verify: () => ({gateway: GATEWAY, address: '192.168.1.100', dhcp: true, caPem: 'CA', router: {identity: 'MikroTik'}}),
    setup_state: () => ({identity: 'MikroTik', version: '7.21.5', ports: seen.ports, bridgePorts: ['ether3', 'ether4', 'ether5'], gateway: GATEWAY, step1Done: true,
      deviceMode: null, step3: none, step4: none, stages: {system: none, wan: none, vlan: none, ppp: none, qos: none}}),
    ...changes.handlers
  };
  return seen;
}
function open(changes) {
  const seen = lab(changes);
  const app = launch(seen.handlers);
  app.stored.clear();
  return {seen, app, count: command => app.calls.filter(call => call.command === command).length};
}
/** Bấm Bắt đầu rồi xác nhận đã chuẩn bị xong. */
async function toLogin(app) {
  app.next();
  await settle();
  app.get('studioPrepared').onclick();
  await settle();
}
async function login(app, password = SECRET) {
  app.get('studioFoundUser').value = 'admin';
  app.get('studioFoundPassword').value = password;
  return app.submit('studioFoundForm');
}
const status = app => app.get('studioPrecheckStatus').textContent;
const panel = app => app.created.filter(item => item.className?.startsWith('callout')).at(-1).textContent;

test('cả hai nút Bắt đầu mở chặng chuẩn bị; thấy router vẫn chưa nhảy khi chưa xác nhận', async () => {
  for (const begin of [app => app.next(),
    app => app.get('stepContent').fire('click', {closest: selector => selector === '[data-action]' ? {dataset: {action: 'start-wizard'}} : null})]) {
    const {app, seen} = open();
    begin(app);
    await settle();
    await app.rescan();
    assert.equal(app.title(), 'Chào mừng');
    assert.equal(app.dialogOpen(), true);
    assert.equal(app.phase(), 1);
    assert.match(app.get('studioPrepareStatus').textContent, /RB951/);
    assert.match(app.get('sideNav').innerHTML, /disabled/);
    app.get('studioPrepared').onclick();
    await settle();
    assert.equal(app.phase(), 3);
    assert.equal(app.get('studioFoundTitle').textContent, 'RB951');
    assert.match(app.get('studioFoundInfo').textContent, /48:A9:8A:00:00:01.*ether3/);
    assert.match(app.get('studioProbeStatus').textContent, /cho phép quản trị/);
    assert.equal(seen.most, 1);
  }
});

test('xác nhận khi lượt dò cũ chưa xong: bỏ kết quả cũ, không dò chồng', async () => {
  const release = [];
  const {app, count} = open({handlers: {discover_routers: () => new Promise(resolve => release.push(resolve))}});
  app.next();
  app.get('studioPrepared').onclick();
  assert.equal(count('discover_routers'), 1);
  release[0]({warnings: [], adapters: [], routers: [router]});
  await settle();
  assert.equal(app.phase(), 2);
  assert.equal(count('discover_routers'), 2);
  release[1]({warnings: [], adapters: [], routers: [router]});
  await settle();
  assert.equal(app.phase(), 3);
});

test('chưa cắm dây thì chờ và dò tiếp; lỗi một lượt không dừng; cắm vào thì tự sang đăng nhập', async () => {
  const {app, seen} = open({routers: []});
  await toLogin(app);
  assert.equal(app.phase(), 2);
  assert.match(app.get('studioScanStatus').textContent, /chờ cắm dây/);
  const good = seen.handlers.discover_routers;
  seen.handlers.discover_routers = () => Promise.reject(new Error('lỗi card'));
  await app.rescan();
  assert.match(app.get('studioScanStatus').textContent, /đang dò lại/);
  seen.handlers.discover_routers = good;
  seen.routers = [router];
  await app.rescan();
  assert.equal(app.phase(), 3);
});

test('nhiều router thì cho chọn; router quá cũ hoặc qua Wi-Fi không tự chọn', async () => {
  const {app, seen} = open({routers: [router, second]});
  await toLogin(app);
  assert.equal(app.phase(), 2);
  assert.equal(app.get('studioFoundList').children.length, 2);
  app.get('studioFoundList').children[1].children[1].onclick();
  assert.equal(app.phase(), 3);
  assert.equal(app.get('studioFoundTitle').textContent, 'hEX');
  for (const bad of [{...router, version: '7.12'}, {...router, wired: false}]) {
    const other = open({routers: [bad]});
    await toLogin(other.app);
    assert.equal(other.app.phase(), 2);
  }
  assert.equal(seen.most, 1);
});

test('rút dây khi đang gõ mật khẩu: báo mất router, giữ chữ đã gõ, cắm cổng khác thì cập nhật', async () => {
  const {app, seen, count} = open();
  await toLogin(app);
  app.get('studioFoundPassword').value = 'dang-go';
  seen.routers = [];
  await app.rescan();
  assert.match(app.get('studioLostStatus').textContent, /Mất tín hiệu/);
  assert.equal(app.phase(), 3);
  assert.equal(app.get('studioFoundPassword').value, 'dang-go');
  seen.routers = [{...router, port: 'ether1'}];
  await app.rescan();
  assert.equal(app.get('studioLostStatus').textContent, '');
  assert.match(app.get('studioFoundInfo').textContent, /ether1/);
  assert.match(app.get('studioFoundWarnings').children[0].textContent, /cổng được chọn làm WAN/);
  assert.equal(app.get('studioFoundPassword').value, 'dang-go');
  assert.equal(count('router_probe'), 2);
});

test('"Dò router khác" không bật lại router vừa bỏ; đổi dây thì tự chọn lại', async () => {
  const {app, seen} = open();
  await toLogin(app);
  app.get('studioFoundPassword').value = 'dang-go';
  app.get('studioFoundBack').onclick();
  await settle();
  await app.rescan();
  assert.equal(app.phase(), 2);
  assert.equal(app.get('studioFoundPassword').value, '');
  seen.routers = [];
  await app.rescan(20000);
  seen.routers = [router];
  await app.rescan();
  assert.equal(app.phase(), 3);
});

test('đăng nhập sai thì ở lại, xóa mật khẩu, cho thử lại', async () => {
  const {app, seen} = open();
  const good = seen.handlers.router_precheck;
  seen.handlers.router_precheck = () => Promise.reject('Sai tài khoản hoặc mật khẩu RouterOS.');
  await toLogin(app);
  await login(app);
  assert.match(status(app), /Sai tài khoản/);
  assert.equal(app.phase(), 3);
  assert.equal(app.get('studioFoundPassword').value, '');
  assert.equal(app.get('studioPrecheck').disabled, false);
  assert.equal(app.title(), 'Chào mừng');
  seen.handlers.router_precheck = good;
  await login(app);
  assert.equal(app.title(), LAN);
});

test('router còn cấu hình cũ: liệt kê, mời reset, quay về chuẩn bị mà không tự nhảy', async () => {
  const {app} = open({leftovers: LEFTOVER});
  await toLogin(app);
  await login(app);
  assert.match(status(app), /cần reset/);
  assert.equal(app.get('studioReset').hidden, false);
  assert.equal(app.get('studioPrecheckResult').children[0].textContent, 'Bridge: 1');
  app.get('studioResetBack').onclick();
  await settle();
  await app.rescan();
  assert.equal(app.phase(), 1);
  assert.equal(app.dialogOpen(), true);
});

test('lan_status lỗi trên router còn cấu hình thì mời kiểm tra lại, không gợi ý reset', async () => {
  const {app} = open({leftovers: LEFTOVER, handlers: {lan_status: () => Promise.reject(new Error('tạm thời'))}});
  await toLogin(app);
  await login(app);
  assert.equal(app.get('studioReset').hidden, true);
  assert.match(status(app), /kiểm tra lại/);
});

test('RouterOS quá cũ thì báo nâng cấp, không vào trang', async () => {
  const {app, seen} = open();
  const good = seen.handlers.router_precheck;
  seen.handlers.router_precheck = () => ({...good(), versionOk: false});
  await toLogin(app);
  await login(app);
  assert.match(status(app), /7\.17/);
  assert.equal(app.title(), 'Chào mừng');
});

for (const [name, leave] of [
  ['đóng hộp thoại', app => app.close()],
  ['bấm Tìm router', app => app.get('desktopDiscover').onclick()],
  ['dò router khác', app => app.get('studioFoundBack').onclick()]
]) {
  for (const slow of ['router_precheck', 'lan_status']) {
    test(name + ' khi ' + slow + ' đang chạy thì kết quả muộn bị bỏ', async () => {
      const {app, seen} = open({leftovers: LEFTOVER, phase: 'done'});
      const value = seen.handlers[slow]();
      let release;
      seen.handlers[slow] = () => new Promise(resolve => { release = () => resolve(value); });
      await toLogin(app);
      await login(app);
      leave(app);
      await settle();
      const before = app.calls.length;
      release();
      await settle();
      assert.ok(!app.calls.slice(before).some(call => /^(lan_|setup_)/.test(call.command)));
      assert.equal(app.title(), 'Chào mừng');
      // Lần sau vẫn đăng nhập được.
      await toLogin(app);
      assert.equal(app.phase(), 3);
      assert.equal(app.get('studioPrecheck').disabled, false);
    });
  }
}

test('đóng popup khi chưa đăng nhập: về trang chào, xóa mật khẩu, không còn lượt dò nào chờ', async () => {
  const {app, count} = open();
  await toLogin(app);
  app.get('studioFoundPassword').value = SECRET;
  app.close();
  await settle();
  assert.equal(app.title(), 'Chào mừng');
  assert.match(app.html(), /Cần có/);
  assert.equal(app.get('studioFoundPassword').value, '');
  assert.equal(app.scans.size, 0);
  const before = count('discover_routers');
  await app.rescan();
  assert.equal(count('discover_routers'), before);
  // Thanh bên cũng không vào được trang nào.
  app.get('sideNav').fire('click', {closest: () => ({dataset: {step: '2'}})});
  assert.equal(app.title(), 'Chào mừng');
});

test('đăng nhập xong mở trang LAN với cổng thật; nạp LAN đúng tham số rồi sang API-SSL', async () => {
  const {app, count} = open();
  await toLogin(app);
  await login(app);
  assert.equal(app.dialogOpen(), false);
  assert.equal(app.scans.size, 0);
  assert.equal(app.title(), LAN);
  assert.deepEqual(app.asked, [], 'dự án mới không cần hỏi khi đổi cổng');
  assert.match(app.html(), /value="ether1 ether2 ether3 ether4 ether5"/);
  assert.equal(app.get('stageMain').textContent, 'Nạp LAN vào router');
  // Các trang khác chưa nạp được.
  app.next();
  assert.match(panel(app), /Cần nạp trang/);
  app.main();
  assert.equal(app.title(), LAN);
  const type = (path, value) => app.get('stepContent').fire('input', {dataset: {path}, value, tagName: 'INPUT', type: 'text'});
  type('lan.gateway', 'sai');
  assert.equal(app.get('stageMain').hidden, true);
  assert.match(panel(app), /IP LAN/);
  type('lan.gateway', '192.168.1.1/24');
  type('lan.poolEnd', '192.168.1.200');
  app.answer = false;
  await app.main();
  assert.equal(count('lan_apply'), 0);
  assert.match(app.asked.at(-1), /Cổng LAN: ether3, ether4, ether5[\s\S]*Chưa cắm dây WAN/);
  app.answer = true;
  await app.main();
  await settle();
  assert.deepEqual(plain(app.calls.find(call => call.command === 'lan_apply').args), {
    selection, username: 'admin', password: SECRET, confirmed: true,
    request: {gateway: '192.168.1.1/24', poolStart: '192.168.1.100', poolEnd: '192.168.1.200', lease: '1d', wanPorts: ['ether1', 'ether2'], ports: ['ether3', 'ether4', 'ether5']}
  });
  assert.equal(app.title(), 'Thiết bị & bảo mật');
  assert.match(app.note(), /Hoàn tất Bước 1.*Chưa cắm dây WAN/);
  assert.equal(app.get('stageMain').textContent, 'Bật device-mode');
  assert.deepEqual(plain(app.calls.find(call => call.command === 'setup_state').args.auth), {gateway: GATEWAY, username: 'admin', password: SECRET, caPem: 'CA'});
  assert.ok(![...app.stored.values()].join('').includes(SECRET));
});

test('mật khẩu trống vẫn đăng nhập được nhưng được nhắc trước khi cài', async () => {
  const {app} = open();
  await toLogin(app);
  await login(app, '');
  app.answer = false;
  await app.main();
  assert.match(app.asked.at(-1), /chưa có mật khẩu/);
});

test('router đã cài Bước 1: xác minh API-SSL rồi sang trang sau, chỉ đổi gateway của dự án', async () => {
  const {app, count} = open({leftovers: LEFTOVER, phase: 'done'});
  await toLogin(app);
  await login(app);
  assert.equal(app.title(), 'Thiết bị & bảo mật');
  assert.equal(count('lan_apply'), 0);
  assert.equal(count('lan_verify'), 1);
  assert.equal(app.window.MTDesktop.stageDone(2), true);
});

test('dự án đã nhập sẵn thì hỏi trước khi đổi cổng; từ chối thì chưa nạp được, bấm nút để đổi', async () => {
  const {app} = open();
  const data = C.defaultState();
  data.lan.lease = '3d';
  await app.load(data);
  app.get('studioPrepared').onclick();
  await settle();
  app.answer = false;
  await login(app);
  assert.match(app.asked[0], /Đổi dự án "KhachHang-01"[\s\S]*WAN: ether1, ether2/);
  assert.equal(app.title(), LAN);
  assert.match(panel(app), /Router không có cổng ether6/);
  assert.equal(app.get('stageMain').hidden, true);
  app.answer = true;
  app.button('Dùng cổng thật của router').onclick();
  assert.equal(app.get('stageMain').hidden, false);
  assert.match(panel(app), /cổng LAN ether3, ether4, ether5/);
});

test('hai WAN trùng cổng thì khóa nạp LAN, bấm nút lấy cổng đề xuất thì nạp được', async () => {
  const {app, count} = open();
  const data = C.defaultState();
  data.lan.lease = '3d';
  data.wan.forEach(wan => { wan.port = 'ether1'; });
  await app.load(data);
  app.get('studioPrepared').onclick();
  await settle();
  app.answer = false;
  await login(app);
  assert.match(panel(app), /trùng cổng/);
  assert.equal(app.get('stageMain').hidden, true);
  assert.equal(count('lan_apply'), 0);
  app.answer = true;
  app.button('Dùng cổng thật của router').onclick();
  assert.equal(app.get('stageMain').hidden, false);
  assert.match(panel(app), /cổng LAN ether3, ether4, ether5/);
});

test('cổng SFP vào LAN được nêu khi xác nhận; máy tính cắm cổng WAN thì phải chuyển dây', async () => {
  const sfp = open({ports: ['ether1', 'sfp-sfpplus1', 'sfp-sfpplus2', 'sfp-sfpplus3'], routers: [{...router, port: 'ether1'}]});
  await toLogin(sfp.app);
  await login(sfp.app);
  sfp.app.answer = false;
  await sfp.app.main();
  assert.match(sfp.app.asked.at(-1), /Cổng LAN: ether1, sfp-sfpplus3[\s\S]*Cổng SFP sẽ vào LAN: sfp-sfpplus3/);
  assert.equal(sfp.count('lan_apply'), 0);

  const wan = open({routers: [{...router, port: 'ether2'}]});
  await toLogin(wan.app);
  await login(wan.app);
  assert.match(panel(wan.app), /đang cắm vào ether2, cổng được chọn làm WAN/);
  assert.equal(wan.app.get('stageMain').textContent, 'Kết nối lại router');
});

test('router không đủ cổng cho số WAN thì báo lý do và khóa nút nạp', async () => {
  const {app} = open({ports: ['ether1'], routers: [{...router, port: 'ether1'}]});
  await toLogin(app);
  await login(app);
  assert.match(panel(app), /giảm số WAN/);
  assert.notEqual(app.get('stageMain').textContent, 'Nạp LAN vào router');
});

test('ngắt kết nối khi đang nạp LAN: bỏ kết quả muộn, giữ trang và dữ liệu, có nút kết nối lại', async () => {
  const {app, seen, count} = open();
  let release;
  seen.handlers.lan_apply = () => new Promise(resolve => { release = resolve; });
  await toLogin(app);
  await login(app);
  app.set('lan.lease', '7d');
  const running = app.main();
  await settle();
  assert.equal(app.get('stageMain').hidden, true, 'đang gửi thì không bấm lần hai được');
  app.get('desktopDiscover').onclick();
  assert.equal(app.dialogOpen(), false, 'đang gửi thì không mở phiên khác');
  app.get('stageDisconnect').onclick();
  assert.match(app.get('toast').textContent, /Router vẫn chạy tiếp phần LAN đã gửi/);
  release();
  await running;
  await settle();
  assert.equal(count('lan_status'), 0);
  assert.equal(app.title(), LAN);
  assert.match(app.html(), /value="7d" selected/);
  assert.equal(app.get('stageMain').textContent, 'Kết nối lại router');
  app.main();
  await settle();
  assert.equal(app.dialogOpen(), true);
  assert.equal(app.phase(), 1);
  app.close();
  assert.equal(app.title(), LAN, 'đóng popup không đá khỏi trang');
});

test('cài lỗi thì hiện cách reset và Thử lại; Hủy chờ dừng theo dõi', async () => {
  const {app, seen, count} = open();
  seen.handlers.lan_apply = () => { seen.phase = 'failed'; };
  await toLogin(app);
  await login(app);
  await app.main();
  await settle();
  assert.match(panel(app), /bị lỗi/);
  assert.equal(app.get('stageMain').textContent, 'Thử lại');
  app.button('Sao chép lệnh reset No Default Configuration').onclick();
  await settle();
  assert.match(app.copied[0], /reset-configuration no-defaults=yes/);
  let release;
  seen.handlers.lan_status = () => new Promise(resolve => { release = resolve; });
  app.main();
  await settle();
  app.button('Hủy chờ').onclick();
  const before = count('lan_status');
  release({phase: 'done', part: null, gateway: GATEWAY});
  await settle();
  assert.equal(count('lan_status'), before);
  assert.equal(count('lan_verify'), 0);
  assert.match(panel(app), /Đã hủy chờ/);
});

test('đóng hộp thoại khác sau khi đăng nhập không làm mất phiên MAC', async () => {
  const {app} = open();
  await toLogin(app);
  await login(app);
  app.get('desktopRouter').onclick();
  app.close();
  assert.equal(app.get('stageMain').textContent, 'Nạp LAN vào router');
});

test('đăng nhập xong thì Bước 1 hiện model đã nhận diện, không bắt chọn lại', async () => {
  const {app} = open();
  await toLogin(app);
  await login(app);
  assert.match(app.html(), /Đã nhận diện RB951Ui-2HnD/);
  assert.match(app.get('summaryPanel').innerHTML, /RB951Ui-2HnD/);
  // Tự sửa danh sách cổng khác với router thì trở lại ô chọn thường.
  app.set('meta.customPorts', 'ether1 ether2');
  assert.doesNotMatch(app.html(), /Đã nhận diện/);
});

test('chọn "Tùy chỉnh" hay sửa danh sách cổng thì cổng WAN không bị bỏ trống', async () => {
  const {app} = open();
  await toLogin(app);
  await login(app);
  app.set('meta.model', 'hAP lite');
  app.set('meta.customPorts', '');
  app.set('meta.model', 'Tùy chỉnh');
  assert.match(app.html(), /value="ether1 ether2 ether3 ether4"/);
  app.set('meta.customPorts', 'sfp1 ether7 ether8');
  assert.match(app.get('summaryPanel').innerHTML, /↳ sfp1.*↳ ether7/);
});
