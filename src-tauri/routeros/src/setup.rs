//! Bước 2–4 qua API-SSL trên router đã qua Bước 1.
//!
//! **Nơi sinh script:** lệnh WAN, PCC, NAT, Firewall, VLAN, PPPoE và QoS do `core.js`
//! (`setupScripts`, `stageScripts`) sinh từ đúng các khối của script tổng, để không có hai bản logic.
//! Backend không tin script đó: [`inspect_script`] chỉ cho qua các lệnh trong danh sách,
//! đọc ra các cổng bị đụng tới, rồi đối chiếu với trạng thái thật trên router.
//!
//! Có hai cách nạp, không trộn trên cùng một router: gộp (Bước 3, 4) hoặc từng trang của
//! trình hướng dẫn (31 hệ thống và firewall, 32 WAN, 41 VLAN, 42 PPPoE Server, 43 PCQ).
//!
//! Chỉ dùng API-SSL với đúng CA đã đọc ở Bước 1.

use crate::{
    hardware::{self, Hardware, Port, Readings},
    open_with, Connection, Result, Row, TimedStream,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    net::{IpAddr, Ipv4Addr},
    time::{Duration, Instant},
};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

#[path = "setup_guard.rs"]
mod guard;
#[path = "setup_netwatch.rs"]
mod monitor;
#[path = "setup_vpn.rs"]
mod vpn;
use guard::{command_lines, inspect_script};
pub use monitor::{netwatch_install, NetwatchOutcome, NetwatchRequest};
pub use vpn::{wireguard, VpnOptions, VpnResult};

const API_PORT: u16 = 8729;
/// Giới hạn `contents` của `/file` là 61439 byte.
const MAX_FILE: usize = 60_000;
const MAX_PARTS: usize = 8;
const MAX_SCRIPT: usize = 600_000;
const FILE_PREFIX: &str = "studio-setup-";
const BOOT_CLEANUP: &str = "studio-setup-boot";
/// Chờ xác nhận vật lý: router hủy yêu cầu sau 5 phút.
const DEVICE_MODE_WAIT: Duration = Duration::from_secs(330);
const PART_WAIT: Duration = Duration::from_secs(180);
const POLL: Duration = Duration::from_secs(2);
const PING_TARGET: &str = "8.8.8.8";
/// Gói đầu sau khi thêm rule định tuyến vẫn có thể đi đường cũ: chờ rule có hiệu lực.
const RULE_SETTLE: Duration = Duration::from_secs(2);

#[derive(Deserialize, ZeroizeOnDrop)]
#[serde(rename_all = "camelCase")]
pub struct Auth {
    /// IP gateway LAN, có thể kèm `/24`.
    gateway: String,
    username: String,
    password: String,
    ca_pem: String,
}

/// Một phần script do `core.js` sinh. Có thể chứa mật khẩu PPPoE.
#[derive(Deserialize)]
pub struct Part {
    title: String,
    script: String,
}

impl Drop for Part {
    fn drop(&mut self) {
        self.script.zeroize();
    }
}

trait Api {
    fn call(&mut self, words: &[&str]) -> Result<Vec<Row>>;
    fn call_within(&mut self, words: &[&str], limit: Duration) -> Result<Vec<Row>>;
    /// Địa chỉ phía máy tính của phiên này.
    fn local_ip(&self) -> Option<IpAddr>;
}

impl Api for TimedStream {
    fn call(&mut self, words: &[&str]) -> Result<Vec<Row>> {
        self.request(words)
    }
    fn call_within(&mut self, words: &[&str], limit: Duration) -> Result<Vec<Row>> {
        self.request_within(words, limit)
    }
    fn local_ip(&self) -> Option<IpAddr> {
        self.stream.tcp().local_addr().ok().map(|a| a.ip())
    }
}

fn open_api(auth: &Auth) -> Result<TimedStream> {
    let host: Ipv4Addr = auth
        .gateway
        .split('/')
        .next()
        .unwrap_or("")
        .parse()
        .map_err(|_| "IP gateway của router không hợp lệ.")?;
    if !host.is_private() {
        return Err("Chỉ cài đặt qua IP LAN của router.".into());
    }
    if auth.ca_pem.trim().is_empty() {
        return Err("Thiếu chứng chỉ CA của router. Hãy xác minh lại Bước 1.".into());
    }
    let connection = Connection {
        host: host.to_string(),
        port: API_PORT,
        username: auth.username.clone(),
        password: auth.password.clone(),
        tls: true,
        tls_name: String::new(),
        ca_pem: auth.ca_pem.clone(),
    };
    open_with(&connection, true)
}

fn field<'a>(row: &'a Row, key: &str) -> &'a str {
    row.get(key).map(String::as_str).unwrap_or("")
}

fn yes(value: &str) -> bool {
    matches!(value, "true" | "yes")
}

// ---------------------------------------------------------------------------
// Đọc trạng thái

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct DeviceMode {
    pub mode: String,
    pub fetch: bool,
    pub scheduler: bool,
}

impl DeviceMode {
    fn ready(&self) -> bool {
        self.fetch && self.scheduler
    }
}

/// Dấu tiến trình ghi trong `comment` của một mục `/system script`.
/// Dạng `studio:<state>:<part>:<total>:<hash>`.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Progress {
    /// `none`, `sending` (đã gửi, script chưa bắt đầu), `running`, `ok`, `error`,
    /// `verified`, `unknown`.
    pub state: String,
    pub part: usize,
    pub total: usize,
    #[serde(skip)]
    hash: String,
}

impl Progress {
    fn none() -> Self {
        Self::of("none", 0, 0, "")
    }
    fn of(state: &str, part: usize, total: usize, hash: &str) -> Self {
        Self {
            state: state.into(),
            part,
            total,
            hash: hash.into(),
        }
    }
    fn parse(comment: &str) -> Self {
        let parts: Vec<&str> = comment.split(':').collect();
        if let ["studio", state, part, total, hash] = parts[..] {
            if let (true, Ok(part), Ok(total)) = (
                matches!(state, "sending" | "running" | "ok" | "error" | "verified"),
                part.parse(),
                total.parse(),
            ) {
                return Self::of(state, part, total, hash);
            }
        }
        Self::of("unknown", 0, 0, "")
    }
    fn comment(&self) -> String {
        format!(
            "studio:{}:{}:{}:{}",
            self.state, self.part, self.total, self.hash
        )
    }
    fn complete(&self) -> bool {
        self.state == "verified" || (self.state == "ok" && self.part == self.total)
    }
}

