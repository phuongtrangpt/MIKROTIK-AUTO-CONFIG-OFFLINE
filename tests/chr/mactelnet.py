"""Thử MAC-Telnet EC-SRP5, :execute, device-mode và Bước 1 trên RouterOS CHR.

ether2 của CHR nối với card TAP trên máy chạy test và không có địa chỉ IP,
giống router mới reset đang cắm cáp vào máy tính. Cần chuẩn bị TAP trước
(xem job mactelnet trong .github/workflows/v2-desktop-ci.yml).
"""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

from smoke import ANSI, Console, stop_guest

PASSWORD = 'StudioLab-62159'
ROUTER_MAC = '52:54:00:12:00:02'


def start(disk, qemu, tap):
    command = [qemu, '-display', 'none', '-vga', 'none', '-monitor', 'none', '-serial', 'stdio', '-m', '256',
               '-drive', f'file={disk},format=raw,if=ide,cache=writethrough',
               '-netdev', 'user,id=net1,net=10.16.1.0/24',
               '-device', 'e1000,netdev=net1,mac=52:54:00:12:00:01',
               '-netdev', f'tap,id=net2,ifname={tap},script=no,downscript=no',
               '-device', f'e1000,netdev=net2,mac={ROUTER_MAC}']
    return Console(subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                    stderr=subprocess.STDOUT, bufsize=0))


class Tool:
    def __init__(self, binary, tap):
        local = Path(f'/sys/class/net/{tap}/address').read_text().strip()
        self.base = [str(binary)]
        self.options = ['--bind', '0.0.0.0', '--local-mac', local, '--router-mac', ROUTER_MAC]
        self.environment = dict(os.environ, STUDIO_ROUTER_PASSWORD=PASSWORD)

    def command(self, name, *extra):
        return self.base + [name] + self.options + list(extra)

    def run(self, name, *extra, password=None, fails=False):
        environment = dict(self.environment)
        if password is not None:
            environment['STUDIO_ROUTER_PASSWORD'] = password
        result = subprocess.run(self.command(name, *extra), env=environment, capture_output=True,
                                text=True, timeout=180)
        output = result.stdout + result.stderr
        print(f'--- {name} (mã thoát {result.returncode})\n{output}', flush=True)
        if (result.returncode != 0) != fails:
            raise AssertionError(f'{name}: mã thoát không như mong đợi')
        return output


def repeated_logins(tool, tap, count, where):
    """Đăng nhập đúng mật khẩu nhiều lần: lần nào bị từ chối là lỗi bắt tay, in gói tin của lần đó.

    Router và mật khẩu ở đây chỉ dùng cho lab nên in gói tin là an toàn.
    """
    failed = 0
    for attempt in range(1, count + 1):
        with tempfile.NamedTemporaryFile(suffix='.pcap') as capture:
            sniffer = subprocess.Popen(['sudo', '-n', 'tcpdump', '-i', tap, '-U', '-w', capture.name, 'udp', 'port', '20561'],
                                       stderr=subprocess.PIPE, text=True)
            sniffer.stderr.readline()
            result = subprocess.run(tool.command('check'), env=tool.environment, capture_output=True, text=True, timeout=90)
            if result.returncode:
                failed += 1
                time.sleep(0.5)
            subprocess.run(['sudo', '-n', 'kill', str(sniffer.pid)], check=False)
            sniffer.communicate(timeout=10)
            if result.returncode:
                packets = subprocess.run(['sudo', '-n', 'tcpdump', '-r', capture.name, '-tt', '-xx', '-c', '24'],
                                         capture_output=True, text=True).stdout
                print(f'--- {where}: lần {attempt}/{count} bị từ chối\n{result.stdout}{result.stderr}{packets}', flush=True)
    print(f'{where}: {count - failed}/{count} lần đăng nhập đạt', flush=True)
    return failed


