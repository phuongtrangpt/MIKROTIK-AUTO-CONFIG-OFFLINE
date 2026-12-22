use super::*;
use std::collections::BTreeSet;
use std::{cell::RefCell, rc::Rc};

/// Mẫu do `core.js` sinh; `tests/v2-setup.test.cjs` bảo đảm luôn khớp.
const STEP3_TEXT: &str = include_str!("../../../tests/setup/step3.rsc");
const STEP4_TEXT: &str = include_str!("../../../tests/setup/step4.rsc");
const GATEWAY: &str = "192.168.1.1/24";

fn parts(text: &str) -> Vec<Part> {
    let mut list: Vec<Part> = Vec::new();
    for line in text.lines() {
        if let Some(title) = line.strip_prefix("# === ") {
            list.push(Part {
                title: title.into(),
                script: String::new(),
            });
        } else if let Some(part) = list.last_mut() {
            part.script.push_str(line);
            part.script.push('\n');
        }
    }
    list
}

fn one(script: &str) -> Vec<Part> {
    vec![Part {
        title: "thử".into(),
        script: script.into(),
    }]
}

fn ethernet() -> Vec<String> {
    (1..=5).map(|n| format!("ether{n}")).collect()
}

fn set(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// Router giả: giữ dấu tiến trình, tệp, và ghi lại mọi lệnh.
#[derive(Default)]
struct Router {
    log: Vec<Vec<String>>,
    markers: std::collections::BTreeMap<String, String>,
    files: Vec<(String, usize)>,
    step1: bool,
    mode_ready: bool,
    connected: String,
    bridge_ports: Vec<&'static str>,
    filter_rules: usize,
    /// `/execute` đứt mạng; `true`: script vẫn chạy trên router.
    drop_execute: Option<bool>,
    fail_remove_after_execute: bool,
    executed: bool,
    /// Kết quả của lần `/execute` kế tiếp.
    fail_import: bool,
    silent_import: bool,
    fail_upload: bool,
    refuse_execute: bool,
    flash_full: bool,
    connects: usize,
    device_update: Option<String>,
    wan: usize,
    routes: Vec<(&'static str, &'static str)>,
    ping: u32,
    /// Rule định tuyến trên router: (.id, comment, table).
    rules: Vec<(String, String, String)>,
    fail_ping: bool,
    fail_rule_add: bool,
    fail_rule_remove: bool,
    /// Bảng mà mỗi lần ping đi qua (`main` khi không có rule).
    pinged: Vec<String>,
    wan_ip: Option<&'static str>,
}

#[derive(Clone)]
struct Fake(Rc<RefCell<Router>>);

fn row(pairs: &[(&str, &str)]) -> Row {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn value<'a>(words: &'a [&str], key: &str) -> &'a str {
    words.iter().find_map(|w| w.strip_prefix(key)).unwrap_or("")
}

