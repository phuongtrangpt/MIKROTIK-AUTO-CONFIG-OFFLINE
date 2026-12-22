const test = require('node:test');
const assert = require('node:assert/strict');
const D = require('../discovery.js');

const router = (extra = {}) => ({
  mac: '48:A9:8A:00:00:01', adapterMac: '02:00:00:00:00:01', version: '7.21.5 (long-term)',
  port: 'ether2', ip: null, wired: true, ...extra
});
const levels = value => D.warnings(...value).map(item => item.level);

test('router trống cắm dây vào cổng LAN không có cảnh báo', () => {
  assert.deepEqual(D.warnings(router(), ['ether1']), []);
  assert.equal(D.canConnect(router()), true);
});

test('chặn Wi-Fi và RouterOS cũ', () => {
  assert.equal(D.canConnect(router({wired: false})), false);
  assert.equal(D.canConnect(router({version: '7.16.2 (stable)'})), false);
  assert.equal(D.canConnect(router({version: '6.49.10'})), false);
  assert.deepEqual(levels([router({wired: false, version: ''})]), ['danger', 'danger']);
});

test('cảnh báo cổng WAN của dự án, ether1 và địa chỉ IP sẵn có', () => {
  assert.match(D.warnings(router({port: 'bridge/ether3'}), ['ether3'])[0].text, /ether3.*WAN trong dự án/);
  assert.match(D.warnings(router({port: 'ether1'}), [])[0].text, /ether1 thường là cổng WAN/);
  assert.equal(D.warnings(router({port: 'ether1'}), ['ether1']).length, 1);
  assert.match(D.warnings(router({ip: '192.168.88.1'}))[0].text, /192\.168\.88\.1/);
});

test('giữ router một lúc rồi mới bỏ khỏi danh sách', () => {
  let known = D.merge(new Map(), [router()], 0);
  known = D.merge(known, [], D.KEEP_MS);
  assert.equal(D.sorted(known).length, 1);
  known = D.merge(known, [], D.KEEP_MS + 1);
  assert.equal(D.sorted(known).length, 0);
});
