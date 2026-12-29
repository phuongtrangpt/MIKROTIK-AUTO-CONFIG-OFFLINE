//! Bước 1: bridge-LAN, IP gateway, DHCP, chứng chỉ và `api-ssl` trên router trống.
//!
//! Đây là **nguồn sự thật duy nhất** cho lệnh của Bước 1. Không đặt trong `core.js` vì
//! backend phải tự kiểm tra đầu vào và điều kiện an toàn trước khi đổi router: giao diện
//! chỉ gửi giá trị đã nhập, không bao giờ gửi script.
//!
//! Script chạy nền bằng `:execute` (không dùng Scheduler), cổng được đưa vào bridge sau
//! cùng và cổng đang kết nối đi cuối, nên phiên MAC-Telnet chỉ có thể đứt khi mọi phần
//! khác đã xong. Tiến trình được đánh dấu bằng `comment` của bridge.

use crate::{
    mactelnet::{quote, Console, Result},
    precheck::{precheck, tagged, tagged_with, Leftover},
};
use serde::{Deserialize, Serialize};
use std::{net::Ipv4Addr, time::Duration};

pub const BRIDGE: &str = "bridge-LAN";
pub const CA_NAME: &str = "studio-lan-ca";
pub const SERVER_NAME: &str = "studio-lan-server";

const MARK_RUNNING: &str = "studio-lan:running";
const MARK_DONE: &str = "studio-lan:done";
const MARK_ERROR: &str = "studio-lan:error";
const TIMEOUT: Duration = Duration::from_secs(20);
/// Giờ Việt Nam (UTC+7, không đổi theo mùa), khớp `time-zone-name` đặt cho router.
const VIETNAM_OFFSET: u64 = 7 * 3600;
/// 2024-01-01 UTC: giờ máy tính nhỏ hơn mốc này chắc chắn là sai.
const EARLIEST_CLOCK: u64 = 1_704_067_200;
const CHUNK: usize = 160;
/// Khai lại biến toàn cục ở mỗi dòng terminal dùng tới nó.
const DECLARE: &str = ":global studioLan; ";

/// Giá trị người dùng nhập ở giao diện.
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LanRequest {
    /// Dạng `192.168.10.1/24`.
    pub gateway: String,
    pub pool_start: String,
    pub pool_end: String,
    pub lease: String,
    /// Cổng đưa vào `bridge-LAN`.
    pub ports: Vec<String>,
    /// Cổng WAN của dự án, không bao giờ vào bridge.
    pub wan_ports: Vec<String>,
}

/// Địa chỉ IPv4 đang có trên một card khác của máy tính.
#[derive(Clone, Debug)]
pub struct HostNetwork {
    pub name: String,
    pub address: Ipv4Addr,
    pub prefix: u8,
}

/// Cấu hình đã kiểm tra xong.
#[derive(Debug, PartialEq)]
pub struct LanPlan {
    pub gateway: Ipv4Addr,
    pub prefix: u8,
    pub pool_start: Ipv4Addr,
    pub pool_end: Ipv4Addr,
    pub lease: &'static str,
    /// Cổng đang kết nối đứng cuối.
    pub ports: Vec<String>,
}

fn mask(prefix: u8) -> u32 {
    u32::MAX.checked_shl(32 - u32::from(prefix)).unwrap_or(0)
}

/// Địa chỉ đầu mạng và địa chỉ broadcast.
fn bounds(address: Ipv4Addr, prefix: u8) -> (u32, u32) {
    let mask = mask(prefix);
    let network = u32::from(address) & mask;
    (network, network | !mask)
}

pub fn in_subnet(address: Ipv4Addr, gateway: Ipv4Addr, prefix: u8) -> bool {
    let (network, broadcast) = bounds(gateway, prefix);
    (network..=broadcast).contains(&u32::from(address))
}

impl LanPlan {
    pub fn network(&self) -> String {
        let (network, _) = bounds(self.gateway, self.prefix);
        format!("{}/{}", Ipv4Addr::from(network), self.prefix)
    }
}

fn valid_port(name: &str) -> bool {
    name.len() <= 31
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
}

fn parse_gateway(text: &str) -> Option<(Ipv4Addr, u8)> {
    let (address, prefix) = text.trim().split_once('/')?;
    if prefix.is_empty() || !prefix.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some((address.parse().ok()?, prefix.parse().ok()?))
}

