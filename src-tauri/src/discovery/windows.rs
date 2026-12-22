//! Liệt kê card mạng vật lý đang kết nối và thực hiện các lệnh dò tìm.

mod lan;
pub use lan::{lan_apply, lan_renew, lan_status, lan_verify};

use super::{AdapterInfo, Discovery, Router, Selection};
use std::{net::Ipv4Addr, ptr, sync::Mutex, time::Duration};
use studio_routeros::{
    mactelnet::{parse_mac, Session, Target},
    mndp,
    precheck::{self, Precheck},
};
use windows_sys::Win32::{
    Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR},
    NetworkManagement::{
        IpHelper::{
            GetAdaptersAddresses, GetIfEntry2, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
            GAA_FLAG_SKIP_MULTICAST, IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211,
            IP_ADAPTER_ADDRESSES_LH, IP_ADAPTER_DHCP_ENABLED, MIB_IF_ROW2,
        },
        Ndis::IfOperStatusUp,
    },
    Networking::WinSock::{IpDadStatePreferred, AF_INET, SOCKADDR_IN},
};

const SCAN: Duration = Duration::from_millis(2500);

/// Hai lượt quét chồng nhau sẽ chia nhau gói trả lời.
static SCANNING: Mutex<()> = Mutex::new(());
/// MAC-Telnet dùng cổng cố định 20561 nên chỉ chạy một phiên mỗi lần.
static TELNET: Mutex<()> = Mutex::new(());

struct Nic {
    name: String,
    mac: [u8; 6],
    ip: Option<Ipv4Addr>,
    wired: bool,
    /// Mọi IPv4 đang dùng trên card, kèm độ dài mặt nạ.
    addresses: Vec<(Ipv4Addr, u8)>,
    /// `false` khi card được đặt IP tĩnh.
    dhcp: bool,
    /// Card vật lý, có dây hoặc Wi-Fi: chỉ những card này được dùng để dò router.
    usable: bool,
}

/// `HardwareInterface` phân biệt card thật với card ảo (Hyper-V, VPN, VirtualBox…).
fn is_hardware(adapter: &IP_ADAPTER_ADDRESSES_LH) -> bool {
    let mut row: MIB_IF_ROW2 = unsafe { std::mem::zeroed() };
    row.InterfaceLuid = adapter.Luid;
    // SAFETY: `row` đã xóa trắng và có InterfaceLuid theo yêu cầu của GetIfEntry2.
    let status = unsafe { GetIfEntry2(&mut row) };
    status == NO_ERROR && row.InterfaceAndOperStatusFlags._bitfield & 1 != 0
}

fn wide_string(text: *const u16) -> String {
    if text.is_null() {
        return String::new();
    }
    let mut length = 0;
    // SAFETY: Windows trả chuỗi UTF-16 kết thúc bằng 0 nằm trong bộ đệm còn sống.
    unsafe {
        while *text.add(length) != 0 {
            length += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(text, length))
    }
}

fn preferred_ipv4(adapter: &IP_ADAPTER_ADDRESSES_LH) -> Vec<(Ipv4Addr, u8)> {
    let mut list = Vec::new();
    let mut next = adapter.FirstUnicastAddress;
    // SAFETY: danh sách liên kết nằm trong bộ đệm của GetAdaptersAddresses.
    while let Some(entry) = unsafe { next.as_ref() } {
        next = entry.Next;
        if entry.DadState != IpDadStatePreferred || entry.Address.lpSockaddr.is_null() {
            continue;
        }
        // SAFETY: đã yêu cầu họ AF_INET nên địa chỉ là SOCKADDR_IN.
        let address = unsafe { &*entry.Address.lpSockaddr.cast::<SOCKADDR_IN>() };
        if address.sin_family == AF_INET {
            // SAFETY: mọi biến thể của union đều là 4 byte địa chỉ.
            let raw = unsafe { address.sin_addr.S_un.S_addr };
            list.push((Ipv4Addr::from(raw.to_ne_bytes()), entry.OnLinkPrefixLength));
        }
    }
    list
}

/// Card vật lý đang kết nối, dùng để dò và quản trị router.
fn adapters() -> Result<Vec<Nic>, String> {
    let mut list = all_adapters()?;
    list.retain(|nic| nic.usable);
    Ok(list)
}

/// Chế độ lab (chỉ bản debug): biến `STUDIO_LAB_ADAPTER` nêu tên một card, kể cả card ảo.
/// Khi đặt biến này thì việc dò MNDP và MAC-Telnet (bind vào card) chỉ dùng card đó. Giới hạn
/// này không áp dụng cho kết nối API/TCP: chúng vẫn đi theo bảng định tuyến của Windows.
fn lab_adapter() -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::env::var("STUDIO_LAB_ADAPTER")
        .ok()
        .filter(|name| !name.is_empty())
}