impl Api for Fake {
    fn call(&mut self, words: &[&str]) -> Result<Vec<Row>> {
        let mut router = self.0.borrow_mut();
        router
            .log
            .push(words.iter().map(|w| w.to_string()).collect());
        Ok(match words[0] {
            "/system/identity/print" => vec![row(&[("name", "LAB")])],
            "/system/resource/print" => vec![row(&[
                ("version", "7.21.5"),
                ("free-memory", "90000000"),
                (
                    "free-hdd-space",
                    if router.flash_full {
                        "100000"
                    } else {
                        "7000000"
                    },
                ),
            ])],
            "/interface/ethernet/print" => ethernet().iter().map(|p| row(&[("name", p)])).collect(),
            "/interface/bridge/print" => vec![row(&[
                ("comment", if router.step1 { "studio-lan:done" } else { "" }),
                ("vlan-filtering", "false"),
            ])],
            "/interface/bridge/port/print" => router
                .bridge_ports
                .iter()
                .map(|p| row(&[("interface", p)]))
                .collect(),
            "/ip/address/print" => match value(words, "?interface=") {
                "bridge-LAN" => vec![row(&[("address", GATEWAY)])],
                interface => {
                    let n = interface.chars().last().unwrap_or('0');
                    let address = router
                        .wan_ip
                        .map_or(format!("10.0.{n}.2/24"), str::to_string);
                    vec![row(&[("address", &address), ("disabled", "false")])]
                }
            },
            "/routing/rule/print" => router
                .rules
                .iter()
                .map(|(id, comment, _)| row(&[(".id", id), ("comment", comment)]))
                .collect(),
            "/routing/rule/add" => {
                if router.fail_rule_add {
                    return Err("RouterOS từ chối lệnh.".into());
                }
                assert_eq!(value(words, "=action="), "lookup-only-in-table");
                assert_eq!(value(words, "=dst-address="), "8.8.8.8/32");
                assert!(value(words, "=src-address=").ends_with("/32"));
                let id = format!("*{}", router.log.len());
                let rule = (
                    id,
                    value(words, "=comment=").to_string(),
                    value(words, "=table=").to_string(),
                );
                router.rules.push(rule);
                vec![]
            }
            "/routing/rule/remove" => {
                if router.fail_rule_remove {
                    return Err("Lỗi giao tiếp RouterOS (BrokenPipe).".into());
                }
                let id = value(words, "=.id=");
                router.rules.retain(|(rule, _, _)| rule != id);
                vec![]
            }
            "/system/device-mode/print" => {
                let flag = if router.mode_ready { "true" } else { "false" };
                vec![row(&[
                    ("mode", "home"),
                    ("fetch", flag),
                    ("scheduler", flag),
                ])]
            }
            "/system/device-mode/update" => match router.device_update.clone() {
                Some(error) => return Err(error),
                None => vec![],
            },
            "/system/script/print" => {
                let name = value(words, "?name=");
                router
                    .markers
                    .get(name)
                    .map(|c| vec![row(&[(".id", name), ("comment", c)])])
                    .unwrap_or_default()
            }
            "/system/script/add" | "/system/script/set" => {
                let name = if words[0].ends_with("add") {
                    value(words, "=name=")
                } else {
                    value(words, "=.id=")
                };
                router
                    .markers
                    .insert(name.to_string(), value(words, "=comment=").to_string());
                vec![]
            }
            "/ip/arp/print" => vec![row(&[
                ("mac-address", "02:00:00:00:00:09"),
                ("interface", "bridge-LAN"),
            ])],
            "/interface/bridge/host/print" => {
                vec![row(&[("on-interface", router.connected.as_str())])]
            }
            "/ip/firewall/filter/print" => {
                let mut rows = vec![row(&[("dynamic", "true")])];
                rows.extend((0..router.filter_rules).map(|_| row(&[("dynamic", "false")])));
                rows
            }
            "/file/print" => router
                .files
                .iter()
                .filter(|(name, _)| {
                    let wanted = value(words, "?name=");
                    wanted.is_empty() || wanted == name
                })
                .map(|(name, size)| {
                    row(&[(".id", name), ("name", name), ("size", &size.to_string())])
                })
                .collect(),
            "/file/add" => {
                let name = value(words, "=name=").to_string();
                let mut size = value(words, "=contents=").len();
                assert!(size <= MAX_FILE);
                if router.fail_upload {
                    size -= 1;
                }
                router.files.push((name, size));
                vec![]
            }
            "/file/remove" => {
                if router.fail_remove_after_execute && router.executed {
                    return Err("Lỗi giao tiếp RouterOS (BrokenPipe).".into());
                }
                let id = value(words, "=.id=");
                router.files.retain(|(name, _)| name != id);
                vec![]
            }
            "/system/script/remove" => {
                router.markers.remove(value(words, "=.id="));
                vec![]
            }
            "/execute" if router.refuse_execute => return Err("RouterOS từ chối lệnh.".into()),
            "/execute" => {
                router.executed = true;
                if router.drop_execute == Some(false) {
                    return Err("Lỗi giao tiếp RouterOS (BrokenPipe).".into());
                }
                if !router.silent_import {
                    let script = value(words, "=script=");
                    let state = if router.fail_import { "error" } else { "ok" };
                    let comment = script
                        .split("comment=\"")
                        .nth(1)
                        .and_then(|s| s.split('"').next())
                        .unwrap()
                        .replace(":running:", &format!(":{state}:"));
                    let name = script
                        .split("find where name=")
                        .nth(1)
                        .and_then(|s| s.split(']').next())
                        .unwrap()
                        .to_string();
                    router.markers.insert(name, comment);
                    if router.fail_remove_after_execute {
                        router.files.push(("studio-setup-x.rsc".into(), 1));
                    }
                }
                if router.drop_execute == Some(true) {
                    return Err("Lỗi giao tiếp RouterOS (BrokenPipe).".into());
                }
                vec![]
            }
            "/interface/list/member/print" => (1..=router.wan)
                .map(|n| row(&[("list", "WAN"), ("interface", &format!("pppoe-WAN{n}"))]))
                .chain([row(&[("list", "LAN"), ("interface", "bridge-LAN")])])
                .collect(),
            "/ip/route/print" => router
                .routes
                .iter()
                .map(|(table, distance)| {
                    let n = table.chars().last().filter(char::is_ascii_digit);
                    let n = n.unwrap_or('1');
                    // WAN1 là PPPoE (chỉ tên giao diện), các WAN khác dạng `ip%giao-diện`.
                    let gateway = if n == '1' {
                        "pppoe-WAN1".to_string()
                    } else {
                        format!("10.0.{n}.1%pppoe-WAN{n}")
                    };
                    row(&[
                        ("routing-table", table),
                        ("distance", distance),
                        ("active", "true"),
                        ("immediate-gw", &gateway),
                    ])
                })
                .collect(),
            "/ping" => {
                assert!(value(words, "=routing-table=").is_empty());
                let through = router
                    .rules
                    .iter()
                    .find(|(_, comment, _)| comment == "studio-wan-check")
                    .map_or("main".to_string(), |(_, _, table)| table.clone());
                // Nhiều WAN thì bắt buộc có IP nguồn đi cùng rule.
                assert_eq!(through == "main", value(words, "=src-address=").is_empty());
                let count = if through == "main" { "3" } else { "4" };
                assert_eq!(value(words, "=count="), count);
                router.pinged.push(through);
                if router.fail_ping {
                    return Err("RouterOS từ chối lệnh.".into());
                }
                vec![row(&[("received", &router.ping.to_string())])]
            }
            _ => vec![],
        })
    }
    fn call_within(&mut self, words: &[&str], _limit: Duration) -> Result<Vec<Row>> {
        self.call(words)
    }
    fn local_ip(&self) -> Option<IpAddr> {
        Some(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 100)))
    }
}

