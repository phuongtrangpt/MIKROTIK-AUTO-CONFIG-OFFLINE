// Bước 2: báo KTV bấm nút trên router, dò thấy router khởi động lại thì yêu cầu đăng nhập lại.
const test = require('node:test');
const assert = require('node:assert/strict');
const {launch, settle} = require('./support/desktop.cjs');
const S = require('../setup-flow.js');

const SECRET = 'test-only-mode-secret';
const none = {state: 'none', part: 0, total: 0};
const mode = on => ({mode: 'home', fetch: on, scheduler: on});
const state = on => ({identity: 'LAB', version: '7.21.5', ports: ['ether1', 'ether2', 'ether3', 'ether4', 'ether5'], bridgePorts: ['ether3', 'ether4', 'ether5'],
  gateway: '192.168.88.1/24', step1Done: true, deviceMode: mode(on), step3: none, step4: none, stages: {system: none, wan: none, vlan: none, ppp: none, qos: none}});
const neighbor = uptime => ({mac: '48:A9:8A:00:00:01', ip: '192.168.88.1', uptime, version: '7.21.5', wired: true, port: 'bridge-LAN/ether5'});
const count = (app, command) => app.calls.filter(call => call.command === command).length;
const status = app => app.get('studioModeStatus').textContent;
const phase = app => ['studioModePhase1', 'studioModePhase2', 'studioModeForm'].findIndex(id => !app.get(id).hidden) + 1;

/** Router giả: `up` là trả lời API, `on` là device-mode đã bật, `uptime` là giá trị MNDP báo. */
async function open(changes = {}) {
  const lab = {up: true, on: false, uptime: 900, sent: () => new Promise(() => {}), ...changes};
  const app = launch({
    setup_state: ({auth}) => {
      if (!lab.up) throw 'Không mở được TCP cổng 8729 (TimedOut).';
      if (auth.password !== SECRET) throw 'Đăng nhập RouterOS thất bại. Kiểm tra tài khoản, mật khẩu và quyền API.';
      return state(lab.on);
    },
    setup_device_mode: args => { assert.equal(args.confirmed, true); return lab.sent(); },
    discover_routers: () => ({warnings: [], adapters: [], routers: lab.uptime === null ? [] : [neighbor(lab.uptime)]})
  });
  app.get('desktopDiscover').onclick();
  await settle();
  app.get('studioResumePassword').value = SECRET;
  await app.submit('studioResume');
  return {app, lab};
}
async function login(app, password = SECRET) {
  app.get('studioModePassword').value = password;
  await app.submit('studioModeForm');
}
/** Bấm nút trên router: mất kết nối rồi thấy lại với thời gian hoạt động ngắn. */
async function press(app, lab, on = true) {
  Object.assign(lab, {up: false, uptime: null});
  await settle();
  assert.match(status(app), /đang khởi động lại/);
  app.clock += 90000;
  Object.assign(lab, {uptime: 20, on});
  await settle();
}

test('nhận ra router vừa khởi động lại theo MAC hoặc IP gateway', () => {
  const known = {gateway: '192.168.88.1/24', mac: '48:A9:8A:00:00:01', sentAt: 0};
  assert.equal(S.rebooted(neighbor(20), known, 90000), true);
  assert.equal(S.rebooted(neighbor(900), known, 90000), false, 'chưa khởi động lại');
  assert.equal(S.rebooted({...neighbor(20), mac: 'khác'}, known, 90000), true, 'bridge đổi MAC nhưng cùng IP');
  assert.equal(S.rebooted({...neighbor(20), mac: 'khác', ip: null}, known, 90000), false, 'router khác');
  assert.equal(S.rebooted({...neighbor(20), mac: 'khác', ip: null}, {...known, mac: undefined}, 90000), false);
  assert.equal(S.pressLeft(0, 65000), 'Còn 3:55 để bấm nút');
  assert.match(S.pressLeft(0, 300000), /hết 5 phút/);
});

