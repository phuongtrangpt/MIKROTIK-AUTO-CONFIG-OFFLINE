//! Client HTTPS tối thiểu cho máy chủ NetWatch (bản [`SUPPORTED_VERSION`]) và kiểm tra bộ cài nó trả về.
//!
//! Chứng chỉ và tên máy chủ luôn được xác minh bằng kho CA của hệ điều hành. Mật khẩu,
//! cookie và khóa cài đặt chỉ nằm trong bộ nhớ, không ghi log, không đưa vào thông báo lỗi.
//!
//! **Mô hình tin cậy bộ cài:** đó là script từ bên ngoài, chạy trên router bằng quyền của
//! tài khoản đang đăng nhập. [`check_installer`] chỉ cho qua bộ cài trùng từng byte với khuôn
//! bản 1.0.33 nhúng trong ứng dụng; chỉ khóa 64 ký tự hex và mã dự án được khác.
//!
//! **Giới hạn:** khuôn lấy từ kho netwatch, chưa đối chiếu với bộ cài thật do máy chủ trả;
//! máy chủ đổi một ký tự thì ứng dụng từ chối và phải cập nhật khuôn. Bộ thu thập trong khuôn đọc
//! cấu hình mạng của router, gửi lên máy chủ và ping các địa chỉ máy chủ yêu cầu.

use crate::Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    io::{self, Read, Write},
    net::TcpStream,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use zeroize::{ZeroizeOnDrop, Zeroizing};

pub const HOST: &str = "mang.vietphuong.io.vn";
const ORIGIN: &str = "https://mang.vietphuong.io.vn";
/// Bản máy chủ NetWatch mà khuôn bộ cài nhúng trong ứng dụng khớp.
pub const SUPPORTED_VERSION: &str = "1.0.33";
const HTTP_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_RESPONSE: usize = 512 * 1024;
const MAX_HEADER: usize = 16 * 1024;
const MAX_PROJECTS: usize = 200;
/// Cùng giới hạn với tệp nạp lên router.
const MAX_INSTALLER: usize = 60_000;
const MODELS: [&str; 11] = [
    "MikroTik", "E50UG", "RB5009", "RB3011", "RB4011", "hEX", "hAP", "CCR", "CRS", "CHR", "Khác",
];

#[derive(Deserialize, ZeroizeOnDrop)]
pub struct Account {
    username: String,
    password: String,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub model: String,
    pub mode: String,
    /// Mốc thời gian của máy chủ (mili giây); `None` khi router chưa gửi gì.
    pub last_seen: Option<i64>,
}

pub enum Pair {
    Installer(Zeroizing<String>),
    /// 409: dự án đã có khóa kết nối.
    Exists,
}

pub(crate) trait Service {
    /// Phiên bản máy chủ đang chạy; `None` khi không đọc được.
    fn server_version(&mut self) -> Option<String>;
    fn projects(&mut self) -> Result<Vec<Project>>;
    fn create(&mut self, name: &str, model: &str, mode: &str) -> Result<Project>;
    fn configure(&mut self, id: &str, wans: &[String]) -> Result<()>;
    fn pair(&mut self, id: &str, version: &str, replace: bool) -> Result<Pair>;
}

trait Stream: Read + Write {}
impl<T: Read + Write> Stream for T {}

/// Một hạn chung cho cả TLS handshake, gửi và nhận: máy chủ trả nhỏ giọt cũng không treo mãi.
struct Deadline {
    socket: TcpStream,
    until: Instant,
    /// Bật khi đọc/ghi hết hạn, để không báo nhầm thành lỗi chứng chỉ.
    expired: Arc<AtomicBool>,
}

impl Deadline {
    fn new(socket: TcpStream, limit: Duration) -> Self {
        Self {
            socket,
            until: Instant::now() + limit,
            expired: Arc::new(AtomicBool::new(false)),
        }
    }
    fn note<T>(&self, result: io::Result<T>) -> io::Result<T> {
        if matches!(&result, Err(error) if matches!(error.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock))
        {
            self.expired.store(true, Ordering::Relaxed);
        }
        result
    }
    fn remaining(&self) -> io::Result<Duration> {
        self.until
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
            .ok_or_else(|| io::Error::from(io::ErrorKind::TimedOut))
    }
}

impl Read for Deadline {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let left = self.note(self.remaining())?;
        self.socket.set_read_timeout(Some(left))?;
        let result = self.socket.read(bytes);
        self.note(result)
    }
}