fn router() -> Fake {
    Fake(Rc::new(RefCell::new(Router {
        step1: true,
        mode_ready: true,
        connected: "ether3".into(),
        bridge_ports: vec!["ether3", "ether4"],
        wan: 2,
        ping: 3,
        ..Router::default()
    })))
}

fn run(fake: &Fake, step: u8, parts: &[Part]) -> Result<()> {
    let handle = fake.clone();
    apply_with(
        &mut || {
            handle.0.borrow_mut().connects += 1;
            Ok(handle.clone())
        },
        GATEWAY,
        step,
        parts,
        &Timing {
            wait: Duration::from_millis(30),
            poll: Duration::from_millis(1),
        },
    )
}

fn sent(fake: &Fake, command: &str) -> usize {
    fake.0
        .borrow()
        .log
        .iter()
        .filter(|w| w[0] == command)
        .count()
}

fn changed(fake: &Fake) -> bool {
    [
        "/file/add",
        "/execute",
        "/system/script/add",
        "/system/script/set",
    ]
    .iter()
    .any(|c| sent(fake, c) > 0)
}

const LAN: (Ipv4Addr, u8) = (Ipv4Addr::new(192, 168, 1, 1), 24);

fn inspect(step: u8, script: &str) -> Result<guard::Touched> {
    inspect_script(step, &one(script), &ethernet(), LAN)
}

fn joined(text: &str) -> String {
    parts(text).iter().map(|p| p.script.as_str()).collect()
}

#[test]
fn accepts_the_scripts_core_js_produces() {
    let step3 = inspect_script(3, &parts(STEP3_TEXT), &ethernet(), LAN).unwrap();
    assert_eq!(step3.wan, set(&["ether1", "ether2"]));
    assert!(step3.changed.is_empty());
    let step4 = inspect_script(4, &parts(STEP4_TEXT), &ethernet(), LAN).unwrap();
    assert_eq!(step4.changed, set(&["ether4", "ether5"]));
}

fn refuses_added(step: u8, lines: &[&str]) {
    let full = joined(if step == 3 { STEP3_TEXT } else { STEP4_TEXT });
    for extra in lines {
        assert!(
            inspect(step, &format!("{full}{extra}\n")).is_err(),
            "{extra}"
        );
    }
}

