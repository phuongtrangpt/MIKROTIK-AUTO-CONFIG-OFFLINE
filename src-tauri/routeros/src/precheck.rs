//! Kiểm tra router trước khi cài đặt lần đầu. Chỉ đọc, không đổi cấu hình.

use crate::mactelnet::{Console, Result};
use serde::Serialize;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(20);

/// Những mục phải trống trên router đã reset No Default Configuration.
const SECTIONS: [(&str, &str); 8] = [
    ("Địa chỉ IP", "/ip address find where dynamic=no"),
    ("Bridge", "/interface bridge find"),
    (
        "Rule firewall filter",
        "/ip firewall filter find where dynamic=no",
    ),
    ("Rule NAT", "/ip firewall nat find where dynamic=no"),
    ("DHCP Server", "/ip dhcp-server find"),
    ("DHCP Client", "/ip dhcp-client find"),
    ("PPPoE Client", "/interface pppoe-client find"),
    ("VLAN", "/interface vlan find"),
];

#[derive(Serialize, Debug, PartialEq)]
pub struct Leftover {
    pub label: &'static str,
    pub count: u32,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Precheck {
    pub identity: String,
    pub version: String,
    pub board: String,
    pub version_ok: bool,
    /// Rỗng nghĩa là router đang trống, nạp cấu hình mới được.
    pub leftovers: Vec<Leftover>,
    /// `None` khi phiên bản router không đọc được device-mode.
    pub device_mode: Option<DeviceMode>,
    /// Tên các cổng ethernet, để chọn cổng LAN.
    pub ports: Vec<String>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct DeviceMode {
    pub mode: String,
    pub fetch: bool,
    pub scheduler: bool,
}

/// Bước 1 yêu cầu RouterOS từ 7.17.
pub fn version_supported(version: &str) -> bool {
    let mut parts = version
        .split_whitespace()
        .next()
        .unwrap_or("")
        .split('.')
        .map(|part| {
            let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
            digits.parse::<u32>().unwrap_or(0)
        });
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    (major, minor) >= (7, 17)
}

/// Chạy `:put` và lấy dòng bắt đầu bằng `S1|`; thẻ được ghép từ hai nửa để
/// dòng router dội lại lệnh không khớp nhầm.
pub(crate) fn tagged<C: Console>(session: &mut C, expression: &str) -> Result<Option<String>> {
    tagged_with(session, "", expression)
}

/// Như `tagged`, kèm khai báo đứng đầu cùng dòng (ví dụ `:global x; `) vì mỗi dòng
/// terminal là một phạm vi biến riêng.
pub(crate) fn tagged_with<C: Console>(
    session: &mut C,
    declarations: &str,
    expression: &str,
) -> Result<Option<String>> {
    let output = session.command(
        &format!("{declarations}:put (\"S\" . \"1|\" . {expression})"),
        TIMEOUT,
    )?;
    Ok(output
        .lines()
        .find_map(|line| line.trim().strip_prefix("S1|"))
        .map(str::to_string))
}

fn parse_leftovers(line: &str) -> Option<Vec<Leftover>> {
    let counts: Vec<u32> = line
        .split('|')
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    (counts.len() == SECTIONS.len()).then(|| {
        SECTIONS
            .iter()
            .zip(counts)
            .filter(|(_, count)| *count > 0)
            .map(|(&(label, _), count)| Leftover { label, count })
            .collect()
    })
}

fn parse_device_mode(line: &str) -> Option<DeviceMode> {
    let mut parts = line.split('|');
    let mode = parts.next()?.to_string();
    let yes = |part: &str| matches!(part, "true" | "yes");
    Some(DeviceMode {
        mode,
        fetch: yes(parts.next()?),
        scheduler: yes(parts.next()?),
    })
}

/// Mỗi cổng in một dòng `P1|tên`; thẻ được ghép từ hai nửa như `tagged`.
fn parse_ports(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| line.trim().strip_prefix("P1|"))
        .map(str::to_string)
        .take(64)
        .collect()
}

pub fn precheck<C: Console>(session: &mut C) -> Result<Precheck> {
    let unreadable = || "Router trả lời không đúng dạng khi kiểm tra.".to_string();
    let info = tagged(
        session,
        "[/system resource get version] . \"|\" . [/system resource get board-name] . \"|\" . [/system identity get name]",
    )?
    .ok_or_else(unreadable)?;
    // Tên router đứng cuối vì có thể chứa ký tự phân cách.
    let mut info = info.splitn(3, '|');
    let version = info.next().ok_or_else(unreadable)?.to_string();
    let board = info.next().ok_or_else(unreadable)?.to_string();
    let identity = info.next().ok_or_else(unreadable)?.to_string();

    let counts = SECTIONS
        .iter()
        .map(|(_, query)| format!("[:len [{query}]]"))
        .collect::<Vec<_>>()
        .join(" . \"|\" . ");
    let leftovers = tagged(session, &counts)?
        .and_then(|line| parse_leftovers(&line))
        .ok_or_else(unreadable)?;

    let device_mode = tagged(
        session,
        "[/system device-mode get mode] . \"|\" . [/system device-mode get fetch] . \"|\" . [/system device-mode get scheduler]",
    )?
    .and_then(|line| parse_device_mode(&line));

    let ports = parse_ports(&session.command(
        ":foreach i in=[/interface ethernet find] do={ :put (\"P\" . \"1|\" . [/interface ethernet get $i name]) }",
        TIMEOUT,
    )?);

    Ok(Precheck {
        ports,
        version_ok: version_supported(&version),
        identity,
        version,
        board,
        leftovers,
        device_mode,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_routeros_7_17() {
        assert!(version_supported("7.17 (stable)"));
        assert!(version_supported("7.21.5 (long-term)"));
        assert!(version_supported("7.20beta2"));
        assert!(!version_supported("7.16.2 (stable)"));
        assert!(!version_supported("6.49.10 (long-term)"));
        assert!(!version_supported(""));
    }

    #[test]
    fn lists_only_non_empty_sections() {
        assert_eq!(parse_leftovers("0|0|0|0|0|0|0|0"), Some(Vec::new()));
        assert_eq!(
            parse_leftovers("2|1|0|0|0|0|0|0").unwrap(),
            vec![
                Leftover {
                    label: "Địa chỉ IP",
                    count: 2
                },
                Leftover {
                    label: "Bridge",
                    count: 1
                }
            ]
        );
        // Thiếu cột hoặc không phải số thì không được coi là router trống.
        assert_eq!(parse_leftovers("0|0"), None);
        assert_eq!(parse_leftovers("bad command name|0|0|0|0|0|0|0"), None);
    }

    #[test]
    fn reads_device_mode() {
        assert_eq!(
            parse_device_mode("home|false|false"),
            Some(DeviceMode {
                mode: "home".into(),
                fetch: false,
                scheduler: false
            })
        );
        assert_eq!(parse_device_mode("home"), None);
    }
}
