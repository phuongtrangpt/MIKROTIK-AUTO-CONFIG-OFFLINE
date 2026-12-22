// Chia WAN/LAN từ cổng đọc trên router, theo từng dòng máy (dữ liệu giả định, không phải từ máy thật).
const test = require('node:test');
const assert = require('node:assert/strict');
const L = require('../lan-setup.js');
const F = require('../setup-flow.js');
const C = require('../core.js');

const range = (prefix, from, to) => Array.from({length: to - from + 1}, (_, i) => prefix + (from + i));
const ports = names => names.map(name => ({name, defaultName: name, kind: L.kindOf(name)}));
const WAN = ['ether1', 'ether2'];
const MODELS = {
  'hAP lite': range('ether', 1, 4),
  'RB951Ui-2HnD': range('ether', 1, 5),
  'hEX RB750Gr3': range('ether', 1, 5),
  'E50UG': range('ether', 1, 5),
  'L009': [...range('ether', 1, 8), 'sfp1'],
  'hAP ac2': range('ether', 1, 5),
  'hAP ax2': range('ether', 1, 5),
  'hAP ax3': range('ether', 1, 5),
  'RB4011': [...range('ether', 1, 10), 'sfp-sfpplus1'],
  'RB5009': [...range('ether', 1, 8), 'sfp-sfpplus1'],
  'CCR2004-16G-2S+': [...range('ether', 1, 16), 'sfp-sfpplus1', 'sfp-sfpplus2']
};

test('mặc định ether1, ether2 là WAN, từ ether3 là LAN, SFP chưa gán', () => {
  for (const [model, names] of Object.entries(MODELS)) {
    const split = L.splitPorts(ports(names), {wanPorts: WAN, connected: 'ether3'});
    assert.deepEqual(split.wan, WAN, model);
    assert.equal(split.changed, false, model);
    assert.deepEqual(split.lan, names.filter(name => /^ether/.test(name)).slice(2), model);
    assert.equal(split.notes.some(note => note.includes('SFP')), names.some(name => name.startsWith('sfp')), model);
  }
});

test('CCR2004-1G-12S+2XS: cổng đang cắm giữ LAN, WAN sang SFP+', () => {
  const names = ['ether1', ...range('sfp-sfpplus', 1, 12), 'sfp28-1', 'sfp28-2'];
  const first = L.splitPorts(ports(names), {wanPorts: WAN, connected: 'ether1'});
  assert.deepEqual(first.wan, ['sfp-sfpplus1', 'sfp-sfpplus2']);
  assert.equal(first.changed, true);
  assert.ok(first.lan.includes('ether1'));
  const applied = L.splitPorts(ports(names), {wanPorts: first.wan, connected: 'ether1'});
  assert.equal(applied.changed, false);
  assert.deepEqual(applied.lan, names.filter(name => !first.wan.includes(name)));
});

test('cổng đang cắm luôn là LAN, kể cả SFP hay ngoài lựa chọn của dự án', () => {
  const rb = ports(MODELS.RB5009);
  assert.ok(L.splitPorts(rb, {wanPorts: WAN, connected: 'sfp-sfpplus1'}).lan.includes('sfp-sfpplus1'));
  assert.deepEqual(L.splitPorts(rb, {wanPorts: WAN, connected: 'ether4', selected: ['ether3']}).lan, ['ether3', 'ether4']);
  const onWan = L.splitPorts(rb, {wanPorts: WAN, connected: 'ether1'});
  assert.ok(!onWan.lan.includes('ether1'));
  assert.match(onWan.notes.join(' '), /cổng WAN ether1/);
});

test('không đủ cổng thì báo không còn LAN', () => {
  const split = L.splitPorts(ports(['ether1', 'ether2']), {wanPorts: WAN, connected: 'ether9'});
  assert.equal(split.hasLan, false);
  assert.match(split.notes.join(' '), /Không còn cổng LAN/);
  const one = L.splitPorts(ports(['ether1']), {wanPorts: WAN, connected: 'ether1'});
  assert.deepEqual(one.wan, ['', '']);
  assert.deepEqual(one.lan, ['ether1']);
});