#[test]
fn refuses_code_hidden_in_strings_and_line_joins() {
    refuses_added(
        3,
        &[
            r#"/system identity set name="$[/system reset-configuration]""#,
            r#"/system identity set name="a$(/system reboot)""#,
            r#"/system identity set name="$x""#,
            r#"/system identity set name="a\$[x]$[/system reboot]""#,
            r#"/system identity set name="a\41""#,
            "/system identity set name=$x",
            "/system identity set name=\"a\" \\",
            "# chú thích \\",
            "/system identity set name=[/system reboot]",
            "/system identity set name=a; /system reboot",
            "/ip dns set servers=\"1.1.1.1",
        ],
    );
    refuses_added(
        4,
        &[r#"/ppp secret add name="a" password="$[/system reboot]" profile=p service=pppoe"#],
    );
    // Dấu `$` đã escape, dấu nháy và chấm phẩy trong mật khẩu chỉ là chữ.
    assert!(inspect(
        4,
        r#"/ppp secret add name="a" password="\$x\"; /system reboot [y]" profile=p service=pppoe"#
    )
    .is_ok());
}

#[test]
fn refuses_unknown_abbreviated_or_repeated_parameters() {
    refuses_added(
        3,
        &[
            r#"/interface pppoe-client add name=pppoe-WAN1 interface=ether1 user="a" password="b" add-default-route=no use-peer-dns=no disabled=no on-up="x""#,
            "/ip dhcp-client add interface=ether1 use-peer-dns=no use-peer-ntp=no disabled=no add-default-route=no script=\"/system reboot\"",
            "/ip dhcp-client add interface=ether1 use-peer-dns=no use-peer-ntp=no disabled=no add-default-route=yes scr=x",
            "/routing table add name=rt_WAN1 fib disabled=yes",
            "/system identity set nam=x",
            "/system identity set name=\"a\" name=\"b\"",
            "/ip route add dst-address=0.0.0.0/0 gateway=1.1.1.1 routing-table=main place-before=0",
            "/ip route add dst-address=192.168.1.100/32 gateway=1.1.1.1 routing-table=main comment=\"AUTO probe WAN1\"",
            "/system reset-configuration no-defaults=yes",
            "/user add name=x group=full password=y",
            "/system scheduler add name=x",
        ],
    );
    refuses_added(
        4,
        &[
            "/ip dhcp-server add name=d interface=vlan10 address-pool=p lease-time=1d disabled=no lease-script=\"/system reboot\"",
            "/ppp profile add name=p local-address=10.0.0.1 remote-address=pool-PPPoE dns-server=1.1.1.1 interface-list=LAN only-one=yes on-up=\"x\"",
            "/ip dhcp-server add name=d interface=bridge-LAN address-pool=p lease-time=1d disabled=no",
            "/interface vlan add name=x interface=ether3 vlan-id=5",
            "/ip address add address=10.0.0.1/24 interface=bridge-LAN",
            "/interface list member add list=WAN interface=vlan10",
            "/interface bridge port set [find where interface=ether4] disabled=yes",
            ":foreach autoBp in=[/interface bridge port find where interface=ether5] do={ /system reboot }",
            "/ip firewall filter add chain=input action=accept",
        ],
    );
}

#[test]
fn refuses_filter_and_management_changes() {
    refuses_added(
        3,
        &[
            "/ip firewall filter add chain=input action=accept",
            "/ip firewall filter add chain=input action=accept protocol=tcp dst-port=22",
            "/ip firewall filter add chain=input action=drop place-before=0",
            "/ip firewall filter add chain=\"input\" action=\"drop\"",
            "/ip firewall filter add chain=input action=drop comment=\"Drop all other input\" disabled=yes",
            "/ip firewall filter add chain=input action=drop protocol=tcp dst-port=8291",
            "/ip firewall filter remove",
            "/ip service set winbox address=10.0.0.1/32",
            "/ip service set winbox port=1234",
            "/ip service set winbox disabled=yes",
            "/ip service set winbox disabled=no address=192.168.1.0/24",
            "/ip service set api-ssl disabled=yes",
            "/ip firewall nat add chain=dstnat protocol=tcp dst-port=8291 action=redirect to-ports=22",
            "/ip firewall nat add chain=dstnat dst-port=8291 action=dst-nat to-addresses=192.168.1.9",
            "/interface list member add list=LAN interface=ether1",
            "/interface list member add list=MGMT interface=ether1",
            "/ip firewall mangle add chain=input action=drop",
            "/ip firewall mangle add chain=prerouting action=drop passthrough=no",
        ],
    );
}

#[test]
fn requires_the_wan_drop_before_any_wan_command() {
    let full = joined(STEP3_TEXT);
    let without = |needle: &str| -> String {
        full.lines()
            .filter(|line| !line.contains(needle))
            .map(|line| format!("{line}\n"))
            .collect()
    };
    assert!(inspect(3, &without("Drop all other input")).is_err());
    // Bỏ mọi rule chặn WAN trước lệnh bật WAN: chuyển drop-all xuống cuối.
    let mut late = without("Drop all other input");
    late = late
        .lines()
        .filter(|line| !line.contains("Bootstrap block WAN"))
        .map(|line| format!("{line}\n"))
        .collect();
    late.push_str(
        "/ip firewall filter add chain=input action=drop comment=\"Drop all other input\"\n",
    );
    assert!(inspect(3, &late).unwrap_err().contains("trước khi bật WAN"));
    let drop_first =
        "/ip firewall filter add chain=input action=drop comment=\"Drop all other input\"";
    assert!(inspect(3, drop_first).unwrap_err().contains("Thứ tự"));
    assert!(inspect_script(3, &parts(STEP3_TEXT), &ethernet()[..1], LAN)
        .unwrap_err()
        .contains("không có trên router"));
    // Dải LAN thật khác với script thì rule API-SSL không khớp.
    let other = (Ipv4Addr::new(192, 168, 9, 1), 24);
    assert!(inspect_script(3, &parts(STEP3_TEXT), &ethernet(), other).is_err());
}

#[test]
fn applies_step_three_part_by_part_and_leaves_no_files() {
    let fake = router();
    run(&fake, 3, &parts(STEP3_TEXT)).unwrap();
    assert_eq!(sent(&fake, "/execute"), 3);
    let state = fake.0.borrow();
    assert!(state.files.is_empty());
    assert!(state.markers["studio-step3"].starts_with("studio:ok:3:3:"));
    // Mỗi phần mở phiên API-SSL mới để chắc đường quản trị còn thông.
    assert!(state.connects >= 6);
}

#[test]
fn refuses_before_touching_the_router() {
    let step3 = parts(STEP3_TEXT);
    let cases: [(&str, fn(&mut Router)); 6] = [
        ("Bước 1", |r| r.step1 = false),
        ("Bước 2", |r| r.mode_ready = false),
        ("Không nạp đè", |r| r.filter_rules = 1),
        ("đang cắm", |r| {
            r.connected = "ether2".into();
            r.bridge_ports.push("ether2");
        }),
        ("không cắm vào cổng", |r| {
            r.connected = "ether5".into()
        }),
        ("nằm trong bridge-LAN", |r| r.bridge_ports.push("ether2")),
    ];
    for (wanted, change) in cases {
        let fake = router();
        change(&mut fake.0.borrow_mut());
        let error = run(&fake, 3, &step3).unwrap_err();
        assert!(error.contains(wanted), "{wanted}: {error}");
        assert!(!changed(&fake), "{wanted}");
    }
    // Gateway của phiên khác địa chỉ trên router.
    let fake = router();
    let handle = fake.clone();
    assert!(apply_with(
        &mut || Ok(handle.clone()),
        "192.168.9.1",
        3,
        &step3,
        &Timing {
            wait: Duration::ZERO,
            poll: Duration::ZERO
        }
    )
    .is_err());
    assert!(!changed(&fake));
}

#[test]
fn step_four_needs_verified_step_three_and_keeps_the_pc_port() {
    let step4 = parts(STEP4_TEXT);
    let fake = router();
    assert!(run(&fake, 4, &step4).unwrap_err().contains("Bước 3"));
    fake.0
        .borrow_mut()
        .markers
        .insert("studio-step3".into(), "studio:verified:3:3:x".into());
    for connected in ["ether4", "ether5"] {
        fake.0.borrow_mut().connected = connected.into();
        fake.0.borrow_mut().bridge_ports = vec!["ether3", "ether4", "ether5"];
        assert!(run(&fake, 4, &step4).unwrap_err().contains("đang cắm"));
    }
    assert!(!changed(&fake));
    fake.0.borrow_mut().connected = "ether3".into();
    run(&fake, 4, &step4).unwrap();
    assert!(fake.0.borrow().markers["studio-step4"].starts_with("studio:ok:4:4:"));
    assert!(run(&fake, 4, &step4).unwrap_err().contains("đã được cài"));
}

#[test]
fn removes_password_files_on_every_failure() {
    let step3 = parts(STEP3_TEXT);
    for (wanted, change) in [
        ("Lỗi khi gửi", (|r| r.fail_upload = true) as fn(&mut Router)),
        ("lỗi khi import phần 1/3", |r| r.fail_import = true),
        ("Hết thời gian chờ phần 1/3", |r| {
            r.silent_import = true
        }),
        ("từ chối", |r| r.refuse_execute = true),
    ] {
        let fake = router();
        change(&mut fake.0.borrow_mut());
        let error = run(&fake, 3, &step3).unwrap_err();
        assert!(error.contains(wanted), "{error}");
        assert!(fake.0.borrow().files.is_empty(), "{wanted}");
    }
    // Router từ chối /execute thì không để lại dấu "đang chạy".
    let fake = router();
    fake.0.borrow_mut().refuse_execute = true;
    assert!(run(&fake, 3, &step3).is_err());
    assert!(fake.0.borrow().markers.is_empty());
    // Sau lỗi import, không cho nạp đè.
    let fake = router();
    fake.0.borrow_mut().fail_import = true;
    assert!(run(&fake, 3, &step3).is_err());
    assert!(run(&fake, 3, &step3)
        .unwrap_err()
        .contains("lần trước bị lỗi"));
}

#[test]
fn resumes_only_with_the_same_scripts() {
    let step3 = parts(STEP3_TEXT);
    let fake = router();
    let marker = Progress::of("ok", 1, 3, &digest(&step3)).comment();
    fake.0
        .borrow_mut()
        .markers
        .insert("studio-step3".into(), marker);
    // Đã có firewall của phần 1: không bị coi là cấu hình lạ.
    fake.0.borrow_mut().filter_rules = 5;
    run(&fake, 3, &step3).unwrap();
    assert_eq!(sent(&fake, "/execute"), 2);

    let fake = router();
    fake.0
        .borrow_mut()
        .markers
        .insert("studio-step3".into(), "studio:ok:1:3:khac".into());
    assert!(run(&fake, 3, &step3).unwrap_err().contains("cấu hình khác"));
    assert!(!changed(&fake));
}

#[test]
fn splits_long_scripts_on_line_boundaries() {
    let line = format!("/ppp secret add name=\"{}\"", "x".repeat(150));
    let script = format!("# chú thích\r\n{}", format!("{line}\r\n").repeat(1000));
    let files = chunks(&script).unwrap();
    assert!(files.len() > 2);
    assert!(files
        .iter()
        .all(|f| f.len() <= MAX_FILE && f.ends_with('\n')));
    assert_eq!(
        files.iter().flat_map(|f| f.lines()).count(),
        1000,
        "không mất hay cắt dòng nào"
    );
    assert!(files.iter().flat_map(|f| f.lines()).all(|l| l == line));
    assert!(chunks(&"x".repeat(MAX_FILE)).is_err());
}

#[test]
fn runner_matches_the_chr_template() {
    let text = runner(
        3,
        &[file_name(3, 1, 1), file_name(3, 1, 2)],
        &Progress::of("running", 1, 1, "abc"),
    );
    let template = include_str!("../../../tests/chr/setup-runner.rsc").replace("\r\n", "\n");
    assert_eq!(format!("{text}\n"), template);
}

#[test]
fn reads_markers_and_cleans_only_app_files() {
    assert_eq!(Progress::parse("studio:ok:2:4:ab").part, 2);
    assert_eq!(Progress::parse("rác").state, "unknown");
    assert_eq!(Progress::parse("studio:x:1:1:a").state, "unknown");
    let fake = router();
    fake.0.borrow_mut().files = vec![
        ("studio-setup-4-1-1.rsc".into(), 1),
        ("flash/studio-setup-4-1-2.rsc".into(), 1),
        ("studio-restore-1.backup".into(), 1),
    ];
    assert_eq!(remove_files(&mut fake.clone()).unwrap(), 2);
    assert_eq!(fake.0.borrow().files.len(), 1);
}

#[test]
fn device_mode_is_sent_once_and_only_when_needed() {
    let fake = router();
    assert_eq!(
        update_device_mode(&mut fake.clone()),
        Ok(DeviceModeRequest::Ready)
    );
    assert_eq!(sent(&fake, "/system/device-mode/update"), 0);
    for (error, expected) in [
        (None, Ok(DeviceModeRequest::Sent)),
        (
            Some("Lỗi giao tiếp RouterOS (UnexpectedEof)."),
            Ok(DeviceModeRequest::Sent),
        ),
        (
            Some("Lỗi giao tiếp RouterOS (TimedOut)."),
            Ok(DeviceModeRequest::Expired),
        ),
    ] {
        let fake = router();
        fake.0.borrow_mut().mode_ready = false;
        fake.0.borrow_mut().device_update = error.map(str::to_string);
        assert_eq!(update_device_mode(&mut fake.clone()), expected);
        assert_eq!(sent(&fake, "/system/device-mode/update"), 1);
    }
    let fake = router();
    fake.0.borrow_mut().mode_ready = false;
    fake.0.borrow_mut().device_update = Some("RouterOS từ chối lệnh.".into());
    assert!(update_device_mode(&mut fake.clone()).is_err());
}

fn verify(fake: &Fake) -> Result<Vec<WanCheck>> {
    verify_with(&mut || Ok(fake.clone()), Duration::ZERO)
}

fn installed(wan: usize, routes: Vec<(&'static str, &'static str)>) -> Fake {
    let fake = router();
    let mut state = fake.0.borrow_mut();
    state
        .markers
        .insert("studio-step3".into(), "studio:ok:3:3:x".into());
    state.wan = wan;
    state.routes = routes;
    drop(state);
    fake
}

const BOTH: [(&str, &str); 2] = [("rt_WAN1", "1"), ("rt_WAN2", "1")];

#[test]
fn step_three_passes_only_when_every_wan_pings_through_its_own_route() {
    assert!(verify(&router()).is_err());
    // WAN2 chết: rt_WAN2 chỉ còn route dự phòng (distance 3).
    let fake = installed(2, vec![("rt_WAN1", "1"), ("rt_WAN2", "3")]);
    let checks = verify(&fake).unwrap();
    assert_eq!((checks[0].ok, checks[1].ok), (true, false));
    assert_eq!(fake.0.borrow().markers["studio-step3"], "studio:ok:3:3:x");
    assert_eq!(fake.0.borrow().pinged, ["rt_WAN1"]);

    fake.0.borrow_mut().routes = BOTH.to_vec();
    fake.0.borrow_mut().ping = 0;
    assert!(verify(&fake).unwrap().iter().all(|c| !c.ok));
    fake.0.borrow_mut().ping = 3;
    fake.0.borrow_mut().pinged.clear();
    assert!(verify(&fake).unwrap().iter().all(|c| c.ok));
    assert_eq!(fake.0.borrow().pinged, ["rt_WAN1", "rt_WAN2"]);
    assert!(fake.0.borrow().rules.is_empty());
    assert_eq!(
        fake.0.borrow().markers["studio-step3"],
        "studio:verified:3:3:x"
    );
}

#[test]
fn one_leaked_reply_does_not_pass_a_wan() {
    let fake = installed(2, BOTH.to_vec());
    fake.0.borrow_mut().ping = 1;
    assert!(verify(&fake).unwrap().iter().all(|c| !c.ok));
    assert_eq!(fake.0.borrow().markers["studio-step3"], "studio:ok:3:3:x");
    fake.0.borrow_mut().ping = 2;
    assert!(verify(&fake).unwrap().iter().all(|c| c.ok));
    // Một WAN không dùng rule: một trả lời là đủ.
    let fake = installed(1, vec![("main", "1")]);
    fake.0.borrow_mut().ping = 1;
    assert!(verify(&fake).unwrap()[0].ok);
}

#[test]
fn a_single_wan_uses_a_plain_ping() {
    let fake = installed(1, vec![("main", "1")]);
    assert!(verify(&fake).unwrap()[0].ok);
    assert_eq!(fake.0.borrow().pinged, ["main"]);
    assert_eq!(sent(&fake, "/routing/rule/add"), 0);
}

#[test]
fn the_temporary_rule_is_removed_even_on_errors() {
    for change in [
        (|r| r.fail_ping = true) as fn(&mut Router),
        |r| r.fail_rule_add = true,
        |r| r.ping = 0,
    ] {
        let fake = installed(2, BOTH.to_vec());
        // Rule cũ còn sót được gỡ; rule của người khác giữ nguyên.
        fake.0.borrow_mut().rules = vec![
            ("*old".into(), "studio-wan-check".into(), "rt_WAN2".into()),
            ("*user".into(), "cua-toi".into(), "rt_WAN1".into()),
        ];
        change(&mut fake.0.borrow_mut());
        let _ = verify(&fake);
        let rules = &fake.0.borrow().rules;
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].0, "*user");
    }
    let fake = installed(2, BOTH.to_vec());
    fake.0.borrow_mut().fail_rule_remove = true;
    assert!(verify(&fake).unwrap_err().contains("Chưa gỡ được"));
    assert_eq!(fake.0.borrow().markers["studio-step3"], "studio:ok:3:3:x");
}

