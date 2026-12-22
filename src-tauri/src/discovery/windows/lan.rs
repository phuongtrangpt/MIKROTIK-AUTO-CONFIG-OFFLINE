//! Phần Windows của Bước 1: đọc cổng đang cắm, card của máy tính, `ipconfig /renew`
//! và xác minh `api-ssl`. Lệnh và điều kiện trên router nằm trong `studio_routeros::lan_setup`.

use super::{
    super::{Renew, Selection, Verified},
    adapters, all_adapters, target, telnet_lock, Nic, SCAN, SCANNING,
};
use std::{
    net::Ipv4Addr,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use studio_routeros::{
    lan_setup::{self, HostNetwork, LanRequest, Phase, Status},
    mactelnet::{parse_mac, Session},
    mndp,
};

const RENEW_TIMEOUT: Duration = Duration::from_secs(30);
/// Không hiện cửa sổ console khi chạy `ipconfig`.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn adapter(selection: &Selection) -> Result<Nic, String> {
    let mac = parse_mac(&selection.adapter_mac)?;
    adapters()?
        .into_iter()
        .find(|nic| nic.mac == mac && nic.wired)
        .ok_or_else(|| "Card mạng dây đã ngắt kết nối. Cắm lại dây rồi thử lại.".into())
}

/// Cổng router mà máy tính đang cắm vào, đọc lại từ MNDP thay vì tin giao diện.
fn connected_port(selection: &Selection) -> Result<String, String> {
    let nic = adapter(selection)?;
    let bind = nic.ip.ok_or("Windows chưa cấp địa chỉ cho card mạng.")?;
    let wanted = mndp::format_mac(&parse_mac(&selection.mac)?);
    let _guard = SCANNING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let scan = mndp::scan(&[mndp::Adapter { bind, mac: nic.mac }], SCAN);
    scan.found
        .into_iter()
        .find(|found| found.neighbor.mac == wanted)
        .and_then(|found| {
            let port = found.neighbor.port;
            // Cổng trong bridge được báo dạng "bridge/ether3".
            port.rsplit('/')
                .next()
                .filter(|p| !p.is_empty())
                .map(str::to_string)
        })
        .ok_or_else(|| "Không xác định được cổng router đang cắm. Hãy quét lại.".into())
}

/// Địa chỉ của mọi card khác card đang cắm vào router.
fn other_networks(selection: &Selection) -> Result<Vec<HostNetwork>, String> {
    let mac = parse_mac(&selection.adapter_mac)?;
    Ok(all_adapters()?
        .into_iter()
        .filter(|nic| !(nic.usable && nic.mac == mac))
        .flat_map(|nic| {
            let name = nic.name;
            nic.addresses
                .into_iter()
                .map(move |(address, prefix)| HostNetwork {
                    name: name.clone(),
                    address,
                    prefix,
                })
        })
        .collect())
}

pub fn lan_apply(
    selection: &Selection,
    username: &str,
    password: &str,
    request: &LanRequest,
) -> Result<(), String> {
    let _guard = telnet_lock()?;
    let target = target(selection)?;
    let port = connected_port(selection)?;
    let host = other_networks(selection)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "Đồng hồ máy tính đang sai.")?
        .as_secs();
    let mut session = Session::login(target, username, password)?;
    lan_setup::apply(&mut session, request, &port, &host, target.router_mac, now)
}

pub fn lan_status(selection: &Selection, username: &str, password: &str) -> Result<Status, String> {
    let _guard = telnet_lock()?;
    let mut session = Session::login(target(selection)?, username, password)?;
    lan_setup::status(&mut session)
}

fn address_in(nic: &Nic, gateway: Ipv4Addr, prefix: u8) -> Option<Ipv4Addr> {
    nic.addresses
        .iter()
        .map(|(address, _)| *address)
        .find(|&address| address != gateway && lan_setup::in_subnet(address, gateway, prefix))
}

