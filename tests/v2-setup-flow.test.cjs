// Chạy desktop.js với DOM giả và Rust giả để kiểm tra luồng Bước 2–4.
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const S = require('../setup-flow.js');

const read = name => fs.readFileSync(path.join(__dirname, '..', name), 'utf8');
const progress = (state = 'none', part = 0, total = 0) => ({state, part, total});
const routerState = changes => ({identity: 'MikroTik', version: '7.21.5', ports: ['ether1', 'ether2', 'ether3', 'ether4', 'ether5'],
  bridgePorts: ['ether3', 'ether4', 'ether5'], gateway: '192.168.10.1/24', step1Done: true,
  deviceMode: {mode: 'home', fetch: true, scheduler: true}, step3: progress(), step4: progress(), ...changes});

test('bước sau chỉ mở khi bước trước đã được xác nhận trên router', () => {
  assert.deepEqual(S.actions(routerState()), {deviceMode: false, step3: true, verify: false, step4: false, wireguard: false, netwatch: false});
  const locked = routerState({deviceMode: {mode: 'home', fetch: false, scheduler: false}});
  assert.deepEqual(S.actions(locked), {deviceMode: true, step3: false, verify: false, step4: false, wireguard: false, netwatch: false});
  assert.deepEqual(S.actions(routerState({step3: progress('ok', 3, 3)})), {deviceMode: false, step3: false, verify: true, step4: false, wireguard: false, netwatch: false});
  assert.equal(S.actions(routerState({step3: progress('verified', 3, 3)})).step4, true);
  assert.equal(S.actions(routerState({step3: progress('ok', 1, 3)})).step3, true);
  assert.equal(S.actions(routerState({step3: progress('error', 1, 3)})).step3, false);
  assert.equal(S.actions(routerState({step1Done: false})).step3, false);
  assert.match(S.progressText(progress('error', 2, 3)), /phần 2\/3/);
});

test('cấu hình lấy cổng thật và gateway từ router, không lấy cổng PPPoE riêng vào LAN', () => {
  const C = require('../core.js');
  const project = C.defaultState();
  Object.assign(project.ppp, {enabled: true, mode: 'port', port: 'ether5'});
  const made = S.projectFor(project, routerState());
  assert.deepEqual(made.lan.selectedPorts, ['ether3', 'ether4']);
  assert.equal(made.lan.gateway, '192.168.10.1/24');
  assert.equal(made.meta.customPorts, 'ether1 ether2 ether3 ether4 ether5');
  assert.equal(project.lan.gateway, '192.168.1.1/24');
});

function start(handlers, storage = new Map()) {
  const byId = new Map();
  const element = () => {
    const listeners = {};
    const item = {
      children: [], dataset: {}, value: '', textContent: '', hidden: false, checked: false, disabled: false, open: false,
      set id(value) { byId.set(value, item); },
      append(...nodes) { item.children.push(...nodes); },
      replaceChildren(...nodes) { item.children = nodes; },
      before() {}, focus() {}, reset() {}, setAttribute() {}, removeAttribute() {},
      addEventListener(type, handler) { (listeners[type] ||= []).push(handler); },
      querySelector: () => element(),
      querySelectorAll: () => [],
      showModal() { item.open = true; },
      close() { item.open = false; (listeners.close || []).forEach(handler => handler()); }
    };
    return item;
  };
  const get = id => {
    if (!byId.has(id)) byId.set(id, element());
    return byId.get(id);
  };
  const created = [];
  const calls = [];
  const stored = [];
  const window = {
    __TAURI__: {core: {invoke: async (command, args) => {
      calls.push({command, args});
      return handlers[command] ? handlers[command](args) : undefined;
    }, Channel: class {}}}
  };
  Object.assign(window, {
    window, console,
    document: {
      getElementById: get,
      createElement: () => { const item = element(); created.push(item); return item; },
      querySelector: () => element(),
      body: element(),
      documentElement: element()
    },
    localStorage: {getItem: key => storage.get(key) ?? null, setItem: (key, value) => { storage.set(key, value); stored.push(value); }},
    matchMedia: () => ({matches: false}),
    confirm: () => true,
    setTimeout: () => 0, clearTimeout() {},
    crypto: globalThis.crypto
  });
  const context = vm.createContext(window);
  for (const file of ['core.js', 'discovery.js', 'lan-setup.js', 'setup-flow.js', 'desktop.js']) vm.runInContext(read(file), context);
  const project = window.MTCore.defaultState();
  project.wan.forEach(wan => Object.assign(wan, {type: 'dhcp'}));
  window.MTDesktop.start({
    projectSnapshot: () => ({data: project}), loadProject() {}, toast() {}, download() {}, copyScript() {},
    state: () => JSON.parse(JSON.stringify(project)), setWireGuard() {}, setLan() {},
    setBypass: text => { project.bypass = text; }, currentPage: () => 2, openPage() {}
  });
  return {get, created, calls, stored, project};
}