/// Kiểm tra toàn bộ đầu vào. Trả về mọi lỗi tìm thấy; còn lỗi thì không sinh lệnh.
pub fn plan(
    request: &LanRequest,
    router_ports: &[String],
    connected_port: &str,
    host: &[HostNetwork],
) -> std::result::Result<LanPlan, Vec<String>> {
    let mut errors = Vec::new();

    let gateway = parse_gateway(&request.gateway).filter(|&(address, prefix)| {
        if !(16..=30).contains(&prefix) || !address.is_private() {
            return false;
        }
        let (network, broadcast) = bounds(address, prefix);
        let value = u32::from(address);
        value != network && value != broadcast
    });
    if gateway.is_none() {
        errors.push(
            "IP gateway phải là địa chỉ host riêng (10.x, 172.16–31.x, 192.168.x), dạng 192.168.10.1/24 với mặt nạ từ /16 đến /30."
                .to_string(),
        );
    }

    let start: Option<Ipv4Addr> = request.pool_start.trim().parse().ok();
    let end: Option<Ipv4Addr> = request.pool_end.trim().parse().ok();
    if start.is_none() || end.is_none() {
        errors.push("Dải DHCP phải gồm địa chỉ đầu và địa chỉ cuối dạng IPv4.".to_string());
    }
    if let (Some((address, prefix)), Some(start), Some(end)) = (gateway, start, end) {
        let (network, broadcast) = bounds(address, prefix);
        let (first, last) = (u32::from(start), u32::from(end));
        if first > last {
            errors.push("Dải DHCP: địa chỉ đầu phải nhỏ hơn hoặc bằng địa chỉ cuối.".to_string());
        } else if first <= network || last >= broadcast {
            errors.push(
                "Dải DHCP phải nằm trong cùng subnet với gateway, không chứa địa chỉ mạng và broadcast."
                    .to_string(),
            );
        } else if (first..=last).contains(&u32::from(address)) {
            errors.push("Dải DHCP không được chứa địa chỉ gateway.".to_string());
        }
    }

    let lease = ["1h", "12h", "1d", "3d", "7d"]
        .into_iter()
        .find(|lease| *lease == request.lease);
    if lease.is_none() {
        errors.push("Thời gian thuê DHCP không hợp lệ.".to_string());
    }

    // Cổng WAN cũng phải có thật trên router: giá trị rác sẽ vô hiệu hóa việc loại
    // cổng WAN, khiến ether1/ether2 lọt vào bridge.
    if request.wan_ports.is_empty()
        || !request
            .wan_ports
            .iter()
            .all(|port| valid_port(port) && router_ports.contains(port))
    {
        errors
            .push("Dự án phải khai báo cổng WAN hợp lệ, đúng tên cổng có trên router.".to_string());
    }
    // Hai WAN trùng cổng thì cổng WAN thật còn lại sẽ lọt vào bridge.
    if (1..request.wan_ports.len()).any(|i| request.wan_ports[..i].contains(&request.wan_ports[i]))
    {
        errors.push("Các WAN của dự án đang trùng cổng.".to_string());
    }
    let mut ports: Vec<String> = Vec::new();
    for port in &request.ports {
        if !valid_port(port) || !router_ports.contains(port) {
            // Không lặp lại chuỗi lạ ra giao diện.
            errors.push("Có cổng LAN không tồn tại trên router.".to_string());
        } else if request.wan_ports.contains(port) {
            errors.push(format!(
                "Cổng {port} là cổng WAN của dự án, không được đưa vào {BRIDGE}."
            ));
        } else if ports.contains(port) {
            errors.push(format!("Cổng {port} bị chọn hai lần."));
        } else {
            ports.push(port.clone());
        }
    }
    if ports.is_empty() {
        errors.push("Chọn ít nhất một cổng LAN.".to_string());
    }
    match ports.iter().position(|port| port == connected_port) {
        Some(index) => {
            let connected = ports.remove(index);
            ports.push(connected);
        }
        None => errors.push(
            "Máy tính đang cắm vào cổng không nằm trong danh sách LAN. Hãy chọn thêm cổng đó hoặc cắm sang một cổng LAN."
                .to_string(),
        ),
    }

    if let Some((address, prefix)) = gateway {
        let (network, broadcast) = bounds(address, prefix);
        for other in host {
            if other.address.is_link_local() || other.address.is_loopback() {
                continue;
            }
            let (low, high) = bounds(other.address, other.prefix.min(32));
            if low <= broadcast && network <= high {
                errors.push(format!(
                    "Dải LAN trùng với card “{}” của máy tính ({}/{}). Hãy chọn dải khác.",
                    other.name, other.address, other.prefix
                ));
            }
        }
    }

    match (errors.is_empty(), gateway, start, end, lease) {
        (true, Some((gateway, prefix)), Some(pool_start), Some(pool_end), Some(lease)) => {
            Ok(LanPlan {
                gateway,
                prefix,
                pool_start,
                pool_end,
                lease,
                ports,
            })
        }
        _ => Err(errors),
    }
}

/// Ngày và giờ Việt Nam theo dạng RouterOS 7 (`2026-12-22`, `20:15:00`).
fn router_clock(unix: u64) -> (String, String) {
    let local = unix + VIETNAM_OFFSET;
    let (days, seconds) = (local / 86_400, local % 86_400);
    // Thuật toán đổi số ngày kể từ 1970-01-01 sang lịch Gregory (H. Hinnant).
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    (
        format!("{year:04}-{month:02}-{day:02}"),
        format!(
            "{:02}:{:02}:{:02}",
            seconds / 3600,
            seconds % 3600 / 60,
            seconds % 60
        ),
    )
}