/// Tiến trình khi nạp theo từng trang.
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Stages {
    pub system: Progress,
    pub wan: Progress,
    pub vlan: Progress,
    pub ppp: Progress,
    pub qos: Progress,
}

#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RouterState {
    pub identity: String,
    pub version: String,
    /// Tên cổng ethernet (gồm SFP).
    pub ports: Vec<String>,
    /// Cổng ethernet đang là thành viên `bridge-LAN`.
    pub bridge_ports: Vec<String>,
    /// Địa chỉ của `bridge-LAN`, dạng `192.168.10.1/24`.
    pub gateway: Option<String>,
    pub step1_done: bool,
    pub device_mode: Option<DeviceMode>,
    pub step3: Progress,
    pub step4: Progress,
    /// Lượt nạp bộ cài NetWatch.
    pub step5: Progress,
    pub stages: Stages,
    pub hardware: Hardware,
}

impl RouterState {
    /// Có script nào đang chạy trên router không.
    pub fn running(&self) -> bool {
        self.running_other_than(0).is_some()
    }

    /// Bước đang chạy, không tính `step`.
    fn running_other_than(&self, step: u8) -> Option<u8> {
        STEPS
            .into_iter()
            .find(|&n| n != step && self.progress(n).state == "running")
    }

    fn progress(&self, step: u8) -> &Progress {
        match step {
            3 => &self.step3,
            5 => &self.step5,
            31 => &self.stages.system,
            32 => &self.stages.wan,
            41 => &self.stages.vlan,
            42 => &self.stages.ppp,
            43 => &self.stages.qos,
            _ => &self.step4,
        }
    }

    /// Mọi WAN đã ping được, dù nạp theo cách nào.
    fn require_verified(&self) -> Result<()> {
        if self.step3.state == "verified" || self.stages.wan.state == "verified" {
            return Ok(());
        }
        Err("Chưa qua Bước 3 hoặc Bước WAN: cần ping Internet thành công trên từng WAN.".into())
    }

    /// Nạp gộp và nạp từng trang ghi cùng cấu hình nên không được trộn.
    fn require_same_method(&self, step: u8) -> Result<()> {
        let others: &[u8] = match step {
            3 => &[31, 32],
            31 | 32 => &[3],
            4 => &[41, 42, 43],
            _ => &[4],
        };
        match others.iter().find(|&&n| self.progress(n).state != "none") {
            Some(&other) => Err(format!(
                "Router đã nạp {} nên không nạp được {}: hai cách nạp ghi cùng một cấu hình.",
                step_label(other),
                step_label(step)
            )),
            None => Ok(()),
        }
    }
}

/// Mọi bước có dấu `studio-step<n>`; tất cả dùng chung tên tệp tạm.
const STEPS: [u8; 8] = [3, 4, 5, 31, 32, 41, 42, 43];

fn step_label(step: u8) -> &'static str {
    match step {
        3 => "Bước 3",
        4 => "Bước 4",
        5 => "bộ cài NetWatch",
        31 => "Bước Thiết bị & bảo mật",
        32 => "Bước WAN",
        41 => "Bước VLAN",
        42 => "Bước PPPoE Server",
        43 => "Bước PCQ",
        _ => "bước này",
    }
}

fn busy(step: u8) -> String {
    format!(
        "Router đang chạy {}. Đợi vài phút rồi đọc lại trạng thái; nếu vẫn kẹt thì khởi động lại router để ứng dụng dọn và ghi dấu lỗi.",
        step_label(step)
    )
}

fn marker_name(step: u8) -> String {
    format!("studio-step{step}")
}

fn read_marker(api: &mut impl Api, step: u8) -> Result<(Option<String>, Progress)> {
    let query = format!("?name={}", marker_name(step));
    let rows = api.call(&["/system/script/print", "=.proplist=.id,comment", &query])?;
    Ok(match rows.first() {
        Some(row) => (
            Some(field(row, ".id").to_string()),
            Progress::parse(field(row, "comment")),
        ),
        None => (None, Progress::none()),
    })
}

fn write_marker(api: &mut impl Api, step: u8, progress: &Progress) -> Result<()> {
    let comment = format!("=comment={}", progress.comment());
    match read_marker(api, step)?.0 {
        Some(id) => {
            let id = format!("=.id={id}");
            api.call(&["/system/script/set", &id, &comment])?;
        }
        None => {
            let name = format!("=name={}", marker_name(step));
            api.call(&["/system/script/add", &name, &comment, "=source=# studio"])?;
        }
    }
    Ok(())
}

/// Đưa dấu về trạng thái "đã xong `done` phần", hoặc bỏ hẳn khi chưa xong phần nào.
fn restore_marker(
    api: &mut impl Api,
    step: u8,
    done: usize,
    total: usize,
    hash: &str,
) -> Result<()> {
    if done > 0 {
        return write_marker(api, step, &Progress::of("ok", done, total, hash));
    }
    if let Some(id) = read_marker(api, step)?.0 {
        let id = format!("=.id={id}");
        api.call(&["/system/script/remove", &id])?;
    }
    Ok(())
}

fn read_device_mode(api: &mut impl Api) -> Result<Option<DeviceMode>> {
    let rows = api.call(&["/system/device-mode/print"])?;
    Ok(rows.first().map(|row| DeviceMode {
        mode: field(row, "mode").to_string(),
        fetch: yes(field(row, "fetch")),
        scheduler: yes(field(row, "scheduler")),
    }))
}