test('tự mở màn device-mode; chỉ gửi lệnh khi KTV bấm; khởi động lại xong thì nhập lại mật khẩu', async () => {
  const {app, lab} = await open();
  assert.equal(app.dialogOpen(), true);
  assert.equal(app.get('studioMode').hidden, false);
  assert.equal(phase(app), 1);
  assert.equal(count(app, 'setup_device_mode'), 0);
  app.get('studioModeStart').onclick();
  app.get('studioModeStart').onclick();
  await settle();
  assert.equal(count(app, 'setup_device_mode'), 1);
  assert.equal(phase(app), 2);
  assert.match(status(app), /chờ bạn bấm nút/);
  assert.match(app.get('studioModeLeft').textContent, /Còn [45]:/);
  await press(app, lab);
  assert.equal(phase(app), 3);
  assert.equal(app.get('studioModeUser').value, 'admin');
  assert.equal(app.get('studioModePassword').value, '');
  // Phiên cũ đã bỏ: không còn lệnh nào dùng mật khẩu cũ khi KTV chưa nhập.
  const before = count(app, 'setup_state');
  await settle();
  assert.equal(count(app, 'setup_state'), before);
  assert.equal(app.get('stageMain').textContent, 'Kết nối lại router');
  lab.up = true;
  await login(app, 'sai');
  assert.match(status(app), /Đăng nhập RouterOS thất bại/);
  assert.equal(count(app, 'setup_state'), before + 1, 'sai mật khẩu thì không tự thử lại');
  assert.equal(app.get('studioModePassword').value, '');
  await login(app);
  assert.equal(app.dialogOpen(), false);
  assert.equal(app.title(), 'Thiết bị & bảo mật');
  assert.match(app.note(), /device-mode đã bật/);
  assert.equal(app.get('stageMain').textContent, 'Nạp bước này vào router');
  assert.ok(![...app.stored.values()].join('').includes(SECRET));
});

test('đăng nhập khi API-SSL chưa mở thì tự thử lại; vẫn chưa bật thì quay về chặng 1', async () => {
  const {app, lab} = await open();
  app.get('studioModeStart').onclick();
  await settle();
  await press(app, lab, false);
  app.get('studioModePassword').value = SECRET;
  app.get('studioModeForm').onsubmit({preventDefault() {}});
  await new Promise(resolve => setImmediate(resolve));
  assert.match(status(app), /thử lại lần|Đang đăng nhập/);
  lab.up = true;
  await settle();
  assert.equal(phase(app), 1);
  assert.match(status(app), /vẫn tắt/);
  app.get('studioModeStart').onclick();
  await settle();
  assert.equal(count(app, 'setup_device_mode'), 2);
});

test('router từ chối, hết hạn hoặc đã bật sẵn', async () => {
  const refused = await open({sent: () => { throw 'Router từ chối đổi device-mode.'; }});
  refused.app.get('studioModeStart').onclick();
  await settle();
  assert.equal(phase(refused.app), 1);
  assert.match(status(refused.app), /từ chối/);

  const expired = await open({sent: () => 'expired'});
  expired.app.get('studioModeStart').onclick();
  await settle();
  assert.equal(phase(expired.app), 1);
  assert.match(status(expired.app), /hết 5 phút/);

  const {app, lab} = await open();
  lab.sent = () => { lab.on = true; return 'ready'; };
  app.get('studioModeStart').onclick();
  await settle();
  assert.equal(app.dialogOpen(), false, 'đã bật sẵn thì router không khởi động lại, không cần đăng nhập lại');
  assert.equal(app.get('stageMain').textContent, 'Nạp bước này vào router');
});

test('đóng lúc đang chờ thì mở lại xem tiếp, không gửi lệnh lần hai', async () => {
  const {app, lab} = await open();
  app.get('studioModeStart').onclick();
  await settle();
  app.close();
  await settle();
  const scans = count(app, 'discover_routers');
  await settle();
  assert.equal(count(app, 'discover_routers'), scans, 'đóng thì dừng dò');
  app.main();
  await settle();
  assert.equal(phase(app), 2);
  assert.equal(count(app, 'setup_device_mode'), 1);
  await press(app, lab);
  assert.equal(phase(app), 3);
  app.close();
  assert.equal(app.get('stageMain').textContent, 'Kết nối lại router');
});
