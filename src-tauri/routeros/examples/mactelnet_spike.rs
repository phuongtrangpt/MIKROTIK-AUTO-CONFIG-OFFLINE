//! Công cụ thử nghiệm Giai đoạn 1: MAC-Telnet, `:execute` và device-mode.
//! Dùng cho CHR trong CI và router thử ở nhà (xem tests/router/spike.ps1).
//!
//! Mật khẩu lấy từ biến môi trường STUDIO_ROUTER_PASSWORD hoặc hỏi ẩn trên màn hình;
//! không nhận qua tham số dòng lệnh.

use std::{
    env,
    io::Write,
    net::Ipv4Addr,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use studio_routeros::{
    lan_setup::{self, LanRequest, Phase},
    mactelnet::{parse_mac, Result, Session, Target},
    mndp,
    precheck::precheck,
};
use zeroize::Zeroizing;

const QUICK: Duration = Duration::from_secs(20);
const USAGE: &str =
    "Cách dùng: mactelnet_spike <check|execute-test|bridge-test|device-mode|scan|precheck|lan-apply|lan-verify> \
--bind <IPv4> --local-mac <MAC> --router-mac <MAC> [--user admin] [--port etherN] [--set \"...\"]";

struct Options {
    command: String,
    target: Target,
    user: String,
    port: Option<String>,
    set: String,
}

fn options() -> Result<Options> {
    let mut args = env::args().skip(1);
    let command = args.next().ok_or(USAGE)?;
    let (mut bind, mut local, mut router) = (None, None, None);
    let mut user = "admin".to_string();
    let mut port = None;
    let mut set = "fetch=yes scheduler=yes".to_string();
    while let Some(flag) = args.next() {
        let value = args.next().ok_or(USAGE)?;
        match flag.as_str() {
            "--bind" => {
                bind = Some(
                    value
                        .parse::<Ipv4Addr>()
                        .map_err(|_| "IPv4 không hợp lệ.")?,
                )
            }
            "--local-mac" => local = Some(parse_mac(&value)?),
            "--router-mac" => router = Some(parse_mac(&value)?),
            "--user" => user = value,
            "--port" => port = Some(value),
            "--set" => set = value,
            _ => return Err(USAGE.into()),
        }
    }
    // Chỉ nhận đúng các giá trị dùng cho thử nghiệm, không ghép chuỗi tự do vào lệnh.
    if !["fetch=yes scheduler=yes", "mode=home"].contains(&set.as_str()) {
        return Err("--set chỉ nhận \"fetch=yes scheduler=yes\" hoặc \"mode=home\".".into());
    }
    if let Some(name) = &port {
        let number = name.strip_prefix("ether").unwrap_or("");
        if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err("--port phải có dạng etherN.".into());
        }
    }
    let scanning = command == "scan";
    Ok(Options {
        command,
        target: Target {
            bind: bind.ok_or(USAGE)?,
            local_mac: local.ok_or(USAGE)?,
            // Lệnh scan chưa biết router nên không cần --router-mac.
            router_mac: router.or(scanning.then_some([0; 6])).ok_or(USAGE)?,
        },
        user,
        port,
        set,
    })
}

struct Router<'a> {
    options: &'a Options,
    password: Zeroizing<String>,
}

impl Router<'_> {
    fn login(&self) -> Result<Session> {
        Session::login(self.options.target, &self.options.user, &self.password)
    }

    /// Router có thể mất vài giây để nhận lại MAC-Telnet sau khi đổi cổng.
    fn reconnect(&self, limit: Duration) -> Result<Session> {
        let deadline = Instant::now() + limit;
        loop {
            match self.login() {
                Ok(session) => return Ok(session),
                Err(error) if Instant::now() > deadline => return Err(error),
                Err(_) => thread::sleep(Duration::from_secs(2)),
            }
        }
    }
}

fn value(session: &mut Session, expression: &str) -> Result<String> {
    Ok(session
        .command(&format!(":put ({expression})"), QUICK)?
        .trim()
        .to_string())
}

fn expect(session: &mut Session, expression: &str, wanted: &str, what: &str) -> Result<()> {
    let found = value(session, expression)?;
    if found == wanted {
        println!("  ĐẠT  {what}");
        Ok(())
    } else {
        Err(format!("KHÔNG ĐẠT: {what} (mong {wanted}, nhận {found:?})"))
    }
}

