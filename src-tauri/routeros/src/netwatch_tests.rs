//! Máy chủ NetWatch giả trên 127.0.0.1. Không kết nối máy chủ thật.
use super::*;
use std::{net::TcpListener, sync::mpsc, thread};

pub(crate) const INSTALLER: &str = TEMPLATE_INFRASTRUCTURE;

fn installer() -> String {
    INSTALLER.replace("\r\n", "\n")
}

fn id() -> String {
    format!("net-{}", "0".repeat(32))
}

fn reply(status: &str, headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

fn login_ok() -> String {
    reply(
        "303 See Other",
        "Set-Cookie: netwatch=abc.123; HttpOnly; Secure\r\nLocation: /\r\n",
        "",
    )
}

/// Trả lần lượt các phản hồi; gửi lại nguyên văn từng yêu cầu nhận được.
fn server(replies: Vec<String>) -> (Dial, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        for answer in replies {
            let (mut socket, _) = listener.accept().unwrap();
            let mut data = Vec::new();
            let mut buffer = [0u8; 4096];
            loop {
                let read = socket.read(&mut buffer).unwrap();
                data.extend_from_slice(&buffer[..read]);
                let text = String::from_utf8_lossy(&data).into_owned();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|l| l.strip_prefix("Content-Length: "))
                        .map_or(0, |v| v.parse().unwrap());
                    if body.len() >= length {
                        sender.send(text.clone()).unwrap();
                        break;
                    }
                }
                if read == 0 {
                    break;
                }
            }
            socket.write_all(answer.as_bytes()).unwrap();
        }
    });
    let dial: Dial = Box::new(move || {
        TcpStream::connect(address)
            .map(|s| Box::new(Deadline::new(s, HTTP_TIMEOUT)) as Box<dyn Stream>)
            .map_err(|_| "không kết nối được máy chủ giả".into())
    });
    (dial, receiver)
}

fn account() -> Account {
    Account {
        username: "admin".into(),
        password: "p@ss &=word".into(),
    }
}

#[test]
fn logs_in_with_origin_and_uses_the_cookie() {
    let projects = format!(
        r#"{{"projects":[{{"id":"main","name":"Mạng chính","model":"MikroTik","vendor":"mikrotik","mode":"infrastructure","lastSeen":null}},{{"id":"{}","name":"A","model":"hEX","mode":"pppoe","lastSeen":1700000000000}},{{"id":"net-xyz","name":"xấu"}},{{"id":"main","vendor":"nec"}}]}}"#,
        id()
    );
    // Máy chủ Node gửi chunked khi không đặt Content-Length.
    let chunked = format!(
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{projects}\r\n0\r\n\r\n",
        projects.len()
    );
    let (dial, requests) = server(vec![login_ok(), chunked]);
    let mut client = Client::login_with(dial, &account()).unwrap();
    let list = client.projects().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[1].last_seen, Some(1_700_000_000_000));
    let login = requests.recv().unwrap();
    assert!(login.starts_with("POST /login HTTP/1.1\r\n"));
    assert!(login.contains("Origin: https://mang.vietphuong.io.vn\r\n"));
    assert!(login.ends_with("username=admin&password=p%40ss%20%26%3Dword"));
    assert!(!login.contains("Cookie:"));
    assert!(requests
        .recv()
        .unwrap()
        .contains("Cookie: netwatch=abc.123\r\n"));
}

#[test]
fn maps_login_failures_without_server_text() {
    for (status, wanted) in [
        ("401 Unauthorized", "Sai tên"),
        ("429 Too Many Requests", "5 phút"),
        ("403 Forbidden", "Origin"),
        ("200 OK", "HTTP 200"),
    ] {
        let (dial, _requests) = server(vec![reply(status, "", "bi-mat-may-chu")]);
        let error = Client::login_with(dial, &account()).err().unwrap();
        assert!(error.contains(wanted), "{error}");
        assert!(!error.contains("bi-mat") && !error.contains("p@ss"));
    }
}