impl Write for Deadline {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let left = self.note(self.remaining())?;
        self.socket.set_write_timeout(Some(left))?;
        let result = self.socket.write(bytes);
        self.note(result)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.socket.flush()
    }
}

type Dial = Box<dyn FnMut() -> Result<Box<dyn Stream>> + Send>;

fn handshake(socket: TcpStream, host: &str, limit: Duration) -> Result<Box<dyn Stream>> {
    let connector = native_tls::TlsConnector::builder()
        .min_protocol_version(Some(native_tls::Protocol::Tlsv12))
        .build()
        .map_err(|_| "Không khởi tạo được TLS.")?;
    let stream = Deadline::new(socket, limit);
    let expired = stream.expired.clone();
    let tls = connector.connect(host, stream).map_err(|_| {
        if expired.load(Ordering::Relaxed) {
            "Máy chủ NetWatch không phản hồi kịp khi thiết lập TLS. Kiểm tra mạng rồi thử lại."
        } else {
            "Không xác minh được chứng chỉ của máy chủ NetWatch. Kiểm tra đồng hồ máy tính và mạng."
        }
    })?;
    Ok(Box::new(tls))
}

fn dial_tls() -> Result<Box<dyn Stream>> {
    let socket = crate::connect(HOST, 443)
        .map_err(|_| "Không kết nối được máy chủ NetWatch. Kiểm tra Internet của máy tính.")?;
    handshake(socket, HOST, HTTP_TIMEOUT)
}

struct Response {
    status: u16,
    cookie: Option<Zeroizing<String>>,
    body: Zeroizing<Vec<u8>>,
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Ghép các khối `Transfer-Encoding: chunked`. `None` khi chưa đủ dữ liệu.
fn dechunk(mut data: &[u8]) -> Result<Option<Zeroizing<Vec<u8>>>> {
    let bad = || "Phản hồi của máy chủ NetWatch không hợp lệ.".to_string();
    let mut body = Zeroizing::new(Vec::new());
    loop {
        let Some(end) = find(data, b"\r\n") else {
            return Ok(None);
        };
        let line = std::str::from_utf8(data.get(..end).ok_or_else(bad)?).map_err(|_| bad())?;
        let size = usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| bad())?;
        if size > MAX_RESPONSE || body.len() + size > MAX_RESPONSE {
            return Err("Phản hồi của máy chủ NetWatch quá lớn.".into());
        }
        data = data.get(end + 2..).ok_or_else(bad)?;
        if size == 0 {
            return Ok(Some(body));
        }
        let (Some(chunk), Some(rest)) = (data.get(..size), data.get(size + 2..)) else {
            return Ok(None);
        };
        body.extend_from_slice(chunk);
        data = rest;
    }
}

/// Phân tích phần đã nhận. `None`: cần đọc tiếp.
fn parse_response(data: &[u8], ended: bool) -> Result<Option<Response>> {
    let bad = || "Phản hồi của máy chủ NetWatch không hợp lệ.".to_string();
    let Some(split) = find(data, b"\r\n\r\n") else {
        if data.len() > MAX_HEADER {
            return Err(bad());
        }
        return Ok(None);
    };
    let head = std::str::from_utf8(data.get(..split).ok_or_else(bad)?).map_err(|_| bad())?;
    let rest = data.get(split + 4..).ok_or_else(bad)?;
    let mut lines = head.split("\r\n");
    let status: u16 = lines
        .next()
        .and_then(|line| line.strip_prefix("HTTP/1."))
        .and_then(|line| line.split(' ').nth(1))
        .and_then(|code| code.parse().ok())
        .ok_or_else(bad)?;
    let (mut length, mut chunked, mut cookie) = (None, false, None);
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if name.eq_ignore_ascii_case("content-length") {
            length = Some(value.parse::<usize>().map_err(|_| bad())?);
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            chunked = value.to_ascii_lowercase().contains("chunked");
        } else if name.eq_ignore_ascii_case("set-cookie") {
            if let Some(token) = value.strip_prefix("netwatch=") {
                let token = token.split(';').next().unwrap_or("");
                if !token.is_empty()
                    && token.len() <= 2048
                    && token
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-=%".contains(&b))
                {
                    cookie = Some(Zeroizing::new(token.to_string()));
                }
            }
        }
    }
    let body = if chunked {
        dechunk(rest)?
    } else if let Some(length) = length {
        if length > MAX_RESPONSE {
            return Err("Phản hồi của máy chủ NetWatch quá lớn.".into());
        }
        rest.get(..length).map(|body| Zeroizing::new(body.to_vec()))
    } else {
        ended.then(|| Zeroizing::new(rest.to_vec()))
    };
    Ok(body.map(|body| Response {
        status,
        cookie,
        body,
    }))
}