fn check(router: &Router) -> Result<()> {
    let mut session = router.login()?;
    println!("Đăng nhập MAC-Telnet EC-SRP5: ĐẠT");
    for (label, expression) in [
        ("RouterOS", "[/system resource get version]"),
        ("Thiết bị", "[/system resource get board-name]"),
        ("Số địa chỉ IP", "[:len [/ip address find]]"),
        ("Số bridge", "[:len [/interface bridge find]]"),
    ] {
        println!("{label}: {}", value(&mut session, expression)?);
    }
    println!(
        "device-mode:\n{}",
        session.command("/system/device-mode/print", QUICK)?
    );
    Ok(())
}

/// Lệnh `:execute` phải chạy tiếp sau khi phiên tạo ra nó đã đóng.
fn execute_test(router: &Router) -> Result<()> {
    const COUNT: &str = "[:len [/ip firewall address-list find where list=studio-spike]]";
    let mut session = router.login()?;
    expect(&mut session, COUNT, "0", "chưa có mục thử từ lần trước")?;
    session.execute_detached(
        ":delay 5s; /ip firewall address-list add list=studio-spike address=192.0.2.9",
    )?;
    expect(&mut session, COUNT, "0", "script đang chờ, chưa chạy")?;
    drop(session);
    println!("  Đã đóng phiên, chờ script chạy nền...");
    thread::sleep(Duration::from_secs(9));
    let mut session = router.reconnect(Duration::from_secs(30))?;
    expect(
        &mut session,
        COUNT,
        "1",
        "script :execute chạy sau khi đóng phiên",
    )?;
    session.command(
        "/ip firewall address-list remove [find where list=studio-spike]",
        QUICK,
    )?;
    expect(&mut session, COUNT, "0", "đã dọn mục thử")
}

/// Tình huống của Bước 1: đưa chính cổng đang kết nối vào bridge bằng script nền.
fn bridge_test(router: &Router) -> Result<()> {
    let port = router
        .options
        .port
        .as_deref()
        .ok_or("bridge-test cần --port (cổng router đang cắm vào máy tính).")?;
    let in_bridge = format!("[:len [/interface bridge port find where interface={port}]]");
    let bridge = "[:len [/interface bridge find where name=studio-spike]]";
    let address = "[:len [/ip address find where interface=studio-spike]]";

    let mut session = router.login()?;
    expect(
        &mut session,
        &in_bridge,
        "0",
        "cổng chưa nằm trong bridge nào",
    )?;
    expect(&mut session, bridge, "0", "chưa có bridge thử")?;
    session.execute_detached(&format!(
        ":delay 3s; /interface bridge add name=studio-spike; \
         /interface bridge port add bridge=studio-spike interface={port}; \
         /ip address add address=192.0.2.1/24 interface=studio-spike"
    ))?;
    drop(session);
    println!("  Đã đóng phiên, chờ router đổi cấu hình cổng...");
    thread::sleep(Duration::from_secs(8));

    let mut session = router.reconnect(Duration::from_secs(60))?;
    println!("  ĐẠT  kết nối lại được sau khi cổng vào bridge");
    expect(&mut session, &in_bridge, "1", "cổng đã vào bridge")?;
    expect(&mut session, address, "1", "bridge đã có địa chỉ IP")?;

    session.execute_detached(&format!(
        ":delay 3s; /ip address remove [find where interface=studio-spike]; \
         /interface bridge port remove [find where interface={port}]; \
         /interface bridge remove [find where name=studio-spike]"
    ))?;
    drop(session);
    thread::sleep(Duration::from_secs(8));
    let mut session = router.reconnect(Duration::from_secs(60))?;
    expect(&mut session, bridge, "0", "đã dọn bridge thử")?;
    expect(&mut session, &in_bridge, "0", "đã trả cổng về như cũ")
}

/// Dò MNDP như màn hình chọn router, in mỗi router một dòng.
fn scan(target: Target) -> Result<()> {
    let adapter = mndp::Adapter {
        bind: target.bind,
        mac: target.local_mac,
    };
    let result = mndp::scan(&[adapter], Duration::from_secs(4));
    if !result.failed.is_empty() {
        return Err("Không mở được cổng UDP 5678.".into());
    }
    for found in result.found {
        let n = found.neighbor;
        println!(
            "MNDP mac={} port={} ip={} board={:?} version={:?} identity={:?}",
            n.mac,
            n.port,
            n.ip.as_deref().unwrap_or("-"),
            n.board,
            n.version,
            n.identity
        );
    }
    Ok(())
}

