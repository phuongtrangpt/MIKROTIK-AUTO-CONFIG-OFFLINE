"""Run generated configurations on disposable RouterOS CHR disks using QEMU."""
import argparse
import os
from pathlib import Path
import re
import selectors
import shutil
import socket
import subprocess
import tempfile
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
PROMPT = re.compile(rb'\[[^\r\n\]]+@[^\r\n\]]+\][^\r\n]*> ')
ANSI = re.compile(rb'\x1b\[[0-?]*[ -/]*[@-~]')


class Console:
    def __init__(self, process):
        self.process = process
        self.selector = selectors.DefaultSelector()
        self.selector.register(process.stdout, selectors.EVENT_READ)
        self.output = b""
        self.transcript = bytearray()
        self.sequence = 0
        self.password = ''

    def control(self, data):
        self.process.stdin.write(data)
        self.process.stdin.flush()

    def send(self, command):
        self.control(command.encode() + b'\r')

    def expect(self, expressions, timeout=35):
        deadline = time.monotonic() + timeout
        while True:
            clean = ANSI.sub(b'', self.output).replace(b'\x00', b'')
            matches = [(match.start(), idx, match) for idx, expr in enumerate(expressions)
                       if (match := expr.search(clean))]
            if matches:
                _, idx, match = min(matches)
                self.output = clean[match.end():]
                return idx, clean[:match.start()]
            delay = deadline - time.monotonic()
            if delay <= 0 or not self.selector.select(delay):
                raise TimeoutError(f"Missing console prompt for {expressions!r}")
            chunk = os.read(self.process.stdout.fileno(), 65536)
            if not chunk:
                raise RuntimeError("QEMU console closed")
            if os.environ.get("STUDIO_CHR_TRACE") == "1":
                sys.stderr.buffer.write(chunk)
                sys.stderr.flush()
            self.transcript.extend(chunk)
            self.output += chunk

    def login(self):
        patterns = [re.compile(rb'Login: ?$', re.I), re.compile(rb'Password: ?$', re.I),
                    re.compile(rb'\[y/n\]:? ?$', re.I), re.compile(rb'new password[^\r\n]*[>:] ?$', re.I),
                    re.compile(rb'(?:repeat|confirm) (?:new )?password[^\r\n]*[>:] ?$', re.I), PROMPT]
        answered_password_change = set()
        for _ in range(12):
            idx, _ = self.expect(patterns, timeout=100)
            if idx == 5:
                return
            if idx in (3, 4):
                if idx in answered_password_change:
                    continue
                answered_password_change.add(idx)
            replies = ['admin', self.password, 'n', 'StudioLab-62159', 'StudioLab-62159']
            self.send(replies[idx])
            if idx == 4:
                self.password = replies[idx]
        raise RuntimeError("Unable to log into CHR serial console")

    def command(self, command):
        self.sequence += 1
        marker = f"__STUDIO_{self.sequence}_END__"
        self.send(command)
        self.send(f':put "{marker}"')
        _, lines = self.expect([re.compile(rb'[\r\n]+' + marker.encode() + rb'[\r\n]+')], timeout=60)
        self.expect([PROMPT])
        return lines.decode(errors='replace')

    def upload(self, file, name='studio.rsc'):
        self.command(':global studioFixture ""')
        data = file.read_bytes()
        for index in range(0, len(data), 400):
            fragment = ''.join(chr(value) if 32 <= value < 127 and value not in (34,36,92) else f'\\{value:02X}'
                               for value in data[index:index + 400])
            self.command(':global studioFixture; :set studioFixture ($studioFixture . "' + fragment + '")')
        self.command(f':global studioFixture; /file add name={name} type=file contents=$studioFixture')
        output = self.command(f':put [:len [/file get {name} contents]]')
        if not re.search(r'(?m)^\s*' + str(len(data)) + r'\s*$', output):
            raise AssertionError(f'Serial upload length mismatch ({len(data)} bytes expected): {output}')

    def import_fixture(self, name, dry_run=False):
        command = f'/import file-name={name} verbose=yes' + (' dry-run' if dry_run else '')
        output = self.command(':onerror studioError in={ ' + command +
                              '; :put "STUDIO_IMPORT_OK" } do={ :put ("STUDIO_IMPORT_ERROR: " . $studioError) }')
        if not re.search(r'(?m)^\s*STUDIO_IMPORT_OK\s*$', output):
            raise AssertionError(output)

    def check(self, expression):
        output = self.command(':put (' + expression + ')')
        if not re.search(r'(?m)^\s*true\s*$', output):
            raise AssertionError(f"RouterOS assertion failed: {expression}\n{output}")

    def check_eventually(self, expression, attempts=15):
        for attempt in range(attempts):
            try:
                self.check(expression)
                return
            except AssertionError:
                if attempt == attempts - 1:
                    raise
                time.sleep(1)

    def verify_recovery(self, mode):
        name = 'CHR-' + mode.upper()
        password = 'StudioBackup-74682'
        self.command(f'/system backup save name=studio-lab password={password} dont-encrypt=no encryption=aes-sha256')
        self.check_eventually('[:len [/file find where name="studio-lab.backup"]] = 1')
        self.command('/system identity set name=TEMP-BEFORE-RESTORE')
        self.send(f'/system backup load name=studio-lab.backup password={password}')
        self.expect([re.compile(rb'Restore and reboot[^\r\n]*\[y/n\]', re.I)])
        self.send('y')
        self.expect([re.compile(rb'System configuration restored, rebooting now', re.I)])
        self.expect([re.compile(rb'Login: ?$', re.I)], timeout=100)
        self.send('admin')
        self.login()
        self.check(f'[/system identity get name] = "{name}"')


    def verify_timed_rollback(self, scratch):
        for kind in ('first','keep','timer'):
            file = 'rollback-' + kind + '.rsc'
            self.upload(scratch / file, file)
        self.import_fixture('rollback-first.rsc')
        self.check('[:len [/system scheduler find where name=studio-config-rollback and disabled=no]] = 1')
        self.import_fixture('rollback-keep.rsc')
        self.check('[:len [/system scheduler find where name=studio-config-rollback]] = 0')
        self.check('[:len [/file find where name="studio-restore-1111111122222222.backup"]] = 0')

        self.import_fixture('rollback-timer.rsc')
        self.check('[:len [/system scheduler find where name=studio-config-rollback and disabled=no]] = 1')
        self.command('/system identity set name=TEMP-WITHOUT-CONFIRM')
        self.check('[/system identity get name] = "TEMP-WITHOUT-CONFIRM"')
        self.send('/quit')
        self.expect([re.compile(rb'CHR-FAILOVER Login: ?$', re.I)], timeout=100)
        self.send('admin')
        self.login()
        self.check('[/system identity get name] = "CHR-FAILOVER"')
        self.check('[:len [/system scheduler find where name=studio-config-rollback]] = 0')



