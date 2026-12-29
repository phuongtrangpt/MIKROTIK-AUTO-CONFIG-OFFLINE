//! Bước 5a: WireGuard quản trị từ xa, cấu hình trực tiếp qua API-SSL.
//!
//! Không sinh script nên khóa riêng của router không nằm trong tệp nào trên router. Lỗi
//! giữa chừng thì gỡ lại mọi mục đã thêm (nhận theo comment) và trả danh sách nguồn của api-ssl.

use super::{cidr_range, field, open_api, parse_cidr, read_state, yes, Api, Auth};
use crate::{
    project_vpn::{self, Managed, Profile},
    Result, Row,
};
use serde::{Deserialize, Serialize};
use std::{net::Ipv4Addr, time::Duration};
use zeroize::Zeroizing;

/// Chờ MikroTik Cloud cấp tên DNS.
const CLOUD_TRIES: usize = 15;
const CLOUD_POLL: Duration = Duration::from_secs(2);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VpnOptions {
    /// Để trống thì dùng tên DNS của MikroTik Cloud.
    endpoint: String,
    port: u16,
    router_ip: Ipv4Addr,
}

#[derive(Serialize)]
pub struct VpnResult {
    pub profile: Profile,
    pub warnings: Vec<String>,
}

struct ApiSsl {
    id: String,
    /// Tên trường nguồn mà router trả về; khi set phải dùng đúng tên này.
    field: &'static str,
    address: String,
}

/// Danh sách nguồn của một mục `/ip/service`. RouterOS 7.24 đổi `address` thành
/// `available-from`; bản cũ hơn (7.21) vẫn dùng `address`.
fn service_sources(row: &Row) -> (&'static str, &str) {
    let renamed = field(row, "available-from");
    if renamed.is_empty() {
        ("address", field(row, "address"))
    } else {
        ("available-from", renamed)
    }
}

/// Điều kiện chung của Bước 5: router đã ping được Internet qua mọi WAN và đúng IP LAN của phiên.
pub(super) fn require_internet(api: &mut impl Api, gateway: &str) -> Result<super::RouterState> {
    let seen = read_state(api)?;
    if !seen.step1_done {
        return Err("Router chưa hoàn tất Bước 1.".into());
    }
    if let Some(step) = seen.running_other_than(0) {
        return Err(super::busy(step));
    }
    seen.require_verified()?;
    let lan = seen.gateway.as_deref().and_then(|a| a.split('/').next());
    if lan != gateway.split('/').next() {
        return Err("IP bridge-LAN trên router khác với phiên đang dùng.".into());
    }
    Ok(seen)
}

fn carrier_grade(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 100 && (64..128).contains(&b)
}

/// Router nằm sau NAT/CGNAT thì kết nối từ ngoài vào không tới được.
fn nat_warning(cloud: Option<&Row>, addresses: &[Row], wans: &[String]) -> Option<String> {
    let parsed: Vec<(Ipv4Addr, &str)> = addresses
        .iter()
        .filter_map(|row| {
            let (address, _) = parse_cidr(field(row, "address"))?;
            Some((address, field(row, "interface")))
        })
        .collect();
    let public = cloud.and_then(|row| field(row, "public-address").parse::<Ipv4Addr>().ok());
    let flagged = cloud.is_some_and(|row| field(row, "warning").contains("NAT"));
    let hidden = public.is_some_and(|ip| !parsed.iter().any(|(address, _)| *address == ip));
    let carrier = parsed
        .iter()
        .any(|(ip, name)| carrier_grade(*ip) && wans.iter().any(|wan| wan == name));
    (flagged || hidden || carrier).then(|| {
        "Router đang nằm sau NAT/CGNAT của nhà mạng hoặc modem: VPN từ ngoài vào có thể không kết nối được. Hỏi nhà mạng IP công cộng, hoặc mở (forward) cổng UDP trên modem."
            .into()
    })
}

fn wan_members(api: &mut impl Api) -> Result<Vec<String>> {
    Ok(api
        .call(&["/interface/list/member/print", "=.proplist=list,interface"])?
        .iter()
        .filter(|row| field(row, "list") == "WAN")
        .map(|row| field(row, "interface").to_string())
        .collect())
}