/// Phần cứng theo API. Gói, chip switch và Wi-Fi chỉ để hiển thị nên đọc lỗi thì bỏ qua.
fn read_hardware(api: &mut impl Api, resource: &[Row], ethernet: &[Row]) -> Hardware {
    let first = resource.first();
    let text = |key: &str| first.map_or("", |row| field(row, key)).to_string();
    let number = |key: &str| first.and_then(|row| field(row, key).parse::<u64>().ok());
    let ports = ethernet
        .iter()
        .filter(|row| !field(row, "name").is_empty())
        .map(|row| Port::new(field(row, "default-name"), field(row, "name")))
        .collect();
    let packages = api
        .call(&["/system/package/print", "=.proplist=name,disabled"])
        .unwrap_or_default()
        .iter()
        .filter(|row| !yes(field(row, "disabled")))
        .map(|row| field(row, "name").to_string())
        .collect();
    let switch_chips = api
        .call(&["/interface/ethernet/switch/print", "=.proplist=type"])
        .unwrap_or_default()
        .iter()
        .map(|row| field(row, "type").to_string())
        .filter(|chip| !chip.is_empty())
        .collect();
    let interfaces = api
        .call(&["/interface/print", "=.proplist=type"])
        .unwrap_or_default();
    let count = |kind: &str| {
        let found = interfaces.iter().filter(|row| field(row, "type") == kind);
        u32::try_from(found.take(16).count()).unwrap_or(0)
    };
    hardware::assess(Readings {
        board: text("board-name"),
        architecture: text("architecture-name"),
        total_memory: number("total-memory"),
        free_memory: number("free-memory"),
        total_flash: number("total-hdd-space"),
        free_flash: number("free-hdd-space"),
        ports,
        packages,
        switch_chips,
        wlan_interfaces: count("wlan"),
        wifi_interfaces: count("wifi"),
    })
}

fn read_state(api: &mut impl Api) -> Result<RouterState> {
    let identity = api.call(&["/system/identity/print", "=.proplist=name"])?;
    let resource = api.call(&[
        "/system/resource/print",
        "=.proplist=version,board-name,architecture-name,total-memory,free-memory,total-hdd-space,free-hdd-space",
    ])?;
    let ethernet = api.call(&["/interface/ethernet/print", "=.proplist=name,default-name"])?;
    let ports: Vec<String> = ethernet
        .iter()
        .map(|row| field(row, "name").to_string())
        .filter(|name| !name.is_empty())
        .take(64)
        .collect();
    let bridge = api.call(&[
        "/interface/bridge/print",
        "=.proplist=comment",
        "?name=bridge-LAN",
    ])?;
    let bridge_ports = api
        .call(&[
            "/interface/bridge/port/print",
            "=.proplist=interface",
            "?bridge=bridge-LAN",
        ])?
        .iter()
        .map(|row| field(row, "interface").to_string())
        .filter(|name| ports.contains(name))
        .collect();
    let gateway = api
        .call(&[
            "/ip/address/print",
            "=.proplist=address",
            "?interface=bridge-LAN",
        ])?
        .first()
        .map(|row| field(row, "address").to_string())
        .filter(|address| parse_cidr(address).is_some());
    let hardware = read_hardware(api, &resource, &ethernet);
    Ok(RouterState {
        hardware,
        identity: identity
            .first()
            .map(|row| field(row, "name").to_string())
            .unwrap_or_default(),
        version: resource
            .first()
            .map(|row| field(row, "version").to_string())
            .unwrap_or_default(),
        ports,
        bridge_ports,
        gateway,
        step1_done: bridge
            .first()
            .is_some_and(|row| field(row, "comment") == "studio-lan:done"),
        device_mode: read_device_mode(api)?,
        step3: read_marker(api, 3)?.1,
        step4: read_marker(api, 4)?.1,
        step5: read_marker(api, 5)?.1,
        stages: Stages {
            system: read_marker(api, 31)?.1,
            wan: read_marker(api, 32)?.1,
            vlan: read_marker(api, 41)?.1,
            ppp: read_marker(api, 42)?.1,
            qos: read_marker(api, 43)?.1,
        },
    })
}

fn parse_cidr(text: &str) -> Option<(Ipv4Addr, u8)> {
    let (address, prefix) = text.split_once('/')?;
    let prefix: u8 = prefix.parse().ok()?;
    (1..=32)
        .contains(&prefix)
        .then_some((address.parse().ok()?, prefix))
}

/// Đầu và cuối (số 32 bit) của mạng chứa `address`.
fn cidr_range(address: Ipv4Addr, prefix: u8) -> (u32, u32) {
    let mask = u32::MAX
        .checked_shl(32 - u32::from(prefix.min(32)))
        .unwrap_or(0);
    let address = u32::from(address);
    (address & mask, address | !mask)
}

pub fn state(auth: &Auth) -> Result<RouterState> {
    read_state(&mut open_api(auth)?)
}

// ---------------------------------------------------------------------------
// Bước 2: device-mode

#[derive(Serialize, Debug, PartialEq, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub enum DeviceModeRequest {
    /// Đã đủ fetch và scheduler, không gửi gì.
    Ready,
    /// Router đã nhận lệnh (hoặc phiên đứt do khởi động lại): đọc lại để xác nhận.
    Sent,
    /// Hết thời gian chờ xác nhận vật lý.
    Expired,
}

fn update_device_mode(api: &mut impl Api) -> Result<DeviceModeRequest> {
    let current = read_device_mode(api)?.ok_or("Không đọc được device-mode của router.")?;
    if current.ready() {
        return Ok(DeviceModeRequest::Ready);
    }
    // Gửi đúng một lần; router giữ lệnh chờ tới khi có xác nhận vật lý.
    match api.call_within(
        &["/system/device-mode/update", "=fetch=yes", "=scheduler=yes"],
        DEVICE_MODE_WAIT,
    ) {
        Ok(_) => Ok(DeviceModeRequest::Sent),
        Err(error) if error.contains("từ chối") || error.contains("không hợp lệ") => Err(
            "Router từ chối đổi device-mode. Có thể đã hết 3 lần thử: ngắt nguồn, cấp lại rồi thử."
                .into(),
        ),
        Err(error) if error.contains("TimedOut") || error.contains("WouldBlock") => {
            Ok(DeviceModeRequest::Expired)
        }
        Err(_) => Ok(DeviceModeRequest::Sent),
    }
}

pub fn request_device_mode(auth: &Auth) -> Result<DeviceModeRequest> {
    let mut api = open_api(auth)?;
    let seen = read_state(&mut api)?;
    if !seen.step1_done {
        return Err("Router chưa hoàn tất Bước 1.".into());
    }
    update_device_mode(&mut api)
}

// ---------------------------------------------------------------------------
// Chia tệp và script chạy nền