test('cổng đổi tên vẫn chia theo default-name', () => {
  const list = ports(MODELS.RB5009);
  list[2].name = 'uplink';
  assert.ok(L.splitPorts(list, {wanPorts: WAN, connected: 'ether4'}).lan.includes('uplink'));
});

test('mô tả phần cứng và cảnh báo máy yếu', () => {
  const hardware = {board: 'hAP lite', architecture: 'smips', totalMemory: 33554432, freeMemory: 10485760,
    totalFlash: 16777216, freeFlash: 7864320, ports: ports(MODELS['hAP lite']), wifiDriver: 'wireless',
    wifiRadios: 1, switchChips: ['Atheros-8227'], vlanOffload: 'unsupported', constrained: true, warnings: ['cảnh báo']};
  const text = L.describeHardware(hardware).join('\n');
  assert.match(text, /smips.*RAM trống 10 MB\/32 MB.*Flash trống 7\.5 MB\/16 MB/);
  assert.match(text, /4 cổng đồng.*gói wireless, 1 card/);
  assert.match(text, /mất Hardware Offload/);
  assert.deepEqual(L.describeHardware(undefined), []);
  const project = C.defaultState();
  Object.assign(project.ppp, {enabled: true, usersText: Array.from({length: 60}, (_, i) => 'u' + i + ',p').join('\n')});
  project.qos.enabled = true;
  assert.equal(F.loadWarnings(hardware, project, 4).length, 2);
  assert.deepEqual(F.loadWarnings({...hardware, constrained: false}, project, 4), []);
});

test('script sinh ra không tắt Hardware Offload, không ghi log ra đĩa, không fasttrack', () => {
  const project = C.defaultState();
  const script = C.renderStages(project).map(stage => stage.script).join('');
  for (const forbidden of ['hw=no', '/system logging', 'fasttrack']) assert.ok(!script.includes(forbidden), forbidden);
  assert.ok(script.includes('/interface bridge add name=bridge-LAN'));
});

test('bảng model gợi ý của bản web khai đúng cổng', () => {
  assert.equal(C.MODELS['hAP lite'].length, 4);
  assert.equal(C.MODELS['CCR2004-1G-12S+2XS'].filter(name => name.startsWith('ether')).length, 1);
});

test('máy ít cổng đồng: nhắc rõ cổng SFP sẽ vào LAN', () => {
  const names = ['ether1', ...range('sfp-sfpplus', 1, 4)];
  const split = L.splitPorts(ports(names), {wanPorts: WAN, connected: 'ether1'});
  assert.match(split.notes.join(' '), /Cổng SFP sẽ vào LAN: sfp-sfpplus3, sfp-sfpplus4\. Không cắm cáp nhà mạng/);
  assert.equal(L.sfpWarning(ports(names), ['ether1']), '');
});

test('cổng tên có khoảng trắng bị bỏ qua, không chặn Bước 3', () => {
  const router = {ports: ['ether1', 'ether2', 'ether3', 'ether4', 'uplink du phong'],
    bridgePorts: ['ether3', 'uplink du phong'], gateway: '192.168.1.1/24', identity: 'x', version: '7.21.5',
    step3: {state: 'none'}, step4: {state: 'none'}};
  const state = C.defaultState();
  state.wan.forEach((w, i) => Object.assign(w, {user: 'u' + i, password: 'p', pppoeMode: 'direct', ispConfirmed: true}));
  const project = F.projectFor(state, router);
  assert.equal(project.meta.customPorts, 'ether1 ether2 ether3 ether4');
  assert.deepEqual(project.lan.selectedPorts, ['ether3']);
  assert.deepEqual(C.setupScripts(project, 3).errors, []);
  assert.match(F.describe(router).at(-1), /"uplink du phong"/);
  assert.deepEqual(F.portWarnings({ports: ['ether1']}), []);
});