fn cloud_row(api: &mut impl Api) -> Option<Row> {
    // CHR và x86 không có MikroTik Cloud: không coi đó là lỗi khi người dùng tự nhập endpoint.
    api.call(&["/ip/cloud/print"])
        .ok()
        .and_then(|rows| rows.into_iter().next())
}

const LABELLED: [&str; 4] = [
    "/ip/firewall/filter",
    "/interface/wireguard/peers",
    "/ip/address",
    "/interface/wireguard",
];

fn labelled(api: &mut impl Api, path: &str, label: &str) -> Result<Vec<String>> {
    let print = format!("{path}/print");
    Ok(api
        .call(&[&print, "=.proplist=.id,comment"])?
        .iter()
        .filter(|row| {
            let comment = field(row, "comment");
            comment == label || comment.starts_with(&format!("{label} "))
        })
        .map(|row| field(row, ".id").to_string())
        .collect())
}

/// Gỡ mọi mục đã thêm rồi đọc lại: chỉ `Ok` khi router thật sự đã về như trước.
fn undo(api: &mut impl Api, api_ssl: &ApiSsl, label: &str) -> Result<()> {
    // Lỗi của một lệnh không được dừng việc gỡ các mục còn lại; kết quả xét ở bước đọc lại.
    if !api_ssl.address.is_empty() {
        let _ = set_sources(api, api_ssl, &api_ssl.address);
    }
    for path in LABELLED {
        let remove = format!("{path}/remove");
        for id in labelled(api, path, label)? {
            let _ = api.call(&[&remove, &format!("=.id={id}")]);
        }
    }
    for path in LABELLED {
        if !labelled(api, path, label)?.is_empty() {
            return Err("Còn mục chưa gỡ.".into());
        }
    }
    let restored = api
        .call(&[
            "/ip/service/print",
            "=.proplist=.id,address,available-from",
            "?name=api-ssl",
        ])?
        .iter()
        .any(|row| field(row, ".id") == api_ssl.id && service_sources(row).1 == api_ssl.address);
    if !restored {
        return Err("Chưa trả được nguồn của api-ssl.".into());
    }
    Ok(())
}

fn restore_ddns(api: &mut impl Api, previous: &str) -> Result<()> {
    api.call(&["/ip/cloud/set", &format!("=ddns-enabled={previous}")])?;
    if cloud_row(api).is_some_and(|row| field(&row, "ddns-enabled") == previous) {
        Ok(())
    } else {
        Err("Chưa trả được ddns-enabled.".into())
    }
}

fn set_sources(api: &mut impl Api, api_ssl: &ApiSsl, sources: &str) -> Result<()> {
    api.call(&[
        "/ip/service/set",
        &format!("=.id={}", api_ssl.id),
        &format!("={}={sources}", api_ssl.field),
    ])?;
    Ok(())
}

fn add_items(api: &mut impl Api, plan: &Managed, before: &str, api_ssl: &ApiSsl) -> Result<()> {
    let profile = &plan.profile;
    let label = format!("studio-{}", profile.id);
    let interface = format!("wg-st-{}", profile.id.get(..8).unwrap_or(&profile.id));
    let comment = format!("=comment={label}");
    let on_interface = format!("=interface={interface}");
    let private = Zeroizing::new(format!("=private-key={}", plan.router_private.as_str()));
    api.call(&[
        "/interface/wireguard/add",
        &format!("=name={interface}"),
        &format!("=listen-port={}", profile.port),
        &private,
        &comment,
    ])?;
    api.call(&[
        "/ip/address/add",
        &format!("=address={}/30", profile.router_ip),
        &on_interface,
        &comment,
    ])?;
    api.call(&[
        "/interface/wireguard/peers/add",
        &on_interface,
        &format!("=public-key={}", plan.client_public),
        &format!("=allowed-address={}/32", profile.client_ip),
        &comment,
    ])?;
    // Đứng trước rule drop đầu tiên của chain input.
    let place = format!("=place-before={before}");
    api.call(&[
        "/ip/firewall/filter/add",
        "=chain=input",
        "=action=accept",
        "=protocol=udp",
        &format!("=dst-port={}", profile.port),
        &format!("=comment={label} WireGuard"),
        &place,
    ])?;
    api.call(&[
        "/ip/firewall/filter/add",
        "=chain=input",
        "=action=accept",
        &format!("=in-interface={interface}"),
        &format!("=src-address={}/32", profile.client_ip),
        "=protocol=tcp",
        "=dst-port=8729",
        &format!("=comment={label} API-SSL"),
        &place,
    ])?;
    // Danh sách trống nghĩa là mọi nguồn: giữ nguyên. Có danh sách thì thêm, không thay.
    if !api_ssl.address.is_empty() {
        let sources = format!("{},{}/32", api_ssl.address, profile.client_ip);
        set_sources(api, api_ssl, &sources)?;
    }
    Ok(())
}

