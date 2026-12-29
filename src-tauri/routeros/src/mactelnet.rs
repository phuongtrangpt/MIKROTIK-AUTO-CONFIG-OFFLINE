//! Client MAC-Telnet (UDP 20561) tối thiểu để khởi tạo router chưa có địa chỉ IP.
//!
//! Nội dung phiên **không được mã hóa**: chỉ dùng khi cắm cáp trực tiếp vào router.
//! Lỗi trả về không kèm nội dung do router in ra, vì có thể chứa thông tin đã gửi.

use crate::ecsrp5::ClientKey;
use std::{
    io::ErrorKind,
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    time::{Duration, Instant},
};

pub const PORT: u16 = 20561;

const HEADER: usize = 22;
const CLIENT_TYPE: [u8; 2] = [0x00, 0x15];
const CONTROL_MAGIC: [u8; 4] = [0x56, 0x34, 0x12, 0xff];
const CHUNK: usize = 1000;
const WIDTH: u16 = 500;
const HEIGHT: u16 = 200;
const MAX_TEXT: usize = 256 * 1024;
const RETRY_MS: [u64; 12] = [15, 20, 30, 50, 90, 170, 330, 660, 1000, 1000, 2000, 2000];

const SESSION_START: u8 = 0;
const DATA: u8 = 1;
const ACK: u8 = 2;
const SESSION_END: u8 = 255;

const BEGIN_AUTH: u8 = 0;
const PASS_SALT: u8 = 1;
const PASSWORD: u8 = 2;
const USERNAME: u8 = 3;
const TERM_TYPE: u8 = 4;
const TERM_WIDTH: u8 = 5;
const TERM_HEIGHT: u8 = 6;
const END_AUTH: u8 = 9;

const WRONG_PASSWORD: &str = "Sai tài khoản hoặc mật khẩu router.";

pub type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy)]
pub struct Target {
    /// IPv4 của card mạng cắm dây (Windows), hoặc 0.0.0.0 (Linux đã có route broadcast).
    pub bind: Ipv4Addr,
    pub local_mac: [u8; 6],
    pub router_mac: [u8; 6],
}

pub fn parse_mac(text: &str) -> Result<[u8; 6]> {
    let parts: Vec<&str> = text.trim().split([':', '-']).collect();
    let mut mac = [0; 6];
    if parts.len() != 6 {
        return Err("Địa chỉ MAC phải có 6 cặp số hex.".into());
    }
    for (slot, part) in mac.iter_mut().zip(parts) {
        if part.len() != 2 {
            return Err("Địa chỉ MAC phải có 6 cặp số hex.".into());
        }
        *slot = u8::from_str_radix(part, 16).map_err(|_| "Địa chỉ MAC không hợp lệ.")?;
    }
    Ok(mac)
}

/// Đưa một chuỗi vào dấu nháy kép của RouterOS.
pub fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for character in text.chars() {
        match character {
            '\\' | '"' | '$' => {
                out.push('\\');
                out.push(character);
            }
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(character),
        }
    }
    out.push('"');
    out
}

fn encode(kind: u8, target: &Target, session: u16, counter: u32, payload: &[u8]) -> Vec<u8> {
    let mut packet = Vec::with_capacity(HEADER + payload.len());
    packet.extend_from_slice(&[1, kind]);
    packet.extend_from_slice(&target.local_mac);
    packet.extend_from_slice(&target.router_mac);
    packet.extend_from_slice(&session.to_be_bytes());
    packet.extend_from_slice(&CLIENT_TYPE);
    packet.extend_from_slice(&counter.to_be_bytes());
    packet.extend_from_slice(payload);
    packet
}

struct Incoming<'a> {
    kind: u8,
    counter: u32,
    payload: &'a [u8],
}

/// Gói từ router: khóa phiên và loại client đổi chỗ so với chiều gửi đi.
fn decode<'a>(packet: &'a [u8], target: &Target, session: u16) -> Option<Incoming<'a>> {
    if packet.len() < HEADER
        || packet[0] != 1
        || packet[2..8] != target.router_mac
        || packet[8..14] != target.local_mac
        || packet[16..18] != session.to_be_bytes()
    {
        return None;
    }
    Some(Incoming {
        kind: packet[1],
        counter: u32::from_be_bytes(packet[18..22].try_into().ok()?),
        payload: &packet[HEADER..],
    })
}

