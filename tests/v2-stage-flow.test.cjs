// Nạp cấu hình theo từng trang: hàm quyết định khung nạp, thứ tự trang và luồng app.js + desktop.js
// với DOM giả và Rust giả.
const test = require('node:test');
const assert = require('node:assert/strict');
const {launch, settle} = require('./support/desktop.cjs');
const S = require('../setup-flow.js');
const C = require('../core.js');

const progress = (state = 'none', part = 0, total = 0) => ({state, part, total});
const DONE = progress('ok', 1, 1);
const VERIFIED = progress('verified', 2, 2);
const PORTS = ['ether1', 'ether2', 'ether3', 'ether4', 'ether5'];
const stages = changes => ({system: progress(), wan: progress(), vlan: progress(), ppp: progress(), qos: progress(), ...changes});
const routerState = changes => ({identity: 'LAB', version: '7.21.5', ports: PORTS, bridgePorts: ['ether3', 'ether4', 'ether5'],
  gateway: '192.168.88.1/24', step1Done: true, deviceMode: {mode: 'home', fetch: true, scheduler: true},
  step3: progress(), step4: progress(), stages: stages(), ...changes});

const project = changes => Object.assign(C.defaultState(), changes);
const view = (page, router, more) => S.stageView({page, router, connected: true, project: project(), ports: PORTS, ...more});

test('khung nạp chỉ đúng việc cần làm ở từng trường hợp', () => {
  const action = (...args) => view(...args).main?.action;
  assert.equal(action(0, undefined, {connected: false}), 'connect');
  assert.match(view(2, undefined, {connected: false}).main.label, /Kết nối lại/);
  assert.equal(action(0, undefined), 'refresh');
  assert.equal(action(0, routerState({step1Done: false})), 'connect');
  for (const page of [2, 0, 1, 6]) assert.equal(action(page, routerState({deviceMode: null})), 'deviceMode', String(page));
  assert.equal(action(2, routerState()), 'next');
  assert.deepEqual(view(0, routerState()).main, {action: 'apply', label: 'Nạp bước này vào router', page: undefined});
  const blocked = view(1, routerState());
  assert.match(blocked.text, /02 Thiết bị & bảo mật/);
  assert.deepEqual([blocked.main.action, blocked.main.page], ['page', 0]);
  const system = routerState({stages: stages({system: DONE})});
  assert.equal(action(0, system), 'next');
  assert.equal(action(1, system), 'apply');
  assert.equal(action(1, routerState({stages: stages({system: DONE, wan: progress('ok', 2, 2)})})), 'verify');
  assert.match(view(1, routerState({stages: stages({system: DONE, wan: progress('ok', 1, 2)})})).main.label, /Nạp tiếp/);
  assert.equal(action(1, routerState({stages: stages({system: DONE, wan: progress('running', 1, 2)})})), 'refresh');
  const failed = view(1, routerState({stages: stages({system: DONE, wan: progress('error', 1, 2)})}));
  assert.equal(failed.state, 'error');
  assert.match(failed.text, /phần 1\/2; reset/);
});

test('mô-đun tùy chọn: chưa bật, thiếu Internet, sẵn sàng, đã nạp', () => {
  const online = routerState({stages: stages({system: DONE, wan: VERIFIED})});
  assert.equal(view(6, online).state, 'off');
  assert.equal(view(6, online).main, null);
  const qos = project();
  qos.qos.enabled = true;
  assert.equal(view(6, online, {project: qos}).main.action, 'apply');
  const waiting = view(6, routerState({stages: stages({system: DONE, wan: progress('ok', 2, 2)})}), {project: qos});
  assert.match(waiting.text, /03 Đường Internet \(WAN\) và ping được Internet/);
  assert.equal(waiting.main.page, 1);
  assert.equal(view(6, routerState({stages: stages({system: DONE, wan: VERIFIED, qos: DONE})}), {project: qos}).main.action, 'next');
  assert.equal(view(7, online).main.action, 'dialog');
  assert.equal(view(7, routerState()).main.page, 0);
});