def start_guest(image, qemu, scratch, name, links, upstream=False, same_wan=False):
    disk = scratch / (name + '.img')
    shutil.copyfile(image, disk)
    cmd = [qemu, '-display', 'none', '-vga', 'none', '-monitor', 'none', '-serial', 'stdio', '-m', '256',
           '-drive', f'file={disk},format=raw,if=ide,snapshot=on']
    for index in range(1, 4 if upstream else 6):
        link = links.get(index)
        if link:
            operation = 'connect' if upstream else 'listen'
            netdev = f'socket,id=net{index},{operation}=127.0.0.1:{link}'
        else:
            # Mỗi mạng user của QEMU là một mạng riêng, kể cả khi cùng dải: như hai modem giống hệt nhau.
            subnet = 1 if same_wan and index == 2 else index
            netdev = f'user,id=net{index},net=10.16.{subnet}.0/24'
        side = 13 if upstream else 12
        cmd += ['-netdev', netdev, '-device',
                f'e1000,netdev=net{index},mac=52:54:00:{side:02x}:00:{index:02x}']
    return Console(subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                    stderr=subprocess.STDOUT, bufsize=0))


def stop_guest(console):
    process = console.process
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
    console.selector.close()


def reserve_ports():
    with socket.socket() as first, socket.socket() as second, socket.socket() as third:
        for sock in (first, second, third):
            sock.bind(('127.0.0.1', 0))
        return [sock.getsockname()[1] for sock in (first, second, third)]