fn control(kind: u8, data: &[u8]) -> Vec<u8> {
    let mut out = CONTROL_MAGIC.to_vec();
    out.push(kind);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(data);
    out
}

#[derive(Debug, PartialEq)]
enum Item {
    Control(u8, Vec<u8>),
    Plain(Vec<u8>),
}

fn parse_items(mut payload: &[u8]) -> Vec<Item> {
    let mut items = Vec::new();
    while payload.len() >= 9 && payload[..4] == CONTROL_MAGIC {
        let length = u32::from_be_bytes([payload[5], payload[6], payload[7], payload[8]]) as usize;
        let end = 9 + length.min(payload.len() - 9);
        items.push(Item::Control(payload[4], payload[9..end].to_vec()));
        payload = &payload[end..];
    }
    if !payload.is_empty() {
        items.push(Item::Plain(payload.to_vec()));
    }
    items
}

/// Giả lập vừa đủ một terminal: trả lời câu hỏi vị trí con trỏ của RouterOS
/// và giữ lại chữ đã bỏ mã ANSI.
struct Terminal {
    row: u16,
    column: u16,
    pending: Vec<u8>,
    text: Vec<u8>,
}

impl Terminal {
    fn new() -> Self {
        Self {
            row: 1,
            column: 1,
            pending: Vec::new(),
            text: Vec::new(),
        }
    }

    /// Nạp dữ liệu từ router, trả về các byte terminal phải gửi lại.
    fn feed(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut reply = Vec::new();
        for &byte in bytes {
            if !self.pending.is_empty() {
                self.pending.push(byte);
                if self.escape_complete() {
                    self.escape(&mut reply);
                    self.pending.clear();
                } else if self.pending.len() > 32 {
                    self.pending.clear();
                }
                continue;
            }
            match byte {
                0x1b => self.pending.push(byte),
                0 => {}
                b'\r' => {
                    self.column = 1;
                    self.text.push(byte);
                }
                b'\n' => {
                    self.row = (self.row + 1).min(HEIGHT);
                    self.text.push(byte);
                }
                _ => {
                    // Byte nối tiếp của UTF-8 không chiếm thêm cột.
                    if byte >= 0x20 && !(0x80..0xc0).contains(&byte) {
                        self.column += 1;
                        if self.column > WIDTH {
                            self.column = 1;
                            self.row = (self.row + 1).min(HEIGHT);
                        }
                    }
                    self.text.push(byte);
                }
            }
        }
        if self.text.len() > MAX_TEXT {
            self.text.drain(..self.text.len() - MAX_TEXT);
        }
        reply
    }

    fn escape_complete(&self) -> bool {
        match self.pending.get(1) {
            Some(b'[') => {
                self.pending.len() > 2
                    && self
                        .pending
                        .last()
                        .is_some_and(|byte| (0x40..=0x7e).contains(byte))
            }
            Some(_) => true,
            None => false,
        }
    }

    fn escape(&mut self, reply: &mut Vec<u8>) {
        if self.pending[1] != b'[' {
            if self.pending[1] == b'Z' {
                reply.extend_from_slice(b"\x1b/Z");
            }
            return;
        }
        let last = self.pending[self.pending.len() - 1];
        let body = String::from_utf8_lossy(&self.pending[2..self.pending.len() - 1]).into_owned();
        let mut numbers = body.split(';').map(|part| part.parse::<u16>().unwrap_or(0));
        let first = numbers.next().unwrap_or(0);
        let second = numbers.next().unwrap_or(0);
        let step = first.max(1);
        match last {
            b'n' if body == "6" => {
                reply.extend_from_slice(format!("\x1b[{};{}R", self.row, self.column).as_bytes())
            }
            b'c' if !body.starts_with('?') => reply.extend_from_slice(b"\x1b[?1;0c"),
            b'A' => self.row = self.row.saturating_sub(step).max(1),
            b'B' => self.row = self.row.saturating_add(step).min(HEIGHT),
            b'C' => self.column = self.column.saturating_add(step).min(WIDTH),
            b'D' => self.column = self.column.saturating_sub(step).max(1),
            b'H' | b'f' => {
                self.row = step.min(HEIGHT);
                self.column = second.max(1).min(WIDTH);
            }
            _ => {}
        }
    }