const settle = async () => { for (let i = 0; i < 20; i++) await new Promise(resolve => setImmediate(resolve)); };

async function openSetup(handlers, storage) {
  const router = {mac: '48:A9:8A:00:00:01', identity: 'RB951', version: '7.21.5', port: 'ether3', adapter: 'Ethernet', adapterMac: '02:00:00:00:00:01', wired: true};
  const app = start({
    discover_routers: () => ({warnings: [], adapters: [], routers: [router]}),
    router_precheck: () => ({identity: 'MikroTik', version: '7.21.5', board: 'RB951', versionOk: true, leftovers: [{label: 'Bridge', count: 1}], deviceMode: null, ports: []}),
    lan_status: () => ({phase: 'done', part: null, gateway: '192.168.10.1/24'}),
    lan_renew: () => ({outcome: 'ready'}),
    lan_verify: () => ({gateway: '192.168.10.1/24', address: '192.168.10.50', dhcp: true, caPem: 'CA', router: {identity: 'MikroTik'}}),
    ...handlers
  }, storage);
  app.get('desktopDiscover').onclick();
  await settle();
  app.get('studioPrepared').onclick();
  await settle();
  app.get('studioFoundUser').value = 'admin';
  app.get('studioFoundPassword').value = 'test-only-setup';
  await app.get('studioFoundForm').onsubmit({preventDefault() {}});
  await settle();
  app.get('stageDialog').onclick();
  await settle();
  return app;
}

test('Bước 3 gửi các phần do core.js sinh qua phiên có CA, không lưu mật khẩu', async () => {
  const app = await openSetup({setup_state: () => routerState()});
  assert.equal(app.get('studioStep3').disabled, false);
  assert.equal(app.get('studioStep4').disabled, true);
  app.get('studioBypass').value = '192.168.10.9 2';
  await app.get('studioStep3').onclick();
  const sent = app.calls.find(call => call.command === 'setup_apply').args;
  assert.equal(sent.step, 3);
  assert.equal(sent.confirmed, true);
  assert.equal(sent.auth.caPem, 'CA');
  assert.equal(sent.auth.gateway, '192.168.10.1/24');
  assert.equal(sent.parts.length, 3);
  assert.match(sent.parts.map(part => part.script).join(''), /list=BYPASS-WAN2 address=192\.168\.10\.9/);
  assert.equal(app.project.bypass, '192.168.10.9 2');
  assert.ok(!app.stored.join('').includes('test-only-setup'));
});

test('lỗi cấu hình thì không gọi backend; đóng hộp thoại xóa phiên', async () => {
  const app = await openSetup({setup_state: () => routerState()});
  app.get('studioBypass').value = 'sai';
  app.get('studioStep3').onclick();
  assert.match(app.get('studioSetupStatus').textContent, /Bypass dòng 1/);
  app.created.find(item => item.open).close();
  app.get('studioBypass').value = '';
  app.get('studioStep3').onclick();
  assert.ok(!app.calls.some(call => call.command === 'setup_apply'));
});

test('lỗi từ router được hiển thị và nút mở lại theo trạng thái thật', async () => {
  let seen = routerState();
  const app = await openSetup({
    setup_state: () => seen,
    setup_apply: () => { seen = routerState({step3: progress('error', 2, 3)}); return Promise.reject(new Error('Router báo lỗi khi import phần 2/3')); }
  });
  await app.get('studioStep3').onclick();
  assert.match(app.get('studioSetupStatus').textContent, /phần 2\/3/);
  assert.equal(app.get('studioStep3').disabled, true);
  assert.equal(app.get('studioSetupRefresh').disabled, false);
});