def power_cycle_for_device_mode(console, tool, setting, disk, qemu, tap):
    """Gửi yêu cầu device-mode qua MAC-Telnet rồi ngắt điện máy ảo để xác nhận."""
    process = subprocess.Popen(tool.command('device-mode', '--set', setting), env=tool.environment,
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    try:
        for line in process.stdout:
            print(line, end='', flush=True)
            if line.strip() == 'CHO_XAC_NHAN':
                break
        else:
            raise AssertionError('Công cụ dừng trước khi router yêu cầu xác nhận')
        time.sleep(3)
        stop_guest(console)
    finally:
        process.kill()
        process.wait()
    console = start(disk, qemu, tap)
    console.password = PASSWORD
    console.login()
    return console


def lan_step(console, tool, tap):
    """Bước 1 của ứng dụng: LAN, DHCP, chứng chỉ và api-ssl, chạy khi router ở mode=home."""
    refused = tool.run('lan-apply', '--port', 'ether1', fails=True)
    if 'Cổng ether1 là cổng WAN của dự án' not in refused:
        raise AssertionError('lan-apply phải từ chối vì ether1 là cổng WAN')
    console.check('[:len [/interface bridge find]] = 0')
    tool.run('lan-apply', '--port', 'ether2')
    console.check('[:len [/interface bridge port find where bridge=bridge-LAN and interface=ether2]] = 1')
    console.check('[:len [/interface bridge port find where interface=ether1]] = 0')
    console.check('[:len [/ip address find where interface=bridge-LAN and address="192.168.77.1/24"]] = 1')
    console.check('[:len [/ip dhcp-server find where name=dhcp-LAN and interface=bridge-LAN]] = 1')
    console.check('[/ip service get api-ssl certificate] = "studio-lan-server"')
    console.check('[:len [/system scheduler find]] = 0')
    # Chạy lần hai phải bị từ chối vì router không còn trống.
    again = tool.run('lan-apply', '--port', 'ether2', fails=True)
    if 'Router không còn trống' not in again:
        raise AssertionError('lan-apply lần hai phải từ chối vì router không còn trống')
    # CHR không cấp DHCP cho TAP của máy chạy test: đặt tay một địa chỉ trong subnet mới.
    subprocess.run(['sudo', '-n', 'ip', 'address', 'add', '192.168.77.50/24', 'dev', tap], check=True)
    try:
        tool.run('lan-verify')
        tool.run('lan-verify', password='sai-mat-khau', fails=True)
    finally:
        subprocess.run(['sudo', '-n', 'ip', 'address', 'del', '192.168.77.50/24', 'dev', tap], check=True)
    # Trả router về trống cho các bước thử sau.
    console.command('/ip service set api-ssl certificate=none address=""')
    console.command('/interface bridge port remove [find where bridge=bridge-LAN]')
    console.command('/ip dhcp-server remove [find where name=dhcp-LAN]')
    console.command('/ip dhcp-server network remove [find]')
    console.command('/ip pool remove [find where name=pool-LAN]')
    console.command('/ip address remove [find where interface=bridge-LAN]')
    console.command('/interface bridge remove [find where name=bridge-LAN]')
    console.command('/certificate remove [find]')
    print('PASS Bước 1: LAN, DHCP, chứng chỉ, api-ssl xác minh bằng CA của router', flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('image', type=Path)
    parser.add_argument('binary', type=Path)
    parser.add_argument('--qemu', default='qemu-system-x86_64')
    parser.add_argument('--tap', default='studiotap')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='studio-mactelnet-') as directory:
        disk = Path(directory) / 'router.img'
        shutil.copyfile(args.image, disk)
        console = start(disk, args.qemu, args.tap)
        try:
            console.login()
            console.command('/ip dhcp-client remove [find]')
            console.check('[:len [/ip address find where interface=ether2]] = 0')
            tool = Tool(args.binary, args.tap)

            found = tool.run('scan')
            row = next((line for line in found.splitlines() if f'mac={ROUTER_MAC.upper()}' in line), '')
            if ' port=ether2 ' not in row or ' ip=- ' not in row:
                raise AssertionError('MNDP phải thấy router không có IP qua ether2')
            print('PASS MNDP thấy router chưa có địa chỉ IP', flush=True)

            clean = tool.run('precheck')
            for wanted in ('version_ok=true', 'leftovers=[]', 'device_mode=Some('):
                if wanted not in clean:
                    raise AssertionError(f'precheck router trống thiếu {wanted}')
            console.command('/interface bridge add name=studio-old')
            console.command('/ip firewall filter add chain=input action=accept comment=studio-old')
            dirty = tool.run('precheck')
            if 'label: "Bridge", count: 1' not in dirty or 'label: "Rule firewall filter", count: 1' not in dirty:
                raise AssertionError('precheck phải phát hiện cấu hình cũ')
            console.command('/interface bridge remove [find where name=studio-old]')
            console.command('/ip firewall filter remove [find where comment=studio-old]')
            print('PASS kiểm tra trước: phân biệt router trống và router còn cấu hình cũ', flush=True)

            tool.run('check')
            refused = tool.run('check', password='sai-mat-khau', fails=True)
            if 'Sai tài khoản hoặc mật khẩu' not in refused and 'từ chối đăng nhập' not in refused:
                raise AssertionError('Mật khẩu sai phải bị báo là đăng nhập thất bại')
            print('PASS MAC-Telnet EC-SRP5 đăng nhập đúng và từ chối mật khẩu sai', flush=True)

            refused_logins = repeated_logins(tool, args.tap, 30, 'router mới')
            tool.run('execute-test')
            tool.run('bridge-test', '--port', 'ether2')
            console.check('[:len [/interface bridge find where name=studio-spike]] = 0')
            refused_logins += repeated_logins(tool, args.tap, 30, 'sau khi đổi bridge')
            if refused_logins:
                raise AssertionError(f'{refused_logins} lần đăng nhập đúng mật khẩu bị từ chối')
            print('PASS :execute chạy nền, đổi cổng đang kết nối mà vẫn vào lại được', flush=True)

            # Bước 1 thật chạy trên router mode=home, nơi scheduler bị tắt.
            console = power_cycle_for_device_mode(console, tool, 'mode=home', disk, args.qemu, args.tap)
            print(console.command('/system/device-mode/print without-paging'), flush=True)
            console.check('[/system/device-mode/get mode] = "home"')
            console.check('[/system/device-mode/get scheduler] = false')
            print('PASS device-mode: xác nhận bằng ngắt điện, router sang mode=home', flush=True)

            tool.run('execute-test')
            tool.run('bridge-test', '--port', 'ether2')
            print('PASS :execute vẫn chạy khi scheduler bị device-mode tắt', flush=True)

            # CI đã ghi nhận DHCP Client có mặt trở lại sau lần ngắt điện đổi device-mode, dù đã
            # xóa ở đầu kịch bản. Xóa lần nữa để Bước 1 chạy trên router trống.
            console.command('/ip dhcp-client remove [find]')
            console.check('[:len [/ip dhcp-client find]] = 0')
            # In tình trạng router ngay trước Bước 1 để biết mục nào còn sót nếu bị từ chối.
            tool.run('precheck')
            lan_step(console, tool, args.tap)

            console = power_cycle_for_device_mode(console, tool, 'fetch=yes scheduler=yes',
                                                  disk, args.qemu, args.tap)
            print(console.command('/system/device-mode/print without-paging'), flush=True)
            console.check('[/system/device-mode/get fetch] = true')
            console.check('[/system/device-mode/get scheduler] = true')
            print('PASS device-mode: bật fetch và scheduler qua MAC-Telnet', flush=True)
        except Exception:
            print(ANSI.sub(b'', console.transcript[-12000:]).decode(errors='replace'), flush=True)
            raise
        finally:
            stop_guest(console)


if __name__ == '__main__':
    main()