/// Mọi card đang hoạt động, kể cả card ảo (VPN, Hyper-V) để phát hiện trùng subnet.
fn all_adapters() -> Result<Vec<Nic>, String> {
    let failed = || "Không đọc được danh sách card mạng của Windows.".to_string();
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 32 * 1024;
    for _ in 0..3 {
        // Dùng u64 để bộ đệm thẳng hàng đúng cho cấu trúc của Windows.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let first = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: bộ đệm có ít nhất `size` byte.
        let status =
            unsafe { GetAdaptersAddresses(AF_INET.into(), flags, ptr::null(), first, &mut size) };
        if status == ERROR_BUFFER_OVERFLOW {
            continue;
        }
        if status != NO_ERROR {
            return Err(failed());
        }
        let mut list = Vec::new();
        let lab = lab_adapter();
        let mut next = first.cast_const();
        // SAFETY: con trỏ Next trỏ trong `buffer`, còn sống suốt vòng lặp.
        while let Some(adapter) = unsafe { next.as_ref() } {
            next = adapter.Next;
            let wired = adapter.IfType == IF_TYPE_ETHERNET_CSMACD;
            if adapter.OperStatus != IfOperStatusUp {
                continue;
            }
            let name = wide_string(adapter.FriendlyName);
            let usable = adapter.PhysicalAddressLength == 6
                && match &lab {
                    Some(wanted) => wired && name == *wanted,
                    None => (wired || adapter.IfType == IF_TYPE_IEEE80211) && is_hardware(adapter),
                };
            let mut mac = [0; 6];
            mac.copy_from_slice(&adapter.PhysicalAddress[..6]);
            let addresses = preferred_ipv4(adapter);
            // SAFETY: `Flags` và các bit-field cùng là một u32 trong union.
            let flags = unsafe { adapter.Anonymous2.Flags };
            list.push(Nic {
                name,
                mac,
                ip: addresses.first().map(|(address, _)| *address),
                wired,
                addresses,
                dhcp: flags & IP_ADAPTER_DHCP_ENABLED != 0,
                usable,
            });
        }
        return Ok(list);
    }
    Err(failed())
}

pub fn discover() -> Result<Discovery, String> {
    let _guard = SCANNING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let nics = adapters()?;
    let ready: Vec<&Nic> = nics.iter().filter(|nic| nic.ip.is_some()).collect();
    let targets: Vec<mndp::Adapter> = ready
        .iter()
        .filter_map(|nic| nic.ip.map(|bind| mndp::Adapter { bind, mac: nic.mac }))
        .collect();
    let scan = mndp::scan(&targets, SCAN);
    let warnings = scan
        .failed
        .iter()
        .map(|&index| {
            format!(
                "Không quét được qua card “{}” (cổng UDP 5678 đang bị chiếm hoặc bị chặn).",
                ready[index].name
            )
        })
        .collect();
    let routers = scan
        .found
        .into_iter()
        .map(|found| {
            let nic = ready[found.adapter];
            Router {
                neighbor: found.neighbor,
                adapter: nic.name.clone(),
                adapter_mac: mndp::format_mac(&nic.mac),
                wired: nic.wired,
            }
        })
        .collect();
    Ok(Discovery {
        adapters: nics
            .iter()
            .map(|nic| AdapterInfo {
                name: nic.name.clone(),
                mac: mndp::format_mac(&nic.mac),
                ip: nic.ip.map(|ip| ip.to_string()),
                wired: nic.wired,
            })
            .collect(),
        routers,
        warnings,
    })
}

/// Lấy địa chỉ card mạng từ Windows thay vì tin dữ liệu từ giao diện.
fn target(selection: &Selection) -> Result<Target, String> {
    let adapter_mac = parse_mac(&selection.adapter_mac)?;
    let nic = adapters()?
        .into_iter()
        .find(|nic| nic.mac == adapter_mac)
        .ok_or("Card mạng đã ngắt kết nối. Cắm lại dây rồi quét lại.")?;
    if !nic.wired {
        return Err("Chỉ kết nối MAC-Telnet qua dây mạng cắm thẳng, không dùng Wi-Fi.".into());
    }
    Ok(Target {
        bind: nic
            .ip
            .ok_or("Windows chưa cấp địa chỉ cho card mạng. Đợi vài giây rồi thử lại.")?,
        local_mac: nic.mac,
        router_mac: parse_mac(&selection.mac)?,
    })
}

fn telnet_lock() -> Result<std::sync::MutexGuard<'static, ()>, String> {
    match TELNET.try_lock() {
        Ok(guard) => Ok(guard),
        Err(std::sync::TryLockError::Poisoned(poisoned)) => Ok(poisoned.into_inner()),
        Err(std::sync::TryLockError::WouldBlock) => {
            Err("Đang có một phiên MAC-Telnet khác, hãy đợi xong rồi thử lại.".into())
        }
    }
}

pub fn probe(selection: &Selection) -> Result<(), String> {
    let _guard = telnet_lock()?;
    Session::probe(target(selection)?)
}

pub fn precheck(selection: &Selection, username: &str, password: &str) -> Result<Precheck, String> {
    let _guard = telnet_lock()?;
    let mut session = Session::login(target(selection)?, username, password)?;
    precheck::precheck(&mut session)
}

#[cfg(test)]
mod tests {
    #[test]
    fn lists_only_connected_hardware_adapters() {
        // Chỉ đọc danh sách card của máy chạy test, không gửi gói nào ra mạng.
        for nic in super::adapters().unwrap() {
            assert!(!nic.name.is_empty());
            assert_ne!(nic.mac, [0; 6]);
            println!(
                "{} wired={} có IPv4={}",
                nic.name,
                nic.wired,
                nic.ip.is_some()
            );
        }
    }
}
