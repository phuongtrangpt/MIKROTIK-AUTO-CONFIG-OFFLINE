// Bước 3 và 4 trên router đã qua Bước 1. Cập nhật mẫu cho test Rust: STUDIO_UPDATE_FIXTURES=1.
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const C = require('../core.js');

function state() {
  const s = C.defaultState();
  s.wan.forEach((w, i) => Object.assign(w, {user: 'lab' + (i + 1), password: 'pa"ss;[/system reset]', pppoeMode: 'direct', ispConfirmed: true}));
  Object.assign(s.wan[0], {pppoeMode: 'tagged', vlanId: '35', probe: '1.1.1.1'});
  Object.assign(s.wan[1], {type: 'dhcp', probe: '9.9.9.9'});
  s.meta.model = 'Tùy chỉnh';
  s.meta.customPorts = 'ether1 ether2 ether3 ether4 ether5';
  Object.assign(s.lan, {portMode: 'custom', selectedPorts: ['ether3', 'ether4']});
  Object.assign(s.system, {ssh: true, remoteWinbox: true, remoteWinboxSources: '198.51.100.2'});
  s.bypass = '192.168.1.50 2\n203.0.113.9/24, WAN1';
  s.vlans = [{id: 10, name: 'vlan10', mode: 'routed', gateway: '192.168.10.1/24', dhcp: true, poolStart: '', poolEnd: '', internet: true, trunkPorts: [], accessPorts: ['ether4']}];
  Object.assign(s.ppp, {enabled: true, mode: 'port', port: 'ether5', usersText: 'lab-user,x;y,10M/20M'});
  s.qos.enabled = true;
  return s;
}
const parts = step => {
  const result = C.setupScripts(state(), step);
  assert.deepEqual(result.errors, []);
  return result.parts;
};
const text = step => parts(step).map(p => p.script).join('');
const flat = list => list.map(p => '# === ' + p.title + '\n' + p.script.replaceAll('\r\n', '\n')).join('');

test('mẫu cho test Rust khớp với core.js', () => {
  for (const step of [3, 4]) {
    const file = path.join(__dirname, 'setup', 'step' + step + '.rsc');
    const made = flat(parts(step));
    if (process.env.STUDIO_UPDATE_FIXTURES) fs.writeFileSync(file, made);
    assert.equal(fs.readFileSync(file, 'utf8').replaceAll('\r\n', '\n'), made);
  }
});

test('Bước 3 không tạo lại LAN, DHCP, api-ssl và không chứa phần của Bước 4', () => {
  const script = text(3);
  for (const forbidden of ['/interface bridge', '/ip pool', '/ip dhcp-server', 'set api-ssl', '/ppp ', '/queue', 'vlan10']) {
    assert.ok(!script.includes(forbidden), forbidden);
  }
  assert.ok(!script.includes('add address=192.168.1.1/24'));
});

test('accept WinBox và API-SSL trước drop, bật WAN sau cùng', () => {
  const script = text(3);
  const at = needle => { const i = script.indexOf(needle); assert.ok(i >= 0, needle); return i; };
  assert.ok(at('dst-port=8291 comment="WinBox always open"') < at('action=drop'));
  assert.ok(at('comment="Management LAN API-SSL"') < at('comment="Drop all other input"'));
  assert.ok(at('comment="Default deny forward"') < at('/interface pppoe-client add'));
  assert.ok(at('/ip firewall nat add') < at('/ip dhcp-client add'));
});

test('mọi lệnh cài tiếp đều là lệnh của script tổng', () => {
  const full = new Set(C.render({...state(), bypass: ''}).script.split('\r\n'));
  for (const step of [3, 4]) {
    for (const line of text(step).split('\r\n').filter(Boolean)) {
      assert.ok(full.has(line) || line.includes('BYPASS-WAN') || line.includes('studio-bypass'), line);
    }
  }
});

test('script tổng của bản web không đổi khi có bypass', () => {
  assert.equal(C.render(state()).script, C.render({...state(), bypass: ''}).script);
});