#[test]
fn strange_router_data_never_reaches_a_rule() {
    for address in ["rac", "0.0.0.0/0", "127.0.0.1/8", "1.2.3.4 table=main"] {
        let fake = installed(2, BOTH.to_vec());
        fake.0.borrow_mut().wan_ip = Some(address);
        assert!(verify(&fake).unwrap().iter().all(|c| !c.ok), "{address}");
        assert_eq!(sent(&fake, "/routing/rule/add"), 0, "{address}");
    }
    // Giao diện ra không thuộc danh sách WAN.
    let fake = installed(2, BOTH.to_vec());
    let mut handle = fake.clone();
    for gateway in ["10.0.0.1%bridge-LAN", "", "a%pppoe-WAN1,b%pppoe-WAN2"] {
        let wans = ["pppoe-WAN1".to_string(), "pppoe-WAN2".to_string()];
        assert_eq!(source_address(&mut handle, gateway, &wans), Ok(None));
    }
}

#[test]
fn only_private_router_addresses_with_a_ca() {
    let auth = |gateway: &str, ca: &str| Auth {
        gateway: gateway.into(),
        username: "a".into(),
        password: "b".into(),
        ca_pem: ca.into(),
    };
    assert!(open_api(&auth("8.8.8.8", "x"))
        .err()
        .unwrap()
        .contains("LAN"));
    assert!(open_api(&auth("192.168.1.1/24", " "))
        .err()
        .unwrap()
        .contains("CA"));
}