#[test]
fn creates_configures_and_pairs() {
    let created = format!(
        r#"{{"project":{{"id":"{}","name":"A","model":"hEX","vendor":"mikrotik","mode":"infrastructure"}},"projects":[]}}"#,
        id()
    );
    let (dial, requests) = server(vec![
        login_ok(),
        reply("200 OK", "", &created),
        reply("200 OK", "", r#"{"ok":true}"#),
        reply("409 Conflict", "", r#"{"error":"Đã có khóa"}"#),
        reply("200 OK", "", &installer()),
        reply("400 Bad Request", "", r#"{"error":"token=abc"}"#),
    ]);
    let mut client = Client::login_with(dial, &account()).unwrap();
    assert!(client.create(" ", "hEX", "infrastructure").is_err());
    assert!(client.create("A", "lạ", "infrastructure").is_err());
    let project = client.create(" A ", "hEX", "infrastructure").unwrap();
    client
        .configure(&project.id, &["pppoe-WAN1".into(), "ether2".into()])
        .unwrap();
    assert!(matches!(
        client.pair(&project.id, "7.21.5 (stable)", false),
        Ok(Pair::Exists)
    ));
    match client.pair(&project.id, "7.21.5 (stable)", true) {
        Ok(Pair::Installer(script)) => {
            check_installer(&script, &project.id, "infrastructure").unwrap()
        }
        _ => panic!("phải nhận bộ cài"),
    }
    let error = client.pair(&project.id, "7.21.5", true).err().unwrap();
    assert!(error.contains("HTTP 400") && !error.contains("token"));
    assert!(client.pair("net-x&y", "7.21.5", true).is_err());
    let sent: Vec<String> = requests.try_iter().collect();
    assert!(sent[1].contains(r#""name":"A""#));
    assert!(sent[2].starts_with(&format!("POST /api/config?project={} ", id())));
    assert!(sent[2].contains(r#""wans":["pppoe-WAN1","ether2"]"#));
    assert!(sent[2].contains(r#""manual":true"#));
    assert!(sent[4].contains(r#""replace":true"#));
}

#[test]
fn bounds_responses_and_parses_partial_data() {
    assert!(
        parse_response(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nab", false)
            .unwrap()
            .is_none()
    );
    assert!(parse_response(
        b"HTTP/1.1 200 OK\r\nContent-Length: 99999999\r\n\r\n",
        false
    )
    .is_err());
    assert!(dechunk(b"ffffffff\r\n").is_err());
    assert!(dechunk(b"5\r\nab").unwrap().is_none());
    assert!(dechunk(b"zz\r\n").is_err());
    assert!(parse_response(&vec![b'a'; MAX_HEADER + 1], false).is_err());
    assert!(parse_response(b"rac\r\n\r\n", true).is_err());
}

#[test]
fn one_deadline_covers_handshake_and_slow_replies() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        // Phiên 1: im lặng khi handshake. Phiên 2: trả nhỏ giọt, không bao giờ đủ.
        let (silent, _) = listener.accept().unwrap();
        let (mut slow, _) = listener.accept().unwrap();
        for byte in b"HTTP/1.1 200 OK\r\n".iter().cycle().take(200) {
            if slow.write_all(&[*byte]).is_err() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        drop(silent);
    });
    let limit = Duration::from_millis(300);
    let started = Instant::now();
    let error = handshake(TcpStream::connect(address).unwrap(), HOST, limit)
        .err()
        .unwrap();
    assert!(
        error.contains("không phản hồi kịp") && !error.contains("chứng chỉ"),
        "{error}"
    );
    let mut stream = Deadline::new(TcpStream::connect(address).unwrap(), limit);
    let error = exchange(&mut stream, b"GET / HTTP/1.1\r\n\r\n")
        .err()
        .unwrap();
    assert!(error.contains("kịp"), "{error}");
    // Máy chủ giả giữ kết nối khoảng 4 giây: phải thoát theo hạn tổng, sớm hơn nhiều.
    assert!(started.elapsed() < Duration::from_secs(3));
    drop(stream);
    server.join().unwrap();
}

#[test]
fn a_truncated_project_list_is_an_error() {
    let many = format!(
        r#"{{"projects":[{}]}}"#,
        vec![r#"{"id":"main","name":"a"}"#; MAX_PROJECTS + 1].join(",")
    );
    let (dial, _requests) = server(vec![login_ok(), reply("200 OK", "", &many)]);
    let mut client = Client::login_with(dial, &account()).unwrap();
    assert!(client.projects().unwrap_err().contains("quá nhiều"));
}

#[test]
fn accepts_only_the_known_installer_skeleton() {
    let good = installer();
    check_installer(&good, &id(), "infrastructure").unwrap();
    // Khóa và mã dự án khác khuôn vẫn nhận; dự án `main` không có tham số project.
    let other = format!("net-{}", "a1".repeat(16));
    let changed = good
        .replace(&"f".repeat(64), &"0c".repeat(32))
        .replace(&id(), &other);
    check_installer(&changed, &other, "infrastructure").unwrap();
    let main = good.replace(&format!("?project={}", id()), "");
    check_installer(&main, "main", "infrastructure").unwrap();
    check_installer(&TEMPLATE_PPPOE.replace("\r\n", "\n"), &id(), "pppoe").unwrap();
    // Sai dự án, sai nhịp theo loại dự án.
    assert!(check_installer(&good, "main", "infrastructure").is_err());
    assert!(check_installer(&good, &id(), "pppoe").is_err());
    for (from, to) in [
        // Thêm lệnh ngoài chuỗi.
        (
            ":global netwatchTick 0\n",
            "/user add name=x group=full\n:global netwatchTick 0\n",
        ),
        // Mở rộng quyền của script.
        (
            "policy=read,test source=$nwSource\n} else",
            "policy=read,write,policy source=$nwSource\n} else",
        ),
        // Mã chạy ngay lúc import.
        (
            ":local nwSource \"",
            ":local nwSource \"$[/system reset-configuration]",
        ),
        // Lệnh lạ trong bộ thu thập.
        (
            "\\n    :local nwTransmit do={",
            "\\n    /user print\\n    :local nwTransmit do={",
        ),
        // Gửi dữ liệu nơi khác, bỏ HTTPS hoặc bỏ xác minh chứng chỉ.
        (
            "url=\\\"https://mang.vietphuong.io.vn",
            "url=\\\"https://evil.example",
        ),
        ("url=\\\"https://", "url=\\\"http://"),
        ("check-certificate=yes", "check-certificate=no"),
        ("# NetWatch MikroTik installer v7", "# NetWatch installer"),
        // Khóa không phải hex.
        ("Bearer f", "Bearer $"),
    ] {
        let bad = good.replacen(from, to, 1);
        assert_ne!(bad, good, "{from}");
        assert!(
            check_installer(&bad, &id(), "infrastructure").is_err(),
            "{to}"
        );
    }
    assert!(check_installer(&format!("{good}/system reboot\n"), &id(), "infrastructure").is_err());
    let huge = good.replace("NetWatch: metrics", &"x".repeat(MAX_INSTALLER));
    assert!(check_installer(&huge, &id(), "infrastructure").is_err());
}

#[test]
fn reads_only_a_strict_version_string() {
    for page in [
        "<small>v1.0.33</small>",
        "<footer>NetWatch v1.0.33 </footer><i>v1.0.33</i>",
        // Đoạn HTML thô của trang /login thật (22/12/2026).
        "<footer>NetWatch v1.0.33 · © 2026 Việt Phương</footer>",
    ] {
        assert_eq!(parse_version(page).as_deref(), Some("1.0.33"), "{page}");
    }
    for page in [
        "",
        "<p>1.0.33</p>",
        "<p>v1.0</p>",
        "<p>v1.0.33.4</p>",
        "<p>v1.0.33-beta</p>",
        "<p>v1.0.x</p>",
        "<p>v1.0.99999</p>",
        "<p>dev1.0.33</p>",
        "<script src=\"/a.js?v1.0.33\"></script>",
        "<p>v1.0.33</p><p>v2.0.0</p>",
    ] {
        assert_eq!(parse_version(page), None, "{page}");
    }
}

#[test]
fn reads_the_version_without_the_cookie_and_keeps_the_session() {
    let (dial, requests) = server(vec![
        login_ok(),
        reply("200 OK", "", "<small>v1.0.34</small>"),
        reply("303 See Other", "Location: /\r\n", "<p>v1.0.34</p>"),
        reply("200 OK", "", r#"{"projects":[]}"#),
    ]);
    let mut client = Client::login_with(dial, &account()).unwrap();
    assert_eq!(client.server_version().as_deref(), Some("1.0.34"));
    assert_eq!(client.server_version(), None);
    client.projects().unwrap();
    let sent: Vec<String> = requests.try_iter().collect();
    assert!(sent[1].starts_with("GET /login HTTP/1.1\r\n") && !sent[1].contains("Cookie:"));
    assert!(sent[3].contains("Cookie: netwatch=abc.123\r\n"));
}

#[test]
fn explains_a_wrong_ingest_address() {
    let script = TEMPLATE_INFRASTRUCTURE.replace(ORIGIN, "http://192.168.1.50:8080");
    let error = check_installer(&script, TEMPLATE_PROJECT, "infrastructure").unwrap_err();
    assert!(error.contains("ingest_url"), "{error}");
}