test('bypass đặt trước PCC, rule nguồn trước rule đích, chỉ dùng comment của app', () => {
  const script = text(3);
  const at = needle => { const i = script.indexOf(needle); assert.ok(i >= 0, needle); return i; };
  assert.match(script, /list=BYPASS-WAN1 address=203\.0\.113\.0\/24 comment="studio-bypass"/);
  assert.match(script, /list=BYPASS-WAN2 address=192\.168\.1\.50 comment="studio-bypass"/);
  assert.ok(at('comment="Inbound WAN2"') < at('src-address-list=BYPASS-WAN1'));
  assert.ok(at('src-address-list=BYPASS-WAN2') < at('dst-address-list=BYPASS-WAN1'));
  assert.ok(at('dst-address-list=BYPASS-WAN2 dst-address-type') < at('per-connection-classifier'));
  const failover = state();
  failover.system.wanMode = 'failover';
  const result = C.setupScripts(failover, 3);
  assert.match(result.parts[2].script, /studio-bypass[\s\S]*new-routing-mark=rt_WAN2/);
  assert.doesNotMatch(result.parts[2].script, /per-connection-classifier/);
});

test('bypass từ chối đầu vào xấu', () => {
  for (const [line, wans] of [['1.2.3.4 3', 2], ['1.2.3.4/0 1', 2], ['1.2.3.4/33 1', 2], ['300.1.1.1 1', 2],
    ['1.2.3.4; /system reset 1', 2], ['1.2.3.4 1', 1], ['1.2.3.4 1\n1.2.3.4/32 2', 2]]) {
    const result = C.parseBypass(line, wans);
    assert.ok(result.errors.length, line);
  }
  assert.deepEqual(C.parseBypass('# ghi chú\n\n10.1.2.3/8 1', 2).entries, [{address: '10.0.0.0/8', wan: 1}]);
  const bad = state();
  bad.bypass = 'x';
  assert.deepEqual(C.setupScripts(bad, 3).parts, []);
});

test('Bước 4 bật vlan-filtering sau cùng và thêm mạng VLAN, PPPoE vào address-list', () => {
  const list = parts(4);
  assert.deepEqual(list.map(p => p.title), ['VLAN', 'PPPoE Server', 'QoS (PCQ)', 'Bật vlan-filtering']);
  assert.equal(list.at(-1).script, '/interface bridge set bridge-LAN vlan-filtering=yes\r\n');
  assert.equal(text(4).match(/vlan-filtering=yes/g).length, 1);
  assert.match(list[0].script, /list=AUTO-LOCAL address=192\.168\.10\.0\/24/);
  assert.match(list[0].script, /list=AUTO-LOCAL address=10\.20\.0\.0\/24/);
  assert.ok(!list[0].script.includes('address=192.168.1.0/24'));
  const nothing = state();
  nothing.vlans = [];
  nothing.ppp.enabled = false;
  nothing.qos.enabled = false;
  assert.match(C.setupScripts(nothing, 4).errors.join(' '), /không có gì/);
});

test('PPPoE không kèm VLAN vẫn nhận đủ address-list', () => {
  const s = state();
  s.vlans = [];
  const result = C.setupScripts(s, 4);
  assert.deepEqual(result.errors, []);
  assert.equal(result.parts[0].title, 'PPPoE Server');
  assert.match(result.parts[0].script, /list=AUTO-INET address=10\.20\.0\.0\/24/);
});

test('VLAN tên LAN có DHCP bị báo trùng pool-LAN; tên khác thì không', () => {
  const s = state();
  s.vlans[0].name = 'LAN';
  assert.ok(C.validate(s).errors.some(e => e.includes('pool-LAN')));
  s.vlans[0].dhcp = false;
  assert.ok(!C.validate(s).errors.some(e => e.includes('pool-LAN')));
  assert.ok(!C.validate(state()).errors.some(e => e.includes('pool-LAN')));
});
