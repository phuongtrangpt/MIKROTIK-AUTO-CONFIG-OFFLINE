from pathlib import Path
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from functools import partial
from threading import Thread
from playwright.sync_api import sync_playwright
import argparse

parser = argparse.ArgumentParser()
parser.add_argument('--chromium', help='Optional executable path, defaults to the Playwright Chromium')
parser.add_argument('--screenshot', help='Ghi ảnh từng chặng kết nối và các trang nạp ở cỡ cửa sổ tối thiểu, cạnh tệp này')
args = parser.parse_args()
workspace = Path(__file__).resolve().parents[1]
with ThreadingHTTPServer(('127.0.0.1',0),partial(SimpleHTTPRequestHandler,directory=workspace/'desktop-dist')) as server:
    Thread(target=server.serve_forever,daemon=True).start()
    with sync_playwright() as playwright:
        browser=playwright.chromium.launch(executable_path=args.chromium,headless=True,args=['--no-sandbox'])
        page=browser.new_page(viewport={'width':1280,'height':850}, color_scheme='light')
        errors=[]
        page.on('pageerror',lambda error:errors.append(str(error)))
        page.on('dialog',lambda dialog:dialog.accept())
        page.add_init_script("""window.__lan = {applied:false,wired:true,routers:1};
          window.__lab = {ready:false,rebooting:false,mode:0,stages:{},steps:[]};
          const none = () => ({state:'none',part:0,total:0});
          window.__TAURI__ = {core:{invoke:async (cmd,args)=>{
          if(cmd==='update_available') return true;
          if(cmd==='discover_routers') return {warnings:[],adapters:window.__lan.wired ? [{name:'Ethernet',mac:'02:00:00:00:00:01',ip:'169.254.10.2',wired:true}] : [],
            routers:window.__lan.wired ? Array.from({length:window.__lan.routers},(_,i)=>({mac:'48:A9:8A:00:00:0'+(i+1),identity:i ? 'hEX' : '<b>RB951</b>',board:'RB951Ui-2HnD',version:'7.21.5 (long-term)',platform:'MikroTik',
              port:'ether5',ip:null,uptime:window.__lab.uptime ?? 900,adapter:'Ethernet',adapterMac:'02:00:00:00:00:01',wired:true})) : []};
          if(cmd==='router_probe' && args.selection.mac==='48:A9:8A:00:00:01') return;
          if(cmd==='router_precheck' && args.password==='test-only-discovery-secret')
            return {identity:'OLD',version:'7.21.5',board:'RB951Ui-2HnD',versionOk:true,leftovers:[{label:'Bridge',count:1}],
              deviceMode:{mode:'home',fetch:false,scheduler:false},ports:['ether1','ether2','ether3']};
          if(cmd==='lan_status') return window.__lan.applied
            ? {phase:'done',part:null,gateway:'192.168.10.1/24'} : {phase:'foreign',part:null,gateway:null};
          if(cmd==='lan_apply' && args.confirmed===true && args.password==='test-only-lan-secret'){ window.__lan.request=args.request; window.__lan.applied=true; return; }
          if(cmd==='lan_renew') return {outcome:'renewed',address:null};
          if(cmd==='lan_verify') return {gateway:'192.168.10.1/24',address:'192.168.10.150',dhcp:true,caPem:'-----BEGIN CERTIFICATE-----\\nYWJj\\n-----END CERTIFICATE-----\\n',
            router:{identity:'MikroTik',version:'7.21.5',board:'RB951Ui-2HnD',uptime:'1m'}};
          if(cmd==='router_precheck' && args.password==='test-only-lan-secret')
            return {identity:'MikroTik',version:'7.21.5',board:'RB951Ui-2HnD',versionOk:true,leftovers:[],deviceMode:null,
              ports:['ether1','ether2','ether3','ether4','ether5']};
          if(cmd==='setup_device_mode' && args.confirmed===true){ window.__lab.mode++; return new Promise(()=>{}); }
          if(cmd==='setup_state' && window.__lab.rebooting) throw 'Không mở được TCP cổng 8729 (TimedOut).';
          if(cmd==='setup_state' && args.auth.caPem.includes('BEGIN CERTIFICATE')) return {identity:'MikroTik',version:'7.21.5',
            ports:['ether1','ether2','ether3','ether4','ether5'],bridgePorts:['ether3','ether4','ether5'],gateway:'192.168.10.1/24',step1Done:true,
            deviceMode:{mode:'home',fetch:window.__lab.ready,scheduler:window.__lab.ready},step3:none(),step4:none(),
            stages:{system:none(),wan:none(),vlan:none(),ppp:none(),qos:none(),...window.__lab.stages}};
          if(cmd==='setup_apply' && args.confirmed===true){
            const key={31:'system',32:'wan',41:'vlan',42:'ppp',43:'qos'}[args.step];
            window.__lab.steps.push(args.step);
            window.__lab.stages[key]={state:'ok',part:args.parts.length,total:args.parts.length};
            return;
          }
          if(cmd==='setup_verify'){ window.__lab.stages.wan.state='verified'; return [{wan:1,ok:true,message:'tốt'},{wan:2,ok:true,message:'tốt'}]; }
          if(cmd==='netwatch_projects') return [];
          if(cmd==='setup_wireguard'||cmd==='setup_netwatch') throw 'Không dùng trong bài thử này.';
          if(cmd==='update_check') return '2.0.0-alpha.6';
          if(cmd==='update_install'){ args.progress.onmessage({downloaded:10,total:10}); return; }
          if(cmd==='router_info' && args.connection.host==='router.sn.mynetname.net' && args.connection.tlsName==='' && args.connection.caPem.includes('BEGIN CERTIFICATE')) return {identity:'LAB-RB5009',version:'7.21.5',board:'CHR',uptime:'1h'};
          if(cmd==='vpn_prepare') return {id:'0123456789abcdef',endpoint:args.options.endpoint,routerIp:args.options.routerIp,
            clientIp:'10.241.0.2',port:args.options.port,apiPort:8729,tlsName:'',caPem:'public CA'};
          if(cmd==='vpn_script') return ':put "Studio VPN ready"';
          if(cmd==='vpn_connect' && args.id==='0123456789abcdef') return;
          if(cmd==='router_info' && args.connection.host.startsWith('10.241.') && args.connection.tls===true && args.connection.caPem==='public CA')
            return {identity:'VPN LAB',version:'7.21.5',board:'CHR',uptime:'1h'};
          if(cmd==='ppp_subscribers') return [{'.id':'*1',name:'lab',profile:'lab-plan',disabled:'false'}];
          if(cmd==='ppp_profiles') return ['lab-plan'];
          if(cmd==='ppp_save') return;
          if(cmd==='router_backup') return 'lab.backup';
          throw new Error(cmd);
        },Channel:class {}}};""")
        page.goto(f'http://127.0.0.1:{server.server_port}/')
        assert page.locator('#sideVer').inner_text()=='2.0.0-alpha.6'
        page.locator('#desktopTheme').click()
        assert page.locator('html').get_attribute('data-theme')=='dark'
        page.locator('#studioUpdateClose').click()
        # Bấm Bắt đầu khi chưa có phiên: mở màn kết nối, chưa vào trang nào.
        page.set_viewport_size({'width':900,'height':600})
        page.context.grant_permissions(['clipboard-read','clipboard-write'])
        def dialog_fits():
            assert page.evaluate("document.querySelector('.studio-dialog').scrollWidth<=document.querySelector('.studio-dialog').clientWidth")
            assert page.evaluate("document.documentElement.scrollWidth<=900")
        def shot(name):
            if not args.screenshot: return
            for theme in ('dark','light'):
                page.evaluate("theme=>document.documentElement.setAttribute('data-theme',theme)",theme)
                page.wait_for_timeout(250)
                page.screenshot(path=str(Path(args.screenshot).with_name(f'{name}-{theme}.png')))
        shot('0-chao')
        page.evaluate("window.__lan.wired=false")
        page.locator('#nextStep').click()
        page.locator('#studioPhase1').wait_for(state='visible')
        assert page.locator('#pageTitle').inner_text()=='Chào mừng'
        assert page.locator('#studioPhaseTab1').get_attribute('aria-current')=='step'
        page.wait_for_function("document.querySelector('#studioPrepareStatus').textContent.includes('chưa thấy router')")
        page.locator('#studioPrepareCopy').click()
        assert 'no-defaults=yes' in page.evaluate('navigator.clipboard.readText()')
        dialog_fits()
        shot('1-chuan-bi')
        page.keyboard.press('Escape')
        assert page.locator('.studio-dialog').is_hidden()
        assert page.locator('#pageTitle').inner_text()=='Chào mừng'
        page.locator('[data-action="start-wizard"]').click()
        page.locator('#studioPrepared').click()
        page.wait_for_function("document.querySelector('#studioScanStatus').textContent.includes('chờ cắm dây')")
        dialog_fits()
        shot('2-cho-cam-day')
        # Nhiều router thì chọn tay; dữ liệu router không thành HTML.
        page.evaluate("Object.assign(window.__lan,{wired:true,routers:2})")
        page.locator('#studioFoundList li').first.wait_for(state='visible',timeout=8000)
        row=page.locator('#studioFoundList li').first.inner_text()
        assert '<b>RB951</b>' in row and 'Chưa có IP' in row and 'ether5' in row and 'Ethernet' in row
        dialog_fits()
        shot('2-nhieu-router')
        page.evaluate("window.__lan.routers=1")
        page.locator('#studioFoundList').get_by_role('button',name='Chọn').first.click()
        page.locator('#studioFoundForm').wait_for(state='visible')
        assert page.evaluate("document.activeElement.id")=='studioFoundPassword'
        # Quay về chuẩn bị rồi dò lại: chỉ còn một router thì tự sang đăng nhập.
        page.locator('#studioFoundBack').click()
        page.locator('#studioScanBack').click()
        page.locator('#studioPrepared').click()
        page.locator('#studioFoundForm').wait_for(state='visible')
        page.wait_for_function("document.querySelector('#studioProbeStatus').textContent.includes('cho phép quản trị')")
        dialog_fits()
        shot('3-dang-nhap')
        # Rút dây khi đang gõ: báo mất router, giữ chữ và con trỏ.
        page.locator('#studioFoundPassword').press_sequentially('test-only-disc')
        page.evaluate("window.__lan.wired=false")
        page.wait_for_function("document.querySelector('#studioLostStatus').textContent.includes('Mất tín hiệu')",timeout=8000)
        shot('3-mat-router')
        page.evaluate("window.__lan.wired=true")
        page.wait_for_function("document.querySelector('#studioLostStatus').textContent===''",timeout=8000)
        page.locator('#studioFoundPassword').press_sequentially('overy-secret')
        page.get_by_role('button',name='Đăng nhập',exact=True).click()
        page.locator('#studioReset').wait_for(state='visible')
        assert 'Bridge: 1' in page.locator('#studioPrecheckResult').inner_text()
        assert page.locator('#studioFoundPassword').input_value()==''
        page.evaluate('navigator.clipboard.writeText("")')
        page.locator('#studioResetCopy').click()
        assert 'no-defaults=yes' in page.evaluate('navigator.clipboard.readText()')
        dialog_fits()
        page.locator('#studioReset').scroll_into_view_if_needed()
        shot('3-con-cau-hinh')
        # Router trống: vào trang LAN, nhập ngay trên trang rồi nạp.
        page.locator('#studioFoundPassword').fill('test-only-lan-secret')
        page.get_by_role('button',name='Đăng nhập',exact=True).click()
        page.locator('.studio-dialog').wait_for(state='hidden')
        assert page.locator('#pageTitle').inner_text()=='Mạng LAN & DHCP'
        assert page.locator('[data-path="meta.customPorts"]').input_value()=='ether1 ether2 ether3 ether4 ether5'
        assert 'Đã nhận diện RB951Ui-2HnD' in page.locator('.router-found').inner_text()
        assert not page.locator('[data-path="meta.model"]').is_visible()
        checked=page.locator('[data-lanport]:checked').evaluate_all('boxes=>boxes.map(box=>box.dataset.lanport)')
        assert checked==['ether3','ether4','ether5'],checked
        shot('4-trang-lan')
        page.locator('[data-path="lan.gateway"]').fill('192.168.10.1/24')
        assert '192.168.10.' in page.locator('#lanPoolHint').inner_text()
        assert page.locator('[data-path="lan.poolStart"]').get_attribute('placeholder').startswith('192.168.10.')
        page.locator('[data-path="lan.gateway"]').blur()
        assert page.locator('#stageMain').inner_text()=='Nạp LAN vào router'
        assert '192.168.10.' in page.locator('#stagePanel').inner_text()
        assert page.evaluate("document.documentElement.scrollWidth<=900")
        page.locator('#stageMain').scroll_into_view_if_needed()
        shot('4-nap-lan')
        page.locator('#stageMain').click()
        page.wait_for_function("document.querySelector('#pageTitle').textContent==='Thiết bị & bảo mật'",timeout=15000)
        # Router chưa bật device-mode: màn Bước 2 tự mở, chưa gửi lệnh nào.
        page.locator('#studioModePhase1').wait_for(state='visible')
        assert page.evaluate('window.__lab.mode')==0
        dialog_fits()
        shot('4-device-mode-chuan-bi')
        page.keyboard.press('Escape')
        assert 'Hoàn tất Bước 1' in page.locator('#stageNote').inner_text()
        assert page.evaluate('window.__lan.request.wanPorts')==['ether1','ether2']
        assert page.evaluate('window.__lan.request.ports')==['ether3','ether4','ether5']
        assert page.evaluate('window.__lan.request.poolStart').startswith('192.168.10.')
        # Hộp thoại nạp: bước sau bị khóa tới khi bước trước xong; không tràn ở 900px.
        page.locator('#stageDialog').click()
        page.wait_for_function("document.querySelector('#studioSetupState').textContent.includes('device-mode home')")
        assert page.locator('#studioDeviceMode').is_enabled()
        assert page.locator('#studioStep3').is_disabled() and page.locator('#studioStep4').is_disabled()
        assert page.locator('#studioSetupVpn').is_disabled() and page.locator('#studioNwInstall').is_disabled()
        dialog_fits()
        # Nạp từng trang ở cỡ cửa sổ tối thiểu: bật device-mode rồi hệ thống, WAN, VLAN bỏ qua, PCQ.
        page.locator('#studioDeviceMode').click()
        page.locator('#studioModeStart').click()
        page.locator('#studioModePhase2').wait_for(state='visible')
        page.wait_for_function("document.querySelector('#studioModeLeft').textContent.startsWith('Còn')")
        dialog_fits()
        shot('4-device-mode-bam-nut')
        page.evaluate("Object.assign(window.__lab,{rebooting:true})")
        page.wait_for_function("document.querySelector('#studioModeStatus').textContent.includes('đang khởi động lại')",timeout=8000)
        # Router trở lại: thời gian hoạt động nhỏ hơn quãng đã chờ thì xin đăng nhập lại.
        page.evaluate("Object.assign(window.__lab,{ready:true,uptime:0})")
        page.locator('#studioModeForm').wait_for(state='visible',timeout=12000)
        assert page.evaluate('window.__lab.mode')==1
        assert page.evaluate("document.activeElement.id")=='studioModePassword'
        assert page.locator('#studioModeUser').input_value()=='admin' and page.locator('#studioModePassword').input_value()==''
        dialog_fits()
        shot('4-device-mode-dang-nhap')
        page.evaluate("window.__lab.rebooting=false")
        page.locator('#studioModePassword').fill('test-only-lan-secret')
        page.locator('#studioModeLogin').click()
        page.locator('.studio-dialog').wait_for(state='hidden')
        title=lambda text: page.wait_for_function("text=>document.querySelector('#pageTitle').textContent===text",arg=text)
        def panel_fits():
            assert page.evaluate("document.documentElement.scrollWidth<=900")
            page.locator('#stageMain').scroll_into_view_if_needed()
            assert page.locator('#stageMain').is_visible()
        title('Thiết bị & bảo mật')
        panel_fits()
        assert page.locator('#stageNote').get_attribute('role')=='status'
        page.get_by_role('button',name='Xem lệnh sẽ nạp').click()
        page.locator('#stagePanel pre').scroll_into_view_if_needed()
        assert 'Drop all other input' in page.locator('#stagePanel pre').inner_text()
        panel_fits()
        if args.screenshot: page.screenshot(path=str(Path(args.screenshot).with_name('5-trang-he-thong.png')))
        page.locator('#stageMain').click()
        title('Đường Internet (WAN)')
        page.locator('#wanPreset').select_option('dhcp+dhcp')
        assert 'trùng gateway và trùng dải mạng' in page.locator('#stepContent').inner_text()
        panel_fits()
        page.locator('#stageMain').click()
        title('VLAN & phân cổng')
        assert page.locator('#stageMain').is_hidden()
        page.locator('#skipStep').click()
        page.locator('#skipStep').click()
        title('Chia băng thông PCQ')
        page.locator('[data-path="qos.enabled"]').check()
        panel_fits()
        page.locator('#stageMain').click()
        title('Kiểm tra & hoàn tất')
        assert page.evaluate('window.__lab.steps')==[31,32,43]
        assert 'WireGuard' in page.locator('#stageMain').inner_text()
        page.locator('#stageDisconnect').click()
        assert page.locator('#stageMain').inner_text()=='Kết nối lại router'
        page.set_viewport_size({'width':1280,'height':850})
        page.locator('#desktopProjects').click()
        page.locator('#studioProjectName').fill('Khách hàng A')
        page.locator('#studioProjectSave').click()
        assert 'Khách hàng A' in page.locator('#studioProjectList').inner_text()
        page.locator('.studio-close button').click()
        page.context.grant_permissions(['clipboard-read','clipboard-write'])
        page.locator('#desktopRouter').click()
        page.locator('#studioHost').fill('router.sn.mynetname.net')
        page.locator('#studioCaFile').set_input_files({'name':'studio-ca.crt','mimeType':'text/plain',
            'buffer':b'-----BEGIN CERTIFICATE-----\nYWJj\n-----END CERTIFICATE-----'})
        page.wait_for_function("document.querySelector('#studioCa').value.includes('BEGIN CERTIFICATE')")
        page.locator('#studioUser').fill('admin')
        page.locator('#studioPassword').fill('test-only-router-secret')
        page.get_by_role('button',name='Kiểm tra kết nối').click()
        assert 'LAB-RB5009' in page.locator('#studioRouterStatus').inner_text()
        page.locator('#studioTls').uncheck()
        page.get_by_role('button',name='Xem thuê bao PPPoE').click()
        assert page.locator('#studioPlainHint').is_visible()
        assert page.get_by_role('button',name='Sửa').count() == 0
        page.locator('#studioTls').check()
        page.get_by_role('button',name='Xem thuê bao PPPoE').click()
        page.get_by_role('button',name='Sửa').click()
        page.locator('#studioPppDisabled').check()
        page.get_by_role('button',name='Lưu thuê bao').click()
        page.wait_for_function("document.querySelector('#studioRouterStatus').textContent.includes('Đã lưu')")
        page.get_by_text('Sao lưu cấu hình vào router').click()
        page.locator('#studioBackupName').fill('lab')
        page.locator('#studioBackupPassword').fill('test-only-backup-secret')
        page.get_by_role('button',name='Tạo bản sao lưu mã hóa').click()
        assert 'lab.backup' in page.locator('#studioRouterStatus').inner_text()
        page.get_by_text('Hẹn tự khôi phục trên RouterOS').click()
        page.get_by_role('button',name='Sao chép lệnh chuẩn bị').click()
        assert 'Studio rollback armed' in page.evaluate('navigator.clipboard.readText()')
        page.get_by_role('button',name='Sao chép lệnh giữ cấu hình mới').click()
        assert 'Studio changes confirmed' in page.evaluate('navigator.clipboard.readText()')
        page.locator('.studio-close button').click()
        assert page.locator('#studioPassword').input_value()==''
        cache=page.evaluate('JSON.stringify(localStorage)')
        assert 'test-only' not in cache and 'Khách hàng A' in cache
        page.locator('#desktopVpn').click()
        page.locator('#studioVpnIp').fill('10.80.0.1/24')
        # Bước 1 ở trên đã đổi LAN của dự án sang 192.168.10.1/24.
        page.locator('#studioVpnNetworks').fill('192.168.10.0/24')
        page.locator('[data-peer="key"]').fill('AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAE=')
        page.locator('[data-peer="ip"]').fill('10.80.0.2')
        page.locator('#studioVpnRender').click()
        assert '/interface wireguard add' in page.locator('#studioVpnScript').input_value()
        with page.expect_download() as download:
            page.locator('#studioVpnDownload').click()
        assert download.value.suggested_filename.endswith('.rsc')
        page.locator('.studio-close button').click()
        page.locator('#desktopProjects').click()
        page.locator('#studioProjectName').fill('Khách hàng B')
        page.locator('#studioProjectSave').click()
        page.locator('#studioProjectList li').filter(has_text='Khách hàng A').get_by_role('button',name='Sửa cấu hình').click()
        # Dự án đã lưu cũng phải kết nối router trước; dữ liệu đã nạp vẫn giữ.
        page.locator('#studioPhase1').wait_for(state='visible')
        assert page.locator('#sideProject').inner_text()=='Dự án: Khách hàng A'
        assert page.locator('#sideNav .navbtn:not([disabled])').count()==0
        page.locator('.studio-close button').click()
        page.locator('#desktopVpn').click()
        assert page.locator('#studioVpnIp').input_value()==''
        page.locator('.studio-close button').click()
        page.locator('#desktopProjects').click()
        page.locator('#studioProjectList li').filter(has_text='Khách hàng B').get_by_role('button',name='Sửa cấu hình').click()
        page.locator('.studio-close button').click()
        page.locator('#desktopVpn').click()
        assert page.locator('#studioVpnIp').input_value()=='10.80.0.1/24'
        page.locator('.studio-close button').click()
        page.evaluate("window.MTDesktop.finish()")
        page.locator('#studioRemoteName').fill('Dự án VPN')
        page.locator('#studioRemoteFetch').check()
        page.locator('#studioRemoteFetchCopy').click()
        page.wait_for_function("navigator.clipboard.readText().then(text=>text.includes('device-mode/update fetch=yes scheduler=yes'))")
        page.locator('#studioRemoteEnable').check()
        page.locator('#studioRemoteEndpoint').fill('vpn.sn.mynetname.net')
        page.get_by_role('button',name='Tạo VPN và lưu dự án').click()
        page.locator('#studioRemoteEndpointView').wait_for(state='visible')
        assert 'vpn.sn.mynetname.net' in page.locator('#studioRemoteEndpointView').inner_text()
        page.locator('.studio-close button').click()
        page.locator('#desktopProjects').click()
        page.locator('#studioProjectList li').filter(has_text='Dự án VPN').get_by_role('button',name='Mở',exact=True).click()
        page.locator('#studioRemoteUser').fill('operator')
        page.locator('#studioRemotePassword').fill('never-store-this-test-password')
        page.get_by_role('button',name='Kết nối VPN',exact=True).click()
        page.locator('#studioManagedSummary').wait_for(state='visible')
        assert 'VPN LAB' in page.locator('#studioManagedSummary').inner_text()
        page.get_by_role('button',name='Xem thuê bao PPPoE').click()
        page.get_by_role('button',name='Sửa',exact=True).wait_for(state='visible')
        assert page.evaluate("!JSON.stringify(localStorage).includes('never-store-this-test-password')")
        page.locator('.studio-close button').click()
        page.locator('#updateCheckButton').click()
        page.locator('#studioUpdateInstall').click()
        assert 'Đã chuyển' in page.locator('#studioUpdateStatus').inner_text()
        assert not errors,errors
        print('PASS Chromium desktop UI: alpha version, dark theme, local projects, ephemeral credentials, RouterOS/PPPoE/backup IPC mocks, WireGuard RSC download and update progress')
        browser.close()
    # Dừng luồng máy chủ trước khi đóng socket để tiến trình thoát mã 0 trên Windows.
    server.shutdown()
