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
function dhcpState(count) {
  const s = C.defaultState();
  s.wan = Array.from({length: count}, (_, i) => ({...s.wan[0], label: 'WAN' + (i + 1), port: 'ether' + (i + 1), type: 'dhcp'}));
  return s;
}
const parts = step => {
  const result = C.setupScripts(state(), step);
  assert.deepEqual(result.errors, []);
  return result.parts;
};
const STAGES = [31, 32, 41, 42, 43];
const stageParts = (stage, s = state()) => {
  const result = C.stageScripts(s, stage);
  assert.deepEqual(result.errors, [], 'mô-đun ' + stage);
  return result.parts;
};
const commands = list => list.flatMap(p => p.script.split('\r\n').filter(Boolean));
const text = step => parts(step).map(p => p.script).join('');
const flat = list => list.map(p => '# === ' + p.title + '\n' + p.script.replaceAll('\r\n', '\n')).join('');

test('mẫu cho test Rust khớp với core.js', () => {
  for (const step of [3, 4, ...STAGES]) {
    const file = path.join(__dirname, 'setup', (step < 10 ? 'step' : 'stage') + step + '.rsc');
    const made = flat(step < 10 ? parts(step) : stageParts(step));
    if (process.env.STUDIO_UPDATE_FIXTURES) fs.writeFileSync(file, made);
    assert.equal(fs.readFileSync(file, 'utf8').replaceAll('\r\n', '\n'), made);
  }
  const file = path.join(__dirname, 'setup', 'dhcp4.rsc');
  const made = flat(stageParts(32, dhcpState(4)));
  if (process.env.STUDIO_UPDATE_FIXTURES) fs.writeFileSync(file, made);
  assert.equal(fs.readFileSync(file, 'utf8').replaceAll('\r\n', '\n'), made);
});

