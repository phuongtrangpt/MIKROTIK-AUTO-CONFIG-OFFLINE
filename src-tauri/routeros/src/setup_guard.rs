//! Kiểm từng dòng script nhận từ giao diện trước khi đưa lên router.
//!
//! Mỗi lệnh phải khớp đúng dạng `core.js` sinh ra: đúng tên lệnh, đúng tên tham số (không
//! nhận tên viết tắt), mỗi tham số một lần, giá trị đúng kiểu. Rule filter, NAT và các
//! lệnh quản trị phải khớp nguyên dòng. Không cho bất kỳ `$` nào chưa được escape, vì
//! RouterOS thực thi `$[...]`, `$(...)` và `$biến` ngay trong chuỗi nháy kép.

use super::Part;
use crate::{Result, Row};
use std::{
    collections::{BTreeMap, BTreeSet},
    net::Ipv4Addr,
};

/// Cổng và mạng mà script đụng tới.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Touched {
    /// Cổng ethernet làm WAN.
    pub wan: BTreeSet<String>,
    /// Cổng bị rút khỏi `bridge-LAN`, đổi sang trunk/access hoặc làm PPPoE riêng.
    pub changed: BTreeSet<String>,
}

const PORT_SET: &str = "/interface bridge port set [find where interface=";
const PORT_REMOVE: &str = ":foreach autoBp in=[/interface bridge port find where interface=";

/// Lệnh Bước 3 phải khớp nguyên dòng.
const FIXED3: [&str; 21] = [
    "/system clock set time-zone-name=Asia/Ho_Chi_Minh",
    "/system ntp client set enabled=yes mode=unicast",
    "/ip service set telnet disabled=yes",
    "/ip service set ftp disabled=yes",
    "/ip service set api disabled=yes",
    "/ip service set ssh disabled=yes",
    "/ip service set ssh disabled=no",
    "/ip service set winbox disabled=no",
    "/ip service set winbox disabled=no address=0.0.0.0/0",
    "/ip service set www disabled=yes",
    "/ip service set www-ssl disabled=yes",
    "/ipv6 settings set disable-ipv6=yes",
    "/interface list add name=WAN comment=\"AUTO WAN\"",
    "/interface list add name=LAN comment=\"AUTO LAN\"",
    "/interface list add name=MGMT comment=\"AUTO Management\"",
    "/interface list member add list=LAN interface=bridge-LAN",
    "/interface list member add list=MGMT interface=bridge-LAN",
    "/tool mac-server set allowed-interface-list=none",
    "/tool mac-server mac-winbox set allowed-interface-list=MGMT",
    "/tool mac-server ping set enabled=no",
    "/ip neighbor discovery-settings set discover-interface-list=MGMT",
];

/// Lệnh của từng mô-đun khi nạp theo trang. Khớp tiền tố chỉ để khoanh vùng: dòng nào lọt
/// qua vẫn phải đúng dạng ở [`Guard::step3`] hoặc [`Guard::step4`].
const SYSTEM: [&str; 12] = [
    "/system ",
    "/ip dns set ",
    "/ip service set ",
    "/ipv6 settings set ",
    "/interface list add ",
    "/interface list member add list=LAN ",
    "/interface list member add list=MGMT ",
    "/tool mac-server ",
    "/ip neighbor ",
    "/ip firewall address-list add list=AUTO-",
    "/ip firewall filter add ",
    "/ip firewall nat add ",
];
const WAN: [&str; 10] = [
    "/routing table add ",
    "/interface vlan add ",
    "/interface pppoe-client add ",
    "/ip dhcp-client add ",
    "/interface list member add list=WAN ",
    "/ip address add ",
    "/ip route add ",
    "/ip firewall mangle add ",
    "/ip firewall address-list add list=AUTO-LOCAL ",
    "/ip firewall address-list add list=BYPASS-WAN",
];
const VLAN: [&str; 9] = [
    "/ip firewall address-list add ",
    PORT_SET,
    "/interface vlan add ",
    "/interface list member add list=LAN ",
    "/ip address add ",
    "/ip pool add ",
    "/ip dhcp-server ",
    "/interface bridge vlan add ",
    "/interface bridge set bridge-LAN ",
];
const PPP: [&str; 7] = [
    "/ip firewall address-list add ",
    PORT_REMOVE,
    "/interface bridge add ",
    "/interface bridge port add ",
    "/ip pool add name=pool-PPPoE ",
    "/ppp ",
    "/interface pppoe-server server add ",
];
const QOS: [&str; 1] = ["/queue "];

/// Bước 3 và 4 nạp gộp thì không khoanh thêm.
fn in_module(step: u8, line: &str) -> bool {
    let allowed: &[&str] = match step {
        31 => &SYSTEM,
        32 => &WAN,
        41 => &VLAN,
        42 => &PPP,
        43 => &QOS,
        _ => return true,
    };
    allowed.iter().any(|prefix| line.starts_with(prefix))
}