    fn last_line(&self) -> String {
        let start = self
            .text
            .iter()
            .rposition(|&byte| byte == b'\r' || byte == b'\n')
            .map_or(0, |index| index + 1);
        String::from_utf8_lossy(&self.text[start..]).into_owned()
    }

    fn at_prompt(&self) -> bool {
        is_prompt(&self.last_line())
    }

    fn contains(&self, needle: &str) -> bool {
        self.text
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
    }
}

fn is_prompt(line: &str) -> bool {
    line.starts_with('[') && line.contains('@') && line.ends_with("> ")
}

const LICENSE_QUESTION: &str = "do you want to see the software license? [y/n]";

/// Việc cần làm tiếp theo trong lúc chờ đăng nhập.
#[derive(Debug, PartialEq)]
enum LoginStep {
    Wait,
    Ready,
    DeclineLicense,
    WrongPassword,
    ChangePassword,
    UnknownQuestion,
}

/// Quyết định từ toàn bộ chữ đã nhận. Câu hỏi giấy phép vẫn nằm trong bộ đệm sau khi
/// trả lời (router còn có thể vẽ lại), nên được loại ra trước khi tìm câu hỏi khác.
fn login_step(text: &str, license_answered: bool) -> LoginStep {
    let lower = text.to_ascii_lowercase();
    if lower.contains("login failed") || lower.contains("incorrect username") {
        return LoginStep::WrongPassword;
    }
    if lower.contains("new password>") {
        return LoginStep::ChangePassword;
    }
    if lower.replace(LICENSE_QUESTION, "").contains("[y/n]") {
        return LoginStep::UnknownQuestion;
    }
    if !license_answered && lower.contains(LICENSE_QUESTION) {
        return LoginStep::DeclineLicense;
    }
    let last_line = text.rsplit(['\r', '\n']).next().unwrap_or("");
    if is_prompt(last_line) {
        LoginStep::Ready
    } else {
        LoginStep::Wait
    }
}

/// Lấy các dòng kết quả đứng trước dòng đánh dấu, bỏ phần router dội lại lệnh.
fn output_before(text: &str, marker: &str, sent: &str) -> Option<String> {
    let mut lines = Vec::new();
    for line in text.split(['\r', '\n']) {
        if line.trim() == marker {
            return Some(lines.join("\n"));
        }
        // Dòng dội lại có thể không kèm dấu nhắc, vì dấu nhắc đã nhận từ lượt trước.
        if !line.trim().is_empty()
            && line.trim() != sent.trim()
            && !line.contains("] > ")
            && !line.contains("__STUDIO")
        {
            lines.push(line.trim_end());
        }
    }
    None
}

/// Nơi chạy được lệnh RouterOS một dòng: phiên thật hoặc router giả trong test.
pub trait Console {
    fn command(&mut self, line: &str, timeout: Duration) -> Result<String>;
}

impl Console for Session {
    fn command(&mut self, line: &str, timeout: Duration) -> Result<String> {
        Session::command(self, line, timeout)
    }
}

pub struct Session {
    socket: UdpSocket,
    target: Target,
    key: u16,
    sent: u32,
    received: u32,
    inbox: Vec<Item>,
    terminal: Terminal,
    closed: bool,
    last_send: Instant,
    sequence: u32,
}

impl Session {
    /// Mở phiên, đăng nhập EC-SRP5 và chờ dấu nhắc lệnh.
    ///
    /// RouterOS 7.21.5 từ chối khoảng 1,4% lần đăng nhập dù mật khẩu đúng (7/500 lần trên
    /// CHR, gói tin gửi và nhận đều nguyên vẹn; chưa rõ nguyên nhân). Khóa tạm mỗi phiên
    /// một khác nên thử lại đúng một lần trước khi kết luận sai mật khẩu.
    pub fn login(target: Target, username: &str, password: &str) -> Result<Self> {
        match Self::login_once(target, username, password) {
            Err(error) if error == WRONG_PASSWORD => Self::login_once(target, username, password),
            result => result,
        }
    }