const unquote = value => value.replace(/\\(["\\$])/g, '$1');
const clients = s => {
  const result = C.render(s);
  assert.deepEqual(result.errors, []);
  return result.script.split('\r\n').filter(line => line.startsWith('/ip dhcp-client add'));
};

test('nhiều WAN DHCP: route của từng đường gắn với cổng của nó trong mọi bảng', () => {
  for (const count of [2, 3, 4]) {
    const lines = clients(dhcpState(count));
    assert.equal(lines.length, count);
    lines.forEach((line, i) => {
      assert.match(line, new RegExp('interface=ether' + (i + 1) + ' .*add-default-route=no script="'));
      assert.doesNotMatch(line, /default-route-tables/);
      const script = unquote(line.split(' script=')[1].slice(1, -1));
      assert.ok(script.includes('($"gateway-address" . "%ether' + (i + 1) + '")'));
      const routes = [...script.matchAll(/add dst-address=0\.0\.0\.0\/0 gateway=\$studioGw routing-table=(\S+) distance=(\d) check-gateway=ping comment="([^"]+)"/g)];
      assert.deepEqual(routes.map(m => [m[1], Number(m[2])]),
        [['main', i + 1], ...Array.from({length: count}, (_, n) => ['rt_WAN' + (n + 1), n === i ? 1 : i < n ? i + 2 : i + 1])]);
      if (count === 2) assert.ok(routes.every(m => Number(m[2]) <= 2), 'hai WAN chỉ dùng distance 1 và 2');
      assert.deepEqual(routes.map(m => m[3]), routes.map(m => 'AUTO dhcp WAN' + (i + 1) + ' ' + m[1]));
      // Mất lease chỉ gỡ route của chính WAN này.
      assert.ok(script.endsWith('else={ /ip route remove [find where comment~"^AUTO dhcp WAN' + (i + 1) + ' "] }'));
      assert.equal(script.split('{').length, script.split('}').length);
    });
  }
});

test('DHCP đi cùng PPPoE cũng gắn cổng; một WAN DHCP giữ route động', () => {
  const mixed = dhcpState(2);
  Object.assign(mixed.wan[0], {type: 'pppoe', user: 'u', password: 'p', pppoeMode: 'direct', ispConfirmed: true});
  const [line, ...rest] = clients(mixed);
  assert.equal(rest.length, 0);
  assert.match(line, /%ether2.*AUTO dhcp WAN2 rt_WAN1/);
  assert.deepEqual(clients(dhcpState(1)), ['/ip dhcp-client add interface=ether1 use-peer-dns=no use-peer-ntp=no disabled=no ' +
    'add-default-route=yes default-route-tables=main:1 check-gateway=ping']);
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

test('nạp từng trang cho đúng tập lệnh của nạp gộp, không lặp dòng nào', () => {
  for (const [step, stages] of [[3, [31, 32]], [4, [41, 42, 43]]]) {
    const each = stages.flatMap(stage => commands(stageParts(stage)));
    assert.deepEqual([...each].sort(), commands(parts(step)).sort());
    const lists = each.filter(line => line.includes('address-list add'));
    assert.equal(new Set(lists).size, lists.length);
  }
  // WAN IP tĩnh: mạng nối trực tiếp đi cùng bước WAN.
  const s = state();
  Object.assign(s.wan[1], {type: 'static', ip: '203.0.113.2/30', gateway: '203.0.113.1', probe: ''});
  assert.ok(!commands(stageParts(31, s)).join().includes('203.0.113'));
  assert.match(stageParts(32, s)[0].script, /list=AUTO-LOCAL address=203\.0\.113\.0\/30/);
  assert.deepEqual([31, 32].flatMap(n => commands(stageParts(n, s))).sort(), commands(C.setupScripts(s, 3).parts).sort());
});

test('mô-đun hệ thống không phụ thuộc WAN của dự án', () => {
  const empty = state();
  empty.wan = C.defaultState().wan;
  empty.bypass = 'sai';
  assert.deepEqual(stageParts(31, empty), stageParts(31));
  assert.ok(C.stageScripts(empty, 32).errors.some(e => e.startsWith('WAN 1:')));
  assert.ok(C.stageScripts(empty, 32).errors.some(e => e.startsWith('Bypass')));
  // Mọi cổng đều thuộc LAN vẫn sinh được.
  const full = state();
  full.lan.selectedPorts = ['ether1', 'ether2', 'ether3', 'ether4', 'ether5'];
  assert.deepEqual(stageParts(31, full), stageParts(31));
});

test('lỗi của mô-đun khác không chặn, lỗi của chính mô-đun thì chặn', () => {
  // Dự án vừa mở lại: mất mật khẩu WAN và danh sách thuê bao.
  const s = state();
  s.wan[0].password = '';
  s.wan[0].ispConfirmed = false;
  s.system.ntp1 = 'sai máy chủ';
  s.ppp.usersText = '';
  assert.deepEqual(stageParts(41, s), stageParts(41));
  assert.deepEqual(stageParts(43, s), stageParts(43));
  assert.match(stageParts(43, s)[0].script, /target=192\.168\.1\.0\/24,192\.168\.10\.0\/24,10\.20\.0\.0\/24 /);
  assert.match(C.stageScripts(s, 42).errors.join(' '), /chưa nhập\/import tài khoản/);
  s.vlans[0].id = 1;
  assert.match(C.stageScripts(s, 41).errors.join(' '), /VLAN ID phải từ 2/);
  // Giá trị của mô-đun khác nhưng đi vào lệnh thì vẫn phải đúng.
  const network = state();
  network.ppp.network = '10.20.0.0/24 comment=x';
  assert.match(C.stageScripts(network, 43).errors.join(' '), /network phải dạng/);
  const dns = state();
  dns.system.dns1 = '1.1.1.1 x=y';
  assert.match(C.stageScripts(dns, 42).errors.join(' '), /DNS 1/);
  // PPPoE Server chạy trên VLAN thì VLAN phải đúng.
  const tagged = state();
  tagged.vlans.push({...tagged.vlans[0], id: 20, name: 'vlan20', mode: 'pppoe', dhcp: false, accessPorts: ['ether3']});
  Object.assign(tagged.lan, {selectedPorts: ['ether3', 'ether4', 'ether5']});
  Object.assign(tagged.ppp, {mode: 'vlan', vlanId: '20'});
  assert.match(stageParts(42, tagged)[0].script, /pppoe-server server add interface=vlan20 /);
  assert.ok(!commands(stageParts(42, tagged)).join().includes('/interface vlan add'));
  tagged.vlans[1].name = 'vlan 20;x';
  assert.match(C.stageScripts(tagged, 42).errors.join(' '), /tên interface VLAN/);
});

test('mô-đun chưa bật hoặc mã lạ trả lỗi rõ ràng, một WAN thì bỏ qua bypass cũ', () => {
  const s = state();
  s.vlans = [];
  s.ppp.enabled = false;
  s.qos.enabled = false;
  for (const [stage, wanted] of [[41, /VLAN/], [42, /PPPoE/], [43, /PCQ/], [99, /không hợp lệ/]]) {
    const result = C.stageScripts(s, stage);
    assert.match(result.errors.join(' '), wanted);
    assert.deepEqual(result.parts, []);
  }
  s.wan.length = 1;
  assert.deepEqual(stageParts(32, s).map(p => p.title), ['Đường Internet WAN']);
});

test('mọi kịch bản WAN sinh được script hợp lệ', () => {
  assert.equal(new Set(C.WAN_PRESETS.map(p => p.id)).size, 18);
  for (const preset of C.WAN_PRESETS) {
    const s = C.defaultState();
    s.lan.gateway = '192.168.88.1/24';
    s.wan = preset.types.map((type, i) => ({...s.wan[0], label: 'WAN' + (i + 1), port: 'ether' + (i + 1), type, pppoeMode: 'direct', ispConfirmed: true,
      user: 'u' + i, password: 'p', ip: '10.' + i + '.0.2/24', gateway: '10.' + i + '.0.1'}));
    assert.deepEqual(C.validate(s).errors, [], preset.id);
    const script = commands(stageParts(32, s)).join('\n');
    assert.equal(script.match(/list member add list=WAN/g).length, preset.types.length, preset.id);
    assert.equal((script.match(/pppoe-client add/g) || []).length, preset.types.filter(t => t === 'pppoe').length);
    assert.equal((script.match(/dhcp-client add/g) || []).length, preset.types.filter(t => t === 'dhcp').length);
    assert.equal(C.wanPreset([...preset.types].reverse()), preset.id);
  }
  assert.equal(C.WAN_PRESETS[4].label, '2 đường: PPPoE + DHCP');
  assert.equal(C.wanPreset(['static', 'static', 'static']), '');
});

test('áp dụng kịch bản giữ chỗ cho đường đã đúng kiểu', () => {
  assert.deepEqual(C.presetTypes(['dhcp', 'pppoe'], 'pppoe+dhcp'), ['dhcp', 'pppoe']);
  assert.deepEqual(C.presetTypes(['dhcp', 'pppoe'], 'pppoe+pppoe+dhcp'), ['dhcp', 'pppoe', 'pppoe']);
  assert.deepEqual(C.presetTypes(['pppoe', 'pppoe'], 'dhcp'), ['dhcp']);
  assert.equal(C.presetTypes(['pppoe'], 'lạ'), null);
});

test('WAN DHCP có cảnh báo trùng dải mạng, không phải lỗi', () => {
  const s = C.defaultState();
  s.wan.forEach(w => { w.type = 'dhcp'; });
  const seen = C.validate(s);
  assert.deepEqual(seen.errors, []);
  assert.match(seen.warnings.join(' '), /trùng gateway và trùng dải mạng với nhau .* vẫn được hỗ trợ/);
  assert.match(seen.warnings.join(' '), /LAN hiện tại 192\.168\.1\.0\/24 đang trùng/);
  assert.doesNotMatch(seen.warnings.join(' '), /WAN IP tĩnh/);
  Object.assign(s.wan[1], {type: 'static', ip: '192.168.5.2/24', gateway: '192.168.5.1'});
  assert.match(C.validate(s).warnings.join(' '), /WAN IP tĩnh \(192\.168\.5\.0\/24\).*chưa được hỗ trợ/);
  s.wan.length = 1;
  s.lan.gateway = '192.168.88.1/24';
  const one = C.validate(s).warnings.join(' ');
  assert.match(one, /phải khác dải mạng của modem/);
  assert.doesNotMatch(one, /đang trùng|trùng gateway/);
  s.wan[0].type = 'pppoe';
  assert.doesNotMatch(C.validate(s).warnings.join(' '), /WAN DHCP/);
  assert.doesNotMatch(C.stageScripts(s, 31).warnings.join(' '), /WAN DHCP/);
});

test('VLAN chồng dải PPPoE Server của dự án thì cả hai trang đều chặn', () => {
  const s = state();
  s.ppp.network = '192.168.10.0/24';
  Object.assign(s.ppp, {gateway: '192.168.10.1', poolStart: '192.168.10.10', poolEnd: '192.168.10.50'});
  for (const stage of [41, 42]) assert.match(C.stageScripts(s, stage).errors.join(' '), /Chồng dải IP: VLAN 1 và PPPoE Server/, 'mô-đun ' + stage);
  // Lỗi khác của PPPoE Server không chặn trang VLAN; tắt PPPoE thì hết chồng dải.
  const other = state();
  other.ppp.usersText = '';
  assert.deepEqual(C.stageScripts(other, 41).errors, []);
  s.ppp.enabled = false;
  assert.deepEqual(C.stageScripts(s, 41).errors, []);
});