def prepare_upstream(upstream):
    upstream.login()
    for command in (
        '/ip dhcp-client remove [find]',
        '/ip address add address=10.16.1.2/24 interface=ether1',
        '/ip address add address=10.16.2.2/24 interface=ether2',
        '/ip address add address=203.0.113.5/32 interface=ether1 comment=probe1',
        '/ip address add address=198.51.100.7/32 interface=ether2',
        '/ip pool add name=uplink ranges=10.16.1.15-10.16.1.15',
        '/ip dhcp-server network add address=10.16.1.0/24 gateway=10.16.1.2',
        '/ip dhcp-server add name=uplink interface=ether1 address-pool=uplink disabled=no',
    ):
        upstream.command(command)
    upstream.check('[:len [/ip dhcp-server find where name=uplink and disabled=no]] = 1')


def queue_bytes(console, where):
    output = console.command(f':put ("BYTES=" . [/queue simple get [find where {where}] bytes])')
    found = re.search(r'(?m)^\s*BYTES=(\d+)/(\d+)\s*$', output)
    if not found:
        raise AssertionError(output)
    return int(found[1]) + int(found[2])


def verify_subscriber_queue(console):
    """Lưu lượng của user PPPoE phải vào queue riêng, không bị Auto-FairShare nhận trước.

    Queue chung đã có sẵn trước khi user kết nối: đúng trường hợp queue động có thể bị xếp cuối.
    """
    def measure():
        console.check_eventually('[:len [/queue simple find where dynamic=yes and name~"lab-user"]] = 1')
        console.command('/queue simple reset-counters-all')
        console.command('/ping address=[/ppp active get [find where name=lab-user] address] count=5 size=500')
        time.sleep(2)
        return queue_bytes(console, 'dynamic=yes and name~"lab-user"'), queue_bytes(console, 'name=Auto-FairShare')

    own, shared = measure()
    if own < 2500 or shared:
        raise AssertionError(f'Subscriber queue: {own} bytes, Auto-FairShare: {shared} bytes')
    # Đối chứng: xếp cuối như mặc định thì queue chung nhận mất, chứng tỏ phép đo phân biệt được.
    console.command('/ppp profile set [find where name~"^PPPOE-PROFILE"] insert-queue-before=bottom')
    console.command('/ppp active remove [find where name=lab-user]')
    time.sleep(3)
    console.check_eventually('[:len [/ppp active find where name=lab-user and service=pppoe]] = 1', attempts=45)
    last_own, last_shared = measure()
    print(f'Queue bytes (user/shared): first {own}/{shared}, bottom {last_own}/{last_shared}', flush=True)
    if last_own or last_shared < 2500:
        raise AssertionError('Control: Auto-FairShare should take the traffic when the subscriber queue is last')
    console.command('/ppp profile set [find where name~"^PPPOE-PROFILE"] insert-queue-before=first')
    print('PASS RouterOS CHR PPPoE subscriber queue is matched before the shared PCQ queue', flush=True)


def verify_recursive(console, upstream, scratch):
    main_active = '[:len [/ip route find where dst-address=0.0.0.0/0 and routing-table=main and active=yes and distance={distance}]] = 1'
    console.check_eventually('[:len [/ip route find where dst-address=203.0.113.5/32 and comment="AUTO probe WAN1" and active=yes]] = 1')
    console.check('[:len [/ip route find where dst-address=198.51.100.7/32 and comment="AUTO probe WAN2" and active=yes]] = 1')
    console.check_eventually(main_active.format(distance=1))
    upstream.command('/ip address disable [find where comment=probe1]')
    console.check_eventually(main_active.format(distance=2), attempts=45)
    console.check('[:len [/interface ethernet find where name=ether1 and running=yes]] = 1')
    upstream.command('/ip address enable [find where comment=probe1]')
    console.check_eventually(main_active.format(distance=1), attempts=45)
    console.command('/interface ethernet disable ether1')
    console.check_eventually('[:len [/ip route find where dst-address=203.0.113.5/32 and comment="AUTO probe WAN1" and active=yes]] = 0')
    console.command('/interface ethernet enable ether1')
    console.check_eventually(main_active.format(distance=1), attempts=45)
    print('PASS RouterOS CHR recursive failover with WAN link up and DHCP rebind', flush=True)

    upstream.command('/interface pppoe-client add name=pppoe-lab interface=ether3 user=lab-user password=lab-test disabled=no')
    console.check_eventually('[:len [/ppp active find where name=lab-user and service=pppoe]] = 1')
    print('PASS RouterOS CHR PPPoE subscriber authentication between two guests', flush=True)
    verify_subscriber_queue(console)

    console.upload(scratch / 'wireguard-live.rsc', 'wireguard-live.rsc')
    console.import_fixture('wireguard-live.rsc')
    reported = console.command(':put [/interface wireguard get wg-live public-key]')
    key = re.search(r'(?m)^\s*([A-Za-z0-9+/]{43}=)\s*$', reported)
    if not key:
        raise AssertionError(reported)
    private = (scratch / 'wireguard-client.key').read_text()
    upstream.command(f'/interface wireguard add name=wg-client listen-port=51831 private-key="{private}"')
    upstream.command('/ip address add address=10.81.0.2/24 interface=wg-client')
    upstream.command('/interface wireguard peers add interface=wg-client public-key="' + key[1] +
                     '" endpoint-address=10.16.1.15 endpoint-port=51830 allowed-address=10.81.0.1/32 persistent-keepalive=5s')
    console.check_eventually('[/interface wireguard peers get [find where interface=wg-live] current-endpoint-address] = 10.16.1.2')
    console.check_eventually('[/ping address=10.81.0.2 interface=wg-live count=3] > 0')
    console.check('[/interface wireguard peers get [find where interface=wg-live] rx] > 0')
    print('PASS RouterOS CHR WireGuard Remote Access handshake and traffic between two guests', flush=True)