    fn login_once(target: Target, username: &str, password: &str) -> Result<Self> {
        let mut session = Self::open(target)?;
        let client = ClientKey::generate()?;
        let mut key = username.as_bytes().to_vec();
        key.push(0);
        key.extend_from_slice(&client.public);
        key.push(client.parity.into());
        let mut payload = control(BEGIN_AUTH, &[]);
        payload.extend(control(PASS_SALT, &key));
        session.send_reliable(DATA, &payload)?;

        let challenge = session.wait_control(PASS_SALT)?;
        if challenge.len() != 49 {
            return Err("Router không trả lời theo EC-SRP5 (cần RouterOS 7).".into());
        }
        let server_public: [u8; 32] = challenge[..32].try_into().expect("đủ 32 byte");
        let proof = client.proof(
            username,
            password,
            &challenge[33..],
            &server_public,
            challenge[32] != 0,
        )?;
        let mut payload = control(PASSWORD, &proof);
        payload.extend(control(USERNAME, username.as_bytes()));
        payload.extend(control(TERM_TYPE, b"vt102"));
        payload.extend(control(TERM_WIDTH, &WIDTH.to_le_bytes()));
        payload.extend(control(TERM_HEIGHT, &HEIGHT.to_le_bytes()));
        session.send_reliable(DATA, &payload)?;
        session.wait_login()?;
        Ok(session)
    }

    /// Chỉ mở rồi đóng phiên, chưa đăng nhập: router trả lời nghĩa là cổng đang cắm
    /// được phép quản trị qua MAC-Telnet.
    pub fn probe(target: Target) -> Result<()> {
        Self::open(target).map(drop)
    }

    fn open(target: Target) -> Result<Self> {
        let socket = UdpSocket::bind(SocketAddr::from((target.bind, PORT))).map_err(|_| {
            "Không mở được cổng UDP 20561 (WinBox hoặc công cụ khác đang giữ cổng?).".to_string()
        })?;
        socket
            .set_broadcast(true)
            .map_err(|_| "Card mạng không cho gửi broadcast.".to_string())?;
        let mut key = [0; 2];
        getrandom::fill(&mut key).map_err(|_| "Không tạo được số ngẫu nhiên.".to_string())?;
        let mut session = Self {
            socket,
            target,
            key: u16::from_be_bytes(key),
            sent: 0,
            received: 0,
            inbox: Vec::new(),
            terminal: Terminal::new(),
            closed: false,
            last_send: Instant::now(),
            sequence: 0,
        };
        session.send_reliable(SESSION_START, &[]).map_err(|_| {
            "Router không trả lời. Kiểm tra địa chỉ MAC, dây mạng và tường lửa Windows."
        })?;
        Ok(session)
    }

    fn transmit(&mut self, kind: u8, counter: u32, payload: &[u8]) -> Result<()> {
        let packet = encode(kind, &self.target, self.key, counter, payload);
        self.socket
            .send_to(&packet, SocketAddr::from((Ipv4Addr::BROADCAST, PORT)))
            .map_err(|_| "Không gửi được gói tin ra card mạng.".to_string())?;
        self.last_send = Instant::now();
        Ok(())
    }