test('router nạp gộp kiểu cũ và router không trả stages', () => {
  const old = routerState({step3: progress('verified', 3, 3), step4: progress('ok', 4, 4)});
  delete old.stages;
  for (const page of [0, 1, 3, 4, 6]) assert.equal(view(page, old).state, 'done', String(page));
  const half = routerState({step3: progress('ok', 1, 3)});
  delete half.stages;
  assert.equal(view(0, half).main.action, 'dialog');
  assert.equal(view(1, routerState({step3: progress('ok', 3, 3)})).main.action, 'verify');
  assert.doesNotThrow(() => [S.describe(old), S.describe(half), S.nextAction(old), S.actions(half), S.nextPage(half, project())]);
  assert.match(S.describe(old).join('\n'), /Bước 4 \(nạp gộp\)/);
  assert.match(S.describe(routerState()).join('\n'), /Đường Internet \(WAN\): chưa cài/);
});

test('nạp gộp bị khóa khi router đã nạp từng trang', () => {
  assert.equal(S.actions(routerState({stages: stages({system: DONE})})).step3, false);
  const online = {system: DONE, wan: VERIFIED};
  const can = S.actions(routerState({stages: stages(online)}));
  assert.deepEqual([can.step4, can.wireguard, can.netwatch], [true, true, true]);
  assert.equal(S.actions(routerState({stages: stages({...online, vlan: DONE})})).step4, false);
});

test('cổng dự án khác router thì mời dùng cổng thật, không lấy cổng của bridge-LAN', () => {
  assert.equal(view(0, routerState(), {ports: ['ether1', 'sfp1']}).ports, true);
  assert.equal(view(0, routerState()).ports, false);
  const s = project();
  s.wan[0].port = 'sfp1';
  assert.deepEqual(S.wanPorts(s, routerState()), ['ether1', 'ether2']);
  s.wan.push({...s.wan[0], port: 'ether3'});
  assert.deepEqual(S.wanPorts(s, routerState()), ['ether1', 'ether2', undefined]);
});

test('một mô-đun đang chạy thì mọi trang khác khóa nạp và nói tên mô-đun', () => {
  const qos = project();
  qos.qos.enabled = true;
  const running = progress('running', 1, 1);
  const online = {system: DONE, wan: VERIFIED};
  for (const [router, name] of [
    [routerState({stages: stages({...online, vlan: running})}), /VLAN & phân cổng/],
    [routerState({stages: stages(online), step5: running}), /NetWatch/]
  ]) {
    const seen = view(6, router, {project: qos});
    assert.equal(seen.main.action, 'refresh');
    assert.match(seen.text, name);
    assert.ok(Object.values(S.actions(router)).every(allowed => !allowed));
    assert.match(S.nextAction(router), name);
  }
  const waiting = view(1, routerState({stages: stages({system: DONE, wan: progress('ok', 2, 2), qos: running})}));
  assert.equal(waiting.main.action, 'refresh', 'không ping khi đang chạy bước khác');
});

test('cổng WAN nằm trong bridge-LAN thì báo tên cổng và khóa nút nạp', () => {
  const router = routerState({stages: stages({system: DONE})});
  const s = project();
  s.wan[1].port = 'ether3';
  const seen = view(1, router, {project: s});
  assert.match(seen.text, /Cổng ether3 đang nằm trong bridge-LAN.*giảm số WAN.*cài lại LAN/);
  assert.equal(seen.main, null);
  assert.equal(seen.ports, true, 'còn cổng trống thì mời đổi cổng');
  s.wan.push({...s.wan[0], port: 'ether4'});
  const full = view(1, router, {project: s});
  assert.match(full.text, /ether3, ether4/);
  assert.equal(full.ports, false);
  // Báo ngay cả khi chưa nạp trang hệ thống.
  assert.equal(view(1, routerState(), {project: s}).state, 'conflict');
});