#[test]
fn a_lost_execute_reply_never_leaves_a_stuck_marker() {
    let step3 = parts(STEP3_TEXT);
    // Script chưa chạy: bỏ dấu, xóa tệp, làm lại được.
    let fake = router();
    fake.0.borrow_mut().drop_execute = Some(false);
    assert!(run(&fake, 3, &step3)
        .unwrap_err()
        .contains("Lỗi khi chạy phần 1/3"));
    assert!(fake.0.borrow().markers.is_empty());
    assert!(fake.0.borrow().files.is_empty());
    // Script vẫn chạy: theo dõi tiếp như bình thường.
    let fake = router();
    fake.0.borrow_mut().drop_execute = Some(true);
    run(&fake, 3, &step3).unwrap();
    // Ứng dụng đóng trước khi script chạy: dấu `sending` làm tiếp đúng phần đó.
    let fake = router();
    let marker = Progress::of("sending", 2, 3, &digest(&step3)).comment();
    fake.0
        .borrow_mut()
        .markers
        .insert("studio-step3".into(), marker);
    run(&fake, 3, &step3).unwrap();
    assert_eq!(sent(&fake, "/execute"), 2);
}

#[test]
fn a_cleanup_error_does_not_fail_a_finished_part() {
    let fake = router();
    fake.0.borrow_mut().fail_remove_after_execute = true;
    // Xóa lỗi sau khi phần đã xong: phần đó vẫn được tính là xong, phần kế tiếp mới báo lỗi.
    let error = run(&fake, 3, &parts(STEP3_TEXT)).unwrap_err();
    assert!(error.contains("phần 2/3"), "{error}");
    assert!(fake.0.borrow().markers["studio-step3"].starts_with("studio:ok:1:3:"));
}