/// Chia theo dòng, mỗi tệp không quá [`MAX_FILE`] byte; dòng chú thích bị bỏ.
fn chunks(script: &str) -> Result<Vec<Zeroizing<String>>> {
    let mut files = Vec::new();
    let mut current = Zeroizing::new(String::new());
    for line in command_lines(script) {
        if line.len() + 1 > MAX_FILE {
            return Err("Có dòng lệnh quá dài.".into());
        }
        if current.len() + line.len() + 1 > MAX_FILE {
            files.push(std::mem::replace(
                &mut current,
                Zeroizing::new(String::new()),
            ));
        }
        current.push_str(line);
        current.push('\n');
    }
    if !current.is_empty() {
        files.push(current);
    }
    Ok(files)
}

fn file_name(step: u8, part: usize, index: usize) -> String {
    format!("{FILE_PREFIX}{step}-{part}-{index}.rsc")
}

/// Script chạy nền bằng `/execute`: ghi `running`, dry-run mọi tệp, import, ghi dấu, luôn
/// xóa tệp. Trong lúc chạy có một scheduler khởi động: router mất điện giữa chừng thì lần
/// bật sau tự xóa tệp chứa mật khẩu và ghi dấu lỗi.
/// Mẫu được đối chiếu với `tests/chr/setup-runner.rsc` để CHR kiểm chứng đúng cú pháp này.
fn runner(step: u8, files: &[String], done: &Progress) -> String {
    let mark = |state: &str| {
        let progress = Progress::of(state, done.part, done.total, &done.hash);
        format!(
            "/system script set [find where name={}] comment=\"{}\"",
            marker_name(step),
            progress.comment()
        )
    };
    let remove = format!("/file remove [find where name~\"^{FILE_PREFIX}\"]");
    let unhook = format!("/system scheduler remove [find where name={BOOT_CLEANUP}]");
    // Router khởi động lại sau khi phần đã xong (dấu `ok`) thì không được đổi thành lỗi.
    let interrupted = format!(
        ":if ([/system script get [find where name={}] comment]~\":running:\") do={{ {} }}",
        marker_name(step),
        mark("error")
    );
    let on_boot = format!("{remove}; {interrupted}; {unhook}")
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let mut lines = vec![
        mark("running"),
        unhook.clone(),
        format!(
            "/system scheduler add name={BOOT_CLEANUP} start-time=startup on-event=\"{on_boot}\""
        ),
        ":do {".to_string(),
    ];
    lines.extend(
        files
            .iter()
            .map(|file| format!("/import file-name={file} verbose=yes dry-run")),
    );
    lines.extend(files.iter().map(|file| format!("/import file-name={file}")));
    lines.push(mark("ok"));
    lines.push(format!("}} on-error={{ {} }}", mark("error")));
    lines.push(remove);
    lines.push(unhook);
    lines.join("\n")
}

/// Xóa tệp tạm khi không có script nào đang chạy: xóa giữa chừng sẽ làm hỏng lượt đó.
/// Script đang chạy tự xóa tệp của nó khi xong.
fn remove_files(api: &mut impl Api) -> Result<usize> {
    for step in STEPS {
        if read_marker(api, step)?.1.state == "running" {
            return Err(busy(step));
        }
    }
    purge_files(api)
}

/// Xóa mọi tệp tạm của ứng dụng (có thể chứa mật khẩu PPPoE).
fn purge_files(api: &mut impl Api) -> Result<usize> {
    let ids: Vec<String> = api
        .call(&["/file/print", "=.proplist=.id,name"])?
        .iter()
        .filter(|row| {
            let name = field(row, "name");
            name.rsplit('/')
                .next()
                .is_some_and(|base| base.starts_with(FILE_PREFIX))
        })
        .map(|row| field(row, ".id").to_string())
        .collect();
    for id in &ids {
        let id = format!("=.id={id}");
        api.call(&["/file/remove", &id])?;
    }
    Ok(ids.len())
}

/// Đọc lại chỗ trống ngay trước mỗi tệp; không đọc được thì không tải lên.
fn require_room(api: &mut impl Api, size: usize) -> Result<()> {
    let rows = api.call(&[
        "/system/resource/print",
        "=.proplist=free-memory,free-hdd-space",
    ])?;
    let number = |key: &str| {
        rows.first()
            .and_then(|row| field(row, key).parse::<u64>().ok())
            .ok_or("Không đọc được dung lượng trống của router, không tải tệp lên.")
    };
    hardware::require_space(
        number("free-hdd-space")?,
        number("free-memory")?,
        size as u64,
    )
}

fn upload(api: &mut impl Api, name: &str, contents: &str) -> Result<()> {
    require_room(api, contents.len())?;
    let name_word = format!("=name={name}");
    let body = Zeroizing::new(format!("=contents={contents}"));
    api.call(&["/file/add", &name_word, "=type=file", &body])?;
    let query = format!("?name={name}");
    let stored = api.call(&["/file/print", "=.proplist=size", &query])?;
    if stored.first().map(|row| field(row, "size")) != Some(contents.len().to_string().as_str()) {
        return Err("Tệp trên router không đủ nội dung.".into());
    }
    Ok(())
}

fn digest(parts: &[Part]) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        for line in command_lines(&part.script) {
            hash.update(line.as_bytes());
            hash.update(b"\n");
        }
        hash.update(b"\0");
    }
    hash.finalize()
        .iter()
        .take(6)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

// ---------------------------------------------------------------------------
// Điều kiện trước khi đổi router

/// Cổng router mà máy tính đang cắm: ARP cho MAC, bảng host của bridge cho cổng.
fn management_port(api: &mut impl Api) -> Result<String> {
    let unknown = || {
        "Không xác định được cổng router đang cắm máy tính. Cắm máy tính vào một cổng LAN rồi thử lại."
            .to_string()
    };
    let ip = match api.local_ip() {
        Some(IpAddr::V4(ip)) => ip,
        _ => return Err(unknown()),
    };
    let address = format!("?address={ip}");
    let arp = api.call(&[
        "/ip/arp/print",
        "=.proplist=mac-address,interface",
        &address,
    ])?;
    let mac = arp
        .iter()
        .find(|row| field(row, "interface") == "bridge-LAN")
        .map(|row| field(row, "mac-address"))
        .filter(|mac| crate::mactelnet::parse_mac(mac).is_ok())
        .ok_or_else(unknown)?;
    let query = format!("?mac-address={mac}");
    api.call(&["/interface/bridge/host/print", &query])?
        .iter()
        .map(|row| {
            let port = field(row, "on-interface");
            if port.is_empty() {
                field(row, "interface")
            } else {
                port
            }
        })
        .find(|port| !port.is_empty() && *port != "bridge-LAN")
        .map(str::to_string)
        .ok_or_else(unknown)
}