const NAT: &str = "/ip firewall nat add chain=srcnat out-interface-list=WAN action=masquerade comment=\"AUTO WAN NAT\"";

const WINBOX_ACCEPT: [&str; 2] = [
    "chain=input action=accept protocol=tcp dst-port=8291 comment=\"WinBox always open\"",
    "chain=input action=accept protocol=tcp dst-port=8291 comment=\"WinBox top priority\"",
];
const BLOCK_WAN: &str =
    "chain=input action=drop in-interface-list=WAN comment=\"Bootstrap block WAN management\"";
const DROP_ALL: &str = "chain=input action=drop comment=\"Drop all other input\"";
const DROP_FORWARD: &str = "chain=forward action=drop comment=\"Default deny forward\"";

/// Rule filter còn lại, không phụ thuộc dải LAN.
const FILTERS: [&str; 13] = [
    "chain=input action=accept connection-state=established,related,untracked comment=\"Bootstrap established\"",
    "chain=input action=drop connection-state=invalid comment=\"Bootstrap drop invalid\"",
    "chain=input action=accept in-interface-list=WAN protocol=udp src-port=67 dst-port=68 comment=\"Bootstrap DHCP reply\"",
    "chain=input action=accept protocol=icmp",
    "chain=input action=accept in-interface-list=LAN protocol=udp dst-port=53,67",
    "chain=input action=accept in-interface-list=LAN protocol=tcp dst-port=53",
    "chain=forward action=accept connection-state=established,related,untracked",
    "chain=forward action=drop connection-state=invalid",
    "chain=forward action=accept in-interface-list=WAN connection-nat-state=dstnat comment=\"Port forward from WAN\"",
    "chain=forward action=accept in-interface-list=LAN out-interface-list=LAN src-address-list=AUTO-LOCAL dst-address-list=AUTO-LOCAL comment=\"Inter LAN enabled\"",
    "chain=forward action=accept in-interface-list=LAN src-address-list=AUTO-INET out-interface-list=WAN comment=\"Internet for allowed clients\"",
    DROP_FORWARD,
    BLOCK_WAN,
];

fn refused() -> String {
    "Script gửi lên có lệnh ngoài phạm vi cho phép, chưa có gì thay đổi.".into()
}

fn check(condition: bool) -> Result<()> {
    condition.then_some(()).ok_or_else(refused)
}

#[derive(Debug)]
struct Value {
    text: String,
    quoted: bool,
}

/// Một dòng lệnh đã tách: phần tên lệnh, các cờ và các tham số `tên=giá trị`.
#[derive(Debug)]
struct Line {
    head: String,
    flags: Vec<String>,
    args: Vec<(String, Value)>,
}

impl Line {
    fn get(&self, key: &str) -> &str {
        self.args
            .iter()
            .find(|(name, _)| name == key)
            .map_or("", |(_, value)| value.text.as_str())
    }
}

fn bare_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_.,:/!-@".contains(c)
}

/// Tách một dòng. Ngoài chuỗi nháy chỉ nhận chữ, số và vài dấu; trong chuỗi chỉ nhận
/// các escape mà `q()` sinh ra và không nhận `$` trần.
fn parse(line: &str) -> Result<Line> {
    check(!line.chars().any(char::is_control))?;
    let mut parsed = Line {
        head: String::new(),
        flags: Vec::new(),
        args: Vec::new(),
    };
    let mut chars = line.chars().peekable();
    loop {
        while chars.next_if_eq(&' ').is_some() {}
        if chars.peek().is_none() {
            return Ok(parsed);
        }
        let mut word = String::new();
        while let Some(c) = chars.next_if(|&c| bare_char(c)) {
            word.push(c);
        }
        check(!word.is_empty())?;
        if chars.next_if_eq(&'=').is_none() {
            check(matches!(chars.peek(), None | Some(' ')))?;
            if parsed.args.is_empty() {
                if !parsed.head.is_empty() {
                    parsed.head.push(' ');
                }
                parsed.head.push_str(&word);
            } else {
                parsed.flags.push(word);
            }
            continue;
        }
        let mut value = Value {
            text: String::new(),
            quoted: chars.next_if_eq(&'"').is_some(),
        };
        if value.quoted {
            loop {
                match chars.next().ok_or_else(refused)? {
                    '"' => break,
                    '$' => return Err(refused()),
                    '\\' => value.text.push(match chars.next().ok_or_else(refused)? {
                        c @ ('\\' | '"' | '$') => c,
                        'r' => '\r',
                        'n' => '\n',
                        _ => return Err(refused()),
                    }),
                    c => value.text.push(c),
                }
            }
        } else {
            while let Some(c) = chars.next_if(|&c| bare_char(c)) {
                value.text.push(c);
            }
            check(!value.text.is_empty())?;
        }
        check(matches!(chars.peek(), None | Some(' ')))?;
        check(parsed.args.iter().all(|(name, _)| *name != word))?;
        parsed.args.push((word, value));
    }
}