def ping_received(console, address, source):
    """Số trả lời nhận được; 0 cả khi RouterOS báo lỗi vì không có đường."""
    output = console.command(':do { :put ("RECV=" . [/ping address=' + address + ' src-address=' + source +
                             ' count=4]) } on-error={ :put "RECV=err" }')
    found = re.search(r'(?m)^\s*RECV=(\d+|err)\s*$', output)
    if not found:
        raise AssertionError(output)
    return 0 if found[1] == 'err' else int(found[1])


def verify_wan_through_table(console, wan, gateway):
    """Đúng chuỗi lệnh ứng dụng dùng để kiểm tra một WAN (setup.rs: check_wan).

    Đích là gateway của WAN thay cho 8.8.8.8 vì mạng user của QEMU không chắc chuyển ICMP.
    """
    where = f'where routing-table=rt_WAN{wan} and dst-address=0.0.0.0/0 and active=yes and distance=1'
    route = f'[find {where}]'
    console.check_eventually(f'[:len [/ip route find {where}]] = 1')
    output = console.command(f':put [/ip route get {route} immediate-gw]')
    found = re.search(r'(?m)^\s*(?:[0-9.]+%)?(ether[0-9]+)\s*$', output)
    if not found:
        raise AssertionError(f'Unexpected immediate-gw: {output}')
    output = console.command(f':put [/ip address get [find where interface={found[1]}] address]')
    source = re.search(r'(?m)^\s*([0-9]+(?:\.[0-9]+){3})/[0-9]+\s*$', output)
    if not source:
        raise AssertionError(output)
    source = source[1]

    def add_rule(table):
        console.command(f'/routing rule add src-address={source}/32 dst-address={gateway}/32 '
                        f'action=lookup-only-in-table table={table} comment="studio-wan-check"')
        console.check('[:len [/routing rule find where comment="studio-wan-check"]] = 1')
        time.sleep(2)  # Như RULE_SETTLE: gói đầu có thể còn đi đường cũ.

    def remove_rule():
        console.command('/routing rule remove [find where comment="studio-wan-check"]')
        console.check('[:len [/routing rule find where comment="studio-wan-check"]] = 0')

    add_rule(f'rt_WAN{wan}')
    for attempt in range(10):
        if ping_received(console, gateway, source) >= 2:
            break
        time.sleep(1)
    else:
        raise AssertionError(f'No ping reply through rt_WAN{wan}')
    remove_rule()
    # Kiểm chứng âm: gateway vẫn nối trực tiếp trong main, nên chỉ rule trỏ bảng rỗng
    # mới làm ping hỏng. Ping vẫn thành công nghĩa là rule không lái ping của router.
    add_rule('studio-empty')
    # Cùng tiêu chí với ứng dụng: một gói lọt theo đường cũ không được tính là đạt.
    if ping_received(console, gateway, source) > 1:
        raise AssertionError('Routing rule does not steer router-originated ping')
    remove_rule()
    return found[1], source


