//! Dò router bằng MNDP (MikroTik Neighbor Discovery, UDP 5678).
//!
//! Gói MNDP không được xác thực: mọi trường chỉ dùng để hiển thị và chọn router,
//! được giới hạn độ dài và bỏ ký tự điều khiển.

use serde::Serialize;
use socket2::{Domain, Protocol, Socket, Type};
use std::{
    io::ErrorKind,
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    thread,
    time::{Duration, Instant},
};

pub const PORT: u16 = 5678;

const MAX_NEIGHBORS: usize = 64;
const MAX_TEXT: usize = 64;

const TLV_MAC: u16 = 1;
const TLV_IDENTITY: u16 = 5;
const TLV_VERSION: u16 = 7;
const TLV_PLATFORM: u16 = 8;
const TLV_UPTIME: u16 = 10;
const TLV_BOARD: u16 = 12;
const TLV_INTERFACE: u16 = 16;
const TLV_IPV4: u16 = 17;

/// Một card mạng dùng để quét.
#[derive(Clone)]
pub struct Adapter {
    /// IPv4 để gắn socket. Trên Windows phải là địa chỉ của chính card đó.
    pub bind: Ipv4Addr,
    pub mac: [u8; 6],
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Neighbor {
    pub mac: String,
    pub identity: String,
    pub version: String,
    pub platform: String,
    pub board: String,
    /// Cổng trên router mà gói tin đi ra, tức cổng máy tính đang cắm vào.
    pub port: String,
    pub ip: Option<String>,
    pub uptime: u32,
}

pub struct Found {
    /// Vị trí card mạng trong danh sách đã đưa vào `scan`.
    pub adapter: usize,
    pub neighbor: Neighbor,
}

pub struct Scan {
    pub found: Vec<Found>,
    /// Vị trí các card không mở được cổng hoặc không gửi được gói dò.
    pub failed: Vec<usize>,
}

pub fn format_mac(mac: &[u8]) -> String {
    mac.iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

fn text(value: &[u8]) -> String {
    String::from_utf8_lossy(value)
        .chars()
        .filter(|character| !character.is_control())
        .take(MAX_TEXT)
        .collect()
}

/// Gói hỏi (4 byte 0) và gói không phải của RouterOS đều trả về `None`.
pub fn parse(packet: &[u8]) -> Option<Neighbor> {
    let mut rest = packet.get(4..)?;
    let mut neighbor = Neighbor::default();
    while rest.len() >= 4 {
        let kind = u16::from_be_bytes([rest[0], rest[1]]);
        let length = usize::from(u16::from_be_bytes([rest[2], rest[3]]));
        let value = rest.get(4..4 + length)?;
        match kind {
            TLV_MAC if length == 6 => neighbor.mac = format_mac(value),
            TLV_IDENTITY => neighbor.identity = text(value),
            TLV_VERSION => neighbor.version = text(value),
            TLV_PLATFORM => neighbor.platform = text(value),
            TLV_BOARD => neighbor.board = text(value),
            TLV_INTERFACE => neighbor.port = text(value),
            // Trường thời gian chạy dùng little-endian, khác các trường còn lại.
            TLV_UPTIME if length == 4 => {
                neighbor.uptime = u32::from_le_bytes(value.try_into().ok()?)
            }
            TLV_IPV4 if length == 4 => {
                let address = Ipv4Addr::new(value[0], value[1], value[2], value[3]);
                neighbor.ip = (!address.is_unspecified()).then(|| address.to_string());
            }
            _ => {}
        }
        rest = &rest[4 + length..];
    }
    (!neighbor.mac.is_empty() && neighbor.platform == "MikroTik").then_some(neighbor)
}

fn open(bind: Ipv4Addr, port: u16) -> std::io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    // WinBox cũng nghe cổng 5678, cho phép dùng chung.
    socket.set_reuse_address(true)?;
    socket.set_broadcast(true)?;
    socket.bind(&SocketAddr::from((bind, port)).into())?;
    socket.set_nonblocking(true)?;
    Ok(socket.into())
}

/// Quét cùng lúc trên mọi card mạng trong `duration`.
pub fn scan(adapters: &[Adapter], duration: Duration) -> Scan {
    scan_to(
        adapters,
        PORT,
        SocketAddr::from((Ipv4Addr::BROADCAST, PORT)),
        duration,
    )
}

fn scan_to(adapters: &[Adapter], port: u16, to: SocketAddr, duration: Duration) -> Scan {
    let mut result = Scan {
        found: Vec::new(),
        failed: Vec::new(),
    };
    let mut sockets = Vec::new();
    for (index, adapter) in adapters.iter().enumerate() {
        match open(adapter.bind, port) {
            Ok(socket) => sockets.push((index, socket)),
            Err(_) => result.failed.push(index),
        }
    }
    let started = Instant::now();
    let mut requests = 0;
    let mut buffer = [0; 1500];
    while !sockets.is_empty() && started.elapsed() < duration {
        // Gửi hai lần để không phụ thuộc vào một gói bị rơi.
        if requests == 0 || (requests == 1 && started.elapsed() > duration / 3) {
            requests += 1;
            for (index, socket) in &sockets {
                if socket.send_to(&[0; 4], to).is_err() && !result.failed.contains(index) {
                    result.failed.push(*index);
                }
            }
        }
        for (index, socket) in &sockets {
            // Giới hạn số gói mỗi lượt để một mạng ồn ào không giữ vòng lặp.
            for _ in 0..MAX_NEIGHBORS {
                let length = match socket.recv_from(&mut buffer) {
                    Ok((length, _)) => length,
                    Err(error) if error.kind() == ErrorKind::ConnectionReset => continue,
                    Err(_) => break,
                };
                let Some(neighbor) = parse(&buffer[..length]) else {
                    continue;
                };
                if neighbor.mac == format_mac(&adapters[*index].mac) {
                    continue;
                }
                let full = result.found.len() >= MAX_NEIGHBORS;
                let known = result
                    .found
                    .iter_mut()
                    .find(|found| found.adapter == *index && found.neighbor.mac == neighbor.mac);
                match known {
                    Some(found) => found.neighbor = neighbor,
                    None if !full => result.found.push(Found {
                        adapter: *index,
                        neighbor,
                    }),
                    None => {}
                }
            }
        }
        thread::sleep(Duration::from_millis(20));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(fields: &[(u16, &[u8])]) -> Vec<u8> {
        let mut out = vec![0, 0, 0, 1];
        for (kind, value) in fields {
            out.extend_from_slice(&kind.to_be_bytes());
            out.extend_from_slice(&(value.len() as u16).to_be_bytes());
            out.extend_from_slice(value);
        }
        out
    }

    fn router() -> Vec<u8> {
        packet(&[
            (TLV_MAC, &[0x48, 0xa9, 0x8a, 1, 2, 3]),
            (TLV_IDENTITY, b"MikroTik\x1b[31m"),
            (TLV_VERSION, b"7.21.5 (long-term)"),
            (TLV_PLATFORM, b"MikroTik"),
            (TLV_UPTIME, &[10, 1, 0, 0]),
            (TLV_BOARD, b"RB951Ui-2HnD"),
            (TLV_INTERFACE, b"ether2"),
            (TLV_IPV4, &[0, 0, 0, 0]),
        ])
    }

    #[test]
    fn reads_router_fields_and_strips_control_characters() {
        let neighbor = parse(&router()).unwrap();
        assert_eq!(neighbor.mac, "48:A9:8A:01:02:03");
        assert_eq!(neighbor.identity, "MikroTik[31m");
        assert_eq!(neighbor.board, "RB951Ui-2HnD");
        assert_eq!(neighbor.port, "ether2");
        assert_eq!(neighbor.uptime, 266);
        assert_eq!(neighbor.ip, None);
    }

    #[test]
    fn rejects_requests_other_vendors_and_truncated_packets() {
        assert_eq!(parse(&[0; 4]), None);
        assert_eq!(parse(&[]), None);
        let other = packet(&[(TLV_MAC, &[1; 6]), (TLV_PLATFORM, b"Other")]);
        assert_eq!(parse(&other), None);
        // Độ dài khai báo vượt quá gói tin.
        let full = router();
        assert_eq!(parse(&full[..full.len() - 1]), None);
    }

    #[test]
    fn collects_each_router_once_per_adapter() {
        let fake = UdpSocket::bind("127.0.0.1:0").unwrap();
        let to = fake.local_addr().unwrap();
        fake.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let responder = thread::spawn(move || {
            let mut buffer = [0; 16];
            let (length, from) = fake.recv_from(&mut buffer).unwrap();
            assert_eq!(&buffer[..length], &[0; 4]);
            for _ in 0..3 {
                fake.send_to(&router(), from).unwrap();
            }
        });
        let adapters = [Adapter {
            bind: Ipv4Addr::LOCALHOST,
            mac: [2, 0, 0, 0, 0, 1],
        }];
        let scan = scan_to(&adapters, 0, to, Duration::from_millis(600));
        responder.join().unwrap();
        assert!(scan.failed.is_empty());
        assert_eq!(scan.found.len(), 1);
        assert_eq!(scan.found[0].neighbor.port, "ether2");
    }
}