#[derive(Clone, Copy)]
enum Rule {
    /// Đúng một giá trị, không nháy.
    Is(&'static str),
    /// Chuỗi nháy tùy ý (đã được [`parse`] bảo đảm không chứa mã thực thi).
    Text,
    /// Không nháy; ngữ cảnh kiểm thêm.
    Word,
    Number,
    Ip,
    Cidr,
}

fn number(text: &str) -> bool {
    !text.is_empty() && text.len() <= 6 && text.bytes().all(|b| b.is_ascii_digit())
}

fn cidr(text: &str) -> Option<(u32, u32)> {
    let (address, prefix) = text.split_once('/').unwrap_or((text, "32"));
    let address = u32::from(address.parse::<Ipv4Addr>().ok()?);
    let prefix: u32 = prefix.parse().ok().filter(|p| *p <= 32)?;
    let mask = u32::MAX.checked_shl(32 - prefix).unwrap_or(0);
    Some((address & mask, address | !mask))
}

fn overlaps(text: &str, lan: (u32, u32)) -> bool {
    cidr(text).is_none_or(|(low, high)| low <= lan.1 && lan.0 <= high)
}

impl Rule {
    fn accepts(self, value: &Value) -> bool {
        match self {
            Rule::Text => value.quoted,
            _ if value.quoted => false,
            Rule::Is(expected) => value.text == expected,
            Rule::Word => true,
            Rule::Number => number(&value.text),
            Rule::Ip => value.text.parse::<Ipv4Addr>().is_ok(),
            Rule::Cidr => cidr(&value.text).is_some(),
        }
    }
}

/// Chỉ nhận đúng các tham số đã khai báo; `required` phải có đủ.
fn shape(
    line: &Line,
    required: &[(&str, Rule)],
    optional: &[(&str, Rule)],
    flags: &[&str],
) -> Result<()> {
    check(line.flags == flags)?;
    check(
        required
            .iter()
            .all(|(key, _)| line.args.iter().any(|(k, _)| k == key)),
    )?;
    check(line.args.iter().all(|(key, value)| {
        required
            .iter()
            .chain(optional)
            .any(|(name, rule)| name == key && rule.accepts(value))
    }))
}

/// `prefix` theo sau là một số từ 1 đến 4.
fn wan_number(name: &str, prefix: &str) -> Option<u8> {
    name.strip_prefix(prefix)?
        .parse()
        .ok()
        .filter(|n| (1..=4).contains(n) && name.len() == prefix.len() + 1)
}

/// Tên interface VLAN hay cổng: cùng quy tắc với `validIf` của `core.js`.
fn identifier(name: &str) -> bool {
    name.len() <= 31
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

/// Script của DHCP Client khi WAN có IP giám sát, đúng như `core.js` sinh (đã bỏ escape).
fn lease_script(wan: u8, port: &str, probe: Ipv4Addr) -> String {
    let comment = format!("\"AUTO probe WAN{wan}\"");
    format!(
        ":local studioRoute [/ip route find where routing-table=main and comment={comment}]; \
         :if ($bound = 1) do={{ :local studioGw ($\"gateway-address\" . \"%{port}\"); \
         :if ([:len $studioRoute] = 0) do={{ /ip route add dst-address={probe}/32 routing-table=main scope=10 target-scope=10 comment={comment} gateway=$studioGw }} \
         else={{ /ip route set $studioRoute gateway=$studioGw }} }} \
         else={{ /ip route remove [find where routing-table=main and comment={comment}] }}"
    )
}

/// Script của DHCP Client khi có `total` WAN và không có IP giám sát: route mặc định của
/// WAN thứ `wan` trong mọi bảng, gắn với cổng để hai modem trùng gateway không lẫn nhau.
fn route_script(wan: u8, total: u8, port: &str) -> String {
    let tables = std::iter::once(("main".to_string(), wan)).chain((1..=total).map(|n| {
        let distance = match wan.cmp(&n) {
            std::cmp::Ordering::Equal => 1,
            std::cmp::Ordering::Less => wan + 1,
            std::cmp::Ordering::Greater => wan,
        };
        (format!("rt_WAN{n}"), distance)
    }));
    let update: String = tables
        .map(|(table, distance)| {
            let comment = format!("\"AUTO dhcp WAN{wan} {table}\"");
            format!(
                ":set studioRoute [/ip route find where comment={comment}]; \
                 :if ([:len $studioRoute] = 0) do={{ /ip route add dst-address=0.0.0.0/0 gateway=$studioGw routing-table={table} distance={distance} check-gateway=ping comment={comment} }} \
                 else={{ /ip route set $studioRoute gateway=$studioGw }}; "
            )
        })
        .collect();
    format!(
        ":local studioRoute; :if ($bound = 1) do={{ :local studioGw ($\"gateway-address\" . \"%{port}\"); \
         {update}}} else={{ /ip route remove [find where comment~\"^AUTO dhcp WAN{wan} \"] }}"
    )
}

fn management(network: &str, port: u16, name: &str) -> String {
    format!(
        "chain=input action=accept in-interface=bridge-LAN src-address={network} protocol=tcp dst-port={port} comment=\"Management LAN {name}\""
    )
}

/// Vai trò của một rule filter đọc từ router.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    ApiSsl,
    BlockWan,
    DropInput,
    DropForward,
    Other,
}

/// Bộ rule filter ứng dụng sinh cho một dải LAN, dạng so được với dữ liệu API.
pub(super) struct FirewallRules(Vec<(BTreeMap<String, String>, Kind)>);

/// Trường chỉ đọc hoặc không ảnh hưởng tới việc khớp gói. Trường lạ khác đều bị so, nên rule có
/// điều kiện mà ứng dụng không biết sẽ không khớp.
const NOT_CONDITIONS: [&str; 9] = [
    "bytes",
    "packets",
    "dynamic",
    "invalid",
    "disabled",
    "creation-time",
    "about",
    "log",
    "log-prefix",
];

/// Điều kiện của một rule: bỏ thuộc tính nội bộ của API (tên bắt đầu bằng dấu chấm như `.id`,
/// `.about`), giá trị trống (API trả cho tham số chưa đặt) và thứ tự trong
/// danh sách như `connection-state`.
fn conditions<'a>(pairs: impl Iterator<Item = (&'a str, &'a str)>) -> BTreeMap<String, String> {
    pairs
        .filter(|(key, value)| {
            !value.is_empty() && !key.starts_with('.') && !NOT_CONDITIONS.contains(key)
        })
        .map(|(key, value)| {
            let mut items: Vec<&str> = value.split(',').collect();
            items.sort_unstable();
            (key.to_string(), items.join(","))
        })
        .collect()
}