/// Script RouterOS của Bước 1. `mac` là MAC cổng đang kết nối, gán cố định cho bridge
/// để sau khi đổi cổng vẫn vào lại được bằng MAC-Telnet với cùng địa chỉ.
pub fn script(plan: &LanPlan, mac: [u8; 6], unix: u64) -> String {
    let (date, time) = router_clock(unix);
    let mac = crate::mndp::format_mac(&mac);
    let gateway = plan.gateway;
    let network = plan.network();
    let suffix = mac.replace(':', "").to_ascii_lowercase();
    let mark = |value: &str| {
        format!("/interface bridge set [find where name={BRIDGE}] comment=\"{value}\"")
    };

    let mut lines = vec![
        ":delay 3s".to_string(),
        ":do {".to_string(),
        // RB951 không có pin đồng hồ: đặt giờ theo máy tính trước khi ký chứng chỉ.
        "/system clock set time-zone-autodetect=no time-zone-name=Asia/Ho_Chi_Minh".to_string(),
        format!("/system clock set date={date} time={time}"),
        format!("/interface bridge add name={BRIDGE} protocol-mode=rstp vlan-filtering=no auto-mac=no admin-mac={mac} comment=\"{MARK_RUNNING}\""),
        format!("/ip address add address={gateway}/{} interface={BRIDGE} comment=\"LAN gateway\"", plan.prefix),
        format!("/ip pool add name=pool-LAN ranges={}-{}", plan.pool_start, plan.pool_end),
        format!("/ip dhcp-server add name=dhcp-LAN interface={BRIDGE} address-pool=pool-LAN lease-time={} disabled=no", plan.lease),
        format!("/ip dhcp-server network add address={network} gateway={gateway} dns-server={gateway}"),
        format!("/certificate add name={CA_NAME} common-name={CA_NAME}-{suffix} key-size=prime256v1 days-valid=3650 key-usage=key-cert-sign,crl-sign"),
        format!("/certificate sign {CA_NAME}"),
        format!("/certificate add name={SERVER_NAME} common-name={gateway} subject-alt-name=IP:{gateway} key-size=prime256v1 days-valid=3650 key-usage=digital-signature,tls-server"),
        format!("/certificate sign {SERVER_NAME} ca={CA_NAME}"),
        // Chỉ nhận api-ssl từ subnet LAN mới, không mở ra WAN.
        // /ip service có thể có thêm mục dynamic (phiên đang mở) trùng tên api-ssl. Không
        // lọc bằng thuộc tính `dynamic` vì bản RouterOS cũ không có; thử từng mục, mục
        // không sửa được thì bỏ qua. Kết quả được `status` đọc lại để xác nhận.
        format!(":foreach i in=[/ip service find where name=api-ssl] do={{ :do {{ /ip service set $i certificate={SERVER_NAME} address={network} disabled=no }} on-error={{}} }}"),
    ];
    lines.extend(
        plan.ports
            .iter()
            .map(|port| format!("/interface bridge port add bridge={BRIDGE} interface={port}")),
    );
    lines.push(mark(MARK_DONE));
    lines.push(format!("}} on-error={{ {} }}", mark(MARK_ERROR)));
    lines.join("\n")
}

/// Các phần của Bước 1, theo đúng thứ tự trong script.
const PARTS: [&str; 6] = [
    "tạo bridge-LAN",
    "đặt IP gateway",
    "cài DHCP Server",
    "tạo chứng chỉ",
    "bật api-ssl",
    "đưa cổng LAN vào bridge",
];

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    /// Chưa có gì của Bước 1.
    NotStarted,
    Running,
    Failed,
    Done,
    /// Router có bridge-LAN hoặc chứng chỉ không do Bước 1 đánh dấu.
    Foreign,
}

/// Trạng thái đọc được từ router.
#[derive(Debug, Default, Clone, Copy)]
pub struct Observed {
    bridge: u32,
    done: u32,
    error: u32,
    running: u32,
    ports: u32,
    address: u32,
    pool: u32,
    dhcp: u32,
    dhcp_network: u32,
    ca: u32,
    server: u32,
    api_ssl: u32,
    certificates: u32,
}

const OBSERVE: [&str; 12] = [
    "[:len [/interface bridge find where name=bridge-LAN]]",
    "[:len [/interface bridge find where name=bridge-LAN and comment=\"studio-lan:done\"]]",
    "[:len [/interface bridge find where name=bridge-LAN and comment=\"studio-lan:error\"]]",
    "[:len [/interface bridge find where name=bridge-LAN and comment=\"studio-lan:running\"]]",
    "[:len [/interface bridge port find where bridge=bridge-LAN]]",
    "[:len [/ip address find where interface=bridge-LAN]]",
    "[:len [/ip pool find where name=pool-LAN]]",
    "[:len [/ip dhcp-server find where name=dhcp-LAN]]",
    "[:len [/ip dhcp-server network find]]",
    "[:len [/certificate find where name=studio-lan-ca and private-key=yes]]",
    "[:len [/certificate find where name=studio-lan-server and private-key=yes]]",
    "[:len [/certificate find where name=studio-lan-ca or name=studio-lan-server]]",
];

/// Một dòng `A1|chứng chỉ|disabled` cho mỗi mục tên api-ssl (kể cả mục dynamic).
const API_SSL: &str = ":foreach i in=[/ip service find where name=api-ssl] do={ :do { :put (\"A\" . \"1|\" . [:tostr [/ip service get $i certificate]] . \"|\" . [/ip service get $i disabled]) } on-error={} }";

