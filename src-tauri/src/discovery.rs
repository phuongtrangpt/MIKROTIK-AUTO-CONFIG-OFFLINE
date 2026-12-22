//! Lệnh cho màn hình chọn router: dò MNDP, thử MAC-Telnet và kiểm tra trước khi cài đặt.

use serde::{Deserialize, Serialize};
use studio_routeros::{mndp::Neighbor, precheck::Precheck};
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