impl FirewallRules {
    pub(super) fn new(lan: (Ipv4Addr, u8)) -> Result<Self> {
        let (low, _) = cidr(&format!("{}/{}", lan.0, lan.1)).ok_or_else(refused)?;
        let network = format!("{}/{}", Ipv4Addr::from(low), lan.1);
        let (api_ssl, ssh) = (
            management(&network, 8729, "API-SSL"),
            management(&network, 22, "SSH"),
        );
        WINBOX_ACCEPT
            .into_iter()
            .chain(FILTERS)
            .chain([DROP_ALL, &api_ssl, &ssh])
            .map(|rule| {
                let line = parse(rule)?;
                let pairs = line.args.iter().map(|(k, v)| (k.as_str(), v.text.as_str()));
                let kind = match rule {
                    DROP_ALL => Kind::DropInput,
                    DROP_FORWARD => Kind::DropForward,
                    BLOCK_WAN => Kind::BlockWan,
                    _ if rule == api_ssl => Kind::ApiSsl,
                    _ => Kind::Other,
                };
                Ok((conditions(pairs), kind))
            })
            .collect::<Result<_>>()
            .map(Self)
    }

    /// Rule của ứng dụng khớp đúng mọi điều kiện với `row`.
    pub(super) fn find(&self, row: &Row) -> Option<Kind> {
        let found = conditions(row.iter().map(|(k, v)| (k.as_str(), v.as_str())));
        self.0
            .iter()
            .find(|(rule, _)| *rule == found)
            .map(|(_, kind)| *kind)
    }
}

struct Guard<'a> {
    ports: &'a [String],
    lan: (u32, u32),
    network: String,
    touched: Touched,
    /// Interface ảo do chính script tạo ra.
    created: BTreeSet<String>,
    /// Interface WAN đã cấu hình, và interface đã vào danh sách WAN: firewall chặn theo danh sách.
    configured: BTreeSet<String>,
    listed: BTreeSet<String>,
    winbox: bool,
    api_ssl: bool,
    wan_blocked: bool,
    drop_all: bool,
    forward_drop: bool,
    wan_started: bool,
    /// Rule filter đã gặp: mỗi rule chỉ một lần.
    rules: BTreeSet<String>,
}