/// Đạt khi có một mục api-ssl dùng đúng chứng chỉ và đang bật. `None` nếu không đọc được.
fn parse_api_ssl(output: &str) -> Option<bool> {
    let mut ready = None;
    for line in output.lines() {
        let Some(entry) = line.trim().strip_prefix("A1|") else {
            continue;
        };
        let (certificate, disabled) = entry.split_once('|')?;
        let matches = certificate == SERVER_NAME && matches!(disabled, "false" | "no");
        ready = Some(ready.unwrap_or(false) || matches);
    }
    ready
}

fn parse_observed(counts: &str, api_ssl: bool) -> Option<Observed> {
    let values: Vec<u32> = counts
        .split('|')
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    let [bridge, done, error, running, ports, address, pool, dhcp, dhcp_network, ca, server, certificates] =
        <[u32; 12]>::try_from(values).ok()?;
    Some(Observed {
        bridge,
        done,
        error,
        running,
        ports,
        address,
        pool,
        dhcp,
        dhcp_network,
        ca,
        server,
        certificates,
        api_ssl: u32::from(api_ssl),
    })
}

/// Giai đoạn hiện tại và phần đang làm dở (phần đầu tiên chưa có trên router).
pub fn classify(seen: &Observed) -> (Phase, Option<&'static str>) {
    let have = [
        seen.bridge > 0,
        seen.address > 0,
        seen.pool > 0 && seen.dhcp > 0 && seen.dhcp_network > 0,
        seen.ca > 0 && seen.server > 0,
        seen.api_ssl > 0,
        seen.ports > 0 && seen.done > 0,
    ];
    let missing = have.iter().position(|ready| !ready).map(|i| PARTS[i]);
    let marked = seen.done + seen.error + seen.running > 0;
    if !marked {
        let phase = if seen.bridge > 0 || seen.certificates > 0 {
            Phase::Foreign
        } else {
            Phase::NotStarted
        };
        return (phase, None);
    }
    match missing {
        None => (Phase::Done, None),
        Some(part) if seen.error > 0 || seen.done > 0 => (Phase::Failed, Some(part)),
        Some(part) => (Phase::Running, Some(part)),
    }
}

/// Lý do từ chối cài đặt. Chỉ ghép nhãn do ứng dụng định nghĩa và số đếm, không chép
/// chuỗi nào đọc từ router. `None` nghĩa là router đang trống.
fn leftovers_refusal(leftovers: &[Leftover]) -> Option<String> {
    let found: Vec<String> = leftovers
        .iter()
        .map(|item| format!("{}: {}", item.label, item.count))
        .collect();
    (!found.is_empty()).then(|| not_empty(&found.join(", ")))
}

fn phase_refusal(phase: Phase) -> Option<String> {
    let reason = match phase {
        Phase::NotStarted => return None,
        Phase::Running => "Bước 1 đang chạy dở",
        Phase::Failed => "Bước 1 lần trước bị lỗi",
        Phase::Done => "Bước 1 đã hoàn tất",
        Phase::Foreign => "có bridge-LAN hoặc chứng chỉ không do ứng dụng đánh dấu",
    };
    Some(not_empty(reason))
}

