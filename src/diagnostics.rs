use crate::audio_monitor::{
    list_active_audio_endpoint_names, looks_like_hands_free, query_default_output_info,
    DefaultOutputInfo,
};
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatus, SC_MANAGER_CONNECT,
    SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_STATUS,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueSeverity {
    Ok,
    Warning,
    Critical,
}

#[derive(Debug, Clone)]
pub struct DiagnosticIssue {
    pub severity: IssueSeverity,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct DiagnosticReport {
    pub btag_running: bool,
    pub bthserv_running: bool,
    pub default_output: Option<DefaultOutputInfo>,
    pub issues: Vec<DiagnosticIssue>,
}

impl DiagnosticReport {
    pub fn worst_severity(&self) -> IssueSeverity {
        let mut worst = IssueSeverity::Ok;
        for item in &self.issues {
            match (worst, item.severity) {
                (_, IssueSeverity::Critical) => return IssueSeverity::Critical,
                (IssueSeverity::Ok, IssueSeverity::Warning) => worst = IssueSeverity::Warning,
                _ => {}
            }
        }
        worst
    }

    pub fn summary_line(&self) -> String {
        let crit_count = self
            .issues
            .iter()
            .filter(|i| i.severity == IssueSeverity::Critical)
            .count();
        let warn_count = self
            .issues
            .iter()
            .filter(|i| i.severity == IssueSeverity::Warning)
            .count();

        if crit_count > 0 {
            format!("发现 {crit_count} 项严重音频冲突（点击“蓝牙体检”查看详情）")
        } else if warn_count > 0 {
            format!("体检提示：{warn_count} 项潜在干扰，建议优化")
        } else {
            let out_name = self
                .default_output
                .as_ref()
                .map(|o| o.friendly_name.as_str())
                .unwrap_or("默认输出");
            format!("状态良好 · 输出：{out_name}")
        }
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn is_service_running(service_name: &str) -> bool {
    unsafe {
        let Ok(scm) = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) else {
            return false;
        };
        let wide = to_wide(service_name);
        let running = match OpenServiceW(scm, PCWSTR(wide.as_ptr()), SERVICE_QUERY_STATUS) {
            Ok(svc) => {
                let mut status = SERVICE_STATUS::default();
                let ok = QueryServiceStatus(svc, &mut status).is_ok()
                    && status.dwCurrentState == SERVICE_RUNNING;
                let _ = CloseServiceHandle(svc);
                ok
            }
            Err(_) => false,
        };
        let _ = CloseServiceHandle(scm);
        running
    }
}

pub fn run_diagnostics(selected_phone_name: Option<&str>) -> DiagnosticReport {
    let btag_running = is_service_running("BTAGService");
    let bthserv_running = is_service_running("bthserv");
    let default_output = query_default_output_info();
    let mut issues = Vec::new();

    if !bthserv_running {
        issues.push(DiagnosticIssue {
            severity: IssueSeverity::Critical,
            message: "Windows 蓝牙支持服务 (bthserv) 未运行，请检查蓝牙开关或驱动。".into(),
        });
    }

    if !btag_running {
        issues.push(DiagnosticIssue {
            severity: IssueSeverity::Warning,
            message: "蓝牙音频网关服务 (BTAGService) 当前未运行（连接时系统通常会拉起，若一直连不上可点击“重启蓝牙服务”）。".into(),
        });
    }

    if let Some(out) = &default_output {
        if out.is_muted || out.volume_percent == 0 {
            issues.push(DiagnosticIssue {
                severity: IssueSeverity::Critical,
                message: format!(
                    "当前默认输出 [{}] 处于静音或音量为 0%，将听不到手机声音！",
                    out.friendly_name
                ),
            });
        }
        if out.is_hands_free {
            issues.push(DiagnosticIssue {
                severity: IssueSeverity::Critical,
                message: format!(
                    "默认输出被设为免提通道 [{}]，会导致手机音频无声或音质极差！请切回 Stereo 立体声设备。",
                    out.friendly_name
                ),
            });
        } else if out.is_bluetooth_output {
            issues.push(DiagnosticIssue {
                severity: IssueSeverity::Warning,
                message: format!(
                    "当前输出 [{}] 也是蓝牙设备：同一蓝牙模块同时接收手机音频并推流到蓝牙耳机，可能因带宽抢占导致断连或无声，建议耳机优先用有线/2.4G。",
                    out.friendly_name
                ),
            });
        }
    } else {
        issues.push(DiagnosticIssue {
            severity: IssueSeverity::Critical,
            message: "未检测到可用的系统默认音频输出设备，请确认耳机或音箱已接入。".into(),
        });
    }

    if let Some(phone_name) = selected_phone_name {
        let lower_phone = phone_name.to_ascii_lowercase();
        let active_endpoints = list_active_audio_endpoint_names();
        let hfp_conflict = active_endpoints.iter().find(|ep| {
            let lower_ep = ep.to_ascii_lowercase();
            lower_ep.contains(&lower_phone) && looks_like_hands_free(ep)
        });
        if let Some(ep_name) = hfp_conflict {
            issues.push(DiagnosticIssue {
                severity: IssueSeverity::Warning,
                message: format!(
                    "检测到手机免提通道 [{}] 处于启用状态，容易与媒体音频抢占通道。建议在手机蓝牙设置中关闭“通话音频”，或在系统声音面板中禁用此免提设备。",
                    ep_name
                ),
            });
        }
    }

    DiagnosticReport {
        btag_running,
        bthserv_running,
        default_output,
        issues,
    }
}

pub fn open_shell_target(target: &str) {
    unsafe {
        let verb = to_wide("open");
        let file = to_wide(target);
        ShellExecuteW(
            HWND::default(),
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

pub fn open_sound_settings() {
    open_shell_target("ms-settings:sound");
}

pub fn open_classic_sound_panel() {
    open_shell_target("mmsys.cpl");
}

pub fn open_bluetooth_settings() {
    open_shell_target("ms-settings:bluetooth");
}

/// Requests UAC elevation to cleanly restart Windows Bluetooth Audio Gateway Service (BTAGService).
pub fn restart_btag_service_elevated() {
    unsafe {
        let verb = to_wide("runas");
        let file = to_wide("cmd.exe");
        let params = to_wide(
            "/c net stop BTAGService /y & timeout /t 1 /nobreak >nul & net start BTAGService",
        );
        ShellExecuteW(
            HWND::default(),
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR(params.as_ptr()),
            PCWSTR::null(),
            windows::Win32::UI::WindowsAndMessaging::SW_HIDE,
        );
    }
}