fn count(api: &mut impl Api, path: &str, keep: impl Fn(&Row) -> bool) -> Result<usize> {
    Ok(api.call(&[path])?.iter().filter(|row| keep(row)).count())
}

/// Router phải chưa có cấu hình của bước này (chỉ kiểm khi chưa có dấu).
fn require_clean(api: &mut impl Api, step: u8) -> Result<()> {
    let fixed = |row: &Row| !yes(field(row, "dynamic"));
    let any = |_: &Row| true;
    let mut checks: Vec<(&str, usize)> = Vec::new();
    if matches!(step, 3 | 31) {
        checks.push((
            "rule firewall filter",
            count(api, "/ip/firewall/filter/print", fixed)?,
        ));
        checks.push(("rule NAT", count(api, "/ip/firewall/nat/print", fixed)?));
        checks.push((
            "danh sách WAN",
            count(api, "/interface/list/print", |row| {
                field(row, "name") == "WAN"
            })?,
        ));
    }
    if matches!(step, 3 | 31 | 32) {
        checks.push((
            "rule mangle",
            count(api, "/ip/firewall/mangle/print", fixed)?,
        ));
        checks.push((
            "PPPoE Client",
            count(api, "/interface/pppoe-client/print", any)?,
        ));
        checks.push(("DHCP Client", count(api, "/ip/dhcp-client/print", any)?));
    }
    if step == 32 {
        checks.push((
            "cổng trong danh sách WAN",
            count(api, "/interface/list/member/print", |row| {
                field(row, "list") == "WAN"
            })?,
        ));
    }
    if matches!(step, 4 | 41) {
        checks.push((
            "VLAN",
            count(api, "/interface/vlan/print", |row| {
                !field(row, "name").starts_with("vlan-WAN")
            })?,
        ));
    }
    if matches!(step, 4 | 42) {
        checks.push((
            "PPPoE Server",
            count(api, "/interface/pppoe-server/server/print", any)?,
        ));
    }
    if matches!(step, 4 | 43) {
        checks.push((
            "Simple Queue Auto-FairShare",
            count(api, "/queue/simple/print", |row| {
                field(row, "name") == "Auto-FairShare"
            })?,
        ));
    }
    let found: Vec<String> = checks
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .map(|(label, count)| format!("{label}: {count}"))
        .collect();
    if found.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Router đã có cấu hình của bước này ({}). Không nạp đè.",
            found.join(", ")
        ))
    }
}

/// Bước WAN chỉ được bật khi firewall thật trên router còn đủ, không chỉ dựa vào dấu.
///
/// Mọi rule đang bật đứng trước rule chặn cuối của `input` và `forward` phải đúng nguyên điều
/// kiện của một rule ứng dụng sinh. Rule do bước WireGuard thêm không thể có ở đây: bước đó
/// đòi WAN đã ping được, và khi ấy Bước WAN đã bị từ chối vì nạp rồi.
fn require_firewall(api: &mut impl Api, lan: (Ipv4Addr, u8)) -> Result<()> {
    // Không dùng proplist: phải thấy mọi điều kiện của rule.
    let rows = api.call(&["/ip/firewall/filter/print"])?;
    let known = guard::FirewallRules::new(lan)?;
    let (mut api_ssl, mut wan_blocked) = (false, false);
    let (mut input_closed, mut forward_closed) = (false, false);
    for (index, row) in rows.iter().enumerate() {
        let closed = match field(row, "chain") {
            "input" => input_closed,
            "forward" => forward_closed,
            _ => continue,
        };
        if closed || yes(field(row, "disabled")) || yes(field(row, "dynamic")) {
            continue;
        }
        let kind = known.find(row).ok_or_else(|| {
            format!(
                "Rule số {index} trong /ip firewall filter (cột #) không phải do ứng dụng tạo hoặc đã bị sửa, và đứng trước rule chặn cuối. Nếu là rule tự thêm thì tắt, xóa hoặc dời xuống cuối rồi thử lại; nếu là rule của ứng dụng chưa ai sửa thì giữ nguyên và báo lại lỗi này. Chưa bật WAN."
            )
        })?;
        // Rule bị RouterOS đánh dấu không hợp lệ thì không có tác dụng.
        if yes(field(row, "invalid")) {
            continue;
        }
        match kind {
            guard::Kind::ApiSsl => api_ssl = true,
            guard::Kind::BlockWan => wan_blocked = true,
            guard::Kind::DropInput => input_closed = true,
            guard::Kind::DropForward => forward_closed = true,
            guard::Kind::Other => (),
        }
    }
    (api_ssl && wan_blocked && input_closed && forward_closed)
        .then_some(())
        .ok_or_else(|| {
            "Firewall trên router bị thiếu, bị tắt hoặc sai thứ tự so với Bước Thiết bị & bảo mật. Chưa bật WAN."
                .into()
        })
}

/// Cổng vật lý của mọi đường trong danh sách WAN: `pppoe-WAN1` → `vlan-WAN1` → `ether1`.
fn wan_ports(api: &mut impl Api, ports: &[String]) -> Result<BTreeSet<String>> {
    let mut parents = api.call(&["/interface/pppoe-client/print", "=.proplist=name,interface"])?;
    parents.extend(api.call(&["/interface/vlan/print", "=.proplist=name,interface"])?);
    let members = api.call(&["/interface/list/member/print", "=.proplist=list,interface"])?;
    let mut found = BTreeSet::new();
    for member in members.iter().filter(|row| field(row, "list") == "WAN") {
        let mut name = field(member, "interface");
        // Giới hạn số lớp để dữ liệu lạ không tạo vòng lặp.
        for _ in 0..4 {
            if ports.iter().any(|port| port == name) {
                found.insert(name.to_string());
                break;
            }
            match parents.iter().find(|row| field(row, "name") == name) {
                Some(row) => name = field(row, "interface"),
                None => break,
            }
        }
    }
    Ok(found)
}

/// Tên các VLAN đang bật trên `bridge-LAN`.
fn lan_vlans(api: &mut impl Api) -> Result<Vec<String>> {
    Ok(api
        .call(&[
            "/interface/vlan/print",
            "=.proplist=name,interface,disabled",
        ])?
        .iter()
        .filter(|row| field(row, "interface") == "bridge-LAN" && !yes(field(row, "disabled")))
        .map(|row| field(row, "name").to_string())
        .collect())
}

