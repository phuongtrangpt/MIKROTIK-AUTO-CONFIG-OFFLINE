//! Lệnh cho màn hình chọn router: dò MNDP, thử MAC-Telnet và kiểm tra trước khi cài đặt.

use serde::{Deserialize, Serialize};
use studio_routeros::{
    lan_setup::{LanRequest, Status},
    mndp::Neighbor,
    precheck::Precheck,
    RouterInfo,
};
use zeroize::Zeroizing;

#[cfg(windows)]
mod windows;

#[derive(Serialize)]
pub struct AdapterInfo {
    name: String,
    mac: String,
    /// `None` khi Windows chưa cấp địa chỉ cho card vừa cắm.
    ip: Option<String>,
    wired: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Router {
    #[serde(flatten)]
    neighbor: Neighbor,
    adapter: String,
    adapter_mac: String,
    wired: bool,
}

#[derive(Serialize)]
pub struct Discovery {
    adapters: Vec<AdapterInfo>,
    routers: Vec<Router>,
    warnings: Vec<String>,
}

/// Router đã chọn, xác định bằng địa chỉ MAC của router và của card mạng.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    mac: String,
    adapter_mac: String,
}

#[tauri::command]
pub async fn discover_routers() -> Result<Discovery, String> {
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(windows::discover)
        .await
        .map_err(|_| "Không dò được router.".to_owned())?;
    #[cfg(not(windows))]
    Err("Dò router chỉ hỗ trợ trên Windows.".into())
}

#[tauri::command]
pub async fn router_probe(selection: Selection) -> Result<(), String> {
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(move || windows::probe(&selection))
        .await
        .map_err(|_| "Không thử được kết nối MAC-Telnet.".to_owned())?;
    #[cfg(not(windows))]
    {
        let _ = selection;
        Err("Kết nối MAC-Telnet chỉ hỗ trợ trên Windows.".into())
    }
}

#[tauri::command]
pub async fn router_precheck(
    selection: Selection,
    username: String,
    password: String,
) -> Result<Precheck, String> {
    let password = Zeroizing::new(password);
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(move || {
        windows::precheck(&selection, &username, &password)
    })
    .await
    .map_err(|_| "Không kiểm tra được router.".to_owned())?;
    #[cfg(not(windows))]
    {
        let _ = (selection, username, password);
        Err("Kết nối MAC-Telnet chỉ hỗ trợ trên Windows.".into())
    }
}

#[derive(Serialize)]
pub struct Renew {
    /// `ready`: đã nhận IP mới qua DHCP; `staticReady`: IP tĩnh đã nằm trong dải mới;
    /// `static`: card đặt IP tĩnh ngoài dải; `renewed`: đã chạy
    /// `ipconfig /renew`; `failed`: lệnh không chạy được.
    outcome: &'static str,
    address: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Verified {
    gateway: String,
    address: String,
    /// `false`: card máy tính đặt IP tĩnh, DHCP của router chưa được kiểm.
    dhcp: bool,
    ca_pem: String,
    router: RouterInfo,
}

#[cfg(not(windows))]
const UNSUPPORTED: &str = "Cài LAN qua MAC-Telnet chỉ hỗ trợ trên Windows.";

/// Đổi cấu hình router: mọi điều kiện an toàn được backend tự kiểm tra lại.
#[tauri::command]
pub async fn lan_apply(
    selection: Selection,
    username: String,
    password: String,
    request: LanRequest,
    confirmed: bool,
) -> Result<(), String> {
    let password = Zeroizing::new(password);
    if !confirmed {
        return Err("Cần xác nhận trước khi thay đổi router.".into());
    }
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(move || {
        windows::lan_apply(&selection, &username, &password, &request)
    })
    .await
    .map_err(|_| "Không cài được LAN.".to_owned())?;
    #[cfg(not(windows))]
    {
        let _ = (selection, username, password, request);
        Err(UNSUPPORTED.into())
    }
}

#[tauri::command]
pub async fn lan_status(
    selection: Selection,
    username: String,
    password: String,
) -> Result<Status, String> {
    let password = Zeroizing::new(password);
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(move || {
        windows::lan_status(&selection, &username, &password)
    })
    .await
    .map_err(|_| "Không đọc được trạng thái router.".to_owned())?;
    #[cfg(not(windows))]
    {
        let _ = (selection, username, password);
        Err(UNSUPPORTED.into())
    }
}

#[tauri::command]
pub async fn lan_renew(selection: Selection, gateway: String) -> Result<Renew, String> {
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(move || windows::lan_renew(&selection, &gateway))
        .await
        .map_err(|_| "Không xin lại được địa chỉ IP.".to_owned())?;
    #[cfg(not(windows))]
    {
        let _ = (selection, gateway);
        Err(UNSUPPORTED.into())
    }
}

#[tauri::command]
pub async fn lan_verify(
    selection: Selection,
    username: String,
    password: String,
) -> Result<Verified, String> {
    let password = Zeroizing::new(password);
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(move || {
        windows::lan_verify(&selection, &username, &password)
    })
    .await
    .map_err(|_| "Không xác minh được router.".to_owned())?;
    #[cfg(not(windows))]
    {
        let _ = (selection, username, password);
        Err(UNSUPPORTED.into())
    }
}