impl Guard<'_> {
    fn is_port(&self, name: &str) -> bool {
        self.ports.iter().any(|port| port == name)
    }

    /// Cổng ethernet có thật trên router.
    fn port(&self, name: &str) -> Result<String> {
        check(identifier(name))?;
        if !self.is_port(name) {
            return Err("Dự án dùng cổng không có trên router, chưa có gì thay đổi.".into());
        }
        Ok(name.to_string())
    }

    fn change(&mut self, name: &str) -> Result<()> {
        let port = self.port(name)?;
        self.touched.changed.insert(port);
        Ok(())
    }

    /// Interface làm WAN: cổng thật hoặc interface WAN do script vừa tạo.
    fn wan_interface(&mut self, name: &str) -> Result<()> {
        if !self.created.contains(name) {
            let port = self.port(name)?;
            self.touched.wan.insert(port);
        }
        Ok(())
    }

    fn start_wan(&mut self) -> Result<()> {
        if !(self.winbox && self.api_ssl && self.wan_blocked) {
            return Err("Firewall phải được cấu hình trước khi bật WAN.".into());
        }
        self.wan_started = true;
        Ok(())
    }

    fn filter(&mut self, rule: &str) -> Result<()> {
        let early =
            || "Thứ tự firewall sai: rule accept WinBox, API-SSL phải đứng trước rule drop.";
        check(self.rules.insert(rule.to_string()))?;
        if self.forward_drop && rule.starts_with("chain=forward action=accept") {
            return Err(
                "Thứ tự firewall sai: rule accept forward phải đứng trước rule drop.".into(),
            );
        }
        if WINBOX_ACCEPT.contains(&rule) {
            self.winbox = true;
        } else if rule == management(&self.network, 8729, "API-SSL") {
            self.api_ssl = true;
        } else if rule == DROP_ALL {
            if !(self.winbox && self.api_ssl) {
                return Err(early().into());
            }
            self.wan_blocked = true;
            self.drop_all = true;
        } else if rule == BLOCK_WAN {
            if !self.winbox {
                return Err(early().into());
            }
            self.wan_blocked = true;
        } else {
            check(FILTERS.contains(&rule) || rule == management(&self.network, 22, "SSH"))?;
            if rule.starts_with("chain=input action=drop") && !self.winbox {
                return Err(early().into());
            }
            self.forward_drop |= rule == DROP_FORWARD;
        }
        Ok(())
    }

    fn address_list(&mut self, line: &Line, step: u8) -> Result<()> {
        use Rule::{Text, Word};
        shape(
            line,
            &[("list", Word), ("address", Word)],
            &[("comment", Text)],
            &[],
        )?;
        let list = line.get("list");
        let (low, high) = cidr(line.get("address")).ok_or_else(refused)?;
        // Danh sách mạng nội bộ không nhận dải gần như toàn Internet (/0–/7). Nguồn WinBox và
        // đích bypass theo đúng những gì validate() của core.js cho phép.
        check(!matches!(list, "AUTO-LOCAL" | "AUTO-INET") || high - low <= 0x00ff_ffff)?;
        check(
            matches!(list, "AUTO-LOCAL" | "AUTO-INET")
                || (step == 3
                    && (list == "AUTO-WINBOX" || wan_number(list, "BYPASS-WAN").is_some())),
        )
    }

    fn step3(&mut self, text: &str) -> Result<()> {
        use Rule::{Cidr, Is, Number, Text, Word};
        if FIXED3.contains(&text) {
            return Ok(());
        }
        if let Some(rule) = text.strip_prefix("/ip firewall filter add ") {
            return self.filter(rule);
        }
        if text == NAT {
            return Ok(());
        }
        let line = parse(text)?;
        match line.head.as_str() {
            "/system identity set" => shape(&line, &[("name", Text)], &[], &[])?,
            "/ip dns set" => {
                shape(
                    &line,
                    &[("servers", Word), ("allow-remote-requests", Is("yes"))],
                    &[],
                    &[],
                )?;
                check(
                    line.get("servers")
                        .split(',')
                        .all(|s| s.parse::<Ipv4Addr>().is_ok()),
                )?;
            }
            "/system ntp client servers add" => shape(&line, &[("address", Text)], &[], &[])?,
            "/ip service set ssh" => {
                shape(
                    &line,
                    &[("disabled", Is("no")), ("address", Word)],
                    &[],
                    &[],
                )?;
                check(line.get("address") == self.network)?;
            }
            "/ip firewall address-list add" => self.address_list(&line, 3)?,
            "/interface list member add" => {
                shape(&line, &[("list", Is("WAN")), ("interface", Word)], &[], &[])?;
                self.start_wan()?;
                self.wan_interface(line.get("interface"))?;
                self.listed.insert(line.get("interface").into());
            }
            "/routing table add" => {
                shape(&line, &[("name", Word)], &[], &["fib"])?;
                check(wan_number(line.get("name"), "rt_WAN").is_some())?;
            }
            "/interface vlan add" => {
                shape(
                    &line,
                    &[
                        ("name", Word),
                        ("interface", Word),
                        ("vlan-id", Number),
                        ("disabled", Is("no")),
                        ("comment", Text),
                    ],
                    &[],
                    &[],
                )?;
                check(wan_number(line.get("name"), "vlan-WAN").is_some())?;
                self.start_wan()?;
                let port = self.port(line.get("interface"))?;
                self.touched.wan.insert(port);
                self.created.insert(line.get("name").into());
            }
            "/interface pppoe-client add" => {
                shape(
                    &line,
                    &[
                        ("name", Word),
                        ("interface", Word),
                        ("user", Text),
                        ("password", Text),
                        ("add-default-route", Is("no")),
                        ("use-peer-dns", Is("no")),
                        ("disabled", Is("no")),
                    ],
                    &[],
                    &[],
                )?;
                check(wan_number(line.get("name"), "pppoe-WAN").is_some())?;
                self.start_wan()?;
                self.wan_interface(line.get("interface"))?;
                self.created.insert(line.get("name").into());
                self.configured.insert(line.get("name").into());
            }
            "/ip dhcp-client add" => {
                shape(
                    &line,
                    &[
                        ("interface", Word),
                        ("use-peer-dns", Is("no")),
                        ("use-peer-ntp", Is("no")),
                        ("disabled", Is("no")),
                        ("add-default-route", Word),
                    ],
                    &[
                        // Nhiều WAN thì route do script tạo, không dùng route động.
                        ("default-route-tables", Is("main:1")),
                        ("check-gateway", Is("ping")),
                        ("script", Text),
                    ],
                    &[],
                )?;
                self.start_wan()?;
                let port = self.port(line.get("interface"))?;
                self.configured.insert(port.clone());
                let script = line.get("script");
                if script.is_empty() {
                    check(line.get("add-default-route") == "yes")?;
                } else {
                    check(line.get("add-default-route") == "no")?;
                    let routes = (2..=4).any(|total| {
                        (1..=total).any(|wan| script == route_script(wan, total, &port))
                    });
                    if routes {
                        self.touched.wan.insert(port);
                        return Ok(());
                    }
                    let probe: Ipv4Addr = script
                        .split_once("dst-address=")
                        .and_then(|(_, rest)| rest.split_once("/32"))
                        .and_then(|(address, _)| address.parse().ok())
                        .ok_or_else(refused)?;
                    check(!overlaps(&probe.to_string(), self.lan))?;
                    check((1..=4).any(|wan| script == lease_script(wan, &port, probe)))?;
                }
                self.touched.wan.insert(port);
            }
            "/ip address add" => {
                shape(
                    &line,
                    &[("address", Cidr), ("interface", Word), ("comment", Text)],
                    &[],
                    &[],
                )?;
                check(wan_number(line.get("comment"), "WAN").is_some())?;
                if overlaps(line.get("address"), self.lan) {
                    return Err("IP WAN tĩnh trùng dải LAN trên router.".into());
                }
                self.start_wan()?;
                let port = self.port(line.get("interface"))?;
                self.configured.insert(port.clone());
                self.touched.wan.insert(port);
            }
            "/ip route add" => {
                shape(
                    &line,
                    &[
                        ("dst-address", Cidr),
                        ("gateway", Word),
                        ("routing-table", Word),
                    ],
                    &[
                        ("distance", Number),
                        ("scope", Number),
                        ("target-scope", Number),
                        ("check-gateway", Is("ping")),
                        ("comment", Text),
                    ],
                    &[],
                )?;
                let table = line.get("routing-table");
                check(table == "main" || wan_number(table, "rt_WAN").is_some())?;
                // Chỉ route mặc định, hoặc route /32 tới IP giám sát nằm ngoài LAN.
                let destination = line.get("dst-address");
                check(
                    destination == "0.0.0.0/0"
                        || (destination.ends_with("/32")
                            && wan_number(line.get("comment"), "AUTO probe WAN").is_some()
                            && !overlaps(destination, self.lan)),
                )?;
            }
            "/ip firewall mangle add" => {
                shape(
                    &line,
                    &[("chain", Word), ("action", Word)],
                    &[
                        ("in-interface", Word),
                        ("in-interface-list", Is("LAN")),
                        ("src-address-list", Word),
                        ("dst-address-list", Word),
                        ("dst-address-type", Is("!local")),
                        ("connection-state", Is("new")),
                        ("connection-mark", Word),
                        ("per-connection-classifier", Word),
                        ("new-connection-mark", Word),
                        ("new-routing-mark", Word),
                        ("passthrough", Word),
                        ("comment", Text),
                    ],
                    &[],
                )?;
                check(matches!(line.get("chain"), "prerouting" | "output"))?;
                check(matches!(
                    line.get("action"),
                    "mark-connection" | "mark-routing"
                ))?;
                check(matches!(line.get("passthrough"), "yes" | "no"))?;
            }
            _ => return Err(refused()),
        }
        Ok(())
    }

    fn step4(&mut self, text: &str) -> Result<()> {
        use Rule::{Cidr, Ip, Is, Number, Text, Word};
        if text == "/interface bridge set bridge-LAN vlan-filtering=yes" {
            return Ok(());
        }
        if let Some(rest) = text.strip_prefix(PORT_REMOVE) {
            let port = rest.split(']').next().unwrap_or("");
            check(
                text == format!(
                    "{PORT_REMOVE}{port}] do={{ /interface bridge port remove $autoBp }}"
                ),
            )?;
            return self.change(port);
        }
        if let Some(rest) = text.strip_prefix(PORT_SET) {
            let (port, settings) = rest.split_once("] ").ok_or_else(refused)?;
            let access = settings
                .strip_prefix("pvid=")
                .and_then(|s| s.strip_suffix(" ingress-filtering=yes frame-types=admit-only-untagged-and-priority-tagged"))
                .is_some_and(number);
            check(
                access || settings == "ingress-filtering=yes frame-types=admit-only-vlan-tagged",
            )?;
            return self.change(port);
        }
        let line = parse(text)?;
        let vlan = |name: &str| check(self.created.contains(name));
        match line.head.as_str() {
            "/ip firewall address-list add" => self.address_list(&line, 4)?,
            "/interface vlan add" => {
                shape(
                    &line,
                    &[
                        ("name", Word),
                        ("interface", Is("bridge-LAN")),
                        ("vlan-id", Number),
                    ],
                    &[],
                    &[],
                )?;
                let name = line.get("name");
                check(
                    identifier(name)
                        && !self.is_port(name)
                        && !name.eq_ignore_ascii_case("bridge-LAN"),
                )?;
                self.created.insert(name.into());
            }
            "/interface list member add" => {
                shape(&line, &[("list", Is("LAN")), ("interface", Word)], &[], &[])?;
                vlan(line.get("interface"))?;
            }
            "/ip address add" => {
                shape(&line, &[("address", Cidr), ("interface", Word)], &[], &[])?;
                vlan(line.get("interface"))?;
                if overlaps(line.get("address"), self.lan) {
                    return Err("Dải VLAN trùng dải LAN trên router.".into());
                }
            }
            "/ip pool add" => {
                shape(&line, &[("name", Word), ("ranges", Word)], &[], &[])?;
                check(line.get("name").starts_with("pool-") && line.get("name") != "pool-LAN")?;
                check(line.get("ranges").split_once('-').is_some_and(|(a, b)| {
                    a.parse::<Ipv4Addr>().is_ok() && b.parse::<Ipv4Addr>().is_ok()
                }))?;
            }
            "/ip dhcp-server add" => {
                shape(
                    &line,
                    &[
                        ("name", Word),
                        ("interface", Word),
                        ("address-pool", Word),
                        ("lease-time", Is("1d")),
                        ("disabled", Is("no")),
                    ],
                    &[],
                    &[],
                )?;
                vlan(line.get("interface"))?;
            }
            "/ip dhcp-server network add" => {
                shape(
                    &line,
                    &[("address", Cidr), ("gateway", Ip), ("dns-server", Ip)],
                    &[],
                    &[],
                )?;
                check(!overlaps(line.get("address"), self.lan))?;
            }
            "/interface bridge add" => {
                shape(
                    &line,
                    &[
                        ("name", Is("bridge-PPPoE")),
                        ("protocol-mode", Is("rstp")),
                        ("comment", Text),
                    ],
                    &[],
                    &[],
                )?;
                self.created.insert("bridge-PPPoE".into());
            }
            "/interface bridge port add" => {
                shape(
                    &line,
                    &[("bridge", Is("bridge-PPPoE")), ("interface", Word)],
                    &[],
                    &[],
                )?;
                self.change(line.get("interface"))?;
            }
            "/interface bridge vlan add" => {
                shape(
                    &line,
                    &[
                        ("bridge", Is("bridge-LAN")),
                        ("vlan-ids", Number),
                        ("tagged", Word),
                        ("comment", Text),
                    ],
                    &[("untagged", Word)],
                    &[],
                )?;
                let listed: Vec<String> = [line.get("tagged"), line.get("untagged")]
                    .iter()
                    .flat_map(|list| list.split(','))
                    .filter(|name| !name.is_empty() && *name != "bridge-LAN")
                    .map(str::to_string)
                    .collect();
                for name in listed {
                    self.change(&name)?;
                }
            }
            "/ppp profile add" => shape(
                &line,
                &[
                    ("name", Word),
                    ("local-address", Ip),
                    ("remote-address", Is("pool-PPPoE")),
                    ("dns-server", Word),
                    ("interface-list", Is("LAN")),
                    ("only-one", Is("yes")),
                ],
                &[("rate-limit", Text), ("insert-queue-before", Is("first"))],
                &[],
            )?,
            "/ppp secret add" => shape(
                &line,
                &[
                    ("name", Text),
                    ("password", Text),
                    ("profile", Word),
                    ("service", Is("pppoe")),
                ],
                &[],
                &[],
            )?,
            "/interface pppoe-server server add" => {
                shape(
                    &line,
                    &[
                        ("interface", Word),
                        ("service-name", Text),
                        ("default-profile", Word),
                        ("one-session-per-host", Is("yes")),
                        ("authentication", Is("chap,mschap2")),
                        ("disabled", Is("no")),
                    ],
                    &[],
                    &[],
                )?;
                let name = line.get("interface");
                if self.is_port(name) {
                    self.change(name)?;
                } else if name != "bridge-LAN" && !self.created.contains(name) {
                    return Err(
                        "PPPoE Server dùng VLAN chưa có trên router. Nạp bước VLAN trước.".into(),
                    );
                }
            }
            "/queue type add" => shape(
                &line,
                &[
                    ("name", Word),
                    ("kind", Is("pcq")),
                    ("pcq-classifier", Word),
                    ("pcq-rate", Is("0")),
                ],
                &[],
                &[],
            )?,
            "/queue simple add" => shape(
                &line,
                &[
                    ("name", Is("Auto-FairShare")),
                    ("target", Word),
                    ("max-limit", Word),
                    ("queue", Is("auto-pcq-up/auto-pcq-down")),
                    ("comment", Text),
                ],
                &[],
                &[],
            )?,
            _ => return Err(refused()),
        }
        Ok(())
    }
}