/// Chạy lệnh ngoài không hiện cửa sổ; quá hạn thì dừng đúng tiến trình đã tạo.
fn run_hidden(mut command: Command, limit: Duration) -> bool {
    let child = command
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else {
        return false;
    };
    let deadline = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

pub fn lan_renew(selection: &Selection, gateway: &str) -> Result<Renew, String> {
    let (gateway, prefix) = gateway
        .split_once('/')
        .and_then(|(address, prefix)| Some((address.parse().ok()?, prefix.parse::<u8>().ok()?)))
        .filter(|(_, prefix)| *prefix <= 32)
        .ok_or("IP gateway không hợp lệ.")?;
    let nic = adapter(selection)?;
    let done = |outcome, address: Option<Ipv4Addr>| {
        Ok(Renew {
            outcome,
            address: address.map(|address| address.to_string()),
        })
    };
    if let Some(address) = address_in(&nic, gateway, prefix) {
        return done(
            if nic.dhcp { "ready" } else { "staticReady" },
            Some(address),
        );
    }
    if !nic.dhcp {
        return done("static", nic.ip);
    }
    // `ipconfig` coi * và ? là ký tự đại diện, có thể đụng sang card khác.
    if nic.name.contains(['*', '?']) {
        return done("failed", None);
    }
    let system = std::env::var_os("SystemRoot").ok_or("Không tìm thấy thư mục Windows.")?;
    let mut command = Command::new(
        std::path::Path::new(&system)
            .join("System32")
            .join("ipconfig.exe"),
    );
    command.arg("/renew").arg(&nic.name);
    let ran = run_hidden(command, RENEW_TIMEOUT);
    let address = address_in(&adapter(selection)?, gateway, prefix);
    match address {
        Some(address) => done("ready", Some(address)),
        None => done(if ran { "renewed" } else { "failed" }, None),
    }
}

/// Qua Bước 1 khi máy tính có IP trong subnet mới và đăng nhập được `api-ssl`.
pub fn lan_verify(
    selection: &Selection,
    username: &str,
    password: &str,
) -> Result<Verified, String> {
    let (gateway, prefix, address, dhcp, ca_pem) = {
        let _guard = telnet_lock()?;
        let mut session = Session::login(target(selection)?, username, password)?;
        let status = lan_setup::status(&mut session)?;
        if status.phase != Phase::Done {
            return Err("Router chưa hoàn tất Bước 1.".into());
        }
        let (gateway, prefix) =
            lan_setup::gateway_of(&status).ok_or("Không đọc được IP gateway của router.")?;
        // Chưa có IP thì chưa cần đọc CA.
        let nic = adapter(selection)?;
        let address = address_in(&nic, gateway, prefix).ok_or(
            "Máy tính chưa nhận IP trong dải LAN mới. Rút dây mạng, cắm lại rồi đợi vài giây.",
        )?;
        (
            gateway,
            prefix,
            address,
            nic.dhcp,
            lan_setup::read_ca(&mut session)?,
        )
    };
    let router = studio_routeros::verify_api_ssl(gateway, username, password, &ca_pem)?;
    Ok(Verified {
        gateway: format!("{gateway}/{prefix}"),
        address: address.to_string(),
        dhcp,
        ca_pem,
        router,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(script: &str) -> Command {
        let mut command = Command::new("cmd");
        command.args(["/d", "/c", script]);
        command
    }

    #[test]
    fn hidden_commands_report_failure_and_honour_the_timeout() {
        // Chỉ chạy lệnh nội bộ của cmd, không đụng tới mạng.
        assert!(run_hidden(cmd("exit 0"), Duration::from_secs(10)));
        assert!(!run_hidden(cmd("exit 1"), Duration::from_secs(10)));
        let started = Instant::now();
        assert!(!run_hidden(
            cmd("for /l %i in (1,0,2) do @rem"),
            Duration::from_millis(500)
        ));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn matches_only_addresses_of_the_new_subnet() {
        let nic = |addresses: &[&str]| Nic {
            name: "Ethernet".into(),
            mac: [2, 0, 0, 0, 0, 1],
            ip: None,
            wired: true,
            addresses: addresses
                .iter()
                .filter_map(|a| a.parse().ok())
                .map(|a| (a, 24))
                .collect(),
            dhcp: true,
            usable: true,
        };
        let gateway = Ipv4Addr::new(192, 168, 10, 1);
        assert_eq!(address_in(&nic(&["169.254.1.2"]), gateway, 24), None);
        assert_eq!(address_in(&nic(&["192.168.10.1"]), gateway, 24), None);
        assert_eq!(
            address_in(&nic(&["169.254.1.2", "192.168.10.50"]), gateway, 24),
            Some(Ipv4Addr::new(192, 168, 10, 50))
        );
    }
}