def prepare_step1(console):
    """Đưa router về trạng thái đã qua Bước 1."""
    console.command('/ip dhcp-client remove [find]')
    for command in (
        '/interface bridge add name=bridge-LAN vlan-filtering=no comment="studio-lan:done"',
        '/interface bridge port add bridge=bridge-LAN interface=ether3',
        '/interface bridge port add bridge=bridge-LAN interface=ether4',
        '/interface bridge port add bridge=bridge-LAN interface=ether5',
        '/ip address add address=192.168.1.1/24 interface=bridge-LAN',
        '/ip pool add name=pool-LAN ranges=192.168.1.100-192.168.1.200',
        '/ip dhcp-server add name=dhcp-LAN interface=bridge-LAN address-pool=pool-LAN disabled=no',
    ):
        console.command(command)


def import_parts(console, files):
    """Nạp từng phần như ứng dụng: dry-run rồi import."""
    for file in files:
        name = 'studio-setup-' + file.name
        console.upload(file, name)
        console.import_fixture(name, dry_run=True)
        console.import_fixture(name)


def run_stages(console, scratch):
    """Router đã qua Bước 1, rồi nạp lần lượt từng trang với 2 WAN DHCP."""
    prepare_step1(console)

    def install(stage):
        files = sorted(scratch.glob(f'stage-{stage}-*.rsc'))
        if not files:
            raise AssertionError(f'Missing fixtures for stage {stage}')
        import_parts(console, files)

    install(31)
    console.check('[/system identity get name] = "CHR-STAGES"')
    console.check('[:len [/interface list member find where list=WAN]] = 0')
    console.check('[:len [/ip dhcp-client find]] = 0')
    # Đúng các rule mà setup.rs (require_firewall) đòi trước khi nạp WAN.
    for chain, action, comment in (
        ('input', 'accept', 'Management LAN API-SSL'),
        ('input', 'drop', 'Drop all other input'),
        ('input', 'drop', 'Bootstrap block WAN management'),
        ('forward', 'drop', 'Default deny forward'),
    ):
        # Đọc từng thuộc tính bằng `get`: `find where action=accept and ...` trả về rỗng dù rule có thật.
        rule = f'[/ip firewall filter find where comment="{comment}"]'
        console.check(f'[:len {rule}] = 1')
        console.check(f'[/ip firewall filter get {rule} chain] = "{chain}"')
        console.check(f'[/ip firewall filter get {rule} action] = "{action}"')
        console.check(f'[/ip firewall filter get {rule} disabled] = false')

    install(32)
    console.check('[:len [/interface list member find where list=WAN]] = 2')
    console.check('[:len [/ip firewall mangle find where comment~"^PCC "]] > 0')
    console.check('[:len [/ip firewall address-list find where list=BYPASS-WAN2]] = 1')
    console.command('/routing table add name=studio-empty fib')
    verify_wan_through_table(console, 1, '10.16.1.2')
    verify_wan_through_table(console, 2, '10.16.2.2')
    console.command('/routing table remove [find where name=studio-empty]')

    install(41)
    console.check('[/interface bridge get bridge-LAN vlan-filtering] = true')
    console.check('[:len [/ip dhcp-server find where name=dhcp-vlan10 and disabled=no]] = 1')
    console.check('[:len [/interface vlan find where name=vlan20 and interface=bridge-LAN]] = 1')
    install(42)
    console.check('[:len [/ppp secret find where name=lab-user and service=pppoe]] = 1')
    console.check('[:len [/interface pppoe-server server find where interface=vlan20 and disabled=no]] = 1')
    install(43)
    console.check('[:len [/queue simple find where name=Auto-FairShare]] = 1')
    for network in ('192.168.1.0/24', '192.168.10.0/24', '10.20.0.0/24'):
        for name in ('AUTO-LOCAL', 'AUTO-INET'):
            console.check(f'[:len [/ip firewall address-list find where list={name} and address={network}]] = 1')
    console.check('[:len [/interface bridge port find where interface=ether3 and bridge=bridge-LAN]] = 1')
    print('PASS RouterOS CHR stages: system, WAN (2 DHCP), VLAN, PPPoE Server on VLAN and PCQ page by page', flush=True)


