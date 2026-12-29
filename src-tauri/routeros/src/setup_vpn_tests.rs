use super::*;
use crate::{codec, TimedStream};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    net::{IpAddr, TcpListener, TcpStream},
    rc::Rc,
    sync::{Arc, Mutex},
    thread,
    time::Instant,
};

/// Router giả dạng bảng: `add`, `set`, `remove`, `print` trên các bảng trong bộ nhớ.
#[derive(Default)]
struct Router {
    tables: BTreeMap<String, Vec<Row>>,
    log: Vec<Vec<String>>,
    fail: Vec<&'static str>,
    next: usize,
}

#[derive(Clone)]
struct Fake(Rc<RefCell<Router>>);

fn row(pairs: &[(&str, &str)]) -> Row {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

impl Router {
    fn handle(&mut self, words: &[&str]) -> Result<Vec<Row>> {
        let router = self;
        router
            .log
            .push(words.iter().map(|w| w.to_string()).collect());
        if words.iter().any(|word| router.fail.contains(word)) {
            return Err("RouterOS từ chối lệnh.".into());
        }
        let (path, verb) = words[0].rsplit_once('/').unwrap();
        let attributes: Row = words[1..]
            .iter()
            .filter_map(|w| w.strip_prefix('=')?.split_once('='))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        match verb {
            "print" => {
                let query = words.iter().find_map(|w| w.strip_prefix('?'));
                return Ok(router
                    .tables
                    .get(path)
                    .into_iter()
                    .flatten()
                    .filter(|row| {
                        query
                            .and_then(|q| q.split_once('='))
                            .is_none_or(|(k, v)| field(row, k) == v)
                    })
                    .cloned()
                    .collect());
            }
            "add" => {
                router.next += 1;
                let mut added = attributes;
                added.insert(".id".into(), format!("*{}", router.next));
                router.tables.entry(path.into()).or_default().push(added);
            }
            "set" => {
                let id = attributes.get(".id").cloned();
                if let Some(rows) = router.tables.get_mut(path) {
                    for row in rows.iter_mut().filter(|r| r.get(".id") == id.as_ref()) {
                        row.extend(attributes.clone());
                    }
                }
            }
            "remove" => {
                let id = attributes.get(".id").cloned();
                if let Some(rows) = router.tables.get_mut(path) {
                    rows.retain(|r| r.get(".id") != id.as_ref());
                }
            }
            _ => (),
        }
        Ok(vec![])
    }
}

impl Api for Fake {
    fn call(&mut self, words: &[&str]) -> Result<Vec<Row>> {
        self.0.borrow_mut().handle(words)
    }
    fn call_within(&mut self, words: &[&str], _limit: Duration) -> Result<Vec<Row>> {
        self.call(words)
    }
    fn local_ip(&self) -> Option<IpAddr> {
        None
    }
}

fn router() -> Fake {
    let fake = Fake(Rc::new(RefCell::new(Router::default())));
    let tables: [(&str, Vec<Row>); 9] = [
        (
            "/interface/bridge",
            vec![row(&[
                ("name", "bridge-LAN"),
                ("comment", "studio-lan:done"),
            ])],
        ),
        (
            "/system/script",
            vec![row(&[
                ("name", "studio-step3"),
                ("comment", "studio:verified:3:3:x"),
            ])],
        ),
        (
            "/ip/address",
            vec![
                row(&[
                    (".id", "*a"),
                    ("address", "192.168.1.1/24"),
                    ("interface", "bridge-LAN"),
                ]),
                row(&[
                    (".id", "*b"),
                    ("address", "100.70.1.2/32"),
                    ("interface", "pppoe-WAN1"),
                ]),
            ],
        ),
        (
            "/interface/list/member",
            vec![row(&[("list", "WAN"), ("interface", "pppoe-WAN1")])],
        ),
        (
            "/ip/firewall/filter",
            vec![
                row(&[(".id", "*f1"), ("chain", "input"), ("action", "accept")]),
                row(&[
                    (".id", "*f2"),
                    ("chain", "input"),
                    ("action", "drop"),
                    ("comment", "Bootstrap block WAN management"),
                ]),
            ],
        ),
        (
            "/ip/service",
            vec![row(&[
                (".id", "*s"),
                ("name", "api-ssl"),
                ("address", "192.168.1.0/24"),
                ("disabled", "false"),
            ])],
        ),
        ("/interface/wireguard", vec![]),
        (
            "/ip/cloud",
            vec![row(&[
                ("dns-name", "abc.sn.mynetname.net"),
                ("public-address", "203.0.113.5"),
            ])],
        ),
        ("/system/identity", vec![row(&[("name", "LAB")])]),
    ];
    for (path, rows) in tables {
        fake.0.borrow_mut().tables.insert(path.into(), rows);
    }
    fake
}

fn options(endpoint: &str) -> VpnOptions {
    VpnOptions {
        endpoint: endpoint.into(),
        port: 51820,
        router_ip: Ipv4Addr::new(10, 241, 0, 1),
    }
}

fn run(fake: &Fake, options: &VpnOptions, stored: &mut usize) -> Result<VpnResult> {
    let handle = fake.clone();
    wireguard_with(
        &mut || Ok(handle.clone()),
        "192.168.1.1/24",
        "CA",
        options,
        &mut |_| {
            *stored += 1;
            Ok(())
        },
        Duration::ZERO,
    )
}

fn table(fake: &Fake, path: &str) -> Vec<Row> {
    fake.0
        .borrow()
        .tables
        .get(path)
        .cloned()
        .unwrap_or_default()
}

fn adds(fake: &Fake) -> Vec<Vec<String>> {
    fake.0
        .borrow()
        .log
        .iter()
        .filter(|w| w[0].ends_with("/add"))
        .cloned()
        .collect()
}

#[test]
fn keeps_lan_api_ssl_and_places_accepts_before_the_first_drop() {
    let fake = router();
    let mut stored = 0;
    let result = run(&fake, &options(""), &mut stored).unwrap();
    assert_eq!(stored, 1);
    assert_eq!(result.profile.endpoint, "abc.sn.mynetname.net");
    // TLS qua VPN xác minh theo tên trên chứng chỉ Bước 1 (IP LAN).
    assert_eq!(result.profile.tls_name, "192.168.1.1");
    assert_eq!(result.warnings.len(), 1, "sau CGNAT phải cảnh báo");
    assert_eq!(
        field(&table(&fake, "/ip/service")[0], "address"),
        "192.168.1.0/24,10.241.0.2/32"
    );
    let rules: Vec<_> = adds(&fake)
        .into_iter()
        .filter(|w| w[0] == "/ip/firewall/filter/add")
        .collect();
    assert_eq!(rules.len(), 2);
    assert!(rules
        .iter()
        .all(|w| w.contains(&"=place-before=*f2".into())));
    assert!(rules[0].contains(&"=dst-port=51820".into()));
    assert!(rules[1].contains(&"=dst-port=8729".into()));
    let log = fake.0.borrow().log.clone();
    assert!(!log
        .iter()
        .any(|w| w[0] == "/execute" || w[0] == "/file/add"));
}

#[test]
fn manual_endpoint_does_not_touch_cloud_settings() {
    let fake = router();
    let result = run(&fake, &options("vpn.example.com"), &mut 0).unwrap();
    assert_eq!(result.profile.endpoint, "vpn.example.com");
    assert!(!fake.0.borrow().log.iter().any(|w| w[0] == "/ip/cloud/set"));
}

#[test]
fn rolls_back_everything_when_a_step_fails() {
    for fail in ["=dst-port=8729", "=address=192.168.1.0/24,10.241.0.2/32"] {
        let fake = router();
        fake.0.borrow_mut().fail = vec![fail];
        let error = run(&fake, &options(""), &mut 0).err().unwrap();
        assert!(error.contains("Đã gỡ"), "{error}");
        assert!(table(&fake, "/interface/wireguard").is_empty());
        assert!(table(&fake, "/interface/wireguard/peers").is_empty());
        assert_eq!(table(&fake, "/ip/address").len(), 2);
        assert_eq!(table(&fake, "/ip/firewall/filter").len(), 2);
        assert_eq!(
            field(&table(&fake, "/ip/service")[0], "address"),
            "192.168.1.0/24"
        );
    }
}

#[test]
fn refuses_before_creating_keys_or_changing_the_router() {
    let cases: [(&str, fn(&mut Router)); 4] = [
        ("Bước 3", |r| {
            r.tables.remove("/system/script");
        }),
        ("đã có WireGuard", |r| {
            r.tables
                .get_mut("/interface/wireguard")
                .unwrap()
                .push(row(&[("name", "wg-st-0000")]));
        }),
        ("trùng một địa chỉ", |r| {
            r.tables
                .get_mut("/ip/address")
                .unwrap()
                .push(row(&[("address", "10.241.0.9/16")]));
        }),
        ("chưa có firewall", |r| {
            r.tables.remove("/ip/firewall/filter");
        }),
    ];
    for (wanted, change) in cases {
        let fake = router();
        change(&mut fake.0.borrow_mut());
        let mut stored = 0;
        let error = run(&fake, &options("vpn.example.com"), &mut stored)
            .err()
            .unwrap();
        assert!(error.contains(wanted), "{wanted}: {error}");
        assert_eq!(stored, 0);
        assert!(adds(&fake).is_empty());
    }
    // CHR không có Cloud và không nhập endpoint.
    let fake = router();
    fake.0.borrow_mut().tables.remove("/ip/cloud");
    let error = run(&fake, &options(""), &mut 0).err().unwrap();
    assert!(error.contains("Cloud"), "{error}");
    assert!(adds(&fake).is_empty());
}

/// Router giả nói đúng giao thức API trên 127.0.0.1: lệnh lỗi trả `!trap` rồi `!done`.
fn serve(router: Router) -> (std::net::SocketAddr, Arc<Mutex<Router>>) {
    let router = Arc::new(Mutex::new(router));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let shared = router.clone();
    thread::spawn(move || {
        for socket in listener.incoming() {
            let mut socket = socket.unwrap();
            let router = shared.clone();
            thread::spawn(move || {
                while let Ok(words) = codec::receive(&mut socket) {
                    let words: Vec<&str> = words.iter().map(String::as_str).collect();
                    let reply = router.lock().unwrap().handle(&words);
                    match reply {
                        Ok(rows) => {
                            for row in rows {
                                let attributes: Vec<String> =
                                    row.iter().map(|(k, v)| format!("={k}={v}")).collect();
                                let mut sentence = vec!["!re"];
                                sentence.extend(attributes.iter().map(String::as_str));
                                codec::send(&mut socket, &sentence).unwrap();
                            }
                        }
                        Err(_) => codec::send(&mut socket, &["!trap", "=message=bi-mat"]).unwrap(),
                    }
                    codec::send(&mut socket, &["!done"]).unwrap();
                }
            });
        }
    });
    (address, router)
}

fn over_wire(change: impl FnOnce(&mut Router)) -> (Result<VpnResult>, Arc<Mutex<Router>>) {
    let fake = router();
    change(&mut fake.0.borrow_mut());
    let prepared = std::mem::take(&mut *fake.0.borrow_mut());
    let (address, shared) = serve(prepared);
    let result = wireguard_with(
        &mut || {
            Ok(TimedStream {
                stream: Box::new(TcpStream::connect(address).unwrap()),
                deadline: Instant::now(),
                broken: false,
            })
        },
        "192.168.1.1",
        "CA",
        &options(""),
        &mut |_| Ok(()),
        Duration::ZERO,
    );
    (result, shared)
}

fn rows(router: &Arc<Mutex<Router>>, path: &str) -> Vec<Row> {
    router
        .lock()
        .unwrap()
        .tables
        .get(path)
        .cloned()
        .unwrap_or_default()
}

#[test]
fn a_trap_over_the_wire_is_rolled_back_completely() {
    let (result, shared) = over_wire(|r| r.fail = vec!["=dst-port=8729"]);
    let error = result.err().unwrap();
    assert!(
        error.contains("Đã gỡ") && !error.contains("bi-mat"),
        "{error}"
    );
    assert!(rows(&shared, "/interface/wireguard").is_empty());
    assert!(rows(&shared, "/interface/wireguard/peers").is_empty());
    assert_eq!(rows(&shared, "/ip/address").len(), 2);
    assert_eq!(rows(&shared, "/ip/firewall/filter").len(), 2);
}

#[test]
fn never_reports_removed_while_something_is_left() {
    for stuck in [
        "/interface/wireguard/remove",
        "/interface/wireguard/peers/remove",
    ] {
        let (result, shared) = over_wire(|r| r.fail = vec!["=dst-port=8729", stuck]);
        let error = result.err().unwrap();
        assert!(error.contains("CHƯA gỡ"), "{error}");
        // Các mục khác vẫn được gỡ.
        assert_eq!(rows(&shared, "/ip/firewall/filter").len(), 2);
        assert_eq!(rows(&shared, "/ip/address").len(), 2);
    }
}

#[test]
fn restores_ddns_when_a_later_step_fails() {
    for fail in [vec!["=dst-port=8729"], vec!["/interface/wireguard/add"]] {
        let (result, shared) = over_wire(|r| {
            r.fail = fail;
            r.tables.get_mut("/ip/cloud").unwrap()[0].insert("ddns-enabled".into(), "auto".into());
        });
        assert!(result.is_err());
        assert_eq!(
            field(&rows(&shared, "/ip/cloud")[0], "ddns-enabled"),
            "auto"
        );
    }
    let (result, shared) = over_wire(|r| {
        r.tables.get_mut("/ip/cloud").unwrap()[0].insert("ddns-enabled".into(), "auto".into());
    });
    assert!(result.is_ok());
    assert_eq!(field(&rows(&shared, "/ip/cloud")[0], "ddns-enabled"), "yes");
}

#[test]
fn falls_back_to_the_old_session_when_no_new_one_opens() {
    let fake = router();
    fake.0.borrow_mut().fail = vec!["=dst-port=8729"];
    let mut opened = 0;
    let handle = fake.clone();
    let error = wireguard_with(
        &mut || {
            opened += 1;
            if opened == 1 {
                Ok(handle.clone())
            } else {
                Err("Lỗi giao tiếp RouterOS (TimedOut).".into())
            }
        },
        "192.168.1.1",
        "CA",
        &options("vpn.example.com"),
        &mut |_| Ok(()),
        Duration::ZERO,
    )
    .err()
    .unwrap();
    assert!(error.contains("Đã gỡ"), "{error}");
    assert!(table(&fake, "/interface/wireguard").is_empty());
}

/// Router 7.24: trường nguồn tên `available-from`, có thêm mục dynamic trùng tên.
fn router_available_from(sources: &str) -> Fake {
    let fake = router();
    fake.0.borrow_mut().tables.insert(
        "/ip/service".into(),
        vec![
            row(&[
                (".id", "*d"),
                ("name", "api-ssl"),
                ("dynamic", "true"),
                ("disabled", "false"),
            ]),
            row(&[
                (".id", "*s"),
                ("name", "api-ssl"),
                ("available-from", sources),
                ("disabled", "false"),
            ]),
        ],
    );
    fake
}

fn service_sets(fake: &Fake) -> Vec<Vec<String>> {
    fake.0
        .borrow()
        .log
        .iter()
        .filter(|w| w[0] == "/ip/service/set")
        .cloned()
        .collect()
}

#[test]
fn appends_the_client_to_available_from() {
    let fake = router_available_from("192.168.1.0/24");
    run(&fake, &options("vpn.example.com"), &mut 0).unwrap();
    assert_eq!(
        service_sets(&fake),
        [[
            "/ip/service/set",
            "=.id=*s",
            "=available-from=192.168.1.0/24,10.241.0.2/32"
        ]]
    );
    let services = table(&fake, "/ip/service");
    assert_eq!(field(&services[0], "available-from"), "");
    assert!(!services[1].contains_key("address"));
    // Proplist phải xin cả hai tên, nếu không router thật không trả trường mới.
    assert!(fake
        .0
        .borrow()
        .log
        .iter()
        .filter(|w| w[0] == "/ip/service/print")
        .all(|w| w[1].contains(",address,available-from")));
}

#[test]
fn leaves_an_unrestricted_available_from_alone() {
    let fake = router_available_from("");
    run(&fake, &options("vpn.example.com"), &mut 0).unwrap();
    assert!(service_sets(&fake).is_empty());
}

#[test]
fn restores_available_from_after_it_was_changed() {
    let fake = router_available_from("192.168.1.0/24");
    let handle = fake.clone();
    let mut opened = 0;
    // Set nguồn xong thì không mở được phiên mới: phải hoàn tác bằng phiên cũ.
    let error = wireguard_with(
        &mut || {
            opened += 1;
            if opened == 1 {
                Ok(handle.clone())
            } else {
                Err("Lỗi giao tiếp RouterOS (TimedOut).".into())
            }
        },
        "192.168.1.1",
        "CA",
        &options("vpn.example.com"),
        &mut |_| Ok(()),
        Duration::ZERO,
    )
    .err()
    .unwrap();
    assert!(error.contains("Đã gỡ"), "{error}");
    assert_eq!(service_sets(&fake).len(), 2);
    assert_eq!(
        field(&table(&fake, "/ip/service")[1], "available-from"),
        "192.168.1.0/24"
    );
    assert!(table(&fake, "/interface/wireguard").is_empty());
}

#[test]
fn reports_when_available_from_cannot_be_restored() {
    // Lệnh trả nguồn cũ bị từ chối sau khi đã thêm IP client.
    let fake = router_available_from("192.168.1.0/24");
    fake.0.borrow_mut().fail = vec!["=available-from=192.168.1.0/24"];
    let handle = fake.clone();
    let mut opened = 0;
    let error = wireguard_with(
        &mut || {
            opened += 1;
            if opened == 1 {
                Ok(handle.clone())
            } else {
                Err("Lỗi giao tiếp RouterOS (TimedOut).".into())
            }
        },
        "192.168.1.1",
        "CA",
        &options("vpn.example.com"),
        &mut |_| Ok(()),
        Duration::ZERO,
    )
    .err()
    .unwrap();
    assert!(error.contains("CHƯA gỡ"), "{error}");
}

#[test]
fn accepts_a_router_installed_page_by_page() {
    for (state, ok) in [("verified", true), ("ok", false)] {
        let fake = router();
        let comment = format!("studio:{state}:2:2:x");
        fake.0.borrow_mut().tables.insert(
            "/system/script".into(),
            vec![row(&[("name", "studio-step32"), ("comment", &comment)])],
        );
        assert_eq!(run(&fake, &options(""), &mut 0).is_ok(), ok, "{state}");
        assert_eq!(adds(&fake).is_empty(), !ok, "{state}");
    }
}