test('trang kế tiếp theo trạng thái router', () => {
  const s = project();
  s.qos.enabled = true;
  assert.equal(S.nextPage(undefined, s), 2);
  assert.equal(S.nextPage(routerState(), s), 0);
  assert.equal(S.nextPage(routerState({stages: stages({system: DONE})}), s), 1);
  assert.equal(S.nextPage(routerState({stages: stages({system: DONE, wan: VERIFIED})}), s), 6);
  assert.equal(S.nextPage(routerState({stages: stages({system: DONE, wan: VERIFIED})}), project()), 7);
});

// ---------------------------------------------------------------------------

const SECRET = 'test-only-stage-secret';

/** Router giả nhận từng mô-đun và trả đúng dấu tương ứng. */
function lab(changes = {}) {
  const seen = {router: routerState(), applied: [], verifies: 0, ...changes};
  const keys = {31: 'system', 32: 'wan', 41: 'vlan', 42: 'ppp', 43: 'qos'};
  seen.handlers = {
    setup_state: () => structuredClone(seen.router),
    setup_apply: ({step, parts}) => {
      if (seen.fail) throw new Error(seen.fail);
      seen.applied.push({step, script: parts.map(part => part.script).join('')});
      seen.router.stages[keys[step]] = progress('ok', parts.length, parts.length);
    },
    setup_verify: () => {
      seen.verifies++;
      const ok = seen.verifies >= (seen.okAt ?? 1);
      if (ok) seen.router.stages.wan.state = 'verified';
      return [{wan: 1, ok, message: ok ? 'tốt' : 'chưa có trả lời'}];
    }
  };
  return seen;
}
async function connect(app) {
  app.get('desktopDiscover').onclick();
  await settle();
  app.get('studioResumePassword').value = SECRET;
  await app.submit('studioResume');
}
const goTo = (app, page) => app.get('sideNav').fire('click', {closest: () => ({dataset: {step: String(page)}})});
const useDhcp = app => app.pick('wanPreset', 'dhcp+dhcp');

test('bản desktop đi theo thứ tự LAN, hệ thống, WAN, VLAN, PPPoE, PCQ, hoàn tất và không có trang lệnh', async () => {
  const app = launch(lab().handlers);
  assert.match(app.html(), /nạp bước đó/);
  assert.doesNotMatch(app.html(), /Winbox Terminal|không tự cấu hình router/);
  await connect(app);
  // Ngắt giữa chừng vẫn đi lại được các trang để sửa thông số.
  app.get('stageDisconnect').onclick();
  goTo(app, 2);
  assert.equal(app.title(), 'Mạng LAN & DHCP');
  assert.match(app.html(), /data-path="meta\.project"[\s\S]*data-path="meta\.model"[\s\S]*id="wanCount"/);
  assert.equal(app.get('stepMarker').textContent, '01 / 07');
  app.next();
  assert.equal(app.title(), 'Thiết bị & bảo mật');
  assert.doesNotMatch(app.html(), /meta\.project|meta\.model|Lệnh RouterOS/);
  app.next();
  assert.equal(app.title(), 'Đường Internet (WAN)');
  assert.match(app.html(), /data-path="bypass"/);
  app.next();
  assert.equal(app.title(), 'Đường Internet (WAN)', 'còn lỗi thì ở lại');
  useDhcp(app);
  app.next();
  assert.equal(app.title(), 'VLAN & phân cổng');
  app.next();
  assert.equal(app.title(), 'VLAN & phân cổng', 'chưa bật thì phải bấm Bỏ qua');
  app.skip();
  assert.equal(app.title(), 'PPPoE Server');
  app.skip();
  assert.equal(app.title(), 'Chia băng thông PCQ');
  app.skip();
  assert.equal(app.title(), 'Kiểm tra & hoàn tất');
  assert.equal(app.get('stepMarker').textContent, '07 / 07');
  assert.doesNotMatch(app.get('sideNav').innerHTML, /PCC, NAT/);
  app.get('prevStep').fire('click');
  assert.equal(app.title(), 'Chia băng thông PCQ');
});