test('mở lại ứng dụng vào thẳng API-SSL bằng CA đã lưu, không cần MAC-Telnet', async () => {
  const storage = new Map();
  await openSetup({setup_state: () => routerState()}, storage);
  assert.ok(!storage.get('studio-setup-v1').includes('test-only-setup'));

  const app = start({discover_routers: () => ({warnings: [], adapters: [], routers: []}), setup_state: () => routerState()}, storage);
  app.get('desktopDiscover').onclick();
  await settle();
  assert.equal(app.get('studioResumeBox').hidden, false);
  app.get('studioResumePassword').value = 'test-only-again';
  app.get('studioResume').onsubmit({preventDefault() {}});
  await settle();
  const sent = app.calls.find(call => call.command === 'setup_state').args.auth;
  assert.equal(JSON.stringify(sent), JSON.stringify({gateway: '192.168.10.1/24', username: 'admin', password: 'test-only-again', caPem: 'CA'}));
  assert.ok(!app.calls.some(call => /^(lan_|router_)/.test(call.command)));
  assert.equal(app.get('studioResumePassword').value, '');
  app.get('stageDialog').onclick();
  await settle();
  assert.equal(app.get('studioStep3').disabled, false);
  assert.ok(![...storage.values()].join('').includes('test-only'));
});

test('chưa lưu router nào thì không hiện mục tiếp tục', async () => {
  const app = start({discover_routers: () => ({warnings: [], adapters: [], routers: []})});
  app.get('desktopDiscover').onclick();
  await settle();
  assert.equal(app.get('studioResumeBox').hidden, true);
});

test('Bước 5 chỉ mở sau khi ping Internet, hai mục độc lập với Bước 4', () => {
  const done = S.actions(routerState({step3: progress('verified', 3, 3), step4: progress('error', 1, 2)}));
  assert.equal(done.wireguard, true);
  assert.equal(done.netwatch, true);
  assert.equal(S.actions(routerState({step3: progress('ok', 3, 3)})).wireguard, false);
});

test('NetWatch: dòng thiết bị, CA cho RouterOS cũ và thông báo kết quả', () => {
  assert.equal(S.netwatchModel('RB5009'), 'RB5009');
  assert.equal(S.netwatchModel('hAP ax3'), 'hAP');
  assert.equal(S.netwatchModel('RB951Ui-2HnD'), 'MikroTik');
  assert.equal(S.needsCa('7.18.2 (stable)'), true);
  assert.equal(S.needsCa('7.19 (stable)'), false);
  assert.match(S.netwatchMessage('receiving'), /đã nhận dữ liệu/);
  assert.match(S.netwatchMessage('waiting'), /chưa ghi nhận/);
});

test('ô CA của NetWatch là tùy chọn và nói rõ CA mặc định', () => {
  const source = require('node:fs').readFileSync(require('node:path').join(__dirname, '..', 'desktop.js'), 'utf8');
  assert.match(source, /for="studioNwCa">[^<]*tùy chọn[^<]*Để trống[^<]*ISRG/);
  assert.doesNotMatch(source, /id="studioNwCa"[^>]*required/);
});

test('mật khẩu NetWatch không được lưu và ô nhập là type=password', () => {
  const source = require('node:fs').readFileSync(require('node:path').join(__dirname, '..', 'desktop.js'), 'utf8');
  assert.match(source, /id="studioNwPassword" type="password"/);
  assert.doesNotMatch(source, /localStorage\.setItem\([^)]*(password|account)/i);
});

test('dòng việc tiếp theo chỉ đúng nút cần bấm', () => {
  const router = {step1Done: true, deviceMode: {fetch: true, scheduler: true}, step3: {state: 'none'}, step4: {state: 'none'}};
  // Nạp từng trang là đường chính; router không trả `stages` cũng không lỗi.
  assert.match(S.nextAction(router), /Về trình hướng dẫn.*02 Thiết bị/);
  assert.match(S.nextAction({...router, stages: {system: {state: 'ok', part: 1, total: 1}}}), /03 Đường Internet/);
  assert.match(S.nextAction({...router, stages: {wan: {state: 'ok', part: 2, total: 2}}}), /Kiểm tra Internet/);
  assert.match(S.nextAction({...router, step3: {state: 'ok', part: 1, total: 3}}), /Cài WAN và Firewall/);
  assert.match(S.nextAction({...router, step3: {state: 'verified'}}), /tùy chọn/);
  assert.match(S.nextAction({...router, deviceMode: {}}), /Bước 2/);
  assert.match(S.nextAction({...router, step1Done: false}), /Bước 1/);
});
