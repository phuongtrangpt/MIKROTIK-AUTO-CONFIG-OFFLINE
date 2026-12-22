const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const L = require('../lan-setup.js');
const C = require('../core.js');

const ports = ['ether1', 'ether2', 'ether3', 'ether4', 'ether5', 'sfp1'];

test('cổng LAN mặc định từ ether3 trở đi, không lấy cổng WAN hay PPPoE riêng', () => {
  assert.deepEqual(L.defaultPorts(ports, {wanPorts: ['ether1', 'ether2']}), ['ether3', 'ether4', 'ether5']);
  assert.deepEqual(L.defaultPorts(ports, {wanPorts: ['ether3'], excluded: ['ether5']}), ['ether4']);
  // Lựa chọn của dự án được giữ, nhưng vẫn không lấy cổng WAN.
  assert.deepEqual(L.defaultPorts(ports, {wanPorts: ['ether1'], selected: ['ether1', 'ether2', 'sfp1']}), ['ether2', 'sfp1']);
});

test('RB951 có 5 cổng ether', () => {
  for (const model of ['RB951Ui-2HnD', 'RB951Ui-2nD']) {
    assert.deepEqual(C.MODELS[model], ports.slice(0, 5));
  }
});

const status = (phase, part = null) => ({phase, part, gateway: null});

test('theo dõi tiến trình tới khi xong, lỗi hoặc kẹt', () => {
  let memory = L.begin(0);
  assert.equal(L.watch(memory, status('notStarted'), 1000).view, 'wait');
  assert.equal(L.watch(memory, status('notStarted'), L.START_MS + 1).view, 'nothing');
  assert.equal(L.watch(memory, null, 5000).view, 'wait');
  assert.equal(L.watch(memory, null, L.STUCK_MS + 1).view, 'lost');

  const running = L.watch(memory, status('running', 'tạo chứng chỉ'), 100000);
  assert.equal(running.view, 'wait');
  assert.match(running.text, /tạo chứng chỉ/);
  memory = running.memory;
  // Cùng một phần quá lâu thì kẹt; sang phần khác thì tính lại.
  const stuck = L.watch(memory, status('running', 'tạo chứng chỉ'), 100001 + L.STUCK_MS);
  assert.equal(stuck.view, 'stuck');
  assert.equal(L.watch(memory, status('running', 'bật api-ssl'), 100001 + L.STUCK_MS).view, 'wait');

  assert.match(L.watch(memory, status('failed', 'cài DHCP Server'), 1).text, /cài DHCP Server/);
  assert.equal(L.watch(memory, status('done'), 1).view, 'done');
  assert.equal(L.watch(memory, status('foreign'), 1).view, 'foreign');
});

test('có thông báo cho card đặt IP tĩnh và lỗi ipconfig', () => {
  assert.match(L.renewMessage('static'), /IP tĩnh/);
  assert.match(L.renewMessage('failed'), /Rút dây/);
  assert.equal(L.renewMessage('khác'), '');
});

test('bản desktop nạp lan-setup.js trước desktop.js, chỉ desktop.js gọi Rust', () => {
  const script = fs.readFileSync(path.join(__dirname, '..', 'scripts', 'prepare-desktop.cjs'), 'utf8');
  assert.match(script, /'lan-setup\.js'/);
  assert.ok(script.indexOf('src="lan-setup.js"') < script.indexOf('src="desktop.js"'));
  const logic = fs.readFileSync(path.join(__dirname, '..', 'lan-setup.js'), 'utf8');
  assert.doesNotMatch(logic, /__TAURI__|document\./);
});

test('tiếp tục router đã cài chỉ cập nhật gateway, không đè dải DHCP và lease của dự án', () => {
  assert.deepEqual(L.projectPatch('192.168.10.1/24'), {gateway: '192.168.10.1/24'});
  const sent = {poolStart: '192.168.10.100', poolEnd: '192.168.10.200', lease: '3d', ports: ['ether3']};
  assert.deepEqual(L.projectPatch('192.168.10.1/24', sent),
    {gateway: '192.168.10.1/24', poolStart: '192.168.10.100', poolEnd: '192.168.10.200', lease: '3d'});
});

test('thông báo hoàn tất nhắc chưa cắm WAN và nói rõ khi DHCP chưa được kiểm', () => {
  const verified = {gateway: '192.168.10.1/24', address: '192.168.10.50', router: {identity: 'MikroTik'}, dhcp: true};
  assert.match(L.doneMessage(verified), /Chưa cắm dây WAN/);
  assert.doesNotMatch(L.doneMessage(verified), /DHCP CHƯA/);
  assert.match(L.doneMessage({...verified, dhcp: false}), /DHCP CHƯA được kiểm/);
  assert.match(L.renewMessage('staticReady'), /DHCP chưa được kiểm/);
});