fn not_empty(reason: &str) -> String {
    format!("Router không còn trống ({reason}). Reset No Default Configuration rồi kiểm tra lại.")
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Status {
    pub phase: Phase,
    pub part: Option<&'static str>,
    /// Gateway đọc từ router, dạng `192.168.10.1/24`.
    pub gateway: Option<String>,
}

fn observe<C: Console>(console: &mut C) -> Result<Observed> {
    let unreadable = || "Router trả lời không đúng dạng khi đọc trạng thái.".to_string();
    // Hỏi từng nhóm nhỏ để mỗi dòng lệnh trên terminal không quá dài.
    let mut groups = Vec::new();
    for group in OBSERVE.chunks(3) {
        groups.push(tagged(console, &group.join(" . \"|\" . "))?.ok_or_else(unreadable)?);
    }
    let counts = groups.join("|");
    let api_ssl = parse_api_ssl(&console.command(API_SSL, TIMEOUT)?).ok_or_else(unreadable)?;
    parse_observed(&counts, api_ssl).ok_or_else(unreadable)
}

pub fn status<C: Console>(console: &mut C) -> Result<Status> {
    let seen = observe(console)?;
    let (phase, part) = classify(&seen);
    let gateway = if seen.address > 0 && seen.bridge > 0 {
        tagged(
            console,
            "[/ip address get [:pick [/ip address find where interface=bridge-LAN] 0] address]",
        )?
        .filter(|text| parse_gateway(text).is_some())
    } else {
        None
    };
    Ok(Status {
        phase,
        part,
        gateway,
    })
}

/// Địa chỉ và mặt nạ từ chuỗi `Status::gateway`.
pub fn gateway_of(status: &Status) -> Option<(Ipv4Addr, u8)> {
    status
        .gateway
        .as_deref()
        .and_then(parse_gateway)
        .filter(|(_, prefix)| *prefix <= 32)
}

/// Kiểm tra mọi điều kiện an toàn ngay trên router, rồi giao script cho `:execute`.
///
/// `connected_port` phải do backend đọc từ MNDP, `host` từ Windows.
pub fn apply<C: Console>(
    console: &mut C,
    request: &LanRequest,
    connected_port: &str,
    host: &[HostNetwork],
    mac: [u8; 6],
    unix: u64,
) -> Result<()> {
    if unix < EARLIEST_CLOCK {
        return Err("Đồng hồ máy tính đang sai. Chỉnh giờ Windows rồi thử lại.".into());
    }
    let report = precheck(console)?;
    if !report.version_ok {
        return Err("Cần RouterOS từ 7.17. Hãy nâng cấp router trước.".into());
    }
    if let Some(refusal) = leftovers_refusal(&report.leftovers) {
        return Err(refusal);
    }
    if let Some(refusal) = phase_refusal(classify(&observe(console)?).0) {
        return Err(refusal);
    }
    // Chứng chỉ và cấu hình mới đều ghi vào flash: router gần đầy thì dừng trước khi đổi.
    if let (Some(flash), Some(memory)) = (report.hardware.free_flash, report.hardware.free_memory) {
        crate::hardware::require_space(flash, memory, 0)?;
    }
    let plan = plan(request, &report.ports, connected_port, host).map_err(|e| e.join(" "))?;
    let text = script(&plan, mac, unix);
    upload(console, &text)?;
    // Phiên có thể đứt ngay sau lệnh này; kết quả thật được đọc lại bằng `status`.
    let _ = console.command(&format!("{DECLARE}:execute script=$studioLan"), TIMEOUT);
    Ok(())
}

/// Nạp script vào biến toàn cục bằng nhiều dòng ngắn, rồi đối chiếu độ dài và cú pháp
/// trước khi chạy để không bao giờ thực thi một script bị cắt cụt.
fn upload<C: Console>(console: &mut C, script: &str) -> Result<()> {
    let broken =
        || "Không chuyển được script sang router, chưa có gì thay đổi. Hãy thử lại.".to_string();
    if !script.is_ascii() {
        return Err(broken());
    }
    console.command(":global studioLan \"\"", TIMEOUT)?;
    for chunk in script.as_bytes().chunks(CHUNK) {
        let chunk = std::str::from_utf8(chunk).map_err(|_| broken())?;
        console.command(
            &format!("{DECLARE}:set studioLan ($studioLan . {})", quote(chunk)),
            TIMEOUT,
        )?;
    }
    let length = tagged_with(console, DECLARE, "[:len $studioLan]")?;
    if length.and_then(|text| text.parse::<usize>().ok()) != Some(script.len()) {
        return Err(broken());
    }
    // `:parse` chỉ biên dịch, không chạy; lỗi cú pháp thì không có dòng đánh dấu.
    if tagged_with(console, DECLARE, "[:typeof [:parse $studioLan]]")?.is_none() {
        return Err("Router không hiểu script Bước 1, chưa có gì thay đổi.".into());
    }
    Ok(())
}

fn extract_pem(output: &str) -> Option<String> {
    const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
    const END: &str = "-----END CERTIFICATE-----";
    let mut lines = output
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != BEGIN);
    lines.next()?;
    let mut pem = format!("{BEGIN}\n");
    for line in lines {
        if line == END {
            pem.push_str(END);
            pem.push('\n');
            return Some(pem);
        }
        let base64 = !line.is_empty()
            && line
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"+/=".contains(&byte));
        if !base64 || pem.len() > 8192 {
            return None;
        }
        pem.push_str(line);
        pem.push('\n');
    }
    None
}

