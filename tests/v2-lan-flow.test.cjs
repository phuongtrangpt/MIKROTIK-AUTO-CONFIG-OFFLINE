// Chạy desktop.js với DOM giả và Rust giả để kiểm tra luồng Bước 1 khi kết quả lỗi hoặc đến muộn.
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const read = name => fs.readFileSync(path.join(__dirname, '..', name), 'utf8');

function start(handlers) {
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
  const patches = [];
  // Trong trình duyệt `window` chính là đối tượng toàn cục của script.
  const window = {
    __TAURI__: {core: {invoke: async (command, args) => {
      calls.push(command);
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
    localStorage: {getItem: () => null, setItem() {}},
    matchMedia: () => ({matches: false}),
    confirm: () => true,
    setTimeout: () => 0, clearTimeout() {},
    crypto: globalThis.crypto
  });
  const context = vm.createContext(window);
  for (const file of ['core.js', 'discovery.js', 'lan-setup.js', 'desktop.js']) vm.runInContext(read(file), context);
  const project = window.MTCore.defaultState();
  window.MTDesktop.start({
    projectSnapshot: () => ({data: project}), loadProject() {}, toast() {}, download() {}, copyScript() {},
    state: () => project, setWireGuard() {}, setLan: patch => patches.push({...patch})
  });
  return {get, created, calls, patches, window};
}

const settle = () => new Promise(resolve => setImmediate(resolve));
const router = {mac: '48:A9:8A:00:00:01', identity: 'RB951', board: 'RB951Ui-2HnD', version: '7.21.5', platform: 'MikroTik',
  port: 'ether3', ip: null, uptime: 5, adapter: 'Ethernet', adapterMac: '02:00:00:00:00:01', wired: true};
const report = leftovers => ({identity: 'MikroTik', version: '7.21.5', board: 'RB951Ui-2HnD', versionOk: true,
  leftovers, deviceMode: null, ports: ['ether1', 'ether2', 'ether3', 'ether4', 'ether5']});
const scan = {warnings: [], adapters: [], routers: [router]};

async function precheck(handlers) {
  const app = start({discover_routers: () => scan, ...handlers});
  app.get('desktopDiscover').onclick();
  await settle();
  const choose = app.created.find(item => item.textContent === 'Chọn');
  await choose.onclick();
  app.get('studioFoundUser').value = 'admin';
  app.get('studioFoundPassword').value = 'test-only';
  const done = app.get('studioFoundForm').onsubmit({preventDefault() {}});
  return {...app, done};
}

test('lan_status lỗi trên router còn cấu hình thì mời kiểm tra lại, không gợi ý reset', async () => {
  const app = await precheck({
    router_precheck: () => report([{label: 'Bridge', count: 1}]),
    lan_status: () => Promise.reject(new Error('tạm thời'))
  });
  app.get('studioReset').hidden = true;
  await app.done;
  assert.equal(app.get('studioReset').hidden, true);
  assert.match(app.get('studioPrecheckStatus').textContent, /kiểm tra lại/);
});

for (const [name, leave] of [
  ['đóng hộp thoại', app => app.created.find(item => item.open).close()],
  ['bấm Tìm router', app => app.get('desktopDiscover').onclick()]
]) {
  for (const slow of ['router_precheck', 'lan_status']) {
    test(name + ' khi ' + slow + ' đang chạy thì kết quả muộn bị bỏ', async () => {
      let release;
      const values = {router_precheck: report([{label: 'Bridge', count: 1}]),
        lan_status: {phase: 'done', part: null, gateway: '192.168.10.1/24'}};
      const handlers = {router_precheck: () => values.router_precheck, lan_status: () => values.lan_status};
      handlers[slow] = () => new Promise(resolve => { release = () => resolve(values[slow]); });
      const app = await precheck(handlers);
      await settle();
      leave(app);
      const before = app.calls.length;
      release();
      await app.done;
      await settle();
      assert.ok(!app.calls.slice(before).some(command => command.startsWith('lan_')));
      assert.deepEqual(app.patches, []);
    });
  }
}

test('tiếp tục router đã xong Bước 1 chỉ đưa gateway về dự án', async () => {
  const app = await precheck({
    router_precheck: () => report([{label: 'Bridge', count: 1}]),
    lan_status: () => ({phase: 'done', part: null, gateway: '192.168.10.1/24'}),
    lan_renew: () => ({outcome: 'ready', address: '192.168.10.50'}),
    lan_verify: () => ({gateway: '192.168.10.1/24', address: '192.168.10.50', dhcp: true, caPem: 'x', router: {identity: 'MikroTik'}})
  });
  await app.done;
  for (let i = 0; i < 5; i++) await settle();
  assert.deepEqual(app.patches, [{gateway: '192.168.10.1/24'}]);
});

test('cổng SFP vào LAN được nêu trong nội dung xác nhận Bước 1', async () => {
  const app = await precheck({router_precheck: () => ({...report([]), ports: ['ether1', 'sfp-sfpplus1', 'sfp-sfpplus2', 'sfp-sfpplus3']})});
  await app.done;
  const asked = [];
  app.window.confirm = text => { asked.push(text); return false; };
  app.get('studioLanPorts').querySelectorAll = () => [{value: 'ether3'}, {value: 'sfp-sfpplus3'}];
  await app.get('studioLanForm').onsubmit({preventDefault() {}});
  assert.match(asked[0], /Cổng SFP sẽ vào LAN: sfp-sfpplus3\. Không cắm cáp nhà mạng/);
  assert.ok(!app.calls.includes('lan_apply'));
});

test('không đủ cổng cho WAN thì bấm dùng cổng đề xuất có báo lý do', async () => {
  const app = await precheck({router_precheck: () => ({...report([]), ports: ['ether1']})});
  await app.done;
  app.get('studioLanUsePorts').onclick();
  assert.match(app.get('studioPrecheckStatus').textContent, /không đủ cổng cho 2 WAN/);
});