fn report(router: &Router) -> Result<()> {
    let found = precheck(&mut router.login()?)?;
    println!(
        "version_ok={} version={:?}",
        found.version_ok, found.version
    );
    println!("leftovers={:?}", found.leftovers);
    println!("device_mode={:?}", found.device_mode);
    Ok(())
}

/// Địa chỉ cố định của kịch bản Bước 1 trong phòng thử CHR.
const LAN_GATEWAY: &str = "192.168.77.1/24";

/// Bước 1 như ứng dụng làm: `--port` là cổng LAN, ether1 là WAN. Cổng đang cắm đọc từ MNDP.
fn lan_apply(router: &Router) -> Result<()> {
    let port = router
        .options
        .port
        .clone()
        .ok_or("lan-apply cần --port (cổng LAN đưa vào bridge-LAN).")?;
    let target = router.options.target;
    let scan = mndp::scan(
        &[mndp::Adapter {
            bind: target.bind,
            mac: target.local_mac,
        }],
        Duration::from_secs(4),
    );
    let connected = scan
        .found
        .iter()
        .find(|found| found.neighbor.mac == mndp::format_mac(&target.router_mac))
        .and_then(|found| found.neighbor.port.rsplit('/').next())
        .ok_or("MNDP không cho biết cổng đang cắm.")?;
    let request = LanRequest {
        gateway: LAN_GATEWAY.into(),
        pool_start: "192.168.77.100".into(),
        pool_end: "192.168.77.200".into(),
        lease: "1d".into(),
        ports: vec![port],
        wan_ports: vec!["ether1".into()],
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "Đồng hồ máy tính sai.")?
        .as_secs();
    lan_setup::apply(
        &mut router.login()?,
        &request,
        connected,
        &[],
        target.router_mac,
        now,
    )?;
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        thread::sleep(Duration::from_secs(3));
        let status = lan_setup::status(&mut router.reconnect(Duration::from_secs(60))?)?;
        println!("phase={:?} part={:?}", status.phase, status.part);
        match status.phase {
            Phase::Done => return Ok(()),
            Phase::Failed | Phase::Foreign => return Err("KHÔNG ĐẠT: Bước 1 bị lỗi.".into()),
            _ if Instant::now() > deadline => return Err("KHÔNG ĐẠT: Bước 1 quá hạn.".into()),
            _ => {}
        }
    }
}

/// Đọc CA qua MAC-Telnet rồi đăng nhập api-ssl, chỉ tin CA đó. Máy chạy phải có IP trong
/// subnet LAN mới.
fn lan_verify(router: &Router) -> Result<()> {
    let mut session = router.login()?;
    let status = lan_setup::status(&mut session)?;
    let (gateway, _) = lan_setup::gateway_of(&status).ok_or("Router chưa có IP gateway.")?;
    let ca = lan_setup::read_ca(&mut session)?;
    let info =
        studio_routeros::verify_api_ssl(gateway, &router.options.user, &router.password, &ca)?;
    println!("api-ssl đạt: {info:?}");
    Ok(())
}

/// Gửi yêu cầu đổi device-mode rồi giữ phiên trong lúc người dùng xác nhận vật lý.
fn device_mode(router: &Router) -> Result<()> {
    let mut session = router.login()?;
    session.start_and_wait_for(
        &format!("/system/device-mode/update {}", router.options.set),
        "activate",
        Duration::from_secs(30),
    )?;
    println!("CHO_XAC_NHAN");
    println!(
        "Trong 5 phút: rút nguồn router rồi cắm lại, hoặc bấm nhanh nút reset/mode.\n\
         Khi router đã khởi động lại, bấm Ctrl+C rồi chạy lại lệnh check."
    );
    std::io::stdout().flush().ok();
    session.hold(Duration::from_secs(300));
    Ok(())
}

fn run() -> Result<()> {
    let options = options()?;
    if options.command == "scan" {
        return scan(options.target);
    }
    let password = match env::var("STUDIO_ROUTER_PASSWORD") {
        Ok(password) => password,
        Err(_) => rpassword::prompt_password("Mật khẩu router: ")
            .map_err(|_| "Không đọc được mật khẩu.")?,
    };
    let router = Router {
        options: &options,
        password: Zeroizing::new(password),
    };
    match options.command.as_str() {
        "check" => check(&router),
        "execute-test" => execute_test(&router),
        "bridge-test" => bridge_test(&router),
        "device-mode" => device_mode(&router),
        "precheck" => report(&router),
        "lan-apply" => lan_apply(&router),
        "lan-verify" => lan_verify(&router),
        _ => Err(USAGE.into()),
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