/// Đọc chứng chỉ CA công khai. Không xuất khóa riêng; tệp tạm bị xóa ngay.
pub fn read_ca<C: Console>(console: &mut C) -> Result<String> {
    console.command(
        &format!("/certificate export-certificate {CA_NAME} type=pem file-name={CA_NAME}"),
        TIMEOUT,
    )?;
    let output = console.command(
        &format!(":delay 1s; :put [/file get {CA_NAME}.crt contents]"),
        TIMEOUT,
    );
    let removed = console.command(
        &format!("/file remove [find where name=\"{CA_NAME}.crt\"]"),
        TIMEOUT,
    );
    let pem = extract_pem(&output?)
        .ok_or_else(|| "Không đọc được chứng chỉ CA của router.".to_string())?;
    removed?;
    Ok(pem)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAC: [u8; 6] = [0x48, 0xa9, 0x8a, 1, 2, 3];
    const NOW: u64 = 1_798_000_000;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    fn ethernet() -> Vec<String> {
        names(&["ether1", "ether2", "ether3", "ether4", "ether5"])
    }

    fn request() -> LanRequest {
        LanRequest {
            gateway: "192.168.10.1/24".into(),
            pool_start: "192.168.10.100".into(),
            pool_end: "192.168.10.200".into(),
            lease: "1d".into(),
            ports: names(&["ether3", "ether4", "ether5"]),
            wan_ports: names(&["ether1", "ether2"]),
        }
    }

    fn errors(change: impl FnOnce(&mut LanRequest)) -> String {
        let mut value = request();
        change(&mut value);
        plan(&value, &ethernet(), "ether3", &[])
            .unwrap_err()
            .join(" ")
    }

    #[test]
    fn puts_the_connected_port_last() {
        let plan = plan(&request(), &ethernet(), "ether3", &[]).unwrap();
        assert_eq!(plan.ports, names(&["ether4", "ether5", "ether3"]));
        assert_eq!(plan.network(), "192.168.10.0/24");
    }

    #[test]
    fn rejects_bad_addresses_and_pools() {
        for gateway in [
            "8.8.8.1/24",
            "169.254.99.1/24",
            "192.168.10.0/24",
            "192.168.10.255/24",
            "192.168.10.1",
            "192.168.10.1/8",
            "192.168.10.1/31",
            "192.168.10.1/+24",
            "172.32.0.1/24",
        ] {
            assert!(
                errors(|r| r.gateway = gateway.into()).contains("IP gateway"),
                "{gateway}"
            );
        }
        assert!(errors(|r| r.pool_end = "192.168.11.5".into()).contains("cùng subnet"));
        assert!(errors(|r| r.pool_start = "192.168.10.0".into()).contains("cùng subnet"));
        assert!(errors(|r| r.pool_end = "192.168.10.255".into()).contains("cùng subnet"));
        assert!(errors(|r| r.pool_start = "192.168.10.1".into()).contains("chứa địa chỉ gateway"));
        assert!(errors(|r| r.pool_start = "192.168.10.201".into()).contains("nhỏ hơn"));
        assert!(errors(|r| r.pool_start = "x; /system reset".into()).contains("IPv4"));
        assert!(errors(|r| r.lease = "1d\n/user remove admin".into()).contains("thuê DHCP"));
    }

    #[test]
    fn never_bridges_wan_or_unknown_ports() {
        assert!(errors(|r| r.ports.push("ether1".into())).contains("cổng WAN"));
        assert!(errors(|r| r.ports.push("ether9".into())).contains("không tồn tại"));
        assert!(errors(|r| r.ports.push("ether3".into())).contains("hai lần"));
        assert!(errors(|r| r.wan_ports.push("ether1".into())).contains("trùng cổng"));
        assert!(errors(|r| r.wan_ports.clear()).contains("cổng WAN hợp lệ"));
        // Cổng WAN rác không được làm ether1/ether2 lọt vào bridge.
        let junk = errors(|r| {
            r.wan_ports = names(&["khongco1", "khongco2"]);
            r.ports = names(&["ether1", "ether2", "ether3"]);
        });
        assert!(junk.contains("cổng WAN hợp lệ"));
        assert!(errors(|r| r.wan_ports.push("ether9".into())).contains("cổng WAN hợp lệ"));
        assert!(errors(|r| r.ports = names(&["ether4"])).contains("đang cắm"));
        let injected = errors(|r| r.ports.push("ether4; /system reset".into()));
        assert!(!injected.contains("reset"));
    }

    #[test]
    fn rejects_subnets_used_by_other_adapters() {
        let host = |address: &str, prefix| HostNetwork {
            name: "Wi-Fi".into(),
            address: address.parse().unwrap(),
            prefix,
        };
        let check = |network| plan(&request(), &ethernet(), "ether3", &[network]);
        assert!(check(host("192.168.10.55", 24)).unwrap_err()[0].contains("Wi-Fi"));
        // Card có subnet rộng hơn bao trùm dải mới.
        assert!(check(host("192.168.0.9", 16)).is_err());
        assert!(check(host("192.168.11.9", 24)).is_ok());
        assert!(check(host("169.254.3.4", 16)).is_ok());
    }

    #[test]
    fn converts_computer_time_to_vietnam_time() {
        assert_eq!(router_clock(0), ("1970-01-01".into(), "07:00:00".into()));
        // 2024-02-28 18:00:05 UTC là 01:00:05 ngày nhuận tại Việt Nam.
        assert_eq!(
            router_clock(1_709_143_205),
            ("2024-02-29".into(), "01:00:05".into())
        );
        assert_eq!(
            router_clock(1_798_736_399),
            ("2026-12-31".into(), "23:59:59".into())
        );
    }

    #[test]
    fn script_sets_clock_first_and_ports_last() {
        let plan = plan(&request(), &ethernet(), "ether3", &[]).unwrap();
        let text = script(&plan, MAC, NOW);
        let at = |needle: &str| {
            text.find(needle)
                .unwrap_or_else(|| panic!("thiếu {needle}"))
        };
        let order = [
            "/system clock set date=",
            "/interface bridge add name=bridge-LAN",
            "/ip address add address=192.168.10.1/24",
            "/ip pool add name=pool-LAN ranges=192.168.10.100-192.168.10.200",
            "/ip dhcp-server add",
            "/ip dhcp-server network add address=192.168.10.0/24 gateway=192.168.10.1",
            "/certificate sign studio-lan-ca",
            "subject-alt-name=IP:192.168.10.1",
            "/certificate sign studio-lan-server ca=studio-lan-ca",
            "find where name=api-ssl] do={ :do { /ip service set $i certificate=studio-lan-server address=192.168.10.0/24",
            "interface=ether4",
            "interface=ether5",
            "/interface bridge port add bridge=bridge-LAN interface=ether3",
            "comment=\"studio-lan:done\"",
            "on-error={ /interface bridge",
        ];
        for pair in order.windows(2) {
            assert!(at(pair[0]) < at(pair[1]), "{pair:?}");
        }
        assert!(text.contains("admin-mac=48:A9:8A:01:02:03"));
        // Cổng bridge mặc định hw=yes: không được tắt Hardware Offload.
        assert!(!text.contains("hw=no"));
        for forbidden in [
            "ether1",
            "ether2",
            "scheduler",
            "169.254",
            "winbox",
            "firewall",
            "export-passphrase",
        ] {
            assert!(!text.contains(forbidden), "{forbidden}");
        }
    }

    fn seen(counts: &str, api_ssl: &str) -> (Phase, Option<&'static str>) {
        let ready = parse_api_ssl(&format!("A1|{api_ssl}")).unwrap();
        classify(&parse_observed(counts, ready).unwrap())
    }

    #[test]
    fn classifies_router_state() {
        let empty = "0|0|0|0|0|0|0|0|0|0|0|0";
        assert_eq!(seen(empty, "|false"), (Phase::NotStarted, None));
        assert_eq!(
            seen("1|0|0|1|0|1|0|0|0|0|0|0", "|false"),
            (Phase::Running, Some("cài DHCP Server"))
        );
        assert_eq!(
            seen("1|0|1|0|0|1|1|1|1|0|0|1", "|false"),
            (Phase::Failed, Some("tạo chứng chỉ"))
        );
        assert_eq!(
            seen("1|0|0|1|0|1|1|1|1|1|1|2", "studio-lan-server|false"),
            (Phase::Running, Some("đưa cổng LAN vào bridge"))
        );
        assert_eq!(
            seen("1|1|0|0|3|1|1|1|1|1|1|2", "studio-lan-server|false"),
            (Phase::Done, None)
        );
        assert_eq!(
            seen("1|1|0|0|3|1|1|1|1|1|1|2", "studio-lan-server|true"),
            (Phase::Failed, Some("bật api-ssl"))
        );
        // bridge-LAN tạo tay (không có dấu) không được coi là việc của app.
        assert_eq!(seen("1|0|0|0|1|0|0|0|0|0|0|0", "|false").0, Phase::Foreign);
        assert!(parse_observed("1|2", false).is_none());
        assert!(parse_api_ssl("A1|khong-dung").is_none());
        assert!(parse_api_ssl("nhiễu").is_none());
    }

    #[test]
    fn a_dynamic_api_ssl_entry_does_not_hide_the_configured_one() {
        for output in [
            "A1|studio-lan-server|false\nA1||false",
            "A1||false\nA1|studio-lan-server|false",
        ] {
            assert_eq!(parse_api_ssl(output), Some(true), "{output}");
        }
        assert_eq!(parse_api_ssl("A1||false\nA1||false"), Some(false));
    }

    #[test]
    fn accepts_only_a_certificate_pem() {
        let output =
            "nhiễu\n-----BEGIN CERTIFICATE-----\nMIIB+a/b=\n-----END CERTIFICATE-----\nthêm";
        assert_eq!(
            extract_pem(output).unwrap(),
            "-----BEGIN CERTIFICATE-----\nMIIB+a/b=\n-----END CERTIFICATE-----\n"
        );
        assert!(extract_pem("-----BEGIN CERTIFICATE-----\nabc").is_none());
        assert!(
            extract_pem("-----BEGIN PRIVATE KEY-----\nabc\n-----END PRIVATE KEY-----").is_none()
        );
    }

    /// Router giả: trả lời đúng các câu hỏi của `apply` và ghi lại mọi lệnh.
    struct Fake {
        sent: Vec<String>,
        stored: usize,
        version: &'static str,
        leftovers: &'static str,
        state: &'static str,
        truncate: bool,
        drop_on_execute: bool,
        free_flash: u64,
        /// Lệnh chứa chuỗi này hết giờ.
        times_out: Option<&'static str>,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                sent: Vec::new(),
                stored: 0,
                version: "7.21.5 (long-term)",
                leftovers: "0|0|0|0|0|0|0|0",
                state: "0|0|0|0|0|0|0|0|0|0|0|0",
                truncate: false,
                drop_on_execute: false,
                free_flash: 7_000_000,
                times_out: None,
            }
        }

        fn executed(&self) -> bool {
            self.sent.iter().any(|line| line.contains(":execute"))
        }
    }

    impl Console for Fake {
        fn command(&mut self, line: &str, _timeout: Duration) -> Result<String> {
            self.sent.push(line.to_string());
            if self.times_out.is_some_and(|part| line.contains(part)) {
                return Err("Hết thời gian chờ router chạy lệnh.".into());
            }
            if line.contains(":execute") && self.drop_on_execute {
                return Err("Router đã đóng phiên khi đang chạy lệnh.".into());
            }
            if let Some((_, quoted)) = line.split_once(":set studioLan ($studioLan . \"") {
                // Đếm độ dài chuỗi sau khi bỏ escape, như RouterOS.
                let body = quoted.trim_end_matches("\")");
                let mut characters = body.chars();
                while let Some(character) = characters.next() {
                    if character == '\\' {
                        characters.next();
                    }
                    self.stored += 1;
                }
                if self.truncate {
                    self.stored -= 1;
                }
                return Ok(String::new());
            }
            Ok(if line.contains("board-name") {
                format!("S1|{}|RB951Ui-2HnD|MikroTik", self.version)
            } else if line.contains("/interface pppoe-client find") {
                format!("S1|{}", self.leftovers)
            } else if line.contains("device-mode") {
                "S1|home|false|false".into()
            } else if line.contains("free-hdd-space") {
                format!("S1|16777216|{}", self.free_flash)
            } else if line.contains("free-memory") {
                "S1|134217728|90000000".into()
            } else if line.contains("/interface ethernet get") {
                (1..=5).map(|n| format!("P1|ether{n}|ether{n}\n")).collect()
            } else if let Some(first) = OBSERVE.iter().position(|query| line.contains(query)) {
                let values: Vec<&str> = self.state.split('|').skip(first).take(3).collect();
                format!("S1|{}", values.join("|"))
            } else if line == API_SSL {
                "A1||false".into()
            } else if line.contains("[:len $studioLan]") {
                format!("S1|{}", self.stored)
            } else if line.contains(":parse") {
                "S1|code".into()
            } else {
                String::new()
            })
        }
    }

    fn run(fake: &mut Fake) -> Result<()> {
        apply(fake, &request(), "ether3", &[], MAC, NOW)
    }

    #[test]
    fn applies_only_after_every_check() {
        let mut fake = Fake::new();
        run(&mut fake).unwrap();
        assert!(fake.executed());
        assert!(fake.sent.iter().all(|line| line.len() < 400));
        for line in fake.sent.iter().filter(|line| line.contains("$studioLan")) {
            assert!(line.starts_with(DECLARE), "{line}");
        }
        let plan = plan(&request(), &ethernet(), "ether3", &[]).unwrap();
        assert_eq!(fake.stored, script(&plan, MAC, NOW).len());
    }

    #[test]
    fn refuses_without_touching_the_router() {
        let mut cases = [Fake::new(), Fake::new(), Fake::new(), Fake::new()];
        cases[0].version = "7.16.2 (stable)";
        cases[1].leftovers = "0|1|0|0|0|0|0|0";
        cases[2].state = "0|0|0|0|0|0|0|0|0|0|0|1";
        cases[3].truncate = true;
        for fake in &mut cases {
            assert!(run(fake).is_err());
            assert!(!fake.executed());
        }
        let mut fake = Fake::new();
        assert!(apply(&mut fake, &request(), "ether1", &[], MAC, NOW).is_err());
        assert!(!fake.executed());
        assert!(apply(&mut fake, &request(), "ether3", &[], MAC, 0).is_err());
    }

    #[test]
    fn refusal_names_what_is_left_on_the_router() {
        let mut fake = Fake::new();
        fake.leftovers = "2|0|0|0|0|1|0|0";
        let error = run(&mut fake).unwrap_err();
        assert!(error.contains("(Địa chỉ IP: 2, DHCP Client: 1)"), "{error}");
        assert!(!fake.executed());

        for (state, wanted) in [
            ("0|0|0|0|0|0|0|0|0|0|0|1", "không do ứng dụng đánh dấu"),
            ("1|0|0|1|0|0|0|0|0|0|0|0", "đang chạy dở"),
            ("1|0|1|0|0|0|0|0|0|0|0|0", "lần trước bị lỗi"),
        ] {
            let mut fake = Fake::new();
            fake.state = state;
            let error = run(&mut fake).unwrap_err();
            assert!(error.contains(wanted), "{error}");
            assert!(!fake.executed());
        }
        assert!(phase_refusal(Phase::Done).unwrap().contains("đã hoàn tất"));
        assert_eq!(phase_refusal(Phase::NotStarted), None);
    }

    #[test]
    fn refuses_a_router_with_almost_no_flash_left() {
        let mut fake = Fake::new();
        fake.free_flash = 200_000;
        assert!(run(&mut fake).unwrap_err().contains("flash"));
        assert!(!fake.executed());
    }

    #[test]
    fn a_hardware_query_that_times_out_does_not_fail_the_precheck() {
        for part in ["architecture-name", "system package", "ethernet switch"] {
            let mut fake = Fake::new();
            fake.times_out = Some(part);
            let report = precheck(&mut fake).unwrap();
            assert_eq!(report.ports.len(), 5, "{part}");
            // Đồng bộ lại một lần rồi thôi hỏi phần cứng.
            assert_eq!(fake.sent.last().map(String::as_str), Some(":put \"\""));
            run(&mut fake).unwrap();
            assert!(fake.executed());
        }
    }

    #[test]
    fn a_dropped_session_is_not_an_error() {
        let mut fake = Fake::new();
        fake.drop_on_execute = true;
        assert!(run(&mut fake).is_ok());
    }
}
