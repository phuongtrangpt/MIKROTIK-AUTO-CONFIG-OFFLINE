use super::*;
use crate::{netwatch::tests::INSTALLER, netwatch::Project, Row};
use std::{cell::RefCell, net::IpAddr, rc::Rc};
use zeroize::Zeroizing;

#[derive(Default)]
struct Router {
    log: Vec<Vec<String>>,
    version: &'static str,
    ntp: &'static str,
    script_comment: Option<&'static str>,
    marker: String,
    files: Vec<(String, usize)>,
    import_fails: bool,
}

#[derive(Clone)]
struct Fake(Rc<RefCell<Router>>);

fn row(pairs: &[(&str, &str)]) -> Row {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

impl Api for Fake {
    fn call(&mut self, words: &[&str]) -> Result<Vec<Row>> {
        let mut router = self.0.borrow_mut();
        router
            .log
            .push(words.iter().map(|w| w.to_string()).collect());
        let value = |key: &str| {
            words
                .iter()
                .find_map(|w| w.strip_prefix(key))
                .unwrap_or("")
                .to_string()
        };
        Ok(match words[0] {
            "/system/resource/print" => vec![row(&[
                ("version", router.version),
                ("free-memory", "90000000"),
                ("free-hdd-space", "7000000"),
            ])],
            "/interface/bridge/print" => vec![row(&[("comment", "studio-lan:done")])],
            "/ip/address/print" => vec![row(&[("address", "192.168.1.1/24")])],
            "/system/device-mode/print" => vec![row(&[("fetch", "true"), ("scheduler", "true")])],
            "/system/ntp/client/print" => vec![row(&[("status", router.ntp)])],
            "/interface/list/member/print" => vec![
                row(&[("list", "WAN"), ("interface", "pppoe-WAN1")]),
                row(&[("list", "LAN"), ("interface", "bridge-LAN")]),
                row(&[("list", "WAN"), ("interface", "ether2")]),
            ],
            "/system/script/print" => match value("?name=").as_str() {
                "studio-step3" => vec![row(&[("comment", "studio:verified:3:3:x")])],
                "studio-step5" if !router.marker.is_empty() => {
                    vec![row(&[(".id", "*5"), ("comment", &router.marker)])]
                }
                "netwatch-collect" => router
                    .script_comment
                    .map(|c| vec![row(&[("comment", c)])])
                    .unwrap_or_default(),
                _ => vec![],
            },
            "/system/script/add" | "/system/script/set" => {
                router.marker = value("=comment=");
                vec![]
            }
            "/file/add" => {
                let size = value("=contents=").len();
                router.files.push((value("=name="), size));
                vec![]
            }
            "/file/print" => router
                .files
                .iter()
                .filter(|(name, _)| value("?name=").is_empty() || value("?name=") == *name)
                .map(|(name, size)| {
                    row(&[(".id", name), ("name", name), ("size", &size.to_string())])
                })
                .collect(),
            "/file/remove" => {
                let id = value("=.id=");
                router.files.retain(|(name, _)| *name != id);
                vec![]
            }
            "/execute" => {
                let state = if router.import_fails { "error" } else { "ok" };
                router.marker = format!("studio:{state}:1:1:netwatch");
                vec![]
            }
            _ => vec![],
        })
    }
    fn call_within(&mut self, words: &[&str], _limit: Duration) -> Result<Vec<Row>> {
        self.call(words)
    }
    fn local_ip(&self) -> Option<IpAddr> {
        None
    }
}

fn router() -> Fake {
    Fake(Rc::new(RefCell::new(Router {
        version: "7.21.5 (stable)",
        ntp: "synchronized",
        ..Router::default()
    })))
}

fn id() -> String {
    format!("net-{}", "0".repeat(32))
}

#[derive(Default)]
struct Server {
    calls: Vec<String>,
    exists: bool,
    name: &'static str,
    installer: Option<String>,
    seen: bool,
    paired: bool,
}

#[derive(Clone)]
struct FakeServer(Rc<RefCell<Server>>);

impl Service for FakeServer {
    fn projects(&mut self) -> Result<Vec<Project>> {
        let server = self.0.borrow();
        Ok(vec![Project {
            id: id(),
            name: server.name.into(),
            model: "hEX".into(),
            mode: "infrastructure".into(),
            last_seen: Some(if server.paired && server.seen {
                200
            } else {
                100
            }),
        }])
    }
    fn create(&mut self, name: &str, _model: &str, _mode: &str) -> Result<Project> {
        self.0.borrow_mut().calls.push(format!("create {name}"));
        Ok(self.projects()?.remove(0))
    }
    fn configure(&mut self, _id: &str, wans: &[String]) -> Result<()> {
        self.0
            .borrow_mut()
            .calls
            .push(format!("configure {}", wans.join(",")));
        Ok(())
    }
    fn pair(&mut self, _id: &str, version: &str, replace: bool) -> Result<Pair> {
        let mut server = self.0.borrow_mut();
        server.calls.push(format!("pair {version} {replace}"));
        if server.exists && !replace {
            return Ok(Pair::Exists);
        }
        server.paired = true;
        let script = server
            .installer
            .clone()
            .unwrap_or_else(|| INSTALLER.replace("\r\n", "\n"));
        Ok(Pair::Installer(Zeroizing::new(script)))
    }
}

fn server() -> FakeServer {
    FakeServer(Rc::new(RefCell::new(Server {
        name: "Khách A",
        seen: true,
        ..Server::default()
    })))
}

fn request(project_id: &str, name: &str, replace: bool) -> NetwatchRequest {
    NetwatchRequest {
        project_id: project_id.into(),
        name: name.into(),
        model: "hEX".into(),
        mode: "infrastructure".into(),
        replace,
        ca_pem: String::new(),
    }
}

fn run(fake: &Fake, server: &FakeServer, request: &NetwatchRequest) -> Result<NetwatchOutcome> {
    let handle = fake.clone();
    install_with(
        &mut || Ok(handle.clone()),
        "192.168.1.1",
        &mut || Ok(server.clone()),
        request,
        &Timing {
            wait: Duration::from_millis(30),
            seen: Duration::from_millis(5),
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

#[test]
fn installs_as_a_separate_file_and_waits_for_data() {
    let (fake, server) = (router(), server());
    let outcome = run(&fake, &server, &request("", "Khách B", false)).unwrap();
    assert_eq!(outcome.status, "receiving");
    assert_eq!(
        server.0.borrow().calls,
        [
            "create Khách B",
            "pair 7.21.5 (stable) false",
            "configure pppoe-WAN1,ether2"
        ]
    );
    assert_eq!(sent(&fake, "/certificate/settings/set"), 1);
    let log = fake.0.borrow().log.clone();
    assert!(log
        .iter()
        .any(|w| w[0] == "/file/add" && w[1] == "=name=studio-setup-netwatch.rsc"));
    assert!(
        fake.0.borrow().files.is_empty(),
        "tệp chứa khóa phải bị xóa"
    );
}

#[test]
fn reports_waiting_conflict_and_import_failure() {
    let (fake, silent) = (router(), server());
    silent.0.borrow_mut().seen = false;
    assert_eq!(
        run(&fake, &silent, &request(&id(), "", false))
            .unwrap()
            .status,
        "waiting"
    );

    let (fake, existing) = (router(), server());
    existing.0.borrow_mut().exists = true;
    let outcome = run(&fake, &existing, &request(&id(), "", false)).unwrap();
    assert_eq!((outcome.status, outcome.project_id), ("needsReplace", id()));
    assert_eq!(sent(&fake, "/file/add"), 0);
    // Chưa đồng ý thay khóa thì danh sách WAN trên máy chủ giữ nguyên.
    assert_eq!(existing.0.borrow().calls, ["pair 7.21.5 (stable) false"]);
    assert_eq!(
        run(&fake, &existing, &request(&id(), "", true))
            .unwrap()
            .status,
        "receiving"
    );

    let (fake, broken) = (router(), server());
    fake.0.borrow_mut().import_fails = true;
    broken.0.borrow_mut().seen = false;
    let error = run(&fake, &broken, &request(&id(), "", false)).unwrap_err();
    assert!(error.contains("tạo lại khóa"), "{error}");
    assert!(fake.0.borrow().files.is_empty());
}

#[test]
fn never_sends_an_unexpected_installer_to_the_router() {
    let (fake, hostile) = (router(), server());
    hostile.0.borrow_mut().installer = Some("/system reset-configuration\n".into());
    let error = run(&fake, &hostile, &request(&id(), "", false)).unwrap_err();
    assert!(error.contains("Chưa đưa lên router"), "{error}");
    assert_eq!(sent(&fake, "/file/add") + sent(&fake, "/execute"), 0);
}

#[test]
fn checks_the_router_before_asking_for_a_key() {
    let cases: [(&str, fn(&mut Router)); 4] = [
        ("7.17", |r| r.version = "7.16.2 (stable)"),
        ("NTP", |r| r.ntp = "waiting"),
        ("không do NetWatch", |r| r.script_comment = Some("của tôi")),
        ("CA", |r| r.version = "7.18"),
    ];
    for (wanted, change) in cases {
        let (fake, server) = (router(), server());
        change(&mut fake.0.borrow_mut());
        let error = run(&fake, &server, &request("", "B", false)).unwrap_err();
        assert!(error.contains(wanted), "{wanted}: {error}");
        assert!(server.0.borrow().calls.is_empty());
    }
    // Trùng tên thì không tạo, không xin khóa.
    let (fake, server) = (router(), server());
    assert!(run(&fake, &server, &request("", " khách a ", false))
        .unwrap_err()
        .contains("cùng tên"));
    assert!(server.0.borrow().calls.is_empty());
    assert_eq!(version("7.19rc2 (testing)"), Some((7, 19)));
}

#[test]
fn a_failed_login_leaves_the_router_untouched() {
    let fake = router();
    let handle = fake.clone();
    let error = install_with(
        &mut || Ok(handle.clone()),
        "192.168.1.1",
        &mut || Err::<FakeServer, _>("Sai tên đăng nhập.".to_string()),
        &request("", "B", false),
        &Timing {
            wait: Duration::ZERO,
            seen: Duration::ZERO,
            poll: Duration::ZERO,
        },
    )
    .unwrap_err();
    assert!(error.contains("Sai tên"));
    assert!(fake.0.borrow().log.iter().all(|w| w[0].ends_with("/print")));
}