test('nạp xong tự sang trang sau; WAN chờ ping được mới sang', async () => {
  const router = lab({okAt: 3});
  const app = launch(router.handlers);
  await connect(app);
  assert.equal(app.title(), 'Thiết bị & bảo mật');
  await app.main();
  await settle();
  assert.deepEqual(router.applied.map(item => item.step), [31]);
  assert.match(app.asked.at(-1), /trang 02 Thiết bị & bảo mật/);
  assert.equal(app.title(), 'Đường Internet (WAN)');
  // WAN còn lỗi: báo ngay, không gọi Rust.
  await app.main();
  assert.match(app.note(), /Chưa nạp được: WAN 1/);
  assert.equal(router.applied.length, 1);
  useDhcp(app);
  await app.main();
  await settle();
  assert.equal(router.verifies, 3);
  assert.match(app.asked.at(-1), /WAN 1 ether1 \(dhcp\)[\s\S]*trùng gateway và trùng dải mạng/);
  assert.equal(app.title(), 'VLAN & phân cổng');
  app.skip();
  app.skip();
  app.set('qos.enabled', true);
  await app.main();
  await settle();
  assert.deepEqual(router.applied.map(item => item.step), [31, 32, 43]);
  assert.equal(app.title(), 'Kiểm tra & hoàn tất');
  assert.equal(app.calls.find(call => call.command === 'setup_apply').args.confirmed, true);
  assert.ok(![...app.stored.values()].join('').includes(SECRET));
});

test('WAN không có Internet thì ở lại sau tối đa 6 lần thử, rồi kiểm tra lại được', async () => {
  const router = lab({okAt: 99});
  router.router.stages.system = DONE;
  const app = launch(router.handlers);
  await connect(app);
  useDhcp(app);
  await app.main();
  await settle();
  assert.equal(router.verifies, 6);
  assert.equal(app.title(), 'Đường Internet (WAN)');
  assert.match(app.note(), /chưa có trả lời/);
  assert.equal(app.get('stageMain').textContent, 'Kiểm tra lại Internet');
  assert.equal(app.get('stageMain').disabled, false);
  // Rời trang rồi quay lại vẫn thấy kết quả từng WAN; nói rõ phải sửa trong WinBox.
  app.get('prevStep').fire('click');
  assert.equal(app.note(), '');
  app.get('nextStep').fire('click');
  assert.match(app.note(), /WAN 1: chưa có trả lời/);
  assert.ok(app.created.some(item => /không còn tác động tới router.*WinBox.*PPPoE Client/.test(item.textContent)));
  router.okAt = 1;
  await app.main();
  await settle();
  assert.equal(router.applied.length, 1);
  assert.equal(app.title(), 'VLAN & phân cổng');
});

test('lỗi khi nạp thì ở lại trang, mở lại nút; hủy xác nhận thì không gửi', async () => {
  const router = lab({fail: 'Router báo lỗi khi import phần 1/1'});
  const app = launch(router.handlers);
  await connect(app);
  app.answer = false;
  await app.main();
  assert.ok(!app.calls.some(call => call.command === 'setup_apply'));
  app.answer = true;
  await app.main();
  await settle();
  assert.equal(app.title(), 'Thiết bị & bảo mật');
  assert.match(app.note(), /Router báo lỗi/);
  assert.equal(app.get('stageMain').disabled, false);
});

test('khóa nút khi đang nạp; người dùng đã sang trang khác thì không bị kéo đi', async () => {
  const router = lab();
  const app = launch(router.handlers);
  await connect(app);
  let release;
  const apply = router.handlers.setup_apply;
  router.handlers.setup_apply = args => new Promise(resolve => { release = () => resolve(apply(args)); });
  const running = app.main();
  await settle();
  assert.equal(app.get('stageMain').disabled, true);
  await app.main();
  assert.equal(app.calls.filter(call => call.command === 'setup_apply').length, 1);
  app.get('prevStep').fire('click');
  assert.equal(app.title(), 'Mạng LAN & DHCP');
  release();
  await running;
  await settle();
  assert.equal(app.title(), 'Mạng LAN & DHCP');
  assert.equal(app.get('stageMain').disabled, false);
});