    /// Nhận tối đa một gói. Trả về bộ đếm nếu đó là ACK.
    fn receive(&mut self, wait: Duration) -> Result<Option<u32>> {
        self.socket
            .set_read_timeout(Some(wait.max(Duration::from_millis(1))))
            .map_err(|_| "Không đặt được thời gian chờ.".to_string())?;
        let mut buffer = [0; 2048];
        let length = match self.socket.recv_from(&mut buffer) {
            Ok((length, _)) => length,
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::WouldBlock
                        | ErrorKind::TimedOut
                        | ErrorKind::Interrupted
                        | ErrorKind::ConnectionReset
                ) =>
            {
                return Ok(None)
            }
            Err(_) => return Err("Mất kết nối với card mạng.".into()),
        };
        let Some(packet) = decode(&buffer[..length], &self.target, self.key) else {
            return Ok(None);
        };
        match packet.kind {
            ACK => return Ok(Some(packet.counter)),
            DATA => {
                let end = packet.counter.wrapping_add(packet.payload.len() as u32);
                // Luôn ACK, kể cả gói router gửi lại, để router không kẹt.
                self.transmit(ACK, end, &[])?;
                if packet.counter == self.received {
                    self.received = end;
                    self.inbox.extend(parse_items(packet.payload));
                }
            }
            SESSION_END => {
                if !self.closed {
                    self.closed = true;
                    self.transmit(SESSION_END, 0, &[])?;
                }
            }
            _ => {}
        }
        Ok(None)
    }

    fn send_reliable(&mut self, kind: u8, payload: &[u8]) -> Result<()> {
        let counter = self.sent;
        let expected = counter.wrapping_add(payload.len() as u32);
        for wait in RETRY_MS {
            self.transmit(kind, counter, payload)?;
            let deadline = Instant::now() + Duration::from_millis(wait);
            while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                if self.receive(left)? == Some(expected) {
                    self.sent = expected;
                    return Ok(());
                }
                if self.closed {
                    return Err("Router đã đóng phiên MAC-Telnet.".into());
                }
            }
        }
        Err("Router không xác nhận gói tin (phiên đã đứt).".into())
    }

    /// Xử lý một lượt: nhận gói, giữ phiên sống, trả lời terminal.
    fn pump(&mut self) -> Result<()> {
        self.receive(Duration::from_millis(100))?;
        if !self.closed && self.last_send.elapsed() > Duration::from_secs(5) {
            self.transmit(ACK, self.received, &[])?;
        }
        let mut reply = Vec::new();
        let mut index = 0;
        while index < self.inbox.len() {
            if let Item::Plain(bytes) = &self.inbox[index] {
                reply.extend(self.terminal.feed(bytes));
                self.inbox.remove(index);
            } else {
                index += 1;
            }
        }
        if !reply.is_empty() && !self.closed {
            self.send_reliable(DATA, &reply)?;
        }
        Ok(())
    }

    fn wait_control(&mut self, kind: u8) -> Result<Vec<u8>> {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let found = self
                .inbox
                .iter()
                .position(|item| matches!(item, Item::Control(found, _) if *found == kind));
            if let Some(index) = found {
                let Item::Control(_, data) = self.inbox.remove(index) else {
                    unreachable!()
                };
                return Ok(data);
            }
            if self.closed || Instant::now() > deadline {
                return Err("Router không hoàn tất bắt tay đăng nhập.".into());
            }
            self.receive(Duration::from_millis(100))?;
        }
    }

    fn wait_login(&mut self) -> Result<()> {
        self.wait_control(END_AUTH)?;
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut license_answered = false;
        loop {
            self.pump()?;
            let text = String::from_utf8_lossy(&self.terminal.text);
            match login_step(&text, license_answered) {
                LoginStep::Ready => return Ok(()),
                LoginStep::WrongPassword => {
                    return Err(WRONG_PASSWORD.into())
                }
                LoginStep::ChangePassword => return Err(
                    "Router đang hỏi đổi mật khẩu lần đầu: hãy đổi bằng WinBox rồi thử lại.".into(),
                ),
                LoginStep::UnknownQuestion => {
                    return Err(
                        "Router đang hỏi một câu chưa được hỗ trợ: hãy đăng nhập bằng WinBox để trả lời rồi thử lại."
                            .into(),
                    )
                }
                LoginStep::DeclineLicense if !self.closed => {
                    // Chỉ gửi đúng một phím, không kèm Enter: Enter thừa có thể rơi vào
                    // câu hỏi đặt mật khẩu hiện ra ngay sau đó.
                    self.send_reliable(DATA, b"n")?;
                    license_answered = true;
                }
                LoginStep::DeclineLicense | LoginStep::Wait => {}
            }
            if self.closed {
                return Err("Router từ chối đăng nhập.".into());
            }
            if Instant::now() > deadline {
                return Err("Đăng nhập được nhưng không thấy dấu nhắc lệnh.".into());
            }
        }
    }

    fn type_line(&mut self, line: &str) -> Result<()> {
        let mut bytes = line.as_bytes().to_vec();
        bytes.push(b'\r');
        for chunk in bytes.chunks(CHUNK) {
            self.send_reliable(DATA, chunk)?;
        }
        Ok(())
    }

    /// Chạy một lệnh một dòng và trả về các dòng router in ra.
    pub fn command(&mut self, line: &str, timeout: Duration) -> Result<String> {
        self.sequence += 1;
        let number = self.sequence;
        let marker = format!("__STUDIO_{number}_END__");
        self.terminal.text.clear();
        self.type_line(line)?;
        // Tách chuỗi đánh dấu làm đôi để phần router dội lại lệnh không khớp nhầm.
        self.type_line(&format!(":put (\"__STUDIO\" . \"_{number}_END__\")"))?;
        let deadline = Instant::now() + timeout;
        loop {
            self.pump()?;
            let text = String::from_utf8_lossy(&self.terminal.text).into_owned();
            if let Some(output) = output_before(&text, &marker, line) {
                if self.terminal.at_prompt() {
                    return Ok(output);
                }
            }
            if self.closed {
                return Err("Router đã đóng phiên khi đang chạy lệnh.".into());
            }
            if Instant::now() > deadline {
                return Err("Hết thời gian chờ router chạy lệnh.".into());
            }
        }
    }

    /// Giao script cho RouterOS chạy nền bằng `:execute`, không phụ thuộc phiên này.
    pub fn execute_detached(&mut self, script: &str) -> Result<()> {
        self.command(
            &format!(":execute script={}", quote(script)),
            Duration::from_secs(10),
        )
        .map(|_| ())
    }

    /// Gửi lệnh còn chờ xác nhận (như device-mode) và đợi router in ra `needle`.
    pub fn start_and_wait_for(
        &mut self,
        line: &str,
        needle: &str,
        timeout: Duration,
    ) -> Result<()> {
        self.terminal.text.clear();
        self.type_line(line)?;
        let deadline = Instant::now() + timeout;
        while !self.terminal.contains(needle) {
            self.pump()?;
            if self.closed || Instant::now() > deadline {
                return Err("Router không đưa ra yêu cầu xác nhận như dự kiến.".into());
            }
        }
        Ok(())
    }

    /// Giữ phiên mở để lệnh đang chờ không bị hủy; dừng khi router đóng phiên.
    pub fn hold(&mut self, duration: Duration) {
        let deadline = Instant::now() + duration;
        while !self.closed && Instant::now() < deadline {
            if self.pump().is_err() {
                break;
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if !self.closed {
            let _ = self.transmit(SESSION_END, 0, &[]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target() -> Target {
        Target {
            bind: Ipv4Addr::LOCALHOST,
            local_mac: [2, 0, 0, 0, 0, 1],
            router_mac: [0x52, 0x54, 0, 0x12, 0, 2],
        }
    }

    #[test]
    fn swaps_session_key_position_between_directions() {
        let sent = encode(DATA, &target(), 0xbeef, 7, b"x");
        assert_eq!(sent.len(), HEADER + 1);
        assert_eq!(&sent[14..18], &[0xbe, 0xef, 0x00, 0x15]);
        assert_eq!(&sent[18..22], &7u32.to_be_bytes());

        let mut reply = sent.clone();
        reply[2..8].copy_from_slice(&target().router_mac);
        reply[8..14].copy_from_slice(&target().local_mac);
        reply[14..18].copy_from_slice(&[0x00, 0x15, 0xbe, 0xef]);
        let decoded = decode(&reply, &target(), 0xbeef).unwrap();
        assert_eq!(
            (decoded.kind, decoded.counter, decoded.payload),
            (DATA, 7, &b"x"[..])
        );
        assert!(decode(&reply, &target(), 0xbee0).is_none());
        // Gói broadcast của chính mình không được nhận nhầm.
        assert!(decode(&sent, &target(), 0xbeef).is_none());
    }

    #[test]
    fn splits_control_packets_from_terminal_data() {
        let mut payload = control(END_AUTH, &[]);
        payload.extend_from_slice(b"hello");
        assert_eq!(
            parse_items(&payload),
            vec![
                Item::Control(END_AUTH, vec![]),
                Item::Plain(b"hello".to_vec())
            ]
        );
        // Độ dài khai khống không được làm tràn bộ đệm.
        let mut broken = control(PASS_SALT, b"ab");
        broken[8] = 200;
        assert_eq!(
            parse_items(&broken),
            vec![Item::Control(PASS_SALT, b"ab".to_vec())]
        );
    }

    #[test]
    fn answers_cursor_queries_and_strips_ansi() {
        let mut terminal = Terminal::new();
        assert_eq!(terminal.feed(b"\x1bZ"), b"\x1b/Z");
        assert_eq!(terminal.feed(b"\x1b[9999B\x1b[9999C\x1b[6"), b"");
        assert_eq!(terminal.feed(b"n"), b"\x1b[200;500R");
        terminal.feed(b"\r\n\x1b[1;32m[admin@CHR] > \x1b[0m");
        assert!(terminal.at_prompt());
    }

    #[test]
    fn declines_the_license_question_only_once() {
        let asked = "MikroTik\r\nDo you want to see the software license? [Y/n]: ";
        assert_eq!(login_step(asked, false), LoginStep::DeclineLicense);
        // Câu hỏi còn trong bộ đệm, kể cả khi router vẽ lại, thì không trả lời nữa.
        assert_eq!(login_step(asked, true), LoginStep::Wait);
        let redrawn = format!("{asked}\r{asked}n\r\n");
        assert_eq!(login_step(&redrawn, true), LoginStep::Wait);
        let prompt = format!("{asked}n\r\n[admin@MikroTik] > ");
        assert_eq!(login_step(&prompt, true), LoginStep::Ready);
    }

    #[test]
    fn stops_on_password_change_and_unknown_questions() {
        let license = "Do you want to see the software license? [Y/n]: n\r\n";
        let change = format!("{license}new password> ");
        assert_eq!(login_step(&change, true), LoginStep::ChangePassword);
        assert_eq!(
            login_step("new password> ", false),
            LoginStep::ChangePassword
        );
        for answered in [false, true] {
            assert_eq!(
                login_step("Remove default configuration? [Y/n]: ", answered),
                LoginStep::UnknownQuestion
            );
            let both = format!("{license}Continue? [y/N]: ");
            assert_eq!(login_step(&both, answered), LoginStep::UnknownQuestion);
        }
        assert_eq!(
            login_step("Login failed, incorrect username or password\r\n", false),
            LoginStep::WrongPassword
        );
    }

    #[test]
    fn reads_only_output_lines_before_the_marker() {
        let text = "[admin@CHR] > :put 1\r\n1\r\n[admin@CHR] > :put (\"__STUDIO\" . \"_1_END__\")\r\n__STUDIO_1_END__\r\n";
        assert_eq!(
            output_before(text, "__STUDIO_1_END__", ":put 1").as_deref(),
            Some("1")
        );
        assert_eq!(output_before("1\r\n", "__STUDIO_1_END__", ""), None);
        // Dạng gặp trên CHR 7.21.5: lệnh dội lại đứng một mình một dòng.
        let bare = ":put (2)\r\n0\r\n__STUDIO_2_END__\r\n";
        assert_eq!(
            output_before(bare, "__STUDIO_2_END__", ":put (2)").as_deref(),
            Some("0")
        );
    }

    #[test]
    fn quotes_scripts_and_parses_mac_addresses() {
        assert_eq!(quote("a \"b\" $c \\d\ne"), "\"a \\\"b\\\" \\$c \\\\d\\ne\"");
        assert_eq!(parse_mac("52-54-00-12-00-02").unwrap(), target().router_mac);
        assert!(parse_mac("52:54:00:12:00").is_err());
        assert!(parse_mac("52:54:00:12:00:zz").is_err());
    }
}
