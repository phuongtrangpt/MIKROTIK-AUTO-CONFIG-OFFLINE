//! Lệnh cho Bước 2–4 qua API-SSL. Điều kiện an toàn nằm trong `studio_routeros::setup`.

use std::sync::{Mutex, MutexGuard, TryLockError};
use studio_routeros::{
    netwatch::{self, Account, Project},
    setup::{
        self, Auth, DeviceModeRequest, NetwatchOutcome, NetwatchRequest, Part, RouterState,
        VpnOptions, VpnResult, WanCheck,
    },
};

/// Chỉ một lượt nạp cấu hình hoặc dọn tệp mỗi lần.
static APPLYING: Mutex<()> = Mutex::new(());
/// Giữ trong lúc thao tác tệp tạm. Đọc trạng thái chỉ giữ khóa này khi dọn, nên không
/// làm lệnh cài đặt bị từ chối (lệnh cài chỉ đợi dọn xong).
static FILES: Mutex<()> = Mutex::new(());
/// Lệnh device-mode chỉ được gửi một lần trong lúc chờ xác nhận vật lý.
static DEVICE_MODE: Mutex<()> = Mutex::new(());

fn lock(mutex: &'static Mutex<()>) -> Option<MutexGuard<'static, ()>> {
    match mutex.try_lock() {
        Ok(guard) => Some(guard),
        Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

fn wait(mutex: &'static Mutex<()>) -> MutexGuard<'static, ()> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

async fn blocking<T: Send + 'static>(
    task: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|_| "Không thực hiện được thao tác trên router.".to_owned())?
}

#[tauri::command]
pub async fn setup_state(auth: Auth) -> Result<RouterState, String> {
    blocking(move || {
        let state = setup::state(&auth)?;
        // Tệp sót lại (ứng dụng bị đóng giữa lúc gửi) có thể chứa mật khẩu: xóa khi
        // không có lượt nạp nào đang chạy.
        if !state.running() {
            if let Some(_guard) = lock(&FILES) {
                let _ = setup::cleanup(&auth, false);
            }
        }
        Ok(state)
    })
    .await
}

#[tauri::command]
pub async fn setup_device_mode(auth: Auth, confirmed: bool) -> Result<DeviceModeRequest, String> {
    if !confirmed {
        return Err("Cần xác nhận trước khi thay đổi router.".into());
    }
    blocking(move || {
        let _guard =
            lock(&DEVICE_MODE).ok_or("Đã gửi lệnh device-mode, đang chờ xác nhận trên router.")?;
        setup::request_device_mode(&auth)
    })
    .await
}

#[tauri::command]
pub async fn setup_apply(
    auth: Auth,
    step: u8,
    parts: Vec<Part>,
    confirmed: bool,
) -> Result<(), String> {
    if !confirmed {
        return Err("Cần xác nhận trước khi thay đổi router.".into());
    }
    blocking(move || {
        let _guard = lock(&APPLYING).ok_or("Đang có một lượt cài đặt khác.")?;
        let _files = wait(&FILES);
        setup::apply(&auth, step, &parts)
    })
    .await
}

#[tauri::command]
pub async fn setup_verify(auth: Auth) -> Result<Vec<WanCheck>, String> {
    blocking(move || {
        // Hai lượt kiểm tra cùng lúc sẽ gỡ rule tạm của nhau.
        let _guard = lock(&APPLYING).ok_or("Đang có một lượt cài đặt hoặc kiểm tra khác.")?;
        setup::verify(&auth)
    })
    .await
}

/// `force`: người dùng đã xác nhận xóa dù router vẫn báo một bước đang chạy.
#[tauri::command]
pub async fn setup_cleanup(auth: Auth, force: bool) -> Result<usize, String> {
    blocking(move || {
        let _guard = lock(&APPLYING).ok_or("Đang cài đặt, chưa xóa tệp tạm được.")?;
        let _files = wait(&FILES);
        setup::cleanup(&auth, force)
    })
    .await
}

#[tauri::command]
pub async fn setup_wireguard(
    app: tauri::AppHandle,
    auth: Auth,
    options: VpnOptions,
    confirmed: bool,
) -> Result<VpnResult, String> {
    if !confirmed {
        return Err("Cần xác nhận trước khi thay đổi router.".into());
    }
    #[cfg(windows)]
    return blocking(move || {
        let _guard = lock(&APPLYING).ok_or("Đang có một lượt cài đặt khác.")?;
        let mut saved = None;
        let result = setup::wireguard(&auth, &options, &mut |plan| {
            crate::project_vpn::store_tunnel(&app, &plan.profile.id, &plan.tunnel)?;
            saved = Some(plan.profile.id.clone());
            Ok(())
        });
        // Router đã được gỡ lại thì khóa trên máy cũng không còn dùng.
        if let (Err(_), Some(id)) = (&result, saved) {
            let _ = crate::project_vpn::discard(&app, &id);
        }
        result
    })
    .await;
    #[cfg(not(windows))]
    {
        let _ = (app, auth, options);
        Err("VPN dự án cần WireGuard for Windows.".into())
    }
}

#[tauri::command]
pub async fn netwatch_projects(account: Account) -> Result<Vec<Project>, String> {
    blocking(move || netwatch::projects(&account)).await
}

#[tauri::command]
pub async fn setup_netwatch(
    auth: Auth,
    account: Account,
    request: NetwatchRequest,
    confirmed: bool,
) -> Result<NetwatchOutcome, String> {
    if !confirmed {
        return Err("Cần xác nhận trước khi thay đổi router.".into());
    }
    blocking(move || {
        let _guard = lock(&APPLYING).ok_or("Đang có một lượt cài đặt khác.")?;
        let _files = wait(&FILES);
        setup::netwatch_install(&auth, &account, &request)
    })
    .await
}