/// Kiểm mọi điều kiện ngay trên router. Trả về số phần đã xong từ lần trước.
fn prerequisites(
    api: &mut impl Api,
    gateway: &str,
    step: u8,
    parts: &[Part],
    hash: &str,
) -> Result<usize> {
    let seen = read_state(api)?;
    if !seen.step1_done {
        return Err("Router chưa hoàn tất Bước 1.".into());
    }
    if !seen.device_mode.as_ref().is_some_and(DeviceMode::ready) {
        return Err("Chưa qua Bước 2: device-mode cần bật fetch và scheduler.".into());
    }
    if let Some(other) = seen.running_other_than(step) {
        return Err(busy(other));
    }
    seen.require_same_method(step)?;
    match step {
        3 | 31 => (),
        32 if !seen.stages.system.complete() => {
            return Err(format!("Chưa nạp xong {}.", step_label(31)));
        }
        32 => (),
        _ => seen.require_verified()?,
    }
    let (address, prefix) = seen
        .gateway
        .as_deref()
        .and_then(parse_cidr)
        .ok_or("Không đọc được IP của bridge-LAN.")?;
    if gateway.split('/').next() != Some(address.to_string().as_str()) {
        return Err("IP bridge-LAN trên router khác với phiên đang dùng.".into());
    }
    let progress = seen.progress(step);
    let label = step_label(step);
    let finished = match progress.state.as_str() {
        "none" => 0,
        // Script chạy nền đổi dấu sang `running` ở lệnh đầu tiên: còn `sending` là chưa chạy.
        "sending" if progress.total == parts.len() && progress.hash == hash => {
            progress.part.saturating_sub(1)
        }
        // Phần 1 mới gửi, chưa chạy: router chưa đổi gì của bước này, dùng cấu hình mới được.
        "sending" if progress.part <= 1 => 0,
        "sending" => {
            return Err(format!(
                "{label} đang cài dở ({}/{} phần) với cấu hình khác. Dùng đúng cấu hình cũ để làm tiếp, hoặc reset router và làm lại.",
                progress.part - 1, progress.total
            ))
        }
        _ if progress.complete() => return Err(format!("{label} đã được cài trên router.")),
        "ok" if progress.total == parts.len() && progress.hash == hash => progress.part,
        "ok" => {
            return Err(format!(
                "{label} đang cài dở ({}/{} phần) với cấu hình khác. Dùng đúng cấu hình cũ để làm tiếp, hoặc reset router và làm lại.",
                progress.part, progress.total
            ))
        }
        "running" => {
            return Err(format!(
                "Phần {} của {label} chưa báo xong. Đợi rồi đọc lại; nếu router đã khởi động lại thì reset và làm lại.",
                progress.part
            ))
        }
        _ => {
            return Err(format!(
                "{label} lần trước bị lỗi ở phần {}. Reset No Default Configuration rồi làm lại từ Bước 1.",
                progress.part
            ))
        }
    };

    if step == 32 {
        require_firewall(api, (address, prefix))?;
    }
    let vlans = if step == 42 {
        lan_vlans(api)?
    } else {
        Vec::new()
    };
    let touched = inspect_script(step, parts, &seen.ports, (address, prefix), &vlans)?;
    let connected = management_port(api)?;
    if !seen.bridge_ports.contains(&connected) {
        return Err("Máy tính không cắm vào cổng của bridge-LAN.".into());
    }
    if touched.wan.contains(&connected) || touched.changed.contains(&connected) {
        return Err(format!(
            "Cấu hình sẽ đổi cổng {connected} đang cắm máy tính. Giữ cổng này là LAN untagged, hoặc cắm sang cổng LAN khác."
        ));
    }
    if let Some(port) = touched.wan.iter().find(|p| seen.bridge_ports.contains(p)) {
        return Err(format!(
            "Cổng WAN {port} đang nằm trong bridge-LAN. Đổi cổng WAN của dự án hoặc làm lại Bước 1."
        ));
    }
    if !touched.changed.is_empty() {
        if let Some(port) = wan_ports(api, &seen.ports)?
            .intersection(&touched.changed)
            .next()
        {
            return Err(format!(
                "Cổng {port} đang là WAN trên router nên không dùng cho VLAN hay PPPoE Server được. Chọn cổng khác."
            ));
        }
    }
    if finished == 0 {
        require_clean(api, step)?;
        if matches!(step, 4 | 41) {
            let bridge = api.call(&[
                "/interface/bridge/print",
                "=.proplist=vlan-filtering",
                "?name=bridge-LAN",
            ])?;
            if bridge
                .first()
                .is_some_and(|row| yes(field(row, "vlan-filtering")))
            {
                return Err("bridge-LAN đã bật vlan-filtering. Không nạp đè.".into());
            }
        }
    }
    Ok(finished)
}

// ---------------------------------------------------------------------------
// Nạp cấu hình

struct Timing {
    wait: Duration,
    poll: Duration,
}