fn wireguard_with<A: Api>(
    connect: &mut dyn FnMut() -> Result<A>,
    gateway: &str,
    ca_pem: &str,
    options: &VpnOptions,
    store: &mut dyn FnMut(&Managed) -> Result<()>,
    poll: Duration,
) -> Result<VpnResult> {
    let [a, b, c, d] = options.router_ip.octets();
    if options.port == 0 || !options.router_ip.is_private() || d % 4 != 1 {
        return Err(
            "Cổng UDP từ 1–65535; IP đường hầm thuộc dải riêng, là host đầu của mạng /30.".into(),
        );
    }
    let mut api = connect()?;
    let seen = require_internet(&mut api, gateway)?;
    let lan = seen
        .gateway
        .as_deref()
        .and_then(|a| a.split('/').next())
        .ok_or("Không đọc được IP của bridge-LAN.")?
        .to_string();
    let interfaces = api.call(&["/interface/wireguard/print", "=.proplist=name,listen-port"])?;
    if interfaces
        .iter()
        .any(|row| field(row, "name").starts_with("wg-st-"))
    {
        return Err("Router đã có WireGuard do ứng dụng tạo. Dùng dự án đã lưu để kết nối, hoặc gỡ interface wg-st-* trong WinBox rồi làm lại.".into());
    }
    let port = options.port.to_string();
    if interfaces
        .iter()
        .any(|row| field(row, "listen-port") == port)
    {
        return Err("Cổng UDP này đã được WireGuard khác dùng.".into());
    }
    let addresses = api.call(&["/ip/address/print", "=.proplist=address,interface"])?;
    let tunnel = cidr_range(Ipv4Addr::new(a, b, c, d - 1), 30);
    if addresses.iter().any(|row| {
        parse_cidr(field(row, "address"))
            .map(|(ip, prefix)| cidr_range(ip, prefix))
            .is_some_and(|(low, high)| low <= tunnel.1 && tunnel.0 <= high)
    }) {
        return Err("Dải đường hầm trùng một địa chỉ đang có trên router.".into());
    }
    let before = api
        .call(&[
            "/ip/firewall/filter/print",
            "=.proplist=.id,chain,action,dynamic",
        ])?
        .iter()
        .find(|row| {
            field(row, "chain") == "input"
                && field(row, "action") == "drop"
                && !yes(field(row, "dynamic"))
        })
        .map(|row| field(row, ".id").to_string())
        .ok_or("Router chưa có firewall của ứng dụng, không mở thêm dịch vụ.")?;
    let api_ssl = api
        .call(&[
            "/ip/service/print",
            "=.proplist=.id,address,available-from,disabled,dynamic",
            "?name=api-ssl",
        ])?
        .iter()
        .find(|row| !yes(field(row, "dynamic")) && !yes(field(row, "disabled")))
        .map(|row| {
            let (name, sources) = service_sources(row);
            ApiSsl {
                id: field(row, ".id").to_string(),
                field: name,
                address: sources.to_string(),
            }
        })
        .ok_or("Không đọc được dịch vụ api-ssl.")?;

    // Giá trị ddns-enabled cũ, để trả lại nếu phần sau lỗi.
    let mut previous_ddns = None;
    let result = (|| -> Result<VpnResult> {
        let manual = options.endpoint.trim();
        let mut cloud;
        let endpoint = if manual.is_empty() {
            let current = cloud_row(&mut api)
                .map(|row| field(&row, "ddns-enabled").to_string())
                .unwrap_or_default();
            if !yes(&current) {
                previous_ddns = Some(current).filter(|value| !value.is_empty());
                api.call(&["/ip/cloud/set", "=ddns-enabled=yes"])?;
            }
            let mut tries = 0;
            loop {
                cloud = cloud_row(&mut api);
                let name = cloud.as_ref().map_or("", |row| field(row, "dns-name"));
                let ready = cloud
                    .as_ref()
                    .is_some_and(|row| !field(row, "public-address").is_empty());
                tries += 1;
                if !name.is_empty() && (ready || tries >= CLOUD_TRIES) {
                    break name.to_string();
                }
                if tries >= CLOUD_TRIES {
                    return Err("MikroTik Cloud chưa cấp tên DNS (CHR/x86 không có). Nhập IP công cộng hoặc tên DNS vào ô endpoint.".into());
                }
                std::thread::sleep(poll);
            }
        } else {
            cloud = cloud_row(&mut api);
            manual.to_string()
        };
        let wans = wan_members(&mut api)?;
        let warnings: Vec<String> = nat_warning(cloud.as_ref(), &addresses, &wans)
            .into_iter()
            .collect();

        let plan = project_vpn::managed(
            &endpoint,
            options.port,
            options.router_ip,
            lan,
            ca_pem.to_string(),
        )?;
        // Lưu khóa trước khi đổi router: không để router có peer mà máy tính mất khóa.
        store(&plan)?;
        let label = format!("studio-{}", plan.profile.id);
        let done = add_items(&mut api, &plan, &before, &api_ssl).and_then(|_| {
            // Phiên mới chứng tỏ đường quản trị LAN vẫn thông.
            let mut fresh = connect()?;
            require_internet(&mut fresh, gateway).map(|_| ())
        });
        if let Err(error) = done {
            // Luôn dùng phiên mới: phiên cũ có thể đã hỏng.
            let mut attempt = || connect().and_then(|mut fresh| undo(&mut fresh, &api_ssl, &label));
            // Không mở được phiên mới thì phiên cũ (nếu còn tốt) là phương án cuối.
            let removed = attempt()
                .or_else(|_| attempt())
                .or_else(|_| undo(&mut api, &api_ssl, &label));
            let note = if removed.is_ok() {
                "Đã gỡ các mục vừa thêm.".to_string()
            } else {
                format!("CHƯA gỡ hết: xóa các mục có comment {label} trong WinBox và kiểm tra địa chỉ của api-ssl.")
            };
            return Err(format!("Lỗi khi cấu hình WireGuard: {error} {note}"));
        }
        Ok(VpnResult {
            profile: plan.profile,
            warnings,
        })
    })();
    match (result, previous_ddns) {
        (Err(error), Some(previous)) => {
            let restored = connect()
                .and_then(|mut fresh| restore_ddns(&mut fresh, &previous))
                .or_else(|_| restore_ddns(&mut api, &previous));
            Err(if restored.is_ok() {
                error
            } else {
                format!("{error} CHƯA tắt lại được DDNS: kiểm tra IP > Cloud.")
            })
        }
        (result, _) => result,
    }
}

/// `store` lưu tệp đường hầm trên máy tính (DPAPI) trước khi router bị thay đổi.
pub fn wireguard(
    auth: &Auth,
    options: &VpnOptions,
    store: &mut dyn FnMut(&Managed) -> Result<()>,
) -> Result<VpnResult> {
    wireguard_with(
        &mut || open_api(auth),
        &auth.gateway,
        &auth.ca_pem,
        options,
        store,
        CLOUD_POLL,
    )
}

#[cfg(test)]
#[path = "setup_vpn_tests.rs"]
mod tests;
