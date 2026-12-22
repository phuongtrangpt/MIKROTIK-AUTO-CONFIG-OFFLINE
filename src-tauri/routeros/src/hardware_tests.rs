//! Dữ liệu giả theo cổng, chip và dung lượng điển hình của từng dòng máy. Không đọc từ
//! router thật: tên cổng, kiểu chip và số byte là giả định để kiểm logic phân loại.

use super::*;

const MB: u64 = 1024 * 1024;

struct Model {
    board: &'static str,
    arch: &'static str,
    ram: u64,
    flash: u64,
    copper: u32,
    extra: &'static [&'static str],
    packages: &'static [&'static str],
    chips: &'static [&'static str],
    wifi: Option<&'static str>,
    offload: VlanOffload,
    constrained: bool,
}

fn model(m: &Model) -> Hardware {
    let ports = (1..=m.copper)
        .map(|n| format!("ether{n}"))
        .chain(m.extra.iter().map(|name| name.to_string()))
        .map(|name| Port::new(&name, &name))
        .collect();
    assess(Readings {
        board: m.board.into(),
        architecture: m.arch.into(),
        total_memory: Some(m.ram * MB),
        free_memory: Some(m.ram * MB / 2),
        total_flash: Some(m.flash * MB),
        free_flash: Some(m.flash * MB / 3),
        ports,
        packages: m.packages.iter().map(|p| p.to_string()).collect(),
        switch_chips: m.chips.iter().map(|c| c.to_string()).collect(),
        ..Readings::default()
    })
}

macro_rules! m {
    ($board:literal, $arch:literal, $ram:literal, $flash:literal, $copper:literal, $extra:expr, $pkg:expr, $chips:expr, $wifi:expr, $offload:ident, $constrained:literal) => {
        Model {
            board: $board,
            arch: $arch,
            ram: $ram,
            flash: $flash,
            copper: $copper,
            extra: $extra,
            packages: $pkg,
            chips: $chips,
            wifi: $wifi,
            offload: VlanOffload::$offload,
            constrained: $constrained,
        }
    };
}

const OLD_WIFI: &[&str] = &["routeros", "wireless"];
const AC_WIFI: &[&str] = &["routeros", "wifi-qcom-ac"];
const AX_WIFI: &[&str] = &["routeros", "wifi-qcom"];
const BASE: &[&str] = &["routeros"];

fn models() -> Vec<Model> {
    vec![
        m!(
            "hAP lite",
            "smips",
            32,
            16,
            4,
            &[],
            OLD_WIFI,
            &["Atheros-8227"],
            Some("wireless"),
            Unsupported,
            true
        ),
        m!(
            "RB951Ui-2HnD",
            "mipsbe",
            128,
            128,
            5,
            &[],
            OLD_WIFI,
            &["Atheros-8327"],
            Some("wireless"),
            Unsupported,
            true
        ),
        m!(
            "hEX RB750Gr3",
            "mmips",
            256,
            16,
            5,
            &[],
            BASE,
            &["MediaTek-MT7621"],
            None,
            Supported,
            false
        ),
        m!(
            "E50UG",
            "arm",
            512,
            128,
            5,
            &[],
            BASE,
            &["EN7523"],
            None,
            Supported,
            false
        ),
        m!(
            "L009UiGS",
            "arm",
            512,
            128,
            8,
            &["sfp1"],
            BASE,
            &["Marvell-88E6190"],
            None,
            Supported,
            false
        ),
        m!(
            "hAP ac2",
            "arm",
            128,
            16,
            5,
            &[],
            AC_WIFI,
            &["Atheros-8327"],
            Some("wifi"),
            Unsupported,
            false
        ),
        m!(
            "hAP ax2",
            "arm64",
            1024,
            128,
            5,
            &[],
            AX_WIFI,
            &[],
            Some("wifi"),
            Unknown,
            false
        ),
        m!(
            "hAP ax3",
            "arm64",
            1024,
            128,
            5,
            &[],
            AX_WIFI,
            &[],
            Some("wifi"),
            Unknown,
            false
        ),
        m!(
            "RB4011iGS+",
            "arm",
            1024,
            512,
            10,
            &["sfp-sfpplus1"],
            BASE,
            &["Realtek-RTL8367", "Realtek-RTL8367"],
            None,
            Supported,
            false
        ),
        m!(
            "RB5009UG+S+",
            "arm64",
            1024,
            1024,
            8,
            &["sfp-sfpplus1"],
            BASE,
            &["Marvell-88E6393X"],
            None,
            Supported,
            false
        ),
        m!(
            "CCR2004-1G-12S+2XS",
            "arm64",
            4096,
            128,
            1,
            &[
                "sfp-sfpplus1",
                "sfp-sfpplus2",
                "sfp-sfpplus3",
                "sfp-sfpplus4",
                "sfp28-1",
                "sfp28-2"
            ],
            BASE,
            &[],
            None,
            Unknown,
            false
        ),
    ]
}

#[test]
fn recognises_every_common_model_from_what_the_router_reports() {
    for expected in models() {
        let found = model(&expected);
        let at = expected.board;
        assert_eq!(found.board, expected.board);
        assert_eq!(found.architecture, expected.arch, "{at}");
        assert_eq!(
            found.ports.len(),
            expected.copper as usize + expected.extra.len(),
            "{at}"
        );
        assert_eq!(found.wifi_driver, expected.wifi, "{at}");
        assert_eq!(found.vlan_offload, expected.offload, "{at}");
        assert_eq!(found.constrained, expected.constrained, "{at}");
        let warned = |text: &str| found.warnings.iter().any(|w| w.contains(text));
        assert_eq!(warned("Flash 16 MB"), expected.flash == 16, "{at}");
        assert_eq!(
            warned("mất Hardware Offload"),
            expected.offload == VlanOffload::Unsupported,
            "{at}"
        );
        assert_eq!(warned("Wi-Fi"), expected.wifi.is_some(), "{at}");
    }
}

#[test]
fn classifies_ports_by_default_name_even_after_renaming() {
    for (default_name, kind) in [
        ("ether1", PortKind::Copper),
        ("sfp1", PortKind::Sfp),
        ("sfp-sfpplus12", PortKind::SfpPlus),
        ("sfp28-1", PortKind::Sfp28),
        ("qsfp28-1-1", PortKind::Qsfp),
        ("combo1", PortKind::Combo),
    ] {
        let port = Port::new(default_name, "uplink");
        assert_eq!(
            (port.kind, port.name.as_str()),
            (kind, "uplink"),
            "{default_name}"
        );
    }
    assert_eq!(Port::new("", "sfp1").kind, PortKind::Sfp);
}

#[test]
fn missing_readings_are_not_guessed() {
    let found = assess(Readings::default());
    assert_eq!(found.vlan_offload, VlanOffload::Unknown);
    assert_eq!((found.wifi_driver, found.constrained), (None, false));
    assert!(found.total_flash.is_none());
    assert!(!found.warnings.iter().any(|w| w.contains("Flash 16 MB")));
}

#[test]
fn refuses_uploads_that_do_not_fit() {
    assert!(require_space(7 * MB, 10 * MB, 60_000).is_ok());
    assert!(require_space(400 * 1024, 10 * MB, 0)
        .unwrap_err()
        .contains("flash"));
    assert!(require_space(7 * MB, 3 * MB, 0)
        .unwrap_err()
        .contains("RAM"));
    assert!(require_space(u64::MAX, u64::MAX, u64::MAX).is_ok());
}