fn exchange(stream: &mut dyn Stream, request: &[u8]) -> Result<Response> {
    let lost = |error: io::Error| match error.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => {
            "Máy chủ NetWatch không trả lời kịp.".to_string()
        }
        _ => "Mất kết nối với máy chủ NetWatch.".to_string(),
    };
    stream.write_all(request).map_err(lost)?;
    stream.flush().map_err(lost)?;
    let mut data = Zeroizing::new(Vec::new());
    let mut buffer = Zeroizing::new([0u8; 4096]);
    loop {
        let read = stream.read(buffer.as_mut()).map_err(lost)?;
        data.extend_from_slice(buffer.get(..read).unwrap_or(&[]));
        if data.len() > MAX_RESPONSE + MAX_HEADER {
            return Err("Phản hồi của máy chủ NetWatch quá lớn.".into());
        }
        if let Some(response) = parse_response(&data, read == 0)? {
            return Ok(response);
        }
        if read == 0 {
            return Err("Máy chủ NetWatch đóng kết nối giữa chừng.".into());
        }
    }
}

/// Tìm chuỗi `vX.Y.Z` đứng riêng (sau `>` hoặc khoảng trắng, trước `<` hoặc khoảng trắng)
/// trong trang đăng nhập. Trả về `X.Y.Z`; không thấy hoặc thấy nhiều bản khác nhau thì `None`.
fn parse_version(page: &str) -> Option<String> {
    let number =
        |part: &str| (1..=4).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
    let mut found: Option<&str> = None;
    for word in page.split(|c: char| c.is_ascii_whitespace() || c == '<') {
        // Phần sau `>` cuối cùng là chữ hiển thị của thẻ.
        let word = word.rsplit('>').next().unwrap_or("");
        let Some(version) = word.strip_prefix('v') else {
            continue;
        };
        if version.split('.').count() != 3 || !version.split('.').all(number) {
            continue;
        }
        if found.is_some_and(|seen| seen != version) {
            return None;
        }
        found = Some(version);
    }
    found.map(str::to_string)
}

fn percent(value: &str, into: &mut String) {
    use std::fmt::Write as _;
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._".contains(&byte) {
            into.push(byte as char);
        } else {
            // Ghi vào String không lỗi.
            let _ = write!(into, "%{byte:02X}");
        }
    }
}