def sent_packets(console, port):
    output = console.command(f':put ("TX=" . [/interface get {port} tx-packet])')
    found = re.search(r'(?m)^\s*TX=(\d+)\s*$', output)
    if not found:
        raise AssertionError(output)
    return int(found[1])


def run_samegw(console, scratch):
    """Hai modem DHCP cùng gateway và cấp cùng IP: mỗi bảng phải ra đúng cổng của nó."""
    gateway = '10.16.1.2'
    prepare_step1(console)
    for stage in (31, 32):
        files = sorted(scratch.glob(f'samegw-{stage}-*.rsc'))
        if not files:
            raise AssertionError(f'Missing fixtures for stage {stage}')
        import_parts(console, files)
    for wan in (1, 2):
        console.check_eventually(f'[:len [/ip route find where comment~"^AUTO dhcp WAN{wan} "]] = 3')
    console.command('/routing table add name=studio-empty fib')
    sources = []
    for wan in (1, 2):
        port, source = verify_wan_through_table(console, wan, gateway)
        if port != f'ether{wan}':
            raise AssertionError(f'rt_WAN{wan} uses {port}')
        sources.append(source)
    console.command('/routing table remove [find where name=studio-empty]')
    if sources[0] != sources[1]:
        raise AssertionError(f'Fixture must give both WANs the same address: {sources}')

    # Bộ đếm cổng: ping theo bảng nào chỉ được ra cổng của bảng đó (trừ gói nền check-gateway).
    for wan, other in ((1, 2), (2, 1)):
        console.command(f'/routing rule add src-address={sources[0]}/32 dst-address={gateway}/32 '
                        f'action=lookup-only-in-table table=rt_WAN{wan} comment="studio-wan-check"')
        time.sleep(3)
        before = [sent_packets(console, f'ether{n}') for n in (wan, other)]
        output = console.command(f'/ping address={gateway} src-address={sources[0]} count=40 interval=100ms')
        received = max(map(int, re.findall(r'received=(\d+)', output)), default=0)
        time.sleep(3)  # Bộ đếm cổng của RouterOS cập nhật trễ, đọc ngay sẽ thiếu các gói cuối.
        after = [sent_packets(console, f'ether{n}') for n in (wan, other)]
        console.command('/routing rule remove [find where comment="studio-wan-check"]')
        own, leaked = after[0] - before[0], after[1] - before[1]
        # Gói đầu có thể bị từ chối tại chỗ nên so với số trả lời thật, không so với 40.
        if received < 38 or own < received or leaked >= 20:
            raise AssertionError(f'rt_WAN{wan}: {received} replies, {own} packets on its port, {leaked} on the other port')
        print(f'rt_WAN{wan}: {received} replies, {own} packets on its port, {leaked} on the other port', flush=True)

    def active(table, distance):
        return (f'[:len [/ip route find where routing-table={table} and dst-address=0.0.0.0/0 '
                f'and active=yes and distance={distance}]] = 1')

    # Rút dây một đường: bảng của nó chuyển sang đường còn lại, rồi trở về.
    for wan, backup in ((1, 2), (2, 2)):
        table = f'rt_WAN{wan}'
        console.command(f'/interface ethernet disable ether{wan}')
        console.check_eventually(active(table, backup), attempts=45)
        console.check(f'[:len [/ip route find where comment="AUTO dhcp WAN{wan} {table}" and active=yes]] = 0')
        console.check(active(f'rt_WAN{3 - wan}', 1))
        console.command(f'/interface ethernet enable ether{wan}')
        console.check_eventually(active(table, 1), attempts=45)

    # Nhánh mất lease: chạy chính script đã cài với bound=0, chỉ route của WAN1 bị gỡ.
    console.command(':local studioLost [:parse (":local bound 0; " . '
                    '[/ip dhcp-client get [find where interface=ether1] script])]; $studioLost')
    console.check('[:len [/ip route find where comment~"^AUTO dhcp WAN1 "]] = 0')
    console.check('[:len [/ip route find where comment~"^AUTO dhcp WAN2 "]] = 3')
    console.command('/ip dhcp-client disable [find where interface=ether1]')
    console.command('/ip dhcp-client enable [find where interface=ether1]')
    console.check_eventually(active('rt_WAN1', 1), attempts=45)
    print('PASS RouterOS CHR samegw: two DHCP WANs with the same gateway and address stay on their own ports', flush=True)


