//! Bước 5b: NetWatch. Máy tính gọi máy chủ NetWatch qua HTTPS, kiểm bộ cài, rồi đưa lên
//! router thành tệp riêng `studio-setup-netwatch.rsc` và chạy như một phần cài đặt.
//!
//! Khóa trong bộ cài chỉ được máy chủ trả một lần: mọi điều kiện trên router được kiểm
//! trước khi xin khóa; hỏng sau đó thì phải xác nhận tạo lại (409).

use super::{
    abort, field, marker_name, open_api, read_marker, remove_files, runner, upload,
    vpn::require_internet, write_marker, Api, Auth, Progress, MAX_FILE, PART_WAIT, POLL,
};
use crate::{
    netwatch::{self, check_installer, Account, Pair, Service, SUPPORTED_VERSION},
    Result,
};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

const FILE: &str = "studio-setup-netwatch.rsc";
const CA_FILE: &str = "studio-setup-netwatch-ca.crt";
/// CA gốc công khai của Let's Encrypt (ISRG Root X1 và X2).
const DEFAULT_CA: &str = include_str!("netwatch_roots.pem");
/// Dấu tiến trình riêng, không trùng Bước 3 và 4.
const STEP: u8 = 5;
const SEEN_WAIT: Duration = Duration::from_secs(90);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetwatchRequest {
    /// Trống: tạo dự án mới.
    project_id: String,
    name: String,
    model: String,
    mode: String,
    /// Người dùng đã đồng ý thay khóa cũ.
    replace: bool,
    /// CA riêng để router xác minh máy chủ khi RouterOS dưới 7.19; trống thì dùng [`DEFAULT_CA`].
    ca_pem: String,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NetwatchOutcome {
    /// `receiving`, `waiting`, `needsReplace`.
    pub status: &'static str,
    pub project_id: String,
}

struct Timing {
    wait: Duration,
    seen: Duration,
    poll: Duration,
}

fn version(text: &str) -> Option<(u32, u32)> {
    let number = text.split(' ').next()?;
    let mut parts = number.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?;
    let digits: String = minor.chars().take_while(char::is_ascii_digit).collect();
    Some((major, digits.parse().ok()?))
}

/// CA cần nạp lên router: `None` khi RouterOS đã có sẵn CA công cộng (từ 7.19).
fn router_ca(release: (u32, u32), ca_pem: &str) -> Result<Option<String>> {
    if release >= (7, 19) {
        return Ok(None);
    }
    // Git trên Windows có thể đổi xuống dòng của gói nhúng thành CRLF.
    let custom = ca_pem.trim();
    if custom.is_empty() {
        return Ok(Some(DEFAULT_CA.replace("\r\n", "\n").trim().to_string()));
    }
    if custom.len() > 32768
        || custom.contains("PRIVATE KEY")
        || native_tls::Certificate::from_pem(custom.as_bytes()).is_err()
    {
        return Err(
            "Tệp CA (PEM) của máy chủ NetWatch không hợp lệ. Để trống ô CA để dùng CA gốc có sẵn."
                .into(),
        );
    }
    Ok(Some(custom.replace("\r\n", "\n")))
}

/// Cho router tin chứng chỉ HTTPS của máy chủ (bộ cài dùng `check-certificate=yes`).
fn trust(api: &mut impl Api, ca: Option<&str>) -> Result<()> {
    let Some(ca) = ca else {
        api.call(&[
            "/certificate/settings/set",
            "=builtin-trust-anchors=trusted",
        ])?;
        return Ok(());
    };
    // Tệp còn sót từ lần trước làm `/file/add` báo lỗi.
    remove_files(api)?;
    let file = format!("=file-name={CA_FILE}");
    let imported = upload(api, CA_FILE, ca)
        .and_then(|_| api.call(&["/certificate/import", &file, "=passphrase="]));
    let removed = remove_files(api);
    imported?;
    removed.map(|_| ())
}

fn preconditions(api: &mut impl Api, gateway: &str) -> Result<(String, (u32, u32), Vec<String>)> {
    let seen = require_internet(api, gateway)?;
    if !seen
        .device_mode
        .as_ref()
        .is_some_and(super::DeviceMode::ready)
    {
        return Err("Chưa qua Bước 2: device-mode cần bật fetch và scheduler.".into());
    }
    let release = version(&seen.version)
        .filter(|(major, minor)| *major == 7 && *minor >= 17)
        .ok_or("NetWatch cần RouterOS 7.17 trở lên.")?;
    // Đồng hồ sai thì router không xác minh được chứng chỉ.
    let ntp = api.call(&["/system/ntp/client/print"])?;
    if ntp.first().map(|row| field(row, "status")) != Some("synchronized") {
        return Err(
            "Đồng hồ router chưa đồng bộ NTP. Chờ vài phút sau khi có Internet rồi thử lại.".into(),
        );
    }
    let script = api.call(&[
        "/system/script/print",
        "=.proplist=comment",
        "?name=netwatch-collect",
    ])?;
    if script
        .first()
        .is_some_and(|row| field(row, "comment") != "NetWatch read-only telemetry")
    {
        return Err("Router có script netwatch-collect không do NetWatch tạo.".into());
    }
    let wans: Vec<String> = api
        .call(&["/interface/list/member/print", "=.proplist=list,interface"])?
        .iter()
        .filter(|row| field(row, "list") == "WAN")
        .map(|row| field(row, "interface").to_string())
        .filter(|name| !name.is_empty() && name.len() <= 100)
        .collect();
    if wans.is_empty() || wans.len() > 32 {
        return Err("Router không có danh sách WAN do ứng dụng cấu hình.".into());
    }
    Ok((seen.version, release, wans))
}

/// Nạp bộ cài rồi đợi script chạy nền ghi dấu. `Ok(false)`: import báo lỗi.
fn import<A: Api>(
    connect: &mut dyn FnMut() -> Result<A>,
    mut api: A,
    script: &str,
    timing: &Timing,
) -> Result<bool> {
    let progress = Progress::of("sending", 1, 1, "netwatch");
    let names = [FILE.to_string()];
    let sent = remove_files(&mut api)
        .and_then(|_| upload(&mut api, FILE, script))
        .and_then(|_| write_marker(&mut api, STEP, &progress));
    if let Err(error) = sent {
        return Err(abort(connect, &format!("Lỗi khi gửi bộ cài: {error}")));
    }
    let execute = format!("=script={}", runner(STEP, &names, &progress));
    if let Err(error) = api.call(&["/execute", &execute]) {
        if error.contains("từ chối") {
            return Err(abort(
                connect,
                &format!("Router không chạy bộ cài: {error}"),
            ));
        }
    }
    let deadline = Instant::now() + timing.wait;
    loop {
        std::thread::sleep(timing.poll);
        let marker = connect().and_then(|mut fresh| {
            let marker = read_marker(&mut fresh, STEP)?.1;
            Ok((fresh, marker))
        });
        match marker {
            Ok((mut fresh, marker)) if matches!(marker.state.as_str(), "ok" | "error") => {
                let _ = remove_files(&mut fresh);
                return Ok(marker.state == "ok");
            }
            _ if Instant::now() > deadline => {
                return Err(abort(
                    connect,
                    &format!(
                        "Hết thời gian chờ router chạy bộ cài (dấu {}).",
                        marker_name(STEP)
                    ),
                ));
            }
            _ => (),
        }
    }
}

fn install_with<A: Api, S: Service>(
    connect: &mut dyn FnMut() -> Result<A>,
    gateway: &str,
    login: &mut dyn FnMut() -> Result<S>,
    request: &NetwatchRequest,
    timing: &Timing,
) -> Result<NetwatchOutcome> {
    let mut api = connect()?;
    let (full_version, release, wans) = preconditions(&mut api, gateway)?;
    let ca = router_ca(release, &request.ca_pem)?;

    // Đăng nhập và đọc danh sách trước khi đổi bất cứ thứ gì trên router.
    let mut service = login()?;
    if let Some(found) = service
        .server_version()
        .filter(|found| found != SUPPORTED_VERSION)
    {
        return Err(format!(
            "Máy chủ NetWatch đang chạy bản {found}, ứng dụng chỉ hỗ trợ bản {SUPPORTED_VERSION}. Chưa thay đổi gì; cần cập nhật ứng dụng."
        ));
    }
    let existing = service.projects()?;
    let chosen = if request.project_id.is_empty() {
        let name = request.name.trim().to_lowercase();
        if existing.iter().any(|p| p.name.to_lowercase() == name) {
            return Err(
                "NetWatch đã có dự án cùng tên. Chọn dự án đó trong danh sách, hoặc đổi tên."
                    .into(),
            );
        }
        None
    } else {
        Some(
            existing
                .into_iter()
                .find(|p| p.id == request.project_id)
                .ok_or("Không còn dự án NetWatch đã chọn. Tải lại danh sách.")?,
        )
    };
    // Phiên mới: đăng nhập máy chủ có thể làm phiên cũ hết hạn.
    trust(&mut connect()?, ca.as_deref())?;
    let project = match chosen {
        Some(project) => project,
        None => service.create(&request.name, &request.model, &request.mode)?,
    };
    let previous = project.last_seen.unwrap_or(0);
    // Xin khóa trước khi ghi danh sách WAN: gặp 409 thì máy chủ chưa bị đổi gì.
    let script = match service.pair(&project.id, &full_version, request.replace)? {
        Pair::Exists => {
            return Ok(NetwatchOutcome {
                status: "needsReplace",
                project_id: project.id,
            })
        }
        Pair::Installer(script) => script,
    };
    // Từ đây khóa đã cấp: mọi lỗi đều cần tạo lại khóa ở lần sau.
    let again = |error: String| {
        format!("{error} Khóa của dự án đã cấp và không lấy lại được: lần sau đồng ý tạo lại khóa.")
    };
    check_installer(&script, &project.id, &project.mode).map_err(again)?;
    if script.len() > MAX_FILE {
        return Err(again("Bộ cài quá lớn.".into()));
    }
    // Phiên mới: lời gọi máy chủ có thể làm phiên cũ hết hạn.
    service.configure(&project.id, &wans).map_err(again)?;
    let api = connect().map_err(again)?;
    let imported = import(connect, api, &script, timing).map_err(again)?;

    let deadline = Instant::now() + timing.seen;
    loop {
        let seen = service.projects().ok().and_then(|list| {
            list.into_iter()
                .find(|p| p.id == project.id)
                .and_then(|p| p.last_seen)
        });
        if seen.is_some_and(|at| at > previous) {
            return Ok(NetwatchOutcome {
                status: "receiving",
                project_id: project.id,
            });
        }
        if Instant::now() > deadline {
            break;
        }
        std::thread::sleep(timing.poll);
    }
    if imported {
        Ok(NetwatchOutcome {
            status: "waiting",
            project_id: project.id,
        })
    } else {
        Err(again(
            "Router báo lỗi khi chạy bộ cài (thường do không gửi được lần đầu). Kiểm tra Internet, DNS, đồng hồ và script netwatch-collect."
                .into(),
        ))
    }
}

pub fn netwatch_install(
    auth: &Auth,
    account: &Account,
    request: &NetwatchRequest,
) -> Result<NetwatchOutcome> {
    install_with(
        &mut || open_api(auth),
        &auth.gateway,
        &mut || netwatch::Client::login(account),
        request,
        &Timing {
            wait: PART_WAIT,
            seen: SEEN_WAIT,
            poll: POLL,
        },
    )
}

#[cfg(test)]
#[path = "setup_netwatch_tests.rs"]
mod tests;