test('đóng hộp thoại giữ phiên; ngắt kết nối hoặc tạo cấu hình mới thì xóa và bỏ kết quả muộn', async () => {
  for (const leave of [
    app => app.get('stageDisconnect').onclick(),
    app => app.get('stepContent').fire('click', {closest: selector => selector === '[data-action]' ? {dataset: {action: 'reset-project'}} : null})
  ]) {
    const router = lab();
    const app = launch(router.handlers);
    await connect(app);
    assert.equal(app.window.MTDesktop.stageDone(2), true);
    let release;
    router.handlers.setup_apply = () => new Promise(resolve => { release = resolve; });
    const running = app.main();
    await settle();
    leave(app);
    assert.equal(app.window.MTDesktop.stageDone(2), false);
    release();
    await running;
    await settle();
    assert.notEqual(app.title(), 'Đường Internet (WAN)');
    assert.equal(app.window.MTDesktop.stageDone(2), false);
  }
});

test('dùng cổng thật của router sau khi xác nhận', async () => {
  const app = launch(lab().handlers);
  await app.load({...C.defaultState(), qos: {enabled: true, upload: '50M', download: '50M'}});
  app.get('studioResumePassword').value = SECRET;
  await app.submit('studioResume');
  const button = app.button('Dùng cổng thật của router');
  assert.equal(button.hidden, false);
  button.onclick();
  assert.match(app.asked.at(-1), /WAN: ether1, ether2/);
  assert.equal(button.hidden, true);
});

test('lệnh xem trước che mật khẩu', async () => {
  const router = lab();
  router.router.stages = stages({system: DONE, wan: VERIFIED});
  const app = launch(router.handlers);
  await connect(app);
  app.window.MTDesktop.renderStage();
  goTo(app, 4);
  app.set('ppp.enabled', true);
  app.set('ppp.sharedBridgeConfirmed', true);
  app.get('stepContent').fire('input', {dataset: {path: 'ppp.usersText'}, value: 'khach,bi-mat-thu,10M/20M', tagName: 'TEXTAREA', type: 'textarea'});
  app.created.find(item => item.textContent === 'Xem lệnh sẽ nạp').onclick();
  const shown = app.created.map(item => item.textContent).find(text => /pppoe-server server add/.test(text));
  assert.match(shown, /password="\*+"/);
  assert.doesNotMatch(shown, /bi-mat-thu/);
});

test('kịch bản WAN giữ dữ liệu, hỏi khi bớt đường có dữ liệu và báo khi thiếu cổng', async () => {
  const app = launch(lab().handlers);
  await connect(app);
  goTo(app, 0);
  app.next();
  const wans = () => app.snapshot();
  let saved;
  app.window.URL = {createObjectURL: blob => { saved = blob; return 'x'; }, revokeObjectURL() {}};
  app.window.Blob = class { constructor(parts) { this.text = parts.join(''); } };
  app.snapshot = () => {
    app.get('stepContent').fire('click', {closest: selector => selector === '[data-action]' ? {dataset: {action: 'save-json'}} : null});
    return JSON.parse(saved.text).data.wan;
  };
  const type = (path, value) => app.get('stepContent').fire('input', {dataset: {path}, value, tagName: 'INPUT', type: 'text'});
  type('wan.0.user', 'fpt');
  type('wan.1.user', 'vnpt');
  app.set('wan.0.ispConfirmed', true);
  app.pick('wanPreset', 'pppoe+dhcp');
  assert.deepEqual(wans().map(w => [w.type, w.user, w.ispConfirmed]), [['pppoe', 'fpt', true], ['dhcp', 'vnpt', false]]);
  assert.match(app.html(), /value="pppoe\+dhcp" selected/);
  app.pick('wanPreset', 'pppoe+pppoe+dhcp');
  assert.deepEqual(wans().map(w => w.type), ['pppoe', 'dhcp', 'pppoe']);
  app.answer = false;
  app.pick('wanPreset', 'pppoe');
  assert.match(app.asked.at(-1), /VNPT/);
  assert.equal(wans().length, 3);
  assert.match(app.html(), /value="pppoe\+pppoe\+dhcp" selected/);
  app.answer = true;
  app.pick('wanPreset', 'pppoe');
  assert.equal(wans().length, 1);
  assert.doesNotMatch(app.html(), /data-path="bypass"/);
  app.set('meta.model', 'Tùy chỉnh');
  app.set('meta.customPorts', 'ether1 ether2');
  app.pick('wanPreset', 'dhcp+dhcp+dhcp');
  assert.match(app.get('toast').textContent, /Không đủ cổng/);
  assert.equal(wans().length, 1);
});

