const assert = require('node:assert/strict');
const test = require('node:test');
const C = require('../core.js');
function state(count, mode, remote=false) {
 const s=C.defaultState();
 s.wan=s.wan.slice(0,count).map(w=>({...w,type:'pppoe',pppoeMode:'direct',ispConfirmed:true,user:'lab',password:'lab'}));
 s.system.wanMode=mode; s.system.remoteWinbox=remote;
 return s;
}
for(const [count,mode] of [[1,'pcc'],[2,'failover'],[2,'pcc']]) {
 test(count+' WAN '+mode,()=>{
  const result=C.render(state(count,mode));
  assert.deepEqual(result.errors,[]);
  const pcc=count>1&&mode==='pcc';
  assert.equal(result.script.includes('per-connection-classifier='),pcc);
  assert.equal(result.script.includes('/routing table add'),count>1);
  assert.equal(result.script.includes('comment="Inbound WAN1"'),count>1);
  assert.match(result.script,/action=masquerade/);
 });
}
test('remote WinBox 8291 always open and precedes WAN drop',()=>{
 const script=C.render(state(1,'pcc',true)).script;
 assert.ok(script.includes('WinBox always open'));
 assert.ok(script.indexOf('WinBox always open')<script.indexOf('Bootstrap block WAN management'));
 assert.match(script,/winbox disabled=no address=0\.0\.0\.0\/0/);
});
test('remote WinBox off by default, 8291 still accepted before drop',()=>{
 const script=C.render(state(1,'pcc')).script;
 assert.ok(script.includes('WinBox always open'));
 assert.ok(script.indexOf('WinBox always open')<script.indexOf('Bootstrap block WAN management'));
 assert.ok(script.indexOf('WinBox always open')<script.indexOf('Drop all other input'));
 assert.match(script,/winbox disabled=no address=0\.0\.0\.0\/0/);
});

test('failover marks inbound connections and routes LAN replies without remote WinBox option', () => {
  const {script, errors} = C.render(state(2, 'failover'));
  assert.deepEqual(errors, []);
  assert.match(script,/in-interface=pppoe-WAN2 connection-state=new connection-mark=no-mark action=mark-connection/);
  assert.match(script,/chain=prerouting in-interface-list=LAN [^\r\n]*connection-mark=cm_WAN2 action=mark-routing new-routing-mark=rt_WAN2/);
  assert.doesNotMatch(script,/per-connection-classifier/);
});

test('LAN management and DNS over TCP are accepted before input drop; web services off', () => {
  const s = state(1, 'pcc');
  const drop = script => script.indexOf('comment="Drop all other input"');
  let {script} = C.render(s);
  for (const rule of ['in-interface-list=LAN protocol=tcp dst-port=53',
    'in-interface=bridge-LAN src-address=192.168.1.0/24 protocol=tcp dst-port=8729']) {
    assert.ok(script.includes(rule), rule);
    assert.ok(script.indexOf(rule) < drop(script), rule);
  }
  assert.doesNotMatch(script,/dst-port=22 /);
  assert.match(script,/service set www disabled=yes/);
  assert.match(script,/service set www-ssl disabled=yes/);
  s.system.ssh = true;
  script = C.render(s).script;
  assert.ok(script.indexOf('protocol=tcp dst-port=22 comment="Management LAN SSH"') > 0);
  assert.ok(script.indexOf('Management LAN SSH') < drop(script));
});

test('dstnat from WAN is accepted before default forward deny', () => {
  const {script} = C.render(state(1, 'pcc'));
  const rule = script.indexOf('in-interface-list=WAN connection-nat-state=dstnat');
  assert.ok(rule > 0);
  assert.ok(rule < script.indexOf('comment="Default deny forward"'));
});

test('mixed DHCP/static WANs use distinct fallback priorities', () => {
  const s = state(2, 'pcc');
  s.wan[0].type = 'dhcp';
  Object.assign(s.wan[1], {type:'static', ip:'172.16.2.2/24', gateway:'172.16.2.1'});
  const {script, errors} = C.render(s);
  assert.deepEqual(errors, []);
  assert.match(script,/routing-table=main distance=1 check-gateway=ping comment=\\"AUTO dhcp WAN1 main/);
  assert.match(script,/routing-table=rt_WAN1 distance=1 check-gateway=ping comment=\\"AUTO dhcp WAN1 rt_WAN1/);
  assert.match(script,/routing-table=rt_WAN2 distance=2 check-gateway=ping comment=\\"AUTO dhcp WAN1 rt_WAN2/);
  assert.match(script,/gateway=172\.16\.2\.1@main routing-table=rt_WAN1 distance=2/);
  assert.match(script,/gateway=172\.16\.2\.1@main routing-table=rt_WAN2 distance=1/);
});

test('remote WinBox sources and failover reply routing preserve selected access', () => {
  const s = state(2, 'failover', true);
  s.system.remoteWinboxSources = '198.51.100.2, 203.0.113.19/28';
  const {script, errors} = C.render(s);
  assert.deepEqual(errors, []);
  assert.doesNotMatch(script,/per-connection-classifier/);
  assert.match(script,/list=AUTO-WINBOX address=198\.51\.100\.2\/32/);
  assert.match(script,/action=accept protocol=tcp dst-port=8291 comment="WinBox always open"/);
  assert.ok(script.indexOf('action=accept protocol=tcp dst-port=8291')<script.indexOf('Drop all other input'));
  assert.match(script,/in-interface=pppoe-WAN2 connection-state=new connection-mark=no-mark action=mark-connection/);
  assert.match(script,/chain=output[^\r\n]*connection-mark=cm_WAN2[^\r\n]*new-routing-mark=rt_WAN2/);
  s.system.remoteWinboxSources += ',bad-address';
  assert.ok(C.render(s).errors.length);
});

test('recursive probes are installed per WAN and DHCP follows the lease', () => {
  const s = state(2, 'pcc');
  Object.assign(s.wan[0], {type:'dhcp',probe:'1.1.1.1'});
  Object.assign(s.wan[1], {type:'static',ip:'172.16.2.2/24',gateway:'172.16.2.1',probe:'9.9.9.9'});
  const {script,errors} = C.render(s);
  assert.deepEqual(errors,[]);
  assert.match(script,/interface=ether1[^\r\n]+add-default-route=no script=/);
  assert.ok(script.includes(String.raw`\$\"gateway-address\" . \"%ether1\"`));
  assert.match(script,/dst-address=9\.9\.9\.9\/32 routing-table=main scope=10 target-scope=10/);
  assert.match(script,/gateway=1\.1\.1\.1@main routing-table=rt_WAN1 distance=1 target-scope=11 check-gateway=ping/);
  s.wan[1].probe = '1.1.1.1';
  assert.match(C.render(s).errors.join(' '),/mỗi WAN/);
});
