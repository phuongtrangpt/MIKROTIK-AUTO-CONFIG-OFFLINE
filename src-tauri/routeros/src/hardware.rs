//! Nhận diện phần cứng từ dữ liệu router trả về, không dựa vào bảng model cứng.
//!
//! Dùng chung cho kiểm tra qua MAC-Telnet (`precheck`) và trạng thái qua API-SSL (`setup`).
//! Chỉ đọc: ứng dụng không cấu hình Wi-Fi, không cài hay gỡ gói.
//!
//! Hardware Offload: cổng bridge của RouterOS mặc định `hw=yes` nên script không phải bật
//! gì (và không bao giờ đặt `hw=no`). Điều cần báo cho người dùng là chip nào giữ được
//! offload khi bật `vlan-filtering`. Danh sách chip theo tài liệu "Bridge Hardware
//! Offloading": <https://manual.mikrotik.com/docs/bridging-and-switching/>.

use crate::Result;
use serde::Serialize;

const MIB: u64 = 1024 * 1024;
/// Phần trống phải còn lại sau khi tải một tệp lên router. Ngưỡng do ứng dụng chọn.
const SPARE_FLASH: u64 = 512 * 1024;
const SPARE_MEMORY: u64 = 4 * MIB;
const MAX_ITEMS: usize = 64;

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PortKind {
    Copper,
    Sfp,
    SfpPlus,
    Sfp28,
    Qsfp,
    Combo,
}

impl PortKind {
    /// Đọc từ `default-name`, không đổi khi người dùng đặt lại tên cổng.
    fn of(default_name: &str) -> Self {
        let name = default_name.to_ascii_lowercase();
        if name.starts_with("qsfp") {
            Self::Qsfp
        } else if name.starts_with("sfp28") {
            Self::Sfp28
        } else if name.starts_with("sfp-sfpplus") || name.starts_with("sfpplus") {
            Self::SfpPlus
        } else if name.starts_with("sfp") {
            Self::Sfp
        } else if name.starts_with("combo") {
            Self::Combo
        } else {
            Self::Copper
        }
    }
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Port {
    pub name: String,
    pub default_name: String,
    pub kind: PortKind,
}

impl Port {
    pub fn new(default_name: &str, name: &str) -> Self {
        let default_name = if default_name.is_empty() {
            name
        } else {
            default_name
        };
        Self {
            name: name.to_string(),
            default_name: default_name.to_string(),
            kind: PortKind::of(default_name),
        }
    }
}

/// Khả năng giữ Hardware Offload khi bridge bật `vlan-filtering`.
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum VlanOffload {
    /// Mọi chip switch đọc được đều hỗ trợ.
    Supported,
    /// Có chip không hỗ trợ: bật lọc VLAN thì CPU chuyển mạch.
    Unsupported,
    /// Không đọc được chip, hoặc chip chưa có trong tài liệu đã tra.
    #[default]
    Unknown,
}

fn chip_offload(chip: &str) -> VlanOffload {
    let chip: String = chip
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let has = |list: &[&str]| list.iter().any(|item| chip.contains(item));
    if has(&[
        "mt7621", "mt7531", "en7523", "rtl8367", "88e6393", "88e6191", "88e6190", "qca8386",
        "98dx", "98px4", "98cx",
    ]) {
        VlanOffload::Supported
    } else if has(&[
        "qca8337",
        "atheros8327",
        "atheros8316",
        "atheros8227",
        "atheros7240",
        "ipqppe",
    ]) {
        VlanOffload::Unsupported
    } else {
        VlanOffload::Unknown
    }
}

/// Giá trị thô đọc từ router; thiếu thì để trống, không đoán.
#[derive(Debug, Default, Clone)]
pub struct Readings {
    pub board: String,
    pub architecture: String,
    pub total_memory: Option<u64>,
    pub free_memory: Option<u64>,
    pub total_flash: Option<u64>,
    pub free_flash: Option<u64>,
    pub ports: Vec<Port>,
    /// Tên các gói đang bật.
    pub packages: Vec<String>,
    /// `type` của từng chip switch.
    pub switch_chips: Vec<String>,
    /// Số interface loại `wlan` (gói wireless) và `wifi`.
    pub wlan_interfaces: u32,
    pub wifi_interfaces: u32,
}

#[derive(Serialize, Debug, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Hardware {
    pub board: String,
    pub architecture: String,
    pub total_memory: Option<u64>,
    pub free_memory: Option<u64>,
    pub total_flash: Option<u64>,
    pub free_flash: Option<u64>,
    pub ports: Vec<Port>,
    /// `wireless`, `wifi`, hoặc không có gói/card Wi-Fi.
    pub wifi_driver: Option<&'static str>,
    pub wifi_radios: u32,
    pub switch_chips: Vec<String>,
    pub vlan_offload: VlanOffload,
    /// RAM từ 64 MB trở xuống, hoặc CPU smips/mipsbe.
    pub constrained: bool,
    pub warnings: Vec<String>,
}