test('mở dự án khác thì ngắt phiên và phải kết nối router trước khi vào trang', async () => {
  const app = launch(lab().handlers);
  await connect(app);
  const data = C.defaultState();
  data.meta.project = 'Khách <b>mới</b>';
  await app.load(data);
  assert.equal(app.window.MTDesktop.stageDone(2), false);
  assert.equal(app.title(), 'Chào mừng');
  assert.equal(app.dialogOpen(), true);
  assert.equal(app.phase(), 1);
  assert.equal(app.get('sideProject').textContent, 'Dự án: Khách <b>mới</b>');
  assert.match(app.html(), /Khách &lt;b&gt;mới/);
  app.get('studioResumePassword').value = SECRET;
  await app.submit('studioResume');
  assert.equal(app.title(), 'Thiết bị & bảo mật');
  assert.doesNotMatch(app.get('sideNav').innerHTML, /disabled/);
  assert.match(app.get('sideProject').textContent, /mới/);
});

test('trang đã nạp không chặn các trang sau dù dự án mở lại không còn mật khẩu WAN', async () => {
  const router = lab();
  router.router.stages = stages({system: DONE, wan: VERIFIED});
  const app = launch(router.handlers);
  await connect(app);
  goTo(app, 1);
  assert.equal(app.title(), 'Đường Internet (WAN)');
  app.next();
  assert.equal(app.title(), 'VLAN & phân cổng');
});

test('bấm "Về trình hướng dẫn" trước khi đọc xong trạng thái vẫn sang trang sau LAN', async () => {
  const router = lab();
  const app = launch(router.handlers);
  await connect(app);
  goTo(app, 2);
  const release = [];
  const read = router.handlers.setup_state;
  router.handlers.setup_state = () => new Promise(resolve => release.push(() => resolve(read())));
  app.button('Device-mode, VPN, NetWatch…').onclick();
  app.get('studioSetupWizard').onclick();
  assert.equal(app.title(), 'Thiết bị & bảo mật');
  release.forEach(run => run());
  await settle();
  assert.equal(app.title(), 'Thiết bị & bảo mật');
  assert.equal(app.get('stageMain').textContent, 'Nạp bước này vào router');
});

test('xóa tệp tạm khi có bước đang chạy cần xác nhận riêng', async () => {
  const router = lab();
  router.handlers.setup_cleanup = () => 1;
  const app = launch(router.handlers);
  await connect(app);
  app.get('stageDialog').onclick();
  await settle();
  const forced = () => app.calls.filter(call => call.command === 'setup_cleanup').map(call => call.args.force);
  await app.get('studioSetupCleanup').onclick();
  router.router.stages.system = progress('running', 1, 1);
  app.get('studioSetupRefresh').onclick();
  await settle();
  app.answer = false;
  await app.get('studioSetupCleanup').onclick();
  assert.match(app.asked.at(-1), /vẫn báo đang chạy Thiết bị & bảo mật/);
  assert.deepEqual(forced(), [false]);
  app.answer = true;
  await app.get('studioSetupCleanup').onclick();
  assert.deepEqual(forced(), [false, true]);
});