#[test]
fn a_sending_marker_from_another_config_only_blocks_when_parts_were_applied() {
    let step3 = parts(STEP3_TEXT);
    let marker = |fake: &Fake, text: &str| {
        fake.0
            .borrow_mut()
            .markers
            .insert("studio-step3".into(), text.into());
    };
    // Phần 1 chưa chạy: làm với cấu hình mới được.
    let fake = router();
    marker(&fake, "studio:sending:1:3:khac");
    run(&fake, 3, &step3).unwrap();
    assert_eq!(sent(&fake, "/execute"), 3);
    let fake = router();
    marker(&fake, "studio:sending:2:3:khac");
    let error = run(&fake, 3, &step3).unwrap_err();
    assert!(
        error.contains("1/3 phần") && error.contains("cấu hình khác"),
        "{error}"
    );
    assert!(!changed(&fake));
}

#[test]
fn boot_cleanup_only_marks_an_error_while_still_running() {
    let text = runner(
        3,
        &[file_name(3, 1, 1)],
        &Progress::of("sending", 1, 1, "abc"),
    );
    let hook = text
        .lines()
        .find(|line| line.starts_with("/system scheduler add"))
        .unwrap();
    assert!(
        hook.contains(r#"comment]~\":running:\") do={ /system script set"#),
        "{hook}"
    );
}

#[test]
fn step_three_needs_the_forward_drop_and_ordered_unique_rules() {
    let full = joined(STEP3_TEXT);
    let without: String = full
        .lines()
        .filter(|line| !line.contains("Default deny forward"))
        .map(|line| format!("{line}\n"))
        .collect();
    assert!(inspect(3, &without).is_err());
    refuses_added(
        3,
        &[
            "/ip firewall filter add chain=forward action=drop comment=\"Default deny forward\"",
            "/ip firewall address-list add list=AUTO-INET address=0.0.0.0/0",
            "/ip firewall address-list add list=AUTO-LOCAL address=128.0.0.0/1",
        ],
    );
    // Nguồn WinBox hợp lệ theo validate() của core.js không bị từ chối.
    for source in ["0.0.0.0/0", "16.0.0.0/4"] {
        let line = format!("/ip firewall address-list add list=AUTO-WINBOX address={source}\n");
        assert!(inspect(3, &format!("{full}{line}")).is_ok(), "{source}");
    }
    let accept = "/ip firewall filter add chain=forward action=accept in-interface-list=WAN connection-nat-state=dstnat comment=\"Port forward from WAN\"";
    assert!(full.contains(accept));
    let late: String = full
        .lines()
        .filter(|line| *line != accept)
        .chain([accept])
        .map(|line| format!("{line}\n"))
        .collect();
    assert!(inspect(3, &late).unwrap_err().contains("Thứ tự"));
}

#[test]
fn refuses_to_upload_when_flash_is_almost_full() {
    let fake = router();
    fake.0.borrow_mut().flash_full = true;
    let error = run(&fake, 3, &parts(STEP3_TEXT)).unwrap_err();
    assert!(error.contains("flash"), "{error}");
    assert_eq!(sent(&fake, "/file/add"), 0);
    assert_eq!(sent(&fake, "/execute"), 0);
}