/// Đẩy lần lượt từng phần; mỗi phần xong mới mở phiên API-SSL mới cho phần tiếp.
fn apply_with<A: Api>(
    connect: &mut dyn FnMut() -> Result<A>,
    gateway: &str,
    step: u8,
    parts: &[Part],
    timing: &Timing,
) -> Result<()> {
    if !matches!(step, 3 | 4 | 31 | 32 | 41 | 42 | 43)
        || parts.is_empty()
        || parts.len() > MAX_PARTS
        || parts.iter().map(|p| p.script.len()).sum::<usize>() > MAX_SCRIPT
    {
        return Err("Yêu cầu cài đặt không hợp lệ.".into());
    }
    let hash = digest(parts);
    let mut api = connect()?;
    let finished = prerequisites(&mut api, gateway, step, parts, &hash)?;
    let total = parts.len();
    for (index, part) in parts.iter().enumerate().skip(finished) {
        let number = index + 1;
        // Không lặp chuỗi lạ từ giao diện quá dài vào thông báo.
        let title: String = part
            .title
            .chars()
            .filter(|c| !c.is_control())
            .take(40)
            .collect();
        let at = format!("phần {number}/{total} ({title})");
        let progress = Progress::of("sending", number, total, &hash);
        let files = chunks(&part.script)?;
        let names: Vec<String> = (1..=files.len())
            .map(|i| file_name(step, number, i))
            .collect();
        if number > finished + 1 {
            api = connect()
                .map_err(|error| format!("Không kết nối lại được API-SSL trước {at}: {error}"))?;
        }
        let sent = (|| {
            remove_files(&mut api)?;
            for (name, contents) in names.iter().zip(&files) {
                upload(&mut api, name, contents)?;
            }
            write_marker(&mut api, step, &progress)
        })();
        if let Err(error) = sent {
            return Err(abort(connect, &format!("Lỗi khi gửi {at}: {error}")));
        }
        let script = format!("=script={}", runner(step, &names, &progress));
        if let Err(error) = api.call(&["/execute", &script]) {
            // Router từ chối thì script chưa chạy. Đứt mạng thì chưa biết: đợi rồi đọc dấu,
            // còn `sending` nghĩa là chưa chạy; ngược lại theo dõi tiếp như bình thường.
            let refused = error.contains("từ chối");
            std::thread::sleep(timing.poll);
            let marker = connect().and_then(|mut fresh| read_marker(&mut fresh, step));
            if refused || matches!(&marker, Ok((_, m)) if m.state == "sending") {
                let _ = connect()
                    .and_then(|mut fresh| restore_marker(&mut fresh, step, index, total, &hash));
                return Err(abort(connect, &format!("Lỗi khi chạy {at}: {error}")));
            }
        }

        let deadline = Instant::now() + timing.wait;
        loop {
            std::thread::sleep(timing.poll);
            // Phiên mới mỗi lần: chứng tỏ đường quản trị vẫn thông.
            let seen = connect().and_then(|mut fresh| {
                let marker = read_marker(&mut fresh, step)?.1;
                Ok((fresh, marker))
            });
            match seen {
                Ok((mut fresh, marker)) if marker.part == number && marker.state == "ok" => {
                    // Script tự xóa tệp; dọn thêm cho chắc. Phần này đã xong nên lỗi khi dọn
                    // không được báo thành thất bại: lần đọc trạng thái sau sẽ xóa lại.
                    let _ = remove_files(&mut fresh);
                    api = fresh;
                    break;
                }
                Ok((mut fresh, marker)) if marker.state == "error" => {
                    let _ = remove_files(&mut fresh);
                    return Err(format!(
                        "Router báo lỗi khi import {at}. Các phần trước đã được áp dụng. Khôi phục: reset No Default Configuration rồi làm lại."
                    ));
                }
                _ if Instant::now() > deadline => {
                    let _ = connect().and_then(|mut fresh| remove_files(&mut fresh));
                    return Err(format!(
                        "Hết thời gian chờ {at}. Đọc lại trạng thái trước khi làm tiếp."
                    ));
                }
                _ => (),
            }
        }
    }
    Ok(())
}

/// Xóa tệp chứa mật khẩu bằng phiên mới (phiên cũ có thể lệch luồng sau lỗi).
fn abort<A: Api>(connect: &mut dyn FnMut() -> Result<A>, reason: &str) -> String {
    let cleaned = connect().and_then(|mut fresh| remove_files(&mut fresh));
    let note = if cleaned.is_ok() {
        "Tệp tạm đã được xóa."
    } else {
        "CHƯA xóa được tệp tạm: bấm \"Xóa tệp tạm\" khi kết nối lại."
    };
    format!("{reason} {note}")
}

pub fn apply(auth: &Auth, step: u8, parts: &[Part]) -> Result<()> {
    apply_with(
        &mut || open_api(auth),
        &auth.gateway,
        step,
        parts,
        &Timing {
            wait: PART_WAIT,
            poll: POLL,
        },
    )
}

/// Xóa tệp tạm còn sót (ứng dụng bị đóng giữa chừng). Trả về số tệp đã xóa.
/// `force`: người dùng đã xác nhận xóa dù dấu trên router vẫn báo đang chạy.
pub fn cleanup(auth: &Auth, force: bool) -> Result<usize> {
    let mut api = open_api(auth)?;
    if force {
        purge_files(&mut api)
    } else {
        remove_files(&mut api)
    }
}

// ---------------------------------------------------------------------------
// Điều kiện qua Bước 3 hoặc Bước WAN

#[derive(Serialize, Debug, PartialEq)]
pub struct WanCheck {
    pub wan: usize,
    pub ok: bool,
    pub message: &'static str,
}

/// Comment của rule định tuyến tạm dùng khi kiểm tra từng WAN.
const CHECK_COMMENT: &str = "studio-wan-check";

/// Chỉ gỡ rule tạm do ứng dụng tạo.
fn remove_check_rules(api: &mut impl Api) -> Result<()> {
    let rows = api.call(&["/routing/rule/print", "=.proplist=.id,comment"])?;
    for row in rows
        .iter()
        .filter(|row| field(row, "comment") == CHECK_COMMENT)
    {
        let id = format!("=.id={}", field(row, ".id"));
        api.call(&["/routing/rule/remove", &id])?;
    }
    Ok(())
}

/// IP phía router của đường ra trong `immediate-gw` (`ip%giao-diện`, hoặc chỉ tên giao diện
/// với PPPoE). Giao diện phải thuộc danh sách WAN, địa chỉ phải là IPv4 đọc được.
fn source_address(api: &mut impl Api, gateway: &str, wans: &[String]) -> Result<Option<Ipv4Addr>> {
    let interface = gateway.rsplit('%').next().unwrap_or("");
    // Dấu phẩy là nhiều đường cùng lúc (ECMP): không biết chọn đường nào.
    if gateway.contains(',') || !wans.iter().any(|wan| wan == interface) {
        return Ok(None);
    }
    let query = format!("?interface={interface}");
    Ok(api
        .call(&["/ip/address/print", "=.proplist=address,disabled", &query])?
        .iter()
        .filter(|row| !yes(field(row, "disabled")))
        .find_map(|row| field(row, "address").split('/').next()?.parse().ok())
        .filter(|ip: &Ipv4Addr| !ip.is_unspecified() && !ip.is_loopback()))
}

/// Mạng (số 32 bit đầu, cuối) của các IP đang bật trên một giao diện.
fn networks(api: &mut impl Api, interface: &str) -> Result<Vec<(u32, u32)>> {
    let query = format!("?interface={interface}");
    Ok(api
        .call(&["/ip/address/print", "=.proplist=address,disabled", &query])?
        .iter()
        .filter(|row| !yes(field(row, "disabled")))
        .filter_map(|row| parse_cidr(field(row, "address")))
        .map(|(address, prefix)| cidr_range(address, prefix))
        .collect())
}