def run_setup(console, scratch):
    """Router đã qua Bước 1, rồi nạp Bước 3 và 4 như ứng dụng."""
    prepare_step1(console)
    console.command('/system script add name=studio-step3 source="#"')
    marker = '[/system script get [find where name=studio-step3] comment] = "studio:{}:1:1:abc"'
    no_files = '[:len [/file find where name~"^studio-setup-"]] = 0'
    console.upload(ROOT / 'tests/chr/setup-runner.rsc', 'studio-runner.rsc')
    execute = ':execute script=[/file get studio-runner.rsc contents]'

    # Script chạy nền của ứng dụng: tệp hỏng thì ghi dấu lỗi và vẫn xóa tệp.
    broken = scratch / 'broken.rsc'
    broken.write_text('/khong-co-lenh-nay\n')
    for index in (1, 2):
        console.upload(broken, f'studio-setup-3-1-{index}.rsc')
    console.command(execute)
    console.check_eventually(marker.format('error'))
    console.check_eventually(no_files)

    for index in (1, 2):
        console.upload(scratch / f'setup-3-{index}.rsc', f'studio-setup-3-1-{index}.rsc')
    console.command(execute)
    console.check_eventually(marker.format('ok'), attempts=45)
    console.check_eventually('[:len [/system scheduler find where name=studio-setup-boot]] = 0')
    console.check_eventually(no_files)
    console.upload(scratch / 'setup-3-3.rsc')
    console.import_fixture('studio.rsc', dry_run=True)
    console.import_fixture('studio.rsc')

    console.check('[:len [/ip dhcp-server find where name=dhcp-LAN]] = 1')
    console.check('[:len [/ip address find where interface=bridge-LAN]] = 1')
    console.check('[:len [/ip firewall filter find where comment="Management LAN API-SSL"]] = 1')
    console.check('[:len [/ip firewall mangle find where comment="studio-bypass"]] = 4')
    console.check('[:len [/ip firewall address-list find where list=BYPASS-WAN2]] = 1')
    # Điều kiện qua Bước 3: ping theo bảng định tuyến của từng WAN.
    console.command('/routing table add name=studio-empty fib')
    verify_wan_through_table(console, 1, '10.16.1.2')
    verify_wan_through_table(console, 2, '10.16.2.2')
    console.command('/routing table remove [find where name=studio-empty]')

    for index, file in enumerate(sorted(scratch.glob('setup-4-*.rsc')), 1):
        name = f'studio-setup-4-{index}.rsc'
        console.upload(file, name)
        console.import_fixture(name, dry_run=True)
        console.import_fixture(name)
    console.check('[/interface bridge get bridge-LAN vlan-filtering] = true')
    console.check('[:len [/ip dhcp-server find where name=dhcp-vlan10 and disabled=no]] = 1')
    console.check('[:len [/ppp secret find where name=lab-user and service=pppoe]] = 1')
    console.check('[:len [/interface pppoe-server server find where interface=ether5]] = 1')
    console.check('[:len [/queue simple find where name=Auto-FairShare]] = 1')
    console.check('[:len [/interface bridge port find where interface=ether3 and bridge=bridge-LAN]] = 1')
    print('PASS RouterOS CHR setup: Step 3 and 4 on a router that already passed Step 1', flush=True)