pub(crate) fn valid_project_id(id: &str) -> bool {
    id == "main"
        || id.strip_prefix("net-").is_some_and(|hex| {
            hex.len() == 32 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
}

fn project(value: &Value) -> Option<Project> {
    let text = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .chars()
            .filter(|c| !c.is_control())
            .take(80)
            .collect::<String>()
    };
    let id = text("id");
    if !valid_project_id(&id) || !matches!(text("vendor").as_str(), "" | "mikrotik") {
        return None;
    }
    Some(Project {
        id,
        name: text("name"),
        model: text("model"),
        mode: text("mode"),
        last_seen: value.get("lastSeen").and_then(Value::as_i64),
    })
}

pub struct Client {
    dial: Dial,
    cookie: Zeroizing<String>,
}

impl Client {
    pub fn login(account: &Account) -> Result<Self> {
        Self::login_with(Box::new(dial_tls), account)
    }

    fn login_with(dial: Dial, account: &Account) -> Result<Self> {
        if account.username.is_empty()
            || account.username.len() > 32
            || account.password.is_empty()
            || account.password.len() > 256
        {
            return Err("Nhập tài khoản và mật khẩu NetWatch hợp lệ.".into());
        }
        let mut client = Self {
            dial,
            cookie: Zeroizing::new(String::new()),
        };
        // Đủ chỗ ngay từ đầu để không có bản sao mật khẩu nằm lại khi chuỗi lớn lên.
        let mut form = Zeroizing::new(String::with_capacity(1024));
        form.push_str("username=");
        percent(&account.username, &mut form);
        form.push_str("&password=");
        percent(&account.password, &mut form);
        let response = client.send(
            "POST",
            "/login",
            Some(("application/x-www-form-urlencoded", form.as_bytes())),
        )?;
        match (response.status, response.cookie) {
            (303, Some(cookie)) => {
                client.cookie = cookie;
                Ok(client)
            }
            (401, _) => Err("Sai tên đăng nhập hoặc mật khẩu NetWatch.".into()),
            (429, _) => Err("Đăng nhập NetWatch sai quá nhiều lần. Chờ 5 phút rồi thử lại.".into()),
            (403, _) => Err("Máy chủ NetWatch từ chối nguồn yêu cầu (Origin).".into()),
            (status, _) => Err(format!(
                "Đăng nhập NetWatch không thành công (HTTP {status})."
            )),
        }
    }

    fn send(&mut self, method: &str, path: &str, body: Option<(&str, &[u8])>) -> Result<Response> {
        let mut request = Zeroizing::new(Vec::with_capacity(8192));
        let mut head = Zeroizing::new(format!(
            "{method} {path} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nSec-Fetch-Site: same-origin\r\nUser-Agent: MikroTikStudio\r\nAccept-Encoding: identity\r\nConnection: close\r\n"
        ));
        if !self.cookie.is_empty() {
            head.push_str("Cookie: netwatch=");
            head.push_str(&self.cookie);
            head.push_str("\r\n");
        }
        if let Some((kind, content)) = body {
            head.push_str(&format!(
                "Content-Type: {kind}\r\nContent-Length: {}\r\n",
                content.len()
            ));
        }
        head.push_str("\r\n");
        request.extend_from_slice(head.as_bytes());
        if let Some((_, content)) = body {
            request.extend_from_slice(content);
        }
        let mut stream = (self.dial)()?;
        exchange(stream.as_mut(), &request)
    }

    /// Gọi API JSON. Không đưa nội dung lỗi của máy chủ ra ngoài.
    fn api(&mut self, method: &str, path: &str, body: Option<Value>) -> Result<Response> {
        let body = body.map(|value| value.to_string());
        let response = self.send(
            method,
            path,
            body.as_ref()
                .map(|text| ("application/json", text.as_bytes())),
        )?;
        match response.status {
            200 | 409 => Ok(response),
            401 => Err("Phiên NetWatch đã hết hạn. Thử lại.".into()),
            403 => Err("Tài khoản NetWatch không có quyền hoặc yêu cầu bị từ chối.".into()),
            status => Err(format!("Máy chủ NetWatch từ chối yêu cầu (HTTP {status}).")),
        }
    }

    fn json(response: &Response) -> Result<Value> {
        if response.status != 200 {
            return Err(format!(
                "Máy chủ NetWatch từ chối yêu cầu (HTTP {}).",
                response.status
            ));
        }
        serde_json::from_slice(&response.body)
            .map_err(|_| "Phản hồi của máy chủ NetWatch không hợp lệ.".into())
    }
}

impl Service for Client {
    fn server_version(&mut self) -> Option<String> {
        // Trang công khai: không gửi cookie, có cookie thì máy chủ có thể chuyển hướng.
        let cookie = std::mem::take(&mut self.cookie);
        let response = self.send("GET", "/login", None);
        self.cookie = cookie;
        let response = response.ok().filter(|response| response.status == 200)?;
        parse_version(&String::from_utf8_lossy(&response.body))
    }

    fn projects(&mut self) -> Result<Vec<Project>> {
        let value = Self::json(&self.api("GET", "/api/projects", None)?)?;
        let list = value
            .get("projects")
            .and_then(Value::as_array)
            .ok_or("Máy chủ NetWatch không trả danh sách dự án.")?;
        // Không cắt bớt âm thầm: thiếu dự án thì kiểm trùng tên và chọn dự án sẽ sai.
        if list.len() > MAX_PROJECTS {
            return Err("Máy chủ NetWatch trả quá nhiều dự án.".into());
        }
        Ok(list.iter().filter_map(project).collect())
    }

    fn create(&mut self, name: &str, model: &str, mode: &str) -> Result<Project> {
        let name = name.trim();
        if name.is_empty()
            || name.chars().count() > 70
            || name.chars().any(char::is_control)
            || !MODELS.contains(&model)
            || !matches!(mode, "infrastructure" | "pppoe")
        {
            return Err("Kiểm tra tên, dòng thiết bị và loại dự án NetWatch.".into());
        }
        let body = json!({"name": name, "model": model, "mode": mode, "vendor": "mikrotik"});
        let value = Self::json(&self.api("POST", "/api/projects", Some(body))?)?;
        value
            .get("project")
            .and_then(project)
            .ok_or_else(|| "Máy chủ NetWatch không trả dự án vừa tạo.".into())
    }

    fn configure(&mut self, id: &str, wans: &[String]) -> Result<()> {
        if !valid_project_id(id) {
            return Err("Mã dự án NetWatch không hợp lệ.".into());
        }
        let aliases: serde_json::Map<String, Value> = wans
            .iter()
            .enumerate()
            .map(|(index, name)| (name.clone(), Value::from(format!("WAN{}", index + 1))))
            .collect();
        let body = json!({"wans": wans, "aliases": aliases, "manual": true});
        Self::json(&self.api("POST", &format!("/api/config?project={id}"), Some(body))?)?;
        Ok(())
    }

    fn pair(&mut self, id: &str, version: &str, replace: bool) -> Result<Pair> {
        if !valid_project_id(id) {
            return Err("Mã dự án NetWatch không hợp lệ.".into());
        }
        let body = json!({"version": version, "replace": replace});
        let response = self.api("POST", &format!("/api/pair?project={id}"), Some(body))?;
        if response.status == 409 {
            return Ok(Pair::Exists);
        }
        let text = std::str::from_utf8(&response.body)
            .map_err(|_| "Bộ cài NetWatch không phải văn bản UTF-8.")?;
        Ok(Pair::Installer(Zeroizing::new(text.to_owned())))
    }
}

/// Đăng nhập rồi đọc danh sách dự án.
pub fn projects(account: &Account) -> Result<Vec<Project>> {
    Client::login(account)?.projects()
}

/// Khuôn do `lib/routeros.ts` của kho netwatch (bản [`SUPPORTED_VERSION`]) sinh ra, với khóa và mã dự án giả.
const TEMPLATE_INFRASTRUCTURE: &str = include_str!("netwatch_installer_infrastructure.rsc");
const TEMPLATE_PPPOE: &str = include_str!("netwatch_installer_pppoe.rsc");
/// Mã dự án giả trong khuôn.
const TEMPLATE_PROJECT: &str = "net-00000000000000000000000000000000";

/// Kiểm bộ cài máy chủ trả về trước khi đưa lên router. Xem mô hình tin cậy ở đầu tệp.
pub fn check_installer(script: &str, project_id: &str, mode: &str) -> Result<()> {
    let refused = || {
        format!(
            "Bộ cài NetWatch không đúng khuôn bản {SUPPORTED_VERSION} mà ứng dụng chấp nhận. Chưa đưa lên router."
        )
    };
    if !valid_project_id(project_id) || script.len() > MAX_INSTALLER {
        return Err(refused());
    }
    // Add-on tự host ghi địa chỉ nhận dữ liệu theo tuỳ chọn ingest_url: báo đúng nguyên nhân.
    if !script.contains(&format!("{ORIGIN}/api/ingest")) {
        return Err(format!(
            "Bộ cài NetWatch gửi dữ liệu tới địa chỉ khác {ORIGIN}. Đặt tuỳ chọn ingest_url của add-on NetWatch trên Home Assistant thành {ORIGIN}, khởi động lại add-on rồi thử lại. Chưa đưa lên router."
        ));
    }
    let token = script
        .split_once("Authorization: Bearer ")
        .and_then(|(_, rest)| rest.get(..64))
        .filter(|token| {
            token
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
        .ok_or_else(refused)?;
    let template = if mode == "pppoe" {
        TEMPLATE_PPPOE
    } else {
        TEMPLATE_INFRASTRUCTURE
    };
    // Git trên Windows có thể đổi xuống dòng của khuôn thành CRLF.
    let template = template
        .replace("\r\n", "\n")
        .replace(&"f".repeat(64), token);
    let expected = Zeroizing::new(if project_id == "main" {
        template.replace(&format!("?project={TEMPLATE_PROJECT}"), "")
    } else {
        template.replace(TEMPLATE_PROJECT, project_id)
    });
    if script != expected.as_str() {
        return Err(refused());
    }
    Ok(())
}

#[cfg(test)]
#[path = "netwatch_tests.rs"]
pub(crate) mod tests;