pub fn assess(mut readings: Readings) -> Hardware {
    readings.ports.truncate(MAX_ITEMS);
    readings.switch_chips.truncate(8);
    let has_package = |test: fn(&str) -> bool| readings.packages.iter().any(|p| test(p));
    let wifi_driver = if readings.wifi_interfaces > 0
        || has_package(|p| p.starts_with("wifi-") || p == "wifiwave2")
    {
        Some("wifi")
    } else if readings.wlan_interfaces > 0 || has_package(|p| p == "wireless") {
        Some("wireless")
    } else {
        None
    };
    let chips: Vec<VlanOffload> = readings
        .switch_chips
        .iter()
        .map(|chip| chip_offload(chip))
        .collect();
    let vlan_offload = if chips.contains(&VlanOffload::Unsupported) {
        VlanOffload::Unsupported
    } else if !chips.is_empty() && chips.iter().all(|c| *c == VlanOffload::Supported) {
        VlanOffload::Supported
    } else {
        VlanOffload::Unknown
    };
    let low_memory = readings.total_memory.is_some_and(|bytes| bytes <= 64 * MIB);
    let constrained = low_memory || matches!(readings.architecture.as_str(), "smips" | "mipsbe");

    let mut warnings = Vec::new();
    if constrained {
        warnings.push(
            "Thiết bị cấu hình thấp: PPPoE Server, Queue/PCQ và PCC nhiều WAN dùng nhiều CPU và RAM. Chỉ bật phần thật cần."
                .to_string(),
        );
    }
    // Flash 16 MB thường được RouterOS báo đúng 16.0 MiB.
    if readings.total_flash.is_some_and(|bytes| bytes <= 17 * MIB) {
        warnings.push(
            "Flash 16 MB: không cài thêm gói, giữ log trong bộ nhớ (mặc định), không lưu tệp lớn trên router."
                .to_string(),
        );
    }
    match vlan_offload {
        VlanOffload::Unsupported => warnings.push(
            "Chip switch này mất Hardware Offload khi bật vlan-filtering (Bước 4 có VLAN): CPU sẽ chuyển mạch, tốc độ giữa các cổng giảm."
                .to_string(),
        ),
        VlanOffload::Unknown => warnings.push(
            "Chưa xác định được chip switch có giữ Hardware Offload khi bật vlan-filtering hay không."
                .to_string(),
        ),
        VlanOffload::Supported => {}
    }
    if wifi_driver.is_some() {
        warnings.push("Ứng dụng chỉ nhận diện Wi-Fi, không cấu hình Wi-Fi.".to_string());
    }
    Hardware {
        board: readings.board,
        architecture: readings.architecture,
        total_memory: readings.total_memory,
        free_memory: readings.free_memory,
        total_flash: readings.total_flash,
        free_flash: readings.free_flash,
        ports: readings.ports,
        wifi_driver,
        wifi_radios: readings.wlan_interfaces + readings.wifi_interfaces,
        switch_chips: readings.switch_chips,
        vlan_offload,
        constrained,
        warnings,
    }
}

/// Đủ chỗ để nhận một tệp `size` byte hay không. Không tự xóa gói hay tệp của người dùng.
pub fn require_space(free_flash: u64, free_memory: u64, size: u64) -> Result<()> {
    if free_flash < size.saturating_add(SPARE_FLASH) {
        return Err(format!(
            "Router không đủ flash trống (còn {} KB). Xóa bớt tệp không dùng trong Files rồi thử lại.",
            free_flash / 1024
        ));
    }
    if free_memory < size.saturating_mul(2).saturating_add(SPARE_MEMORY) {
        return Err(format!(
            "Router không đủ RAM trống (còn {} KB). Khởi động lại router rồi thử lại.",
            free_memory / 1024
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "hardware_tests.rs"]
mod tests;