def run(image, qemu, scratch, mode):
    ports = reserve_ports() if mode == 'recursive' else []
    console = start_guest(image, qemu, scratch, mode, dict(zip((1, 2, 5), ports)),
                          same_wan=mode == 'samegw')
    upstream = None
    try:
        console.login()
        if mode == 'recursive':
            upstream = start_guest(image, qemu, scratch, 'upstream', dict(zip((1, 2, 3), ports)), upstream=True)
            prepare_upstream(upstream)
        if mode == 'setup':
            run_setup(console, scratch)
            return
        if mode == 'samegw':
            run_samegw(console, scratch)
            return
        if mode == 'stages':
            run_stages(console, scratch)
            return
        console.command('/ip dhcp-client remove [find]')
        console.upload(scratch / (mode + '.rsc'))
        console.import_fixture('studio.rsc', dry_run=True)
        console.check('[:len [/interface bridge find where name=bridge-LAN]] = 0')
        console.import_fixture('studio.rsc')
        console.check(f'[/system identity get name] = "CHR-{mode.upper()}"')
        console.check('[/interface bridge get bridge-LAN vlan-filtering] = true')
        console.check('[:len [/ip dhcp-server find where name=dhcp-vlan10 and disabled=no]] = 1')
        console.check('[:len [/ppp secret find where name=lab-user and service=pppoe]] = 1')
        console.check('[:len [/ip firewall filter find where comment="WinBox always open"]] = 1')
        console.check('[:len [/ip firewall filter find where comment="Management LAN API-SSL"]] = 1')
        console.check('[:len [/ip firewall filter find where comment="Port forward from WAN"]] = 1')
        console.check('[/ip service get www disabled] = true')
        console.check('[/ip service get www-ssl disabled] = true')
        console.check('[:len [/ip firewall mangle find where comment~"^Inbound WAN"]] = 2')
        console.check('[:len [/routing table find where name=rt_WAN2]] = 1')
        console.check('[:len [/ip firewall mangle find where comment~"^PCC "]] ' +
                      ('= 0' if mode == 'failover' else '> 0'))
        if mode == 'recursive':
            verify_recursive(console, upstream, scratch)
            return
        console.check_eventually('[:len [/ip route find where dst-address=0.0.0.0/0 and routing-table=main and active=yes and distance=1]] = 1')
        console.command('/interface ethernet disable ether1')
        console.check_eventually('[:len [/ip route find where dst-address=0.0.0.0/0 and routing-table=main and active=yes and distance=2]] = 1')
        console.command('/interface ethernet enable ether1')
        console.check_eventually('[:len [/ip route find where dst-address=0.0.0.0/0 and routing-table=main and active=yes and distance=1]] = 1')
        print(f'PASS RouterOS CHR 7.21.5 {mode}: import, VLAN/DHCP, PPPoE, WinBox rules and WAN link failover', flush=True)
        if mode == 'pcc':
            console.upload(scratch / 'wireguard.rsc', 'wireguard.rsc')
            console.import_fixture('wireguard.rsc')
            for role in ('remote','hub','site'):
                console.check(f'[:len [/interface wireguard find where name="wg-{role}"]] = 1')
                console.check(f'[:len [/interface wireguard peers find where interface="wg-{role}"]] = 1')
            console.check('[:len [/ip route find where dst-address=192.168.22.0/24 and gateway="wg-hub"]] = 1')
            console.check('[:len [/ip route find where dst-address=192.168.23.0/24 and gateway="wg-site"]] = 1')
            console.check('[:len [/ip firewall address-list find where list="wg-remote-mgmt"]] = 1')
            console.check('[:len [/ip firewall filter find where src-address-list="wg-remote-mgmt" and chain=input]] = 1')
            console.check('[:tostr [/ip service get winbox address]] ~ "10[.]80[.]1[.]2"')
            console.check('[:tostr [/ip service get winbox address]] ~ "0[.]0[.]0[.]0"')
            print('PASS RouterOS CHR WireGuard imports for Remote Access, Hub and Site-to-Site', flush=True)
        if mode == 'failover':
            console.verify_recovery(mode)
            print('PASS RouterOS CHR encrypted backup restore', flush=True)
            console.verify_timed_rollback(scratch)
            print('PASS RouterOS CHR confirmed changes and automatic rollback after session ended', flush=True)
    except Exception:
        for guest in (console, upstream):
            if guest:
                print(ANSI.sub(b'', guest.transcript[-12000:]).decode(errors='replace'), flush=True)
        raise
    finally:
        if upstream:
            stop_guest(upstream)
        stop_guest(console)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('image', type=Path)
    parser.add_argument('--qemu', default='qemu-system-x86_64')
    parser.add_argument('--mode', choices=('pcc','failover','recursive','setup','stages','samegw'))
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='studio-chr-') as directory:
        scratch = Path(directory)
        subprocess.run(['node', ROOT / 'tests/chr/fixtures.cjs', directory], check=True)
        for mode in ([args.mode] if args.mode else ['pcc', 'failover', 'recursive', 'setup', 'stages', 'samegw']):
            run(args.image, args.qemu, scratch, mode)


if __name__ == '__main__':
    main()