/// Modem phát cùng dải với `bridge-LAN`: không chọn route nào chữa được.
fn overlaps_lan(api: &mut impl Api, wan: &str) -> Result<bool> {
    let lan = networks(api, "bridge-LAN")?;
    Ok(networks(api, wan)?
        .iter()
        .any(|w| lan.iter().any(|l| w.0 <= l.1 && l.0 <= w.1)))
}

fn ping(api: &mut impl Api, source: Option<Ipv4Addr>) -> Result<bool> {
    // Qua rule tạm thì một trả lời chưa đủ: CHR cho thấy gói đầu vẫn lọt theo đường cũ,
    // nên WAN chết cũng nhận được 1 gói.
    let (count, needed) = match source {
        Some(_) => ("=count=4", 2),
        None => ("=count=3", 1),
    };
    let address = format!("=address={PING_TARGET}");
    let source = source.map(|ip| format!("=src-address={ip}"));
    let mut words = vec!["/ping", &address, count];
    words.extend(source.as_deref());
    let replies = api.call(&words)?;
    Ok(replies
        .last()
        .and_then(|row| field(row, "received").parse::<u32>().ok())
        .is_some_and(|received| received >= needed))
}

/// Ping qua đúng bảng `rt_WAN<n>`: `/ping` của RouterOS 7 không chọn được bảng, nên thêm
/// tạm một rule định tuyến theo IP nguồn rồi luôn gỡ, kể cả khi lỗi.
fn ping_through<A: Api>(
    api: &mut A,
    connect: &mut dyn FnMut() -> Result<A>,
    source: Ipv4Addr,
    table: &str,
    settle: Duration,
) -> Result<bool> {
    remove_check_rules(api)?;
    let from = format!("=src-address={source}/32");
    let to = format!("=dst-address={PING_TARGET}/32");
    let table = format!("=table={table}");
    let comment = format!("=comment={CHECK_COMMENT}");
    let result = api
        .call(&[
            "/routing/rule/add",
            &from,
            &to,
            "=action=lookup-only-in-table",
            &table,
            &comment,
        ])
        .and_then(|_| {
            std::thread::sleep(settle);
            ping(api, Some(source))
        });
    // Phiên mới: sau khi hết thời gian chờ, phiên cũ có thể đã hỏng.
    let removed = connect().and_then(|mut fresh| {
        remove_check_rules(&mut fresh)?;
        *api = fresh;
        Ok(())
    });
    if removed.is_err() {
        return Err(format!(
            "Chưa gỡ được rule định tuyến tạm. Xóa rule có comment {CHECK_COMMENT} trong /routing rule, hoặc bấm kiểm tra lại."
        ));
    }
    result
}

fn check_wan<A: Api>(
    api: &mut A,
    connect: &mut dyn FnMut() -> Result<A>,
    wan: usize,
    wans: &[String],
    settle: Duration,
) -> Result<(bool, &'static str)> {
    let multiple = wans.len() > 1;
    // Danh sách WAN được tạo theo đúng thứ tự WAN 1, 2…
    if let Some(interface) = wans.get(wan - 1) {
        if overlaps_lan(api, interface)? {
            return Ok((
                false,
                "Mạng của modem trùng dải LAN của router: đổi dải LAN hoặc đổi dải trên modem.",
            ));
        }
    }
    let table = if multiple {
        format!("rt_WAN{wan}")
    } else {
        "main".to_string()
    };
    let routes = api.call(&[
        "/ip/route/print",
        "=.proplist=routing-table,distance,active,immediate-gw",
        "?dst-address=0.0.0.0/0",
    ])?;
    // Bảng rt_WAN<n> có route dự phòng: chỉ tính khi đường đang dùng là đường chính,
    // nếu không ping sẽ đi nhờ WAN khác.
    let primary = routes.iter().find(|row| {
        let in_table = field(row, "routing-table");
        let in_table = if in_table.is_empty() {
            "main"
        } else {
            in_table
        };
        in_table == table
            && yes(field(row, "active"))
            && (!multiple || field(row, "distance") == "1")
    });
    let Some(primary) = primary else {
        return Ok((
            false,
            "Đường này chưa có route hoạt động (kiểm tra dây, tài khoản, gateway).",
        ));
    };
    let replied = if multiple {
        let Some(source) = source_address(api, field(primary, "immediate-gw"), wans)? else {
            return Ok((false, "Không xác định được IP của đường này để kiểm tra."));
        };
        ping_through(api, connect, source, &table, settle)?
    } else {
        ping(api, None)?
    };
    Ok(if replied {
        (true, "Ping 8.8.8.8 thành công.")
    } else {
        (false, "Ping 8.8.8.8 không có trả lời.")
    })
}

fn verify_with<A: Api>(
    connect: &mut dyn FnMut() -> Result<A>,
    settle: Duration,
) -> Result<Vec<WanCheck>> {
    let mut api = connect()?;
    let mut installed = None;
    for step in [32, 3] {
        let progress = read_marker(&mut api, step)?.1;
        if progress.complete() {
            installed = Some((step, progress));
            break;
        }
    }
    let (step, progress) = installed.ok_or("WAN chưa cài xong trên router.")?;
    let wans: Vec<String> = api
        .call(&["/interface/list/member/print", "=.proplist=list,interface"])?
        .iter()
        .filter(|row| field(row, "list") == "WAN")
        .map(|row| field(row, "interface").to_string())
        .collect();
    let total = wans.len();
    if !(1..=4).contains(&total) {
        return Err("Router không có danh sách WAN do ứng dụng cấu hình.".into());
    }
    let mut checks = Vec::new();
    for wan in 1..=total {
        let (ok, message) = check_wan(&mut api, connect, wan, &wans, settle)?;
        checks.push(WanCheck { wan, ok, message });
    }
    if checks.iter().all(|check| check.ok) {
        let done = Progress::of("verified", progress.part, progress.total, &progress.hash);
        write_marker(&mut api, step, &done)?;
    }
    Ok(checks)
}

pub fn verify(auth: &Auth) -> Result<Vec<WanCheck>> {
    verify_with(&mut || open_api(auth), RULE_SETTLE)
}

#[cfg(test)]
#[path = "setup_tests.rs"]
mod tests;