/// Các dòng lệnh của một phần: bỏ dòng trống và chú thích.
pub(super) fn command_lines(script: &str) -> impl Iterator<Item = &str> {
    script
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
}

/// `ports`: cổng ethernet có thật; `lan`: địa chỉ của `bridge-LAN` đọc từ router; `vlans`:
/// VLAN đã có trên `bridge-LAN` (chỉ bước PPPoE Server cần).
pub(super) fn inspect_script(
    step: u8,
    parts: &[Part],
    ports: &[String],
    lan: (Ipv4Addr, u8),
    vlans: &[String],
) -> Result<Touched> {
    let range = cidr(&format!("{}/{}", lan.0, lan.1)).ok_or_else(refused)?;
    // Bước WAN không mang theo firewall: prerequisites() đã đọc firewall thật trên router.
    let protected = step == 32;
    let mut guard = Guard {
        ports,
        lan: range,
        network: format!("{}/{}", Ipv4Addr::from(range.0), lan.1),
        touched: Touched::default(),
        created: vlans.iter().cloned().collect(),
        configured: BTreeSet::new(),
        listed: BTreeSet::new(),
        winbox: protected,
        api_ssl: protected,
        wan_blocked: protected,
        drop_all: false,
        forward_drop: false,
        wan_started: false,
        rules: BTreeSet::new(),
    };
    for part in parts {
        // Chú thích kết thúc bằng `\` có thể nối sang dòng sau.
        check(
            !part
                .script
                .lines()
                .any(|line| line.trim_end().ends_with('\\')),
        )?;
        for line in command_lines(&part.script) {
            check(in_module(step, line))?;
            if matches!(step, 3 | 31 | 32) {
                guard.step3(line)?;
            } else {
                guard.step4(line)?;
            }
        }
    }
    let firewall = guard.api_ssl && guard.drop_all && guard.forward_drop;
    let complete = match step {
        3 => firewall && guard.wan_started,
        // Bước WAN sẽ đòi rule này trên router, nên thiếu thì từ chối ngay từ đây.
        31 => firewall && guard.rules.contains(BLOCK_WAN),
        32 => guard.wan_started,
        _ => true,
    };
    if !complete {
        return Err(match step {
            31 => "Script thiếu firewall, chưa có gì thay đổi.",
            32 => "Script thiếu cấu hình WAN, chưa có gì thay đổi.",
            _ => "Script Bước 3 thiếu firewall hoặc WAN, chưa có gì thay đổi.",
        }
        .into());
    }
    if !guard.configured.is_subset(&guard.listed) {
        return Err(
            "Script có đường WAN chưa vào danh sách WAN nên firewall không chặn được đường đó, chưa có gì thay đổi."
                .into(),
        );
    }
    Ok(guard.touched)
}
